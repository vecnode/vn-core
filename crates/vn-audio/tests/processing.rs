//! Measurement tests for the mixer, filter, DC blocker and ADSR envelope.
//!
//! Every number here is measured from rendered audio: a sum, a sine gain, a decay time or
//! an envelope level. The tests use only the public engine API and contain no platform code.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::f64::consts::FRAC_1_SQRT_2;

use common::{
    SAMPLE_RATE, constant, dft_amplitude, prepare, render_processor, render_processor_at, sine_wave,
};
use vn_audio::{
    ATTACK, ChannelStrip, DECAY, DcBlocker, ENABLED, Envelope, Event, Filter, GAIN_DB, GATE, Mixer, NodeId,
    RELEASE, SUSTAIN,
};

fn channel_strip(gain_db: f64, pan_percent: f64) -> ChannelStrip {
    let mut strip = ChannelStrip::new(gain_db, pan_percent).with_smoothing_seconds(0.0);
    prepare(&mut strip, SAMPLE_RATE, 64);
    strip
}

fn strip_output(strip: &mut ChannelStrip, frames: usize) -> (Vec<f64>, Vec<f64>) {
    let inputs = [constant(frames, 1.0), constant(frames, 1.0)];
    let output = render_processor(strip, &inputs, frames, 64, &[]);
    (output[0].clone(), output[1].clone())
}

#[test]
fn channel_gain_and_pan_are_measured_on_both_sides() {
    let mut unity = channel_strip(0.0, 0.0);
    let (left, right) = strip_output(&mut unity, 8);
    assert!(left.iter().all(|sample| (*sample - 1.0).abs() < 1e-12));
    assert!(right.iter().all(|sample| (*sample - 1.0).abs() < 1e-12));

    let mut half = channel_strip(-6.020_599_913_279_624, 0.0);
    let (left, right) = strip_output(&mut half, 8);
    assert!(left.iter().all(|sample| (*sample - 0.5).abs() < 1e-9));
    assert!(right.iter().all(|sample| (*sample - 0.5).abs() < 1e-9));

    let mut hard_left = channel_strip(0.0, -100.0);
    let (left, right) = strip_output(&mut hard_left, 8);
    assert!(left.iter().all(|sample| (*sample - 1.0).abs() < 1e-12));
    assert!(right.iter().all(|sample| sample.abs() < 1e-12));

    let mut quarter_right = channel_strip(0.0, 25.0);
    let (left, right) = strip_output(&mut quarter_right, 8);
    assert!(left.iter().all(|sample| (*sample - 0.75).abs() < 1e-12));
    assert!(right.iter().all(|sample| (*sample - 1.0).abs() < 1e-12));
}

#[test]
fn the_mixer_sums_channels_and_applies_the_master_gain() {
    let frames = 8;
    let inputs = [
        constant(frames, 1.0),
        constant(frames, 1.0),
        constant(frames, 1.0),
        constant(frames, 1.0),
    ];

    let mut unity = Mixer::new(2, 0.0).with_smoothing_seconds(0.0);
    prepare(&mut unity, SAMPLE_RATE, 64);
    let output = render_processor(&mut unity, &inputs, frames, 64, &[]);
    assert!(output[0].iter().all(|sample| (*sample - 2.0).abs() < 1e-12));
    assert!(output[1].iter().all(|sample| (*sample - 2.0).abs() < 1e-12));

    let mut half = Mixer::new(2, -6.020_599_913_279_624).with_smoothing_seconds(0.0);
    prepare(&mut half, SAMPLE_RATE, 64);
    let output = render_processor(&mut half, &inputs, frames, 64, &[]);
    assert!(output[0].iter().all(|sample| (*sample - 1.0).abs() < 1e-9));
    assert!(output[1].iter().all(|sample| (*sample - 1.0).abs() < 1e-9));
}

fn filter_response(filter: Filter, frequency: f64) -> f64 {
    filter_response_at(filter, frequency, SAMPLE_RATE)
}

fn filter_response_at(mut filter: Filter, frequency: f64, sample_rate: f64) -> f64 {
    prepare(&mut filter, sample_rate, 64);
    let settle = (sample_rate * 0.1) as usize;
    let measure = settle;
    let input = sine_wave(settle + measure, frequency, sample_rate, 1.0);
    let output = render_processor_at(&mut filter, &[input], settle + measure, 64, &[], sample_rate);
    dft_amplitude(&output[0][settle..], frequency, sample_rate)
}

fn shaped_filter(form: f64, response: f64, cutoff: f64, q: f64) -> Filter {
    Filter::new(1)
        .with_smoothing_seconds(0.0)
        .with_form(form)
        .with_type(response)
        .with_cutoff(cutoff)
        .with_q(q)
}

#[test]
fn one_pole_low_and_high_pass_are_three_db_down_at_cutoff() {
    let low = filter_response(shaped_filter(0.0, 1.0, 1_000.0, 1.0), 1_000.0);
    let high = filter_response(shaped_filter(0.0, 2.0, 1_000.0, 1.0), 1_000.0);
    println!("one-pole cutoff responses: low {low:.6}, high {high:.6}");
    assert!((low - FRAC_1_SQRT_2).abs() < 0.01);
    assert!((high - FRAC_1_SQRT_2).abs() < 0.01);
}

#[test]
fn biquad_low_high_band_and_notch_have_the_expected_cutoff_responses() {
    let low = filter_response(shaped_filter(1.0, 1.0, 1_000.0, FRAC_1_SQRT_2), 1_000.0);
    let high = filter_response(shaped_filter(1.0, 2.0, 1_000.0, FRAC_1_SQRT_2), 1_000.0);
    let band = filter_response(shaped_filter(1.0, 3.0, 1_000.0, 1.0), 1_000.0);
    let notch = filter_response(shaped_filter(1.0, 4.0, 1_000.0, 1.0), 1_000.0);
    println!("biquad cutoff responses: low {low:.6}, high {high:.6}, band {band:.6}, notch {notch:.6}");
    assert!((low - FRAC_1_SQRT_2).abs() < 0.01);
    assert!((high - FRAC_1_SQRT_2).abs() < 0.01);
    assert!((band - 1.0).abs() < 0.05);
    assert!(notch < 0.01);
}

#[test]
fn the_biquad_rolls_off_outside_its_passband() {
    let low_stop = filter_response(shaped_filter(1.0, 1.0, 1_000.0, FRAC_1_SQRT_2), 4_000.0);
    let high_stop = filter_response(shaped_filter(1.0, 2.0, 1_000.0, FRAC_1_SQRT_2), 250.0);
    let low_pass = filter_response(shaped_filter(1.0, 1.0, 1_000.0, FRAC_1_SQRT_2), 100.0);
    let high_pass = filter_response(shaped_filter(1.0, 2.0, 1_000.0, FRAC_1_SQRT_2), 4_000.0);
    println!("filter stopband {low_stop:.4}/{high_stop:.4}, passband {low_pass:.4}/{high_pass:.4}");
    assert!(low_stop < 0.2);
    assert!(high_stop < 0.2);
    assert!(low_pass > 0.95);
    assert!(high_pass > 0.95);
}

#[test]
fn the_filter_cutoff_response_holds_at_other_sample_rates() {
    for sample_rate in [44_100.0, 96_000.0] {
        let low = filter_response_at(
            shaped_filter(1.0, 1.0, 1_000.0, FRAC_1_SQRT_2),
            1_000.0,
            sample_rate,
        );
        let high = filter_response_at(shaped_filter(0.0, 2.0, 1_000.0, 1.0), 1_000.0, sample_rate);
        println!("sample rate {sample_rate}: low {low:.6}, high {high:.6}");
        assert!((low - FRAC_1_SQRT_2).abs() < 0.01);
        assert!((high - FRAC_1_SQRT_2).abs() < 0.01);
    }
}

#[test]
fn a_bypass_filter_does_not_change_a_sine() {
    let bypass = filter_response(shaped_filter(1.0, 0.0, 1_000.0, 0.71), 1_000.0);
    println!("filter bypass response: {bypass:.6}");
    assert!((bypass - 1.0).abs() < 0.001);
}

#[test]
fn a_channel_gain_change_is_smoothed_rather_than_stepped() {
    let frames = 4_800;
    let mut strip = ChannelStrip::new(-60.0, 0.0).with_smoothing_seconds(0.010);
    prepare(&mut strip, SAMPLE_RATE, 64);
    let inputs = [constant(frames, 1.0), constant(frames, 1.0)];
    let event = Event::parameter(NodeId::new(0), GAIN_DB, 0, 0.0);
    let output = render_processor(&mut strip, &inputs, frames, 64, &[event]);
    let left = &output[0];
    println!(
        "gain smoothing: first {:.6}, last {:.6}, largest step {:.6}",
        left[0],
        left[frames - 1],
        left.windows(2)
            .map(|pair| pair[1] - pair[0])
            .fold(0.0_f64, f64::max)
    );
    assert!(left[0] > 0.0 && left[0] < 0.05);
    assert!(left.windows(2).all(|pair| pair[1] >= pair[0] - 1e-12));
    assert!(left.windows(2).all(|pair| pair[1] - pair[0] < 0.01));
    assert!((left[frames - 1] - 1.0).abs() < 0.001);
}

#[test]
fn the_dc_blocker_removes_a_constant_and_bypasses_when_switched_off() {
    let mut blocker = DcBlocker::new(1).with_smoothing_seconds(0.0);
    prepare(&mut blocker, SAMPLE_RATE, 64);
    let output = render_processor(&mut blocker, &[constant(48_000, 1.0)], 48_000, 64, &[]);
    let tail = &output[0][24_000..];
    let mean = tail.iter().sum::<f64>() / tail.len() as f64;
    assert!(mean.abs() < 1e-4, "the DC tail still had {mean}");

    let event = Event::parameter(NodeId::new(0), ENABLED, 0, 0.0);
    let mut bypassed = DcBlocker::new(1).with_smoothing_seconds(0.0);
    prepare(&mut bypassed, SAMPLE_RATE, 64);
    let output = render_processor(&mut bypassed, &[constant(64, 1.0)], 64, 64, &[event]);
    assert!(output[0].iter().all(|sample| (*sample - 1.0).abs() < 1e-12));
}

#[test]
fn adsr_attack_decay_sustain_and_release_follow_the_gate() {
    let frames = 24_000;
    let mut envelope = Envelope::new(1)
        .with_attack_ms(10.0)
        .with_decay_ms(10.0)
        .with_sustain_percent(50.0)
        .with_release_ms(10.0);
    prepare(&mut envelope, SAMPLE_RATE, 64);
    let events = [
        Event::parameter(NodeId::new(0), GATE, 0, 1.0),
        Event::parameter(NodeId::new(0), GATE, 14_400, 0.0),
        Event::parameter(NodeId::new(0), ATTACK, 0, 10.0),
        Event::parameter(NodeId::new(0), DECAY, 0, 10.0),
        Event::parameter(NodeId::new(0), SUSTAIN, 0, 50.0),
        Event::parameter(NodeId::new(0), RELEASE, 0, 10.0),
    ];
    let input = constant(frames, 1.0);
    let output = render_processor(&mut envelope, &[input], frames, 64, &events);
    let level = &output[0];
    println!(
        "adsr: first {:.6}, attack peak {:.6}, sustain {:.6}, release {:.6}",
        level[0], level[479], level[10_000], level[14_700]
    );
    assert!((level[0] - 1.0 / 480.0).abs() < 1e-9);
    assert!((level[479] - 1.0).abs() < 1e-9);
    assert!((level[10_000] - 0.5).abs() < 1e-6);
    // Helm's exponential release reaches 1/256 of its starting level after the stated time
    // (10 ms = 480 samples); at 300 of those samples it is 256^(-300/480) of sustain.
    let expected = 0.5 * 256.0_f64.powf(-300.0 / 480.0);
    assert!(
        (level[14_700] - expected).abs() < 1e-3,
        "release at 300 samples: {} (expected {expected})",
        level[14_700]
    );
    let after_release_time = 14_400 + 480;
    assert!(
        (level[after_release_time] - 0.5 / 256.0).abs() < 1e-4,
        "release after one stated time: {}",
        level[after_release_time]
    );
    assert!(
        level
            .iter()
            .all(|sample| sample.is_finite() && *sample >= 0.0 && *sample <= 1.0)
    );
}
