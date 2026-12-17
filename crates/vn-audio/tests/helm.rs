//! Helm reference-fixture measurements for the E1-E7 engine parity work.
//!
//! The expected numbers are the recorded Helm values in `docs/AUDIO-HELM.md`. They are
//! measurement guards, not byte comparisons: the fixture builds the same routed-style voice
//! graph, plays A4 at velocity 1.0 after a 1.5 s pre-roll and measures the rendered audio.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{SAMPLE_RATE, dft_amplitude, peak, rms};
use vn_audio::{
    ATTACK, DECAY, DELAY_ENABLED, DISTORTION_ENABLED, FILTER_TYPE, FORMANT_ENABLED, FORMANT_X, FORMANT_Y,
    GAIN_DB, OSC_DETUNE, OSC_LEVEL, OSC_UNISON, OSC_WAVEFORM, OscWaveform, RELEASE, REVERB_DAMPING,
    REVERB_ENABLED, REVERB_FEEDBACK, REVERB_MIX, STUTTER_ENABLED, STUTTER_RATE, STUTTER_RESAMPLE_RATE,
    STUTTER_SOFTNESS, SUSTAIN, ScheduledEvent, VoiceAllocator, VoiceAtlas, VoiceBuilder, VoiceGraph,
};

const RATE: f64 = SAMPLE_RATE;
const PRE_ROLL_FRAMES: usize = 72_000;
const WINDOW_FRAMES: usize = 96_000;
const NOTE: u8 = 69;

fn fixture_graph(effects: bool) -> VoiceGraph {
    VoiceBuilder::new(1, RATE, 64)
        .with_master_gain_db(0.0)
        .with_shared_lfo_count(0)
        .with_effects(effects)
        .build()
        .expect("the Helm fixture graph")
}

fn push_event(
    events: &mut Vec<ScheduledEvent>,
    node: vn_audio::NodeKey,
    parameter: vn_audio::ParameterId,
    frame: u64,
    value: f64,
) {
    events.push(ScheduledEvent::new(node, parameter, frame, value));
}

fn common_events(atlas: &VoiceAtlas, events: &mut Vec<ScheduledEvent>, envelope: [f64; 4]) {
    let voice = atlas.voice(0).expect("the fixture voice");
    for (parameter, value) in [
        (ATTACK, envelope[0]),
        (DECAY, envelope[1]),
        (SUSTAIN, envelope[2]),
        (RELEASE, envelope[3]),
    ] {
        push_event(events, voice.envelope, parameter, 0, value);
    }
    if let Some(strip) = voice.strip {
        push_event(events, strip, GAIN_DB, 0, 0.0);
    }
    if let Some(filter) = voice.filter {
        push_event(events, filter, FILTER_TYPE, 0, 0.0);
    }
    push_event(events, voice.oscillator, OSC_LEVEL, 0, 100.0);
}

fn render_fixture(effects: bool, configure: impl FnOnce(&VoiceAtlas, &mut Vec<ScheduledEvent>)) -> Vec<f64> {
    let graph = fixture_graph(effects);
    let atlas = graph.atlas.clone();
    let mut events = Vec::new();
    common_events(&atlas, &mut events, [0.0, 0.0, 100.0, 0.0]);
    configure(&atlas, &mut events);
    let mut allocator = VoiceAllocator::new(1);
    let assignment = allocator.note_on(NOTE, 1.0);
    for event in atlas.note_on(assignment, PRE_ROLL_FRAMES as u64).as_slice() {
        events.push(*event);
    }
    let mut engine = vn_audio::Engine::new(graph.plan);
    let rendered = common::render_engine(&mut engine, &[], PRE_ROLL_FRAMES + WINDOW_FRAMES, 64, &events);
    rendered[0].clone()
}

fn steady_window(samples: &[f64]) -> &[f64] {
    &samples[PRE_ROLL_FRAMES + 24_000..PRE_ROLL_FRAMES + 72_000]
}

#[test]
fn oscillator_peaks_stay_band_limited_and_unison_matches_helms_gain() {
    let saw = render_fixture(false, |atlas, events| {
        push_event(
            events,
            atlas.voice(0).unwrap().oscillator,
            OSC_WAVEFORM,
            0,
            OscWaveform::Sawtooth.code(),
        );
    });
    let square = render_fixture(false, |atlas, events| {
        push_event(
            events,
            atlas.voice(0).unwrap().oscillator,
            OSC_WAVEFORM,
            0,
            OscWaveform::Square.code(),
        );
    });
    let unison = render_fixture(false, |atlas, events| {
        let oscillator = atlas.voice(0).unwrap().oscillator;
        push_event(events, oscillator, OSC_WAVEFORM, 0, OscWaveform::Sawtooth.code());
        push_event(events, oscillator, OSC_UNISON, 0, 5.0);
        push_event(events, oscillator, OSC_DETUNE, 0, 10.0);
    });
    let saw_window = steady_window(&saw);
    let square_window = steady_window(&square);
    let unison_window = steady_window(&unison);
    println!(
        "saw peak {:.4} rms {:.4}; square peak {:.4} rms {:.4}; unison peak {:.4} rms {:.4} fundamental {:.4}",
        peak(saw_window),
        rms(saw_window),
        peak(square_window),
        rms(square_window),
        peak(unison_window),
        rms(unison_window),
        dft_amplitude(unison_window, 440.0, RATE)
    );
    // E6 decision: the band-limited single-voice peaks stay near 1.0 (Helm's fixed-point
    // tables ring to 1.17/1.19), while RMS agrees within the Helm ±0.5 dB guard.
    assert!(peak(saw_window) < 1.1, "saw peak {}", peak(saw_window));
    assert!(peak(square_window) < 1.1, "square peak {}", peak(square_window));
    assert!((20.0 * (rms(saw_window) / 0.5742).log10()).abs() < 0.5);
    assert!((20.0 * (rms(square_window) / 0.9964).log10()).abs() < 0.5);
    // E5: Helm's 5-voice saw fixture is 0.7578 RMS and hits its 2.1 hard clip.
    let unison_db = 20.0 * (rms(unison_window) / 0.7578).log10();
    println!(
        "unison RMS vs Helm: {unison_db:.2} dB; peak vs 2.1: {:.2} dB",
        20.0 * (peak(unison_window) / 2.1).log10()
    );
    assert!(
        unison_db.abs() < 1.5,
        "unison RMS differs from Helm by {unison_db:.2} dB"
    );
    assert!(
        (peak(unison_window) - 2.1).abs() < 0.05,
        "unison peak {}",
        peak(unison_window)
    );
}

#[test]
fn the_envelope_follows_helms_decay_and_release_law() {
    let rendered = render_fixture(false, |atlas, events| {
        let voice = atlas.voice(0).unwrap();
        for (parameter, value) in [(ATTACK, 50.0), (DECAY, 200.0), (SUSTAIN, 50.0), (RELEASE, 150.0)] {
            push_event(events, voice.envelope, parameter, 0, value);
        }
        let off = atlas.gate_off(0, PRE_ROLL_FRAMES as u64 + 28_800);
        events.extend_from_slice(off.as_slice());
    });
    let window = &rendered[PRE_ROLL_FRAMES..PRE_ROLL_FRAMES + WINDOW_FRAMES];
    let profile = moving_rms_profile(window, RATE, 0.010);
    let onset = profile
        .iter()
        .max_by(|left, right| left.1.total_cmp(&right.1))
        .map(|(time, _)| *time)
        .expect("an envelope profile");
    let sustain: Vec<f64> = profile
        .iter()
        .filter(|(time, _)| (0.55..0.59).contains(time))
        .map(|(_, value)| *value)
        .collect();
    let sustain = sustain.iter().sum::<f64>() / sustain.len() as f64;
    let peak_level = peak(window);
    let decay_end = profile
        .iter()
        .filter(|(time, _)| *time >= onset)
        .find(|(_, value)| *value <= sustain * 10.0_f64.powf(1.0 / 20.0))
        .map(|(time, _)| *time)
        .expect("the decay reaches +1 dB of sustain");
    let release_end = profile
        .iter()
        .filter(|(time, _)| *time >= 0.6)
        .find(|(_, value)| *value <= sustain * 10.0_f64.powf(-40.0 / 20.0))
        .map(|(time, _)| *time)
        .expect("the release reaches -40 dB of sustain");
    println!(
        "envelope peak {peak_level:.4} rms {:.4} sustain {sustain:.4} onset {:.1} ms decay {:.1} ms release {:.1} ms",
        rms(window),
        onset * 1_000.0,
        (decay_end - onset) * 1_000.0,
        (release_end - 0.6) * 1_000.0
    );
    assert!((peak_level - 0.9878).abs() < 0.05);
    assert!((20.0 * (sustain / 0.3536).log10()).abs() < 0.1);
    assert!(
        (onset * 1_000.0 - 51.7).abs() < 6.0,
        "onset {} ms",
        onset * 1_000.0
    );
    assert!(
        ((decay_end - onset) * 1_000.0 - 71.0).abs() < 15.0,
        "decay {} ms",
        (decay_end - onset) * 1_000.0
    );
    assert!(
        ((release_end - 0.6) * 1_000.0 - 124.9).abs() < 15.0,
        "release {} ms",
        (release_end - 0.6) * 1_000.0
    );
}

fn moving_rms_profile(samples: &[f64], sample_rate: f64, window_seconds: f64) -> Vec<(f64, f64)> {
    let window = ((sample_rate * window_seconds) as usize).max(1);
    let step = (sample_rate / 1_000.0).max(1.0) as usize;
    let mut profile = Vec::new();
    let mut end = window;
    while end <= samples.len() {
        let slice = &samples[end - window..end];
        let value = (slice.iter().map(|sample| sample * sample).sum::<f64>() / window as f64).sqrt();
        // Centre the window's timestamp so the reported onset is not delayed by half a window.
        let time = (end as f64 - window as f64 * 0.5) / sample_rate;
        profile.push((time, value));
        end += step;
    }
    profile
}

#[test]
fn filters_continue_to_fall_above_the_cutoff() {
    let saw = render_fixture(false, |atlas, events| {
        push_event(
            events,
            atlas.voice(0).unwrap().oscillator,
            OSC_WAVEFORM,
            0,
            OscWaveform::Sawtooth.code(),
        );
    });
    let lp24 = render_fixture(false, |atlas, events| {
        let oscillator = atlas.voice(0).unwrap().oscillator;
        push_event(events, oscillator, OSC_WAVEFORM, 0, OscWaveform::Sawtooth.code());
        let filter = atlas.voice(0).unwrap().filter.unwrap();
        push_event(events, filter, FILTER_TYPE, 0, 5.0);
        push_event(events, filter, vn_audio::CUTOFF, 0, 880.0);
        push_event(events, filter, vn_audio::Q, 0, 0.71);
    });
    let hp24 = render_fixture(false, |atlas, events| {
        let oscillator = atlas.voice(0).unwrap().oscillator;
        push_event(events, oscillator, OSC_WAVEFORM, 0, OscWaveform::Sawtooth.code());
        let filter = atlas.voice(0).unwrap().filter.unwrap();
        push_event(events, filter, FILTER_TYPE, 0, 6.0);
        push_event(events, filter, vn_audio::CUTOFF, 0, 880.0);
        push_event(events, filter, vn_audio::Q, 0, 0.71);
    });
    let reference = steady_window(&saw);
    let low = steady_window(&lp24);
    let high = steady_window(&hp24);
    let helm_lp24 = [
        -0.26, -5.07, -14.66, -22.55, -30.30, -38.23, -46.46, -55.90, -68.39, -71.65,
    ];
    let helm_hp24 = [
        -24.77, -4.82, -1.68, -1.83, -2.19, -2.68, -3.38, -4.18, -4.92, -5.52,
    ];
    let mut lp_measured = [0.0; 10];
    let mut hp_measured = [0.0; 10];
    for harmonic in 1..=10 {
        let frequency = 440.0 * harmonic as f64;
        let base = dft_amplitude(reference, frequency, RATE);
        lp_measured[harmonic - 1] = db_ratio(dft_amplitude(low, frequency, RATE), base);
        hp_measured[harmonic - 1] = db_ratio(dft_amplitude(high, frequency, RATE), base);
    }
    println!("LP24 measured {lp_measured:?}");
    println!("LP24 helm     {helm_lp24:?}");
    println!("HP24 measured {hp_measured:?}");
    println!("HP24 helm     {helm_hp24:?}");
    for (index, (measured, helm)) in lp_measured.iter().zip(helm_lp24).enumerate() {
        let tolerance = if index < 6 { 3.0 } else { 12.0 };
        assert!(
            (measured - helm).abs() < tolerance,
            "LP24 H{} measured {measured:.2} vs Helm {helm:.2}",
            index + 1
        );
    }
    for (index, (measured, helm)) in hp_measured.iter().zip(helm_hp24).enumerate() {
        let tolerance = if index < 6 { 3.0 } else { 8.0 };
        assert!(
            (measured - helm).abs() < tolerance,
            "HP24 H{} measured {measured:.2} vs Helm {helm:.2}",
            index + 1
        );
    }
}

fn db_ratio(numerator: f64, denominator: f64) -> f64 {
    if numerator > 0.0 && denominator > 0.0 {
        20.0 * (numerator / denominator).log10()
    } else {
        f64::NEG_INFINITY
    }
}

#[test]
fn the_reverb_uses_helms_wet_gain() {
    let sine = render_fixture(true, |atlas, events| {
        let effects = atlas.effects().expect("the effects chain");
        push_event(events, effects.reverb, REVERB_ENABLED, 0, 1.0);
        push_event(events, effects.reverb, REVERB_DAMPING, 0, 0.5);
        push_event(events, effects.reverb, REVERB_FEEDBACK, 0, 0.9);
        push_event(events, effects.reverb, REVERB_MIX, 0, 1.0);
        push_event(events, effects.delay, DELAY_ENABLED, 0, 0.0);
        push_event(events, effects.distortion, DISTORTION_ENABLED, 0, 0.0);
        push_event(events, effects.formant, FORMANT_ENABLED, 0, 0.0);
        push_event(events, effects.stutter, STUTTER_ENABLED, 0, 0.0);
        push_event(events, atlas.voice(0).unwrap().envelope, RELEASE, 0, 5.0);
        let off = atlas.gate_off(0, PRE_ROLL_FRAMES as u64 + 3_072);
        events.extend_from_slice(off.as_slice());
    });
    // The reverb fixture is a 64 ms sine burst with a 5 ms release, measured over the whole
    // 2 s after note-on; a held sine would drive the reverb continuously.
    let wet = &sine[PRE_ROLL_FRAMES..PRE_ROLL_FRAMES + WINDOW_FRAMES];
    println!(
        "reverb peak {:.4} rms {:.4} 100-200 {:.4} 300-400 {:.4} 600-700 {:.4} 1000-1100 {:.4}",
        peak(wet),
        rms(wet),
        rms(&wet[4_800..9_600]),
        rms(&wet[14_400..19_200]),
        rms(&wet[28_800..33_600]),
        rms(&wet[48_000..52_800])
    );
    assert!((rms(wet) - 0.0874).abs() < 0.02, "reverb RMS {}", rms(wet));
    assert!((peak(wet) - 0.6281).abs() < 0.15, "reverb peak {}", peak(wet));
}

#[test]
fn the_formant_uses_helms_vowel_gain_and_partials() {
    let saw = render_fixture(false, |atlas, events| {
        push_event(
            events,
            atlas.voice(0).unwrap().oscillator,
            OSC_WAVEFORM,
            0,
            OscWaveform::Sawtooth.code(),
        );
    });
    let formant = render_fixture(true, |atlas, events| {
        let voice = atlas.voice(0).unwrap();
        push_event(
            events,
            voice.oscillator,
            OSC_WAVEFORM,
            0,
            OscWaveform::Sawtooth.code(),
        );
        let effects = atlas.effects().expect("the effects chain");
        push_event(events, effects.formant, FORMANT_ENABLED, 0, 1.0);
        push_event(events, effects.formant, FORMANT_X, 0, 0.5);
        push_event(events, effects.formant, FORMANT_Y, 0, 0.5);
    });
    let reference = steady_window(&saw);
    let wet = steady_window(&formant);
    println!("formant peak {:.4} rms {:.4}", peak(wet), rms(wet));
    let h1 = dft_amplitude(wet, 440.0, RATE);
    for (harmonic, helm) in [(2, -40.1), (3, -13.1), (5, -26.7), (6, -27.3), (8, -27.5)] {
        let measured = db_ratio(dft_amplitude(wet, 440.0 * harmonic as f64, RATE), h1);
        println!("formant H{harmonic}/H1 {measured:.2} dB (Helm {helm})");
    }
    let _ = reference;
    assert!(
        peak(wet) >= 2.09,
        "formant peak {} (Helm clamps at 2.1)",
        peak(wet)
    );
    assert!((rms(wet) - 1.8551).abs() < 0.35, "formant RMS {}", rms(wet));
    let h5 = db_ratio(dft_amplitude(wet, 2_200.0, RATE), h1);
    assert!((h5 - (-26.7)).abs() < 8.0, "formant H5/H1 {h5:.2} dB");
}

#[test]
fn stutter_matches_helms_level_and_roughness() {
    let stutter = render_fixture(true, |atlas, events| {
        let effects = atlas.effects().expect("the effects chain");
        push_event(events, effects.stutter, STUTTER_ENABLED, 0, 1.0);
        push_event(events, effects.stutter, STUTTER_RATE, 0, 8.0);
        push_event(events, effects.stutter, STUTTER_RESAMPLE_RATE, 0, 2.0);
        push_event(events, effects.stutter, STUTTER_SOFTNESS, 0, 20.0);
    });
    let wet = steady_window(&stutter);
    let profile = rms_envelope(wet, RATE, 0.010);
    let mean = profile.iter().sum::<f64>() / profile.len() as f64;
    let variance = profile.iter().map(|value| (value - mean).powi(2)).sum::<f64>() / profile.len() as f64;
    let deviation = variance.sqrt();
    println!(
        "stutter peak {:.4} rms {:.4} envelope mean {:.4} std {:.4}",
        peak(wet),
        rms(wet),
        mean,
        deviation
    );
    assert!((rms(wet) - 0.6614).abs() < 0.06, "stutter RMS {}", rms(wet));
    assert!((mean - 0.6449).abs() < 0.08, "stutter envelope mean {mean}");
    assert!(
        (deviation - 0.1467).abs() < 0.05,
        "stutter envelope std {deviation}"
    );
}

fn rms_envelope(samples: &[f64], sample_rate: f64, window_seconds: f64) -> Vec<f64> {
    let window = ((sample_rate * window_seconds) as usize).max(1);
    let mut out = Vec::new();
    let mut start = 0;
    while start + window <= samples.len() {
        let slice = &samples[start..start + window];
        out.push((slice.iter().map(|sample| sample * sample).sum::<f64>() / window as f64).sqrt());
        start += window;
    }
    out
}
