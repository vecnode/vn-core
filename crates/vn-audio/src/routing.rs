//! The modulation source and target catalogue for a routed voice graph.
//!
//! The matrix itself only multiplies a source by a signed depth and sums into a target. This
//! module names the sources and targets a patch may use, validates a route list before a plan
//! is built and keeps the kind rules in one place. It is control-side data: nothing here runs
//! on the audio callback.
//!
//! The voice matrix owns up to [`MAX_MODULATION_ROWS`] rows. The shared matrix that will carry
//! shared targets in R3 is bounded by [`MAX_SHARED_MODULATION_ROWS`]; the catalogue already
//! names the shared target kind so validation can split the two lists when that matrix arrives.

use core::fmt;

use crate::effects::{
    DELAY_FEEDBACK_MODULATION_PERCENT, DELAY_MIX_MODULATION, DELAY_TIME_MODULATION_MS,
    DISTORTION_DRIVE_MODULATION_DB, DISTORTION_MIX_MODULATION, EffectModulationTarget, FORMANT_X_MODULATION,
    FORMANT_Y_MODULATION, REVERB_DAMPING_MODULATION, REVERB_FEEDBACK_MODULATION, REVERB_MIX_MODULATION,
    STUTTER_RATE_MODULATION_HZ, STUTTER_RESAMPLE_MODULATION_HZ, STUTTER_SOFTNESS_MODULATION_PERCENT,
};
use crate::error::GraphError;
use crate::filter::{
    BLEND_MODULATION_RANGE, CUTOFF_MODULATION_OCTAVES, DRIVE_MODULATION_PERCENT,
    ENV_DEPTH_MODULATION_SEMITONES, FilterModulationTarget, KEYTRACK_MODULATION_PERCENT,
    Q_MODULATION_OCTAVES,
};
use crate::lfo::{DEPTH_MODULATION_PERCENT, LfoModulationTarget, RATE_MODULATION_OCTAVES};
use crate::mixer::MASTER_GAIN_MODULATION_DB;
use crate::modulation::MAX_MODULATION_ROWS;
use crate::osc::{
    DETUNE_MODULATION_CENTS, FEEDBACK_TRANSPOSE_MODULATION_SEMITONES, FEEDBACK_TUNE_MODULATION_CENTS,
    OSCILLATOR_MODULATION_PERCENT, OscModulationTarget, TRANSPOSE_MODULATION_SEMITONES,
    TUNE_MODULATION_CENTS,
};
use crate::voice::{
    MATRIX_SHARED_TARGET_MASTER_GAIN, MATRIX_SHARED_TARGET_MONO_LFO_1_AMPLITUDE,
    MATRIX_SHARED_TARGET_MONO_LFO_1_FREQUENCY, MATRIX_SHARED_TARGET_MONO_LFO_2_AMPLITUDE,
    MATRIX_SHARED_TARGET_MONO_LFO_2_FREQUENCY, MATRIX_TARGET_AMP_ATTACK, MATRIX_TARGET_AMP_CURVE,
    MATRIX_TARGET_AMP_DECAY, MATRIX_TARGET_AMP_DELAY, MATRIX_TARGET_AMP_HOLD, MATRIX_TARGET_AMP_RELEASE,
    MATRIX_TARGET_AMP_SUSTAIN, MATRIX_TARGET_CROSS_MODULATION, MATRIX_TARGET_CUTOFF,
    MATRIX_TARGET_FILTER_ATTACK, MATRIX_TARGET_FILTER_BLEND, MATRIX_TARGET_FILTER_CURVE,
    MATRIX_TARGET_FILTER_DECAY, MATRIX_TARGET_FILTER_DELAY, MATRIX_TARGET_FILTER_DRIVE,
    MATRIX_TARGET_FILTER_ENV_DEPTH, MATRIX_TARGET_FILTER_HOLD, MATRIX_TARGET_FILTER_RELEASE,
    MATRIX_TARGET_FILTER_SUSTAIN, MATRIX_TARGET_GAIN, MATRIX_TARGET_KEYTRACK, MATRIX_TARGET_MOD_ATTACK,
    MATRIX_TARGET_MOD_CURVE, MATRIX_TARGET_MOD_DECAY, MATRIX_TARGET_MOD_DELAY, MATRIX_TARGET_MOD_HOLD,
    MATRIX_TARGET_MOD_RELEASE, MATRIX_TARGET_MOD_SUSTAIN, MATRIX_TARGET_NOISE_LEVEL,
    MATRIX_TARGET_OSC_1_LEVEL, MATRIX_TARGET_OSC_1_TRANSPOSE, MATRIX_TARGET_OSC_1_TUNE,
    MATRIX_TARGET_OSC_1_UNISON_DETUNE, MATRIX_TARGET_OSC_2_LEVEL, MATRIX_TARGET_OSC_2_TRANSPOSE,
    MATRIX_TARGET_OSC_2_TUNE, MATRIX_TARGET_OSC_2_UNISON_DETUNE, MATRIX_TARGET_OSC_FEEDBACK_AMOUNT,
    MATRIX_TARGET_OSC_FEEDBACK_TRANSPOSE, MATRIX_TARGET_OSC_FEEDBACK_TUNE, MATRIX_TARGET_POLY_LFO_AMPLITUDE,
    MATRIX_TARGET_POLY_LFO_FREQUENCY, MATRIX_TARGET_PULSE_WIDTH, MATRIX_TARGET_RESONANCE,
    MATRIX_TARGET_SATURATION, MATRIX_TARGET_SUB_LEVEL, MATRIX_TARGET_SUB_SHUFFLE,
};

/// The most routes a future shared matrix can hold.
///
/// The shared matrix itself arrives with the shared targets in R3; the bound is part of the
/// R1 route contract so a plan cannot be promised more rows than the shared stage will hold.
pub const MAX_SHARED_MODULATION_ROWS: usize = 16;

/// The full-scale time offered by one envelope-time modulation input, in milliseconds.
const ENVELOPE_TIME_SCALE_MS: f64 = 5_000.0;
/// The full-scale value of an envelope percentage modulation input (sustain and curve).
const ENVELOPE_PERCENT_SCALE: f64 = 100.0;

/// Whether a source carries one instrument-wide value or one value per voice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModulationSourceKind {
    /// A shared value; it may feed a voice or a shared target.
    Mono,
    /// A per-voice value; it may feed only a voice target.
    Poly,
}

/// Whether a target is applied per voice or once for the instrument.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModulationTargetKind {
    /// A parameter inside each voice.
    Voice,
    /// A parameter of a shared node (a shared LFO, an effect or the master mixer).
    Shared,
}

/// A signal a route can use as its source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModulationSource {
    /// Note velocity, `0..=1`.
    Velocity,
    /// MIDI key, normalized to `0..=1`.
    Note,
    /// Channel aftertouch as the voice sees it.
    Aftertouch,
    /// The voice gate, `0` or `1`.
    Gate,
    /// Performance pitch bend, `-1..=1`.
    PitchBend,
    /// Deterministic per-voice random, `-1..=1`.
    Random,
    /// The filter-envelope level.
    FilterEnvelope,
    /// The modulation-envelope level.
    ModEnvelope,
    /// The per-voice LFO output.
    PolyLfo,
    /// The first shared LFO output.
    MonoLfo1,
    /// The second shared LFO output.
    MonoLfo2,
    /// The smoothed step-sequencer value.
    StepSequencer,
    /// Mod-wheel (CC 1) value, `0..=1`.
    ModWheel,
    /// Raw pitch-wheel value, `-1..=1`.
    PitchWheel,
    /// The amplitude-envelope level, before the voice audio is multiplied by it.
    AmplitudeEnvelope,
    /// MPE timbre (CC 74), `0..=1`, per voice on a member channel.
    Timbre,
}

impl ModulationSource {
    /// Every source, in the catalogue's stable order.
    pub const ALL: [Self; 16] = [
        Self::Velocity,
        Self::Note,
        Self::Aftertouch,
        Self::Gate,
        Self::PitchBend,
        Self::Random,
        Self::FilterEnvelope,
        Self::ModEnvelope,
        Self::PolyLfo,
        Self::MonoLfo1,
        Self::MonoLfo2,
        Self::StepSequencer,
        Self::ModWheel,
        Self::PitchWheel,
        Self::AmplitudeEnvelope,
        Self::Timbre,
    ];

    /// The stable patch key.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Velocity => "velocity",
            Self::Note => "note",
            Self::Aftertouch => "aftertouch",
            Self::Gate => "gate",
            Self::PitchBend => "pitch_bend",
            Self::Random => "random",
            Self::FilterEnvelope => "filter_envelope",
            Self::ModEnvelope => "mod_envelope",
            Self::PolyLfo => "poly_lfo",
            Self::MonoLfo1 => "mono_lfo_1",
            Self::MonoLfo2 => "mono_lfo_2",
            Self::StepSequencer => "step_sequencer",
            Self::ModWheel => "mod_wheel",
            Self::PitchWheel => "pitch_wheel",
            Self::AmplitudeEnvelope => "amp_envelope",
            Self::Timbre => "timbre",
        }
    }

    /// The human label used by the page.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Velocity => "Velocity",
            Self::Note => "Note",
            Self::Aftertouch => "Aftertouch",
            Self::Gate => "Gate",
            Self::PitchBend => "Pitch bend",
            Self::Random => "Random",
            Self::FilterEnvelope => "Filter env",
            Self::ModEnvelope => "Mod env",
            Self::PolyLfo => "Poly LFO",
            Self::MonoLfo1 => "LFO 1",
            Self::MonoLfo2 => "LFO 2",
            Self::StepSequencer => "Step seq",
            Self::ModWheel => "Mod wheel",
            Self::PitchWheel => "Pitch wheel",
            Self::AmplitudeEnvelope => "Amp env",
            Self::Timbre => "Timbre",
        }
    }

    /// Whether the source is shared or per voice.
    #[must_use]
    pub const fn kind(self) -> ModulationSourceKind {
        match self {
            Self::MonoLfo1 | Self::MonoLfo2 | Self::StepSequencer | Self::ModWheel | Self::PitchWheel => {
                ModulationSourceKind::Mono
            }
            _ => ModulationSourceKind::Poly,
        }
    }

    /// The catalogue position, used to index small fixed route tables.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Resolve a patch key to a source.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|source| source.key() == key)
    }

    /// Whether the builder has the node that produces this source.
    #[must_use]
    pub const fn is_available(self, features: RouteFeatures) -> bool {
        match self {
            Self::MonoLfo1 => features.shared_lfos >= 1,
            Self::MonoLfo2 => features.shared_lfos >= 2,
            Self::FilterEnvelope => features.filter_envelope,
            Self::ModEnvelope => features.mod_envelope,
            Self::AmplitudeEnvelope => true,
            Self::PolyLfo => features.poly_lfo,
            Self::StepSequencer => features.step_sequencer,
            _ => true,
        }
    }
}

/// A parameter a route can drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModulationTarget {
    /// The velocity-to-amplitude gain target.
    AmpGain,
    /// The filter cutoff target.
    Cutoff,
    /// Amplitude-envelope attack time.
    AmpAttack,
    /// Amplitude-envelope decay time.
    AmpDecay,
    /// Amplitude-envelope sustain.
    AmpSustain,
    /// Amplitude-envelope release time.
    AmpRelease,
    /// Amplitude-envelope delay time.
    AmpDelay,
    /// Amplitude-envelope hold time.
    AmpHold,
    /// Amplitude-envelope curve.
    AmpCurve,
    /// Filter-envelope attack time.
    FilterAttack,
    /// Filter-envelope decay time.
    FilterDecay,
    /// Filter-envelope sustain.
    FilterSustain,
    /// Filter-envelope release time.
    FilterRelease,
    /// Filter-envelope delay time.
    FilterDelay,
    /// Filter-envelope hold time.
    FilterHold,
    /// Filter-envelope curve.
    FilterCurve,
    /// Modulation-envelope attack time.
    ModAttack,
    /// Modulation-envelope decay time.
    ModDecay,
    /// Modulation-envelope sustain.
    ModSustain,
    /// Modulation-envelope release time.
    ModRelease,
    /// Modulation-envelope delay time.
    ModDelay,
    /// Modulation-envelope hold time.
    ModHold,
    /// Modulation-envelope curve.
    ModCurve,
    /// Primary oscillator transpose.
    Osc1Transpose,
    /// Primary oscillator fine tune.
    Osc1Tune,
    /// Second oscillator transpose.
    Osc2Transpose,
    /// Second oscillator fine tune.
    Osc2Tune,
    /// Feedback oscillator transpose.
    OscFeedbackTranspose,
    /// Feedback oscillator fine tune.
    OscFeedbackTune,
    /// Primary oscillator level.
    Osc1Level,
    /// Second oscillator level.
    Osc2Level,
    /// Sub oscillator level.
    SubLevel,
    /// Noise level.
    NoiseLevel,
    /// Bidirectional cross modulation.
    CrossModulation,
    /// Oscillator feedback amount.
    OscFeedbackAmount,
    /// Oscillator saturation.
    Saturation,
    /// Pulse width.
    PulseWidth,
    /// Sub oscillator phase shuffle.
    SubShuffle,
    /// Primary oscillator unison detune.
    Osc1UnisonDetune,
    /// Second oscillator unison detune.
    Osc2UnisonDetune,
    /// Filter resonance.
    Resonance,
    /// Filter pass blend.
    FilterBlend,
    /// Filter input drive.
    FilterDrive,
    /// Filter keytrack amount.
    Keytrack,
    /// Filter-envelope depth.
    FilterEnvDepth,
    /// Per-voice LFO rate.
    PolyLfoFrequency,
    /// Per-voice LFO depth.
    PolyLfoAmplitude,
    /// First shared LFO rate.
    MonoLfo1Frequency,
    /// Second shared LFO rate.
    MonoLfo2Frequency,
    /// First shared LFO depth.
    MonoLfo1Amplitude,
    /// Second shared LFO depth.
    MonoLfo2Amplitude,
    /// Master mixer gain.
    MasterGain,
    /// Distortion drive.
    DistortionDrive,
    /// Distortion mix.
    DistortionMix,
    /// Delay time.
    DelayTime,
    /// Delay feedback.
    DelayFeedback,
    /// Delay mix.
    DelayMix,
    /// Reverb damping.
    ReverbDamping,
    /// Reverb feedback.
    ReverbFeedback,
    /// Reverb mix.
    ReverbMix,
    /// Formant X.
    FormantX,
    /// Formant Y.
    FormantY,
    /// Stutter rate.
    StutterRate,
    /// Stutter resample rate.
    StutterResampleRate,
    /// Stutter softness.
    StutterSoftness,
}

impl ModulationTarget {
    /// Every target, in the catalogue's stable order.
    pub const ALL: [Self; 65] = [
        Self::AmpGain,
        Self::Cutoff,
        Self::AmpAttack,
        Self::AmpDecay,
        Self::AmpSustain,
        Self::AmpRelease,
        Self::AmpDelay,
        Self::AmpHold,
        Self::AmpCurve,
        Self::FilterAttack,
        Self::FilterDecay,
        Self::FilterSustain,
        Self::FilterRelease,
        Self::FilterDelay,
        Self::FilterHold,
        Self::FilterCurve,
        Self::ModAttack,
        Self::ModDecay,
        Self::ModSustain,
        Self::ModRelease,
        Self::ModDelay,
        Self::ModHold,
        Self::ModCurve,
        Self::Osc1Transpose,
        Self::Osc1Tune,
        Self::Osc2Transpose,
        Self::Osc2Tune,
        Self::OscFeedbackTranspose,
        Self::OscFeedbackTune,
        Self::Osc1Level,
        Self::Osc2Level,
        Self::SubLevel,
        Self::NoiseLevel,
        Self::CrossModulation,
        Self::OscFeedbackAmount,
        Self::Saturation,
        Self::PulseWidth,
        Self::SubShuffle,
        Self::Osc1UnisonDetune,
        Self::Osc2UnisonDetune,
        Self::Resonance,
        Self::FilterBlend,
        Self::FilterDrive,
        Self::Keytrack,
        Self::FilterEnvDepth,
        Self::PolyLfoFrequency,
        Self::PolyLfoAmplitude,
        Self::MonoLfo1Frequency,
        Self::MonoLfo2Frequency,
        Self::MonoLfo1Amplitude,
        Self::MonoLfo2Amplitude,
        Self::MasterGain,
        Self::DistortionDrive,
        Self::DistortionMix,
        Self::DelayTime,
        Self::DelayFeedback,
        Self::DelayMix,
        Self::ReverbDamping,
        Self::ReverbFeedback,
        Self::ReverbMix,
        Self::FormantX,
        Self::FormantY,
        Self::StutterRate,
        Self::StutterResampleRate,
        Self::StutterSoftness,
    ];

    /// The shared targets, in the shared matrix's stable order.
    pub const SHARED_TARGETS: [Self; 18] = [
        Self::MonoLfo1Frequency,
        Self::MonoLfo2Frequency,
        Self::MonoLfo1Amplitude,
        Self::MonoLfo2Amplitude,
        Self::MasterGain,
        Self::DistortionDrive,
        Self::DistortionMix,
        Self::DelayTime,
        Self::DelayFeedback,
        Self::DelayMix,
        Self::ReverbDamping,
        Self::ReverbFeedback,
        Self::ReverbMix,
        Self::FormantX,
        Self::FormantY,
        Self::StutterRate,
        Self::StutterResampleRate,
        Self::StutterSoftness,
    ];

    /// How many targets belong to the per-voice matrix.
    #[must_use]
    pub const fn voice_target_count() -> usize {
        Self::ALL.len() - Self::SHARED_TARGETS.len()
    }

    /// The stable patch key.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::AmpGain => "amp_gain",
            Self::Cutoff => "cutoff",
            Self::AmpAttack => "amp_attack",
            Self::AmpDecay => "amp_decay",
            Self::AmpSustain => "amp_sustain",
            Self::AmpRelease => "amp_release",
            Self::AmpDelay => "amp_delay",
            Self::AmpHold => "amp_hold",
            Self::AmpCurve => "amp_curve",
            Self::FilterAttack => "filter_attack",
            Self::FilterDecay => "filter_decay",
            Self::FilterSustain => "filter_sustain",
            Self::FilterRelease => "filter_release",
            Self::FilterDelay => "filter_delay",
            Self::FilterHold => "filter_hold",
            Self::FilterCurve => "filter_curve",
            Self::ModAttack => "mod_attack",
            Self::ModDecay => "mod_decay",
            Self::ModSustain => "mod_sustain",
            Self::ModRelease => "mod_release",
            Self::ModDelay => "mod_delay",
            Self::ModHold => "mod_hold",
            Self::ModCurve => "mod_curve",
            Self::Osc1Transpose => "osc_1_transpose",
            Self::Osc1Tune => "osc_1_tune",
            Self::Osc2Transpose => "osc_2_transpose",
            Self::Osc2Tune => "osc_2_tune",
            Self::OscFeedbackTranspose => "osc_feedback_transpose",
            Self::OscFeedbackTune => "osc_feedback_tune",
            Self::Osc1Level => "osc_1_level",
            Self::Osc2Level => "osc_2_level",
            Self::SubLevel => "sub_level",
            Self::NoiseLevel => "noise_level",
            Self::CrossModulation => "cross_modulation",
            Self::OscFeedbackAmount => "osc_feedback_amount",
            Self::Saturation => "saturation",
            Self::PulseWidth => "pulse_width",
            Self::SubShuffle => "sub_shuffle",
            Self::Osc1UnisonDetune => "osc_1_unison_detune",
            Self::Osc2UnisonDetune => "osc_2_unison_detune",
            Self::Resonance => "resonance",
            Self::FilterBlend => "filter_blend",
            Self::FilterDrive => "filter_drive",
            Self::Keytrack => "keytrack",
            Self::FilterEnvDepth => "filter_env_depth",
            Self::PolyLfoFrequency => "poly_lfo_frequency",
            Self::PolyLfoAmplitude => "poly_lfo_amplitude",
            Self::MonoLfo1Frequency => "mono_lfo_1_frequency",
            Self::MonoLfo2Frequency => "mono_lfo_2_frequency",
            Self::MonoLfo1Amplitude => "mono_lfo_1_amplitude",
            Self::MonoLfo2Amplitude => "mono_lfo_2_amplitude",
            Self::MasterGain => "master_gain",
            Self::DistortionDrive => "distortion_drive",
            Self::DistortionMix => "distortion_mix",
            Self::DelayTime => "delay_time",
            Self::DelayFeedback => "delay_feedback",
            Self::DelayMix => "delay_mix",
            Self::ReverbDamping => "reverb_damping",
            Self::ReverbFeedback => "reverb_feedback",
            Self::ReverbMix => "reverb_mix",
            Self::FormantX => "formant_x",
            Self::FormantY => "formant_y",
            Self::StutterRate => "stutter_rate",
            Self::StutterResampleRate => "stutter_resample_rate",
            Self::StutterSoftness => "stutter_softness",
        }
    }

    /// The human label used by the page.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::AmpGain => "Amp gain",
            Self::Cutoff => "Cutoff",
            Self::AmpAttack => "Amp attack",
            Self::AmpDecay => "Amp decay",
            Self::AmpSustain => "Amp sustain",
            Self::AmpRelease => "Amp release",
            Self::AmpDelay => "Amp delay",
            Self::AmpHold => "Amp hold",
            Self::AmpCurve => "Amp curve",
            Self::FilterAttack => "Filter attack",
            Self::FilterDecay => "Filter decay",
            Self::FilterSustain => "Filter sustain",
            Self::FilterRelease => "Filter release",
            Self::FilterDelay => "Filter delay",
            Self::FilterHold => "Filter hold",
            Self::FilterCurve => "Filter curve",
            Self::ModAttack => "Mod attack",
            Self::ModDecay => "Mod decay",
            Self::ModSustain => "Mod sustain",
            Self::ModRelease => "Mod release",
            Self::ModDelay => "Mod delay",
            Self::ModHold => "Mod hold",
            Self::ModCurve => "Mod curve",
            Self::Osc1Transpose => "Osc 1 transpose",
            Self::Osc1Tune => "Osc 1 tune",
            Self::Osc2Transpose => "Osc 2 transpose",
            Self::Osc2Tune => "Osc 2 tune",
            Self::OscFeedbackTranspose => "Feedback transpose",
            Self::OscFeedbackTune => "Feedback tune",
            Self::Osc1Level => "Osc 1 level",
            Self::Osc2Level => "Osc 2 level",
            Self::SubLevel => "Sub level",
            Self::NoiseLevel => "Noise level",
            Self::CrossModulation => "Cross modulation",
            Self::OscFeedbackAmount => "Feedback amount",
            Self::Saturation => "Saturation",
            Self::PulseWidth => "Pulse width",
            Self::SubShuffle => "Sub shuffle",
            Self::Osc1UnisonDetune => "Osc 1 detune",
            Self::Osc2UnisonDetune => "Osc 2 detune",
            Self::Resonance => "Resonance",
            Self::FilterBlend => "Filter blend",
            Self::FilterDrive => "Filter drive",
            Self::Keytrack => "Keytrack",
            Self::FilterEnvDepth => "Filter env depth",
            Self::PolyLfoFrequency => "Poly LFO rate",
            Self::PolyLfoAmplitude => "Poly LFO depth",
            Self::MonoLfo1Frequency => "LFO 1 rate",
            Self::MonoLfo2Frequency => "LFO 2 rate",
            Self::MonoLfo1Amplitude => "LFO 1 depth",
            Self::MonoLfo2Amplitude => "LFO 2 depth",
            Self::MasterGain => "Master gain",
            Self::DistortionDrive => "Distortion drive",
            Self::DistortionMix => "Distortion mix",
            Self::DelayTime => "Delay time",
            Self::DelayFeedback => "Delay feedback",
            Self::DelayMix => "Delay mix",
            Self::ReverbDamping => "Reverb damping",
            Self::ReverbFeedback => "Reverb feedback",
            Self::ReverbMix => "Reverb mix",
            Self::FormantX => "Formant X",
            Self::FormantY => "Formant Y",
            Self::StutterRate => "Stutter rate",
            Self::StutterResampleRate => "Stutter resample",
            Self::StutterSoftness => "Stutter softness",
        }
    }

    /// Whether the target is per voice or shared.
    #[must_use]
    pub const fn kind(self) -> ModulationTargetKind {
        match self {
            Self::AmpGain
            | Self::Cutoff
            | Self::AmpAttack
            | Self::AmpDecay
            | Self::AmpSustain
            | Self::AmpRelease
            | Self::AmpDelay
            | Self::AmpHold
            | Self::AmpCurve
            | Self::FilterAttack
            | Self::FilterDecay
            | Self::FilterSustain
            | Self::FilterRelease
            | Self::FilterDelay
            | Self::FilterHold
            | Self::FilterCurve
            | Self::ModAttack
            | Self::ModDecay
            | Self::ModSustain
            | Self::ModRelease
            | Self::ModDelay
            | Self::ModHold
            | Self::ModCurve
            | Self::Osc1Transpose
            | Self::Osc1Tune
            | Self::Osc2Transpose
            | Self::Osc2Tune
            | Self::OscFeedbackTranspose
            | Self::OscFeedbackTune
            | Self::Osc1Level
            | Self::Osc2Level
            | Self::SubLevel
            | Self::NoiseLevel
            | Self::CrossModulation
            | Self::OscFeedbackAmount
            | Self::Saturation
            | Self::PulseWidth
            | Self::SubShuffle
            | Self::Osc1UnisonDetune
            | Self::Osc2UnisonDetune
            | Self::Resonance
            | Self::FilterBlend
            | Self::FilterDrive
            | Self::Keytrack
            | Self::FilterEnvDepth
            | Self::PolyLfoFrequency
            | Self::PolyLfoAmplitude => ModulationTargetKind::Voice,
            Self::MonoLfo1Frequency
            | Self::MonoLfo2Frequency
            | Self::MonoLfo1Amplitude
            | Self::MonoLfo2Amplitude
            | Self::MasterGain
            | Self::DistortionDrive
            | Self::DistortionMix
            | Self::DelayTime
            | Self::DelayFeedback
            | Self::DelayMix
            | Self::ReverbDamping
            | Self::ReverbFeedback
            | Self::ReverbMix
            | Self::FormantX
            | Self::FormantY
            | Self::StutterRate
            | Self::StutterResampleRate
            | Self::StutterSoftness => ModulationTargetKind::Shared,
        }
    }

    /// The unit of the audited full-scale offset.
    #[must_use]
    pub const fn unit(self) -> &'static str {
        match self {
            Self::AmpGain => "",
            Self::Cutoff => "oct",
            Self::AmpSustain
            | Self::AmpCurve
            | Self::FilterSustain
            | Self::FilterCurve
            | Self::ModSustain
            | Self::ModCurve => "%",
            Self::Osc1Transpose | Self::Osc2Transpose | Self::OscFeedbackTranspose => "semitones",
            Self::Osc1Tune | Self::Osc2Tune | Self::OscFeedbackTune => "cents",
            Self::Osc1UnisonDetune | Self::Osc2UnisonDetune => "cents",
            Self::Osc1Level
            | Self::Osc2Level
            | Self::SubLevel
            | Self::NoiseLevel
            | Self::CrossModulation
            | Self::OscFeedbackAmount
            | Self::Saturation
            | Self::PulseWidth
            | Self::SubShuffle => "%",
            Self::Resonance => "oct",
            Self::FilterBlend => "blend",
            Self::FilterDrive | Self::Keytrack => "%",
            Self::FilterEnvDepth => "semitones",
            Self::PolyLfoFrequency => "oct",
            Self::PolyLfoAmplitude => "%",
            Self::MonoLfo1Frequency | Self::MonoLfo2Frequency => "oct",
            Self::MonoLfo1Amplitude | Self::MonoLfo2Amplitude => "%",
            Self::MasterGain => "dB",
            Self::DistortionDrive => "dB",
            Self::DistortionMix | Self::DelayMix | Self::ReverbMix => "mix",
            Self::ReverbDamping => "damping",
            Self::ReverbFeedback => "feedback",
            Self::FormantX | Self::FormantY => "position",
            Self::DelayTime => "ms",
            Self::DelayFeedback | Self::StutterSoftness => "%",
            Self::StutterRate | Self::StutterResampleRate => "Hz",
            _ => "ms",
        }
    }

    /// The offset that a depth of `1.0` adds to the target parameter.
    #[must_use]
    pub const fn full_scale(self) -> f64 {
        match self {
            Self::AmpGain => 1.0,
            Self::Cutoff => CUTOFF_MODULATION_OCTAVES,
            Self::AmpSustain
            | Self::AmpCurve
            | Self::FilterSustain
            | Self::FilterCurve
            | Self::ModSustain
            | Self::ModCurve => ENVELOPE_PERCENT_SCALE,
            Self::Osc1Transpose | Self::Osc2Transpose => TRANSPOSE_MODULATION_SEMITONES,
            Self::OscFeedbackTranspose => FEEDBACK_TRANSPOSE_MODULATION_SEMITONES,
            Self::Osc1Tune | Self::Osc2Tune => TUNE_MODULATION_CENTS,
            Self::OscFeedbackTune => FEEDBACK_TUNE_MODULATION_CENTS,
            Self::Osc1UnisonDetune | Self::Osc2UnisonDetune => DETUNE_MODULATION_CENTS,
            Self::Osc1Level
            | Self::Osc2Level
            | Self::SubLevel
            | Self::NoiseLevel
            | Self::CrossModulation
            | Self::OscFeedbackAmount
            | Self::Saturation
            | Self::PulseWidth
            | Self::SubShuffle => OSCILLATOR_MODULATION_PERCENT,
            Self::Resonance => Q_MODULATION_OCTAVES,
            Self::FilterBlend => BLEND_MODULATION_RANGE,
            Self::FilterDrive => DRIVE_MODULATION_PERCENT,
            Self::Keytrack => KEYTRACK_MODULATION_PERCENT,
            Self::FilterEnvDepth => ENV_DEPTH_MODULATION_SEMITONES,
            Self::PolyLfoFrequency => RATE_MODULATION_OCTAVES,
            Self::PolyLfoAmplitude => DEPTH_MODULATION_PERCENT,
            Self::MonoLfo1Frequency | Self::MonoLfo2Frequency => RATE_MODULATION_OCTAVES,
            Self::MonoLfo1Amplitude | Self::MonoLfo2Amplitude => DEPTH_MODULATION_PERCENT,
            Self::MasterGain => MASTER_GAIN_MODULATION_DB,
            Self::DistortionDrive => DISTORTION_DRIVE_MODULATION_DB,
            Self::DistortionMix => DISTORTION_MIX_MODULATION,
            Self::DelayTime => DELAY_TIME_MODULATION_MS,
            Self::DelayFeedback => DELAY_FEEDBACK_MODULATION_PERCENT,
            Self::DelayMix => DELAY_MIX_MODULATION,
            Self::ReverbDamping => REVERB_DAMPING_MODULATION,
            Self::ReverbFeedback => REVERB_FEEDBACK_MODULATION,
            Self::ReverbMix => REVERB_MIX_MODULATION,
            Self::FormantX => FORMANT_X_MODULATION,
            Self::FormantY => FORMANT_Y_MODULATION,
            Self::StutterRate => STUTTER_RATE_MODULATION_HZ,
            Self::StutterResampleRate => STUTTER_RESAMPLE_MODULATION_HZ,
            Self::StutterSoftness => STUTTER_SOFTNESS_MODULATION_PERCENT,
            _ => ENVELOPE_TIME_SCALE_MS,
        }
    }

    /// The compiled matrix target channel for a voice target.
    #[must_use]
    pub const fn voice_target_index(self) -> usize {
        match self {
            Self::AmpGain => MATRIX_TARGET_GAIN,
            Self::Cutoff => MATRIX_TARGET_CUTOFF,
            Self::AmpAttack => MATRIX_TARGET_AMP_ATTACK,
            Self::AmpDecay => MATRIX_TARGET_AMP_DECAY,
            Self::AmpSustain => MATRIX_TARGET_AMP_SUSTAIN,
            Self::AmpRelease => MATRIX_TARGET_AMP_RELEASE,
            Self::AmpDelay => MATRIX_TARGET_AMP_DELAY,
            Self::AmpHold => MATRIX_TARGET_AMP_HOLD,
            Self::AmpCurve => MATRIX_TARGET_AMP_CURVE,
            Self::FilterAttack => MATRIX_TARGET_FILTER_ATTACK,
            Self::FilterDecay => MATRIX_TARGET_FILTER_DECAY,
            Self::FilterSustain => MATRIX_TARGET_FILTER_SUSTAIN,
            Self::FilterRelease => MATRIX_TARGET_FILTER_RELEASE,
            Self::FilterDelay => MATRIX_TARGET_FILTER_DELAY,
            Self::FilterHold => MATRIX_TARGET_FILTER_HOLD,
            Self::FilterCurve => MATRIX_TARGET_FILTER_CURVE,
            Self::ModAttack => MATRIX_TARGET_MOD_ATTACK,
            Self::ModDecay => MATRIX_TARGET_MOD_DECAY,
            Self::ModSustain => MATRIX_TARGET_MOD_SUSTAIN,
            Self::ModRelease => MATRIX_TARGET_MOD_RELEASE,
            Self::ModDelay => MATRIX_TARGET_MOD_DELAY,
            Self::ModHold => MATRIX_TARGET_MOD_HOLD,
            Self::ModCurve => MATRIX_TARGET_MOD_CURVE,
            Self::Osc1Transpose => MATRIX_TARGET_OSC_1_TRANSPOSE,
            Self::Osc1Tune => MATRIX_TARGET_OSC_1_TUNE,
            Self::Osc2Transpose => MATRIX_TARGET_OSC_2_TRANSPOSE,
            Self::Osc2Tune => MATRIX_TARGET_OSC_2_TUNE,
            Self::OscFeedbackTranspose => MATRIX_TARGET_OSC_FEEDBACK_TRANSPOSE,
            Self::OscFeedbackTune => MATRIX_TARGET_OSC_FEEDBACK_TUNE,
            Self::Osc1Level => MATRIX_TARGET_OSC_1_LEVEL,
            Self::Osc2Level => MATRIX_TARGET_OSC_2_LEVEL,
            Self::SubLevel => MATRIX_TARGET_SUB_LEVEL,
            Self::NoiseLevel => MATRIX_TARGET_NOISE_LEVEL,
            Self::CrossModulation => MATRIX_TARGET_CROSS_MODULATION,
            Self::OscFeedbackAmount => MATRIX_TARGET_OSC_FEEDBACK_AMOUNT,
            Self::Saturation => MATRIX_TARGET_SATURATION,
            Self::PulseWidth => MATRIX_TARGET_PULSE_WIDTH,
            Self::SubShuffle => MATRIX_TARGET_SUB_SHUFFLE,
            Self::Osc1UnisonDetune => MATRIX_TARGET_OSC_1_UNISON_DETUNE,
            Self::Osc2UnisonDetune => MATRIX_TARGET_OSC_2_UNISON_DETUNE,
            Self::Resonance => MATRIX_TARGET_RESONANCE,
            Self::FilterBlend => MATRIX_TARGET_FILTER_BLEND,
            Self::FilterDrive => MATRIX_TARGET_FILTER_DRIVE,
            Self::Keytrack => MATRIX_TARGET_KEYTRACK,
            Self::FilterEnvDepth => MATRIX_TARGET_FILTER_ENV_DEPTH,
            Self::PolyLfoFrequency => MATRIX_TARGET_POLY_LFO_FREQUENCY,
            Self::PolyLfoAmplitude => MATRIX_TARGET_POLY_LFO_AMPLITUDE,
            Self::MonoLfo1Frequency => MATRIX_SHARED_TARGET_MONO_LFO_1_FREQUENCY,
            Self::MonoLfo2Frequency => MATRIX_SHARED_TARGET_MONO_LFO_2_FREQUENCY,
            Self::MonoLfo1Amplitude => MATRIX_SHARED_TARGET_MONO_LFO_1_AMPLITUDE,
            Self::MonoLfo2Amplitude => MATRIX_SHARED_TARGET_MONO_LFO_2_AMPLITUDE,
            Self::MasterGain => MATRIX_SHARED_TARGET_MASTER_GAIN,
            Self::DistortionDrive => 5,
            Self::DistortionMix => 6,
            Self::DelayTime => 7,
            Self::DelayFeedback => 8,
            Self::DelayMix => 9,
            Self::ReverbDamping => 10,
            Self::ReverbFeedback => 11,
            Self::ReverbMix => 12,
            Self::FormantX => 13,
            Self::FormantY => 14,
            Self::StutterRate => 15,
            Self::StutterResampleRate => 16,
            Self::StutterSoftness => 17,
        }
    }

    /// The shared-matrix target channel, for a shared target.
    #[must_use]
    pub const fn shared_target_index(self) -> Option<usize> {
        match self.kind() {
            ModulationTargetKind::Voice => None,
            ModulationTargetKind::Shared => Some(self.voice_target_index()),
        }
    }

    /// The shared LFO and input a shared LFO target drives, if any.
    #[must_use]
    pub const fn shared_lfo_target(self) -> Option<(usize, LfoModulationTarget)> {
        match self {
            Self::MonoLfo1Frequency => Some((0, LfoModulationTarget::Frequency)),
            Self::MonoLfo2Frequency => Some((1, LfoModulationTarget::Frequency)),
            Self::MonoLfo1Amplitude => Some((0, LfoModulationTarget::Amplitude)),
            Self::MonoLfo2Amplitude => Some((1, LfoModulationTarget::Amplitude)),
            _ => None,
        }
    }

    /// The effect modulation input this target drives, when it has one.
    #[must_use]
    pub const fn effect_modulation(self) -> Option<EffectModulationTarget> {
        match self {
            Self::DistortionDrive => Some(EffectModulationTarget::DistortionDrive),
            Self::DistortionMix => Some(EffectModulationTarget::DistortionMix),
            Self::DelayTime => Some(EffectModulationTarget::DelayTime),
            Self::DelayFeedback => Some(EffectModulationTarget::DelayFeedback),
            Self::DelayMix => Some(EffectModulationTarget::DelayMix),
            Self::ReverbDamping => Some(EffectModulationTarget::ReverbDamping),
            Self::ReverbFeedback => Some(EffectModulationTarget::ReverbFeedback),
            Self::ReverbMix => Some(EffectModulationTarget::ReverbMix),
            Self::FormantX => Some(EffectModulationTarget::FormantX),
            Self::FormantY => Some(EffectModulationTarget::FormantY),
            Self::StutterRate => Some(EffectModulationTarget::StutterRate),
            Self::StutterResampleRate => Some(EffectModulationTarget::StutterResampleRate),
            Self::StutterSoftness => Some(EffectModulationTarget::StutterSoftness),
            _ => None,
        }
    }

    /// The shared LFO source whose output this target would drive, if any.
    #[must_use]
    pub const fn shared_lfo_source(self) -> Option<ModulationSource> {
        match self {
            Self::MonoLfo1Frequency | Self::MonoLfo1Amplitude => Some(ModulationSource::MonoLfo1),
            Self::MonoLfo2Frequency | Self::MonoLfo2Amplitude => Some(ModulationSource::MonoLfo2),
            _ => None,
        }
    }

    /// Resolve a patch key to a target.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|target| target.key() == key)
    }

    /// Whether the builder has the node that owns this target.
    #[must_use]
    pub const fn is_available(self, features: RouteFeatures) -> bool {
        match self {
            Self::FilterAttack
            | Self::FilterDecay
            | Self::FilterSustain
            | Self::FilterRelease
            | Self::FilterDelay
            | Self::FilterHold
            | Self::FilterCurve => features.filter_envelope,
            Self::ModAttack
            | Self::ModDecay
            | Self::ModSustain
            | Self::ModRelease
            | Self::ModDelay
            | Self::ModHold
            | Self::ModCurve => features.mod_envelope,
            Self::PolyLfoFrequency | Self::PolyLfoAmplitude => features.poly_lfo,
            Self::MonoLfo1Frequency | Self::MonoLfo1Amplitude => features.shared_lfos >= 1,
            Self::MonoLfo2Frequency | Self::MonoLfo2Amplitude => features.shared_lfos >= 2,
            Self::DistortionDrive
            | Self::DistortionMix
            | Self::DelayTime
            | Self::DelayFeedback
            | Self::DelayMix
            | Self::ReverbDamping
            | Self::ReverbFeedback
            | Self::ReverbMix
            | Self::FormantX
            | Self::FormantY
            | Self::StutterRate
            | Self::StutterResampleRate
            | Self::StutterSoftness => features.effects,
            _ => true,
        }
    }

    /// The envelope whose output is this target's own node, if any.
    #[must_use]
    pub const fn owning_envelope_source(self) -> Option<ModulationSource> {
        match self {
            Self::AmpAttack
            | Self::AmpDecay
            | Self::AmpSustain
            | Self::AmpRelease
            | Self::AmpDelay
            | Self::AmpHold
            | Self::AmpCurve => Some(ModulationSource::AmplitudeEnvelope),
            Self::FilterAttack
            | Self::FilterDecay
            | Self::FilterSustain
            | Self::FilterRelease
            | Self::FilterDelay
            | Self::FilterHold
            | Self::FilterCurve => Some(ModulationSource::FilterEnvelope),
            Self::ModAttack
            | Self::ModDecay
            | Self::ModSustain
            | Self::ModRelease
            | Self::ModDelay
            | Self::ModHold
            | Self::ModCurve => Some(ModulationSource::ModEnvelope),
            _ => None,
        }
    }
}

impl EffectModulationTarget {
    /// The route target that carries this effect modulation input.
    #[must_use]
    pub const fn modulation_target(self) -> ModulationTarget {
        match self {
            Self::DistortionDrive => ModulationTarget::DistortionDrive,
            Self::DistortionMix => ModulationTarget::DistortionMix,
            Self::DelayTime => ModulationTarget::DelayTime,
            Self::DelayFeedback => ModulationTarget::DelayFeedback,
            Self::DelayMix => ModulationTarget::DelayMix,
            Self::ReverbDamping => ModulationTarget::ReverbDamping,
            Self::ReverbFeedback => ModulationTarget::ReverbFeedback,
            Self::ReverbMix => ModulationTarget::ReverbMix,
            Self::FormantX => ModulationTarget::FormantX,
            Self::FormantY => ModulationTarget::FormantY,
            Self::StutterRate => ModulationTarget::StutterRate,
            Self::StutterResampleRate => ModulationTarget::StutterResampleRate,
            Self::StutterSoftness => ModulationTarget::StutterSoftness,
        }
    }
}

/// The builder features that decide which sources and targets exist in a plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RouteFeatures {
    /// Number of shared LFO nodes in the graph.
    pub shared_lfos: usize,
    /// Whether a filter envelope exists.
    pub filter_envelope: bool,
    /// Whether a modulation envelope exists.
    pub mod_envelope: bool,
    /// Whether a per-voice LFO exists.
    pub poly_lfo: bool,
    /// Whether a step sequencer exists.
    pub step_sequencer: bool,
    /// Whether the five master effects exist.
    pub effects: bool,
}

/// One valid source-to-target connection with a signed normalized depth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModulationRoute {
    /// The signal the route reads.
    pub source: ModulationSource,
    /// The parameter the route drives.
    pub target: ModulationTarget,
    /// Signed depth, clamped to `-1..=1` when a plan is built.
    pub depth: f64,
}

impl ModulationRoute {
    /// Build a route from the patch-document keys.
    ///
    /// # Errors
    ///
    /// Returns the unknown source or target key. Depth is checked by
    /// [`validate_voice_routes`].
    pub fn from_keys(source: &str, target: &str, depth: f64) -> Result<Self, ModulationRouteError> {
        let source = ModulationSource::from_key(source)
            .ok_or_else(|| ModulationRouteError::UnknownSource(source.to_owned()))?;
        let target = ModulationTarget::from_key(target)
            .ok_or_else(|| ModulationRouteError::UnknownTarget(target.to_owned()))?;
        Ok(Self {
            source,
            target,
            depth,
        })
    }
}

/// Why a route list cannot be prepared.
#[derive(Debug, Clone, PartialEq)]
pub enum ModulationRouteError {
    /// A patch named a source that is not in the catalogue.
    UnknownSource(String),
    /// A patch named a target that is not in the catalogue.
    UnknownTarget(String),
    /// The route count exceeds the matrix capacity.
    TooManyRoutes {
        /// The requested count.
        count: usize,
        /// The maximum the matrix can hold.
        max: usize,
    },
    /// The shared route count exceeds the shared matrix capacity.
    TooManySharedRoutes {
        /// The requested shared route count.
        count: usize,
        /// The maximum the shared matrix can hold.
        max: usize,
    },
    /// The same source/target pair appears twice.
    DuplicateRoute {
        /// The repeated source.
        source: ModulationSource,
        /// The repeated target.
        target: ModulationTarget,
    },
    /// The source is not present in this builder's template.
    SourceUnavailable {
        /// The missing source.
        source: ModulationSource,
    },
    /// The target is not present in this builder's template.
    TargetUnavailable {
        /// The missing target.
        target: ModulationTarget,
    },
    /// A polyphonic source was routed to a shared target.
    KindMismatch {
        /// The source.
        source: ModulationSource,
        /// The target.
        target: ModulationTarget,
    },
    /// The route depth was NaN or infinite.
    NonFiniteDepth {
        /// The source of the affected route.
        source: ModulationSource,
        /// The target of the affected route.
        target: ModulationTarget,
    },
    /// An envelope is routed as a source, so its own times cannot also be targets.
    EnvelopeCycle {
        /// The envelope that would be driven by its own output.
        envelope: ModulationSource,
        /// The envelope-time target that would close the loop.
        target: ModulationTarget,
    },
    /// The per-voice LFO is routed as a source, so it cannot also be a target.
    PolyLfoCycle {
        /// The LFO target that would close the loop.
        target: ModulationTarget,
    },
    /// A shared LFO is a source in the shared matrix, so it cannot also be a shared target.
    SharedLfoCycle {
        /// The shared LFO source that would close the loop.
        source: ModulationSource,
        /// The shared LFO target that would close the loop.
        target: ModulationTarget,
    },
}

impl fmt::Display for ModulationRouteError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownSource(key) => write!(formatter, "unknown modulation source {key:?}"),
            Self::UnknownTarget(key) => write!(formatter, "unknown modulation target {key:?}"),
            Self::TooManyRoutes { count, max } => {
                write!(
                    formatter,
                    "the plan has {count} modulation routes; the matrix holds {max}"
                )
            }
            Self::TooManySharedRoutes { count, max } => {
                write!(
                    formatter,
                    "the plan has {count} shared modulation routes; the shared matrix holds {max}"
                )
            }
            Self::DuplicateRoute { source, target } => write!(
                formatter,
                "the route from {} to {} appears more than once",
                source.key(),
                target.key()
            ),
            Self::SourceUnavailable { source } => {
                write!(
                    formatter,
                    "the modulation source {} is not in this graph",
                    source.key()
                )
            }
            Self::TargetUnavailable { target } => {
                write!(
                    formatter,
                    "the modulation target {} is not in this graph",
                    target.key()
                )
            }
            Self::KindMismatch { source, target } => write!(
                formatter,
                "the polyphonic source {} cannot drive the shared target {}",
                source.key(),
                target.key()
            ),
            Self::NonFiniteDepth { source, target } => write!(
                formatter,
                "the route from {} to {} has a non-finite depth",
                source.key(),
                target.key()
            ),
            Self::EnvelopeCycle { envelope, target } => write!(
                formatter,
                "{} is routed as a source, so {} cannot also be a time target",
                envelope.key(),
                target.key()
            ),
            Self::PolyLfoCycle { target } => write!(
                formatter,
                "poly_lfo is routed as a source, so {} cannot also be a target",
                target.key()
            ),
            Self::SharedLfoCycle { source, target } => write!(
                formatter,
                "{} is a shared-matrix source, so {} cannot also be a shared target",
                source.key(),
                target.key()
            ),
        }
    }
}

impl std::error::Error for ModulationRouteError {}

/// Validate a route list against the catalogue and the builder's feature set.
///
/// The checks are deterministic and independent of graph construction: capacity, finite depths,
/// availability, kind, duplicate pairs and the envelope self-modulation cycle. The matrix
/// itself clamps a finite depth to `-1..=1`.
///
/// # Errors
///
/// Returns the first route that cannot be part of the plan.
pub fn validate_voice_routes(
    routes: &[ModulationRoute],
    features: RouteFeatures,
) -> Result<(), ModulationRouteError> {
    let voice_count = routes
        .iter()
        .filter(|route| route.target.kind() == ModulationTargetKind::Voice)
        .count();
    if voice_count > MAX_MODULATION_ROWS {
        return Err(ModulationRouteError::TooManyRoutes {
            count: voice_count,
            max: MAX_MODULATION_ROWS,
        });
    }
    let shared_count = routes
        .iter()
        .filter(|route| route.target.kind() == ModulationTargetKind::Shared)
        .count();
    if shared_count > MAX_SHARED_MODULATION_ROWS {
        return Err(ModulationRouteError::TooManySharedRoutes {
            count: shared_count,
            max: MAX_SHARED_MODULATION_ROWS,
        });
    }
    for (index, route) in routes.iter().enumerate() {
        if !route.depth.is_finite() {
            return Err(ModulationRouteError::NonFiniteDepth {
                source: route.source,
                target: route.target,
            });
        }
        if !route.source.is_available(features) {
            return Err(ModulationRouteError::SourceUnavailable { source: route.source });
        }
        if !route.target.is_available(features) {
            return Err(ModulationRouteError::TargetUnavailable { target: route.target });
        }
        if route.source.kind() == ModulationSourceKind::Poly
            && route.target.kind() == ModulationTargetKind::Shared
        {
            return Err(ModulationRouteError::KindMismatch {
                source: route.source,
                target: route.target,
            });
        }
        if routes[..index]
            .iter()
            .any(|previous| previous.source == route.source && previous.target == route.target)
        {
            return Err(ModulationRouteError::DuplicateRoute {
                source: route.source,
                target: route.target,
            });
        }
    }
    for route in routes {
        let Some(envelope) = route.target.owning_envelope_source() else {
            continue;
        };
        if routes.iter().any(|other| other.source == envelope) {
            return Err(ModulationRouteError::EnvelopeCycle {
                envelope,
                target: route.target,
            });
        }
    }
    if routes
        .iter()
        .any(|route| route.source == ModulationSource::PolyLfo)
        && let Some(route) = routes
            .iter()
            .find(|route| route.target.lfo_modulation().is_some())
    {
        return Err(ModulationRouteError::PolyLfoCycle { target: route.target });
    }
    for route in routes {
        let Some(source) = route.target.shared_lfo_source() else {
            continue;
        };
        if routes
            .iter()
            .any(|other| other.source == source && other.target.kind() == ModulationTargetKind::Shared)
        {
            return Err(ModulationRouteError::SharedLfoCycle {
                source,
                target: route.target,
            });
        }
    }
    Ok(())
}

/// The error from a route-aware voice build: a route refusal or a graph refusal.
#[derive(Debug, Clone, PartialEq)]
pub enum VoiceBuildError {
    /// The route list itself is invalid.
    Route(ModulationRouteError),
    /// The graph builder refused the prepared plan.
    Graph(GraphError),
}

impl fmt::Display for VoiceBuildError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Route(error) => error.fmt(formatter),
            Self::Graph(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for VoiceBuildError {}

impl From<ModulationRouteError> for VoiceBuildError {
    fn from(error: ModulationRouteError) -> Self {
        Self::Route(error)
    }
}

impl From<GraphError> for VoiceBuildError {
    fn from(error: GraphError) -> Self {
        Self::Graph(error)
    }
}

impl ModulationTarget {
    /// The oscillator modulation input this target drives, when it has one.
    #[must_use]
    pub const fn osc_modulation(self) -> Option<OscModulationTarget> {
        match self {
            Self::Osc1Transpose => Some(OscModulationTarget::Transpose),
            Self::Osc1Tune => Some(OscModulationTarget::Tune),
            Self::Osc2Transpose => Some(OscModulationTarget::BTranspose),
            Self::Osc2Tune => Some(OscModulationTarget::BTune),
            Self::OscFeedbackTranspose => Some(OscModulationTarget::FeedbackTranspose),
            Self::OscFeedbackTune => Some(OscModulationTarget::FeedbackTune),
            Self::Osc1Level => Some(OscModulationTarget::Level),
            Self::Osc2Level => Some(OscModulationTarget::BLevel),
            Self::SubLevel => Some(OscModulationTarget::SubLevel),
            Self::NoiseLevel => Some(OscModulationTarget::NoiseLevel),
            Self::CrossModulation => Some(OscModulationTarget::CrossModulation),
            Self::OscFeedbackAmount => Some(OscModulationTarget::Feedback),
            Self::Saturation => Some(OscModulationTarget::Saturation),
            Self::PulseWidth => Some(OscModulationTarget::PulseWidth),
            Self::SubShuffle => Some(OscModulationTarget::SubShuffle),
            Self::Osc1UnisonDetune => Some(OscModulationTarget::Detune),
            Self::Osc2UnisonDetune => Some(OscModulationTarget::BDetune),
            _ => None,
        }
    }
}

impl ModulationTarget {
    /// The filter modulation input this target drives, when it has one.
    #[must_use]
    pub const fn filter_modulation(self) -> Option<FilterModulationTarget> {
        match self {
            Self::Resonance => Some(FilterModulationTarget::Resonance),
            Self::FilterBlend => Some(FilterModulationTarget::Blend),
            Self::FilterDrive => Some(FilterModulationTarget::Drive),
            Self::Keytrack => Some(FilterModulationTarget::Keytrack),
            Self::FilterEnvDepth => Some(FilterModulationTarget::EnvDepth),
            _ => None,
        }
    }
}

impl FilterModulationTarget {
    /// The route target that carries this filter modulation input.
    #[must_use]
    pub const fn modulation_target(self) -> ModulationTarget {
        match self {
            Self::Resonance => ModulationTarget::Resonance,
            Self::Blend => ModulationTarget::FilterBlend,
            Self::Drive => ModulationTarget::FilterDrive,
            Self::Keytrack => ModulationTarget::Keytrack,
            Self::EnvDepth => ModulationTarget::FilterEnvDepth,
        }
    }
}

impl ModulationTarget {
    /// The LFO modulation input this target drives, when it has one.
    #[must_use]
    pub const fn lfo_modulation(self) -> Option<LfoModulationTarget> {
        match self {
            Self::PolyLfoFrequency => Some(LfoModulationTarget::Frequency),
            Self::PolyLfoAmplitude => Some(LfoModulationTarget::Amplitude),
            _ => None,
        }
    }
}

impl LfoModulationTarget {
    /// The route target that carries this LFO modulation input.
    #[must_use]
    pub const fn modulation_target(self) -> ModulationTarget {
        match self {
            Self::Frequency => ModulationTarget::PolyLfoFrequency,
            Self::Amplitude => ModulationTarget::PolyLfoAmplitude,
        }
    }
}

impl OscModulationTarget {
    /// The route target that carries this oscillator modulation input.
    #[must_use]
    pub const fn modulation_target(self) -> ModulationTarget {
        match self {
            Self::Transpose => ModulationTarget::Osc1Transpose,
            Self::Tune => ModulationTarget::Osc1Tune,
            Self::BTranspose => ModulationTarget::Osc2Transpose,
            Self::BTune => ModulationTarget::Osc2Tune,
            Self::FeedbackTranspose => ModulationTarget::OscFeedbackTranspose,
            Self::FeedbackTune => ModulationTarget::OscFeedbackTune,
            Self::Level => ModulationTarget::Osc1Level,
            Self::BLevel => ModulationTarget::Osc2Level,
            Self::SubLevel => ModulationTarget::SubLevel,
            Self::NoiseLevel => ModulationTarget::NoiseLevel,
            Self::CrossModulation => ModulationTarget::CrossModulation,
            Self::Feedback => ModulationTarget::OscFeedbackAmount,
            Self::Saturation => ModulationTarget::Saturation,
            Self::PulseWidth => ModulationTarget::PulseWidth,
            Self::SubShuffle => ModulationTarget::SubShuffle,
            Self::Detune => ModulationTarget::Osc1UnisonDetune,
            Self::BDetune => ModulationTarget::Osc2UnisonDetune,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn features_all() -> RouteFeatures {
        RouteFeatures {
            shared_lfos: 2,
            filter_envelope: true,
            mod_envelope: true,
            poly_lfo: true,
            step_sequencer: true,
            effects: true,
        }
    }

    fn route(source: ModulationSource, target: ModulationTarget, depth: f64) -> ModulationRoute {
        ModulationRoute {
            source,
            target,
            depth,
        }
    }

    #[test]
    fn keys_round_trip_for_every_source_and_target() {
        for source in ModulationSource::ALL {
            assert_eq!(ModulationSource::from_key(source.key()), Some(source));
        }
        for target in ModulationTarget::ALL {
            assert_eq!(ModulationTarget::from_key(target.key()), Some(target));
            assert_eq!(
                target.kind() == ModulationTargetKind::Shared,
                target.shared_target_index().is_some()
            );
        }
    }

    #[test]
    fn a_route_parses_from_keys_and_refuses_unknown_keys() {
        let route = ModulationRoute::from_keys("mono_lfo_1", "cutoff", 0.25).expect("a route");
        assert_eq!(route.source, ModulationSource::MonoLfo1);
        assert_eq!(route.target, ModulationTarget::Cutoff);
        assert_eq!(route.depth, 0.25);
        assert_eq!(
            ModulationRoute::from_keys("nope", "cutoff", 1.0),
            Err(ModulationRouteError::UnknownSource("nope".to_owned()))
        );
        assert_eq!(
            ModulationRoute::from_keys("velocity", "nope", 1.0),
            Err(ModulationRouteError::UnknownTarget("nope".to_owned()))
        );
    }

    #[test]
    fn the_legacy_envelope_cycle_is_refused() {
        let routes = [
            route(ModulationSource::FilterEnvelope, ModulationTarget::Cutoff, 1.0),
            route(ModulationSource::Velocity, ModulationTarget::FilterAttack, 1.0),
        ];
        assert_eq!(
            validate_voice_routes(&routes, features_all()),
            Err(ModulationRouteError::EnvelopeCycle {
                envelope: ModulationSource::FilterEnvelope,
                target: ModulationTarget::FilterAttack,
            })
        );
        let routes = [route(
            ModulationSource::FilterEnvelope,
            ModulationTarget::FilterAttack,
            1.0,
        )];
        assert_eq!(
            validate_voice_routes(&routes, features_all()),
            Err(ModulationRouteError::EnvelopeCycle {
                envelope: ModulationSource::FilterEnvelope,
                target: ModulationTarget::FilterAttack,
            })
        );
    }

    #[test]
    fn the_amplitude_envelope_is_a_poly_source_and_refuses_its_own_time_targets() {
        assert_eq!(
            ModulationSource::AmplitudeEnvelope.kind(),
            ModulationSourceKind::Poly
        );
        assert!(ModulationSource::AmplitudeEnvelope.is_available(RouteFeatures::default()));
        assert_eq!(
            validate_voice_routes(
                &[route(
                    ModulationSource::AmplitudeEnvelope,
                    ModulationTarget::AmpAttack,
                    1.0
                )],
                features_all()
            ),
            Err(ModulationRouteError::EnvelopeCycle {
                envelope: ModulationSource::AmplitudeEnvelope,
                target: ModulationTarget::AmpAttack,
            })
        );
        assert_eq!(
            validate_voice_routes(
                &[
                    route(ModulationSource::AmplitudeEnvelope, ModulationTarget::Cutoff, 1.0),
                    route(ModulationSource::Velocity, ModulationTarget::AmpDecay, 1.0),
                ],
                features_all()
            ),
            Err(ModulationRouteError::EnvelopeCycle {
                envelope: ModulationSource::AmplitudeEnvelope,
                target: ModulationTarget::AmpDecay,
            })
        );
        assert_eq!(
            validate_voice_routes(
                &[route(
                    ModulationSource::AmplitudeEnvelope,
                    ModulationTarget::MasterGain,
                    1.0
                )],
                features_all()
            ),
            Err(ModulationRouteError::KindMismatch {
                source: ModulationSource::AmplitudeEnvelope,
                target: ModulationTarget::MasterGain,
            })
        );
    }

    #[test]
    fn unavailable_sources_and_targets_are_refused() {
        let features = RouteFeatures {
            shared_lfos: 1,
            filter_envelope: false,
            mod_envelope: false,
            poly_lfo: false,
            step_sequencer: false,
            effects: false,
        };
        assert_eq!(
            validate_voice_routes(
                &[route(ModulationSource::MonoLfo2, ModulationTarget::Cutoff, 1.0)],
                features
            ),
            Err(ModulationRouteError::SourceUnavailable {
                source: ModulationSource::MonoLfo2
            })
        );
        assert_eq!(
            validate_voice_routes(
                &[route(
                    ModulationSource::Velocity,
                    ModulationTarget::FilterAttack,
                    1.0
                )],
                features
            ),
            Err(ModulationRouteError::TargetUnavailable {
                target: ModulationTarget::FilterAttack
            })
        );
        assert_eq!(
            validate_voice_routes(
                &[route(
                    ModulationSource::Velocity,
                    ModulationTarget::PolyLfoFrequency,
                    1.0
                )],
                features
            ),
            Err(ModulationRouteError::TargetUnavailable {
                target: ModulationTarget::PolyLfoFrequency
            })
        );
    }

    #[test]
    fn duplicates_non_finite_depths_and_overflow_are_refused() {
        let duplicate = [
            route(ModulationSource::Velocity, ModulationTarget::AmpGain, 1.0),
            route(ModulationSource::Velocity, ModulationTarget::AmpGain, 0.5),
        ];
        assert_eq!(
            validate_voice_routes(&duplicate, features_all()),
            Err(ModulationRouteError::DuplicateRoute {
                source: ModulationSource::Velocity,
                target: ModulationTarget::AmpGain
            })
        );
        let nan = [route(
            ModulationSource::Velocity,
            ModulationTarget::AmpGain,
            f64::NAN,
        )];
        assert_eq!(
            validate_voice_routes(&nan, features_all()),
            Err(ModulationRouteError::NonFiniteDepth {
                source: ModulationSource::Velocity,
                target: ModulationTarget::AmpGain
            })
        );
        let too_many: Vec<_> = (0..=MAX_MODULATION_ROWS)
            .map(|_| route(ModulationSource::Velocity, ModulationTarget::Cutoff, 0.0))
            .collect();
        assert!(matches!(
            validate_voice_routes(&too_many, features_all()),
            Err(ModulationRouteError::TooManyRoutes { .. })
        ));
    }

    #[test]
    fn oscillator_route_targets_round_trip_through_the_input_catalogue() {
        let mut mapped = 0;
        for target in ModulationTarget::ALL {
            if let Some(oscillator) = target.osc_modulation() {
                mapped += 1;
                assert_eq!(oscillator.modulation_target(), target);
                assert_eq!(target.kind(), ModulationTargetKind::Voice);
            }
        }
        assert_eq!(mapped, OscModulationTarget::ALL.len());
    }

    #[test]
    fn filter_route_targets_round_trip_through_the_input_catalogue() {
        let mut mapped = 0;
        for target in ModulationTarget::ALL {
            if let Some(filter) = target.filter_modulation() {
                mapped += 1;
                assert_eq!(filter.modulation_target(), target);
                assert_eq!(target.kind(), ModulationTargetKind::Voice);
            }
        }
        assert_eq!(mapped, FilterModulationTarget::ALL.len());
    }

    #[test]
    fn lfo_route_targets_round_trip_through_the_input_catalogue() {
        let mut mapped = 0;
        for target in ModulationTarget::ALL {
            if let Some(lfo) = target.lfo_modulation() {
                mapped += 1;
                assert_eq!(lfo.modulation_target(), target);
                assert_eq!(target.kind(), ModulationTargetKind::Voice);
            }
        }
        assert_eq!(mapped, LfoModulationTarget::ALL.len());
    }

    #[test]
    fn shared_targets_are_shared_and_have_stable_indices() {
        assert_eq!(
            ModulationTarget::ALL.len(),
            ModulationTarget::voice_target_count() + ModulationTarget::SHARED_TARGETS.len()
        );
        for target in ModulationTarget::SHARED_TARGETS {
            assert_eq!(target.kind(), ModulationTargetKind::Shared);
            assert!(target.shared_target_index().is_some());
            assert!(target.voice_target_index() < ModulationTarget::SHARED_TARGETS.len());
        }
        for target in ModulationTarget::ALL {
            assert_eq!(
                target.kind() == ModulationTargetKind::Shared,
                target.shared_target_index().is_some()
            );
        }
    }

    #[test]
    fn shared_lfo_cycles_are_refused_but_voice_sources_are_allowed() {
        let allowed = [
            route(ModulationSource::MonoLfo1, ModulationTarget::Cutoff, 0.2),
            route(
                ModulationSource::ModWheel,
                ModulationTarget::MonoLfo1Frequency,
                0.3,
            ),
        ];
        assert!(validate_voice_routes(&allowed, features_all()).is_ok());

        let cycle = [
            route(ModulationSource::MonoLfo1, ModulationTarget::MasterGain, 0.2),
            route(
                ModulationSource::ModWheel,
                ModulationTarget::MonoLfo1Frequency,
                0.3,
            ),
        ];
        assert_eq!(
            validate_voice_routes(&cycle, features_all()),
            Err(ModulationRouteError::SharedLfoCycle {
                source: ModulationSource::MonoLfo1,
                target: ModulationTarget::MonoLfo1Frequency,
            })
        );

        let cross = [
            route(
                ModulationSource::MonoLfo1,
                ModulationTarget::MonoLfo2Frequency,
                0.2,
            ),
            route(ModulationSource::MonoLfo2, ModulationTarget::MasterGain, 0.3),
        ];
        assert_eq!(
            validate_voice_routes(&cross, features_all()),
            Err(ModulationRouteError::SharedLfoCycle {
                source: ModulationSource::MonoLfo2,
                target: ModulationTarget::MonoLfo2Frequency,
            })
        );
    }

    #[test]
    fn effect_route_targets_round_trip_and_need_the_effect_chain() {
        let mut mapped = 0;
        for target in ModulationTarget::ALL {
            if let Some(effect) = target.effect_modulation() {
                mapped += 1;
                assert_eq!(effect.modulation_target(), target);
                assert_eq!(target.kind(), ModulationTargetKind::Shared);
                assert_eq!(
                    validate_voice_routes(
                        &[route(ModulationSource::ModWheel, target, 0.0)],
                        RouteFeatures {
                            effects: false,
                            ..features_all()
                        }
                    ),
                    Err(ModulationRouteError::TargetUnavailable { target })
                );
            }
        }
        assert_eq!(mapped, EffectModulationTarget::ALL.len());
    }

    #[test]
    fn shared_targets_require_a_mono_source_and_an_available_node() {
        assert_eq!(
            validate_voice_routes(
                &[route(
                    ModulationSource::Velocity,
                    ModulationTarget::MasterGain,
                    0.1
                )],
                features_all()
            ),
            Err(ModulationRouteError::KindMismatch {
                source: ModulationSource::Velocity,
                target: ModulationTarget::MasterGain,
            })
        );
        assert!(
            validate_voice_routes(
                &[route(
                    ModulationSource::ModWheel,
                    ModulationTarget::MasterGain,
                    0.1
                )],
                features_all()
            )
            .is_ok()
        );
        assert_eq!(
            validate_voice_routes(
                &[route(
                    ModulationSource::ModWheel,
                    ModulationTarget::MonoLfo2Frequency,
                    0.1
                )],
                RouteFeatures {
                    shared_lfos: 1,
                    ..features_all()
                }
            ),
            Err(ModulationRouteError::TargetUnavailable {
                target: ModulationTarget::MonoLfo2Frequency,
            })
        );
    }

    #[test]
    fn shared_routes_have_their_own_capacity() {
        let mut valid = Vec::new();
        for source in [
            ModulationSource::ModWheel,
            ModulationSource::PitchWheel,
            ModulationSource::StepSequencer,
        ] {
            for target in ModulationTarget::SHARED_TARGETS {
                valid.push(route(source, target, 0.0));
            }
        }
        valid.truncate(MAX_SHARED_MODULATION_ROWS);
        assert_eq!(valid.len(), MAX_SHARED_MODULATION_ROWS);
        assert!(validate_voice_routes(&valid, features_all()).is_ok());

        let mut too_many = valid;
        too_many.push(route(
            ModulationSource::ModWheel,
            ModulationTarget::MasterGain,
            0.0,
        ));
        assert_eq!(
            validate_voice_routes(&too_many, features_all()),
            Err(ModulationRouteError::TooManySharedRoutes {
                count: MAX_SHARED_MODULATION_ROWS + 1,
                max: MAX_SHARED_MODULATION_ROWS,
            })
        );
        let voice_only: Vec<_> = (0..MAX_MODULATION_ROWS)
            .map(|index| route(ModulationSource::Velocity, ModulationTarget::ALL[index], 0.0))
            .collect();
        assert!(validate_voice_routes(&voice_only, features_all()).is_ok());
    }

    #[test]
    fn the_poly_lfo_loop_is_refused() {
        let routes = [
            route(ModulationSource::PolyLfo, ModulationTarget::Cutoff, 0.1),
            route(
                ModulationSource::Velocity,
                ModulationTarget::PolyLfoFrequency,
                0.2,
            ),
        ];
        assert_eq!(
            validate_voice_routes(&routes, features_all()),
            Err(ModulationRouteError::PolyLfoCycle {
                target: ModulationTarget::PolyLfoFrequency
            })
        );
    }

    #[test]
    fn a_full_route_list_is_valid() {
        // The full list uses every source and a non-envelope target set: an amplitude-origin
        // source cannot coexist with any amplitude-envelope time target (tested separately).
        let targets = [
            ModulationTarget::AmpGain,
            ModulationTarget::Cutoff,
            ModulationTarget::Osc1Tune,
        ];
        let routes: Vec<_> = (0..MAX_MODULATION_ROWS)
            .map(|index| {
                route(
                    ModulationSource::ALL[index % ModulationSource::ALL.len()],
                    targets[index / ModulationSource::ALL.len()],
                    0.0,
                )
            })
            .collect();
        assert!(validate_voice_routes(&routes, features_all()).is_ok());
    }
}
