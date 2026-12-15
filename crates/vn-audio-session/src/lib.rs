//! Control-side file playback/session composition for the audio adapters.
//!
//! A session wires a bounded file source through an optional rate adapter and an engine to a
//! device stream. The file decoder, rate adapter and decoder work are control-side; the audio
//! callback only renders the engine and reads its bounded ring. Declared engine and adapter
//! latency are kept separate from any measured device round trip.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![allow(unreachable_pub)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use std::fmt;

use vn_audio::{EngineBuilder, GraphError, NodeKey, Source};
use vn_audio_file::{AudioDecoder, AudioSpec, Error as FileError, FileSource, FileSourceHandle};
use vn_audio_io::{Error as DeviceError, LatencyReport, Output, Request};
use vn_audio_rate::{RateAdapter, RateError, RateProfile, RateReport};

/// Everything a session can refuse before or during playback.
#[derive(Debug)]
pub enum SessionError {
    /// The file adapter refused the stream or a block.
    File(FileError),
    /// The rate adapter refused construction or a block.
    Rate(RateError),
    /// The device layer refused the stream or a request.
    Device(DeviceError),
    /// The engine builder refused the graph.
    Graph(GraphError),
    /// A sample rate differed and no explicit rate profile was supplied.
    RateRequired {
        /// The file's rate.
        file_rate: u32,
        /// The device/engine rate.
        device_rate: u32,
    },
    /// Rate conversion needs a known total frame count to bound the playback.
    UnknownFrames,
    /// A block/ring size was zero.
    InvalidSize {
        /// What was invalid.
        what: &'static str,
        /// The value.
        value: usize,
    },
    /// The source ring cannot hold one maximum output block of the rate adapter.
    RingTooSmall {
        /// Frames the ring can hold.
        available: usize,
        /// Frames one rate block can produce at most.
        required: usize,
    },
    /// The source ring accepted fewer frames than the producer had already decoded.
    ShortPush {
        /// Frames produced this call.
        expected: usize,
        /// Frames accepted by the ring.
        accepted: usize,
    },
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(error) => write!(f, "file adapter: {error}"),
            Self::Rate(error) => write!(f, "rate adapter: {error}"),
            Self::Device(error) => write!(f, "device layer: {error}"),
            Self::Graph(error) => write!(f, "engine graph: {error}"),
            Self::RateRequired {
                file_rate,
                device_rate,
            } => write!(
                f,
                "file rate {file_rate} Hz differs from device rate {device_rate} Hz; choose a rate profile"
            ),
            Self::UnknownFrames => {
                write!(f, "rate conversion needs the decoder's total frame count")
            }
            Self::InvalidSize { what, value } => write!(f, "{what} must be greater than zero (got {value})"),
            Self::RingTooSmall { available, required } => write!(
                f,
                "source ring has {available} free frames but one rate block needs {required}"
            ),
            Self::ShortPush { expected, accepted } => {
                write!(f, "source ring accepted {accepted} of {expected} produced frames")
            }
        }
    }
}

impl std::error::Error for SessionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::File(error) => Some(error),
            Self::Rate(error) => Some(error),
            Self::Device(error) => Some(error),
            Self::Graph(error) => Some(error),
            _ => None,
        }
    }
}

impl From<FileError> for SessionError {
    fn from(error: FileError) -> Self {
        Self::File(error)
    }
}

impl From<RateError> for SessionError {
    fn from(error: RateError) -> Self {
        Self::Rate(error)
    }
}

impl From<DeviceError> for SessionError {
    fn from(error: DeviceError) -> Self {
        Self::Device(error)
    }
}

impl From<GraphError> for SessionError {
    fn from(error: GraphError) -> Self {
        Self::Graph(error)
    }
}

/// Declared and measured latency values kept separate for a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionLatency {
    /// The engine/device rate, in Hz.
    pub engine_rate: u32,
    /// The engine plan's declared latency, in engine frames.
    pub engine_latency_frames: usize,
    /// The rate adapter's declaration, when one is in the path.
    pub rate: Option<RateReport>,
    /// A measured device round trip, when the caller has one.
    pub measured: Option<LatencyReport>,
}

impl SessionLatency {
    /// Declared frames at the engine rate, when every declared latency is in that rate.
    ///
    /// A rate adapter whose output rate is the engine rate can be added to the engine plan
    /// latency. A rate adapter at another output rate is deliberately not converted or
    /// guessed; in that case the declared total is `None`.
    #[must_use]
    pub fn declared_engine_frames(&self) -> Option<u64> {
        let engine = self.engine_latency_frames as u64;
        match self.rate {
            None => Some(engine),
            Some(rate) if rate.output_rate == self.engine_rate => {
                Some(engine.saturating_add(rate.latency_frames as u64))
            }
            Some(_) => None,
        }
    }

    /// Attach a measured device report without folding it into the declared values.
    #[must_use]
    pub fn with_measured(mut self, report: LatencyReport) -> Self {
        self.measured = Some(report);
        self
    }
}

enum FeederMode {
    Direct {
        buffer: Vec<Vec<f64>>,
        done: bool,
    },
    Rate {
        adapter: RateAdapter,
        input: Vec<Vec<f64>>,
        output: Vec<Vec<f64>>,
        input_eof: bool,
        skip_output: usize,
        target_frames: u64,
        produced_frames: u64,
        done: bool,
    },
}

/// A control-side decoder → optional rate adapter → ring feeder.
///
/// `pump` performs bounded work: it either pushes one block into the source ring or returns
/// zero because the ring is full or a rate block needs space. It never runs in the callback.
pub struct FileFeeder<D: AudioDecoder> {
    decoder: D,
    source: FileSourceHandle,
    mode: FeederMode,
    rate_report: Option<RateReport>,
    block_frames: usize,
}

impl<D: AudioDecoder> FileFeeder<D> {
    /// Build a feeder for a decoder, source ring and engine rate.
    ///
    /// When the file and engine rates match, `None` uses the direct path. A `Some(profile)`
    /// is an explicit request for the named rate adapter, including at equal rates. When the
    /// rates differ, a profile is required.
    pub fn new(
        decoder: D,
        source: FileSourceHandle,
        engine_rate: u32,
        profile: Option<RateProfile>,
        block_frames: usize,
    ) -> Result<Self, SessionError> {
        if engine_rate == 0 {
            return Err(SessionError::InvalidSize {
                what: "engine rate",
                value: 0,
            });
        }
        if block_frames == 0 {
            return Err(SessionError::InvalidSize {
                what: "block frames",
                value: block_frames,
            });
        }
        let spec = decoder.spec();
        if spec.channels == 0 {
            return Err(SessionError::InvalidSize {
                what: "channel count",
                value: 0,
            });
        }
        if spec.sample_rate != engine_rate && profile.is_none() {
            return Err(SessionError::RateRequired {
                file_rate: spec.sample_rate,
                device_rate: engine_rate,
            });
        }
        if profile.is_none() {
            let buffer = vec![vec![0.0; block_frames]; spec.channels];
            return Ok(Self {
                decoder,
                source,
                mode: FeederMode::Direct { buffer, done: false },
                rate_report: None,
                block_frames,
            });
        }
        let adapter = RateAdapter::new(
            spec.sample_rate,
            engine_rate,
            spec.channels,
            profile.unwrap_or(RateProfile::Balanced),
            block_frames,
        )?;
        let report = adapter.report();
        if source.free_frames() < report.output_frames_max {
            return Err(SessionError::RingTooSmall {
                available: source.free_frames(),
                required: report.output_frames_max,
            });
        }
        let total = decoder.frames().ok_or(SessionError::UnknownFrames)?;
        let target = ((u128::from(total) * u128::from(engine_rate) + u128::from(spec.sample_rate) - 1)
            / u128::from(spec.sample_rate))
        .min(u128::from(u64::MAX)) as u64;
        let input_frames = adapter.input_frames_next();
        let input = vec![vec![0.0; input_frames]; spec.channels];
        let output = vec![vec![0.0; adapter.output_frames_max()]; spec.channels];
        Ok(Self {
            decoder,
            source,
            mode: FeederMode::Rate {
                adapter,
                input,
                output,
                input_eof: false,
                skip_output: report.latency_frames,
                target_frames: target,
                produced_frames: 0,
                done: false,
            },
            rate_report: Some(report),
            block_frames,
        })
    }

    /// The decoder's rate, channel count and encoding.
    #[must_use]
    pub fn spec(&self) -> AudioSpec {
        self.decoder.spec()
    }

    /// The rate adapter declaration, when one is in the path.
    #[must_use]
    pub fn rate_report(&self) -> Option<RateReport> {
        self.rate_report
    }

    /// Whether playback has reached the end (or the bounded target) of the source.
    #[must_use]
    pub fn is_done(&self) -> bool {
        match &self.mode {
            FeederMode::Direct { done, .. } => *done,
            FeederMode::Rate { done, .. } => *done,
        }
    }

    /// Decode/resample and push one bounded block into the source ring.
    ///
    /// Returns the frames pushed. `0` means the ring is full, the rate adapter is waiting for
    /// space, or the source is done; callers should render and call again.
    pub fn pump(&mut self) -> Result<usize, SessionError> {
        loop {
            match &mut self.mode {
                FeederMode::Direct { buffer, done } => {
                    if *done {
                        return Ok(0);
                    }
                    let free = self.source.free_frames();
                    if free == 0 {
                        return Ok(0);
                    }
                    let want = free.min(self.block_frames);
                    let mut slices: Vec<&mut [f64]> =
                        buffer.iter_mut().map(|channel| &mut channel[..want]).collect();
                    let frames = self.decoder.read_into(&mut slices, want)?;
                    if frames == 0 {
                        *done = true;
                        return Ok(0);
                    }
                    let refs: Vec<&[f64]> = buffer.iter().map(|channel| &channel[..frames]).collect();
                    let pushed = self.source.push_planar(&refs, frames)?;
                    if pushed != frames {
                        return Err(SessionError::ShortPush {
                            expected: frames,
                            accepted: pushed,
                        });
                    }
                    return Ok(frames);
                }
                FeederMode::Rate {
                    adapter,
                    input,
                    output,
                    input_eof,
                    skip_output,
                    target_frames,
                    produced_frames,
                    done,
                } => {
                    if *done || *produced_frames >= *target_frames {
                        *done = true;
                        return Ok(0);
                    }
                    let output_frames = adapter.output_frames_next();
                    if self.source.free_frames() < output_frames {
                        return Ok(0);
                    }
                    if !*input_eof {
                        let input_frames = adapter.input_frames_next();
                        let mut slices: Vec<&mut [f64]> = input
                            .iter_mut()
                            .map(|channel| &mut channel[..input_frames])
                            .collect();
                        let read = self.decoder.read_into(&mut slices, input_frames)?;
                        if read == 0 {
                            *input_eof = true;
                        } else {
                            if read < input_frames {
                                for channel in input.iter_mut() {
                                    for sample in &mut channel[read..input_frames] {
                                        *sample = 0.0;
                                    }
                                }
                                *input_eof = true;
                            }
                            let input_refs: Vec<&[f64]> =
                                input.iter().map(|channel| &channel[..input_frames]).collect();
                            let mut output_slices: Vec<&mut [f64]> = output
                                .iter_mut()
                                .map(|channel| &mut channel[..output_frames])
                                .collect();
                            let block = adapter.process_block(&input_refs, &mut output_slices)?;
                            let mut start = 0;
                            if *skip_output > 0 {
                                let drop = (*skip_output).min(block.output_frames);
                                start = drop;
                                *skip_output -= drop;
                            }
                            let available = block.output_frames.saturating_sub(start);
                            let room = target_frames.saturating_sub(*produced_frames);
                            let take = (available as u64).min(room) as usize;
                            if take > 0 {
                                let refs: Vec<&[f64]> = output
                                    .iter()
                                    .map(|channel| &channel[start..start + take])
                                    .collect();
                                let pushed = self.source.push_planar(&refs, take)?;
                                if pushed != take {
                                    return Err(SessionError::ShortPush {
                                        expected: take,
                                        accepted: pushed,
                                    });
                                }
                                *produced_frames += take as u64;
                                return Ok(take);
                            }
                            continue;
                        }
                    }
                    if adapter.flush_chunks_left() > 0 {
                        let mut output_slices: Vec<&mut [f64]> = output
                            .iter_mut()
                            .map(|channel| &mut channel[..output_frames])
                            .collect();
                        let produced = adapter.flush_into(&mut output_slices)?;
                        let mut start = 0;
                        if *skip_output > 0 {
                            let drop = (*skip_output).min(produced);
                            start = drop;
                            *skip_output -= drop;
                        }
                        let available = produced.saturating_sub(start);
                        let room = target_frames.saturating_sub(*produced_frames);
                        let take = (available as u64).min(room) as usize;
                        if take > 0 {
                            let refs: Vec<&[f64]> = output
                                .iter()
                                .map(|channel| &channel[start..start + take])
                                .collect();
                            let pushed = self.source.push_planar(&refs, take)?;
                            if pushed != take {
                                return Err(SessionError::ShortPush {
                                    expected: take,
                                    accepted: pushed,
                                });
                            }
                            *produced_frames += take as u64;
                            return Ok(take);
                        }
                        continue;
                    }
                    *done = true;
                    return Ok(0);
                }
            }
        }
    }
}

/// A started file-to-device playback session.
///
/// The engine is a prepared pass-through of a bounded [`FileSource`] to the device output. The
/// caller pumps file/rate work on the control side; the audio callback never touches the file
/// or the rate adapter.
pub struct PlaybackSession<D: AudioDecoder> {
    output: Output,
    feeder: FileFeeder<D>,
    latency: SessionLatency,
}

impl<D: AudioDecoder> PlaybackSession<D> {
    /// Build the pass-through engine, open the device stream and prepare the feeder.
    pub fn start(
        decoder: D,
        request: Request,
        block_frames: usize,
        ring_frames: usize,
        profile: Option<RateProfile>,
    ) -> Result<Self, SessionError> {
        if request.sample_rate == 0 {
            return Err(SessionError::InvalidSize {
                what: "device sample rate",
                value: 0,
            });
        }
        if block_frames == 0 {
            return Err(SessionError::InvalidSize {
                what: "block frames",
                value: block_frames,
            });
        }
        if ring_frames == 0 {
            return Err(SessionError::InvalidSize {
                what: "ring frames",
                value: ring_frames,
            });
        }
        let spec = decoder.spec();
        if spec.channels == 0 {
            return Err(SessionError::InvalidSize {
                what: "channel count",
                value: 0,
            });
        }
        let engine_rate = request.sample_rate;
        let (source, handle) = FileSource::new(spec.channels, ring_frames)?;
        let mut builder = EngineBuilder::new(f64::from(request.sample_rate), block_frames, 0, spec.channels)?;
        let node = builder.add(NodeKey::new(1), Box::new(source));
        for channel in 0..spec.channels {
            builder.connect_output(channel, Source::node(node, channel))?;
        }
        let engine = builder.build()?;
        let engine_latency_frames = engine.latency_frames();
        let feeder = FileFeeder::new(decoder, handle, request.sample_rate, profile, block_frames)?;
        let rate = feeder.rate_report();
        let output = Output::start(request, engine)?;
        Ok(Self {
            output,
            feeder,
            latency: SessionLatency {
                engine_rate,
                engine_latency_frames,
                rate,
                measured: None,
            },
        })
    }

    /// Pump file/rate work into the bounded source ring.
    pub fn pump(&mut self) -> Result<usize, SessionError> {
        self.feeder.pump()
    }

    /// Whether the feeder has reached the end of the source.
    #[must_use]
    pub fn is_done(&self) -> bool {
        self.feeder.is_done()
    }

    /// The session's declared latency declaration.
    #[must_use]
    pub fn latency(&self) -> SessionLatency {
        self.latency
    }

    /// A clone of the device output handle for control-side parameter/event work.
    #[must_use]
    pub fn handle(&self) -> vn_audio_io::OutputHandle {
        self.output.handle()
    }

    /// The negotiated device format.
    #[must_use]
    pub fn info(&self) -> &vn_audio_io::OutputInfo {
        self.output.info()
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use vn_audio::{Engine, EngineBuilder, NodeKey, Source};
    use vn_audio_file::{AudioSpec, Limits, SampleFormat, WavDecoder, WavEncoder};
    use vn_audio_io::{ClockRelation, LatencyReport};

    use super::*;

    fn limits() -> Limits {
        Limits {
            max_channels: 8,
            max_frames_per_call: 8_192,
            max_total_frames: 1_000_000,
            max_bytes: 1_000_000,
        }
    }

    fn wav(spec: AudioSpec, planar: &[Vec<f64>]) -> Vec<u8> {
        let frames = planar.first().map_or(0, Vec::len);
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut encoder = WavEncoder::new(&mut cursor, spec, limits()).unwrap();
            let refs: Vec<&[f64]> = planar.iter().map(Vec::as_slice).collect();
            encoder.write_planar(&refs, frames).unwrap();
            encoder.finalize().unwrap();
        }
        cursor.into_inner()
    }

    fn source_engine(channels: usize, block_frames: usize) -> (Engine, FileSourceHandle) {
        let (source, handle) = FileSource::new(channels, 4_096).unwrap();
        let mut builder = EngineBuilder::new(48_000.0, block_frames, 0, channels).unwrap();
        let node = builder.add(NodeKey::new(1), Box::new(source));
        for channel in 0..channels {
            builder
                .connect_output(channel, Source::node(node, channel))
                .unwrap();
        }
        (builder.build().unwrap(), handle)
    }

    fn render_all(engine: &mut Engine, frames: usize, channels: usize) -> Vec<Vec<f64>> {
        let block = engine.max_block_frames();
        let mut output = vec![vec![0.0; frames]; channels];
        let mut offset = 0;
        while offset < frames {
            let count = (frames - offset).min(block);
            let mut slices: Vec<&mut [f64]> = output
                .iter_mut()
                .map(|channel| &mut channel[offset..offset + count])
                .collect();
            engine.render_offline(&[], &mut slices, count, &[], &[]).unwrap();
            offset += count;
        }
        output
    }

    #[test]
    fn direct_feeder_plays_a_wav_file_into_the_engine() {
        let spec = AudioSpec::new(48_000, 1, SampleFormat::Pcm16).unwrap();
        let original = vec![vec![0.25; 300]];
        let bytes = wav(spec, &original);
        let decoder = WavDecoder::new(Cursor::new(bytes), limits()).unwrap();
        let (mut engine, handle) = source_engine(1, 64);
        let mut feeder = FileFeeder::new(decoder, handle, 48_000, None, 64).unwrap();
        while feeder.pump().unwrap() > 0 {}
        let output = render_all(&mut engine, 300, 1);
        assert_eq!(output, original);
    }

    #[test]
    fn rate_feeder_keeps_the_declared_adapter_and_bounded_target() {
        let spec = AudioSpec::new(44_100, 1, SampleFormat::Pcm16).unwrap();
        let original = vec![vec![0.25; 4_410]];
        let bytes = wav(spec, &original);
        let decoder = WavDecoder::new(Cursor::new(bytes), limits()).unwrap();
        let (source, handle) = FileSource::new(1, 8_192).unwrap();
        let mut builder = EngineBuilder::new(48_000.0, 64, 0, 1).unwrap();
        let node = builder.add(NodeKey::new(1), Box::new(source));
        builder.connect_output(0, Source::node(node, 0)).unwrap();
        let mut engine = builder.build().unwrap();
        let mut feeder = FileFeeder::new(decoder, handle, 48_000, Some(RateProfile::High), 64).unwrap();
        assert!(feeder.rate_report().is_some());
        while feeder.pump().unwrap() > 0 {}
        assert!(feeder.is_done());
        let output = render_all(&mut engine, 4_800, 1);
        for value in &output[0][1_000..2_000] {
            assert!((value - 0.25).abs() < 0.01, "{value}");
        }
    }

    #[test]
    fn declared_latency_is_separate_from_measured_device_latency() {
        let adapter = RateAdapter::new(44_100, 48_000, 1, RateProfile::High, 64).unwrap();
        let report = adapter.report();
        let latency = SessionLatency {
            engine_rate: 48_000,
            engine_latency_frames: 4,
            rate: Some(report),
            measured: None,
        };
        assert_eq!(
            latency.declared_engine_frames(),
            Some(4 + report.latency_frames as u64)
        );
        let measured = LatencyReport {
            sample_rate: 48_000,
            round_trip_frames: 200,
            external_path_frames: 50,
            device_path_frames: 150,
            spread_frames: 2,
            clock_relation: ClockRelation::Unmeasured,
            captures: 3,
        };
        let latency = latency.with_measured(measured);
        assert_eq!(latency.measured, Some(measured));
        assert_eq!(
            latency.declared_engine_frames(),
            Some(4 + report.latency_frames as u64)
        );
        let other = SessionLatency {
            engine_rate: 44_100,
            ..latency
        };
        assert_eq!(other.declared_engine_frames(), None);
    }

    #[test]
    fn session_refuses_missing_rate_profiles_and_bad_sizes() {
        let spec = AudioSpec::new(44_100, 1, SampleFormat::Pcm16).unwrap();
        let bytes = wav(spec, &[vec![0.0; 16]]);
        let decoder = WavDecoder::new(Cursor::new(bytes), limits()).unwrap();
        let (_, handle) = FileSource::new(1, 512).unwrap();
        assert!(matches!(
            FileFeeder::new(decoder, handle, 48_000, None, 64),
            Err(SessionError::RateRequired { .. })
        ));
        let spec = AudioSpec::new(48_000, 1, SampleFormat::Pcm16).unwrap();
        let bytes = wav(spec, &[vec![0.0; 16]]);
        let decoder = WavDecoder::new(Cursor::new(bytes), limits()).unwrap();
        let (_, handle) = FileSource::new(1, 512).unwrap();
        assert!(matches!(
            FileFeeder::new(decoder, handle, 48_000, None, 0),
            Err(SessionError::InvalidSize { .. })
        ));
    }
}
