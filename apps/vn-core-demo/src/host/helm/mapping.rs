//! The Helm vocabulary: waveform code conversions and the source/target name tables the
//! route mapper reads.

use vn_audio::{ModulationSource, ModulationTarget};

pub(crate) fn helm_osc_waveform_to_ours(raw: f64) -> f64 {
    match raw.round() as i32 {
        0 => 0.0,
        1 => 1.0,
        2 => 2.0,
        3 => 4.0,
        4 => 3.0,
        5 => 6.0,
        6 => 7.0,
        7 => 8.0,
        8 => 9.0,
        9 => 10.0,
        10 => 11.0,
        _ => 0.0,
    }
}

pub(crate) fn our_osc_waveform_to_helm(code: f64) -> f64 {
    match code.round() as i32 {
        0 => 0.0,
        1 => 1.0,
        2 => 2.0,
        3 => 4.0,
        4 => 3.0,
        5 => 2.0,
        6 => 5.0,
        7 => 6.0,
        8 => 7.0,
        9 => 8.0,
        10 => 9.0,
        11 => 10.0,
        _ => 0.0,
    }
}

pub(crate) fn sub_waveform_to_ours(raw: f64) -> f64 {
    if raw.round() > 4.0 {
        0.0
    } else {
        helm_osc_waveform_to_ours(raw)
    }
}

pub(crate) fn our_sub_waveform_to_helm(code: f64) -> f64 {
    match code.round() as i32 {
        0 => 0.0,
        1 => 1.0,
        2 => 2.0,
        3 => 4.0,
        4 => 3.0,
        5 => 2.0,
        _ => 0.0,
    }
}

pub(crate) fn lfo_waveform_to_ours(raw: f64) -> f64 {
    raw.round().clamp(0.0, 10.0)
}

pub(crate) const HELM_SOURCES: &[(ModulationSource, &str)] = &[
    (ModulationSource::Velocity, "velocity"),
    (ModulationSource::Note, "note"),
    (ModulationSource::Aftertouch, "aftertouch"),
    (ModulationSource::Random, "random"),
    (ModulationSource::FilterEnvelope, "fil_envelope"),
    (ModulationSource::ModEnvelope, "mod_envelope"),
    (ModulationSource::PolyLfo, "poly_lfo"),
    (ModulationSource::MonoLfo1, "mono_lfo_1"),
    (ModulationSource::MonoLfo2, "mono_lfo_2"),
    (ModulationSource::StepSequencer, "step_sequencer"),
    (ModulationSource::ModWheel, "mod_wheel"),
    (ModulationSource::PitchWheel, "pitch_wheel"),
    (ModulationSource::AmplitudeEnvelope, "amp_envelope"),
];

pub(crate) fn source_to_helm(source: ModulationSource) -> Option<&'static str> {
    HELM_SOURCES
        .iter()
        .find(|(candidate, _)| *candidate == source)
        .map(|(_, name)| *name)
}

pub(crate) fn source_from_helm(name: &str) -> Option<ModulationSource> {
    let aliases: &[(&str, ModulationSource)] = &[
        ("pitch_bend", ModulationSource::PitchBend),
        ("gate", ModulationSource::Gate),
        ("timbre", ModulationSource::Timbre),
    ];
    HELM_SOURCES
        .iter()
        .find(|(_, helm_name)| *helm_name == name)
        .map(|(source, _)| *source)
        .or_else(|| {
            aliases
                .iter()
                .find(|(helm_name, _)| *helm_name == name)
                .map(|(_, source)| *source)
        })
}

// The target table's third field converts a Helm modulation amount to this engine's normalized
// route depth. Helm amounts are in the target control's displayed units; this engine's depth is
// relative to `ModulationTarget::full_scale`, whose units differ per target.

pub(crate) const HELM_TARGETS: &[(ModulationTarget, &str, f64)] = &[
    (ModulationTarget::Cutoff, "cutoff", 1.0 / 60.0),
    (ModulationTarget::AmpAttack, "amp_attack", 0.2),
    (ModulationTarget::AmpDecay, "amp_decay", 0.2),
    (ModulationTarget::AmpSustain, "amp_sustain", 1.0),
    (ModulationTarget::AmpRelease, "amp_release", 0.2),
    (ModulationTarget::FilterAttack, "fil_attack", 0.2),
    (ModulationTarget::FilterDecay, "fil_decay", 0.2),
    (ModulationTarget::FilterSustain, "fil_sustain", 1.0),
    (ModulationTarget::FilterRelease, "fil_release", 0.2),
    (ModulationTarget::ModAttack, "mod_attack", 0.2),
    (ModulationTarget::ModDecay, "mod_decay", 0.2),
    (ModulationTarget::ModSustain, "mod_sustain", 1.0),
    (ModulationTarget::ModRelease, "mod_release", 0.2),
    (ModulationTarget::Osc1Transpose, "osc_1_transpose", 1.0 / 48.0),
    (ModulationTarget::Osc1Tune, "osc_1_tune", 1.0),
    (ModulationTarget::Osc2Transpose, "osc_2_transpose", 1.0 / 48.0),
    (ModulationTarget::Osc2Tune, "osc_2_tune", 1.0),
    (
        ModulationTarget::OscFeedbackTranspose,
        "osc_feedback_transpose",
        1.0 / 24.0,
    ),
    (ModulationTarget::OscFeedbackTune, "osc_feedback_tune", 1.0),
    (ModulationTarget::Osc1Level, "osc_1_volume", 1.0),
    (ModulationTarget::Osc2Level, "osc_2_volume", 1.0),
    (ModulationTarget::SubLevel, "sub_volume", 1.0),
    (ModulationTarget::NoiseLevel, "noise_volume", 1.0),
    (ModulationTarget::CrossModulation, "cross_modulation", 2.0),
    (ModulationTarget::OscFeedbackAmount, "osc_feedback_amount", 1.0),
    (ModulationTarget::SubShuffle, "sub_shuffle", 1.0),
    (ModulationTarget::Osc1UnisonDetune, "osc_1_unison_detune", 0.01),
    (ModulationTarget::Osc2UnisonDetune, "osc_2_unison_detune", 0.01),
    (ModulationTarget::Resonance, "resonance", 2.5),
    (ModulationTarget::FilterBlend, "filter_blend", 1.0),
    (ModulationTarget::FilterDrive, "filter_drive", 0.05),
    (ModulationTarget::Keytrack, "keytrack", 1.0),
    (ModulationTarget::FilterEnvDepth, "fil_env_depth", 1.0 / 128.0),
    (ModulationTarget::PolyLfoFrequency, "poly_lfo_frequency", 0.25),
    (ModulationTarget::PolyLfoAmplitude, "poly_lfo_amplitude", 1.0),
    (ModulationTarget::MonoLfo1Frequency, "mono_lfo_1_frequency", 0.25),
    (ModulationTarget::MonoLfo2Frequency, "mono_lfo_2_frequency", 0.25),
    (ModulationTarget::MonoLfo1Amplitude, "mono_lfo_1_amplitude", 1.0),
    (ModulationTarget::MonoLfo2Amplitude, "mono_lfo_2_amplitude", 1.0),
    (ModulationTarget::DistortionDrive, "distortion_drive", 1.0 / 30.0),
    (ModulationTarget::DistortionMix, "distortion_mix", 1.0),
    (ModulationTarget::DelayFeedback, "delay_feedback", 100.0 / 95.0),
    (ModulationTarget::DelayMix, "delay_dry_wet", 1.0),
    (ModulationTarget::ReverbDamping, "reverb_damping", 1.0),
    (ModulationTarget::ReverbFeedback, "reverb_feedback", 1.0 / 0.19),
    (ModulationTarget::ReverbMix, "reverb_dry_wet", 1.0),
    (ModulationTarget::FormantX, "formant_x", 1.0),
    (ModulationTarget::FormantY, "formant_y", 1.0),
    (ModulationTarget::StutterSoftness, "stutter_softness", 1.0),
];

pub(crate) fn target_to_helm(target: ModulationTarget) -> Option<(&'static str, f64)> {
    HELM_TARGETS
        .iter()
        .find(|(candidate, _, _)| *candidate == target)
        .map(|(_, name, factor)| (*name, *factor))
}

pub(crate) fn target_from_helm(name: &str) -> Option<(ModulationTarget, f64)> {
    HELM_TARGETS
        .iter()
        .find(|(_, helm_name, _)| *helm_name == name)
        .map(|(target, _, factor)| (*target, *factor))
}
