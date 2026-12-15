//! Opening one output stream, and the handle the control side keeps.

use std::cmp::Ordering as CmpOrdering;
use std::fmt;
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    BufferSize, Device, FromSample, Stream, StreamConfig, SupportedStreamConfig, SupportedStreamConfigRange,
};
use rtrb::{Consumer, Producer, RingBuffer};
use vn_audio::{Engine, InputBlock, NodeKey, OutputBlock, ParameterId, ScheduledEvent};

use crate::error::Error;
use crate::status::OutputStatus;
use crate::targets::{ParameterHandle, TargetReader};

/// How many scheduled events may wait for the callback.
const QUEUE_CAPACITY: usize = 256;

/// How many queued events one callback drains at most. The rest wait for the next callback;
/// the callback never spins or grows a buffer to catch up.
const MAX_CALLBACK_EVENTS: usize = 128;

/// The array initialiser for an event slot that is overwritten before it is read.
const SILENT_EVENT: ScheduledEvent =
    ScheduledEvent::new(NodeKey::new(u64::MAX), ParameterId::new(u16::MAX), u64::MAX, 0.0);

/// The device and format to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// An output device name from [`output_devices`](crate::output_devices); `None` takes the
    /// host's current default.
    pub device: Option<String>,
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
    events: Arc<Mutex<Producer<ScheduledEvent>>>,
    parameters: ParameterHandle,
    status: Arc<OutputStatus>,
    info: OutputInfo,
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
    /// Returns `false` for an unknown stable key or parameter, or for a non-finite value. An accepted
    /// target is kept in the lossless target rail and is independent of the event queue. A
    /// finite value outside the descriptor's editor range is accepted; the processor applies
    /// its own safety clamp.
    #[must_use]
    pub fn set_parameter(&self, node: NodeKey, parameter: ParameterId, value: f64) -> bool {
        self.parameters.set(node, parameter, value)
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
}

/// A running output stream. Dropping it stops the device callback.
///
/// The stream is created on a control thread and stays on that thread; the handle is what
/// goes anywhere else. Dropping on the thread that created it is the usual contract for a
/// cpal stream and is what the reference application's worker does.
pub struct Output {
    _stream: Stream,
    handle: OutputHandle,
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

        let host = cpal::default_host();
        let device = select_device(&host, request.device.as_deref())?;
        let selected = select_config(&device, channels, request.sample_rate)?;
        let format = selected.sample_format();
        let mut config = selected.config();
        config.buffer_size = match request.buffer_frames {
            Some(frames) => BufferSize::Fixed(frames),
            None => BufferSize::Default,
        };

        let (producer, consumer) = RingBuffer::<ScheduledEvent>::new(QUEUE_CAPACITY);
        let parameters = ParameterHandle::from_engine(&engine);
        let target_reader = parameters.reader();
        let status = Arc::new(OutputStatus::default());
        let stream = match format {
            cpal::SampleFormat::F32 => build::<f32>(
                &device,
                config,
                engine,
                consumer,
                target_reader,
                Arc::clone(&status),
            )?,
            cpal::SampleFormat::F64 => build::<f64>(
                &device,
                config,
                engine,
                consumer,
                target_reader,
                Arc::clone(&status),
            )?,
            cpal::SampleFormat::I8 => build::<i8>(
                &device,
                config,
                engine,
                consumer,
                target_reader,
                Arc::clone(&status),
            )?,
            cpal::SampleFormat::I16 => build::<i16>(
                &device,
                config,
                engine,
                consumer,
                target_reader,
                Arc::clone(&status),
            )?,
            cpal::SampleFormat::I32 => build::<i32>(
                &device,
                config,
                engine,
                consumer,
                target_reader,
                Arc::clone(&status),
            )?,
            cpal::SampleFormat::I64 => build::<i64>(
                &device,
                config,
                engine,
                consumer,
                target_reader,
                Arc::clone(&status),
            )?,
            cpal::SampleFormat::U8 => build::<u8>(
                &device,
                config,
                engine,
                consumer,
                target_reader,
                Arc::clone(&status),
            )?,
            cpal::SampleFormat::U16 => build::<u16>(
                &device,
                config,
                engine,
                consumer,
                target_reader,
                Arc::clone(&status),
            )?,
            cpal::SampleFormat::U32 => build::<u32>(
                &device,
                config,
                engine,
                consumer,
                target_reader,
                Arc::clone(&status),
            )?,
            cpal::SampleFormat::U64 => build::<u64>(
                &device,
                config,
                engine,
                consumer,
                target_reader,
                Arc::clone(&status),
            )?,
            cpal::SampleFormat::I24 => build::<cpal::I24>(
                &device,
                config,
                engine,
                consumer,
                target_reader,
                Arc::clone(&status),
            )?,
            cpal::SampleFormat::U24 => build::<cpal::U24>(
                &device,
                config,
                engine,
                consumer,
                target_reader,
                Arc::clone(&status),
            )?,
            other => return Err(Error::UnsupportedSampleFormat(format!("{other}"))),
        };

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
        Ok(Self {
            _stream: stream,
            handle: OutputHandle {
                events: Arc::new(Mutex::new(producer)),
                parameters,
                status,
                info,
            },
        })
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

fn select_device(host: &cpal::Host, wanted: Option<&str>) -> Result<Device, Error> {
    if let Some(name) = wanted {
        let devices = host
            .output_devices()
            .map_err(|error| Error::DeviceQuery(error.to_string()))?;
        for device in devices {
            if device.to_string() == name {
                return Ok(device);
            }
        }
        Err(Error::UnknownDevice(name.to_owned()))
    } else {
        host.default_output_device().ok_or(Error::NoOutputDevice)
    }
}

fn select_config(device: &Device, channels: usize, sample_rate: u32) -> Result<SupportedStreamConfig, Error> {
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

fn build<T>(
    device: &Device,
    config: StreamConfig,
    mut engine: Engine,
    mut queue: Consumer<ScheduledEvent>,
    mut targets: TargetReader,
    status: Arc<OutputStatus>,
) -> Result<Stream, Error>
where
    T: cpal::SizedSample + FromSample<f64> + Send + 'static,
{
    let channels = engine.output_channels();
    let max_block = engine.max_block_frames();
    let length = channels
        .checked_mul(max_block)
        .ok_or_else(|| Error::BuildStream("the engine's output buffer size overflows".to_owned()))?;
    let mut scratch = vec![0.0_f64; length];
    let errors = Arc::clone(&status);
    device
        .build_output_stream::<T, _, _>(
            config,
            move |data, _info| {
                render(&mut engine, &mut queue, &mut targets, &mut scratch, &status, data);
            },
            move |_error| errors.record_error(),
            None,
        )
        .map_err(|error| Error::BuildStream(error.to_string()))
}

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

    let mut drained = [SILENT_EVENT; MAX_CALLBACK_EVENTS];
    let mut drained_count = 0_usize;
    while drained_count < MAX_CALLBACK_EVENTS {
        let Ok(event) = queue.pop() else {
            break;
        };
        drained[drained_count] = event;
        drained_count += 1;
    }

    let dropped_before = engine.dropped_events();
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
        let result = engine.process_with_targets(
            InputBlock::empty(chunk_frames),
            OutputBlock::new(&mut scratch[..], channels, max_block, chunk_frames),
            block_events,
            targets.prepare(),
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
        started = chunk_end;
    }
    status.record_dropped_events(engine.dropped_events().saturating_sub(dropped_before));

    status.store_peaks(peak, left_peak, right_peak, clipped);
    status.record_callback(frames as u64);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::targets::ParameterHandle;
    use assert_no_alloc::assert_no_alloc;
    use vn_audio::{EngineBuilder, FREQUENCY, GAIN, Gain, NodeKey, Sine, Source};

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
        let status = Arc::new(OutputStatus::default());
        let handle = OutputHandle {
            events: Arc::new(Mutex::new(producer)),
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
        let status = Arc::new(OutputStatus::default());
        let handle = OutputHandle {
            events: Arc::new(Mutex::new(producer)),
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
                    device: None,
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
    fn an_input_engine_is_refused_before_device_work() {
        let mut builder = EngineBuilder::new(48_000.0, 64, 1, 1).unwrap();
        let gain = builder.add(NodeKey::new(2), Box::new(Gain::new(1, 0.25)));
        builder.connect(gain, 0, Source::input(0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let engine = builder.build().unwrap();
        assert_eq!(
            Output::start(
                Request {
                    device: None,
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
