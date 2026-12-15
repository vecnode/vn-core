//! Explicit streaming sample-rate conversion with named quality profiles and a latency report.
//!
//! The engine stays single-rate; conversion happens only at this adapter edge. No resampler
//! dependency enters `vn-audio`.
//!
//! Each call takes one fixed-size input block and writes a variable-size output block. The
//! caller owns both buffers. Construction and flush allocate no memory on the processing path;
//! the adapter owns its zero-input buffer and its `rubato` state.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![allow(unreachable_pub)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use std::fmt;

use rubato::audioadapter_buffers::direct::{SequentialSliceOfSlices, SequentialSliceOfVecs};
use rubato::{
    Async, FixedAsync, PolynomialDegree, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction,
};

/// The named quality profiles.
///
/// The profile selects the interpolation and anti-aliasing filter, not a hidden default. The
/// report carried by [`RateAdapter`] states which profile is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateProfile {
    /// Polynomial interpolation without an anti-aliasing filter; highest speed, lowest quality.
    Fast,
    /// Short windowed-sinc interpolation with a moderate filter.
    Balanced,
    /// Longer windowed-sinc interpolation with a Blackman-Harris window.
    High,
}

impl RateProfile {
    /// Human-readable profile name used in reports and logs.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Balanced => "balanced",
            Self::High => "high",
        }
    }

    fn tail_input_frames(self) -> usize {
        match self {
            Self::Fast => 8,
            Self::Balanced => 64,
            Self::High => 128,
        }
    }
}

/// What one input rate, output rate, channel count and profile cost.
///
/// Latency is at the output rate. `tail_input_frames` is the zero-input tail the adapter must
/// be fed before the last real input has fully left the filter; `flush_chunks` is that tail
/// expressed in whole input blocks, and `flush_output_frames_max` is an upper bound on the
/// output the flush can produce. These values are declarations, not a device measurement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateReport {
    /// Input rate in Hz.
    pub input_rate: u32,
    /// Output rate in Hz.
    pub output_rate: u32,
    /// Channel count.
    pub channels: usize,
    /// The selected quality profile, or `None` for a bypass adapter.
    pub profile: Option<RateProfile>,
    /// Frames per input block.
    pub input_chunk_frames: usize,
    /// Largest output block a call can produce.
    pub output_frames_max: usize,
    /// Filter latency at the output rate.
    pub latency_frames: usize,
    /// Zero-input frames needed at the input rate to flush the tail.
    pub tail_input_frames: usize,
    /// Number of zero-input blocks needed to flush the tail.
    pub flush_chunks: usize,
    /// Upper bound on the output frames the flush can produce.
    pub flush_output_frames_max: usize,
}

/// One processed streaming block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateBlock {
    /// Input frames consumed.
    pub input_frames: usize,
    /// Output frames written.
    pub output_frames: usize,
}

/// Everything the rate adapter can refuse or report.
#[derive(Debug)]
pub enum RateError {
    /// One of the rates is zero.
    ZeroRate {
        /// The input rate.
        input_rate: u32,
        /// The output rate.
        output_rate: u32,
    },
    /// The channel count is zero.
    ZeroChannels,
    /// The input chunk is zero.
    ZeroChunk,
    /// The caller supplied a different channel count than the adapter carries.
    ChannelCount {
        /// The adapter's channel count.
        expected: usize,
        /// The caller's channel count.
        got: usize,
    },
    /// An input channel is shorter than the block.
    InputTooShort {
        /// Channel index.
        channel: usize,
        /// Frames required.
        required: usize,
        /// Frames available.
        available: usize,
    },
    /// An output channel is shorter than the block.
    OutputTooShort {
        /// Channel index.
        channel: usize,
        /// Frames required.
        required: usize,
        /// Frames available.
        available: usize,
    },
    /// The construction was refused by the resampler.
    Construction(String),
    /// Processing was refused by the resampler.
    Resampler(String),
}

impl fmt::Display for RateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroRate {
                input_rate,
                output_rate,
            } => write!(
                f,
                "sample rates must be greater than zero ({input_rate} -> {output_rate})"
            ),
            Self::ZeroChannels => write!(f, "channel count must be greater than zero"),
            Self::ZeroChunk => write!(f, "input chunk must be greater than zero"),
            Self::ChannelCount { expected, got } => {
                write!(f, "channel count mismatch: expected {expected}, got {got}")
            }
            Self::InputTooShort {
                channel,
                required,
                available,
            } => write!(
                f,
                "input channel {channel} has {available} frames but the block needs {required}"
            ),
            Self::OutputTooShort {
                channel,
                required,
                available,
            } => write!(
                f,
                "output channel {channel} has {available} frames but the block needs {required}"
            ),
            Self::Construction(message) => write!(f, "resampler construction refused: {message}"),
            Self::Resampler(message) => write!(f, "resampler refused the block: {message}"),
        }
    }
}

impl std::error::Error for RateError {}

/// A streaming resampler with a fixed input block and a variable output block.
///
/// `new` always converts with the selected profile, even at equal rates; `bypass` is the
/// explicit no-conversion choice and copies blocks bit for bit.
pub struct RateAdapter {
    inner: Option<Box<dyn Resampler<f64>>>,
    zeros: Vec<Vec<f64>>,
    input_rate: u32,
    output_rate: u32,
    channels: usize,
    chunk_frames: usize,
    profile: Option<RateProfile>,
    flush_chunks_total: usize,
    flush_chunks_left: usize,
}

impl RateAdapter {
    /// Build a resampler for `input_rate -> output_rate` with the named profile.
    pub fn new(
        input_rate: u32,
        output_rate: u32,
        channels: usize,
        profile: RateProfile,
        chunk_frames: usize,
    ) -> Result<Self, RateError> {
        validate(input_rate, output_rate, channels, chunk_frames)?;
        let ratio = f64::from(output_rate) / f64::from(input_rate);
        let inner: Box<dyn Resampler<f64>> = match profile {
            RateProfile::Fast => Box::new(
                Async::<f64>::new_poly(
                    ratio,
                    1.0,
                    PolynomialDegree::Cubic,
                    chunk_frames,
                    channels,
                    FixedAsync::Input,
                )
                .map_err(|error| RateError::Construction(error.to_string()))?,
            ),
            RateProfile::Balanced => {
                let parameters = SincInterpolationParameters::new(64, WindowFunction::Blackman2)
                    .oversampling_factor(128)
                    .interpolation(SincInterpolationType::Cubic);
                Box::new(
                    Async::<f64>::new_sinc(
                        ratio,
                        1.0,
                        &parameters,
                        chunk_frames,
                        channels,
                        FixedAsync::Input,
                    )
                    .map_err(|error| RateError::Construction(error.to_string()))?,
                )
            }
            RateProfile::High => {
                let parameters = SincInterpolationParameters::new(128, WindowFunction::BlackmanHarris2)
                    .oversampling_factor(256)
                    .interpolation(SincInterpolationType::Cubic);
                Box::new(
                    Async::<f64>::new_sinc(
                        ratio,
                        1.0,
                        &parameters,
                        chunk_frames,
                        channels,
                        FixedAsync::Input,
                    )
                    .map_err(|error| RateError::Construction(error.to_string()))?,
                )
            }
        };
        let zero_frames = inner.input_frames_max();
        let zeros = vec![vec![0.0; zero_frames]; channels];
        let flush_chunks_total = profile.tail_input_frames().div_ceil(zero_frames.max(1));
        Ok(Self {
            inner: Some(inner),
            zeros,
            input_rate,
            output_rate,
            channels,
            chunk_frames,
            profile: Some(profile),
            flush_chunks_total,
            flush_chunks_left: flush_chunks_total,
        })
    }

    /// Build the explicit 1:1 bypass, which copies input blocks bit for bit.
    pub fn bypass(rate: u32, channels: usize, chunk_frames: usize) -> Result<Self, RateError> {
        validate(rate, rate, channels, chunk_frames)?;
        Ok(Self {
            inner: None,
            zeros: Vec::new(),
            input_rate: rate,
            output_rate: rate,
            channels,
            chunk_frames,
            profile: None,
            flush_chunks_total: 0,
            flush_chunks_left: 0,
        })
    }

    /// Whether this adapter copies samples without conversion.
    #[must_use]
    pub fn is_bypass(&self) -> bool {
        self.inner.is_none()
    }

    /// Input frames the next block consumes.
    #[must_use]
    pub fn input_frames_next(&self) -> usize {
        match self.inner.as_ref() {
            Some(inner) => inner.input_frames_next(),
            None => self.chunk_frames,
        }
    }

    /// Output frames the next block can produce.
    #[must_use]
    pub fn output_frames_next(&self) -> usize {
        match self.inner.as_ref() {
            Some(inner) => inner.output_frames_next(),
            None => self.chunk_frames,
        }
    }

    /// Largest output block this adapter can produce.
    #[must_use]
    pub fn output_frames_max(&self) -> usize {
        match self.inner.as_ref() {
            Some(inner) => inner.output_frames_max(),
            None => self.chunk_frames,
        }
    }

    /// Filter latency at the output rate.
    #[must_use]
    pub fn latency_frames(&self) -> usize {
        match self.inner.as_ref() {
            Some(inner) => inner.output_delay(),
            None => 0,
        }
    }

    /// The declaration the session owner can aggregate.
    #[must_use]
    pub fn report(&self) -> RateReport {
        RateReport {
            input_rate: self.input_rate,
            output_rate: self.output_rate,
            channels: self.channels,
            profile: self.profile,
            input_chunk_frames: self.input_frames_next(),
            output_frames_max: self.output_frames_max(),
            latency_frames: self.latency_frames(),
            tail_input_frames: self.profile.map_or(0, RateProfile::tail_input_frames),
            flush_chunks: self.flush_chunks_total,
            flush_output_frames_max: self.flush_chunks_total.saturating_mul(self.output_frames_max()),
        }
    }

    /// Zero-input blocks still owed to flush the filter tail.
    #[must_use]
    pub fn flush_chunks_left(&self) -> usize {
        self.flush_chunks_left
    }

    /// Process one full input block into a caller-owned output block.
    ///
    /// The buffers may be longer than required; only the next input block is read and only
    /// the reported output frames are written.
    pub fn process_block<'a>(
        &mut self,
        input: &[&[f64]],
        output: &'a mut [&'a mut [f64]],
    ) -> Result<RateBlock, RateError> {
        if input.len() != self.channels {
            return Err(RateError::ChannelCount {
                expected: self.channels,
                got: input.len(),
            });
        }
        if output.len() != self.channels {
            return Err(RateError::ChannelCount {
                expected: self.channels,
                got: output.len(),
            });
        }
        if self.inner.is_none() {
            let frames = self.chunk_frames;
            check_input(input, self.channels, frames)?;
            check_output(output, self.channels, frames)?;
            for (channel, buffer) in output.iter_mut().enumerate() {
                buffer[..frames].copy_from_slice(&input[channel][..frames]);
            }
            return Ok(RateBlock {
                input_frames: frames,
                output_frames: frames,
            });
        }

        let input_frames = self.input_frames_next();
        let output_frames = self.output_frames_next();
        check_input(input, self.channels, input_frames)?;
        check_output(output, self.channels, output_frames)?;
        let input_adapter = SequentialSliceOfSlices::new(input, self.channels, input_frames)
            .map_err(|error| RateError::Resampler(error.to_string()))?;
        let mut output_adapter = SequentialSliceOfSlices::new_mut(output, self.channels, output_frames)
            .map_err(|error| RateError::Resampler(error.to_string()))?;
        let (consumed, produced) = self
            .inner
            .as_mut()
            .ok_or(RateError::Resampler("missing resampler".to_owned()))?
            .process_into_buffer(&input_adapter, &mut output_adapter, None)
            .map_err(|error| RateError::Resampler(error.to_string()))?;
        Ok(RateBlock {
            input_frames: consumed,
            output_frames: produced,
        })
    }

    /// Feed one zero-input block and return the output frames produced.
    ///
    /// Returns `0` once the declared tail has been flushed. The caller owns the output buffer
    /// and may trim the final padding from the known input length.
    pub fn flush_into<'a>(&mut self, output: &'a mut [&'a mut [f64]]) -> Result<usize, RateError> {
        if self.flush_chunks_left == 0 {
            return Ok(0);
        }
        if output.len() != self.channels {
            return Err(RateError::ChannelCount {
                expected: self.channels,
                got: output.len(),
            });
        }
        let Some(resampler) = self.inner.as_mut() else {
            self.flush_chunks_left = 0;
            return Ok(0);
        };
        let input_frames = resampler.input_frames_next();
        let output_frames = resampler.output_frames_next();
        if self.zeros.first().is_none_or(|zeros| zeros.len() < input_frames) {
            return Err(RateError::Resampler(
                "zero-input buffer is shorter than the next input block".to_owned(),
            ));
        }
        check_output(output, self.channels, output_frames)?;
        let input_adapter = SequentialSliceOfVecs::new(&self.zeros, self.channels, input_frames)
            .map_err(|error| RateError::Resampler(error.to_string()))?;
        let mut output_adapter = SequentialSliceOfSlices::new_mut(output, self.channels, output_frames)
            .map_err(|error| RateError::Resampler(error.to_string()))?;
        let (_, produced) = resampler
            .process_into_buffer(&input_adapter, &mut output_adapter, None)
            .map_err(|error| RateError::Resampler(error.to_string()))?;
        self.flush_chunks_left -= 1;
        Ok(produced)
    }
}

fn validate(
    input_rate: u32,
    output_rate: u32,
    channels: usize,
    chunk_frames: usize,
) -> Result<(), RateError> {
    if input_rate == 0 || output_rate == 0 {
        return Err(RateError::ZeroRate {
            input_rate,
            output_rate,
        });
    }
    if channels == 0 {
        return Err(RateError::ZeroChannels);
    }
    if chunk_frames == 0 {
        return Err(RateError::ZeroChunk);
    }
    Ok(())
}

fn check_input(input: &[&[f64]], channels: usize, frames: usize) -> Result<(), RateError> {
    if input.len() != channels {
        return Err(RateError::ChannelCount {
            expected: channels,
            got: input.len(),
        });
    }
    for (channel, buffer) in input.iter().enumerate() {
        if buffer.len() < frames {
            return Err(RateError::InputTooShort {
                channel,
                required: frames,
                available: buffer.len(),
            });
        }
    }
    Ok(())
}

fn check_output(output: &[&mut [f64]], channels: usize, frames: usize) -> Result<(), RateError> {
    if output.len() != channels {
        return Err(RateError::ChannelCount {
            expected: channels,
            got: output.len(),
        });
    }
    for (channel, buffer) in output.iter().enumerate() {
        if buffer.len() < frames {
            return Err(RateError::OutputTooShort {
                channel,
                required: frames,
                available: buffer.len(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use super::*;

    fn sine(input_rate: u32, frames: usize, frequency: f64) -> Vec<f64> {
        (0..frames)
            .map(|n| (TAU * frequency * n as f64 / f64::from(input_rate)).sin())
            .collect()
    }

    fn run(adapter: &mut RateAdapter, input: &[f64]) -> Vec<f64> {
        let input_frames = adapter.input_frames_next();
        let output_max = adapter.output_frames_max();
        let mut output = Vec::new();
        let mut offset = 0;
        while offset + input_frames <= input.len() {
            let mut block = vec![0.0; output_max];
            let mut out: [&mut [f64]; 1] = [block.as_mut_slice()];
            let processed = adapter
                .process_block(&[&input[offset..offset + input_frames]], &mut out)
                .unwrap();
            assert_eq!(processed.input_frames, input_frames);
            output.extend_from_slice(&block[..processed.output_frames]);
            offset += processed.input_frames;
        }
        while adapter.flush_chunks_left() > 0 {
            let mut block = vec![0.0; output_max];
            let mut out: [&mut [f64]; 1] = [block.as_mut_slice()];
            let flushed = adapter.flush_into(&mut out).unwrap();
            output.extend_from_slice(&block[..flushed]);
        }
        output
    }

    fn fit_error(rate: u32, frequency: f64, signal: &[f64]) -> f64 {
        let mut sum_sin_sin = 0.0;
        let mut sum_cos_cos = 0.0;
        let mut sum_sin_cos = 0.0;
        let mut sum_sin_y = 0.0;
        let mut sum_cos_y = 0.0;
        for (n, value) in signal.iter().enumerate() {
            let angle = TAU * frequency * n as f64 / f64::from(rate);
            let sin = angle.sin();
            let cos = angle.cos();
            sum_sin_sin += sin * sin;
            sum_cos_cos += cos * cos;
            sum_sin_cos += sin * cos;
            sum_sin_y += sin * value;
            sum_cos_y += cos * value;
        }
        let determinant = sum_sin_sin * sum_cos_cos - sum_sin_cos * sum_sin_cos;
        let a = (sum_sin_y * sum_cos_cos - sum_cos_y * sum_sin_cos) / determinant;
        let b = (sum_cos_y * sum_sin_sin - sum_sin_y * sum_sin_cos) / determinant;
        let mut error = 0.0;
        let mut signal_power = 0.0;
        for (n, value) in signal.iter().enumerate() {
            let angle = TAU * frequency * n as f64 / f64::from(rate);
            let estimate = a * angle.sin() + b * angle.cos();
            error += (value - estimate).powi(2);
            signal_power += value * value;
        }
        20.0 * (error / signal_power).sqrt().log10()
    }

    fn quality_db(profile: RateProfile, input_rate: u32, output_rate: u32) -> f64 {
        let mut adapter = RateAdapter::new(input_rate, output_rate, 1, profile, 256).unwrap();
        let input = sine(input_rate, 4096, 1_000.0);
        let output = run(&mut adapter, &input);
        let latency = adapter.latency_frames();
        let expected = (input.len() as f64 * f64::from(output_rate) / f64::from(input_rate)) as usize;
        let start = latency + 256;
        let end = (latency + expected.saturating_sub(256)).min(output.len());
        assert!(
            end > start,
            "not enough output: {} vs {start}..{end}",
            output.len()
        );
        fit_error(output_rate, 1_000.0, &output[start..end])
    }

    #[test]
    fn quality_profiles_meet_their_own_quality_order() {
        let fast = quality_db(RateProfile::Fast, 48_000, 96_000);
        let balanced = quality_db(RateProfile::Balanced, 48_000, 96_000);
        let high = quality_db(RateProfile::High, 48_000, 96_000);
        assert!(high < -90.0, "high profile error {high} dB");
        assert!(balanced < -80.0, "balanced profile error {balanced} dB");
        assert!(fast < -25.0, "fast profile error {fast} dB");
        assert!(high <= balanced, "high {high} dB, balanced {balanced} dB");
    }

    #[test]
    fn common_ratios_use_the_high_profile_cleanly() {
        for (input, output) in [(44_100, 48_000), (48_000, 96_000), (44_100, 96_000)] {
            let error = quality_db(RateProfile::High, input, output);
            assert!(error < -90.0, "{input} -> {output}: {error} dB");
        }
    }

    #[test]
    fn the_report_states_latency_tail_and_profile() {
        let adapter = RateAdapter::new(48_000, 44_100, 2, RateProfile::High, 256).unwrap();
        let report = adapter.report();
        assert_eq!(report.profile, Some(RateProfile::High));
        assert_eq!(report.input_rate, 48_000);
        assert_eq!(report.output_rate, 44_100);
        assert_eq!(report.channels, 2);
        assert!(report.latency_frames > 0);
        assert_eq!(report.tail_input_frames, 128);
        assert!(report.flush_chunks >= 1);
        assert!(report.flush_output_frames_max >= report.output_frames_max);
    }

    #[test]
    fn one_to_one_bypass_is_bit_exact_and_has_no_tail() {
        let mut adapter = RateAdapter::bypass(48_000, 2, 16).unwrap();
        assert!(adapter.is_bypass());
        let report = adapter.report();
        assert_eq!(report.profile, None);
        assert_eq!(report.latency_frames, 0);
        assert_eq!(report.tail_input_frames, 0);
        assert_eq!(report.flush_chunks, 0);
        let left: Vec<f64> = (0..16).map(|n| (n as f64).sin()).collect();
        let right: Vec<f64> = (0..16).map(|n| (n as f64).cos()).collect();
        let mut left_out = vec![0.0; 16];
        let mut right_out = vec![0.0; 16];
        let mut out: [&mut [f64]; 2] = [&mut left_out, &mut right_out];
        let block = adapter.process_block(&[&left, &right], &mut out).unwrap();
        assert_eq!(
            block,
            RateBlock {
                input_frames: 16,
                output_frames: 16
            }
        );
        assert_eq!(left_out, left);
        assert_eq!(right_out, right);
        let mut left_tail = vec![0.0; 16];
        let mut right_tail = vec![0.0; 16];
        let mut flush: [&mut [f64]; 2] = [&mut left_tail, &mut right_tail];
        assert_eq!(adapter.flush_into(&mut flush).unwrap(), 0);
    }

    #[test]
    fn invalid_rates_channels_and_buffers_are_typed_errors() {
        assert!(matches!(
            RateAdapter::new(0, 48_000, 1, RateProfile::High, 256),
            Err(RateError::ZeroRate { .. })
        ));
        assert!(matches!(
            RateAdapter::new(48_000, 48_000, 0, RateProfile::High, 256),
            Err(RateError::ZeroChannels)
        ));
        assert!(matches!(
            RateAdapter::new(48_000, 48_000, 1, RateProfile::High, 0),
            Err(RateError::ZeroChunk)
        ));
        let mut adapter = RateAdapter::new(48_000, 96_000, 1, RateProfile::High, 256).unwrap();
        let short = vec![0.0; 4];
        let mut out = vec![0.0; adapter.output_frames_max()];
        let mut refs: [&mut [f64]; 1] = [out.as_mut_slice()];
        assert!(matches!(
            adapter.process_block(&[&short], &mut refs),
            Err(RateError::InputTooShort { .. })
        ));
    }
}
