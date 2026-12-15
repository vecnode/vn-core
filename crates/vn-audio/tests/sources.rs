//! Measurement tests for the signal generators and calibration sources.
//!
//! These are integration tests: they drive the public processors and measure the resulting
//! audio. They use no platform APIs, so the same numbers are expected on Windows, macOS and
//! Linux.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{
    SAMPLE_RATE, alias_power, dft_amplitude, harmonic_power, power_db, prepare, render_processor, rms,
    spectral_slope,
};
use vn_audio::{Signal, Waveform};

fn render_signal(signal: &mut Signal, frames: usize) -> Vec<f64> {
    prepare(signal, SAMPLE_RATE, 64);
    let output = render_processor(signal, &[], frames, 64, &[]);
    output.into_iter().next().unwrap()
}

#[test]
fn a_sine_has_fundamental_and_almost_no_harmonics() {
    let frequency = 1_000.0;
    let frames = 48_000;
    let mut signal = Signal::new(1, frequency, Waveform::Sine)
        .with_smoothing_seconds(0.0)
        .with_waveform_fade_seconds(0.0);
    let samples = render_signal(&mut signal, frames);
    let fundamental = dft_amplitude(&samples, frequency, SAMPLE_RATE);
    let harmonics = harmonic_power(&samples, frequency, SAMPLE_RATE) - fundamental * fundamental * 0.5;
    let relative = if harmonics > 0.0 {
        10.0 * (harmonics / (fundamental * fundamental * 0.5)).log10()
    } else {
        f64::NEG_INFINITY
    };
    println!("sine: fundamental {fundamental:.12}, harmonic power relative {relative:.1} dB");
    assert!((fundamental - 1.0).abs() < 0.01);
    assert!(relative < -100.0, "sine harmonics were {relative} dB");
}

#[test]
fn polyblamp_triangle_reduces_aliasing_against_the_naive_shape() {
    let frames = 48_000;
    for frequency in [5_000.0, 10_000.0] {
        let mut signal = Signal::new(1, frequency, Waveform::Triangle)
            .with_smoothing_seconds(0.0)
            .with_waveform_fade_seconds(0.0);
        let samples = render_signal(&mut signal, frames);
        let mut naive = Vec::with_capacity(frames);
        let mut phase = 0.0;
        for _ in 0..frames {
            phase += frequency / SAMPLE_RATE;
            phase -= phase.floor();
            naive.push(if phase < 0.5 {
                4.0 * phase - 1.0
            } else {
                3.0 - 4.0 * phase
            });
        }
        let poly = alias_power(&samples, frequency, SAMPLE_RATE);
        let naive_alias = alias_power(&naive, frequency, SAMPLE_RATE);
        let reduction = power_db(poly / naive_alias);
        println!(
            "triangle {frequency} Hz: polyBLAMP alias {poly:.9e}, naive alias {naive_alias:.9e}, difference {reduction:.1} dB"
        );
        assert!(poly.is_finite());
        assert!(
            reduction < -8.0,
            "only {reduction} dB of alias reduction at {frequency} Hz"
        );
    }
}

#[test]
fn noise_colors_have_the_expected_spectral_slopes() {
    let frames = 131_072;
    let cases = [
        (Waveform::Noise, 0.0, 1.5),
        (Waveform::Pink, -3.0, 1.8),
        (Waveform::Brown, -6.0, 1.8),
    ];
    for (waveform, expected, tolerance) in cases {
        let mut signal = Signal::new(1, 20_000.0, waveform)
            .with_smoothing_seconds(0.0)
            .with_waveform_fade_seconds(0.0);
        let samples = render_signal(&mut signal, frames);
        let slope = spectral_slope(&samples, SAMPLE_RATE, 100.0, 2_000.0, 8);
        println!("{waveform:?} slope: {slope:.2} dB/octave");
        assert!(
            (slope - expected).abs() < tolerance,
            "{waveform:?} slope {slope} was not {expected} dB/octave"
        );
        assert!(rms(&samples) > 0.01);
    }
}

#[test]
fn the_noise_filter_frequency_changes_the_high_band() {
    let frames = 131_072;
    let mut low = Signal::new(1, 100.0, Waveform::Noise)
        .with_smoothing_seconds(0.0)
        .with_waveform_fade_seconds(0.0)
        .with_seed(42);
    let mut high = Signal::new(1, 2_000.0, Waveform::Noise)
        .with_smoothing_seconds(0.0)
        .with_waveform_fade_seconds(0.0)
        .with_seed(42);
    let low = render_signal(&mut low, frames);
    let high = render_signal(&mut high, frames);
    let low_energy = common::band_power(&low, SAMPLE_RATE, 1_000.0, 8_000.0);
    let high_energy = common::band_power(&high, SAMPLE_RATE, 1_000.0, 8_000.0);
    let ratio = power_db(low_energy / high_energy);
    println!("noise cutoff 100 Hz vs 2 kHz, 1-8 kHz band: {ratio:.1} dB");
    assert!(
        ratio < -6.0,
        "the lower cutoff only changed the band by {ratio} dB"
    );
}

#[test]
fn dc_and_impulse_calibration_sources_are_what_they_claim() {
    let mut dc = Signal::new(1, 1_000.0, Waveform::Dc);
    prepare(&mut dc, SAMPLE_RATE, 64);
    let output = render_processor(&mut dc, &[], 512, 64, &[]);
    let dc_samples = &output[0];
    assert!(dc_samples.iter().all(|sample| (*sample - 1.0).abs() < 1e-12));

    let mut impulse = Signal::new(1, 100.0, Waveform::Impulse)
        .with_smoothing_seconds(0.0)
        .with_waveform_fade_seconds(0.0);
    let impulses = render_signal(&mut impulse, 5_280);
    let positions: Vec<usize> = impulses
        .iter()
        .enumerate()
        .filter_map(|(index, sample)| (*sample > 0.5).then_some(index))
        .collect();
    println!("impulse positions: {positions:?}");
    assert_eq!(positions.len(), 10);
    for (impulse_index, position) in positions.iter().enumerate() {
        assert_eq!(*position, 480 + 480 * impulse_index);
        assert!((impulses[*position] - 1.0).abs() < 1e-9);
    }
}

#[test]
fn the_sweep_zero_crossing_rate_rises_across_the_band() {
    let frames = 240_000;
    let mut sweep = Signal::new(1, 1_000.0, Waveform::Sweep);
    prepare(&mut sweep, SAMPLE_RATE, 64);
    let output = render_processor(&mut sweep, &[], frames, 64, &[]);
    let samples = &output[0];
    let crossings = |start: usize, end: usize| {
        samples[start..end]
            .windows(2)
            .filter(|pair| (pair[0] <= 0.0) != (pair[1] <= 0.0))
            .count()
    };
    let early = crossings(24_000, 48_000);
    let late = crossings(192_000, 216_000);
    println!("sweep crossings early {early}, late {late}");
    assert!(late > early * 4, "the sweep did not rise fast enough");
}
