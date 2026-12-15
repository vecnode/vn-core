//! Fixed-window spectrum analysis for control-side display.
//!
//! This crate is deliberately outside `vn-audio`: the engine never runs an FFT, never owns
//! analysis scratch and never reads this workspace's display state. A device output tap copies
//! frames into a bounded ring; the control side drains the ring and pushes the samples here.
//!
//! The analyzer uses one fixed window and preallocates its FFT plan, window and scratch in
//! [`SpectrumAnalyzer::new`]. [`SpectrumAnalyzer::push`] processes any number of incoming
//! frames, completes a window whenever it has enough samples, and never allocates.
//!
//! The window is a periodic Hann window. The first and last bins are scaled as single-sided
//! DC/Nyquist bins; the others are doubled, then converted to dBFS. Non-finite samples are
//! treated as silence rather than poisoning the display.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![allow(unreachable_pub)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use std::fmt;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

/// The default analysis window, in frames.
pub const DEFAULT_WINDOW_FRAMES: usize = 1_024;
/// The smallest window the analyzer accepts, in frames.
pub const MIN_WINDOW_FRAMES: usize = 64;
/// The largest window the analyzer accepts, in frames.
pub const MAX_WINDOW_FRAMES: usize = 16_384;
/// The dB value used for silence, and the lowest value a bin reports.
pub const MIN_DB: f64 = -160.0;

/// A refused analyzer configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpectrumError {
    /// A zero sample rate cannot define a frequency axis.
    InvalidSampleRate,
    /// The window is outside the supported range.
    WindowFrames {
        /// The requested window.
        frames: usize,
        /// The smallest accepted window.
        min: usize,
        /// The largest accepted window.
        max: usize,
    },
    /// The window is not a power of two, so its bin arithmetic would be surprising.
    WindowNotPowerOfTwo(usize),
}

impl fmt::Display for SpectrumError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSampleRate => write!(formatter, "a spectrum cannot have a zero sample rate"),
            Self::WindowFrames { frames, min, max } => write!(
                formatter,
                "a {frames}-frame spectrum window is outside the supported {min}..={max} range"
            ),
            Self::WindowNotPowerOfTwo(frames) => {
                write!(
                    formatter,
                    "a {frames}-frame spectrum window must be a power of two"
                )
            }
        }
    }
}

impl std::error::Error for SpectrumError {}

/// The strongest bin in the latest completed window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpectrumPeak {
    /// The bin index, counting from DC.
    pub bin: usize,
    /// The bin's centre frequency in hertz.
    pub frequency_hz: f64,
    /// The bin's amplitude in dBFS.
    pub db: f64,
}

/// One fixed-window FFT and its preallocated working state.
pub struct SpectrumAnalyzer {
    sample_rate: u32,
    window_frames: usize,
    bin_hz: f64,
    fft: std::sync::Arc<dyn Fft<f64>>,
    window: Vec<f64>,
    coherent_gain: f64,
    fft_input: Vec<Complex<f64>>,
    scratch: Vec<Complex<f64>>,
    magnitudes_db: Vec<f64>,
    fill: usize,
    windows: u64,
    peak: Option<SpectrumPeak>,
}

impl fmt::Debug for SpectrumAnalyzer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SpectrumAnalyzer")
            .field("sample_rate", &self.sample_rate)
            .field("window_frames", &self.window_frames)
            .field("bins", &self.magnitudes_db.len())
            .field("windows", &self.windows)
            .finish()
    }
}

impl SpectrumAnalyzer {
    /// Build an analyzer for `sample_rate` and one fixed power-of-two window.
    ///
    /// The FFT plan, Hann window, scratch buffers and output bins are allocated here, on the
    /// control thread. The default window is [`DEFAULT_WINDOW_FRAMES`].
    ///
    /// # Errors
    ///
    /// A zero sample rate, a window outside [`MIN_WINDOW_FRAMES`]..=[`MAX_WINDOW_FRAMES`] or a
    /// window that is not a power of two is a typed error.
    pub fn new(sample_rate: u32, window_frames: usize) -> Result<Self, SpectrumError> {
        if sample_rate == 0 {
            return Err(SpectrumError::InvalidSampleRate);
        }
        if !(MIN_WINDOW_FRAMES..=MAX_WINDOW_FRAMES).contains(&window_frames) {
            return Err(SpectrumError::WindowFrames {
                frames: window_frames,
                min: MIN_WINDOW_FRAMES,
                max: MAX_WINDOW_FRAMES,
            });
        }
        if !window_frames.is_power_of_two() {
            return Err(SpectrumError::WindowNotPowerOfTwo(window_frames));
        }
        let mut planner = FftPlanner::<f64>::new();
        let fft = planner.plan_fft_forward(window_frames);
        let scratch = vec![Complex::new(0.0, 0.0); fft.get_inplace_scratch_len()];
        let mut window = Vec::with_capacity(window_frames);
        let mut sum = 0.0;
        for index in 0..window_frames {
            let phase = std::f64::consts::TAU * index as f64 / window_frames as f64;
            let value = 0.5 - 0.5 * phase.cos();
            sum += value;
            window.push(value);
        }
        let coherent_gain = sum / window_frames as f64;
        let bins = window_frames / 2 + 1;
        Ok(Self {
            sample_rate,
            window_frames,
            bin_hz: f64::from(sample_rate) / window_frames as f64,
            fft,
            window,
            coherent_gain,
            fft_input: vec![Complex::new(0.0, 0.0); window_frames],
            scratch,
            magnitudes_db: vec![MIN_DB; bins],
            fill: 0,
            windows: 0,
            peak: None,
        })
    }

    /// The sample rate the frequency axis uses.
    #[must_use]
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// The fixed window length, in frames.
    #[must_use]
    pub fn window_frames(&self) -> usize {
        self.window_frames
    }

    /// The number of output bins, including DC and Nyquist.
    #[must_use]
    pub fn bins(&self) -> usize {
        self.magnitudes_db.len()
    }

    /// The width of one bin, in hertz.
    #[must_use]
    pub fn bin_hz(&self) -> f64 {
        self.bin_hz
    }

    /// How many complete windows have been computed since construction or reset.
    #[must_use]
    pub fn windows(&self) -> u64 {
        self.windows
    }

    /// The latest completed spectrum, one dBFS value per bin.
    ///
    /// The slice is all [`MIN_DB`] before the first complete window. It is replaced in place
    /// when the next full window completes.
    #[must_use]
    pub fn magnitudes_db(&self) -> &[f64] {
        &self.magnitudes_db
    }

    /// The strongest bin of the latest completed window, when it is above the floor.
    #[must_use]
    pub fn peak(&self) -> Option<SpectrumPeak> {
        self.peak
    }

    /// Discard the partially filled window and the previous spectrum.
    pub fn reset(&mut self) {
        self.fill = 0;
        self.windows = 0;
        self.peak = None;
        self.magnitudes_db.fill(MIN_DB);
        for value in &mut self.fft_input {
            *value = Complex::new(0.0, 0.0);
        }
    }

    /// Feed any number of samples and return the last completed peak, if a window completed.
    ///
    /// A window is completed as soon as the analyzer has `window_frames` samples. More input
    /// continues into the next window. A non-finite sample is treated as silence. This method
    /// preallocates nothing and performs only bounded work in `input.len()`.
    pub fn push(&mut self, input: &[f64]) -> Option<SpectrumPeak> {
        let mut completed = None;
        for &sample in input {
            let sample = if sample.is_finite() { sample } else { 0.0 };
            self.fft_input[self.fill] = Complex::new(sample, 0.0);
            self.fill += 1;
            if self.fill == self.window_frames {
                completed = self.compute();
                self.fill = 0;
            }
        }
        completed
    }

    fn compute(&mut self) -> Option<SpectrumPeak> {
        for (index, value) in self.fft_input.iter_mut().enumerate() {
            *value = Complex::new(value.re * self.window[index], 0.0);
        }
        self.fft
            .process_with_scratch(&mut self.fft_input, &mut self.scratch);
        let scale = 1.0 / (self.window_frames as f64 * self.coherent_gain);
        let nyquist = self.window_frames / 2;
        let mut best = MIN_DB;
        let mut best_bin = 0;
        for (bin, value) in self.fft_input.iter().take(self.magnitudes_db.len()).enumerate() {
            let magnitude = value.norm() * scale;
            let amplitude = if bin == 0 || bin == nyquist {
                magnitude
            } else {
                magnitude * 2.0
            };
            let db = if amplitude > 0.0 {
                (20.0 * amplitude.log10()).max(MIN_DB)
            } else {
                MIN_DB
            };
            self.magnitudes_db[bin] = db;
            if db > best {
                best = db;
                best_bin = bin;
            }
        }
        self.windows = self.windows.saturating_add(1);
        let peak = if best > MIN_DB {
            Some(SpectrumPeak {
                bin: best_bin,
                frequency_hz: best_bin as f64 * self.bin_hz,
                db: best,
            })
        } else {
            None
        };
        self.peak = peak;
        peak
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bin_centred_sine_reports_its_bin_and_amplitude() {
        let rate = 48_000;
        let window = 1_024;
        let bin = 20;
        let frequency = bin as f64 * f64::from(rate) / window as f64;
        let samples: Vec<f64> = (0..window)
            .map(|index| 0.5 * (std::f64::consts::TAU * frequency * index as f64 / f64::from(rate)).sin())
            .collect();
        let mut analyzer = SpectrumAnalyzer::new(rate, window).unwrap();
        let peak = analyzer.push(&samples).expect("one complete window");
        assert_eq!(peak.bin, bin);
        assert!((peak.frequency_hz - frequency).abs() < 1e-9);
        assert!(
            (peak.db - 20.0 * 0.5_f64.log10()).abs() < 0.05,
            "peak was {}",
            peak.db
        );
        assert_eq!(analyzer.windows(), 1);
        assert!(analyzer.magnitudes_db().iter().all(|db| db.is_finite()));
    }

    #[test]
    fn silence_reports_the_floor_and_no_peak() {
        let mut analyzer = SpectrumAnalyzer::new(48_000, 1_024).unwrap();
        assert!(analyzer.push(&[0.0; 1_024]).is_none());
        assert_eq!(analyzer.windows(), 1);
        assert!(analyzer.peak().is_none());
        assert!(analyzer.magnitudes_db().iter().all(|db| *db == MIN_DB));
    }

    #[test]
    fn a_streamed_window_matches_an_unpartitioned_one() {
        let samples: Vec<f64> = (0..2_048)
            .map(|index| (index as f64 * 0.017).sin() * 0.25)
            .collect();
        let mut whole = SpectrumAnalyzer::new(48_000, 1_024).unwrap();
        let mut chunks = SpectrumAnalyzer::new(48_000, 1_024).unwrap();
        whole.push(&samples[..1_024]);
        for chunk in samples[..1_024].chunks(37) {
            chunks.push(chunk);
        }
        assert_eq!(whole.windows(), chunks.windows());
        for (left, right) in whole.magnitudes_db().iter().zip(chunks.magnitudes_db()) {
            assert!((left - right).abs() < 1e-12, "{left} != {right}");
        }
    }

    #[test]
    fn the_push_path_does_not_allocate() {
        let samples: Vec<f64> = (0..1_024)
            .map(|index| (index as f64 * 0.05).sin() * 0.5)
            .collect();
        let mut analyzer = SpectrumAnalyzer::new(48_000, 1_024).unwrap();
        let peak = assert_no_alloc::assert_no_alloc(|| analyzer.push(&samples));
        assert!(peak.is_some());
    }

    #[test]
    fn invalid_configurations_are_refused() {
        assert_eq!(
            SpectrumAnalyzer::new(0, 1_024).unwrap_err(),
            SpectrumError::InvalidSampleRate
        );
        assert!(matches!(
            SpectrumAnalyzer::new(48_000, 32),
            Err(SpectrumError::WindowFrames { .. })
        ));
        assert!(matches!(
            SpectrumAnalyzer::new(48_000, 1_000),
            Err(SpectrumError::WindowNotPowerOfTwo(1_000))
        ));
        assert!(matches!(
            SpectrumAnalyzer::new(48_000, 32_768),
            Err(SpectrumError::WindowFrames { .. })
        ));
    }

    #[test]
    fn non_finite_input_is_treated_as_silence() {
        let mut analyzer = SpectrumAnalyzer::new(48_000, 1_024).unwrap();
        analyzer.push(&[f64::NAN; 1_024]);
        assert!(analyzer.peak().is_none());
        assert!(analyzer.magnitudes_db().iter().all(|db| db.is_finite()));
    }
}

#[cfg(test)]
#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;
