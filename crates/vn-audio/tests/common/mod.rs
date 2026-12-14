//! Shared measurement and rendering helpers for the audio tests.
//!
//! The same harness is compiled into each test binary; it is deliberately mechanical. It
//! measures the signal a processor actually produced, not whether its code happened to run.

#![allow(dead_code, unreachable_pub)]

use std::f64::consts::TAU;

use vn_audio::{Engine, Event, InputBlock, OutputBlock, PrepareContext, ProcessContext, Processor};

/// The sample rate every measurement test runs at unless it says otherwise.
pub const SAMPLE_RATE: f64 = 48_000.0;
/// The block size used by the engine tests.
pub const BLOCK_FRAMES: usize = 64;

/// Prepare a processor for a rate and block size.
pub fn prepare(processor: &mut dyn Processor, sample_rate: f64, max_block_frames: usize) {
    processor.prepare(&PrepareContext {
        sample_rate,
        max_block_frames,
    });
}

/// Render an engine in blocks, passing external inputs and events at global frame offsets.
///
/// Tests allocate their own buffers; the render path itself does not, which is covered by the
/// allocation guard in `no_alloc.rs`.
pub fn render_engine(
    engine: &mut Engine,
    inputs: &[Vec<f64>],
    frames: usize,
    block_frames: usize,
    events: &[Event],
) -> Vec<Vec<f64>> {
    assert_eq!(inputs.len(), engine.input_channels());
    assert!(block_frames > 0);
    assert!(block_frames <= engine.max_block_frames());
    for channel in inputs {
        assert!(channel.len() >= frames);
    }
    let channels = engine.output_channels();
    let mut output = vec![vec![0.0; frames]; channels];
    let mut scratch_in = vec![0.0; inputs.len() * block_frames];
    let mut scratch_out = vec![0.0; channels * block_frames];
    let mut start = 0;
    while start < frames {
        let count = block_frames.min(frames - start);
        for (index, channel) in inputs.iter().enumerate() {
            let offset = index * block_frames;
            scratch_in[offset..offset + count].copy_from_slice(&channel[start..start + count]);
        }
        let block_events = events_in_block(events, start, count);
        let input_block = InputBlock::new(&scratch_in, inputs.len(), block_frames, count);
        let output_block = OutputBlock::new(&mut scratch_out, channels, block_frames, count);
        engine.process(input_block, output_block, &block_events).unwrap();
        for (channel, target) in output.iter_mut().enumerate() {
            let offset = channel * block_frames;
            target[start..start + count].copy_from_slice(&scratch_out[offset..offset + count]);
        }
        start += count;
    }
    output
}

/// Render one processor directly, using the same global-frame event convention as
/// [`render_engine`]. The processor must already be prepared and uses the standard test rate.
pub fn render_processor(
    processor: &mut dyn Processor,
    inputs: &[Vec<f64>],
    frames: usize,
    block_frames: usize,
    events: &[Event],
) -> Vec<Vec<f64>> {
    render_processor_at(processor, inputs, frames, block_frames, events, SAMPLE_RATE)
}

/// Render one processor directly at an explicit sample rate. The caller prepares it at the
/// same rate.
pub fn render_processor_at(
    processor: &mut dyn Processor,
    inputs: &[Vec<f64>],
    frames: usize,
    block_frames: usize,
    events: &[Event],
    sample_rate: f64,
) -> Vec<Vec<f64>> {
    assert_eq!(inputs.len(), processor.input_channels());
    assert!(block_frames > 0);
    for channel in inputs {
        assert!(channel.len() >= frames);
    }
    let channels = processor.output_channels();
    let mut output = vec![vec![0.0; frames]; channels];
    let mut scratch_in = vec![0.0; inputs.len() * block_frames];
    let mut scratch_out = vec![0.0; channels * block_frames];
    let mut start = 0;
    while start < frames {
        let count = block_frames.min(frames - start);
        for (index, channel) in inputs.iter().enumerate() {
            let offset = index * block_frames;
            scratch_in[offset..offset + count].copy_from_slice(&channel[start..start + count]);
        }
        let block_events = events_in_block(events, start, count);
        let input_block = InputBlock::new(&scratch_in, inputs.len(), block_frames, count);
        let output_block = OutputBlock::new(&mut scratch_out, channels, block_frames, count);
        processor.process(
            &ProcessContext {
                sample_rate,
                frame: start as u64,
                block_frames: count,
            },
            input_block,
            output_block,
            &block_events,
        );
        for (channel, target) in output.iter_mut().enumerate() {
            let offset = channel * block_frames;
            target[start..start + count].copy_from_slice(&scratch_out[offset..offset + count]);
        }
        start += count;
    }
    output
}

fn events_in_block(events: &[Event], start: usize, frames: usize) -> Vec<Event> {
    let end = start + frames;
    let mut block: Vec<Event> = events
        .iter()
        .filter(|event| {
            let frame = event.frame() as usize;
            frame >= start && frame < end
        })
        .map(|event| event.with_frame(event.frame() - start as u32))
        .collect();
    block.sort_by_key(|event| event.frame());
    block
}

/// A deterministic sine input for a filter or gain test.
pub fn sine_wave(frames: usize, frequency: f64, sample_rate: f64, amplitude: f64) -> Vec<f64> {
    (0..frames)
        .map(|index| (TAU * frequency * index as f64 / sample_rate).sin() * amplitude)
        .collect()
}

/// A constant input of `frames` samples.
pub fn constant(frames: usize, value: f64) -> Vec<f64> {
    vec![value; frames]
}

/// The root-mean-square level of a signal.
pub fn rms(samples: &[f64]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|sample| sample * sample).sum::<f64>() / samples.len() as f64).sqrt()
}

/// The largest absolute sample.
pub fn peak(samples: &[f64]) -> f64 {
    samples
        .iter()
        .fold(0.0_f64, |peak, sample| peak.max(sample.abs()))
}

/// The arithmetic mean, which is the DC component of a block.
pub fn mean(samples: &[f64]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    samples.iter().sum::<f64>() / samples.len() as f64
}

/// An amplitude ratio in decibels. A zero ratio is reported as negative infinity.
pub fn db(ratio: f64) -> f64 {
    if ratio <= 0.0 {
        f64::NEG_INFINITY
    } else {
        20.0 * ratio.log10()
    }
}

/// A power ratio in decibels. A zero ratio is reported as negative infinity.
pub fn power_db(ratio: f64) -> f64 {
    if ratio <= 0.0 {
        f64::NEG_INFINITY
    } else {
        10.0 * ratio.log10()
    }
}

/// The amplitude of one frequency. Use coherent data (an integer number of cycles at the
/// frequency) when an exact number is wanted.
pub fn dft_amplitude(samples: &[f64], frequency: f64, sample_rate: f64) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let mut real = 0.0;
    let mut imaginary = 0.0;
    for (index, sample) in samples.iter().enumerate() {
        let angle = TAU * frequency * index as f64 / sample_rate;
        real += sample * angle.cos();
        imaginary -= sample * angle.sin();
    }
    2.0 * (real * real + imaginary * imaginary).sqrt() / samples.len() as f64
}

/// The total power at `frequency` and its harmonics up to Nyquist, for coherent data.
pub fn harmonic_power(samples: &[f64], fundamental: f64, sample_rate: f64) -> f64 {
    let mut harmonic = 1;
    let mut power = 0.0;
    loop {
        let frequency = harmonic as f64 * fundamental;
        if frequency >= sample_rate * 0.5 {
            break;
        }
        let amplitude = dft_amplitude(samples, frequency, sample_rate);
        power += amplitude * amplitude * 0.5;
        harmonic += 1;
    }
    power
}

/// The power that is neither DC nor a harmonic of `fundamental`, for coherent data. On a
/// deterministic oscillator this is the alias power (after the fundamental and its
/// below-Nyquist harmonics).
pub fn alias_power(samples: &[f64], fundamental: f64, sample_rate: f64) -> f64 {
    let total = samples.iter().map(|sample| sample * sample).sum::<f64>() / samples.len() as f64;
    let minus_dc = total - mean(samples).powi(2);
    (minus_dc - harmonic_power(samples, fundamental, sample_rate)).max(0.0)
}

/// A basic radix-2 FFT power spectrum, ready to be integrated into bands.
///
/// A Hann window is applied before the transform. The returned bins cover `0..=n/2`; the
/// caller controls the bin spacing with the sample rate and number of samples.
pub fn power_spectrum(samples: &[f64]) -> Vec<f64> {
    let n = samples.len();
    assert!(n.is_power_of_two(), "the spectrum needs a power-of-two block");
    let mut data: Vec<Complex> = samples
        .iter()
        .enumerate()
        .map(|(index, sample)| {
            let window = 0.5 - 0.5 * (TAU * index as f64 / (n.saturating_sub(1).max(1)) as f64).cos();
            Complex::new(*sample * window, 0.0)
        })
        .collect();
    fft(&mut data);
    data[..=n / 2]
        .iter()
        .map(|value| value.re * value.re + value.im * value.im)
        .collect()
}

/// Fit the slope of a power spectrum between two frequencies, in dB per octave.
pub fn spectral_slope(samples: &[f64], sample_rate: f64, low_hz: f64, high_hz: f64, bands: usize) -> f64 {
    let spectrum = power_spectrum(samples);
    let n = samples.len();
    let ratio = (high_hz / low_hz).powf(1.0 / bands as f64);
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    for band in 0..bands {
        let lower = low_hz * ratio.powi(band as i32);
        let upper = low_hz * ratio.powi(band as i32 + 1);
        let first = ((lower * n as f64 / sample_rate).ceil() as usize).max(1);
        let last = ((upper * n as f64 / sample_rate).floor() as usize).min(n / 2);
        if last < first {
            continue;
        }
        // A band contains more FFT bins as it rises in frequency. Average the bins, not the
        // total, so the fit measures power spectral density rather than bandwidth.
        let power: f64 = spectrum[first..=last].iter().sum::<f64>() / (last - first + 1) as f64;
        if power > 0.0 {
            xs.push((lower * upper).sqrt().log2());
            ys.push(power.log10());
        }
    }
    fit_slope(&xs, &ys) * 10.0
}

fn fit_slope(xs: &[f64], ys: &[f64]) -> f64 {
    if xs.len() < 2 {
        return 0.0;
    }
    let mean_x = xs.iter().sum::<f64>() / xs.len() as f64;
    let mean_y = ys.iter().sum::<f64>() / ys.len() as f64;
    let mut numerator = 0.0;
    let mut denominator = 0.0;
    for (x, y) in xs.iter().zip(ys) {
        numerator += (x - mean_x) * (y - mean_y);
        denominator += (x - mean_x) * (x - mean_x);
    }
    if denominator == 0.0 {
        0.0
    } else {
        numerator / denominator
    }
}

/// The power in a frequency band, integrated from a Hann-windowed spectrum.
pub fn band_power(samples: &[f64], sample_rate: f64, low_hz: f64, high_hz: f64) -> f64 {
    let spectrum = power_spectrum(samples);
    let n = samples.len();
    let first = ((low_hz * n as f64 / sample_rate).ceil() as usize).max(1);
    let last = ((high_hz * n as f64 / sample_rate).floor() as usize).min(n / 2);
    if last < first {
        return 0.0;
    }
    spectrum[first..=last].iter().sum()
}

#[derive(Clone, Copy, Debug)]
struct Complex {
    re: f64,
    im: f64,
}

impl Complex {
    const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    fn multiply(self, other: Self) -> Self {
        Self {
            re: self.re * other.re - self.im * other.im,
            im: self.re * other.im + self.im * other.re,
        }
    }
}

fn fft(data: &mut [Complex]) {
    let n = data.len();
    let mut reversed = 0;
    for index in 0..n {
        if index < reversed {
            data.swap(index, reversed);
        }
        let mut bit = n >> 1;
        while reversed & bit != 0 {
            reversed ^= bit;
            bit >>= 1;
        }
        reversed ^= bit;
    }
    let mut length = 2;
    while length <= n {
        let angle = -TAU / length as f64;
        let step = Complex::new(angle.cos(), angle.sin());
        let half = length / 2;
        for start in (0..n).step_by(length) {
            let mut factor = Complex::new(1.0, 0.0);
            for offset in 0..half {
                let even = data[start + offset];
                let odd = data[start + offset + half].multiply(factor);
                data[start + offset] = Complex::new(even.re + odd.re, even.im + odd.im);
                data[start + offset + half] = Complex::new(even.re - odd.re, even.im - odd.im);
                factor = factor.multiply(step);
            }
        }
        length <<= 1;
    }
}
