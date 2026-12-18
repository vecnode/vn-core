//! Opening one output stream, and the handle the control side keeps.

use std::cmp::Ordering as CmpOrdering;
use std::fmt;
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    BufferSize, Device, FromSample, Stream, StreamConfig, SupportedStreamConfig, SupportedStreamConfigRange,
};
use rtrb::{Consumer, Producer, PushError, RingBuffer};
use vn_audio::{
    Engine, GraphPlan, InputBlock, InstallOptions, NodeKey, OutputBlock, ParameterId, ScheduledEvent,
};

use crate::device::DeviceSelection;
use crate::error::{Error, PublishError, StreamError, StreamFailure, StreamSource};
use crate::status::OutputStatus;
use crate::tap::{OutputTapFeed, OutputTapHandle};
use crate::targets::{ParameterHandle, TargetReader};

/// How many scheduled events may wait for the callback.
pub(crate) const QUEUE_CAPACITY: usize = 256;

/// How many queued events one callback drains at most. The rest wait for the next callback;
/// the callback never spins or grows a buffer to catch up.
const MAX_CALLBACK_EVENTS: usize = 128;

/// How many prepared plans may wait for the callback.
pub(crate) const REPLACEMENT_CAPACITY: usize = 4;

/// How many retired plans may wait for the control side.
pub(crate) const RETIRED_CAPACITY: usize = 4;

/// One prepared graph waiting for the audio callback.
pub(crate) struct Replacement {
    pub(crate) plan: GraphPlan,
    pub(crate) options: InstallOptions,
}

/// The output callback's view of the bounded input ring.
///
/// The input callback owns the producer; the output callback owns this consumer and the planar
/// scratch it fills. Both are allocated before the streams start, so a missed or late input block
/// is zero-fill and a count rather than an allocation or a wait.
pub(crate) struct InputFeed {
    consumer: Consumer<f64>,
    channels: usize,
    scratch: Vec<f64>,
}

impl InputFeed {
    /// Build the output-side input feed with its planar scratch.
    pub(crate) fn new(consumer: Consumer<f64>, channels: usize, max_block_frames: usize) -> Self {
        Self {
            consumer,
            channels,
            scratch: vec![0.0; channels * max_block_frames],
        }
    }

    /// Fill one output block from the ring, zero-filling a short block.
    ///
    /// The returned count is the number of frames that had at least one missing sample. The
    /// input block borrows the scratch until the engine has rendered the chunk.
    pub(crate) fn fill_block(&mut self, frames: usize, max_block_frames: usize) -> (InputBlock<'_>, u64) {
        let mut underruns = 0_u64;
        for frame in 0..frames {
            let mut missing = false;
            for channel in 0..self.channels {
                let sample = match self.consumer.pop() {
                    Ok(sample) => sample,
                    Err(_) => {
                        missing = true;
                        0.0
                    }
                };
                if let Some(slot) = self.scratch.get_mut(channel * max_block_frames + frame) {
                    *slot = sample;
                }
            }
            if missing {
                underruns += 1;
            }
        }
        let block = InputBlock::new(&self.scratch, self.channels, max_block_frames, frames);
        (block, underruns)
    }
}

/// The array initialiser for an event slot that is overwritten before it is read.
const SILENT_EVENT: ScheduledEvent =
    ScheduledEvent::new(NodeKey::new(u64::MAX), ParameterId::new(u16::MAX), u64::MAX, 0.0);

/// The device and format to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// How to choose the output device. [`DeviceSelection::Default`] takes the host's current
    /// default; [`DeviceSelection::Id`] selects the stable backend identity; a display name is
    /// the visible fallback for a backend that exposes no identity.
    pub device: DeviceSelection,
    /// The sample rate the engine was prepared for.
    pub sample_rate: u32,
    /// A fixed callback buffer size, or `None` for the host's default.
    pub buffer_frames: Option<u32>,
}

/// The negotiated device format, as the control side sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputInfo {
    /// The device that was opened.
    pub device: String,
    /// The requested and prepared sample rate.
    pub sample_rate: u32,
    /// The number of interleaved channels.
    pub channels: usize,
    /// The cpal sample format name the device accepted.
    pub sample_format: String,
    /// The backend's current estimate of frames per callback, when it can report one.
    pub buffer_frames: Option<u32>,
}

/// A control-side handle to a running stream.
///
/// Cloning is cheap. [`set_parameter`](Self::set_parameter) writes the lossless target table;
/// [`send_event`](Self::send_event) queues one scheduled event. Both are safe to call from the
/// UI thread and use control-side locks only. The callback reads its consumer, the shared
/// target slots and the atomics in [`status`](Self::status), and never takes a lock.
#[derive(Clone)]
pub struct OutputHandle {
    pub(crate) events: Arc<Mutex<Producer<ScheduledEvent>>>,
    pub(crate) replacements: Arc<Mutex<Producer<Replacement>>>,
    pub(crate) retired: Arc<Mutex<Consumer<GraphPlan>>>,
    pub(crate) parameters: ParameterHandle,
    pub(crate) status: Arc<OutputStatus>,
    pub(crate) info: OutputInfo,
}

impl fmt::Debug for OutputHandle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OutputHandle")
            .field("info", &self.info)
            .field("status", &self.status)
            .finish()
    }
}

impl OutputHandle {
    /// Queue one scheduled parameter event for the audio callback.
    ///
    /// The event's frame is absolute; the engine retains it until the block that contains it.
    /// Returns `false` when the bounded queue is full or its lock is poisoned. A refused push
    /// is counted in [`dropped_events`](OutputStatus::dropped_events); it never blocks the UI
    /// or the device thread. This is the best-effort event path; use
    /// [`set_parameter`](Self::set_parameter) for a final target.
    #[must_use]
    pub fn send_event(&self, event: ScheduledEvent) -> bool {
        let Ok(mut queue) = self.events.lock() else {
            self.status.record_dropped_events(1);
            return false;
        };
        if queue.push(event).is_ok() {
            true
        } else {
            self.status.record_dropped_events(1);
            false
        }
    }

    /// Publish a parameter target for the next block.
    ///
    /// Returns `false` for an unknown stable key or parameter, or for a non-finite value. A key
    /// registered for a prepared plan is accepted before that plan is installed; the callback
    /// skips it until the plan containing it is active. An accepted target is kept in the
    /// lossless target rail and is independent of the event queue. A finite value outside the
    /// descriptor's editor range is accepted; the processor applies its own safety clamp.
    #[must_use]
    pub fn set_parameter(&self, node: NodeKey, parameter: ParameterId, value: f64) -> bool {
        self.parameters.set(node, parameter, value)
    }

    /// Publish a prepared graph for the audio callback to install at a block boundary.
    ///
    /// The plan's parameter addresses are registered in the target table before it is queued,
    /// so surviving targets are sent again for the new plan and keys that are new to the table
    /// can be written even while the plan waits. The publish is control-side and never blocks
    /// the audio callback. `false` is not returned; a refused publish returns the plan and the
    /// typed reason. The callback installs at most one plan per callback and will not install
    /// while a fade or an unreturned old plan is outstanding.
    ///
    /// # Errors
    ///
    /// The plan is returned with [`PublishError`] when the target table has no room for its new
    /// parameters, the replacement queue is full, or a control-side lock was poisoned.
    // The error carries the rejected plan back to its owner instead of dropping it; boxing it
    // would allocate on the publish path. The large error stays for that ownership reason.
    #[allow(clippy::result_large_err)]
    pub fn install_plan(
        &self,
        plan: GraphPlan,
        options: InstallOptions,
    ) -> Result<(), (GraphPlan, PublishError)> {
        if !self.parameters.register_plan(&plan) {
            return Err((plan, PublishError::TargetTableFull));
        }
        let Ok(mut queue) = self.replacements.lock() else {
            return Err((plan, PublishError::LockPoisoned));
        };
        if queue.is_full() {
            return Err((plan, PublishError::ReplacementQueueFull));
        }
        match queue.push(Replacement { plan, options }) {
            Ok(()) => Ok(()),
            Err(PushError::Full(replacement)) => Err((replacement.plan, PublishError::ReplacementQueueFull)),
        }
    }

    /// Drain the retired plans the callback has returned, freeing them on this thread.
    ///
    /// Call this from a control thread. The callback keeps a retired plan in the engine when
    /// the return queue is full and refuses further installs until control drains it. The
    /// returned count lets a caller report how many old graphs were released.
    #[must_use]
    pub fn reclaim_retired(&self) -> usize {
        let Ok(mut queue) = self.retired.lock() else {
            return 0;
        };
        let mut count = 0_usize;
        while queue.pop().is_ok() {
            count += 1;
        }
        count
    }

    /// The live counters. A snapshot may straddle a callback's updates.
    #[must_use]
    pub fn status(&self) -> &OutputStatus {
        self.status.as_ref()
    }

    /// The negotiated device format.
    #[must_use]
    pub fn info(&self) -> &OutputInfo {
        &self.info
    }

    /// The most recent classified stream error, if any.
    #[must_use]
    pub fn last_error(&self) -> Option<StreamFailure> {
        self.status.last_error()
    }

    /// A typed stream error that suggests a control-side stop and rebuild.
    ///
    /// When this returns `Some`, the control side should drop its [`Output`] (which stops the
    /// callback) and build a new engine and stream. The callback only records the reason and
    /// never reopens a device.
    #[must_use]
    pub fn recovery_needed(&self) -> Option<StreamFailure> {
        self.status.recovery_needed()
    }
}

/// A running output stream. Dropping it stops the device callback.
///
/// The stream is created on a control thread and stays on that thread; the handle is what
/// goes anywhere else. Dropping on the thread that created it is the usual contract for a
/// cpal stream and is what the reference application's worker does.
pub struct Output {
    _stream: Stream,
    handle: OutputHandle,
    request: Request,
}

impl fmt::Debug for Output {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Output")
            .field("info", self.info())
            .field("status", self.handle.status())
            .finish()
    }
}

impl Output {
    /// Open an output stream and start it with `engine`.
    ///
    /// The engine is moved into the callback. It must be prepared for `request.sample_rate`,
    /// have no external input channels, and have at least one output channel. The callback
    /// raises the host's thread priority through cpal's `realtime` feature where the backend
    /// supports it.
    ///
    /// # Errors
    ///
    /// The engine's shape is checked before any device is opened. A missing device, an
    /// unsupported channel count or rate, an unhandled sample format and a refused stream are
    /// typed [`Error`] variants. A device error after this returns is counted on the handle,
    /// not returned here.
    pub fn start(request: Request, engine: Engine) -> Result<Self, Error> {
        Self::start_with_tap(request, engine, None).map(|(output, _)| output)
    }

    /// Open an output stream and optionally tap the engine output for control-side analysis.
    ///
    /// `tap_frames` is the per-channel capacity of a bounded SPSC ring. When it is `Some`, the
    /// callback copies the sanitized planar engine output after the graph and before the device
    /// sample conversion; it does no FFT, allocation or waiting. The returned handle drains whole
    /// frames on the control side. A full ring drops whole frames and counts them. `None` opens
    /// the stream with no tap.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`Output::start`], plus a typed error when the tap size is
    /// zero or its ring arithmetic overflows.
    pub fn start_with_tap(
        request: Request,
        engine: Engine,
        tap_frames: Option<usize>,
    ) -> Result<(Self, Option<OutputTapHandle>), Error> {
        if request.sample_rate == 0 {
            return Err(Error::InvalidSampleRate(0));
        }
        if let Some(0) = request.buffer_frames {
            return Err(Error::InvalidBufferFrames(0));
        }
        if engine.input_channels() > 0 {
            return Err(Error::EngineHasInputChannels(engine.input_channels()));
        }
        let channels = engine.output_channels();
        if channels == 0 || u16::try_from(channels).is_err() {
            return Err(Error::InvalidChannelCount(channels));
        }
        if (engine.sample_rate() - f64::from(request.sample_rate)).abs() > 1e-6 {
            return Err(Error::EngineSampleRate {
                engine: engine.sample_rate(),
                requested: request.sample_rate,
            });
        }
        if let Some(frames) = tap_frames {
            if frames == 0 {
                return Err(Error::InvalidTapFrames(0));
            }
            if frames.checked_mul(channels).is_none() {
                return Err(Error::TapRingOverflow { frames, channels });
            }
        }

        let host = cpal::default_host();
        let device = select_device(&host, &request.device)?;
        let selected = select_config(&device, channels, request.sample_rate)?;
        let format = selected.sample_format();
        let mut config = selected.config();
        config.buffer_size = match request.buffer_frames {
            Some(frames) => BufferSize::Fixed(frames),
            None => BufferSize::Default,
        };

        let (producer, consumer) = RingBuffer::<ScheduledEvent>::new(QUEUE_CAPACITY);
        let (replacement_producer, replacement_consumer) =
            RingBuffer::<Replacement>::new(REPLACEMENT_CAPACITY);
        let (retired_producer, retired_consumer) = RingBuffer::<GraphPlan>::new(RETIRED_CAPACITY);
        let parameters = ParameterHandle::from_engine(&engine);
        let target_reader = parameters.reader();
        let (tap, tap_handle) = match tap_frames {
            Some(frames) => {
                let (feed, handle) = crate::tap::new(channels, frames)?;
                (Some(feed), Some(handle))
            }
            None => (None, None),
        };
        let status = Arc::new(OutputStatus::default());
        let parts = OutputStreamParts {
            engine,
            queue: consumer,
            targets: target_reader,
            replacements: replacement_consumer,
            retired: retired_producer,
            status: Arc::clone(&status),
            input: None,
            tap,
        };
        let stream = open_output_stream(format, &device, config, parts)?;

        stream
            .play()
            .map_err(|error| Error::StartStream(error.to_string()))?;
        let info = OutputInfo {
            device: device.to_string(),
            sample_rate: request.sample_rate,
            channels,
            sample_format: format!("{format}"),
            buffer_frames: stream.buffer_size().ok(),
        };
        Ok((
            Self {
                _stream: stream,
                handle: OutputHandle {
                    events: Arc::new(Mutex::new(producer)),
                    replacements: Arc::new(Mutex::new(replacement_producer)),
                    retired: Arc::new(Mutex::new(retired_consumer)),
                    parameters,
                    status,
                    info,
                },
                request,
            },
            tap_handle,
        ))
    }

    /// Stop this stream and open a replacement from the control side.
    ///
    /// The old stream is dropped first, which stops its callback before the replacement opens,
    /// so the device is not held twice. The caller supplies a fresh engine because the old one
    /// moved into the callback. This is a control-side operation; it is never called from a
    /// callback. A control side that sees [`OutputHandle::recovery_needed`] uses this after it
    /// has built the replacement engine.
    ///
    /// # Errors
    ///
    /// Returns the same typed errors as [`Output::start`] if the replacement cannot open. The old
    /// stream is already stopped in that case.
    pub fn restart(self, engine: Engine) -> Result<Self, Error> {
        self.restart_with_tap(engine, None).map(|(output, _)| output)
    }

    /// Stop this stream and open a replacement with an optional output tap.
    ///
    /// This is the tap-aware form of [`Output::restart`]; the old stream and its tap stop first,
    /// and the returned handle belongs to the new stream.
    ///
    /// # Errors
    ///
    /// Returns the same typed errors as [`Output::start_with_tap`].
    pub fn restart_with_tap(
        self,
        engine: Engine,
        tap_frames: Option<usize>,
    ) -> Result<(Self, Option<OutputTapHandle>), Error> {
        let request = self.request.clone();
        drop(self);
        Self::start_with_tap(request, engine, tap_frames)
    }

    /// A cloneable control handle for the running stream.
    #[must_use]
    pub fn handle(&self) -> OutputHandle {
        self.handle.clone()
    }

    /// The negotiated device format.
    #[must_use]
    pub fn info(&self) -> &OutputInfo {
        self.handle.info()
    }
}

pub(crate) fn select_device(host: &cpal::Host, wanted: &DeviceSelection) -> Result<Device, Error> {
    match wanted {
        DeviceSelection::Default => host.default_output_device().ok_or(Error::NoOutputDevice),
        DeviceSelection::Name(name) => {
            let devices = host
                .output_devices()
                .map_err(|error| Error::DeviceQuery(error.to_string()))?;
            for device in devices {
                if device.to_string() == name.as_str() {
                    return Ok(device);
                }
            }
            Err(Error::UnknownDevice(name.clone()))
        }
        DeviceSelection::Id(id) => {
            let devices = host
                .output_devices()
                .map_err(|error| Error::DeviceQuery(error.to_string()))?;
            for device in devices {
                if device
                    .id()
                    .ok()
                    .is_some_and(|candidate| candidate.to_string() == id.as_str())
                {
                    return Ok(device);
                }
            }
            Err(Error::UnknownDeviceId(id.clone()))
        }
    }
}

pub(crate) fn select_config(
    device: &Device,
    channels: usize,
    sample_rate: u32,
) -> Result<SupportedStreamConfig, Error> {
    let requested_channels = u16::try_from(channels).map_err(|_| Error::InvalidChannelCount(channels))?;
    let configs = device
        .supported_output_configs()
        .map_err(|error| Error::DeviceQuery(error.to_string()))?;
    let mut best: Option<SupportedStreamConfigRange> = None;
    for range in configs {
        if range.channels() != requested_channels || !range.contains_rate(sample_rate) {
            continue;
        }
        best = Some(match best {
            Some(current) if range.cmp_default_heuristics(&current) == CmpOrdering::Greater => range,
            Some(current) => current,
            None => range,
        });
    }
    let Some(range) = best else {
        return Err(Error::UnsupportedConfig {
            channels,
            sample_rate,
        });
    };
    range
        .try_with_sample_rate(sample_rate)
        .ok_or(Error::UnsupportedConfig {
            channels,
            sample_rate,
        })
}

pub(crate) struct OutputStreamParts {
    pub(crate) engine: Engine,
    pub(crate) queue: Consumer<ScheduledEvent>,
    pub(crate) targets: TargetReader,
    pub(crate) replacements: Consumer<Replacement>,
    pub(crate) retired: Producer<GraphPlan>,
    pub(crate) status: Arc<OutputStatus>,
    pub(crate) input: Option<InputFeed>,
    pub(crate) tap: Option<OutputTapFeed>,
}

pub(crate) fn instant_nanos(instant: cpal::StreamInstant) -> u64 {
    u64::try_from(instant.as_nanos()).unwrap_or(u64::MAX)
}

pub(crate) fn open_output_stream(
    format: cpal::SampleFormat,
    device: &Device,
    config: StreamConfig,
    parts: OutputStreamParts,
) -> Result<Stream, Error> {
    match format {
        cpal::SampleFormat::F32 => build::<f32>(device, config, parts),
        cpal::SampleFormat::F64 => build::<f64>(device, config, parts),
        cpal::SampleFormat::I8 => build::<i8>(device, config, parts),
        cpal::SampleFormat::I16 => build::<i16>(device, config, parts),
        cpal::SampleFormat::I32 => build::<i32>(device, config, parts),
        cpal::SampleFormat::I64 => build::<i64>(device, config, parts),
        cpal::SampleFormat::U8 => build::<u8>(device, config, parts),
        cpal::SampleFormat::U16 => build::<u16>(device, config, parts),
        cpal::SampleFormat::U32 => build::<u32>(device, config, parts),
        cpal::SampleFormat::U64 => build::<u64>(device, config, parts),
        cpal::SampleFormat::I24 => build::<cpal::I24>(device, config, parts),
        cpal::SampleFormat::U24 => build::<cpal::U24>(device, config, parts),
        other => Err(Error::UnsupportedSampleFormat(format!("{other}"))),
    }
}

fn build<T>(device: &Device, config: StreamConfig, parts: OutputStreamParts) -> Result<Stream, Error>
where
    T: cpal::SizedSample + FromSample<f64> + Send + 'static,
{
    let OutputStreamParts {
        mut engine,
        mut queue,
        mut targets,
        replacements,
        retired,
        status,
        input,
        tap,
    } = parts;
    let channels = engine.output_channels();
    let max_block = engine.max_block_frames();
    let length = channels
        .checked_mul(max_block)
        .ok_or_else(|| Error::BuildStream("the engine's output buffer size overflows".to_owned()))?;
    let mut scratch = vec![0.0_f64; length];
    let errors = Arc::clone(&status);
    let mut replacements = Some(replacements);
    let mut retired = Some(retired);
    let mut input = input;
    let mut tap = tap;
    let sample_rate = engine.sample_rate().max(1.0);
    let mut last_callback: Option<(u64, u64)> = None;
    device
        .build_output_stream::<T, _, _>(
            config,
            move |data, info| {
                crate::with_allocation_guard(|| {
                    let timing = info.timestamp();
                    let callback_nanos = instant_nanos(timing.callback);
                    status.store_output_timing(callback_nanos, instant_nanos(timing.playback));
                    let frames = data.len().checked_div(channels).unwrap_or(0);
                    if let Some((previous_nanos, previous_frames)) = last_callback
                        && previous_nanos != 0
                        && callback_nanos != 0
                    {
                        let expected =
                            (u128::from(previous_frames) * 1_000_000_000 / sample_rate as u128) as u64;
                        status.record_callback_interval(
                            callback_nanos.saturating_sub(previous_nanos),
                            expected,
                        );
                    }
                    last_callback = Some((callback_nanos, frames as u64));
                    render_with_plans_and_input_and_tap(
                        &mut engine,
                        &mut queue,
                        &mut targets,
                        &mut replacements,
                        &mut retired,
                        &mut scratch,
                        &status,
                        input.as_mut(),
                        tap.as_mut(),
                        data,
                    );
                });
            },
            move |error| {
                crate::with_allocation_guard(|| {
                    errors.record_stream_error(StreamSource::Output, StreamError::from_cpal(error.kind()));
                });
            },
            None,
        )
        .map_err(|error| Error::BuildStream(error.to_string()))
}

#[cfg(test)]
fn render<T>(
    engine: &mut Engine,
    queue: &mut Consumer<ScheduledEvent>,
    targets: &mut TargetReader,
    scratch: &mut [f64],
    status: &OutputStatus,
    data: &mut [T],
) where
    T: FromSample<f64>,
{
    let mut replacements = None;
    let mut retired = None;
    render_with_plans(
        engine,
        queue,
        targets,
        &mut replacements,
        &mut retired,
        scratch,
        status,
        data,
    );
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn render_with_plans<T>(
    engine: &mut Engine,
    queue: &mut Consumer<ScheduledEvent>,
    targets: &mut TargetReader,
    replacements: &mut Option<Consumer<Replacement>>,
    retired: &mut Option<Producer<GraphPlan>>,
    scratch: &mut [f64],
    status: &OutputStatus,
    data: &mut [T],
) where
    T: FromSample<f64>,
{
    render_with_plans_and_input(
        engine,
        queue,
        targets,
        replacements,
        retired,
        scratch,
        status,
        None,
        data,
    );
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn render_with_plans_and_input<T>(
    engine: &mut Engine,
    queue: &mut Consumer<ScheduledEvent>,
    targets: &mut TargetReader,
    replacements: &mut Option<Consumer<Replacement>>,
    retired: &mut Option<Producer<GraphPlan>>,
    scratch: &mut [f64],
    status: &OutputStatus,
    input: Option<&mut InputFeed>,
    data: &mut [T],
) where
    T: FromSample<f64>,
{
    render_with_plans_and_input_and_tap(
        engine,
        queue,
        targets,
        replacements,
        retired,
        scratch,
        status,
        input,
        None,
        data,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_with_plans_and_input_and_tap<T>(
    engine: &mut Engine,
    queue: &mut Consumer<ScheduledEvent>,
    targets: &mut TargetReader,
    replacements: &mut Option<Consumer<Replacement>>,
    retired: &mut Option<Producer<GraphPlan>>,
    scratch: &mut [f64],
    status: &OutputStatus,
    mut input: Option<&mut InputFeed>,
    mut tap: Option<&mut OutputTapFeed>,
    data: &mut [T],
) where
    T: FromSample<f64>,
{
    let channels = engine.output_channels();
    if channels == 0 {
        return;
    }
    let frames = data.len() / channels;
    if frames == 0 || frames * channels != data.len() {
        status.record_error();
        return;
    }
    let max_block = engine.max_block_frames();
    if scratch.len() < channels * max_block {
        status.record_error();
        return;
    }

    let dropped_before = engine.dropped_events();
    if replacements.is_some() || retired.is_some() {
        install_pending(engine, replacements, retired, status);
    }
    status.store_graph(engine.latency_frames(), engine.tail());

    let mut drained = [SILENT_EVENT; MAX_CALLBACK_EVENTS];
    let mut drained_count = 0_usize;
    while drained_count < MAX_CALLBACK_EVENTS {
        let Ok(event) = queue.pop() else {
            break;
        };
        drained[drained_count] = event;
        drained_count += 1;
    }

    let mut peak = 0.0_f64;
    let mut left_peak = 0.0_f64;
    let mut right_peak = 0.0_f64;
    let mut clipped = 0_u64;
    let mut started = 0_usize;
    while started < frames {
        let chunk_frames = (frames - started).min(max_block);
        let chunk_end = started.saturating_add(chunk_frames);
        // The engine owns the absolute timeline. Every drained event is submitted once, with
        // the callback's first sub-block; the engine retains those due in later sub-blocks or
        // callbacks and counts any that are late or overflow the schedule.
        let block_events = if started == 0 {
            &drained[..drained_count]
        } else {
            &[]
        };
        let (input_block, input_underruns) = if let Some(feed) = input.as_deref_mut() {
            let (block, underruns) = feed.fill_block(chunk_frames, max_block);
            (block, underruns)
        } else {
            (InputBlock::empty(chunk_frames), 0)
        };
        if input_underruns > 0 {
            status.record_input_underruns(input_underruns);
        }
        let result = engine.process_with_targets(
            input_block,
            OutputBlock::new(&mut scratch[..], channels, max_block, chunk_frames),
            block_events,
            targets.prepare(engine),
        );
        if result.is_err() {
            status.record_error();
            break;
        }

        for frame in 0..chunk_frames {
            for channel in 0..channels {
                let sample = scratch
                    .get(channel * max_block + frame)
                    .copied()
                    .filter(|sample| sample.is_finite())
                    .unwrap_or(0.0);
                let absolute = sample.abs();
                if absolute > peak {
                    peak = absolute;
                }
                if channel == 0 && absolute > left_peak {
                    left_peak = absolute;
                }
                if channel == 1 && absolute > right_peak {
                    right_peak = absolute;
                }
                if absolute > 1.0 {
                    clipped = clipped.saturating_add(1);
                }
                let index = (started + frame) * channels + channel;
                if let Some(slot) = data.get_mut(index) {
                    *slot = T::from_sample_(sample);
                }
            }
        }
        if let Some(feed) = tap.as_deref_mut() {
            feed.push_block(scratch, max_block, channels, chunk_frames);
        }
        started = chunk_end;
    }
    status.record_dropped_events(engine.dropped_events().saturating_sub(dropped_before));

    status.store_peaks(peak, left_peak, right_peak, clipped);
    status.record_callback(frames as u64);
}

fn install_pending(
    engine: &mut Engine,
    replacements: &mut Option<Consumer<Replacement>>,
    retired: &mut Option<Producer<GraphPlan>>,
    status: &OutputStatus,
) {
    if let Some(retired) = retired.as_mut()
        && !retired.is_full()
        && let Some(plan) = engine.take_retired_plan()
    {
        let _ = retired.push(plan);
    }
    if !engine.can_install() {
        return;
    }
    let Some(retired) = retired.as_mut() else {
        return;
    };
    if retired.is_full() {
        return;
    }
    let Some(replacements) = replacements.as_mut() else {
        return;
    };
    let Ok(replacement) = replacements.pop() else {
        return;
    };
    match engine.install_plan(replacement.plan, replacement.options) {
        Ok(()) => status.record_installed_plan(),
        Err((plan, _error)) => {
            status.record_rejected_plan();
            // The return slot was checked above and this thread is its only producer, so the
            // rejected plan cannot be dropped on the callback.
            let _ = retired.push(plan);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::targets::ParameterHandle;
    use assert_no_alloc::assert_no_alloc;
    use vn_audio::{EngineBuilder, FREQUENCY, GAIN, Gain, InstallOptions, NodeKey, Sine, Source};

    #[test]
    fn a_target_reaches_the_engine_through_the_callback() {
        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let sine = builder.add(NodeKey::new(1), Box::new(Sine::new(1, 440.0)));
        let gain = builder.add(
            NodeKey::new(2),
            Box::new(Gain::new(1, 1.0).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let mut engine = builder.build().unwrap();

        let handle = ParameterHandle::from_engine(&engine);
        let mut targets = handle.reader();
        assert!(handle.set(NodeKey::new(2), GAIN, 0.25));

        let (_producer, mut queue) = RingBuffer::<ScheduledEvent>::new(4);
        let mut scratch = [0.0_f64; 8];
        let status = OutputStatus::default();
        let mut data = [0.0_f32; 1024];

        render(
            &mut engine,
            &mut queue,
            &mut targets,
            &mut scratch,
            &status,
            &mut data,
        );

        assert_eq!(status.frames(), 1024);
        assert_eq!(status.errors(), 0);
        assert!(
            (status.peak() - 0.25).abs() < 0.01,
            "the target did not reach the callback's engine: peak {}",
            status.peak()
        );
    }

    #[test]
    fn a_target_survives_a_full_event_queue_and_reaches_the_callback() {
        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let sine = builder.add(NodeKey::new(1), Box::new(Sine::new(1, 440.0)));
        let gain = builder.add(
            NodeKey::new(2),
            Box::new(Gain::new(1, 1.0).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let mut engine = builder.build().unwrap();

        let parameters = ParameterHandle::from_engine(&engine);
        let mut targets = parameters.reader();
        let (producer, mut queue) = RingBuffer::<ScheduledEvent>::new(1);
        let (replacement_producer, _replacement_consumer) = RingBuffer::<Replacement>::new(1);
        let (_retired_producer, retired_consumer) = RingBuffer::<GraphPlan>::new(1);
        let status = Arc::new(OutputStatus::default());
        let handle = OutputHandle {
            events: Arc::new(Mutex::new(producer)),
            replacements: Arc::new(Mutex::new(replacement_producer)),
            retired: Arc::new(Mutex::new(retired_consumer)),
            parameters: parameters.clone(),
            status: Arc::clone(&status),
            info: OutputInfo {
                device: String::new(),
                sample_rate: 48_000,
                channels: 1,
                sample_format: String::new(),
                buffer_frames: None,
            },
        };
        let event = ScheduledEvent::new(NodeKey::new(1), FREQUENCY, 100, 660.0);

        assert!(handle.send_event(event));
        assert!(!handle.send_event(event), "the queue must be full");
        assert!(handle.set_parameter(NodeKey::new(2), GAIN, 0.25));
        assert_eq!(status.dropped_events(), 1);

        let mut scratch = [0.0_f64; 8];
        let mut data = [0.0_f32; 1024];
        render(
            &mut engine,
            &mut queue,
            &mut targets,
            &mut scratch,
            &status,
            &mut data,
        );

        assert_eq!(status.errors(), 0);
        assert_eq!(status.dropped_events(), 1);
        assert_eq!(engine.parameter_value(NodeKey::new(2), GAIN), Some(0.25));
    }

    #[test]
    fn the_callback_drains_one_bounded_event_batch_at_a_time() {
        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let sine = builder.add(NodeKey::new(1), Box::new(Sine::new(1, 440.0)));
        let gain = builder.add(
            NodeKey::new(2),
            Box::new(Gain::new(1, 1.0).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let mut engine = builder.build().unwrap();

        let (mut producer, mut queue) = RingBuffer::<ScheduledEvent>::new(256);
        for index in 0..140_u64 {
            producer
                .push(ScheduledEvent::new(NodeKey::new(2), GAIN, 10_000 + index, 0.25))
                .unwrap();
        }
        let handle = ParameterHandle::from_engine(&engine);
        let mut targets = handle.reader();
        let mut scratch = [0.0_f64; 8];
        let status = OutputStatus::default();
        let mut data = [0.0_f32; 1024];

        render(
            &mut engine,
            &mut queue,
            &mut targets,
            &mut scratch,
            &status,
            &mut data,
        );
        assert_eq!(queue.slots(), 12, "the callback must drain at most 128 events");
        assert_eq!(status.dropped_events(), 0);

        render(
            &mut engine,
            &mut queue,
            &mut targets,
            &mut scratch,
            &status,
            &mut data,
        );
        assert!(queue.is_empty());
        assert_eq!(status.dropped_events(), 0);
        assert_eq!(engine.frame_position(), 2048);
    }

    #[test]
    fn the_callback_render_path_allocates_nothing() {
        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let sine = builder.add(NodeKey::new(1), Box::new(Sine::new(1, 440.0)));
        let gain = builder.add(
            NodeKey::new(2),
            Box::new(Gain::new(1, 1.0).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let mut engine = builder.build().unwrap();

        let handle = ParameterHandle::from_engine(&engine);
        let mut targets = handle.reader();
        assert!(handle.set(NodeKey::new(2), GAIN, 0.25));

        let (mut producer, mut queue) = RingBuffer::<ScheduledEvent>::new(8);
        for frame in [10, 20, 30] {
            producer
                .push(ScheduledEvent::new(NodeKey::new(2), GAIN, frame, 0.5))
                .unwrap();
        }
        let mut scratch = [0.0_f64; 8];
        let status = OutputStatus::default();
        let mut data = [0.0_f32; 1024];

        assert_no_alloc(|| {
            render(
                &mut engine,
                &mut queue,
                &mut targets,
                &mut scratch,
                &status,
                &mut data,
            );
        });
        assert_eq!(status.errors(), 0);
        assert_eq!(status.dropped_events(), 0);
        assert_eq!(engine.parameter_value(NodeKey::new(2), GAIN), Some(0.5));
    }

    #[test]
    fn the_callback_tap_copies_the_engine_output_without_allocating() {
        let mut engine = callback_engine();
        let parameters = ParameterHandle::from_engine(&engine);
        let mut targets = parameters.reader();
        let (_event_producer, mut event_queue) = RingBuffer::<ScheduledEvent>::new(4);
        let mut replacements = None;
        let mut retired = None;
        let mut scratch = [0.0_f64; 8];
        let status = OutputStatus::default();
        let mut data = [0.0_f32; 8];
        let (mut tap_feed, mut tap_handle) = crate::tap::new(1, 64).unwrap();

        assert_no_alloc(|| {
            render_with_plans_and_input_and_tap(
                &mut engine,
                &mut event_queue,
                &mut targets,
                &mut replacements,
                &mut retired,
                &mut scratch,
                &status,
                None,
                Some(&mut tap_feed),
                &mut data,
            );
        });
        assert_eq!(status.errors(), 0);
        assert_eq!(status.callbacks(), 1);
        let mut tapped = [0.0_f64; 8];
        assert_eq!(tap_handle.read_planar(&mut [&mut tapped], 8).unwrap(), 8);
        for (index, sample) in tapped.iter().enumerate() {
            assert!(
                (sample - f64::from(data[index])).abs() < 1e-6,
                "frame {index}: {sample} != {}",
                data[index]
            );
        }
    }

    #[test]
    fn a_saturated_queue_and_a_long_callback_run_allocate_nothing() {
        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let sine = builder.add(NodeKey::new(1), Box::new(Sine::new(1, 440.0)));
        let gain = builder.add(
            NodeKey::new(2),
            Box::new(Gain::new(1, 1.0).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let mut engine = builder.build().unwrap();

        let handle = ParameterHandle::from_engine(&engine);
        let mut targets = handle.reader();
        assert!(handle.set(NodeKey::new(2), GAIN, 0.25));

        // A full callback queue: 256 future events, drained 128 per callback.
        let (mut producer, mut queue) = RingBuffer::<ScheduledEvent>::new(256);
        for index in 0..256_u64 {
            producer
                .push(ScheduledEvent::new(NodeKey::new(2), GAIN, 10_000 + index, 0.5))
                .unwrap();
        }
        assert_eq!(queue.slots(), 256);

        let mut scratch = [0.0_f64; 8];
        let status = OutputStatus::default();
        let mut data = [0.0_f32; 256];
        const CALLBACKS: u64 = 2_000;
        assert_no_alloc(|| {
            for _ in 0..CALLBACKS {
                render(
                    &mut engine,
                    &mut queue,
                    &mut targets,
                    &mut scratch,
                    &status,
                    &mut data,
                );
            }
        });

        assert_eq!(status.errors(), 0);
        assert_eq!(status.dropped_events(), 0);
        assert_eq!(status.callbacks(), CALLBACKS);
        assert_eq!(status.frames(), CALLBACKS * 256);
        assert_eq!(engine.frame_position(), CALLBACKS * 256);
        assert!(
            queue.is_empty(),
            "the saturated queue must drain across callbacks"
        );
        assert_eq!(engine.parameter_value(NodeKey::new(2), GAIN), Some(0.5));
    }

    fn format_conversion_allocates_nothing<T>()
    where
        T: FromSample<f64> + Copy,
    {
        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let sine = builder.add(NodeKey::new(1), Box::new(Sine::new(1, 440.0)));
        let gain = builder.add(
            NodeKey::new(2),
            Box::new(Gain::new(1, 1.0).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let mut engine = builder.build().unwrap();

        let handle = ParameterHandle::from_engine(&engine);
        let mut targets = handle.reader();
        let (_producer, mut queue) = RingBuffer::<ScheduledEvent>::new(4);
        let mut scratch = [0.0_f64; 8];
        let status = OutputStatus::default();
        let mut data = vec![T::from_sample_(0.0); 1024];

        assert_no_alloc(|| {
            render(
                &mut engine,
                &mut queue,
                &mut targets,
                &mut scratch,
                &status,
                &mut data,
            );
        });
        assert_eq!(status.errors(), 0);
        assert_eq!(status.frames(), 1024);
        assert!(status.peak() > 0.1, "the format must carry the converted signal");
    }

    #[test]
    fn every_handled_output_format_converts_without_allocating() {
        format_conversion_allocates_nothing::<f32>();
        format_conversion_allocates_nothing::<f64>();
        format_conversion_allocates_nothing::<i8>();
        format_conversion_allocates_nothing::<i16>();
        format_conversion_allocates_nothing::<i32>();
        format_conversion_allocates_nothing::<i64>();
        format_conversion_allocates_nothing::<u8>();
        format_conversion_allocates_nothing::<u16>();
        format_conversion_allocates_nothing::<u32>();
        format_conversion_allocates_nothing::<u64>();
        format_conversion_allocates_nothing::<cpal::I24>();
        format_conversion_allocates_nothing::<cpal::U24>();
    }

    #[test]
    fn a_full_duplex_render_feeds_the_engine_from_the_input_ring_without_allocating() {
        let mut builder = EngineBuilder::new(48_000.0, 4, 1, 1).unwrap();
        let gain = builder.add(
            NodeKey::new(1),
            Box::new(Gain::new(1, 1.0).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::input(0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let mut engine = builder.build().unwrap();

        let (mut producer, consumer) = RingBuffer::<f64>::new(16);
        let expected = [0.1_f64, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8];
        for sample in expected {
            producer.push(sample).unwrap();
        }
        let mut input = InputFeed::new(consumer, 1, 4);
        assert_eq!(input.channels, 1);
        assert_eq!(input.scratch.len(), 4);

        let handle = ParameterHandle::from_engine(&engine);
        let mut targets = handle.reader();
        let (_event_producer, mut event_queue) = RingBuffer::<ScheduledEvent>::new(4);
        let mut replacements = None;
        let mut retired = None;
        let mut scratch = [0.0_f64; 4];
        let status = OutputStatus::default();
        let mut data = [0.0_f32; 8];

        assert_no_alloc(|| {
            render_with_plans_and_input(
                &mut engine,
                &mut event_queue,
                &mut targets,
                &mut replacements,
                &mut retired,
                &mut scratch,
                &status,
                Some(&mut input),
                &mut data,
            );
        });
        assert_eq!(status.errors(), 0);
        assert_eq!(status.input_underruns(), 0);
        for (index, expected) in expected.iter().enumerate() {
            assert!(
                (f64::from(data[index]) - expected).abs() < 1e-6,
                "frame {index}: {}",
                data[index]
            );
        }
    }

    fn render_duplex_output(rate: f64, max_block: usize, blocks: &[usize]) -> Vec<f64> {
        let mut builder = EngineBuilder::new(rate, max_block, 1, 1).unwrap();
        let gain = builder.add(
            NodeKey::new(1),
            Box::new(Gain::new(1, 1.0).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::input(0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let mut engine = builder.build().unwrap();

        let frames: usize = blocks.iter().sum();
        let (mut producer, consumer) = RingBuffer::<f64>::new(frames + 1);
        let input: Vec<f64> = (0..frames)
            .map(|index| ((index as f64) * 0.05).sin() * 0.5)
            .collect();
        for sample in &input {
            producer.push(*sample).unwrap();
        }
        let mut feed = InputFeed::new(consumer, 1, max_block);

        let handle = ParameterHandle::from_engine(&engine);
        let mut targets = handle.reader();
        let (_event_producer, mut event_queue) = RingBuffer::<ScheduledEvent>::new(4);
        let mut replacements = None;
        let mut retired = None;
        let mut scratch = vec![0.0_f64; max_block];
        let status = OutputStatus::default();
        let mut data = vec![0.0_f32; frames];
        let mut start = 0;
        for &count in blocks {
            let end = start + count;
            render_with_plans_and_input(
                &mut engine,
                &mut event_queue,
                &mut targets,
                &mut replacements,
                &mut retired,
                &mut scratch,
                &status,
                Some(&mut feed),
                &mut data[start..end],
            );
            start = end;
        }
        assert_eq!(status.errors(), 0);
        assert_eq!(status.input_underruns(), 0);
        data.into_iter().map(f64::from).collect()
    }

    #[test]
    fn a_full_duplex_render_is_partition_invariant_at_every_rate() {
        for rate in [44_100.0, 48_000.0, 96_000.0] {
            let direct = render_duplex_output(rate, 1_024, &[1_024]);
            let split = render_duplex_output(rate, 64, &[64; 16]);
            assert_eq!(direct.len(), split.len());
            for (frame, (left, right)) in direct.iter().zip(&split).enumerate() {
                assert_eq!(
                    left.to_bits(),
                    right.to_bits(),
                    "rate {rate}, frame {frame}: {left} != {right}"
                );
            }
        }
    }

    #[test]
    fn a_long_full_duplex_callback_run_allocates_nothing() {
        let mut builder = EngineBuilder::new(48_000.0, 64, 1, 1).unwrap();
        let gain = builder.add(
            NodeKey::new(1),
            Box::new(Gain::new(1, 1.0).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::input(0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let mut engine = builder.build().unwrap();

        let (mut producer, consumer) = RingBuffer::<f64>::new(1_024);
        for index in 0..1_024 {
            producer.push((index as f64 * 0.01).sin() * 0.5).unwrap();
        }
        let mut feed = InputFeed::new(consumer, 1, 64);
        let handle = ParameterHandle::from_engine(&engine);
        let mut targets = handle.reader();
        let (_event_producer, mut event_queue) = RingBuffer::<ScheduledEvent>::new(4);
        let mut replacements = None;
        let mut retired = None;
        let mut scratch = [0.0_f64; 64];
        let status = OutputStatus::default();
        let mut data = [0.0_f32; 64];
        const CALLBACKS: u64 = 2_000;

        assert_no_alloc(|| {
            for _ in 0..CALLBACKS {
                render_with_plans_and_input(
                    &mut engine,
                    &mut event_queue,
                    &mut targets,
                    &mut replacements,
                    &mut retired,
                    &mut scratch,
                    &status,
                    Some(&mut feed),
                    &mut data,
                );
            }
        });
        assert_eq!(status.errors(), 0);
        assert_eq!(status.callbacks(), CALLBACKS);
        assert_eq!(status.frames(), CALLBACKS * 64);
        assert_eq!(status.input_underruns(), CALLBACKS * 64 - 1_024);
        assert!(data.iter().all(|sample| sample.is_finite()));
    }

    #[test]
    fn a_scheduled_event_survives_the_callback_partition() {
        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let sine = builder.add(NodeKey::new(1), Box::new(Sine::new(1, 440.0)));
        let gain = builder.add(
            NodeKey::new(2),
            Box::new(Gain::new(1, 1.0).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let mut engine = builder.build().unwrap();

        let (mut producer, mut queue) = RingBuffer::<ScheduledEvent>::new(4);
        producer
            .push(ScheduledEvent::new(NodeKey::new(2), GAIN, 10, 0.25))
            .unwrap();
        let handle = ParameterHandle::from_engine(&engine);
        let mut targets = handle.reader();
        let mut scratch = [0.0_f64; 8];
        let status = OutputStatus::default();
        let mut data = [0.0_f32; 1024];

        render(
            &mut engine,
            &mut queue,
            &mut targets,
            &mut scratch,
            &status,
            &mut data,
        );

        assert_eq!(status.errors(), 0);
        assert_eq!(status.dropped_events(), 0);
        assert_eq!(
            engine.parameter_value(NodeKey::new(2), GAIN),
            Some(0.25),
            "the callback must submit the event once and the engine retain it"
        );
    }

    #[test]
    fn a_future_event_survives_a_callback_boundary() {
        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let sine = builder.add(NodeKey::new(1), Box::new(Sine::new(1, 440.0)));
        let gain = builder.add(
            NodeKey::new(2),
            Box::new(Gain::new(1, 1.0).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let mut engine = builder.build().unwrap();

        let (mut producer, mut queue) = RingBuffer::<ScheduledEvent>::new(4);
        producer
            .push(ScheduledEvent::new(NodeKey::new(2), GAIN, 1_030, 0.25))
            .unwrap();
        let handle = ParameterHandle::from_engine(&engine);
        let mut targets = handle.reader();
        let mut scratch = [0.0_f64; 8];
        let status = OutputStatus::default();
        let mut data = [0.0_f32; 1024];

        render(
            &mut engine,
            &mut queue,
            &mut targets,
            &mut scratch,
            &status,
            &mut data,
        );
        assert_eq!(engine.parameter_value(NodeKey::new(2), GAIN), Some(1.0));

        render(
            &mut engine,
            &mut queue,
            &mut targets,
            &mut scratch,
            &status,
            &mut data,
        );
        assert_eq!(status.errors(), 0);
        assert_eq!(status.dropped_events(), 0);
        assert_eq!(
            engine.parameter_value(NodeKey::new(2), GAIN),
            Some(0.25),
            "the event was for the second callback, not the first"
        );
    }

    #[test]
    fn a_late_event_is_counted_on_the_status() {
        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let sine = builder.add(NodeKey::new(1), Box::new(Sine::new(1, 440.0)));
        let gain = builder.add(
            NodeKey::new(2),
            Box::new(Gain::new(1, 1.0).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let mut engine = builder.build().unwrap();

        let (mut producer, mut queue) = RingBuffer::<ScheduledEvent>::new(4);
        let handle = ParameterHandle::from_engine(&engine);
        let mut targets = handle.reader();
        let mut scratch = [0.0_f64; 8];
        let status = OutputStatus::default();
        let mut data = [0.0_f32; 1024];

        render(
            &mut engine,
            &mut queue,
            &mut targets,
            &mut scratch,
            &status,
            &mut data,
        );
        producer
            .push(ScheduledEvent::new(NodeKey::new(2), GAIN, 0, 0.25))
            .unwrap();
        render(
            &mut engine,
            &mut queue,
            &mut targets,
            &mut scratch,
            &status,
            &mut data,
        );

        assert_eq!(status.dropped_events(), 1);
        assert_eq!(engine.parameter_value(NodeKey::new(2), GAIN), Some(1.0));
    }

    #[test]
    fn a_full_event_queue_is_counted_as_dropped() {
        let mut builder = EngineBuilder::new(48_000.0, 64, 0, 1).unwrap();
        let sine = builder.add(NodeKey::new(1), Box::new(Sine::new(1, 440.0)));
        let gain = builder.add(NodeKey::new(2), Box::new(Gain::new(1, 0.25)));
        builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let engine = builder.build().unwrap();

        let parameters = ParameterHandle::from_engine(&engine);
        let (producer, _consumer) = RingBuffer::<ScheduledEvent>::new(1);
        let (replacement_producer, _replacement_consumer) = RingBuffer::<Replacement>::new(1);
        let (_retired_producer, retired_consumer) = RingBuffer::<GraphPlan>::new(1);
        let status = Arc::new(OutputStatus::default());
        let handle = OutputHandle {
            events: Arc::new(Mutex::new(producer)),
            replacements: Arc::new(Mutex::new(replacement_producer)),
            retired: Arc::new(Mutex::new(retired_consumer)),
            parameters,
            status: Arc::clone(&status),
            info: OutputInfo {
                device: String::new(),
                sample_rate: 48_000,
                channels: 1,
                sample_format: String::new(),
                buffer_frames: None,
            },
        };
        let event = ScheduledEvent::new(NodeKey::new(2), GAIN, 0, 0.5);

        assert!(handle.send_event(event));
        assert!(!handle.send_event(event));
        assert_eq!(status.dropped_events(), 1);
    }

    fn callback_plan(gain_value: f64, max_block: usize) -> GraphPlan {
        let mut builder = EngineBuilder::new(48_000.0, max_block, 0, 1).unwrap();
        let sine = builder.add(NodeKey::new(1), Box::new(Sine::new(1, 440.0)));
        let gain = builder.add(
            NodeKey::new(2),
            Box::new(Gain::new(1, gain_value).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        builder.build_plan().unwrap()
    }

    fn callback_engine() -> Engine {
        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let sine = builder.add(NodeKey::new(1), Box::new(Sine::new(1, 440.0)));
        let gain = builder.add(
            NodeKey::new(2),
            Box::new(Gain::new(1, 0.5).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        builder.build().unwrap()
    }

    #[test]
    fn the_callback_installs_a_plan_and_returns_the_old_one_on_the_next_callback() {
        let mut engine = callback_engine();
        let parameters = ParameterHandle::from_engine(&engine);
        let mut targets = parameters.reader();
        let (_event_producer, mut event_queue) = RingBuffer::<ScheduledEvent>::new(4);
        let (mut replacement_producer, replacement_consumer) = RingBuffer::<Replacement>::new(1);
        let (retired_producer, mut retired_consumer) = RingBuffer::<GraphPlan>::new(1);
        let status = OutputStatus::default();
        let plan = callback_plan(0.0, 8);
        assert!(parameters.register_plan(&plan));
        assert!(parameters.set(NodeKey::new(2), GAIN, 0.25));
        replacement_producer
            .push(Replacement {
                plan,
                options: InstallOptions::cut_fresh(),
            })
            .unwrap();
        let mut replacements = Some(replacement_consumer);
        let mut retired = Some(retired_producer);
        let mut scratch = [0.0_f64; 8];
        let mut data = [0.0_f32; 1024];

        render_with_plans(
            &mut engine,
            &mut event_queue,
            &mut targets,
            &mut replacements,
            &mut retired,
            &mut scratch,
            &status,
            &mut data,
        );
        assert_eq!(status.installed_plans(), 1);
        assert_eq!(status.rejected_plans(), 0);
        assert_eq!(engine.parameter_value(NodeKey::new(2), GAIN), Some(0.25));
        assert!(retired_consumer.is_empty());

        render_with_plans(
            &mut engine,
            &mut event_queue,
            &mut targets,
            &mut replacements,
            &mut retired,
            &mut scratch,
            &status,
            &mut data,
        );
        assert_eq!(status.installed_plans(), 1);
        assert!(retired_consumer.pop().is_ok());
    }

    #[test]
    fn a_shape_mismatched_replacement_is_reported_and_returned() {
        let mut engine = callback_engine();
        let parameters = ParameterHandle::from_engine(&engine);
        let mut targets = parameters.reader();
        let (_event_producer, mut event_queue) = RingBuffer::<ScheduledEvent>::new(4);
        let (mut replacement_producer, replacement_consumer) = RingBuffer::<Replacement>::new(1);
        let (retired_producer, mut retired_consumer) = RingBuffer::<GraphPlan>::new(1);
        let status = OutputStatus::default();
        let plan = callback_plan(0.0, 4);
        replacement_producer
            .push(Replacement {
                plan,
                options: InstallOptions::cut_fresh(),
            })
            .unwrap();
        let mut replacements = Some(replacement_consumer);
        let mut retired = Some(retired_producer);
        let mut scratch = [0.0_f64; 8];
        let mut data = [0.0_f32; 1024];
        render_with_plans(
            &mut engine,
            &mut event_queue,
            &mut targets,
            &mut replacements,
            &mut retired,
            &mut scratch,
            &status,
            &mut data,
        );
        assert_eq!(status.installed_plans(), 0);
        assert_eq!(status.rejected_plans(), 1);
        assert!(retired_consumer.pop().is_ok());
        assert_eq!(engine.node_count(), 2);
    }

    #[test]
    fn the_control_install_publishes_and_returns_a_plan_when_the_queue_is_full() {
        let engine = callback_engine();
        let parameters = ParameterHandle::from_engine(&engine);
        let (event_producer, _event_consumer) = RingBuffer::<ScheduledEvent>::new(1);
        let (replacement_producer, _replacement_consumer) = RingBuffer::<Replacement>::new(1);
        let (mut retired_producer, retired_consumer) = RingBuffer::<GraphPlan>::new(1);
        let status = Arc::new(OutputStatus::default());
        let handle = OutputHandle {
            events: Arc::new(Mutex::new(event_producer)),
            replacements: Arc::new(Mutex::new(replacement_producer)),
            retired: Arc::new(Mutex::new(retired_consumer)),
            parameters,
            status: Arc::clone(&status),
            info: OutputInfo {
                device: String::new(),
                sample_rate: 48_000,
                channels: 1,
                sample_format: String::new(),
                buffer_frames: None,
            },
        };
        assert!(
            handle
                .install_plan(callback_plan(0.0, 8), InstallOptions::cut_fresh())
                .is_ok()
        );
        let (returned, error) = handle
            .install_plan(callback_plan(0.1, 8), InstallOptions::cut_fresh())
            .unwrap_err();
        assert_eq!(error, PublishError::ReplacementQueueFull);
        assert_eq!(returned.node_count(), 2);
        assert_eq!(handle.reclaim_retired(), 0);

        retired_producer.push(callback_plan(0.2, 8)).unwrap();
        assert_eq!(handle.reclaim_retired(), 1);
    }

    #[test]
    fn the_callback_install_and_return_path_allocates_nothing() {
        let mut engine = callback_engine();
        let parameters = ParameterHandle::from_engine(&engine);
        let mut targets = parameters.reader();
        let (_event_producer, mut event_queue) = RingBuffer::<ScheduledEvent>::new(4);
        let (mut replacement_producer, replacement_consumer) = RingBuffer::<Replacement>::new(1);
        let (retired_producer, _retired_consumer) = RingBuffer::<GraphPlan>::new(1);
        let status = OutputStatus::default();
        let plan = callback_plan(0.0, 8);
        assert!(parameters.register_plan(&plan));
        replacement_producer
            .push(Replacement {
                plan,
                options: InstallOptions::cut_fresh(),
            })
            .unwrap();
        let mut replacements = Some(replacement_consumer);
        let mut retired = Some(retired_producer);
        let mut scratch = [0.0_f64; 8];
        let mut data = [0.0_f32; 1024];

        assert_no_alloc(|| {
            for _ in 0..2 {
                render_with_plans(
                    &mut engine,
                    &mut event_queue,
                    &mut targets,
                    &mut replacements,
                    &mut retired,
                    &mut scratch,
                    &status,
                    &mut data,
                );
            }
        });
        assert_eq!(status.installed_plans(), 1);
    }

    #[test]
    fn engine_shape_is_checked_before_a_device_is_opened() {
        let mut builder = EngineBuilder::new(44_100.0, 64, 0, 1).unwrap();
        let sine = builder.add(NodeKey::new(1), Box::new(vn_audio::Sine::new(1, 440.0)));
        let gain = builder.add(NodeKey::new(2), Box::new(Gain::new(1, 0.25)));
        builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let engine = builder.build().unwrap();
        assert_eq!(
            Output::start(
                Request {
                    device: DeviceSelection::Default,
                    sample_rate: 48_000,
                    buffer_frames: None,
                },
                engine
            )
            .unwrap_err(),
            Error::EngineSampleRate {
                engine: 44_100.0,
                requested: 48_000
            }
        );
    }

    #[test]
    fn an_empty_output_tap_is_refused_before_device_work() {
        let mut builder = EngineBuilder::new(48_000.0, 64, 0, 1).unwrap();
        let sine = builder.add(NodeKey::new(1), Box::new(vn_audio::Sine::new(1, 440.0)));
        builder.connect_output(0, Source::node(sine, 0)).unwrap();
        let engine = builder.build().unwrap();
        assert!(matches!(
            Output::start_with_tap(
                Request {
                    device: DeviceSelection::Default,
                    sample_rate: 48_000,
                    buffer_frames: None,
                },
                engine,
                Some(0),
            ),
            Err(Error::InvalidTapFrames(0))
        ));
    }

    #[test]
    fn an_input_engine_is_refused_before_device_work() {
        let mut builder = EngineBuilder::new(48_000.0, 64, 1, 1).unwrap();
        let gain = builder.add(NodeKey::new(2), Box::new(Gain::new(1, 0.25)));
        builder.connect(gain, 0, Source::input(0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let engine = builder.build().unwrap();
        assert_eq!(
            Output::start(
                Request {
                    device: DeviceSelection::Default,
                    sample_rate: 48_000,
                    buffer_frames: None,
                },
                engine
            )
            .unwrap_err(),
            Error::EngineHasInputChannels(1)
        );
    }
}
