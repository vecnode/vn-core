//! The audio page's data model: the constants, the Synth control blocks, the patch document,
//! the route list and the small UI state types. Nothing here opens a device or renders; it
//! is the shape the page and the engine exchange.

use serde::{Deserialize, Serialize};
use vn_audio::{
    ATTACK, ArpPattern, ArpReadback, CURVE, CUTOFF, DECAY, DELAY, DELAY_ENABLED, DELAY_FEEDBACK, DELAY_MIX,
    DELAY_PARAMETERS, DELAY_TIME_MS, DISTORTION_DRIVE, DISTORTION_ENABLED, DISTORTION_MIX,
    DISTORTION_PARAMETERS, DISTORTION_TYPE, DcBlocker, ENABLED, Engine, Envelope, FILTER_BLEND, FILTER_DRIVE,
    FILTER_ENV_DEPTH, FILTER_FORM, FILTER_KEYTRACK, FILTER_SHELF_GAIN, FILTER_TYPE, FORMANT_BAND_COUNT,
    FORMANT_BAND_LEVEL, FORMANT_BAND_RESONANCE, FORMANT_BAND_TUNE, FORMANT_ENABLED, FORMANT_PARAMETERS,
    FORMANT_X, FORMANT_Y, Filter, GraphPlan, HOLD, InstallOptions, LFO_DEPTH, LFO_PARAMETERS, LFO_PHASE,
    LFO_RATE, LFO_WAVEFORM, MASTER_GAIN_DB, MAX_MODULATION_ROWS, MAX_PATTERN_STEPS as SYNTH_STEPS,
    MAX_SHARED_MODULATION_ROWS, Mixer, ModulationReadback, ModulationRoute, ModulationSource,
    ModulationTarget, NUM_STEPS as STEP_NUM_STEPS, NodeKey, OSC_B_DETUNE, OSC_B_HARMONIZE, OSC_B_LEVEL,
    OSC_B_RATIO, OSC_B_SPREAD, OSC_B_TRANSPOSE, OSC_B_TUNE, OSC_B_UNISON, OSC_B_WAVEFORM, OSC_DETUNE,
    OSC_FEEDBACK, OSC_FEEDBACK_TRANSPOSE, OSC_FEEDBACK_TUNE, OSC_FM_AMOUNT, OSC_HARMONIZE, OSC_LEVEL,
    OSC_NOISE_LEVEL, OSC_PARAMETERS, OSC_PORTAMENTO_MS, OSC_PULSE_WIDTH, OSC_SATURATION, OSC_SPREAD,
    OSC_SUB_LEVEL, OSC_SUB_OCTAVE, OSC_SUB_SHUFFLE, OSC_SUB_WAVEFORM, OSC_SYNC, OSC_TRANSPOSE, OSC_TUNE,
    OSC_UNISON, OSC_WAVEFORM, PATTERN_BPM, PortamentoType, Q, RELEASE, REVERB_DAMPING, REVERB_ENABLED,
    REVERB_FEEDBACK, REVERB_MIX, REVERB_PARAMETERS, STEP_SEQUENCER_PARAMETERS, STEP_SMOOTHING_MS,
    STUTTER_ENABLED, STUTTER_PARAMETERS, STUTTER_RATE, STUTTER_RESAMPLE_RATE, STUTTER_SOFTNESS, SUSTAIN,
    StepPositionReadback, Tail, TempoSync, VoiceAllocator, VoiceAtlas, VoiceMode, VoiceTraceReadback,
};
use vn_audio_io::{OutputHandle, OutputTapHandle};

use super::render::*;

/// How fast the meter's peak-hold mark falls, in dB per second.
pub(crate) const HOLD_DECAY_DB_PER_SECOND: f64 = 20.0;

/// The stable key of source A.
pub const SIGNAL_A_KEY: NodeKey = NodeKey::new(1);

/// The stable key of source B.
pub const SIGNAL_B_KEY: NodeKey = NodeKey::new(2);

/// The stable key of the voice A envelope.
pub const ENVELOPE_A_KEY: NodeKey = NodeKey::new(3);

/// The stable key of the voice B envelope.
pub const ENVELOPE_B_KEY: NodeKey = NodeKey::new(4);

/// The stable key of the channel A strip.
pub const STRIP_A_KEY: NodeKey = NodeKey::new(5);

/// The stable key of the channel B strip.
pub const STRIP_B_KEY: NodeKey = NodeKey::new(6);

/// The stable key of the mixer sum.
pub const MIXER_KEY: NodeKey = NodeKey::new(7);

/// The stable key of the DC blocker.
pub const DC_KEY: NodeKey = NodeKey::new(8);

/// The stable key of the master filter.
pub const FILTER_KEY: NodeKey = NodeKey::new(9);

/// The largest block the engine is prepared for. cpal may hand the callback more than this;
/// the device layer chunks it, so this is not a device-buffer setting.
pub const MAX_BLOCK_FRAMES: usize = 256;

/// The rates the page offers. A device that cannot open one says so instead of resampling.
pub const SAMPLE_RATES: [u32; 4] = [44_100, 48_000, 96_000, 192_000];

/// The fixed buffer choices; `None` is the host's own default.
pub const BUFFER_FRAMES: [Option<u32>; 5] = [None, Some(64), Some(128), Some(256), Some(512)];

/// The reference fade length for a prepared graph, in milliseconds.
pub const FADE_MS: f64 = 20.0;

/// Frames per channel held by the device output tap.
pub const SPECTRUM_TAP_FRAMES: usize = 8_192;

/// Frames kept for the control-side oscilloscope.
pub const SCOPE_FRAMES: usize = 1_024;

/// Frames the UI drains from the tap in one frame. This keeps analysis bounded while still
/// covering the worst supported rate at a normal repaint cadence.
pub const SPECTRUM_DRAIN_FRAMES: usize = 4_096;

/// Which view of the Audio page is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AudioTab {
    /// The Helm-shaped instrument surface over the live graph.
    #[default]
    Synth,
    /// The signal test bench: two clean voices, ADSR, mixer and filter.
    Signal,
    /// The compact spectrum and essential engineering view.
    Analysis,
}

/// Which analyzed channel the second tab displays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpectrumChannel {
    /// The left engine output channel.
    #[default]
    Left,
    /// The right engine output channel.
    Right,
}

/// The selectable analysis window lengths, in frames.
pub const SPECTRUM_WINDOWS: [usize; 4] = [512, 1_024, 2_048, 4_096];

/// The selectable smoothing percentages; zero is no smoothing.
pub const SPECTRUM_SMOOTHING: [usize; 4] = [0, 50, 75, 90];

/// Voices in the demo's polyphonic Synth graph.
///
/// The engine allocator supports up to 64; the demo's prepared graph has thirty-two voices so
/// the Helm polyphony range is available without rebuilding the plan. The default allocation
/// limit is lower; [`DEFAULT_SYNTH_POLYPHONY`] is the page's starting value.
pub const SYNTH_VOICES: usize = 32;

/// The default active polyphony, in voices.
pub const DEFAULT_SYNTH_POLYPHONY: usize = 16;

/// Shared (monophonic) LFOs in the Synth graph: rows 1 and 2 route them to cutoff.
pub const SYNTH_SHARED_LFOS: usize = 2;

/// LFO controls the Synth page exposes: the two shared LFOs plus one per-voice LFO.
pub const SYNTH_LFOS: usize = SYNTH_SHARED_LFOS + 1;

/// Matrix rows in the legacy fixed table: the original eight routes plus aftertouch, note and
/// gate rows, a second envelope-time pair and two more amplitude-envelope time routes. Version-2
/// patches are migrated from this table.
pub const SYNTH_MATRIX_ROWS: usize = 19;

/// The most modulation routes a Synth plan can hold.
pub const SYNTH_ROUTE_LIMIT: usize = MAX_MODULATION_ROWS + MAX_SHARED_MODULATION_ROWS;

/// Frames between the control side's queued note event and its intended frame.
///
/// The event must still be in the future when the callback receives it, so the lead is larger
/// than the engine's maximum block.
pub const NOTE_SCHEDULE_LEAD_FRAMES: u64 = 512;

/// The default keyboard velocity.
pub const DEFAULT_NOTE_VELOCITY: f64 = 0.8;

/// Which prepared graph the running stream currently carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveGraph {
    /// The two test-signal voices, mixer, DC blocker and master filter of the Signal tab.
    #[default]
    Signal,
    /// The polyphonic voice graph, shared LFOs and per-voice filters of the Synth tab.
    Synth,
}

/// Oscillator-stack controls for the Synth surface.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OscControls {
    /// The primary waveform code (`OSC_WAVEFORM`).
    pub waveform: f64,
    /// Primary unison voices, `1..=15`.
    pub unison: f64,
    /// Primary unison detune in cents.
    pub detune: f64,
    /// Primary stereo spread percentage.
    pub spread: f64,
    /// Sub oscillator level percentage.
    pub sub_level: f64,
    /// Sub oscillator waveform code.
    pub sub_waveform: f64,
    /// Sub phase shuffle percentage.
    pub sub_shuffle: f64,
    /// The sub oscillator's octave choice: `0` one octave down, `1` two octaves down.
    pub sub_octave: f64,
    /// White-noise source level percentage.
    pub noise_level: f64,
    /// Second oscillator waveform code.
    pub b_waveform: f64,
    /// Second oscillator frequency ratio.
    pub b_ratio: f64,
    /// Second oscillator level percentage.
    pub b_level: f64,
    /// Second oscillator unison voices.
    pub b_unison: f64,
    /// Second oscillator unison detune in cents.
    pub b_detune: f64,
    /// Second oscillator stereo spread percentage.
    pub b_spread: f64,
    /// Primary oscillator transpose in semitones.
    pub a_transpose: f64,
    /// Primary oscillator fine tune in cents.
    pub a_tune: f64,
    /// Whether the primary unison voices are harmonic multiples.
    pub a_harmonize: bool,
    /// Primary oscillator level percentage.
    pub level: f64,
    /// Second oscillator transpose in semitones.
    pub b_transpose: f64,
    /// Second oscillator fine tune in cents.
    pub b_tune: f64,
    /// Whether the second unison voices are harmonic multiples.
    pub b_harmonize: bool,
    /// Cross-modulation amount percentage.
    pub fm_amount: f64,
    /// Hard sync switch.
    pub sync: bool,
    /// Output feedback percentage.
    pub feedback: f64,
    /// Feedback oscillator transpose in semitones.
    pub feedback_transpose: f64,
    /// Feedback oscillator fine tune in cents.
    pub feedback_tune: f64,
    /// Saturation percentage.
    pub saturation: f64,
    /// Pulse width percentage.
    pub pulse_width: f64,
    /// Portamento time in milliseconds.
    pub portamento_ms: f64,
}

impl Default for OscControls {
    fn default() -> Self {
        Self {
            waveform: default_of(OSC_PARAMETERS, OSC_WAVEFORM),
            unison: default_of(OSC_PARAMETERS, OSC_UNISON),
            detune: default_of(OSC_PARAMETERS, OSC_DETUNE),
            spread: default_of(OSC_PARAMETERS, OSC_SPREAD),
            sub_level: default_of(OSC_PARAMETERS, OSC_SUB_LEVEL),
            sub_waveform: default_of(OSC_PARAMETERS, OSC_SUB_WAVEFORM),
            sub_shuffle: default_of(OSC_PARAMETERS, OSC_SUB_SHUFFLE),
            sub_octave: default_of(OSC_PARAMETERS, OSC_SUB_OCTAVE),
            noise_level: default_of(OSC_PARAMETERS, OSC_NOISE_LEVEL),
            b_waveform: default_of(OSC_PARAMETERS, OSC_B_WAVEFORM),
            b_ratio: default_of(OSC_PARAMETERS, OSC_B_RATIO),
            b_level: default_of(OSC_PARAMETERS, OSC_B_LEVEL),
            b_unison: default_of(OSC_PARAMETERS, OSC_B_UNISON),
            b_detune: default_of(OSC_PARAMETERS, OSC_B_DETUNE),
            b_spread: default_of(OSC_PARAMETERS, OSC_B_SPREAD),
            a_transpose: default_of(OSC_PARAMETERS, OSC_TRANSPOSE),
            a_tune: default_of(OSC_PARAMETERS, OSC_TUNE),
            a_harmonize: default_of(OSC_PARAMETERS, OSC_HARMONIZE) >= 0.5,
            level: default_of(OSC_PARAMETERS, OSC_LEVEL),
            b_transpose: default_of(OSC_PARAMETERS, OSC_B_TRANSPOSE),
            b_tune: default_of(OSC_PARAMETERS, OSC_B_TUNE),
            b_harmonize: default_of(OSC_PARAMETERS, OSC_B_HARMONIZE) >= 0.5,
            fm_amount: default_of(OSC_PARAMETERS, OSC_FM_AMOUNT),
            sync: default_of(OSC_PARAMETERS, OSC_SYNC) >= 0.5,
            feedback: default_of(OSC_PARAMETERS, OSC_FEEDBACK),
            feedback_transpose: default_of(OSC_PARAMETERS, OSC_FEEDBACK_TRANSPOSE),
            feedback_tune: default_of(OSC_PARAMETERS, OSC_FEEDBACK_TUNE),
            saturation: default_of(OSC_PARAMETERS, OSC_SATURATION),
            pulse_width: default_of(OSC_PARAMETERS, OSC_PULSE_WIDTH),
            portamento_ms: default_of(OSC_PARAMETERS, OSC_PORTAMENTO_MS),
        }
    }
}

/// Amplitude-envelope controls for the Synth surface.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EnvelopeControls {
    /// Attack time in milliseconds.
    pub attack_ms: f64,
    /// Decay time in milliseconds.
    pub decay_ms: f64,
    /// Sustain level percentage.
    pub sustain_percent: f64,
    /// Release time in milliseconds.
    pub release_ms: f64,
    /// Delay before the attack in milliseconds.
    pub delay_ms: f64,
    /// Hold at full level after the attack in milliseconds.
    pub hold_ms: f64,
    /// Curve amount percentage; zero is linear.
    pub curve_percent: f64,
}

impl Default for EnvelopeControls {
    fn default() -> Self {
        Self {
            attack_ms: default_of(Envelope::PARAMETERS, ATTACK),
            decay_ms: default_of(Envelope::PARAMETERS, DECAY),
            sustain_percent: default_of(Envelope::PARAMETERS, SUSTAIN),
            release_ms: default_of(Envelope::PARAMETERS, RELEASE),
            delay_ms: default_of(Envelope::PARAMETERS, DELAY),
            hold_ms: default_of(Envelope::PARAMETERS, HOLD),
            curve_percent: default_of(Envelope::PARAMETERS, CURVE),
        }
    }
}

/// Controls for one shared LFO.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LfoControls {
    /// The waveform code (`LFO_WAVEFORM`).
    pub waveform: f64,
    /// The rate in hertz.
    pub rate_hz: f64,
    /// The depth percentage.
    pub depth_percent: f64,
    /// The phase offset percentage.
    pub phase_percent: f64,
    /// The tempo-sync style code; see [`TempoSync::code`].
    pub sync: f64,
    /// The synced division index; Seconds uses `rate_hz` instead.
    pub tempo: f64,
    /// The retrigger style for a shared LFO: Free, Retrigger or Sync to playhead.
    pub retrigger: f64,
}

impl Default for LfoControls {
    fn default() -> Self {
        Self {
            waveform: default_of(LFO_PARAMETERS, LFO_WAVEFORM),
            rate_hz: default_of(LFO_PARAMETERS, LFO_RATE),
            depth_percent: default_of(LFO_PARAMETERS, LFO_DEPTH),
            phase_percent: default_of(LFO_PARAMETERS, LFO_PHASE),
            sync: TempoSync::Seconds.code(),
            tempo: 7.0,
            retrigger: 0.0,
        }
    }
}

/// The master effects chain's controls for the Synth surface.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EffectsControls {
    /// Distortion bypass switch.
    pub distortion_enabled: bool,
    /// Distortion shape code.
    pub distortion_type: f64,
    /// Distortion drive in decibels.
    pub distortion_drive: f64,
    /// Distortion wet/dry mix.
    pub distortion_mix: f64,
    /// Delay bypass switch.
    pub delay_enabled: bool,
    /// Delay time in milliseconds.
    pub delay_time_ms: f64,
    /// Delay feedback in percent.
    pub delay_feedback: f64,
    /// Delay wet/dry mix.
    pub delay_mix: f64,
    /// Delay tempo-sync style code.
    pub delay_sync: f64,
    /// Delay synced division index.
    pub delay_tempo: f64,
    /// Reverb bypass switch.
    pub reverb_enabled: bool,
    /// Reverb damping in `0..=1`.
    pub reverb_damping: f64,
    /// Reverb feedback.
    pub reverb_feedback: f64,
    /// Reverb wet/dry mix.
    pub reverb_mix: f64,
    /// Formant bypass switch.
    pub formant_enabled: bool,
    /// Formant vowel X.
    pub formant_x: f64,
    /// Formant vowel Y.
    pub formant_y: f64,
    /// Formant per-band semitone offsets from the X/Y vowel target.
    pub formant_band_tune: [f64; FORMANT_BAND_COUNT],
    /// Formant per-band resonance percentages of the X/Y vowel target.
    pub formant_band_resonance: [f64; FORMANT_BAND_COUNT],
    /// Formant per-band level offsets in decibels from the X/Y vowel target.
    pub formant_band_level: [f64; FORMANT_BAND_COUNT],
    /// Stutter bypass switch.
    pub stutter_enabled: bool,
    /// Stutter repeat rate in hertz.
    pub stutter_rate: f64,
    /// Stutter resample rate in hertz.
    pub stutter_resample_rate: f64,
    /// Stutter window softness in percent.
    pub stutter_softness: f64,
    /// Stutter repeat-rate tempo-sync style code.
    pub stutter_sync: f64,
    /// Stutter repeat-rate synced division index.
    pub stutter_tempo: f64,
    /// Stutter resample-rate tempo-sync style code.
    pub stutter_resample_sync: f64,
    /// Stutter resample-rate synced division index.
    pub stutter_resample_tempo: f64,
}

impl Default for EffectsControls {
    fn default() -> Self {
        Self {
            distortion_enabled: default_of(DISTORTION_PARAMETERS, DISTORTION_ENABLED) >= 0.5,
            distortion_type: default_of(DISTORTION_PARAMETERS, DISTORTION_TYPE),
            distortion_drive: default_of(DISTORTION_PARAMETERS, DISTORTION_DRIVE),
            distortion_mix: default_of(DISTORTION_PARAMETERS, DISTORTION_MIX),
            delay_enabled: default_of(DELAY_PARAMETERS, DELAY_ENABLED) >= 0.5,
            delay_time_ms: default_of(DELAY_PARAMETERS, DELAY_TIME_MS),
            delay_feedback: default_of(DELAY_PARAMETERS, DELAY_FEEDBACK),
            delay_mix: default_of(DELAY_PARAMETERS, DELAY_MIX),
            delay_sync: TempoSync::Seconds.code(),
            delay_tempo: 9.0,
            reverb_enabled: default_of(REVERB_PARAMETERS, REVERB_ENABLED) >= 0.5,
            reverb_damping: default_of(REVERB_PARAMETERS, REVERB_DAMPING),
            reverb_feedback: default_of(REVERB_PARAMETERS, REVERB_FEEDBACK),
            reverb_mix: default_of(REVERB_PARAMETERS, REVERB_MIX),
            formant_enabled: default_of(FORMANT_PARAMETERS, FORMANT_ENABLED) >= 0.5,
            formant_x: default_of(FORMANT_PARAMETERS, FORMANT_X),
            formant_y: default_of(FORMANT_PARAMETERS, FORMANT_Y),
            formant_band_tune: std::array::from_fn(|band| {
                default_of(FORMANT_PARAMETERS, FORMANT_BAND_TUNE[band])
            }),
            formant_band_resonance: std::array::from_fn(|band| {
                default_of(FORMANT_PARAMETERS, FORMANT_BAND_RESONANCE[band])
            }),
            formant_band_level: std::array::from_fn(|band| {
                default_of(FORMANT_PARAMETERS, FORMANT_BAND_LEVEL[band])
            }),
            stutter_enabled: default_of(STUTTER_PARAMETERS, STUTTER_ENABLED) >= 0.5,
            stutter_rate: default_of(STUTTER_PARAMETERS, STUTTER_RATE),
            stutter_resample_rate: default_of(STUTTER_PARAMETERS, STUTTER_RESAMPLE_RATE),
            stutter_softness: default_of(STUTTER_PARAMETERS, STUTTER_SOFTNESS),
            stutter_sync: TempoSync::Seconds.code(),
            stutter_tempo: 9.0,
            stutter_resample_sync: TempoSync::Seconds.code(),
            stutter_resample_tempo: 9.0,
        }
    }
}

/// The Synth page's tempo-synced step-sequencer controls.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StepControls {
    /// The 32 signed step values, in step order.
    pub pattern: [f64; SYNTH_STEPS],
    /// The number of active steps.
    pub num_steps: f64,
    /// The tempo-sync style code.
    pub sync: f64,
    /// The synced division index.
    pub tempo: f64,
    /// The free step rate in steps per second for the Seconds style.
    pub free_hz: f64,
    /// The retrigger style: Free, Retrigger or Sync to playhead.
    pub retrigger: f64,
    /// The smoothing time constant in milliseconds.
    pub smoothing_ms: f64,
}

impl Default for StepControls {
    fn default() -> Self {
        Self {
            pattern: [0.0; SYNTH_STEPS],
            num_steps: default_of(STEP_SEQUENCER_PARAMETERS, STEP_NUM_STEPS),
            sync: TempoSync::Tempo.code(),
            tempo: 9.0,
            free_hz: 8.0,
            retrigger: 0.0,
            smoothing_ms: default_of(STEP_SEQUENCER_PARAMETERS, STEP_SMOOTHING_MS),
        }
    }
}

/// The Synth page's arpeggiator controls.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArpControls {
    /// Whether the arpeggiator owns the keyboard.
    pub enabled: bool,
    /// The pattern code; see [`ArpPattern::code`].
    pub pattern: f64,
    /// How many octaves the pattern spans.
    pub octaves: f64,
    /// The gate length in percent.
    pub gate_percent: f64,
    /// The tempo-sync style code.
    pub sync: f64,
    /// The synced division index.
    pub tempo: f64,
    /// The free step rate in steps per second for the Seconds style.
    pub free_hz: f64,
    /// The retrigger style: Free, Retrigger or Sync to playhead.
    pub retrigger: f64,
}

impl Default for ArpControls {
    fn default() -> Self {
        Self {
            enabled: false,
            pattern: ArpPattern::Up.code(),
            octaves: 1.0,
            gate_percent: 50.0,
            sync: TempoSync::Tempo.code(),
            tempo: 9.0,
            free_hz: 8.0,
            retrigger: 1.0,
        }
    }
}

/// The version stamped on a saved Synth patch.
pub const PATCH_VERSION: u32 = 3;

/// One modulation route in a Synth patch document.
///
/// The keys are the engine's stable source and target keys and the depth is the signed matrix
/// depth, clamped to `-1..=1` when the plan is built. A version-3 document stores the full route
/// list; a version-2 document is migrated from its fixed `matrix_depths` table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SynthRoute {
    /// The engine source key.
    pub source: String,
    /// The engine target key.
    pub target: String,
    /// The signed depth.
    pub depth: f64,
}

impl SynthRoute {
    /// Build a route document entry from engine catalogue values.
    #[must_use]
    pub fn new(source: ModulationSource, target: ModulationTarget, depth: f64) -> Self {
        Self {
            source: source.key().to_owned(),
            target: target.key().to_owned(),
            depth,
        }
    }

    /// Resolve this route to the engine's typed route.
    ///
    /// # Errors
    ///
    /// Returns the unknown source or target key as a user-facing message.
    pub fn engine_route(&self) -> Result<ModulationRoute, String> {
        ModulationRoute::from_keys(&self.source, &self.target, self.depth).map_err(|error| error.to_string())
    }

    /// The catalogue source this route names, if the key is known.
    #[must_use]
    pub fn source_enum(&self) -> Option<ModulationSource> {
        ModulationSource::from_key(&self.source)
    }

    /// The catalogue target this route names, if the key is known.
    #[must_use]
    pub fn target_enum(&self) -> Option<ModulationTarget> {
        ModulationTarget::from_key(&self.target)
    }
}

impl From<ModulationRoute> for SynthRoute {
    fn from(route: ModulationRoute) -> Self {
        Self::new(route.source, route.target, route.depth)
    }
}

/// The version-2 fixed row table, in row order.
pub(crate) const LEGACY_MATRIX_ROUTES: [(ModulationSource, ModulationTarget); SYNTH_MATRIX_ROWS] = [
    (ModulationSource::Velocity, ModulationTarget::AmpGain),
    (ModulationSource::MonoLfo1, ModulationTarget::Cutoff),
    (ModulationSource::MonoLfo2, ModulationTarget::Cutoff),
    (ModulationSource::PolyLfo, ModulationTarget::Cutoff),
    (ModulationSource::FilterEnvelope, ModulationTarget::Cutoff),
    (ModulationSource::ModEnvelope, ModulationTarget::Cutoff),
    (ModulationSource::Velocity, ModulationTarget::AmpAttack),
    (ModulationSource::ModEnvelope, ModulationTarget::AmpDecay),
    (ModulationSource::Aftertouch, ModulationTarget::Cutoff),
    (ModulationSource::Aftertouch, ModulationTarget::AmpGain),
    (ModulationSource::Note, ModulationTarget::Cutoff),
    (ModulationSource::Gate, ModulationTarget::AmpGain),
    (ModulationSource::Velocity, ModulationTarget::AmpDecay),
    (ModulationSource::Aftertouch, ModulationTarget::AmpAttack),
    (ModulationSource::ModEnvelope, ModulationTarget::AmpRelease),
    (ModulationSource::PitchWheel, ModulationTarget::Cutoff),
    (ModulationSource::ModWheel, ModulationTarget::Cutoff),
    (ModulationSource::Random, ModulationTarget::Cutoff),
    (ModulationSource::StepSequencer, ModulationTarget::Cutoff),
];

pub(crate) fn default_legacy_depths() -> [f64; SYNTH_MATRIX_ROWS] {
    let mut depths = [0.0; SYNTH_MATRIX_ROWS];
    if let Some(first) = depths.first_mut() {
        *first = 1.0;
    }
    if let Some(step) = depths.last_mut() {
        *step = 0.5;
    }
    depths
}

pub(crate) fn legacy_routes_from_depths(depths: &[f64; SYNTH_MATRIX_ROWS]) -> Vec<SynthRoute> {
    LEGACY_MATRIX_ROUTES
        .iter()
        .zip(depths)
        .filter(|(_, depth)| depth.is_finite() && depth.abs() > 0.0)
        .map(|((source, target), depth)| SynthRoute::new(*source, *target, *depth))
        .collect()
}

pub(crate) fn default_synth_routes() -> Vec<SynthRoute> {
    legacy_routes_from_depths(&default_legacy_depths())
}

pub(crate) fn same_route_shape(left: &[SynthRoute], right: &[SynthRoute]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(left, right)| left.source == right.source && left.target == right.target)
}

/// A versioned Synth control document.
///
/// The document stores control values, not graph keys or DSP state: applying it writes the
/// Synth page's controls and the live target rail, and a missing field falls back to the
/// control's default. The patch bank's loader checks `version`; a newer document is refused
/// instead of guessed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SynthPatch {
    /// The document format version.
    pub version: u32,
    /// The patch name inside the bank.
    pub name: String,
    /// The patch author, empty when the document does not record one.
    #[serde(default)]
    pub author: String,
    /// The patch licence text, empty when the document does not record one.
    #[serde(default)]
    pub license: String,
    /// The patch folder name, empty for the default folder.
    #[serde(default)]
    pub folder: String,
    /// The allocator mode code; see [`VoiceMode::code`].
    #[serde(default)]
    pub voice_mode: f64,
    /// Oscillator-stack controls.
    pub osc: OscControls,
    /// Amplitude-envelope controls.
    pub envelope: EnvelopeControls,
    /// Filter-envelope controls.
    pub filter_envelope: EnvelopeControls,
    /// Modulation-envelope controls.
    pub mod_envelope: EnvelopeControls,
    /// The LFO controls in page order.
    pub lfos: [LfoControls; SYNTH_LFOS],
    /// The modulation routes, in matrix row order.
    #[serde(default = "default_synth_routes")]
    pub routes: Vec<SynthRoute>,
    /// The version-2 fixed matrix depths. Read only so old documents can be migrated; new
    /// documents do not write this field.
    #[serde(default = "default_legacy_depths", skip_serializing)]
    pub matrix_depths: [f64; SYNTH_MATRIX_ROWS],
    /// The master effects controls.
    pub effects: EffectsControls,
    /// The shared transport tempo.
    pub tempo_bpm: f64,
    /// Step-sequencer controls.
    pub step: StepControls,
    /// Arpeggiator controls.
    pub arp: ArpControls,
    /// The active polyphony, `1..=SYNTH_VOICES`.
    pub polyphony: f64,
    /// The global velocity-track amount, `-1..=1`.
    pub velocity_track: f64,
    /// The portamento type code.
    pub portamento_type: f64,
    /// The mixer master gain in decibels.
    pub master_gain_db: f64,
    /// Whether the shared DC blocker is engaged.
    pub dc_enabled: bool,
    /// The filter response code.
    pub filter_type: f64,
    /// The filter form code.
    pub filter_form: f64,
    /// The filter cutoff in hertz.
    pub filter_cutoff_hz: f64,
    /// The filter quality factor.
    pub filter_q: f64,
    /// The filter drive in percent.
    pub filter_drive: f64,
    /// The filter keyboard tracking in percent.
    pub filter_keytrack: f64,
    /// The pass blend.
    pub filter_blend: f64,
    /// The shelf gain in decibels.
    pub filter_shelf_gain: f64,
    /// The filter-envelope depth in semitones.
    pub filter_env_depth: f64,
    /// The pitch-bend range in semitones.
    pub pitch_bend_range: f64,
}

impl Default for SynthPatch {
    fn default() -> Self {
        Self {
            version: PATCH_VERSION,
            name: "Init".to_owned(),
            author: String::new(),
            license: String::new(),
            folder: String::new(),
            voice_mode: VoiceMode::Poly.code(),
            osc: OscControls::default(),
            envelope: EnvelopeControls::default(),
            filter_envelope: EnvelopeControls::default(),
            mod_envelope: EnvelopeControls::default(),
            lfos: [LfoControls::default(); SYNTH_LFOS],
            routes: default_synth_routes(),
            matrix_depths: default_legacy_depths(),
            effects: EffectsControls::default(),
            tempo_bpm: default_of(STEP_SEQUENCER_PARAMETERS, PATTERN_BPM),
            step: StepControls::default(),
            arp: ArpControls::default(),
            polyphony: DEFAULT_SYNTH_POLYPHONY as f64,
            velocity_track: 1.0,
            portamento_type: PortamentoType::Off.code(),
            master_gain_db: default_of(Mixer::PARAMETERS, MASTER_GAIN_DB),
            dc_enabled: default_of(DcBlocker::PARAMETERS, ENABLED) >= 0.5,
            filter_type: default_of(Filter::PARAMETERS, FILTER_TYPE),
            filter_form: default_of(Filter::PARAMETERS, FILTER_FORM),
            filter_cutoff_hz: default_of(Filter::PARAMETERS, CUTOFF),
            filter_q: default_of(Filter::PARAMETERS, Q),
            filter_drive: default_of(Filter::PARAMETERS, FILTER_DRIVE),
            filter_keytrack: default_of(Filter::PARAMETERS, FILTER_KEYTRACK),
            filter_blend: default_of(Filter::PARAMETERS, FILTER_BLEND),
            filter_shelf_gain: default_of(Filter::PARAMETERS, FILTER_SHELF_GAIN),
            filter_env_depth: default_of(Filter::PARAMETERS, FILTER_ENV_DEPTH),
            pitch_bend_range: 2.0,
        }
    }
}

impl SynthPatch {
    /// Migrate a version-2 document to the route list.
    ///
    /// A version-2 document has no route list; its fixed row depths become the version-3 routes,
    /// and rows at depth zero are dropped. Version-3 documents are left as loaded, so an
    /// explicitly empty route list stays empty.
    pub fn upgrade(&mut self) {
        if self.version < PATCH_VERSION {
            self.routes = legacy_routes_from_depths(&self.matrix_depths);
            self.version = PATCH_VERSION;
        }
    }

    /// Resolve every route in this document to the engine's typed route.
    ///
    /// # Errors
    ///
    /// Returns the first unknown source or target key as a user-facing message.
    pub fn engine_routes(&self) -> Result<Vec<ModulationRoute>, String> {
        self.routes
            .iter()
            .map(SynthRoute::engine_route)
            .collect::<Result<Vec<_>, _>>()
    }
}

/// How many control-side envelope samples the per-voice display keeps.
pub const VOICE_TRACE_FRAMES: usize = 96;

/// A bounded, control-side history of one voice's three envelope levels.
///
/// The render path never touches this buffer. Each UI frame samples the lock-free
/// [`ModulationReadback`] for the selected voice, so the trace is block-rate rather than a
/// per-sample waveform.
#[derive(Debug, Clone)]
pub struct VoiceEnvelopeHistory {
    traces: [[f64; VOICE_TRACE_FRAMES]; 3],
    head: usize,
}

impl Default for VoiceEnvelopeHistory {
    fn default() -> Self {
        Self {
            traces: [[0.0; VOICE_TRACE_FRAMES]; 3],
            head: 0,
        }
    }
}

impl VoiceEnvelopeHistory {
    /// Push one amplitude, filter-envelope and modulation-envelope sample.
    pub fn push(&mut self, amplitude: f64, filter: f64, modulation: f64) {
        self.head = (self.head + 1) % VOICE_TRACE_FRAMES;
        self.traces[0][self.head] = finite_level(amplitude);
        self.traces[1][self.head] = finite_level(filter);
        self.traces[2][self.head] = finite_level(modulation);
    }

    /// Forget every sample.
    pub fn reset(&mut self) {
        self.traces = [[0.0; VOICE_TRACE_FRAMES]; 3];
        self.head = 0;
    }

    /// The amplitude, filter-envelope and modulation-envelope traces, oldest first.
    #[must_use]
    pub fn traces(&self) -> [[f64; VOICE_TRACE_FRAMES]; 3] {
        let mut out = [[0.0; VOICE_TRACE_FRAMES]; 3];
        let start = (self.head + 1) % VOICE_TRACE_FRAMES;
        for (source, target) in self.traces.iter().zip(out.iter_mut()) {
            for (offset, sample) in target.iter_mut().enumerate() {
                *sample = source[(start + offset) % VOICE_TRACE_FRAMES];
            }
        }
        out
    }
}

/// A bounded, control-side history of one voice's per-voice LFO output.
///
/// Like [`VoiceEnvelopeHistory`], this is sampled from the lock-free
/// [`ModulationReadback`] once per UI frame; the render path never touches the buffer.
#[derive(Debug, Clone)]
pub struct VoiceLfoHistory {
    trace: [f64; VOICE_TRACE_FRAMES],
    head: usize,
}

impl Default for VoiceLfoHistory {
    fn default() -> Self {
        Self {
            trace: [0.0; VOICE_TRACE_FRAMES],
            head: 0,
        }
    }
}

impl VoiceLfoHistory {
    /// Push one per-voice LFO sample in `-1..=1`.
    pub fn push(&mut self, value: f64) {
        self.head = (self.head + 1) % VOICE_TRACE_FRAMES;
        self.trace[self.head] = if value.is_finite() {
            value.clamp(-1.0, 1.0)
        } else {
            0.0
        };
    }

    /// Forget every sample.
    pub fn reset(&mut self) {
        self.trace = [0.0; VOICE_TRACE_FRAMES];
        self.head = 0;
    }

    /// The trace, oldest first.
    #[must_use]
    pub fn trace(&self) -> [f64; VOICE_TRACE_FRAMES] {
        let mut out = [0.0; VOICE_TRACE_FRAMES];
        let start = (self.head + 1) % VOICE_TRACE_FRAMES;
        for (offset, sample) in out.iter_mut().enumerate() {
            *sample = self.trace[(start + offset) % VOICE_TRACE_FRAMES];
        }
        out
    }
}

pub(crate) fn finite_level(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// The Synth tab's controls and live voice-allocation state.
///
/// The prepared graph and allocator live here; the page owns this state, and the audio
/// callback only receives scheduled events and parameter targets. Measuring the page or
/// drawing it without a device never allocates on the render path.
#[derive(Debug)]
pub struct SynthUi {
    /// Oscillator-stack controls broadcast to every voice.
    pub osc: OscControls,
    /// Amplitude-envelope controls broadcast to every voice.
    pub envelope: EnvelopeControls,
    /// Filter-envelope controls broadcast to every voice.
    pub filter_envelope: EnvelopeControls,
    /// Modulation-envelope controls broadcast to every voice.
    pub mod_envelope: EnvelopeControls,
    /// The LFO controls: two shared mono LFOs followed by one per-voice LFO.
    pub lfos: [LfoControls; SYNTH_LFOS],
    /// The modulation routes, in matrix row order.
    pub routes: Vec<SynthRoute>,
    /// The modulation source whose matrix rows and meter are highlighted.
    pub selected_mod_source: Option<&'static str>,
    /// The Signal Deck stage selected in the signal-path rail.
    pub focus_stage: SignalStage,
    /// The lowest MIDI note of the fixed four-octave on-screen keyboard.
    pub keyboard_lowest: u8,
    /// The target key whose destination overlay is shown, when one is selected.
    pub selected_mod_target: Option<String>,
    /// Whether the modulation matrix's full route editor is expanded when no source manager
    /// is showing. The matrix table always stays visible.
    pub routes_editor_open: bool,
    /// Whether the secondary "more sources" drawer on the Keyboard Mod card is open.
    pub more_sources_open: bool,
    /// Controls for the five master effects.
    pub effects: EffectsControls,
    /// The shared transport tempo in beats per minute.
    pub tempo_bpm: f64,
    /// The tempo-synced step-sequencer controls.
    pub step: StepControls,
    /// The active step-sequencer position readback.
    pub step_position: Option<StepPositionReadback>,
    /// The arpeggiator controls.
    pub arp: ArpControls,
    /// The audio-rate arpeggiator node's active-voice and current-note readback.
    pub arp_readback: Option<ArpReadback>,
    /// The allocator's mode.
    pub mode: VoiceMode,
    /// The active polyphony, `1..=SYNTH_VOICES`.
    pub polyphony: f64,
    /// The global velocity-track amount, `-1..=1`.
    pub velocity_track: f64,
    /// The portamento type code.
    pub portamento_type: f64,
    /// The velocity the on-screen keyboard emits.
    pub velocity: f64,
    /// The channel aftertouch the page sends to sounding voices.
    pub aftertouch: f64,
    /// The channel-wide MPE timbre (CC 74) the page sends to sounding voices, `0..=1`.
    pub timbre: f64,
    /// The pitch-wheel value, `-1..=1`, for the keyboard and channel 1 MIDI.
    pub pitch_bend: f64,
    /// The mod wheel, `0..=1`, for channel 1/CC1.
    pub mod_wheel: f64,
    /// The bend range in semitones for a full-scale pitch bend.
    pub pitch_bend_range: f64,
    /// Whether the sustain pedal is down.
    pub sustain: bool,
    /// Notes the on-screen keyboard currently holds, by MIDI note.
    pub pressed: [bool; 128],
    /// The fixed-capacity allocator that decides which voice plays which note.
    pub allocator: VoiceAllocator,
    /// The active synth plan's stable node addresses, when its graph is installed.
    pub layout: Option<VoiceAtlas>,
    /// The live modulation-source readback for the active Synth plan.
    pub modulation: Option<ModulationReadback>,
    /// The bounded per-voice waveform trace for the active Synth plan.
    pub voice_trace: Option<VoiceTraceReadback>,
    /// The last note the page started, for the voice readout.
    pub last_note: Option<u8>,
    /// The voice whose envelope levels the analysis card shows.
    pub selected_voice: usize,
    /// The selected voice's control-side envelope history.
    pub voice_envelopes: VoiceEnvelopeHistory,
    /// The selected voice's control-side poly-LFO history.
    pub voice_lfo: VoiceLfoHistory,
}

impl Default for SynthUi {
    fn default() -> Self {
        Self {
            osc: OscControls::default(),
            envelope: EnvelopeControls::default(),
            filter_envelope: EnvelopeControls::default(),
            mod_envelope: EnvelopeControls::default(),
            lfos: [LfoControls::default(); SYNTH_LFOS],
            routes: default_synth_routes(),
            selected_mod_source: None,
            focus_stage: SignalStage::Filter,
            keyboard_lowest: 48,
            selected_mod_target: None,
            routes_editor_open: false,
            more_sources_open: false,
            effects: EffectsControls::default(),
            tempo_bpm: default_of(STEP_SEQUENCER_PARAMETERS, PATTERN_BPM),
            step: StepControls::default(),
            step_position: None,
            arp: ArpControls::default(),
            arp_readback: None,
            mode: VoiceMode::Poly,
            polyphony: DEFAULT_SYNTH_POLYPHONY as f64,
            velocity_track: 1.0,
            portamento_type: PortamentoType::Off.code(),
            velocity: DEFAULT_NOTE_VELOCITY,
            aftertouch: 0.0,
            timbre: 0.0,
            pitch_bend: 0.0,
            mod_wheel: 0.0,
            pitch_bend_range: 2.0,
            sustain: false,
            pressed: [false; 128],
            allocator: {
                let mut allocator = VoiceAllocator::new(SYNTH_VOICES);
                allocator.set_polyphony(DEFAULT_SYNTH_POLYPHONY);
                allocator
            },
            layout: None,
            modulation: None,
            voice_trace: None,
            last_note: None,
            selected_voice: 0,
            voice_envelopes: VoiceEnvelopeHistory::default(),
            voice_lfo: VoiceLfoHistory::default(),
        }
    }
}

impl SynthUi {
    /// Select the voice whose envelope levels the analysis card shows.
    ///
    /// Changing the selection clears the trace so samples from two voices are never mixed.
    pub fn select_voice(&mut self, voice: usize) {
        let voice = voice.min(SYNTH_VOICES.saturating_sub(1));
        if self.selected_voice != voice {
            self.selected_voice = voice;
            self.voice_envelopes.reset();
            self.voice_lfo.reset();
        }
    }
}

/// One node's compiled timing, copied from the engine for the signal-flow lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeTiming {
    /// The node's stable key.
    pub key: NodeKey,
    /// The node's own declared latency.
    pub latency_frames: usize,
    /// The node's own declared tail.
    pub tail: Tail,
    /// The compiled path latency to this node's output.
    pub path_latency_frames: usize,
    /// The compiled path tail to this node's output.
    pub path_tail: Tail,
}

/// The compiled graph summary the page can show without touching the callback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphSummary {
    /// The nodes in compiled order.
    pub nodes: Vec<NodeTiming>,
    /// The compiled graph path latency.
    pub latency_frames: usize,
    /// The compiled graph tail.
    pub tail: Tail,
}

impl Default for GraphSummary {
    fn default() -> Self {
        Self {
            nodes: Vec::new(),
            latency_frames: 0,
            tail: Tail::Frames(0),
        }
    }
}

impl GraphSummary {
    /// Copy the timing of a prepared plan.
    #[must_use]
    pub fn of_plan(plan: &GraphPlan) -> Self {
        Self {
            nodes: plan
                .node_infos()
                .map(|info| NodeTiming {
                    key: info.key,
                    latency_frames: info.latency_frames,
                    tail: info.tail,
                    path_latency_frames: info.path_latency_frames,
                    path_tail: info.path_tail,
                })
                .collect(),
            latency_frames: plan.latency_frames(),
            tail: plan.tail(),
        }
    }

    /// Copy the timing of an engine's active plan.
    #[must_use]
    pub fn of_engine(engine: &Engine) -> Self {
        Self {
            nodes: engine
                .node_infos()
                .map(|info| NodeTiming {
                    key: info.key,
                    latency_frames: info.latency_frames,
                    tail: info.tail,
                    path_latency_frames: info.path_latency_frames,
                    path_tail: info.path_tail,
                })
                .collect(),
            latency_frames: engine.latency_frames(),
            tail: engine.tail(),
        }
    }

    /// One node's timing by stable key.
    #[must_use]
    pub fn node(&self, key: NodeKey) -> Option<NodeTiming> {
        self.nodes.iter().copied().find(|node| node.key == key)
    }
}

/// Where one patch is stored: the embedded factory bank, the user bank, or both when a user
/// patch shadows a factory name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchEntry {
    /// The patch name shown in the browser.
    pub name: String,
    /// Whether the embedded factory bank contains this name.
    pub factory: bool,
    /// Whether the user's on-disk bank contains this name.
    pub user: bool,
    /// The user patch's folder name, empty when it lives in the default folder.
    pub folder: String,
}

/// Which Helm exchange the page's file modal is preparing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelmIoKind {
    /// Load a `.helm` document into the Synth controls.
    ImportPatch,
    /// Write the current Synth patch as a `.helm` document.
    ExportPatch,
    /// Merge a `.helmbank` archive into the user bank.
    ImportBank,
    /// Write the user bank as a `.helmbank` archive.
    ExportBank,
}

/// The open Helm file modal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelmIo {
    /// Which direction and format the modal is preparing.
    pub kind: HelmIoKind,
    /// The path the modal will send when it is submitted.
    pub path: String,
}

/// The MIDI controller assignment for one modulation target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MidiLearnBinding {
    /// The controller number, `0..=127`.
    pub controller: u8,
    /// The control the controller drives.
    pub target: ModulationTarget,
}

/// The bank selected in the patch browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PatchBank {
    /// The embedded read-only factory bank.
    #[default]
    Factory,
    /// The user's saved patches.
    User,
}

impl PatchBank {
    /// The bank's label in the browser.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Factory => "Factory",
            Self::User => "User",
        }
    }
}

/// Which Synth surface is showing: the Helm board or one of the two secondary views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SynthView {
    /// The Helm board: oscillators, modules, envelopes, LFOs, step and the footer.
    #[default]
    Board,
    /// The modulation route editor and its source manager.
    Routes,
    /// The per-voice readback and waveform traces.
    Voice,
}

impl SynthView {
    /// Every secondary view in tab order.
    pub const ALL: [Self; 3] = [Self::Board, Self::Routes, Self::Voice];

    /// The view's label in the tab strip.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Board => "Board",
            Self::Routes => "Routes",
            Self::Voice => "Voice",
        }
    }
}

/// The Audio page's presentation skin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SynthSkin {
    /// The vn-core theme, the default.
    #[default]
    VnCore,
    /// The optional neutral grey Helm-style variant.
    Helm,
}

impl SynthSkin {
    /// The skin's label in the Info panel.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::VnCore => "vn-core",
            Self::Helm => "Helm neutral",
        }
    }
}

/// The Signal Deck's six focusable stages, in the signal-path rail's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SignalStage {
    /// The oscillator stack.
    Osc,
    /// The mixer, sub oscillator and feedback group.
    Mix,
    /// The filter.
    #[default]
    Filter,
    /// The amplitude envelope that shapes the voice output.
    Amp,
    /// The five-node master effects rack.
    Fx,
    /// The output monitor in the instrument bar.
    Out,
}

impl SignalStage {
    /// Every stage in rail order.
    pub const ALL: [Self; 6] = [Self::Osc, Self::Mix, Self::Filter, Self::Amp, Self::Fx, Self::Out];

    /// The rail's label for this stage.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Osc => "OSC",
            Self::Mix => "MIX",
            Self::Filter => "FILTER",
            Self::Amp => "AMP",
            Self::Fx => "FX",
            Self::Out => "OUT",
        }
    }
}

/// The filter node settings of a replacement plan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilterSettings {
    /// The stable key the filter node will have in the replacement.
    pub node: NodeKey,
    /// The filter response code.
    pub filter_type: f64,
    /// The filter form: `0` one pole, `1` biquad.
    pub form: f64,
    /// The cutoff in hertz.
    pub cutoff: f64,
    /// The quality factor.
    pub q: f64,
    /// The pass blend for the blended response types.
    pub blend: f64,
    /// The shelf gain in decibels for the shelf response types.
    pub shelf_gain: f64,
}

impl Default for FilterSettings {
    fn default() -> Self {
        Self {
            node: FILTER_KEY,
            filter_type: default_of(Filter::PARAMETERS, FILTER_TYPE),
            form: default_of(Filter::PARAMETERS, FILTER_FORM),
            cutoff: default_of(Filter::PARAMETERS, CUTOFF),
            q: default_of(Filter::PARAMETERS, Q),
            blend: default_of(Filter::PARAMETERS, FILTER_BLEND),
            shelf_gain: default_of(Filter::PARAMETERS, FILTER_SHELF_GAIN),
        }
    }
}

/// How a prepared graph replaces the running one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GraphTransition {
    /// A cut that keeps the state of every node whose key and contract survive.
    CutRetain,
    /// A cut that starts every node fresh.
    CutFresh,
    /// An equal-gain linear fade over [`FADE_MS`], with fresh nodes.
    #[default]
    Fade,
}

impl GraphTransition {
    /// The install options for a stream at `sample_rate`.
    #[must_use]
    pub fn options(self, sample_rate: u32) -> InstallOptions {
        match self {
            Self::CutRetain => InstallOptions::cut(),
            Self::CutFresh => InstallOptions::cut_fresh(),
            Self::Fade => {
                let frames = ((FADE_MS * f64::from(sample_rate)) / 1_000.0).round() as usize;
                InstallOptions::fade(frames.max(1))
            }
        }
    }
}

/// The graph summary and handles a worker sends when a stream opens.
#[derive(Debug)]
pub struct AudioReady {
    /// The live stream handle.
    pub handle: OutputHandle,
    /// The prepared graph's timing metadata.
    pub graph: GraphSummary,
    /// The bounded engine-output tap, when the stream was opened with one.
    pub tap: Option<OutputTapHandle>,
}
