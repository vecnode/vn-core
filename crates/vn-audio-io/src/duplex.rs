//! Full-duplex streams: one output callback owns the engine and one input callback feeds it.
//!
//! The two cpal streams are separate and their `StreamInstant` origins are not guaranteed to be
//! shared. The output callback's frame clock is therefore the engine timeline; input reaches the
//! engine through a bounded, preallocated sample ring, and the two streams' timestamps are
//! recorded as separate observations. The adapter never subtracts one stream's instant from the
//! other's.

use std::cmp::Ordering as CmpOrdering;
use std::fmt;
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{
    BufferSize, Device, FromSample, SampleFormat, SizedSample, Stream, StreamConfig, SupportedStreamConfig,
    SupportedStreamConfigRange,
};
use rtrb::{Producer, RingBuffer};
use vn_audio::{Engine, GraphPlan, InstallOptions, ParameterId, ScheduledEvent};

use crate::device::DeviceSelection;
use crate::error::{Error, PublishError, StreamError, StreamFailure, StreamSource};
use crate::output::{
    InputFeed, OutputHandle, OutputInfo, OutputStreamParts, QUEUE_CAPACITY, REPLACEMENT_CAPACITY,
    RETIRED_CAPACITY, Replacement, instant_nanos, open_output_stream, select_config, select_device,
};
use crate::status::OutputStatus;
use crate::targets::ParameterHandle;

/// The device, rate, buffer and ring size for one full-duplex stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplexRequest {
    /// How to choose the device. The input stream opens on the same device.
    pub device: DeviceSelection,
    /// The sample rate the engine was prepared for. Both streams use it.
    pub sample_rate: u32,
    /// A fixed callback buffer size, or `None` for the host's default. Both streams use it.
    pub buffer_frames: Option<u32>,
    /// Frames per channel the input ring holds. `None` uses four prepared engine blocks.
    pub input_ring_frames: Option<u32>,
}

/// The negotiated input format, as the control side sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputInfo {
    /// The device that was opened.
    pub device: String,
    /// The requested and prepared sample rate.
    pub sample_rate: u32,
    /// The number of interleaved input channels.
    pub channels: usize,
    /// The cpal sample format the device accepted for capture.
    pub sample_format: String,
    /// The backend's current estimate of frames per input callback, when it can report one.
    pub buffer_frames: Option<u32>,
}

/// What the adapter knows about the relation between the input and output stream clocks.
///
/// The two cpal streams do not guarantee a shared `StreamInstant` origin. A report never
/// infers one: it starts at [`ClockRelation::Unmeasured`] and only a backend-verified shared
/// origin or a recorded calibration may replace it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockRelation {
    /// The stream origins have not been verified as shared; do not subtract them.
    Unmeasured,
}

/// The negotiated formats, ring size and clock state of a full-duplex stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplexInfo {
    /// The output stream's negotiated format.
    pub output: OutputInfo,
    /// The input stream's negotiated format.
    pub input: InputInfo,
    /// The input ring capacity in frames per channel.
    pub input_ring_frames: usize,
    /// What is known about the relation between the two stream clocks.
    pub clock_relation: ClockRelation,
}

/// A control-side handle to a running full-duplex stream.
///
/// It delegates the control surface to the output side: targets, scheduled events, plan install
/// and retired-plan reclaim. The shared [`OutputStatus`] also carries the input counters and
/// per-stream timing observations.
#[derive(Clone)]
pub struct DuplexHandle {
    output: OutputHandle,
    info: DuplexInfo,
}

impl fmt::Debug for DuplexHandle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DuplexHandle")
            .field("info", &self.info)
            .field("status", &self.output.status())
            .finish()
    }
}

impl DuplexHandle {
    /// Queue one scheduled parameter event for the audio callback.
    ///
    /// This is the same best-effort path as [`OutputHandle::send_event`]; a full queue is
    /// counted and returns `false`.
    #[must_use]
    pub fn send_event(&self, event: ScheduledEvent) -> bool {
        self.output.send_event(event)
    }

    /// Publish a parameter target for the next block.
    ///
    /// This is the same lossless rail as [`OutputHandle::set_parameter`].
    #[must_use]
    pub fn set_parameter(&self, node: vn_audio::NodeKey, parameter: ParameterId, value: f64) -> bool {
        self.output.set_parameter(node, parameter, value)
    }

    /// Publish a prepared graph for the audio callback to install at a block boundary.
    ///
    /// This is the same bounded handoff as [`OutputHandle::install_plan`].
    ///
    /// # Errors
    ///
    /// Returns the plan with [`PublishError`] under the same conditions as
    /// [`OutputHandle::install_plan`].
    // The error carries the rejected plan back to its owner instead of dropping it; boxing it
    // would allocate on the publish path. The large error stays for that ownership reason.
    #[allow(clippy::result_large_err)]
    pub fn install_plan(
        &self,
        plan: GraphPlan,
        options: InstallOptions,
    ) -> Result<(), (GraphPlan, PublishError)> {
        self.output.install_plan(plan, options)
    }

    /// Drain retired plans the callback returned, freeing them on this thread.
    #[must_use]
    pub fn reclaim_retired(&self) -> usize {
        self.output.reclaim_retired()
    }

    /// The live output and input counters.
    #[must_use]
    pub fn status(&self) -> &OutputStatus {
        self.output.status()
    }

    /// The negotiated formats and ring size of both streams.
    #[must_use]
    pub fn info(&self) -> &DuplexInfo {
        &self.info
    }

    /// The output stream's negotiated format.
    #[must_use]
    pub fn output_info(&self) -> &OutputInfo {
        &self.info.output
    }

    /// The input stream's negotiated format.
    #[must_use]
    pub fn input_info(&self) -> &InputInfo {
        &self.info.input
    }

    /// The most recent classified stream error, if any.
    #[must_use]
    pub fn last_error(&self) -> Option<StreamFailure> {
        self.output.last_error()
    }

    /// A typed stream error that suggests a control-side stop and rebuild.
    ///
    /// When this returns `Some`, the control side should drop its [`Duplex`] (which stops both
    /// callbacks) and build a new engine and stream. Neither callback opens a device.
    #[must_use]
    pub fn recovery_needed(&self) -> Option<StreamFailure> {
        self.output.recovery_needed()
    }
}

/// A running full-duplex stream. Dropping it stops both device callbacks.
///
/// The streams are created on a control thread and stay on that thread; the handle is what goes
/// anywhere else. Dropping on the thread that created it is the usual contract for cpal streams.
pub struct Duplex {
    _input: Stream,
    _output: Stream,
    handle: DuplexHandle,
    request: DuplexRequest,
}

impl fmt::Debug for Duplex {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Duplex")
            .field("info", self.handle.info())
            .field("status", self.handle.status())
            .finish()
    }
}

impl Duplex {
    /// Open an input and an output stream on one device and start them with `engine`.
    ///
    /// The engine must have at least one input channel and one output channel, must be prepared
    /// for `request.sample_rate`, and its input and output channel counts are negotiated
    /// separately with the device. The output callback owns the engine; the input callback feeds
    /// a bounded ring whose default capacity is four prepared blocks. A short input block is
    /// zero-filled and counted; an input overrun drops the newest frame and counts it. Both
    /// callbacks record their own callback and capture/playback instants as separate
    /// observations.
    ///
    /// # Errors
    ///
    /// The engine's shape and the request are checked before any device opens. A missing device,
    /// an unsupported input or output config, an unhandled sample format and a refused stream
    /// are typed [`Error`] variants. Stream errors after this returns are counted on the handle.
    pub fn start(request: DuplexRequest, engine: Engine) -> Result<Self, Error> {
        if request.sample_rate == 0 {
            return Err(Error::InvalidSampleRate(0));
        }
        if let Some(0) = request.buffer_frames {
            return Err(Error::InvalidBufferFrames(0));
        }
        if engine.input_channels() == 0 {
            return Err(Error::EngineHasNoInputChannels);
        }
        if u16::try_from(engine.input_channels()).is_err() {
            return Err(Error::InvalidInputChannelCount(engine.input_channels()));
        }
        let output_channels = engine.output_channels();
        if output_channels == 0 || u16::try_from(output_channels).is_err() {
            return Err(Error::InvalidChannelCount(output_channels));
        }
        if (engine.sample_rate() - f64::from(request.sample_rate)).abs() > 1e-6 {
            return Err(Error::EngineSampleRate {
                engine: engine.sample_rate(),
                requested: request.sample_rate,
            });
        }
        let max_block = engine.max_block_frames().max(1);
        let input_ring_frames = match request.input_ring_frames {
            Some(frames) => {
                let requested = usize::try_from(frames).unwrap_or(usize::MAX);
                if requested < max_block {
                    return Err(Error::InvalidInputRingFrames {
                        frames,
                        minimum: max_block,
                    });
                }
                requested
            }
            None => max_block.saturating_mul(4),
        };
        let input_channels = engine.input_channels();
        let ring_samples = input_ring_frames
            .checked_mul(input_channels)
            .ok_or(Error::InputRingOverflow {
                frames: input_ring_frames,
                channels: input_channels,
            })?;
        input_channels
            .checked_mul(max_block)
            .ok_or(Error::InputBufferOverflow {
                frames: max_block,
                channels: input_channels,
            })?;

        let host = cpal::default_host();
        let device = select_device(&host, &request.device)?;
        let output_selected = select_config(&device, output_channels, request.sample_rate)?;
        let input_selected = select_input_config(&device, input_channels, request.sample_rate)?;
        let output_format = output_selected.sample_format();
        let input_format = input_selected.sample_format();
        let mut output_config = output_selected.config();
        let mut input_config = input_selected.config();
        let buffer_size = match request.buffer_frames {
            Some(frames) => BufferSize::Fixed(frames),
            None => BufferSize::Default,
        };
        output_config.buffer_size = buffer_size;
        input_config.buffer_size = buffer_size;

        let (event_producer, event_consumer) = RingBuffer::<ScheduledEvent>::new(QUEUE_CAPACITY);
        let (replacement_producer, replacement_consumer) =
            RingBuffer::<Replacement>::new(REPLACEMENT_CAPACITY);
        let (retired_producer, retired_consumer) = RingBuffer::<GraphPlan>::new(RETIRED_CAPACITY);
        let (input_producer, input_consumer) = RingBuffer::<f64>::new(ring_samples);
        let parameters = ParameterHandle::from_engine(&engine);
        let target_reader = parameters.reader();
        let status = Arc::new(OutputStatus::default());

        let input_stream = open_input_stream(
            input_format,
            &device,
            input_config,
            input_producer,
            input_channels,
            Arc::clone(&status),
        )?;
        let parts = OutputStreamParts {
            engine,
            queue: event_consumer,
            targets: target_reader,
            replacements: replacement_consumer,
            retired: retired_producer,
            status: Arc::clone(&status),
            input: Some(InputFeed::new(input_consumer, input_channels, max_block)),
            tap: None,
        };
        let output_stream = open_output_stream(output_format, &device, output_config, parts)?;

        input_stream
            .play()
            .map_err(|error| Error::StartInputStream(error.to_string()))?;
        output_stream
            .play()
            .map_err(|error| Error::StartStream(error.to_string()))?;

        let device_name = device.to_string();
        let info = DuplexInfo {
            output: OutputInfo {
                device: device_name.clone(),
                sample_rate: request.sample_rate,
                channels: output_channels,
                sample_format: format!("{output_format}"),
                buffer_frames: output_stream.buffer_size().ok(),
            },
            input: InputInfo {
                device: device_name,
                sample_rate: request.sample_rate,
                channels: input_channels,
                sample_format: format!("{input_format}"),
                buffer_frames: input_stream.buffer_size().ok(),
            },
            input_ring_frames,
            clock_relation: ClockRelation::Unmeasured,
        };
        let handle = DuplexHandle {
            output: OutputHandle {
                events: Arc::new(Mutex::new(event_producer)),
                replacements: Arc::new(Mutex::new(replacement_producer)),
                retired: Arc::new(Mutex::new(retired_consumer)),
                parameters,
                status,
                info: info.output.clone(),
            },
            info: info.clone(),
        };
        Ok(Self {
            _input: input_stream,
            _output: output_stream,
            handle,
            request,
        })
    }

    /// Stop both streams and open a replacement from the control side.
    ///
    /// Both old streams are dropped first, which stops their callbacks before the replacement
    /// opens. The caller supplies a fresh engine because the old one moved into the output
    /// callback. This is a control-side operation; neither callback opens a device. A control
    /// side that sees [`DuplexHandle::recovery_needed`] uses this after it has built the
    /// replacement engine.
    ///
    /// # Errors
    ///
    /// Returns the same typed errors as [`Duplex::start`] if the replacement cannot open. The old
    /// streams are already stopped in that case.
    pub fn restart(self, engine: Engine) -> Result<Self, Error> {
        let request = self.request.clone();
        drop(self);
        Self::start(request, engine)
    }

    /// A cloneable control handle for the running streams.
    #[must_use]
    pub fn handle(&self) -> DuplexHandle {
        self.handle.clone()
    }

    /// The negotiated formats and ring size of both streams.
    #[must_use]
    pub fn info(&self) -> &DuplexInfo {
        self.handle.info()
    }
}

pub(crate) fn select_input_config(
    device: &Device,
    channels: usize,
    sample_rate: u32,
) -> Result<SupportedStreamConfig, Error> {
    let requested_channels =
        u16::try_from(channels).map_err(|_| Error::InvalidInputChannelCount(channels))?;
    let configs = device
        .supported_input_configs()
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
        return Err(Error::UnsupportedInputConfig {
            channels,
            sample_rate,
        });
    };
    range
        .try_with_sample_rate(sample_rate)
        .ok_or(Error::UnsupportedInputConfig {
            channels,
            sample_rate,
        })
}

pub(crate) fn open_input_stream(
    format: SampleFormat,
    device: &Device,
    config: StreamConfig,
    producer: Producer<f64>,
    channels: usize,
    status: Arc<OutputStatus>,
) -> Result<Stream, Error> {
    match format {
        SampleFormat::F32 => build_input::<f32>(device, config, producer, channels, status),
        SampleFormat::F64 => build_input::<f64>(device, config, producer, channels, status),
        SampleFormat::I8 => build_input::<i8>(device, config, producer, channels, status),
        SampleFormat::I16 => build_input::<i16>(device, config, producer, channels, status),
        SampleFormat::I32 => build_input::<i32>(device, config, producer, channels, status),
        SampleFormat::I64 => build_input::<i64>(device, config, producer, channels, status),
        SampleFormat::U8 => build_input::<u8>(device, config, producer, channels, status),
        SampleFormat::U16 => build_input::<u16>(device, config, producer, channels, status),
        SampleFormat::U32 => build_input::<u32>(device, config, producer, channels, status),
        SampleFormat::U64 => build_input::<u64>(device, config, producer, channels, status),
        SampleFormat::I24 => build_input::<cpal::I24>(device, config, producer, channels, status),
        SampleFormat::U24 => build_input::<cpal::U24>(device, config, producer, channels, status),
        other => Err(Error::UnsupportedInputSampleFormat(format!("{other}"))),
    }
}

fn build_input<T>(
    device: &Device,
    config: StreamConfig,
    mut producer: Producer<f64>,
    channels: usize,
    status: Arc<OutputStatus>,
) -> Result<Stream, Error>
where
    T: cpal::SizedSample + Send + 'static,
    f64: FromSample<T>,
{
    let errors = Arc::clone(&status);
    device
        .build_input_stream::<T, _, _>(
            config,
            move |data, info| {
                crate::with_allocation_guard(|| {
                    let timing = info.timestamp();
                    status.store_input_timing(instant_nanos(timing.callback), instant_nanos(timing.capture));
                    push_frames::<T>(data, channels, &mut producer, &status);
                });
            },
            move |error| {
                crate::with_allocation_guard(|| {
                    errors.record_stream_error(StreamSource::Input, StreamError::from_cpal(error.kind()));
                });
            },
            None,
        )
        .map_err(|error| Error::BuildInputStream(error.to_string()))
}

fn push_frames<T>(data: &[T], channels: usize, producer: &mut Producer<f64>, status: &OutputStatus)
where
    T: SizedSample,
    f64: FromSample<T>,
{
    if channels == 0 || !data.len().is_multiple_of(channels) {
        status.record_input_error();
        return;
    }
    let frames = data.len() / channels;
    if frames == 0 {
        return;
    }
    status.record_input_frames(frames as u64);
    status.record_input_callback();
    let mut dropped = 0_u64;
    for frame in 0..frames {
        if producer.slots() < channels {
            dropped = (frames - frame) as u64;
            break;
        }
        for channel in 0..channels {
            let raw = data[frame * channels + channel];
            let value = f64::from_sample_(raw);
            let value = if value.is_finite() { value } else { 0.0 };
            // The slot check above covers the whole frame, so this push cannot fail in practice.
            let _ = producer.push(value);
        }
    }
    if dropped > 0 {
        status.record_input_overruns(dropped);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use assert_no_alloc::assert_no_alloc;
    use vn_audio::EngineBuilder;

    fn fill(input: &mut InputFeed, frames: usize, max_block: usize) -> (Vec<Vec<f64>>, u64) {
        let (block, underruns) = input.fill_block(frames, max_block);
        let mut output = vec![vec![0.0; frames]; block.channels()];
        for (channel, samples) in output.iter_mut().enumerate() {
            if let Some(source) = block.channel(channel) {
                samples.copy_from_slice(&source[..frames]);
            }
        }
        (output, underruns)
    }

    #[test]
    fn an_input_overrun_drops_the_newest_frames_and_counts_them() {
        let (mut producer, consumer) = RingBuffer::<f64>::new(4);
        let status = OutputStatus::default();
        let data = [0.25_f32, -0.25, 0.5, -0.5, 0.75, -0.75];
        push_frames(&data, 2, &mut producer, &status);
        assert_eq!(status.input_frames(), 3);
        assert_eq!(status.input_callbacks(), 1);
        assert_eq!(status.input_overruns(), 1);
        assert_eq!(status.input_errors(), 0);

        let mut input = InputFeed::new(consumer, 2, 2);
        let (frames, underruns) = fill(&mut input, 2, 2);
        assert_eq!(underruns, 0);
        assert!((frames[0][0] - 0.25).abs() < 1e-6);
        assert!((frames[1][0] + 0.25).abs() < 1e-6);
        assert!((frames[0][1] - 0.5).abs() < 1e-6);
        assert!((frames[1][1] + 0.5).abs() < 1e-6);
    }

    #[test]
    fn a_short_input_ring_zero_fills_and_counts_the_underrun() {
        let (mut producer, consumer) = RingBuffer::<f64>::new(4);
        let status = OutputStatus::default();
        push_frames(&[0.25_f32, -0.25], 2, &mut producer, &status);
        let mut input = InputFeed::new(consumer, 2, 2);
        let (frames, underruns) = fill(&mut input, 2, 2);
        assert_eq!(underruns, 1);
        assert!((frames[0][0] - 0.25).abs() < 1e-6);
        assert_eq!(frames[0][1], 0.0);
        assert!((frames[1][0] + 0.25).abs() < 1e-6);
        assert_eq!(frames[1][1], 0.0);
    }

    fn input_format_allocates_nothing<T>()
    where
        T: SizedSample + FromSample<f64> + Send + 'static,
        f64: FromSample<T>,
    {
        let (mut producer, _consumer) = RingBuffer::<f64>::new(16);
        let status = OutputStatus::default();
        let data = [T::from_sample_(0.25); 8];
        assert_no_alloc(|| {
            push_frames(&data, 2, &mut producer, &status);
        });
        assert_eq!(status.input_frames(), 4);
        assert_eq!(status.input_overruns(), 0);
        assert_eq!(status.input_errors(), 0);
    }

    #[test]
    fn every_handled_input_format_converts_without_allocating() {
        input_format_allocates_nothing::<f32>();
        input_format_allocates_nothing::<f64>();
        input_format_allocates_nothing::<i8>();
        input_format_allocates_nothing::<i16>();
        input_format_allocates_nothing::<i32>();
        input_format_allocates_nothing::<i64>();
        input_format_allocates_nothing::<u8>();
        input_format_allocates_nothing::<u16>();
        input_format_allocates_nothing::<u32>();
        input_format_allocates_nothing::<u64>();
        input_format_allocates_nothing::<cpal::I24>();
        input_format_allocates_nothing::<cpal::U24>();
    }

    #[test]
    fn a_saturated_input_ring_and_its_drain_allocate_nothing() {
        let (mut producer, consumer) = RingBuffer::<f64>::new(8);
        let status = OutputStatus::default();
        let data = [0.25_f32; 8];
        assert_no_alloc(|| {
            for _ in 0..10 {
                push_frames(&data, 1, &mut producer, &status);
            }
        });
        assert_eq!(status.input_frames(), 80);
        assert_eq!(status.input_overruns(), 72);
        assert_eq!(status.input_errors(), 0);

        let mut input = InputFeed::new(consumer, 1, 8);
        let mut underruns = 0_u64;
        assert_no_alloc(|| {
            for _ in 0..4 {
                let (block, missing) = input.fill_block(8, 8);
                let _ = block.frames();
                underruns += missing;
            }
        });
        assert_eq!(underruns, 24);
    }

    #[test]
    fn invalid_ring_sizes_and_output_only_engines_are_refused_before_device_work() {
        let mut builder = EngineBuilder::new(48_000.0, 8, 1, 1).unwrap();
        let gain = builder.add(vn_audio::NodeKey::new(1), Box::new(vn_audio::Gain::new(1, 1.0)));
        builder.connect(gain, 0, vn_audio::Source::input(0)).unwrap();
        builder
            .connect_output(0, vn_audio::Source::node(gain, 0))
            .unwrap();
        let engine = builder.build().unwrap();
        let request = |input_ring_frames| DuplexRequest {
            device: DeviceSelection::Default,
            sample_rate: 48_000,
            buffer_frames: None,
            input_ring_frames,
        };
        assert_eq!(
            Duplex::start(request(Some(4)), engine).unwrap_err(),
            Error::InvalidInputRingFrames {
                frames: 4,
                minimum: 8
            }
        );

        let mut builder = EngineBuilder::new(44_100.0, 8, 1, 1).unwrap();
        let gain = builder.add(vn_audio::NodeKey::new(1), Box::new(vn_audio::Gain::new(1, 1.0)));
        builder.connect(gain, 0, vn_audio::Source::input(0)).unwrap();
        builder
            .connect_output(0, vn_audio::Source::node(gain, 0))
            .unwrap();
        let engine = builder.build().unwrap();
        assert_eq!(
            Duplex::start(request(None), engine).unwrap_err(),
            Error::EngineSampleRate {
                engine: 44_100.0,
                requested: 48_000
            }
        );

        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let sine = builder.add(vn_audio::NodeKey::new(1), Box::new(vn_audio::Sine::new(1, 440.0)));
        builder
            .connect_output(0, vn_audio::Source::node(sine, 0))
            .unwrap();
        let engine = builder.build().unwrap();
        assert_eq!(
            Duplex::start(request(None), engine).unwrap_err(),
            Error::EngineHasNoInputChannels
        );
    }
}
