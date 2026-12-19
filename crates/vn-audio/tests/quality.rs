//! Signal-quality measurements for the Synth core.
//!
//! These guard the engine's own audio cleanliness independently of the Helm parity fixtures:
//! a clean sine residual, the non-harmonic alias floor of the band-limited waveforms, and the
//! absence of a meaningful DC offset. The Helm reference values printed beside the assertions
//! are recorded in `docs/AUDIO-HELM.md`; they are not copied from the vn-core measurements.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{SAMPLE_RATE, alias_power, dft_amplitude, mean, power_db};
use vn_audio::{
    ATTACK, DECAY, FILTER_TYPE, GAIN_DB, OSC_LEVEL, OSC_WAVEFORM, OscWaveform, RELEASE, SUSTAIN,
    ScheduledEvent, VoiceAllocator, VoiceBuilder,
};

const RATE: f64 = SAMPLE_RATE;
const PRE_ROLL_FRAMES: usize = 72_000;
const WINDOW_FRAMES: usize = 96_000;
const NOTE: u8 = 69;

fn render_oscillator(shape: OscWaveform) -> Vec<f64> {
    let graph = VoiceBuilder::new(1, RATE, 64)
        .with_master_gain_db(0.0)
        .with_shared_lfo_count(0)
        .build()
        .expect("the quality fixture graph");
    let atlas = graph.atlas.clone();
    let voice = atlas.voice(0).expect("the fixture voice");
    let mut events = vec![
        ScheduledEvent::new(voice.envelope, ATTACK, 0, 0.0),
        ScheduledEvent::new(voice.envelope, DECAY, 0, 0.0),
        ScheduledEvent::new(voice.envelope, SUSTAIN, 0, 100.0),
        ScheduledEvent::new(voice.envelope, RELEASE, 0, 0.0),
        ScheduledEvent::new(voice.oscillator, OSC_LEVEL, 0, 100.0),
        ScheduledEvent::new(voice.oscillator, OSC_WAVEFORM, 0, shape.code()),
    ];
    if let Some(strip) = voice.strip {
        events.push(ScheduledEvent::new(strip, GAIN_DB, 0, 0.0));
    }
    if let Some(filter) = voice.filter {
        events.push(ScheduledEvent::new(filter, FILTER_TYPE, 0, 0.0));
    }
    let mut allocator = VoiceAllocator::new(1);
    let assignment = allocator.note_on(NOTE, 1.0);
    events.extend_from_slice(atlas.note_on(assignment, PRE_ROLL_FRAMES as u64).as_slice());
    let mut engine = vn_audio::Engine::new(graph.plan);
    let rendered = common::render_engine(&mut engine, &[], PRE_ROLL_FRAMES + WINDOW_FRAMES, 64, &events);
    rendered[0].clone()
}

fn steady_window(samples: &[f64]) -> &[f64] {
    &samples[PRE_ROLL_FRAMES + 24_000..PRE_ROLL_FRAMES + 72_000]
}

#[test]
fn the_sine_residual_stays_below_the_quality_guard() {
    let sine = render_oscillator(OscWaveform::Sine);
    let window = steady_window(&sine);
    let fundamental = dft_amplitude(window, 440.0, RATE);
    let signal_power = fundamental * fundamental * 0.5;
    let residual_power = alias_power(window, 440.0, RATE);
    let sinad = if residual_power > 0.0 {
        power_db(signal_power / residual_power)
    } else {
        f64::INFINITY
    };
    if sinad.is_finite() {
        println!("sine: fundamental {fundamental:.6} SINAD {sinad:.2} dB");
    } else {
        println!("sine: fundamental {fundamental:.6} residual below the f64 measurement floor");
    }
    assert!(
        sinad > 120.0,
        "sine SINAD {sinad:.2} dB is below the 120 dB quality guard"
    );
}

#[test]
fn band_limited_waveforms_keep_their_alias_floor() {
    // The current vn-core floors are about -40.4 (saw), -37.1 (square) and -76.7 (triangle)
    // dBFS RMS, measured at A4 after the same 1 s steady window. The Helm reference fixtures
    // are -76.6, -73.7 and -105.6 dBFS, so these guards are a regression baseline, not a claim
    // of Helm-level anti-aliasing; the recorded gap is in docs/AUDIO-HELM.md.
    let cases = [
        (OscWaveform::Sawtooth, "saw", -39.0),
        (OscWaveform::Square, "square", -36.0),
        (OscWaveform::Triangle, "triangle", -75.0),
    ];
    for (shape, name, limit_db) in cases {
        let rendered = render_oscillator(shape);
        let window = steady_window(&rendered);
        let alias_db = power_db(alias_power(window, 440.0, RATE));
        println!("{name}: non-harmonic floor {alias_db:.2} dBFS");
        assert!(
            alias_db < limit_db,
            "{name} non-harmonic floor {alias_db:.2} dBFS is above the {limit_db:.1} dBFS baseline"
        );
    }
}

#[test]
fn steady_oscillators_have_no_meaningful_dc_offset() {
    for shape in [
        OscWaveform::Sine,
        OscWaveform::Triangle,
        OscWaveform::Square,
        OscWaveform::Sawtooth,
    ] {
        let rendered = render_oscillator(shape);
        let window = steady_window(&rendered);
        let dc = mean(window);
        println!("{shape:?}: DC {dc:+.6}");
        assert!(dc.abs() < 0.001, "{shape:?} DC offset {dc:+.6} exceeded 0.001");
    }
}
