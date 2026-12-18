//! The reference application's tiny audio rig.
//!
//! Two source voices feed a strip each, then a mixer, a DC blocker and a filter. This is not a
//! product; it is the smallest graph that proves the engine, the device layer and the UI can
//! share one live parameter path. A real application replaces [`test_signal_engine`] with its
//! own modules and keeps the same `Engine` / `OutputHandle` arrangement.

use std::io::Cursor;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use vn_audio::{
    ARP_AFTERTOUCH, ARP_ALL_OFF, ARP_ENABLED, ARP_GATE_PERCENT, ARP_LFO_RETRIGGER, ARP_MOD_WHEEL, ARP_MODE,
    ARP_NOTE_OFF, ARP_NOTE_ON, ARP_NOTE_VELOCITY, ARP_OCTAVES, ARP_PATTERN, ARP_PITCH_BEND, ARP_PITCH_WHEEL,
    ARP_POLYPHONY, ARP_PORTAMENTO_MS, ARP_PORTAMENTO_TYPE, ARP_RATE_HZ, ARP_RETRIGGER, ARP_STEP_RETRIGGER,
    ARP_TIMBRE, ARP_VELOCITY_TRACK, ATTACK, ArpPattern, ArpReadback, CURVE, CUTOFF, ChannelStrip, DECAY,
    DELAY, DELAY_ENABLED, DELAY_FEEDBACK, DELAY_MIX, DELAY_PARAMETERS, DELAY_TIME_MS, DISTORTION_DRIVE,
    DISTORTION_ENABLED, DISTORTION_MIX, DISTORTION_PARAMETERS, DISTORTION_TYPE, DcBlocker, ENABLED, Engine,
    EngineBuilder, Envelope, FILTER_BLEND, FILTER_DRIVE, FILTER_ENV_DEPTH, FILTER_FORM, FILTER_KEYTRACK,
    FILTER_SHELF_GAIN, FILTER_TYPE, FORMANT_BAND_COUNT, FORMANT_BAND_LEVEL, FORMANT_BAND_RESONANCE,
    FORMANT_BAND_TUNE, FORMANT_ENABLED, FORMANT_PARAMETERS, FORMANT_X, FORMANT_Y, FREQUENCY, Filter, GAIN_DB,
    GATE, Gain, GraphPlan, HOLD, InstallOptions, LFO_DEPTH, LFO_PARAMETERS, LFO_PHASE, LFO_RATE, LFO_RESET,
    LFO_WAVEFORM, MASTER_GAIN_DB, MAX_MODULATION_ROWS, MAX_PATTERN_STEPS as SYNTH_STEPS, MAX_SHARED_LFOS,
    MAX_SHARED_MODULATION_ROWS, MAX_VOICES, MODULATION_SOURCE_AMPLITUDE_ENVELOPE,
    MODULATION_SOURCE_FILTER_ENVELOPE, MODULATION_SOURCE_MODULATION_ENVELOPE, MODULATION_SOURCE_POLY_LFO,
    MidiMessage, MidiParser, Mixer, ModulationReadback, ModulationRoute, ModulationSource, ModulationTarget,
    ModulationTargetKind, NUM_STEPS as STEP_NUM_STEPS, NodeId, NodeKey, OSC_B_DETUNE, OSC_B_HARMONIZE,
    OSC_B_LEVEL, OSC_B_RATIO, OSC_B_SPREAD, OSC_B_TRANSPOSE, OSC_B_TUNE, OSC_B_UNISON, OSC_B_WAVEFORM,
    OSC_DETUNE, OSC_FEEDBACK, OSC_FEEDBACK_TRANSPOSE, OSC_FEEDBACK_TUNE, OSC_FM_AMOUNT, OSC_HARMONIZE,
    OSC_LEVEL, OSC_NOISE_LEVEL, OSC_PARAMETERS, OSC_PORTAMENTO_MS, OSC_PULSE_WIDTH, OSC_SATURATION,
    OSC_SPREAD, OSC_SUB_LEVEL, OSC_SUB_OCTAVE, OSC_SUB_SHUFFLE, OSC_SUB_WAVEFORM, OSC_SYNC, OSC_TRANSPOSE,
    OSC_TUNE, OSC_UNISON, OSC_WAVEFORM, PAN, PATTERN_BPM, PERFORMANCE_MOD_WHEEL, PERFORMANCE_PITCH_WHEEL,
    ParameterDescriptor, ParameterId, ParameterScale, ParameterTarget, PortamentoType, Q, RELEASE,
    REVERB_DAMPING, REVERB_ENABLED, REVERB_FEEDBACK, REVERB_MIX, REVERB_PARAMETERS, RPN_MPE_CONFIGURATION,
    RPN_PITCH_BEND_SENSITIVITY, STEP_PARAMETERS, STEP_RESET, STEP_SEQUENCER_PARAMETERS, STEP_SMOOTHING_MS,
    STEPS_PER_BEAT, STUTTER_ENABLED, STUTTER_PARAMETERS, STUTTER_RATE, STUTTER_RESAMPLE_RATE,
    STUTTER_SOFTNESS, SUSTAIN, ScheduledEvent, Signal, Sine, Source, StepPositionReadback, Tail, TempoSync,
    VoiceAllocator, VoiceAssignment, VoiceAtlas, VoiceBuilder, VoiceGraph, VoiceMode, VoicePhase,
    VoiceTraceReadback, WAVEFORM, Waveform, step_timing, synced_hz, synced_ms, tracked_velocity,
};
use vn_audio_analysis::{DEFAULT_WINDOW_FRAMES, SpectrumAnalyzer, SpectrumPeak};
use vn_audio_file::{AudioSpec, Limits, SampleFormat, WavEncoder};
use vn_audio_io::{OutputDevice, OutputHandle, OutputTapHandle};

/// How fast the meter's peak-hold mark falls, in dB per second.
const HOLD_DECAY_DB_PER_SECOND: f64 = 20.0;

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
const LEGACY_MATRIX_ROUTES: [(ModulationSource, ModulationTarget); SYNTH_MATRIX_ROWS] = [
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

fn default_legacy_depths() -> [f64; SYNTH_MATRIX_ROWS] {
    let mut depths = [0.0; SYNTH_MATRIX_ROWS];
    if let Some(first) = depths.first_mut() {
        *first = 1.0;
    }
    if let Some(step) = depths.last_mut() {
        *step = 0.5;
    }
    depths
}

fn legacy_routes_from_depths(depths: &[f64; SYNTH_MATRIX_ROWS]) -> Vec<SynthRoute> {
    LEGACY_MATRIX_ROUTES
        .iter()
        .zip(depths)
        .filter(|(_, depth)| depth.is_finite() && depth.abs() > 0.0)
        .map(|((source, target), depth)| SynthRoute::new(*source, *target, *depth))
        .collect()
}

fn default_synth_routes() -> Vec<SynthRoute> {
    legacy_routes_from_depths(&default_legacy_depths())
}

fn same_route_shape(left: &[SynthRoute], right: &[SynthRoute]) -> bool {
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

fn finite_level(value: f64) -> f64 {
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

/// Parse hexadecimal MIDI bytes split by spaces, commas or semicolons.
fn parse_midi_hex(text: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    for token in
        text.split(|character: char| character.is_whitespace() || character == ',' || character == ';')
    {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        let digits = token
            .strip_prefix("0x")
            .or_else(|| token.strip_prefix("0X"))
            .unwrap_or(token);
        if digits.is_empty() || digits.len() % 2 != 0 {
            return Err(format!("{:?} is not a pair of hexadecimal digits", token));
        }
        for pair in digits.as_bytes().chunks(2) {
            let pair = std::str::from_utf8(pair).map_err(|_| "MIDI bytes must be ASCII".to_owned())?;
            let byte = u8::from_str_radix(pair, 16).map_err(|_| format!("{:?} is not hexadecimal", pair))?;
            bytes.push(byte);
        }
    }
    Ok(bytes)
}

/// The next absolute frame on a period grid at or after `frame`.
///
/// Returns `frame` when the period is invalid, so a stopped clock never produces a far-future
/// reset by accident.
fn next_grid_frame(frame: u64, sample_rate: f64, hz: f64) -> u64 {
    if !sample_rate.is_finite() || sample_rate <= 0.0 || !hz.is_finite() || hz <= 0.0 {
        return frame;
    }
    let period = sample_rate / hz;
    if !period.is_finite() || period <= 0.0 {
        return frame;
    }
    let next = (frame as f64 / period).ceil() * period;
    if next.is_finite() && next >= 0.0 {
        next.round() as u64
    } else {
        frame
    }
}

fn default_of(parameters: &'static [ParameterDescriptor], id: ParameterId) -> f64 {
    parameters
        .iter()
        .find(|parameter| parameter.id == id)
        .map_or(0.0, |parameter| parameter.default)
}

/// A normalized controller value mapped through the target's own range and scale.
fn midi_scaled(parameters: &'static [ParameterDescriptor], id: ParameterId, normalized: f64) -> f64 {
    let Some(parameter) = parameters.iter().find(|parameter| parameter.id == id) else {
        return normalized;
    };
    let n = normalized.clamp(0.0, 1.0);
    if parameter.scale == ParameterScale::Logarithmic && parameter.min > 0.0 && parameter.max > parameter.min
    {
        parameter.min * (parameter.max / parameter.min).powf(n)
    } else {
        parameter.min + (parameter.max - parameter.min) * n
    }
}

fn connect_stereo(builder: &mut EngineBuilder, target: NodeId, source: NodeId) -> Result<(), String> {
    for channel in 0..2 {
        builder
            .connect(target, channel, Source::node(source, channel))
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// Build the stereo test-signal graph for `sample_rate` with the reference filter settings.
pub fn test_signal_engine(sample_rate: u32) -> Result<Engine, String> {
    let plan = test_signal_plan(sample_rate, FilterSettings::default())?;
    Ok(Engine::new(plan))
}

/// Build the stereo test-signal graph for `sample_rate` and one filter node.
///
/// Source A and source B each pass through an ADSR voice and a gain/pan strip, are summed by
/// the mixer, then pass the DC blocker and the master filter. The two voice gates start
/// closed, so the device opens silent; the page opens the gates with its signal control. All
/// other controls start at the value their parameter descriptor declares.
///
/// # Errors
///
/// The graph builder refuses an invalid rate or a channel budget it cannot carry; the message
/// is for the window's notice, not for a log in the callback.
pub fn test_signal_plan(sample_rate: u32, filter: FilterSettings) -> Result<GraphPlan, String> {
    let mut builder = EngineBuilder::new(f64::from(sample_rate), MAX_BLOCK_FRAMES, 0, 2)
        .map_err(|error| error.to_string())?;

    let frequency = default_of(Signal::PARAMETERS, FREQUENCY);
    let waveform = Waveform::from_code(default_of(Signal::PARAMETERS, WAVEFORM)).unwrap_or(Waveform::Sine);
    let signal_a = builder.add(SIGNAL_A_KEY, Box::new(Signal::new(2, frequency, waveform)));
    let signal_b = builder.add(SIGNAL_B_KEY, Box::new(Signal::new(2, frequency, waveform)));

    let envelope_a = builder.add(ENVELOPE_A_KEY, Box::new(Envelope::new(2)));
    let envelope_b = builder.add(ENVELOPE_B_KEY, Box::new(Envelope::new(2)));
    connect_stereo(&mut builder, envelope_a, signal_a)?;
    connect_stereo(&mut builder, envelope_b, signal_b)?;

    let gain_db = default_of(ChannelStrip::PARAMETERS, GAIN_DB);
    let pan = default_of(ChannelStrip::PARAMETERS, PAN);
    let strip_a = builder.add(STRIP_A_KEY, Box::new(ChannelStrip::new(gain_db, pan)));
    let strip_b = builder.add(STRIP_B_KEY, Box::new(ChannelStrip::new(gain_db, pan)));
    connect_stereo(&mut builder, strip_a, envelope_a)?;
    connect_stereo(&mut builder, strip_b, envelope_b)?;

    let mixer = builder.add(
        MIXER_KEY,
        Box::new(Mixer::new(2, default_of(Mixer::PARAMETERS, MASTER_GAIN_DB))),
    );
    for (input, (node, channel)) in [(strip_a, 0), (strip_a, 1), (strip_b, 0), (strip_b, 1)]
        .into_iter()
        .enumerate()
    {
        builder
            .connect(mixer, input, Source::node(node, channel))
            .map_err(|error| error.to_string())?;
    }

    let dc = builder.add(DC_KEY, Box::new(DcBlocker::new(2)));
    connect_stereo(&mut builder, dc, mixer)?;
    let filter = builder.add(
        filter.node,
        Box::new(
            Filter::new(2)
                .with_type(filter.filter_type)
                .with_form(filter.form)
                .with_cutoff(filter.cutoff)
                .with_q(filter.q)
                .with_blend(filter.blend)
                .with_shelf_gain(filter.shelf_gain),
        ),
    );
    connect_stereo(&mut builder, filter, dc)?;

    for channel in 0..2 {
        builder
            .connect_output(channel, Source::node(filter, channel))
            .map_err(|error| error.to_string())?;
    }
    builder.build_plan().map_err(|error| error.to_string())
}

/// Build the demo's polyphonic Synth graph for `sample_rate`.
///
/// The default voice template gives every voice its own voice signal, velocity matrix,
/// oscillator stack, three envelopes, filter, velocity gain and channel strip. Two shared
/// mono LFOs, one per-voice LFO and the envelope sources feed the matrix; the shared mixer and
/// DC blocker close the graph. The plan is prepared here, off the audio thread.
///
/// # Errors
///
/// Returns the graph builder's typed refusal as a message for the page's notice.
pub fn synth_graph(sample_rate: u32) -> Result<VoiceGraph, String> {
    let routes = default_synth_routes()
        .iter()
        .map(SynthRoute::engine_route)
        .collect::<Result<Vec<_>, _>>()?;
    synth_graph_with_routes(sample_rate, &routes)
}

/// Build the Synth graph for an explicit route list.
///
/// The route list fixes the matrix source and target wires and the initial depths. A route set
/// change prepares a new plan; the caller installs it at a block boundary.
///
/// # Errors
///
/// Returns a route or graph refusal as a user-facing message.
pub fn synth_graph_with_routes(sample_rate: u32, routes: &[ModulationRoute]) -> Result<VoiceGraph, String> {
    VoiceBuilder::new(SYNTH_VOICES, f64::from(sample_rate), MAX_BLOCK_FRAMES)
        .with_shared_lfo_count(SYNTH_SHARED_LFOS.min(MAX_SHARED_LFOS))
        .with_filter_envelope(true)
        .with_mod_envelope(true)
        .with_poly_lfo(true)
        .with_envelope_time_modulation(true)
        .with_effects(true)
        .with_step_sequencer(true)
        .with_arpeggiator(true)
        .with_modulation_readback(true)
        .with_voice_trace(true)
        .build_routed(routes)
        .map_err(|error| error.to_string())
}

/// The stable addresses of the default Synth graph, without keeping a prepared plan.
///
/// The keys do not depend on the sample rate, so the page can hold the layout before a stream
/// opens and still address the same nodes once it does.
///
/// # Errors
///
/// Returns the graph builder's typed refusal as a message.
pub fn synth_layout(sample_rate: u32) -> Result<VoiceAtlas, String> {
    synth_graph(sample_rate).map(|graph| graph.atlas)
}

/// Sample rate used by an offline WAV export.
pub const RENDER_SAMPLE_RATE: u32 = 48_000;
/// The note held by a patch export: middle C.
const RENDER_NOTE: u8 = 60;
/// The velocity of the export note.
const RENDER_VELOCITY: f64 = 0.8;
/// How long the export note is held.
pub const RENDER_HOLD_MS: u32 = 1_500;
/// The tail rendered after the export note is released.
pub const RENDER_TAIL_MS: u32 = 2_000;
/// Frames of fade at the edge of the bare test tone, so the file boundary is silent.
const TEST_TONE_FADE_FRAMES: usize = 240;

/// Render the current Synth patch to a stereo 24-bit WAV.
///
/// The render uses the same prepared plan, parameter targets and note events the live page
/// uses, just through [`Engine::render_offline`]. It holds C4 for 1.5 s and keeps a 2 s tail;
/// it never opens an output device, so it is deterministic and suitable for comparing a
/// vn-core render with the same patch played in Helm.
///
/// # Errors
///
/// Returns a route, graph or codec refusal as a sentence for the page's notice.
pub fn render_patch_wav(patch: &SynthPatch) -> Result<Vec<u8>, String> {
    let routes = patch.engine_routes()?;
    let graph = synth_graph_with_routes(RENDER_SAMPLE_RATE, &routes)?;
    let atlas = graph.atlas.clone();
    let mut audio = AudioUi {
        sample_rate: RENDER_SAMPLE_RATE,
        ..AudioUi::default()
    };
    audio.apply_synth_patch(patch)?;
    audio.synth.layout = Some(atlas.clone());
    let targets = audio.synth_parameter_targets();

    let mut allocator = VoiceAllocator::new(SYNTH_VOICES);
    let polyphony = patch.polyphony.round().clamp(1.0, SYNTH_VOICES as f64) as usize;
    allocator.set_polyphony(polyphony);
    let assignment = allocator.note_on(RENDER_NOTE, RENDER_VELOCITY);
    let mut events = Vec::new();
    events.extend_from_slice(atlas.note_on(assignment, 0).as_slice());
    let hold_frames = u64::from(RENDER_SAMPLE_RATE) * u64::from(RENDER_HOLD_MS) / 1_000;
    if let Some(release) = allocator.note_off(RENDER_NOTE) {
        events.extend_from_slice(atlas.note_off(release, hold_frames).as_slice());
    }

    let mut engine = Engine::new(graph.plan);
    let total_frames = u64::from(RENDER_SAMPLE_RATE) * u64::from(RENDER_HOLD_MS + RENDER_TAIL_MS) / 1_000;
    let (left, right) = render_channels(&mut engine, &events, &targets, total_frames)?;
    encode_wav(&left, &right)
}

/// Render a 440 Hz sine through a prepared engine: the known reference for A/B listening.
///
/// The tone is two seconds long, which is 880 whole cycles at 440 Hz. It goes through the same
/// engine block path as the Synth graph, so it exercises the vn-core render path without any
/// patch or modulation. A short fade at each edge keeps the file itself from clicking. Use the
/// same tone in Helm to separate a device or driver problem from a Synth-graph problem.
///
/// # Errors
///
/// Returns a graph or codec refusal as a sentence for the page's notice.
pub fn render_test_tone_wav() -> Result<Vec<u8>, String> {
    let mut builder = EngineBuilder::new(f64::from(RENDER_SAMPLE_RATE), MAX_BLOCK_FRAMES, 0, 2)
        .map_err(|error| error.to_string())?;
    let tone = builder.add(NodeKey::new(1), Box::new(Sine::new(2, 440.0)));
    let gain = builder.add(NodeKey::new(2), Box::new(Gain::new(2, 0.25)));
    for channel in 0..2 {
        builder
            .connect(gain, channel, Source::node(tone, channel))
            .map_err(|error| error.to_string())?;
        builder
            .connect_output(channel, Source::node(gain, channel))
            .map_err(|error| error.to_string())?;
    }
    let mut engine = builder.build().map_err(|error| error.to_string())?;
    let frames = u64::from(RENDER_SAMPLE_RATE) * 2;
    let (mut left, mut right) = render_channels(&mut engine, &[], &[], frames)?;
    let fade = TEST_TONE_FADE_FRAMES.min(left.len() / 2);
    let last = left.len().saturating_sub(1);
    for index in 0..fade {
        let scale = index as f64 / fade as f64;
        left[index] *= scale;
        left[last - index] *= scale;
        right[index] *= scale;
        right[last - index] *= scale;
    }
    encode_wav(&left, &right)
}

fn render_channels(
    engine: &mut Engine,
    events: &[ScheduledEvent],
    targets: &[ParameterTarget],
    total_frames: u64,
) -> Result<(Vec<f64>, Vec<f64>), String> {
    let block_frames = MAX_BLOCK_FRAMES.min(engine.max_block_frames());
    let total = usize::try_from(total_frames).map_err(|_| "the render is too long".to_owned())?;
    let mut left = vec![0.0_f64; total];
    let mut right = vec![0.0_f64; total];
    let mut block_left = vec![0.0_f64; block_frames];
    let mut block_right = vec![0.0_f64; block_frames];
    let mut rendered = 0usize;
    let mut first = true;
    while rendered < total {
        let frames = (total - rendered).min(block_frames);
        let mut outputs: [&mut [f64]; 2] = [&mut block_left[..frames], &mut block_right[..frames]];
        engine
            .render_offline(
                &[],
                &mut outputs,
                frames,
                if first { events } else { &[] },
                if first { targets } else { &[] },
            )
            .map_err(|error| error.to_string())?;
        left[rendered..rendered + frames].copy_from_slice(&block_left[..frames]);
        right[rendered..rendered + frames].copy_from_slice(&block_right[..frames]);
        rendered += frames;
        first = false;
    }
    Ok((left, right))
}

fn encode_wav(left: &[f64], right: &[f64]) -> Result<Vec<u8>, String> {
    let spec =
        AudioSpec::new(RENDER_SAMPLE_RATE, 2, SampleFormat::Pcm24).map_err(|error| error.to_string())?;
    let mut cursor = Cursor::new(Vec::new());
    let mut encoder =
        WavEncoder::new(&mut cursor, spec, Limits::default()).map_err(|error| error.to_string())?;
    const CHUNK: usize = 4_096;
    let mut start = 0usize;
    while start < left.len() {
        let frames = (left.len() - start).min(CHUNK);
        let end = start + frames;
        encoder
            .write_planar(&[&left[start..end], &right[start..end]], frames)
            .map_err(|error| error.to_string())?;
        start = end;
    }
    encoder.finalize().map_err(|error| error.to_string())?;
    Ok(cursor.into_inner())
}

/// The controls for one source/mixer channel.
///
/// Every value is in the unit its parameter descriptor declares: the waveform is a
/// [`WAVEFORM`] code, attack, decay and release are milliseconds, sustain is a percentage,
/// gain is decibels and pan is a stereo-balance percentage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChannelUi {
    /// The selected source shape (`WAVEFORM` value).
    pub waveform: f64,
    /// The oscillator, noise-filter or impulse-rate frequency in hertz.
    pub frequency: f64,
    /// The ADSR attack time in milliseconds.
    pub attack_ms: f64,
    /// The ADSR decay time in milliseconds.
    pub decay_ms: f64,
    /// The ADSR sustain level in percent.
    pub sustain_percent: f64,
    /// The ADSR release time in milliseconds.
    pub release_ms: f64,
    /// The channel gain in decibels.
    pub gain_db: f64,
    /// The channel balance in percent: -100 is hard left, +100 hard right.
    pub pan_percent: f64,
}

impl Default for ChannelUi {
    fn default() -> Self {
        Self {
            waveform: default_of(Signal::PARAMETERS, WAVEFORM),
            frequency: default_of(Signal::PARAMETERS, FREQUENCY),
            attack_ms: default_of(Envelope::PARAMETERS, ATTACK),
            decay_ms: default_of(Envelope::PARAMETERS, DECAY),
            sustain_percent: default_of(Envelope::PARAMETERS, SUSTAIN),
            release_ms: default_of(Envelope::PARAMETERS, RELEASE),
            gain_db: default_of(ChannelStrip::PARAMETERS, GAIN_DB),
            pan_percent: default_of(ChannelStrip::PARAMETERS, PAN),
        }
    }
}

/// One reading of the meter, already smoothed for display.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeterReading {
    /// The left channel's peak in the most recent callback.
    pub left: f64,
    /// The right channel's peak in the most recent callback.
    pub right: f64,
    /// The left channel's held peak, falling at 20 dB per second.
    pub hold_left: f64,
    /// The right channel's held peak, falling at 20 dB per second.
    pub hold_right: f64,
    /// Samples above full scale since the clip latch was last cleared.
    pub clipped: u64,
    /// Whether a clip has happened since the latch was last cleared.
    pub clip_latched: bool,
}

/// What the Audio page controls and shows.
///
/// The engine state lives in the worker and the audio callback; this struct holds only the
/// controls, the handle that publishes their changes, and the meter's UI-side hold/clip
/// state. A render test can build its default without opening a device.
pub struct AudioUi {
    /// Output devices the worker last listed.
    pub devices: Vec<OutputDevice>,
    /// The selected device name; `None` means the host's current default.
    pub device: Option<String>,
    /// Whether the page has asked the worker for the device list.
    pub devices_requested: bool,
    /// Whether a device query is in flight.
    pub refreshing: bool,
    /// A start was asked for and the ready/failure event has not arrived.
    pub starting: bool,
    /// Whether the page has made its one automatic attempt to open the default output.
    pub auto_open_attempted: bool,
    /// The requested sample rate.
    pub sample_rate: u32,
    /// The requested fixed buffer, or the host's default.
    pub buffer_frames: Option<u32>,
    /// Whether the live Synth readbacks and meters animate; off keeps the last drawn frame.
    pub animate_graphics: bool,
    /// Channel A's source, voice and strip controls.
    pub channel_a: ChannelUi,
    /// Channel B's source, voice and strip controls.
    pub channel_b: ChannelUi,
    /// The mixer's master gain in decibels.
    pub master_gain_db: f64,
    /// Whether the DC blocker is engaged.
    pub dc_enabled: bool,
    /// The filter response code from the engine's `TYPE_CHOICES`.
    pub filter_type: f64,
    /// The filter form of the active filter node: `0` is one pole, `1` is biquad.
    pub filter_form: f64,
    /// The filter form of the prepared replacement node.
    pub prepared_filter_form: f64,
    /// The active filter node's stable key; a form change replaces the node with a new key.
    pub filter_key: NodeKey,
    /// How the prepared graph will replace the running one.
    pub transition: GraphTransition,
    /// The last control-side publication failure for a prepared graph.
    pub prepared_error: Option<String>,
    /// The compiled timing the signal-flow lane shows.
    pub graph: GraphSummary,
    /// The filter cutoff in hertz.
    pub filter_cutoff_hz: f64,
    /// The filter quality factor.
    pub filter_q: f64,
    /// The filter input drive in percent.
    pub filter_drive: f64,
    /// The per-voice filter keyboard tracking in percent.
    pub filter_keytrack: f64,
    /// The pass blend for the blended filter responses.
    pub filter_blend: f64,
    /// The shelf gain in decibels for the shelf filter responses.
    pub filter_shelf_gain: f64,
    /// The filter-envelope depth in semitones.
    pub filter_env_depth: f64,
    /// The filter response the power toggle restores when it turns the filter back on.
    pub filter_power_previous: f64,
    /// Whether the page's explicit signal control is sounding. The stream can be open while
    /// this is false; then both voice gates are closed.
    pub signal_on: bool,
    /// The live stream handle; `None` while stopped.
    pub handle: Option<OutputHandle>,
    /// The Synth surface's controls, allocator and active graph addresses.
    pub synth: SynthUi,
    /// Which Synth surface is showing: the Helm board or a secondary view.
    pub synth_view: SynthView,
    /// The Audio page's presentation skin.
    pub synth_skin: SynthSkin,
    /// Whether the Synth focus mode hides the shell rail and top bar.
    pub synth_focus_mode: bool,
    /// Which prepared graph the running stream carries; `None` while stopped.
    pub active_graph: Option<ActiveGraph>,
    /// The last control-side refusal while preparing or installing the Synth graph.
    pub synth_error: Option<String>,
    /// The name the Synth page saves a patch under.
    pub patch_name: String,
    /// The author saved with the current patch, editable in the patch browser.
    pub patch_author: String,
    /// The licence saved with the current patch, editable in the patch browser.
    pub patch_license: String,
    /// The folder saved with the current patch, editable in the patch browser.
    pub patch_folder: String,
    /// The patch names found in the bank.
    pub patch_names: Vec<String>,
    /// The patch catalogue with its bank membership.
    pub patch_entries: Vec<PatchEntry>,
    /// The bank selected in the patch browser.
    pub patch_bank: PatchBank,
    /// The folders selected in the patch browser; empty selects every folder in the bank.
    pub patch_folders: Vec<String>,
    /// The text filtering the patch-browser list.
    pub patch_search: String,
    /// The last patch save/load message.
    pub patch_notice: Option<String>,
    /// Whether the Synth page's patch browser popup is open.
    pub patch_browser_open: bool,
    /// Whether the Synth page's Info panel is open.
    pub info_open: bool,
    /// Raw bytes typed into the page's MIDI/MPE field.
    pub midi_hex: String,
    /// The last MIDI/MPE message.
    pub midi_notice: Option<String>,
    /// The MIDI input ports the worker last listed.
    pub midi_devices: Vec<String>,
    /// The MIDI input names the user selected; several may be active together.
    pub midi_selected: Vec<String>,
    /// The open MIDI input names, when connections are open.
    pub midi_connected: Vec<String>,
    /// The control waiting for the next MIDI controller while learn is armed.
    pub midi_learn_target: Option<ModulationTarget>,
    /// The session's learned controller-to-control assignments.
    pub midi_learn_bindings: Vec<MidiLearnBinding>,
    /// The open Helm patch or bank file modal.
    pub helm_io: Option<HelmIo>,
    /// The folder new Helm file paths start in, filled from the suite's Downloads view.
    pub helm_io_dir: String,
    /// Whether the page has asked the worker for the port list.
    pub midi_devices_requested: bool,
    /// The running MIDI byte parser.
    midi_parser: MidiParser,
    /// The note each MIDI channel currently holds, for MPE per-note expression.
    midi_channel_notes: [Option<u8>; 16],
    /// The latest pitch bend on each MIDI channel, normalized to `-1..=1`.
    midi_channel_bend: [f64; 16],
    /// The latest mod wheel on each MIDI channel, normalized to `0..=1`.
    midi_channel_mod_wheel: [f64; 16],
    /// The latest channel pressure on each MIDI channel.
    midi_channel_pressure: [f64; 16],
    /// The latest MPE timbre (CC 74) on each MIDI channel.
    midi_channel_timbre: [f64; 16],
    /// How many member channels the lower MPE zone owns; zero disables the zone.
    pub mpe_lower_members: u8,
    /// How many member channels the upper MPE zone owns; zero disables the zone.
    pub mpe_upper_members: u8,
    /// Every complete MIDI message routed since the page opened, including the hex field.
    pub midi_messages: u64,
    /// The selected Audio-page tab.
    pub tab: AudioTab,
    /// The displayed analysis channel.
    pub spectrum_channel: SpectrumChannel,
    /// The analysis window length, in frames.
    pub spectrum_window_frames: usize,
    /// The per-window smoothing percentage; zero is no smoothing.
    pub spectrum_smoothing_percent: usize,
    tap: Option<OutputTapHandle>,
    analyzers: Vec<SpectrumAnalyzer>,
    tap_buffers: Vec<Vec<f64>>,
    scope: Vec<f64>,
    hold_left: f64,
    hold_right: f64,
    clip_mark: u64,
    clip_latched: bool,
    meter_updated: Option<Instant>,
}

impl Default for AudioUi {
    fn default() -> Self {
        let filter_form = default_of(Filter::PARAMETERS, FILTER_FORM);
        let graph = test_signal_plan(48_000, FilterSettings::default())
            .map(|plan| GraphSummary::of_plan(&plan))
            .unwrap_or_default();
        let synth = SynthUi {
            layout: synth_layout(48_000).ok(),
            ..SynthUi::default()
        };
        Self {
            devices: Vec::new(),
            device: None,
            devices_requested: false,
            refreshing: false,
            starting: false,
            auto_open_attempted: false,
            sample_rate: 48_000,
            buffer_frames: None,
            animate_graphics: true,
            channel_a: ChannelUi::default(),
            channel_b: ChannelUi::default(),
            master_gain_db: default_of(Mixer::PARAMETERS, MASTER_GAIN_DB),
            dc_enabled: default_of(DcBlocker::PARAMETERS, ENABLED) >= 0.5,
            filter_type: default_of(Filter::PARAMETERS, FILTER_TYPE),
            filter_form,
            prepared_filter_form: filter_form,
            filter_key: FILTER_KEY,
            transition: GraphTransition::Fade,
            prepared_error: None,
            graph,
            filter_cutoff_hz: default_of(Filter::PARAMETERS, CUTOFF),
            filter_q: default_of(Filter::PARAMETERS, Q),
            filter_drive: default_of(Filter::PARAMETERS, FILTER_DRIVE),
            filter_keytrack: default_of(Filter::PARAMETERS, FILTER_KEYTRACK),
            filter_blend: default_of(Filter::PARAMETERS, FILTER_BLEND),
            filter_shelf_gain: default_of(Filter::PARAMETERS, FILTER_SHELF_GAIN),
            filter_env_depth: default_of(Filter::PARAMETERS, FILTER_ENV_DEPTH),
            filter_power_previous: default_of(Filter::PARAMETERS, FILTER_TYPE),
            signal_on: false,
            handle: None,
            synth,
            synth_view: SynthView::Board,
            synth_skin: SynthSkin::VnCore,
            synth_focus_mode: false,
            active_graph: None,
            synth_error: None,
            patch_name: "Init".to_owned(),
            patch_author: String::new(),
            patch_license: String::new(),
            patch_folder: String::new(),
            patch_names: Vec::new(),
            patch_entries: Vec::new(),
            patch_bank: PatchBank::Factory,
            patch_folders: Vec::new(),
            patch_search: String::new(),
            patch_notice: None,
            patch_browser_open: false,
            info_open: false,
            midi_hex: String::new(),
            midi_notice: None,
            midi_devices: Vec::new(),
            midi_selected: Vec::new(),
            midi_connected: Vec::new(),
            midi_learn_target: None,
            midi_learn_bindings: Vec::new(),
            helm_io: None,
            helm_io_dir: String::new(),
            midi_devices_requested: false,
            midi_parser: MidiParser::new(),
            midi_channel_notes: [None; 16],
            midi_channel_bend: [0.0; 16],
            midi_channel_mod_wheel: [0.0; 16],
            midi_channel_pressure: [0.0; 16],
            midi_channel_timbre: [0.0; 16],
            mpe_lower_members: 0,
            mpe_upper_members: 0,
            midi_messages: 0,
            tab: AudioTab::Synth,
            spectrum_channel: SpectrumChannel::Left,
            spectrum_window_frames: DEFAULT_WINDOW_FRAMES,
            spectrum_smoothing_percent: 0,
            tap: None,
            analyzers: Vec::new(),
            tap_buffers: Vec::new(),
            scope: Vec::new(),
            hold_left: 0.0,
            hold_right: 0.0,
            clip_mark: 0,
            clip_latched: false,
            meter_updated: None,
        }
    }
}

impl AudioUi {
    /// Whether there is a running stream to draw live counters for.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.handle.is_some()
    }

    /// Whether the page should keep repainting for a starting or running stream.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.handle.is_some() || self.starting
    }

    /// Whether the live Synth meters and readbacks should animate this frame.
    ///
    /// A stream that is open still runs when this is false; the page simply keeps its last
    /// drawn trace and the shell returns to its quiet repaint cadence.
    #[must_use]
    pub fn wants_animation(&self) -> bool {
        self.is_active() && self.animate_graphics
    }

    /// Remember the device list and drop a selection the list no longer contains.
    pub fn set_devices(&mut self, devices: Vec<OutputDevice>) {
        self.devices = devices;
        self.refreshing = false;
        if let Some(device) = &self.device
            && !self.devices.iter().any(|candidate| &candidate.name == device)
        {
            self.device = None;
        }
    }

    /// Take the stream the worker opened (or its absence) and push the current controls.
    ///
    /// A stopped or replaced stream forgets a signal that was sounding; the next stream also
    /// opens silent and waits for the page's signal control.
    pub fn set_handle(&mut self, ready: Option<AudioReady>) {
        self.starting = false;
        let (handle, graph, tap) = match ready {
            Some(ready) => (Some(ready.handle), Some(ready.graph), ready.tap),
            None => (None, None, None),
        };
        if handle.is_none() {
            self.signal_on = false;
            self.synth.allocator.reset();
            self.synth.pressed.fill(false);
            self.synth.sustain = false;
            self.synth.modulation = None;
            self.synth.voice_trace = None;
            self.synth.step_position = None;
            self.synth.arp_readback = None;
        }
        if let Some(graph) = graph {
            self.graph = graph;
        }
        self.hold_left = 0.0;
        self.hold_right = 0.0;
        self.clip_mark = 0;
        self.clip_latched = false;
        self.meter_updated = None;
        self.active_graph = handle.as_ref().map(|_| ActiveGraph::Signal);
        self.handle = handle;
        self.tap = tap;
        self.reset_spectrum();
        self.push_parameters();
        self.ensure_graph_for_tab();
    }

    /// Move the Audio page to one of its views and install that view's prepared graph.
    ///
    /// The test bench and the analysis view are reachable from the Info panel; moving back to
    /// Synth reinstalls the Helm-shaped graph before the page draws its controls.
    pub fn set_tab(&mut self, tab: AudioTab) {
        if self.tab == tab {
            return;
        }
        self.tab = tab;
        self.ensure_graph_for_tab();
        self.push_parameters();
    }

    fn ensure_graph_for_tab(&mut self) {
        let wanted = match self.tab {
            AudioTab::Synth => Some(ActiveGraph::Synth),
            AudioTab::Signal => Some(ActiveGraph::Signal),
            AudioTab::Analysis => None,
        };
        let Some(wanted) = wanted else {
            return;
        };
        if self.handle.is_none() || self.active_graph == Some(wanted) {
            return;
        }
        let result = match wanted {
            ActiveGraph::Signal => self.install_signal_graph(),
            ActiveGraph::Synth => self.install_synth_graph(),
        };
        if let Err(error) = result {
            self.synth_error = Some(error);
        }
    }

    fn reset_synth_runtime(&mut self) {
        self.synth.allocator.reset();
        self.synth.pressed.fill(false);
        self.synth.sustain = false;
        self.synth.last_note = None;
        self.synth.arp_readback = None;
        self.midi_channel_notes = [None; 16];
        self.signal_on = false;
    }

    fn install_synth_graph(&mut self) -> Result<(), String> {
        let Some(handle) = self.handle.clone() else {
            return Err("there is no open output to receive the synth graph".to_owned());
        };
        let sample_rate = handle.info().sample_rate;
        let routes = self
            .synth
            .routes
            .iter()
            .map(SynthRoute::engine_route)
            .collect::<Result<Vec<_>, _>>()?;
        let graph = synth_graph_with_routes(sample_rate, &routes)?;
        let summary = GraphSummary::of_plan(&graph.plan);
        let layout = graph.atlas.clone();
        let modulation = graph.modulation.clone();
        let voice_trace = graph.voice_trace.clone();
        let step_position = graph.step_position.clone();
        let arpeggiator = graph.arpeggiator.clone();
        match handle.install_plan(graph.plan, InstallOptions::cut_fresh()) {
            Ok(()) => {
                self.active_graph = Some(ActiveGraph::Synth);
                self.graph = summary;
                self.synth.layout = Some(layout);
                self.synth.modulation = modulation;
                self.synth.voice_trace = voice_trace;
                self.synth.step_position = step_position;
                self.reset_synth_runtime();
                self.synth.arp_readback = arpeggiator;
                self.synth_error = None;
                self.push_parameters();
                Ok(())
            }
            Err((plan, error)) => {
                drop(plan);
                Err(error.to_string())
            }
        }
    }

    fn install_signal_graph(&mut self) -> Result<(), String> {
        let Some(handle) = self.handle.clone() else {
            return Err("there is no open output to receive the signal graph".to_owned());
        };
        let sample_rate = handle.info().sample_rate;
        let settings = FilterSettings {
            node: self.filter_key,
            filter_type: self.filter_type,
            form: self.filter_form,
            cutoff: self.filter_cutoff_hz,
            q: self.filter_q,
            blend: self.filter_blend,
            shelf_gain: self.filter_shelf_gain,
        };
        let plan = test_signal_plan(sample_rate, settings)?;
        let summary = GraphSummary::of_plan(&plan);
        match handle.install_plan(plan, InstallOptions::cut_fresh()) {
            Ok(()) => {
                self.active_graph = Some(ActiveGraph::Signal);
                self.graph = summary;
                self.synth.layout = None;
                self.synth.modulation = None;
                self.synth.voice_trace = None;
                self.synth.step_position = None;
                self.synth.arp_readback = None;
                self.synth.allocator.reset();
                self.synth.pressed.fill(false);
                self.synth.sustain = false;
                self.synth.last_note = None;
                self.midi_channel_notes = [None; 16];
                self.signal_on = false;
                self.synth_error = None;
                self.push_parameters();
                Ok(())
            }
            Err((plan, error)) => {
                drop(plan);
                Err(error.to_string())
            }
        }
    }

    fn selected_analyzer(&self) -> Option<&SpectrumAnalyzer> {
        match self.spectrum_channel {
            SpectrumChannel::Left => self.analyzers.first(),
            SpectrumChannel::Right => self.analyzers.get(1).or_else(|| self.analyzers.first()),
        }
    }

    /// How many channels the configured analysis has.
    #[must_use]
    pub fn spectrum_channels(&self) -> usize {
        self.analyzers.len()
    }

    /// The latest spectrum bins for the selected channel.
    #[must_use]
    pub fn spectrum_bins(&self) -> Option<&[f64]> {
        self.selected_analyzer().map(SpectrumAnalyzer::magnitudes_db)
    }

    /// The most recent left-channel frames drained from the output tap.
    #[must_use]
    pub fn scope_samples(&self) -> &[f64] {
        &self.scope
    }

    /// The selected channel's spectrum bin width, in hertz.
    #[must_use]
    pub fn spectrum_bin_hz(&self) -> Option<f64> {
        self.selected_analyzer().map(SpectrumAnalyzer::bin_hz)
    }

    /// The strongest bin of the selected channel's latest completed window.
    #[must_use]
    pub fn spectrum_peak(&self) -> Option<SpectrumPeak> {
        self.selected_analyzer().and_then(SpectrumAnalyzer::peak)
    }

    /// How many complete analysis windows the selected channel has computed.
    #[must_use]
    pub fn spectrum_windows(&self) -> u64 {
        self.selected_analyzer().map_or(0, SpectrumAnalyzer::windows)
    }

    /// Frames the callback could not enqueue because the analysis tap was full.
    #[must_use]
    pub fn spectrum_dropped_frames(&self) -> u64 {
        self.tap.as_ref().map_or(0, OutputTapHandle::dropped_frames)
    }

    /// Reconfigure the analysis window and smoothing from the current controls.
    ///
    /// This is a control-side reset: both channel analyzers are rebuilt and their partial
    /// windows are dropped. The window and smoothing values are owned by the page and usually
    /// changed through the dropdowns on the analysis tab.
    pub fn rebuild_spectrum(&mut self) {
        self.reset_spectrum();
    }

    /// Drain the bounded output tap and feed every channel's control-side analyzer.
    ///
    /// This is called on the UI thread. It never runs in the audio callback; each call is
    /// bounded by [`SPECTRUM_DRAIN_FRAMES`]. Both engine output channels are analyzed, and the
    /// selector decides which one the chart shows without re-reading history.
    pub fn pump_spectrum(&mut self) {
        let Some(tap) = self.tap.as_mut() else {
            return;
        };
        let channels = tap.channels();
        if channels == 0
            || self.analyzers.len() != channels
            || self.tap_buffers.len() != channels
            || self
                .tap_buffers
                .iter()
                .any(|buffer| buffer.len() < SPECTRUM_DRAIN_FRAMES)
        {
            return;
        }
        let ready = tap.ready_frames();
        if ready == 0 {
            return;
        }
        let frames = ready.min(SPECTRUM_DRAIN_FRAMES);
        let mut slices: Vec<&mut [f64]> = self
            .tap_buffers
            .iter_mut()
            .map(|buffer| &mut buffer[..frames])
            .collect();
        if let Ok(read) = tap.read_planar(&mut slices, frames)
            && read > 0
        {
            for (analyzer, buffer) in self.analyzers.iter_mut().zip(&self.tap_buffers) {
                let _ = analyzer.push(&buffer[..read]);
            }
            if let Some(left) = self.tap_buffers.first() {
                self.scope.extend_from_slice(&left[..read]);
                if self.scope.len() > SCOPE_FRAMES {
                    let excess = self.scope.len() - SCOPE_FRAMES;
                    self.scope.drain(..excess);
                }
            }
        }
    }

    fn reset_spectrum(&mut self) {
        self.tap_buffers = Vec::new();
        self.analyzers = Vec::new();
        self.scope.clear();
        let Some(handle) = &self.handle else {
            return;
        };
        let Some(tap) = &self.tap else {
            return;
        };
        let channels = tap.channels();
        if channels == 0 {
            return;
        }
        let smoothing = self.spectrum_smoothing_percent as f64 / 100.0;
        let mut analyzers = Vec::with_capacity(channels);
        for _ in 0..channels {
            let Ok(mut analyzer) =
                SpectrumAnalyzer::new(handle.info().sample_rate, self.spectrum_window_frames)
            else {
                return;
            };
            if analyzer.set_smoothing(smoothing).is_err() {
                return;
            }
            analyzers.push(analyzer);
        }
        self.tap_buffers = (0..channels).map(|_| vec![0.0; SPECTRUM_DRAIN_FRAMES]).collect();
        self.analyzers = analyzers;
    }

    /// Read the meter's current peaks, held peaks and clip latch.
    ///
    /// The per-channel peaks come from the callback's `OutputStatus`; the hold and the clip
    /// latch are UI-side. The hold falls at 20 dB per second between draws, so it is computed
    /// from the elapsed time rather than from an assumed frame rate. Returns `None` when no
    /// stream is open.
    pub fn meter_reading(&mut self) -> Option<MeterReading> {
        let (left, right, total_clipped) = {
            let handle = self.handle.as_ref()?;
            let status = handle.status();
            (status.peak_left(), status.peak_right(), status.clipped())
        };
        let now = Instant::now();
        let elapsed = self
            .meter_updated
            .map_or(0.0, |then| now.duration_since(then).as_secs_f64());
        self.meter_updated = Some(now);
        let decay = 10_f64.powf(-HOLD_DECAY_DB_PER_SECOND * elapsed / 20.0);
        self.hold_left = (self.hold_left * decay).max(left);
        self.hold_right = (self.hold_right * decay).max(right);
        if total_clipped > self.clip_mark {
            self.clip_latched = true;
        }
        Some(MeterReading {
            left,
            right,
            hold_left: self.hold_left,
            hold_right: self.hold_right,
            clipped: total_clipped.saturating_sub(self.clip_mark),
            clip_latched: self.clip_latched,
        })
    }

    /// Clear the clip latch without changing the stream or the cumulative clip counter.
    pub fn clear_clip(&mut self) {
        if let Some(handle) = &self.handle {
            self.clip_mark = handle.status().clipped();
            self.clip_latched = false;
        }
    }

    /// Start or stop the signal without closing the stream.
    ///
    /// The signal can only sound while a stream is open; calling this with no handle leaves
    /// the page silent and does nothing else.
    pub fn set_signal(&mut self, on: bool) {
        self.signal_on = on && self.handle.is_some() && self.active_graph == Some(ActiveGraph::Signal);
        let gate = if self.signal_on { 1.0 } else { 0.0 };
        self.send_parameter(ENVELOPE_A_KEY, GATE, gate);
        self.send_parameter(ENVELOPE_B_KEY, GATE, gate);
    }

    /// Release any retired graph plans the callback has returned to the control side.
    pub fn reclaim_retired(&mut self) -> usize {
        self.handle.as_ref().map_or(0, OutputHandle::reclaim_retired)
    }

    /// Whether the page has a filter form change waiting for a plan.
    #[must_use]
    pub fn prepared_changed(&self) -> bool {
        (self.prepared_filter_form - self.filter_form).abs() > 1e-9
    }

    /// How many of the current nodes a cut would keep after the prepared replacement.
    ///
    /// A form change replaces the filter node under a new key, so the other eight survive a
    /// cut that retains state. A cut fresh or a fade starts every node fresh.
    #[must_use]
    pub fn prepared_preserved_nodes(&self) -> usize {
        if self.transition == GraphTransition::CutRetain {
            self.graph.nodes.len().saturating_sub(1)
        } else {
            0
        }
    }

    /// Publish the prepared filter replacement to the running stream.
    ///
    /// The new plan gives the filter a fresh stable key and starts that node from the form the
    /// page prepared; the other nodes keep their keys. The publication is control-side. The
    /// plan is built here, off the audio thread, and the returned failure is shown on the card.
    ///
    /// # Errors
    ///
    /// Returns a message when no stream is open, the plan cannot be built, or the adapter
    /// refuses the publication. A refused plan is dropped on this control thread.
    pub fn apply_prepared_graph(&mut self) -> Result<(), String> {
        let Some(handle) = self.handle.clone() else {
            return Err("there is no open output to receive the graph".to_owned());
        };
        if self.active_graph != Some(ActiveGraph::Signal) {
            return Err(
                "the prepared filter applies to the Signal graph; open Signal & mixer first".to_owned(),
            );
        }
        if !self.prepared_changed() {
            return Ok(());
        }
        let Some(node) = self.filter_key.get().checked_add(1) else {
            return Err("the filter's stable key ran out of counter space".to_owned());
        };
        let settings = FilterSettings {
            node: NodeKey::new(node),
            filter_type: self.filter_type,
            form: self.prepared_filter_form,
            cutoff: self.filter_cutoff_hz,
            q: self.filter_q,
            blend: self.filter_blend,
            shelf_gain: self.filter_shelf_gain,
        };
        let plan = match test_signal_plan(self.sample_rate, settings) {
            Ok(plan) => plan,
            Err(error) => {
                self.prepared_error = Some(error.clone());
                return Err(error);
            }
        };
        let graph = GraphSummary::of_plan(&plan);
        let options = self.transition.options(self.sample_rate);
        match handle.install_plan(plan, options) {
            Ok(()) => {
                self.filter_key = NodeKey::new(node);
                self.filter_form = self.prepared_filter_form;
                self.graph = graph;
                self.prepared_error = None;
                self.push_parameters();
                Ok(())
            }
            Err((plan, error)) => {
                drop(plan);
                let message = error.to_string();
                self.prepared_error = Some(message.clone());
                Err(message)
            }
        }
    }

    /// Publish one parameter target for the next block, if a stream is open.
    pub fn send_parameter(&self, node: NodeKey, parameter: ParameterId, value: f64) {
        if let Some(handle) = &self.handle {
            let _ = handle.set_parameter(node, parameter, value);
        }
    }

    /// Whether the polyphonic Synth graph is the active prepared graph.
    #[must_use]
    pub fn synth_active(&self) -> bool {
        self.active_graph == Some(ActiveGraph::Synth) && self.handle.is_some()
    }

    /// How many voices the allocator currently considers active.
    #[must_use]
    pub fn synth_active_voices(&self) -> usize {
        if self.synth.arp.enabled {
            return self
                .synth
                .arp_readback
                .as_ref()
                .map_or(0, ArpReadback::active_voices);
        }
        self.synth.allocator.active_voices()
    }

    fn note_frame(&self) -> u64 {
        self.handle.as_ref().map_or(0, |handle| {
            handle.status().frames().saturating_add(NOTE_SCHEDULE_LEAD_FRAMES)
        })
    }

    /// Start a note on the Synth graph's allocator.
    ///
    /// The allocator chooses the voice, then the voice atlas turns that assignment into
    /// scheduled frequency and gate events. The events are queued a fixed lead ahead of the
    /// rendered frame so they are still in the future when the callback receives them. A note
    /// pressed while no stream is open updates the page and allocator state but sends nothing.
    pub fn synth_note_on(&mut self, note: u8, velocity: f64) {
        let note = note.min(127);
        if self.handle.is_some()
            && self.tab == AudioTab::Synth
            && self.active_graph != Some(ActiveGraph::Synth)
        {
            self.ensure_graph_for_tab();
        }
        self.synth.pressed[note as usize] = true;
        if self.synth.arp.enabled {
            self.synth.last_note = Some(note);
            if self.synth_active()
                && let (Some(handle), Some(layout)) = (self.handle.as_ref(), self.synth.layout.as_ref())
                && let Some(arp) = layout.arpeggiator()
            {
                let frame = self.note_frame();
                let velocity = if velocity.is_finite() {
                    velocity.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let _ = handle.send_event(ScheduledEvent::new(arp, ARP_NOTE_VELOCITY, frame, velocity));
                let _ = handle.send_event(ScheduledEvent::new(arp, ARP_NOTE_ON, frame, f64::from(note)));
            }
            return;
        }
        let frame = self.note_frame();
        let velocity = tracked_velocity(velocity, self.synth.velocity_track);
        let assignment = self.synth.allocator.note_on(note, velocity);
        self.synth.last_note = Some(assignment.note);
        if !self.synth_active() {
            return;
        }
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        let Some(layout) = self.synth.layout.as_ref() else {
            return;
        };
        let portamento = self.portamento_time(&assignment);
        if let Some(oscillator) = layout.voice(assignment.voice).map(|nodes| nodes.oscillator) {
            let _ = handle.send_event(ScheduledEvent::new(
                oscillator,
                OSC_PORTAMENTO_MS,
                frame,
                portamento,
            ));
        }
        for event in layout.note_on(assignment, frame).as_slice() {
            let _ = handle.send_event(*event);
        }
        if self.synth.aftertouch > 0.0 {
            for event in layout
                .aftertouch(assignment.voice, self.synth.aftertouch, frame)
                .as_slice()
            {
                let _ = handle.send_event(*event);
            }
        }
        if self.synth.pitch_bend != 0.0 {
            for event in layout
                .pitch_bend(
                    assignment.voice,
                    self.synth.pitch_bend * self.synth.pitch_bend_range,
                    frame,
                )
                .as_slice()
            {
                let _ = handle.send_event(*event);
            }
        }
        for event in layout
            .mod_wheel(assignment.voice, self.synth.mod_wheel, frame)
            .as_slice()
        {
            let _ = handle.send_event(*event);
        }
        for event in layout
            .timbre(assignment.voice, self.synth.timbre, frame)
            .as_slice()
        {
            let _ = handle.send_event(*event);
        }
        for event in layout
            .pitch_wheel(assignment.voice, self.synth.pitch_bend, frame)
            .as_slice()
        {
            let _ = handle.send_event(*event);
        }
        self.trigger_shared_retriggers(handle, layout, frame);
    }

    /// Set the channel aftertouch sent to every sounding Synth voice.
    ///
    /// The value is clamped to `0..=1` and also becomes the value applied to the next note-on.
    /// A non-finite value is ignored.
    pub fn set_synth_aftertouch(&mut self, value: f64) {
        if !value.is_finite() {
            return;
        }
        let value = value.clamp(0.0, 1.0);
        self.synth.aftertouch = value;
        self.send_arp_parameter(ARP_AFTERTOUCH, value);
        if !self.synth_active() {
            return;
        }
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        let Some(layout) = self.synth.layout.as_ref() else {
            return;
        };
        let frame = self.note_frame();
        for voice in 0..layout.voice_count() {
            let sounding = self
                .synth
                .allocator
                .voice_state(voice)
                .is_some_and(|state| state.phase != VoicePhase::Idle);
            if !sounding {
                continue;
            }
            for event in layout.aftertouch(voice, value, frame).as_slice() {
                let _ = handle.send_event(*event);
            }
        }
    }

    /// Set the channel pitch bend sent to every sounding Synth voice.
    ///
    /// The value is normalized to `-1..=1`; the selected bend range turns it into semitones.
    /// It also becomes the bend applied to the next note-on. A non-finite value is ignored.
    pub fn set_synth_pitch_bend(&mut self, value: f64) {
        if !value.is_finite() {
            return;
        }
        let value = value.clamp(-1.0, 1.0);
        self.synth.pitch_bend = value;
        self.send_arp_parameter(ARP_PITCH_BEND, value * self.synth.pitch_bend_range);
        self.send_arp_parameter(ARP_PITCH_WHEEL, value);
        if !self.synth_active() {
            return;
        }
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        let Some(layout) = self.synth.layout.as_ref() else {
            return;
        };
        let frame = self.note_frame();
        for voice in 0..layout.voice_count() {
            let sounding = self
                .synth
                .allocator
                .voice_state(voice)
                .is_some_and(|state| state.phase != VoicePhase::Idle);
            if !sounding {
                continue;
            }
            for event in layout
                .pitch_bend(voice, value * self.synth.pitch_bend_range, frame)
                .as_slice()
            {
                let _ = handle.send_event(*event);
            }
            for event in layout.pitch_wheel(voice, value, frame).as_slice() {
                let _ = handle.send_event(*event);
            }
        }
        for event in layout.shared_pitch_wheel(value, frame).as_slice() {
            let _ = handle.send_event(*event);
        }
    }

    /// Set the channel mod wheel sent to every sounding Synth voice.
    ///
    /// The value is clamped to `0..=1` and also becomes the value applied to the next note-on.
    /// A non-finite value is ignored.
    pub fn set_synth_mod_wheel(&mut self, value: f64) {
        if !value.is_finite() {
            return;
        }
        let value = value.clamp(0.0, 1.0);
        self.synth.mod_wheel = value;
        self.send_arp_parameter(ARP_MOD_WHEEL, value);
        if !self.synth_active() {
            return;
        }
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        let Some(layout) = self.synth.layout.as_ref() else {
            return;
        };
        let frame = self.note_frame();
        for voice in 0..layout.voice_count() {
            let sounding = self
                .synth
                .allocator
                .voice_state(voice)
                .is_some_and(|state| state.phase != VoicePhase::Idle);
            if !sounding {
                continue;
            }
            for event in layout.mod_wheel(voice, value, frame).as_slice() {
                let _ = handle.send_event(*event);
            }
        }
        for event in layout.shared_mod_wheel(value, frame).as_slice() {
            let _ = handle.send_event(*event);
        }
    }

    /// Set the channel-wide MPE timbre (CC 74) sent to every sounding Synth voice.
    ///
    /// The value is clamped to `0..=1` and also becomes the value applied to the next note-on.
    /// A non-finite value is ignored.
    pub fn set_synth_timbre(&mut self, value: f64) {
        if !value.is_finite() {
            return;
        }
        let value = value.clamp(0.0, 1.0);
        self.synth.timbre = value;
        self.send_arp_parameter(ARP_TIMBRE, value);
        if !self.synth_active() {
            return;
        }
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        let Some(layout) = self.synth.layout.as_ref() else {
            return;
        };
        let frame = self.note_frame();
        for voice in 0..layout.voice_count() {
            let sounding = self
                .synth
                .allocator
                .voice_state(voice)
                .is_some_and(|state| state.phase != VoicePhase::Idle);
            if !sounding {
                continue;
            }
            for event in layout.timbre(voice, value, frame).as_slice() {
                let _ = handle.send_event(*event);
            }
        }
    }

    /// Route one MIDI/MPE message through the Synth allocator.
    ///
    /// Channel 1 (zero-based channel 0) is the channel-wide expression path: pitch bend and
    /// channel pressure reach every sounding voice. Channels 2–16 are MPE member channels;
    /// their bend and pressure address the voice holding that channel's current note.
    pub fn synth_midi_message(&mut self, message: MidiMessage) {
        match message {
            MidiMessage::NoteOn {
                channel,
                note,
                velocity,
            } => {
                let channel = usize::from(channel.min(15));
                self.midi_channel_notes[channel] = Some(note);
                self.synth_note_on(note, velocity);
                if self.channel_is_member(channel) {
                    self.apply_channel_expression(channel);
                }
            }
            MidiMessage::NoteOff { channel, note } => {
                let channel = usize::from(channel.min(15));
                if self.midi_channel_notes[channel] == Some(note) {
                    self.midi_channel_notes[channel] = None;
                }
                self.synth_note_off(note);
            }
            MidiMessage::ChannelAftertouch { channel, pressure } => {
                let channel = usize::from(channel.min(15));
                self.midi_channel_pressure[channel] = pressure.clamp(0.0, 1.0);
                if channel == 0 || self.channel_is_master(channel) {
                    self.set_synth_aftertouch(pressure);
                } else if self.channel_is_member(channel) {
                    self.apply_channel_expression(channel);
                }
            }
            MidiMessage::PolyAftertouch {
                channel,
                note,
                pressure,
            } => {
                let _ = channel;
                self.send_aftertouch_to_note(note, pressure);
            }
            MidiMessage::PitchBend { channel, value } => {
                let channel = usize::from(channel.min(15));
                self.midi_channel_bend[channel] = value.clamp(-1.0, 1.0);
                if channel == 0 || self.channel_is_master(channel) {
                    self.set_synth_pitch_bend(value);
                } else if self.channel_is_member(channel) {
                    self.apply_channel_expression(channel);
                }
            }
            MidiMessage::ControlChange {
                channel,
                controller,
                value,
            } => {
                let channel = usize::from(channel.min(15));
                let normalized = f64::from(value) / 127.0;
                let learned = if let Some(target) = self.midi_learn_target.take() {
                    self.midi_learn_bindings
                        .retain(|binding| binding.controller != controller && binding.target != target);
                    self.midi_learn_bindings
                        .push(MidiLearnBinding { controller, target });
                    self.midi_notice = Some(format!("MIDI CC {controller} assigned to {}.", target.label()));
                    Some(target)
                } else {
                    self.midi_learn_bindings
                        .iter()
                        .find(|binding| binding.controller == controller)
                        .map(|binding| binding.target)
                };
                if let Some(target) = learned {
                    self.set_midi_target_value(target, normalized);
                    self.push_parameters();
                }
                match controller {
                    1 => {
                        let mod_wheel = f64::from(value) / 127.0;
                        self.midi_channel_mod_wheel[channel] = mod_wheel;
                        if channel == 0 || self.channel_is_master(channel) {
                            self.set_synth_mod_wheel(mod_wheel);
                        } else if self.channel_is_member(channel) {
                            self.apply_channel_expression(channel);
                        }
                    }
                    64 => self.set_synth_sustain(value >= 64),
                    74 => {
                        let timbre = f64::from(value) / 127.0;
                        self.midi_channel_timbre[channel] = timbre;
                        if channel == 0 || self.channel_is_master(channel) {
                            self.set_synth_timbre(timbre);
                        } else if self.channel_is_member(channel) {
                            self.apply_channel_expression(channel);
                        }
                    }
                    120 | 123 => self.synth_all_off(),
                    _ => {}
                }
            }
            MidiMessage::Rpn {
                channel,
                parameter,
                value,
            } => self.apply_rpn(channel, parameter, value),
        }
    }

    /// Whether `channel` is a member channel of a configured MPE zone.
    ///
    /// A configured zone owns its declared member channels; channels outside both zones are
    /// independent MIDI channels and their expression does not reach a voice. With no zone
    /// configured, the legacy channel-per-note mapping keeps channels 1–15 as members so an
    /// existing patch behaves as it did before MPE zone configuration.
    fn channel_is_member(&self, channel: usize) -> bool {
        if channel == 0 || channel >= 16 {
            return false;
        }
        if self.mpe_lower_members == 0 && self.mpe_upper_members == 0 {
            return true;
        }
        let lower = usize::from(self.mpe_lower_members);
        let upper = usize::from(self.mpe_upper_members);
        (1..=lower).contains(&channel) || (upper > 0 && (15 - upper..=14).contains(&channel))
    }

    /// Whether `channel` is a master channel: channel 1 always, channel 16 while its upper zone
    /// is configured.
    fn channel_is_master(&self, channel: usize) -> bool {
        channel == 15 && self.mpe_upper_members > 0
    }

    /// Apply a completed RPN data entry.
    ///
    /// RPN 0 is pitch-bend sensitivity (semitones in the data-entry MSB, cents in the LSB) and
    /// updates the global Synth bend range, clamped to the page's `0..=48` semitone range. RPN 6
    /// is the MPE Configuration Message: its data-entry MSB is the member-channel count, accepted
    /// on the lower master (channel 1) or upper master (channel 16). Other RPNs are reported and
    /// ignored.
    fn apply_rpn(&mut self, channel: u8, parameter: u16, value: u16) {
        let channel = usize::from(channel.min(15));
        match parameter {
            RPN_PITCH_BEND_SENSITIVITY => {
                let semitones = f64::from(value >> 7);
                let cents = f64::from(value & 0x7F) / 100.0;
                let range = (semitones + cents).clamp(0.0, 48.0);
                self.synth.pitch_bend_range = range;
                self.set_synth_pitch_bend(self.synth.pitch_bend);
                self.midi_notice = Some(format!(
                    "RPN bend range: {semitones:.0} st + {cents:.0} cents; the Synth range is {range:.2} st."
                ));
            }
            RPN_MPE_CONFIGURATION => {
                let members = (value >> 7).min(15) as u8;
                let lower = channel == 0;
                let upper = channel == 15;
                if !lower && !upper {
                    self.midi_notice = Some(format!(
                        "MPE configuration ignored on channel {}: use the lower master (1) or upper master (16).",
                        channel + 1
                    ));
                    return;
                }
                if lower {
                    let limit = if self.mpe_upper_members > 0 {
                        14_u8.saturating_sub(self.mpe_upper_members)
                    } else {
                        15
                    };
                    self.mpe_lower_members = members.min(limit);
                } else {
                    let limit = if self.mpe_lower_members > 0 {
                        14_u8.saturating_sub(self.mpe_lower_members)
                    } else {
                        14
                    };
                    self.mpe_upper_members = members.min(limit);
                }
                self.midi_notice = Some(format!(
                    "MPE zones: lower {} member(s), upper {} member(s).",
                    self.mpe_lower_members, self.mpe_upper_members
                ));
            }
            _ => {
                self.midi_notice = Some(format!(
                    "RPN {parameter}: value {value} is not applied by the Synth page."
                ));
            }
        }
    }

    fn apply_channel_expression(&mut self, channel: usize) {
        let Some(note) = self.midi_channel_notes.get(channel).copied().flatten() else {
            return;
        };
        let Some(voice) = self.synth_voice_for_note(note) else {
            return;
        };
        let Some(layout) = self.synth.layout.clone() else {
            return;
        };
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        let frame = self.note_frame();
        let bend = self.midi_channel_bend.get(channel).copied().unwrap_or(0.0);
        let pressure = self.midi_channel_pressure.get(channel).copied().unwrap_or(0.0);
        let mod_wheel = self.midi_channel_mod_wheel.get(channel).copied().unwrap_or(0.0);
        let timbre = self.midi_channel_timbre.get(channel).copied().unwrap_or(0.0);
        for event in layout
            .pitch_bend(voice, bend * self.synth.pitch_bend_range, frame)
            .as_slice()
        {
            let _ = handle.send_event(*event);
        }
        for event in layout.pitch_wheel(voice, bend, frame).as_slice() {
            let _ = handle.send_event(*event);
        }
        for event in layout.aftertouch(voice, pressure, frame).as_slice() {
            let _ = handle.send_event(*event);
        }
        for event in layout.mod_wheel(voice, mod_wheel, frame).as_slice() {
            let _ = handle.send_event(*event);
        }
        for event in layout.timbre(voice, timbre, frame).as_slice() {
            let _ = handle.send_event(*event);
        }
    }

    fn send_aftertouch_to_note(&mut self, note: u8, pressure: f64) {
        let Some(voice) = self.synth_voice_for_note(note) else {
            return;
        };
        let Some(layout) = self.synth.layout.clone() else {
            return;
        };
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        let frame = self.note_frame();
        for event in layout.aftertouch(voice, pressure, frame).as_slice() {
            let _ = handle.send_event(*event);
        }
    }

    fn synth_voice_for_note(&self, note: u8) -> Option<usize> {
        let layout = self.synth.layout.as_ref()?;
        (0..layout.voice_count()).find(|voice| {
            self.synth
                .allocator
                .voice_state(*voice)
                .and_then(|state| state.note)
                == Some(note)
        })
    }

    /// Replace the listed MIDI input ports.
    ///
    /// Selected names are kept when a device disappears: the worker's hot-plug reconciliation
    /// reopens it by name when it returns, so a refresh must not clear the user's choice.
    pub fn set_midi_devices(&mut self, devices: Vec<String>) {
        self.midi_devices = devices;
    }

    /// Record the worker's MIDI connection answer.
    pub fn set_midi_status(&mut self, connected: Vec<String>, error: Option<String>) {
        let was_connected = !self.midi_connected.is_empty();
        self.midi_connected = connected;
        if let Some(error) = error {
            self.midi_notice = Some(error);
        } else if !self.midi_connected.is_empty() {
            self.midi_notice = Some(format!("MIDI inputs: {}.", self.midi_connected.join(", ")));
        } else if was_connected {
            self.midi_notice = Some("MIDI inputs closed.".to_owned());
        }
    }

    /// Apply a normalized MIDI controller value to one of the page's modulation targets.
    ///
    /// The range and scale come from the same descriptor the control's knob uses, so a CC maps
    /// to the same span the mouse would. `AmpGain` is the one target without a numeric
    /// descriptor; it spans the velocity-track amount, `-1..=1`.
    fn set_midi_target_value(&mut self, target: ModulationTarget, normalized: f64) {
        use ModulationTarget as T;
        let n = if normalized.is_finite() {
            normalized.clamp(0.0, 1.0)
        } else {
            0.0
        };
        match target {
            T::AmpGain => self.synth.velocity_track = -1.0 + 2.0 * n,
            T::Cutoff => self.filter_cutoff_hz = midi_scaled(Filter::PARAMETERS, CUTOFF, n),
            T::AmpAttack => {
                self.synth.envelope.attack_ms = midi_scaled(Envelope::PARAMETERS, ATTACK, n);
            }
            T::AmpDecay => {
                self.synth.envelope.decay_ms = midi_scaled(Envelope::PARAMETERS, DECAY, n);
            }
            T::AmpSustain => {
                self.synth.envelope.sustain_percent = midi_scaled(Envelope::PARAMETERS, SUSTAIN, n);
            }
            T::AmpRelease => {
                self.synth.envelope.release_ms = midi_scaled(Envelope::PARAMETERS, RELEASE, n);
            }
            T::AmpDelay => {
                self.synth.envelope.delay_ms = midi_scaled(Envelope::PARAMETERS, DELAY, n);
            }
            T::AmpHold => {
                self.synth.envelope.hold_ms = midi_scaled(Envelope::PARAMETERS, HOLD, n);
            }
            T::AmpCurve => {
                self.synth.envelope.curve_percent = midi_scaled(Envelope::PARAMETERS, CURVE, n);
            }
            T::FilterAttack => {
                self.synth.filter_envelope.attack_ms = midi_scaled(Envelope::PARAMETERS, ATTACK, n);
            }
            T::FilterDecay => {
                self.synth.filter_envelope.decay_ms = midi_scaled(Envelope::PARAMETERS, DECAY, n);
            }
            T::FilterSustain => {
                self.synth.filter_envelope.sustain_percent = midi_scaled(Envelope::PARAMETERS, SUSTAIN, n);
            }
            T::FilterRelease => {
                self.synth.filter_envelope.release_ms = midi_scaled(Envelope::PARAMETERS, RELEASE, n);
            }
            T::FilterDelay => {
                self.synth.filter_envelope.delay_ms = midi_scaled(Envelope::PARAMETERS, DELAY, n);
            }
            T::FilterHold => {
                self.synth.filter_envelope.hold_ms = midi_scaled(Envelope::PARAMETERS, HOLD, n);
            }
            T::FilterCurve => {
                self.synth.filter_envelope.curve_percent = midi_scaled(Envelope::PARAMETERS, CURVE, n);
            }
            T::ModAttack => {
                self.synth.mod_envelope.attack_ms = midi_scaled(Envelope::PARAMETERS, ATTACK, n);
            }
            T::ModDecay => {
                self.synth.mod_envelope.decay_ms = midi_scaled(Envelope::PARAMETERS, DECAY, n);
            }
            T::ModSustain => {
                self.synth.mod_envelope.sustain_percent = midi_scaled(Envelope::PARAMETERS, SUSTAIN, n);
            }
            T::ModRelease => {
                self.synth.mod_envelope.release_ms = midi_scaled(Envelope::PARAMETERS, RELEASE, n);
            }
            T::ModDelay => {
                self.synth.mod_envelope.delay_ms = midi_scaled(Envelope::PARAMETERS, DELAY, n);
            }
            T::ModHold => {
                self.synth.mod_envelope.hold_ms = midi_scaled(Envelope::PARAMETERS, HOLD, n);
            }
            T::ModCurve => {
                self.synth.mod_envelope.curve_percent = midi_scaled(Envelope::PARAMETERS, CURVE, n);
            }
            T::Osc1Transpose => {
                self.synth.osc.a_transpose = midi_scaled(OSC_PARAMETERS, OSC_TRANSPOSE, n);
            }
            T::Osc1Tune => {
                self.synth.osc.a_tune = midi_scaled(OSC_PARAMETERS, OSC_TUNE, n);
            }
            T::Osc2Transpose => {
                self.synth.osc.b_transpose = midi_scaled(OSC_PARAMETERS, OSC_B_TRANSPOSE, n);
            }
            T::Osc2Tune => {
                self.synth.osc.b_tune = midi_scaled(OSC_PARAMETERS, OSC_B_TUNE, n);
            }
            T::OscFeedbackTranspose => {
                self.synth.osc.feedback_transpose = midi_scaled(OSC_PARAMETERS, OSC_FEEDBACK_TRANSPOSE, n);
            }
            T::OscFeedbackTune => {
                self.synth.osc.feedback_tune = midi_scaled(OSC_PARAMETERS, OSC_FEEDBACK_TUNE, n);
            }
            T::Osc1Level => {
                self.synth.osc.level = midi_scaled(OSC_PARAMETERS, OSC_LEVEL, n);
            }
            T::Osc2Level => {
                self.synth.osc.b_level = midi_scaled(OSC_PARAMETERS, OSC_B_LEVEL, n);
            }
            T::SubLevel => {
                self.synth.osc.sub_level = midi_scaled(OSC_PARAMETERS, OSC_SUB_LEVEL, n);
            }
            T::NoiseLevel => {
                self.synth.osc.noise_level = midi_scaled(OSC_PARAMETERS, OSC_NOISE_LEVEL, n);
            }
            T::CrossModulation => {
                self.synth.osc.fm_amount = midi_scaled(OSC_PARAMETERS, OSC_FM_AMOUNT, n);
            }
            T::OscFeedbackAmount => {
                self.synth.osc.feedback = midi_scaled(OSC_PARAMETERS, OSC_FEEDBACK, n);
            }
            T::Saturation => {
                self.synth.osc.saturation = midi_scaled(OSC_PARAMETERS, OSC_SATURATION, n);
            }
            T::PulseWidth => {
                self.synth.osc.pulse_width = midi_scaled(OSC_PARAMETERS, OSC_PULSE_WIDTH, n);
            }
            T::SubShuffle => {
                self.synth.osc.sub_shuffle = midi_scaled(OSC_PARAMETERS, OSC_SUB_SHUFFLE, n);
            }
            T::Osc1UnisonDetune => {
                self.synth.osc.detune = midi_scaled(OSC_PARAMETERS, OSC_DETUNE, n);
            }
            T::Osc2UnisonDetune => {
                self.synth.osc.b_detune = midi_scaled(OSC_PARAMETERS, OSC_B_DETUNE, n);
            }
            T::Resonance => self.filter_q = midi_scaled(Filter::PARAMETERS, Q, n),
            T::FilterBlend => {
                self.filter_blend = midi_scaled(Filter::PARAMETERS, FILTER_BLEND, n);
            }
            T::FilterDrive => {
                self.filter_drive = midi_scaled(Filter::PARAMETERS, FILTER_DRIVE, n);
            }
            T::Keytrack => {
                self.filter_keytrack = midi_scaled(Filter::PARAMETERS, FILTER_KEYTRACK, n);
            }
            T::FilterEnvDepth => {
                self.filter_env_depth = midi_scaled(Filter::PARAMETERS, FILTER_ENV_DEPTH, n);
            }
            T::PolyLfoFrequency => {
                self.synth.lfos[2].rate_hz = midi_scaled(LFO_PARAMETERS, LFO_RATE, n);
            }
            T::PolyLfoAmplitude => {
                self.synth.lfos[2].depth_percent = midi_scaled(LFO_PARAMETERS, LFO_DEPTH, n);
            }
            T::MonoLfo1Frequency => {
                self.synth.lfos[0].rate_hz = midi_scaled(LFO_PARAMETERS, LFO_RATE, n);
            }
            T::MonoLfo2Frequency => {
                self.synth.lfos[1].rate_hz = midi_scaled(LFO_PARAMETERS, LFO_RATE, n);
            }
            T::MonoLfo1Amplitude => {
                self.synth.lfos[0].depth_percent = midi_scaled(LFO_PARAMETERS, LFO_DEPTH, n);
            }
            T::MonoLfo2Amplitude => {
                self.synth.lfos[1].depth_percent = midi_scaled(LFO_PARAMETERS, LFO_DEPTH, n);
            }
            T::MasterGain => {
                self.master_gain_db = midi_scaled(Mixer::PARAMETERS, MASTER_GAIN_DB, n);
            }
            T::DistortionDrive => {
                self.synth.effects.distortion_drive = midi_scaled(DISTORTION_PARAMETERS, DISTORTION_DRIVE, n);
            }
            T::DistortionMix => {
                self.synth.effects.distortion_mix = midi_scaled(DISTORTION_PARAMETERS, DISTORTION_MIX, n);
            }
            T::DelayTime => {
                self.synth.effects.delay_time_ms = midi_scaled(DELAY_PARAMETERS, DELAY_TIME_MS, n);
            }
            T::DelayFeedback => {
                self.synth.effects.delay_feedback = midi_scaled(DELAY_PARAMETERS, DELAY_FEEDBACK, n);
            }
            T::DelayMix => {
                self.synth.effects.delay_mix = midi_scaled(DELAY_PARAMETERS, DELAY_MIX, n);
            }
            T::ReverbDamping => {
                self.synth.effects.reverb_damping = midi_scaled(REVERB_PARAMETERS, REVERB_DAMPING, n);
            }
            T::ReverbFeedback => {
                self.synth.effects.reverb_feedback = midi_scaled(REVERB_PARAMETERS, REVERB_FEEDBACK, n);
            }
            T::ReverbMix => {
                self.synth.effects.reverb_mix = midi_scaled(REVERB_PARAMETERS, REVERB_MIX, n);
            }
            T::FormantX => {
                self.synth.effects.formant_x = midi_scaled(FORMANT_PARAMETERS, FORMANT_X, n);
            }
            T::FormantY => {
                self.synth.effects.formant_y = midi_scaled(FORMANT_PARAMETERS, FORMANT_Y, n);
            }
            T::StutterRate => {
                self.synth.effects.stutter_rate = midi_scaled(STUTTER_PARAMETERS, STUTTER_RATE, n);
            }
            T::StutterResampleRate => {
                self.synth.effects.stutter_resample_rate =
                    midi_scaled(STUTTER_PARAMETERS, STUTTER_RESAMPLE_RATE, n);
            }
            T::StutterSoftness => {
                self.synth.effects.stutter_softness = midi_scaled(STUTTER_PARAMETERS, STUTTER_SOFTNESS, n);
            }
        }
    }

    /// Feed raw MIDI bytes into the parser and route every completed message.
    ///
    /// Returns how many complete messages were routed. The byte stream comes either from the
    /// open OS MIDI input or from the page's hexadecimal field.
    pub fn handle_midi_bytes(&mut self, bytes: &[u8]) -> usize {
        let mut messages = 0_usize;
        for byte in bytes {
            if let Some(message) = self.midi_parser.push(*byte) {
                self.synth_midi_message(message);
                messages += 1;
            }
        }
        self.midi_messages = self.midi_messages.saturating_add(messages as u64);
        messages
    }

    /// Parse the page's hexadecimal MIDI bytes and route every complete message.
    ///
    /// Returns the number of bytes fed to the parser, or `None` when the text is not a list of
    /// byte pairs or no bytes remain.
    pub fn inject_midi_hex(&mut self) -> Option<usize> {
        let bytes = match parse_midi_hex(&self.midi_hex) {
            Ok(bytes) if !bytes.is_empty() => bytes,
            Ok(_) => {
                self.midi_notice = Some("Enter hexadecimal MIDI bytes, for example 90 3C 7F.".to_owned());
                return None;
            }
            Err(error) => {
                self.midi_notice = Some(error);
                return None;
            }
        };
        let messages = self.handle_midi_bytes(&bytes);
        self.midi_notice = Some(format!("MIDI: {} byte(s), {messages} message(s).", bytes.len()));
        Some(bytes.len())
    }

    /// Release a note on the Synth graph's allocator.
    pub fn synth_note_off(&mut self, note: u8) {
        let note = note.min(127);
        self.synth.pressed[note as usize] = false;
        if self.synth.arp.enabled {
            if self.synth_active()
                && let (Some(handle), Some(layout)) = (self.handle.as_ref(), self.synth.layout.as_ref())
                && let Some(arp) = layout.arpeggiator()
            {
                let _ = handle.send_event(ScheduledEvent::new(
                    arp,
                    ARP_NOTE_OFF,
                    self.note_frame(),
                    f64::from(note),
                ));
            }
            return;
        }
        let Some(release) = self.synth.allocator.note_off(note) else {
            return;
        };
        if !self.synth_active() {
            return;
        }
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        let Some(layout) = self.synth.layout.as_ref() else {
            return;
        };
        let frame = self.note_frame();
        for event in layout.note_off(release, frame).as_slice() {
            let _ = handle.send_event(*event);
        }
    }

    /// Set the Synth graph's sustain pedal.
    ///
    /// Lifting the pedal releases every note that was held only by sustain and sends those
    /// voices their explicit gate-offs, matching the allocator's deferred-release rule.
    pub fn set_synth_sustain(&mut self, on: bool) {
        if self.synth.sustain == on {
            return;
        }
        self.synth.sustain = on;
        let count = self.synth.allocator.voice_count();
        let mut sustained = [false; MAX_VOICES];
        for (index, flag) in sustained.iter_mut().enumerate().take(count) {
            *flag = self
                .synth
                .allocator
                .voice_state(index)
                .is_some_and(|state| state.phase == VoicePhase::Held && state.sustained);
        }
        let released = self.synth.allocator.set_sustain(on);
        if on || released == 0 || !self.synth_active() {
            return;
        }
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        let Some(layout) = self.synth.layout.as_ref() else {
            return;
        };
        let frame = self.note_frame();
        for (voice, was_sustained) in sustained.iter().enumerate().take(count) {
            if *was_sustained {
                for event in layout.gate_off(voice, frame).as_slice() {
                    let _ = handle.send_event(*event);
                }
            }
        }
    }

    /// Change the Synth graph's allocation mode, releasing any sounding note first.
    pub fn set_synth_mode(&mut self, mode: VoiceMode) {
        if self.synth.mode == mode {
            return;
        }
        self.synth_all_off();
        self.synth.mode = mode;
        self.synth.allocator.set_mode(mode);
        self.send_arp_parameter(ARP_MODE, mode.code());
    }

    fn send_arp_parameter(&self, parameter: ParameterId, value: f64) {
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        let Some(arp) = self.synth.layout.as_ref().and_then(VoiceAtlas::arpeggiator) else {
            return;
        };
        let _ = handle.set_parameter(arp, parameter, value);
    }

    /// Change the active polyphony, releasing sounding notes first.
    ///
    /// The prepared graph keeps its capacity; only the allocator's active limit moves. The
    /// selected analysis voice is clamped to the new limit.
    pub fn set_synth_polyphony(&mut self, value: f64) {
        if !value.is_finite() {
            return;
        }
        let count = value.round().clamp(1.0, SYNTH_VOICES as f64) as usize;
        if count == self.synth.allocator.polyphony() {
            self.synth.polyphony = count as f64;
            return;
        }
        self.synth_all_off();
        self.synth.allocator.set_polyphony(count);
        self.synth.polyphony = count as f64;
        self.send_arp_parameter(ARP_POLYPHONY, count as f64);
        if self.synth.selected_voice >= count {
            self.synth.select_voice(count - 1);
        }
    }

    fn portamento_time(&self, assignment: &VoiceAssignment) -> f64 {
        let kind = PortamentoType::from_code(self.synth.portamento_type).unwrap_or_default();
        let glide = assignment.retrigger || self.synth.mode == VoiceMode::Legato;
        kind.time_ms(self.synth.osc.portamento_ms, glide)
    }

    fn lfo_effective_rate(&self, lfo: &LfoControls) -> f64 {
        let sync = TempoSync::from_code(lfo.sync).unwrap_or(TempoSync::Seconds);
        let rate = if sync.is_synced() {
            synced_hz(
                self.synth.tempo_bpm,
                lfo.tempo.round().clamp(0.0, 11.0) as usize,
                sync,
            )
        } else {
            lfo.rate_hz
        };
        if rate.is_finite() {
            rate.clamp(0.01, 20.0)
        } else {
            0.0
        }
    }

    fn step_effective_timing(&self) -> (f64, f64) {
        let sync = TempoSync::from_code(self.synth.step.sync).unwrap_or(TempoSync::Seconds);
        step_timing(
            self.synth.tempo_bpm,
            sync,
            self.synth.step.tempo.round().clamp(0.0, 11.0) as usize,
            self.synth.step.free_hz.clamp(0.5, 20.0),
        )
    }

    fn step_effective_hz(&self) -> f64 {
        let (bpm, steps) = self.step_effective_timing();
        if bpm > 0.0 && steps > 0.0 {
            bpm / 60.0 * steps
        } else {
            0.0
        }
    }

    fn arp_effective_hz(&self) -> f64 {
        let sync = TempoSync::from_code(self.synth.arp.sync).unwrap_or(TempoSync::Seconds);
        let rate = if sync.is_synced() {
            synced_hz(
                self.synth.tempo_bpm,
                self.synth.arp.tempo.round().clamp(0.0, 11.0) as usize,
                sync,
            )
        } else {
            self.synth.arp.free_hz.clamp(0.5, 20.0)
        };
        if rate.is_finite() && rate > 0.0 { rate } else { 0.0 }
    }

    #[cfg(test)]
    fn arp_step_frames(&self, sample_rate: f64) -> f64 {
        let rate = self.arp_effective_hz();
        if sample_rate > 0.0 && rate > 0.0 {
            sample_rate / rate
        } else {
            0.0
        }
    }

    fn delay_effective_ms(&self) -> f64 {
        let controls = &self.synth.effects;
        let sync = TempoSync::from_code(controls.delay_sync).unwrap_or(TempoSync::Seconds);
        let time = if sync.is_synced() {
            synced_ms(
                self.synth.tempo_bpm,
                controls.delay_tempo.round().clamp(0.0, 11.0) as usize,
                sync,
            )
        } else {
            controls.delay_time_ms
        };
        if time.is_finite() {
            time.clamp(1.0, 2_000.0)
        } else {
            1.0
        }
    }

    fn stutter_effective_hz(&self) -> f64 {
        let controls = &self.synth.effects;
        let sync = TempoSync::from_code(controls.stutter_sync).unwrap_or(TempoSync::Seconds);
        let rate = if sync.is_synced() {
            synced_hz(
                self.synth.tempo_bpm,
                controls.stutter_tempo.round().clamp(0.0, 11.0) as usize,
                sync,
            )
        } else {
            controls.stutter_rate
        };
        if rate.is_finite() {
            rate.clamp(1.0, 32.0)
        } else {
            1.0
        }
    }

    fn stutter_resample_effective_hz(&self) -> f64 {
        let controls = &self.synth.effects;
        let sync = TempoSync::from_code(controls.stutter_resample_sync).unwrap_or(TempoSync::Seconds);
        let rate = if sync.is_synced() {
            synced_hz(
                self.synth.tempo_bpm,
                controls.stutter_resample_tempo.round().clamp(0.0, 11.0) as usize,
                sync,
            )
        } else {
            controls.stutter_resample_rate
        };
        if rate.is_finite() {
            rate.clamp(0.25, 8.0)
        } else {
            0.25
        }
    }

    fn trigger_shared_retriggers(&self, handle: &OutputHandle, layout: &VoiceAtlas, frame: u64) {
        let sample_rate = f64::from(handle.info().sample_rate);
        for index in 0..SYNTH_SHARED_LFOS.min(layout.shared_lfo_count()) {
            let Some(key) = layout.shared_lfos().get(index).copied() else {
                continue;
            };
            let Some(lfo) = self.synth.lfos.get(index) else {
                continue;
            };
            let reset_frame = match lfo.retrigger.round() as i32 {
                1 => Some(frame),
                2 => Some(next_grid_frame(frame, sample_rate, self.lfo_effective_rate(lfo))),
                _ => None,
            };
            if let Some(reset_frame) = reset_frame {
                let _ = handle.send_event(ScheduledEvent::new(key, LFO_RESET, reset_frame, 1.0));
            }
        }
        if let Some(step) = layout.step_sequencer() {
            let reset_frame = match self.synth.step.retrigger.round() as i32 {
                1 => Some(frame),
                2 => Some(next_grid_frame(frame, sample_rate, self.step_effective_hz())),
                _ => None,
            };
            if let Some(reset_frame) = reset_frame {
                let _ = handle.send_event(ScheduledEvent::new(step, STEP_RESET, reset_frame, 1.0));
            }
        }
    }

    /// Turn the arpeggiator on or off.
    ///
    /// The keyboard hands its held notes to the arpeggiator while it is on. Toggling releases
    /// every sounding Synth note first, so a note cannot be orphaned between the two modes.
    pub fn set_synth_arp(&mut self, enabled: bool) {
        if self.synth.arp.enabled == enabled {
            return;
        }
        self.synth_all_off();
        self.synth.arp.enabled = enabled;
        self.send_arp_parameter(ARP_ENABLED, if enabled { 1.0 } else { 0.0 });
    }

    /// Refresh the page's readback of the audio-rate arpeggiator.
    ///
    /// The note clock is inside the prepared graph; the page only mirrors the latest
    /// arpeggiated note for its readout. A stalled page cannot move a step.
    pub fn advance_patterns(&mut self) {
        if self.synth.arp.enabled
            && let Some(note) = self.synth.arp_readback.as_ref().and_then(ArpReadback::note)
        {
            self.synth.last_note = Some(note);
        }
    }

    /// Release every Synth voice immediately and forget its notes.
    pub fn synth_all_off(&mut self) {
        if self.synth_active() {
            let frame = self.note_frame();
            if let (Some(handle), Some(layout)) = (self.handle.as_ref(), self.synth.layout.as_ref()) {
                for voice in 0..layout.voice_count() {
                    for event in layout.gate_off(voice, frame).as_slice() {
                        let _ = handle.send_event(*event);
                    }
                }
                if let Some(arp) = layout.arpeggiator() {
                    let _ = handle.send_event(ScheduledEvent::new(arp, ARP_ALL_OFF, frame, 1.0));
                }
            }
        }
        self.synth.allocator.reset();
        self.synth.pressed.fill(false);
        self.synth.sustain = false;
        self.synth.last_note = None;
        self.midi_channel_notes = [None; 16];
    }

    /// Rebuild and install the Synth plan for a new route list.
    ///
    /// The route list is validated and prepared before the page state changes. When the Synth
    /// graph is the running graph the new plan is installed at the next block boundary with a
    /// fresh cut; otherwise the layout is updated for the next Synth start. Depths inside a row
    /// stay live parameters; this method is for a changed source/target set.
    ///
    /// # Errors
    ///
    /// Returns a route or graph refusal as a message and leaves the current routes in place.
    pub fn apply_synth_routes(&mut self, routes: Vec<SynthRoute>) -> Result<(), String> {
        let engine_routes = routes
            .iter()
            .map(SynthRoute::engine_route)
            .collect::<Result<Vec<_>, _>>()?;
        let sample_rate = self
            .handle
            .as_ref()
            .map_or(self.sample_rate, |handle| handle.info().sample_rate);
        let graph = synth_graph_with_routes(sample_rate, &engine_routes)?;
        let summary = GraphSummary::of_plan(&graph.plan);
        let layout = graph.atlas.clone();
        let modulation = graph.modulation.clone();
        let voice_trace = graph.voice_trace.clone();
        let step_position = graph.step_position.clone();
        let installing = self.active_graph == Some(ActiveGraph::Synth) && self.handle.is_some();
        if installing {
            let Some(handle) = self.handle.clone() else {
                return Err("there is no open output to receive the synth graph".to_owned());
            };
            match handle.install_plan(graph.plan, InstallOptions::cut_fresh()) {
                Ok(()) => {
                    self.active_graph = Some(ActiveGraph::Synth);
                    self.graph = summary;
                    self.reset_synth_runtime();
                }
                Err((plan, error)) => {
                    drop(plan);
                    return Err(error.to_string());
                }
            }
        } else {
            drop(graph.plan);
        }
        self.synth.routes = routes;
        self.synth.layout = Some(layout);
        self.synth.modulation = modulation;
        self.synth.voice_trace = voice_trace;
        self.synth.step_position = step_position;
        self.synth_error = None;
        self.push_parameters();
        Ok(())
    }

    /// Capture the Synth controls as a versioned patch document.
    #[must_use]
    pub fn synth_patch(&self) -> SynthPatch {
        SynthPatch {
            version: PATCH_VERSION,
            name: self.patch_name.trim().to_owned(),
            author: self.patch_author.clone(),
            license: self.patch_license.clone(),
            folder: self.patch_folder.clone(),
            voice_mode: self.synth.mode.code(),
            osc: self.synth.osc,
            envelope: self.synth.envelope,
            filter_envelope: self.synth.filter_envelope,
            mod_envelope: self.synth.mod_envelope,
            lfos: self.synth.lfos,
            routes: self.synth.routes.clone(),
            matrix_depths: default_legacy_depths(),
            effects: self.synth.effects,
            tempo_bpm: self.synth.tempo_bpm,
            step: self.synth.step,
            arp: self.synth.arp,
            polyphony: self.synth.polyphony,
            velocity_track: self.synth.velocity_track,
            portamento_type: self.synth.portamento_type,
            master_gain_db: self.master_gain_db,
            dc_enabled: self.dc_enabled,
            filter_type: self.filter_type,
            filter_form: self.filter_form,
            filter_cutoff_hz: self.filter_cutoff_hz,
            filter_q: self.filter_q,
            filter_drive: self.filter_drive,
            filter_keytrack: self.filter_keytrack,
            filter_blend: self.filter_blend,
            filter_shelf_gain: self.filter_shelf_gain,
            filter_env_depth: self.filter_env_depth,
            pitch_bend_range: self.synth.pitch_bend_range,
        }
    }

    /// Apply a patch to the page's controls and live targets.
    ///
    /// A version-2 patch is migrated first. A changed route set is prepared before the rest of
    /// the patch is applied, so a route refusal leaves the current patch untouched. A depth-only
    /// route change stays on the live parameter rail.
    ///
    /// # Errors
    ///
    /// Returns a route or graph refusal, or the newer-version sentence, as a message.
    pub fn apply_synth_patch(&mut self, patch: &SynthPatch) -> Result<(), String> {
        if patch.version > PATCH_VERSION {
            return Err(format!(
                "this patch is version {}; this build reads up to version {}",
                patch.version, PATCH_VERSION
            ));
        }
        let mut patch = patch.clone();
        patch.upgrade();
        let _ = patch.engine_routes()?;
        if !same_route_shape(&self.synth.routes, &patch.routes) {
            self.apply_synth_routes(patch.routes.clone())?;
        } else {
            if patch.routes.iter().any(|route| !route.depth.is_finite()) {
                return Err("a modulation route has a non-finite depth".to_owned());
            }
            self.synth.routes = patch.routes.clone();
        }
        if self.synth.arp.enabled != patch.arp.enabled {
            self.set_synth_arp(patch.arp.enabled);
        }
        self.set_synth_polyphony(patch.polyphony);
        self.set_synth_mode(VoiceMode::from_code(patch.voice_mode).unwrap_or(VoiceMode::Poly));
        self.synth.osc = patch.osc;
        self.synth.envelope = patch.envelope;
        self.synth.filter_envelope = patch.filter_envelope;
        self.synth.mod_envelope = patch.mod_envelope;
        self.synth.lfos = patch.lfos;
        self.synth.effects = patch.effects;
        self.synth.tempo_bpm = patch.tempo_bpm;
        self.synth.step = patch.step;
        self.synth.arp = patch.arp;
        self.synth.velocity_track = patch.velocity_track;
        self.synth.portamento_type = patch.portamento_type;
        self.master_gain_db = patch.master_gain_db;
        self.dc_enabled = patch.dc_enabled;
        self.filter_type = patch.filter_type;
        self.filter_power_previous = if patch.filter_type > 0.0 {
            patch.filter_type
        } else {
            default_of(Filter::PARAMETERS, FILTER_TYPE)
        };
        self.filter_form = patch.filter_form;
        self.filter_cutoff_hz = patch.filter_cutoff_hz;
        self.filter_q = patch.filter_q;
        self.filter_drive = patch.filter_drive;
        self.filter_keytrack = patch.filter_keytrack;
        self.filter_blend = patch.filter_blend;
        self.filter_shelf_gain = patch.filter_shelf_gain;
        self.filter_env_depth = patch.filter_env_depth;
        self.synth.pitch_bend_range = patch.pitch_bend_range;
        self.patch_name = patch.name.clone();
        self.patch_author = patch.author.clone();
        self.patch_license = patch.license.clone();
        self.patch_folder = patch.folder.clone();
        self.push_parameters();
        Ok(())
    }

    /// Replace every control with the Init patch, including its name.
    ///
    /// The mini patch browser's Init shortcut uses this rather than a file load: it is the
    /// in-memory default the app starts from, so a saved patch named "Init" cannot shadow it.
    ///
    /// # Errors
    ///
    /// Returns the same route/version error an ordinary patch apply can return.
    pub fn load_init_patch(&mut self) -> Result<(), String> {
        self.apply_synth_patch(&SynthPatch::default())
    }

    /// Turn the filter module off or restore the response it had before.
    ///
    /// The engine's response code zero is the filter's bypass, so the power toggle uses that
    /// code and remembers the last non-zero response for the next power-on. Returns whether the
    /// response changed.
    pub fn toggle_filter_power(&mut self) -> bool {
        if self.filter_type != 0.0 {
            if self.filter_type > 0.0 {
                self.filter_power_previous = self.filter_type;
            }
            self.filter_type = 0.0;
        } else {
            self.filter_type = if self.filter_power_previous > 0.0 {
                self.filter_power_previous
            } else {
                default_of(Filter::PARAMETERS, FILTER_TYPE)
            };
        }
        true
    }

    /// Replace the browser's patch names with a catalogue that marks each bank.
    ///
    /// The derived name list keeps the existing patch-bar count and save/delete paths reading
    /// the same ordered set the browser shows.
    pub fn set_patch_entries(&mut self, entries: Vec<PatchEntry>) {
        self.patch_names = entries.iter().map(|entry| entry.name.clone()).collect();
        self.patch_entries = entries;
    }

    /// Sample the selected voice's envelope readback for the control-side trace.
    ///
    /// The page calls this once per frame. The trace is block-rate, bounded and read with
    /// atomics; a closed stream pushes zero so an old trace decays away.
    pub fn pump_synth_analysis(&mut self) {
        let voice = self.synth.selected_voice.min(SYNTH_VOICES.saturating_sub(1));
        let (amplitude, filter, modulation) = if self.synth_active() {
            self.synth
                .modulation
                .as_ref()
                .map_or((0.0, 0.0, 0.0), |readback| {
                    (
                        readback
                            .voice_value(voice, MODULATION_SOURCE_AMPLITUDE_ENVELOPE)
                            .unwrap_or(0.0),
                        readback
                            .voice_value(voice, MODULATION_SOURCE_FILTER_ENVELOPE)
                            .unwrap_or(0.0),
                        readback
                            .voice_value(voice, MODULATION_SOURCE_MODULATION_ENVELOPE)
                            .unwrap_or(0.0),
                    )
                })
        } else {
            (0.0, 0.0, 0.0)
        };
        self.synth.voice_envelopes.push(amplitude, filter, modulation);
        let lfo = if self.synth_active() {
            self.synth
                .modulation
                .as_ref()
                .and_then(|readback| readback.voice_value(voice, MODULATION_SOURCE_POLY_LFO))
                .unwrap_or(0.0)
        } else {
            0.0
        };
        self.synth.voice_lfo.push(lfo);
    }

    /// Send the current control values if a stream is running.
    pub fn push_parameters(&self) {
        match self.active_graph {
            Some(ActiveGraph::Signal) => {
                self.push_channel(SIGNAL_A_KEY, ENVELOPE_A_KEY, STRIP_A_KEY, &self.channel_a);
                self.push_channel(SIGNAL_B_KEY, ENVELOPE_B_KEY, STRIP_B_KEY, &self.channel_b);
                self.send_parameter(MIXER_KEY, MASTER_GAIN_DB, self.master_gain_db);
                self.send_parameter(DC_KEY, ENABLED, if self.dc_enabled { 1.0 } else { 0.0 });
                self.send_parameter(self.filter_key, FILTER_TYPE, self.filter_type);
                self.send_parameter(self.filter_key, CUTOFF, self.filter_cutoff_hz);
                self.send_parameter(self.filter_key, Q, self.filter_q);
                self.send_parameter(self.filter_key, FILTER_DRIVE, self.filter_drive);
                self.send_parameter(self.filter_key, FILTER_KEYTRACK, self.filter_keytrack);
                self.send_parameter(self.filter_key, FILTER_BLEND, self.filter_blend);
                self.send_parameter(self.filter_key, FILTER_SHELF_GAIN, self.filter_shelf_gain);
                self.send_parameter(self.filter_key, FILTER_ENV_DEPTH, self.filter_env_depth);
            }
            Some(ActiveGraph::Synth) => self.push_synth_parameters(),
            None => {}
        }
    }

    fn push_synth_parameters(&self) {
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        self.visit_synth_parameters(|node, parameter, value| {
            let _ = handle.set_parameter(node, parameter, value);
        });
    }

    /// Every Synth control as a target the engine can consume.
    ///
    /// The live stream pushes these through the output target table; an offline WAV render feeds
    /// the same list to the engine, so a saved render uses exactly the controls the page shows.
    pub(crate) fn synth_parameter_targets(&self) -> Vec<ParameterTarget> {
        let mut targets = Vec::new();
        self.visit_synth_parameters(|node, parameter, value| {
            targets.push(ParameterTarget::new(node, parameter, value));
        });
        targets
    }

    fn visit_synth_parameters(&self, mut emit: impl FnMut(NodeKey, ParameterId, f64)) {
        let Some(layout) = self.synth.layout.as_ref() else {
            return;
        };
        for voice in 0..layout.voice_count() {
            let Some(nodes) = layout.voice(voice) else {
                continue;
            };
            let oscillator = nodes.oscillator;
            emit(oscillator, OSC_WAVEFORM, self.synth.osc.waveform);
            emit(oscillator, OSC_UNISON, self.synth.osc.unison);
            emit(oscillator, OSC_DETUNE, self.synth.osc.detune);
            emit(oscillator, OSC_SPREAD, self.synth.osc.spread);
            emit(oscillator, OSC_SUB_LEVEL, self.synth.osc.sub_level);
            emit(oscillator, OSC_SUB_WAVEFORM, self.synth.osc.sub_waveform);
            emit(oscillator, OSC_SUB_SHUFFLE, self.synth.osc.sub_shuffle);
            emit(oscillator, OSC_SUB_OCTAVE, self.synth.osc.sub_octave);
            emit(oscillator, OSC_NOISE_LEVEL, self.synth.osc.noise_level);
            emit(oscillator, OSC_B_WAVEFORM, self.synth.osc.b_waveform);
            emit(oscillator, OSC_B_RATIO, self.synth.osc.b_ratio);
            emit(oscillator, OSC_B_LEVEL, self.synth.osc.b_level);
            emit(oscillator, OSC_B_UNISON, self.synth.osc.b_unison);
            emit(oscillator, OSC_B_DETUNE, self.synth.osc.b_detune);
            emit(oscillator, OSC_B_SPREAD, self.synth.osc.b_spread);
            emit(oscillator, OSC_TRANSPOSE, self.synth.osc.a_transpose);
            emit(oscillator, OSC_TUNE, self.synth.osc.a_tune);
            emit(
                oscillator,
                OSC_HARMONIZE,
                if self.synth.osc.a_harmonize { 1.0 } else { 0.0 },
            );
            emit(oscillator, OSC_LEVEL, self.synth.osc.level);
            emit(oscillator, OSC_B_TRANSPOSE, self.synth.osc.b_transpose);
            emit(oscillator, OSC_B_TUNE, self.synth.osc.b_tune);
            emit(
                oscillator,
                OSC_B_HARMONIZE,
                if self.synth.osc.b_harmonize { 1.0 } else { 0.0 },
            );
            emit(oscillator, OSC_FM_AMOUNT, self.synth.osc.fm_amount);
            emit(oscillator, OSC_SYNC, if self.synth.osc.sync { 1.0 } else { 0.0 });
            emit(oscillator, OSC_FEEDBACK, self.synth.osc.feedback);
            emit(
                oscillator,
                OSC_FEEDBACK_TRANSPOSE,
                self.synth.osc.feedback_transpose,
            );
            emit(oscillator, OSC_FEEDBACK_TUNE, self.synth.osc.feedback_tune);
            emit(oscillator, OSC_SATURATION, self.synth.osc.saturation);
            emit(oscillator, OSC_PULSE_WIDTH, self.synth.osc.pulse_width);
            emit(oscillator, OSC_PORTAMENTO_MS, self.synth.osc.portamento_ms);
            emit_envelope_controls(&mut emit, nodes.envelope, &self.synth.envelope);
            if let Some(filter_envelope) = nodes.filter_envelope {
                emit_envelope_controls(&mut emit, filter_envelope, &self.synth.filter_envelope);
            }
            if let Some(mod_envelope) = nodes.mod_envelope {
                emit_envelope_controls(&mut emit, mod_envelope, &self.synth.mod_envelope);
            }
            if let Some(filter) = nodes.filter {
                emit(filter, FILTER_TYPE, self.filter_type);
                emit(filter, FILTER_FORM, self.filter_form);
                emit(filter, CUTOFF, self.filter_cutoff_hz);
                emit(filter, Q, self.filter_q);
                emit(filter, FILTER_DRIVE, self.filter_drive);
                emit(filter, FILTER_KEYTRACK, self.filter_keytrack);
                emit(filter, FILTER_BLEND, self.filter_blend);
                emit(filter, FILTER_SHELF_GAIN, self.filter_shelf_gain);
                emit(filter, FILTER_ENV_DEPTH, self.filter_env_depth);
            }
            if let Some(matrix) = nodes.matrix {
                let mut row = 0_usize;
                for route in &self.synth.routes {
                    if route
                        .target_enum()
                        .is_some_and(|target| target.kind() == ModulationTargetKind::Voice)
                    {
                        emit(matrix, ParameterId::new(row as u16), route.depth);
                        row += 1;
                    }
                }
            }
        }
        if let Some(matrix) = layout.shared_matrix() {
            let mut row = 0_usize;
            for route in &self.synth.routes {
                if route
                    .target_enum()
                    .is_some_and(|target| target.kind() == ModulationTargetKind::Shared)
                {
                    emit(matrix, ParameterId::new(row as u16), route.depth);
                    row += 1;
                }
            }
        }
        if let Some(performance) = layout.shared_performance() {
            emit(performance, PERFORMANCE_MOD_WHEEL, self.synth.mod_wheel);
            emit(performance, PERFORMANCE_PITCH_WHEEL, self.synth.pitch_bend);
        }
        for (index, lfo_key) in layout.shared_lfos().iter().enumerate() {
            let Some(lfo) = self.synth.lfos.get(index) else {
                continue;
            };
            emit(*lfo_key, LFO_WAVEFORM, lfo.waveform);
            emit(*lfo_key, LFO_RATE, self.lfo_effective_rate(lfo));
            emit(*lfo_key, LFO_DEPTH, lfo.depth_percent);
            emit(*lfo_key, LFO_PHASE, lfo.phase_percent);
        }
        if let Some(poly_lfo_settings) = self.synth.lfos.get(SYNTH_SHARED_LFOS) {
            for voice in 0..layout.voice_count() {
                let Some(poly_lfo) = layout.voice(voice).and_then(|nodes| nodes.poly_lfo) else {
                    continue;
                };
                emit(poly_lfo, LFO_WAVEFORM, poly_lfo_settings.waveform);
                emit(poly_lfo, LFO_RATE, self.lfo_effective_rate(poly_lfo_settings));
                emit(poly_lfo, LFO_DEPTH, poly_lfo_settings.depth_percent);
                emit(poly_lfo, LFO_PHASE, poly_lfo_settings.phase_percent);
            }
        }
        emit(layout.mixer(), MASTER_GAIN_DB, self.master_gain_db);
        emit(layout.dc(), ENABLED, if self.dc_enabled { 1.0 } else { 0.0 });
        if let Some(step) = layout.step_sequencer() {
            let (bpm, steps_per_beat) = self.step_effective_timing();
            emit(step, PATTERN_BPM, bpm);
            emit(step, STEP_NUM_STEPS, self.synth.step.num_steps);
            emit(step, STEPS_PER_BEAT, steps_per_beat);
            emit(step, STEP_SMOOTHING_MS, self.synth.step.smoothing_ms);
            for (index, value) in self.synth.step.pattern.iter().enumerate() {
                emit(step, STEP_PARAMETERS[index], *value);
            }
        }
        if let Some(effects) = layout.effects() {
            let controls = &self.synth.effects;
            emit(
                effects.distortion,
                DISTORTION_ENABLED,
                if controls.distortion_enabled { 1.0 } else { 0.0 },
            );
            emit(effects.distortion, DISTORTION_TYPE, controls.distortion_type);
            emit(effects.distortion, DISTORTION_DRIVE, controls.distortion_drive);
            emit(effects.distortion, DISTORTION_MIX, controls.distortion_mix);
            emit(
                effects.delay,
                DELAY_ENABLED,
                if controls.delay_enabled { 1.0 } else { 0.0 },
            );
            emit(effects.delay, DELAY_TIME_MS, self.delay_effective_ms());
            emit(effects.delay, DELAY_FEEDBACK, controls.delay_feedback);
            emit(effects.delay, DELAY_MIX, controls.delay_mix);
            emit(
                effects.reverb,
                REVERB_ENABLED,
                if controls.reverb_enabled { 1.0 } else { 0.0 },
            );
            emit(effects.reverb, REVERB_DAMPING, controls.reverb_damping);
            emit(effects.reverb, REVERB_FEEDBACK, controls.reverb_feedback);
            emit(effects.reverb, REVERB_MIX, controls.reverb_mix);
            emit(
                effects.formant,
                FORMANT_ENABLED,
                if controls.formant_enabled { 1.0 } else { 0.0 },
            );
            emit(effects.formant, FORMANT_X, controls.formant_x);
            emit(effects.formant, FORMANT_Y, controls.formant_y);
            for band in 0..FORMANT_BAND_COUNT {
                emit(
                    effects.formant,
                    FORMANT_BAND_TUNE[band],
                    controls.formant_band_tune[band],
                );
                emit(
                    effects.formant,
                    FORMANT_BAND_RESONANCE[band],
                    controls.formant_band_resonance[band],
                );
                emit(
                    effects.formant,
                    FORMANT_BAND_LEVEL[band],
                    controls.formant_band_level[band],
                );
            }
            emit(
                effects.stutter,
                STUTTER_ENABLED,
                if controls.stutter_enabled { 1.0 } else { 0.0 },
            );
            emit(effects.stutter, STUTTER_RATE, self.stutter_effective_hz());
            emit(
                effects.stutter,
                STUTTER_RESAMPLE_RATE,
                self.stutter_resample_effective_hz(),
            );
            emit(effects.stutter, STUTTER_SOFTNESS, controls.stutter_softness);
        }
        if let Some(arp) = layout.arpeggiator() {
            emit(arp, ARP_ENABLED, if self.synth.arp.enabled { 1.0 } else { 0.0 });
            emit(arp, ARP_RATE_HZ, self.arp_effective_hz());
            emit(arp, ARP_PATTERN, self.synth.arp.pattern);
            emit(arp, ARP_OCTAVES, self.synth.arp.octaves);
            emit(arp, ARP_GATE_PERCENT, self.synth.arp.gate_percent);
            emit(arp, ARP_RETRIGGER, self.synth.arp.retrigger);
            emit(arp, ARP_MODE, self.synth.mode.code());
            emit(arp, ARP_POLYPHONY, self.synth.polyphony);
            emit(arp, ARP_VELOCITY_TRACK, self.synth.velocity_track);
            emit(arp, ARP_PORTAMENTO_TYPE, self.synth.portamento_type);
            emit(arp, ARP_PORTAMENTO_MS, self.synth.osc.portamento_ms);
            emit(arp, ARP_AFTERTOUCH, self.synth.aftertouch);
            emit(
                arp,
                ARP_PITCH_BEND,
                self.synth.pitch_bend * self.synth.pitch_bend_range,
            );
            emit(arp, ARP_PITCH_WHEEL, self.synth.pitch_bend);
            emit(arp, ARP_MOD_WHEEL, self.synth.mod_wheel);
            emit(arp, ARP_TIMBRE, self.synth.timbre);
            for (index, parameter) in ARP_LFO_RETRIGGER.iter().enumerate() {
                let value = self.synth.lfos.get(index).map_or(0.0, |lfo| lfo.retrigger);
                emit(arp, *parameter, value);
            }
            emit(arp, ARP_STEP_RETRIGGER, self.synth.step.retrigger);
        }
    }

    fn push_channel(&self, signal: NodeKey, envelope: NodeKey, strip: NodeKey, channel: &ChannelUi) {
        self.send_parameter(signal, FREQUENCY, channel.frequency);
        self.send_parameter(signal, WAVEFORM, channel.waveform);
        let gate = if self.signal_on { 1.0 } else { 0.0 };
        self.send_parameter(envelope, GATE, gate);
        self.send_parameter(envelope, ATTACK, channel.attack_ms);
        self.send_parameter(envelope, DECAY, channel.decay_ms);
        self.send_parameter(envelope, SUSTAIN, channel.sustain_percent);
        self.send_parameter(envelope, RELEASE, channel.release_ms);
        self.send_parameter(strip, GAIN_DB, channel.gain_db);
        self.send_parameter(strip, PAN, channel.pan_percent);
    }
}

fn emit_envelope_controls(
    emit: &mut impl FnMut(NodeKey, ParameterId, f64),
    node: NodeKey,
    controls: &EnvelopeControls,
) {
    emit(node, ATTACK, controls.attack_ms);
    emit(node, DECAY, controls.decay_ms);
    emit(node, SUSTAIN, controls.sustain_percent);
    emit(node, RELEASE, controls.release_ms);
    emit(node, DELAY, controls.delay_ms);
    emit(node, HOLD, controls.hold_ms);
    emit(node, CURVE, controls.curve_percent);
}

#[cfg(test)]
mod tests {
    use super::*;
    use vn_audio::{InputBlock, OutputBlock, ScheduledEvent, StateTransfer, Transition};

    #[test]
    fn the_opened_stream_starts_silent() {
        let mut engine = test_signal_engine(48_000).expect("the test graph");
        let mut output = [0.0; 2 * 64];
        engine
            .process(
                InputBlock::empty(64),
                OutputBlock::new(&mut output, 2, 64, 64),
                &[],
            )
            .expect("a prepared block");
        assert!(output.iter().all(|sample| sample.abs() < 1e-12));
    }

    #[test]
    fn the_signal_cannot_sound_without_an_open_stream() {
        let mut audio = AudioUi::default();
        audio.set_signal(true);
        assert!(!audio.signal_on);
    }

    #[test]
    fn the_test_graph_sounds_after_both_gates_open() {
        let mut engine = test_signal_engine(48_000).expect("the test graph");
        let mut output = [0.0; 2 * 64];
        let events = [
            ScheduledEvent::new(ENVELOPE_A_KEY, GATE, 0, 1.0),
            ScheduledEvent::new(ENVELOPE_B_KEY, GATE, 0, 1.0),
        ];
        let mut peak = 0.0_f64;
        for block in 0..200 {
            let events = if block == 0 { &events[..] } else { &[] };
            engine
                .process(
                    InputBlock::empty(64),
                    OutputBlock::new(&mut output, 2, 64, 64),
                    events,
                )
                .expect("a prepared block");
            peak = peak.max(output.iter().fold(0.0, |peak, sample| peak.max(sample.abs())));
        }
        assert!(peak > 1e-4, "the full graph stayed silent: peak {peak}");
    }

    #[test]
    fn the_graph_has_the_expected_nodes_and_stable_keys() {
        let engine = test_signal_engine(48_000).expect("the test graph");
        assert_eq!(engine.node_count(), 9);
        assert_eq!(engine.node_id(SIGNAL_A_KEY).map(NodeId::get), Some(0));
        assert_eq!(engine.node_id(ENVELOPE_A_KEY).map(NodeId::get), Some(2));
        assert_eq!(engine.node_id(STRIP_A_KEY).map(NodeId::get), Some(4));
        assert_eq!(engine.node_id(FILTER_KEY).map(NodeId::get), Some(8));
    }

    #[test]
    fn the_page_defaults_come_from_the_parameter_descriptors() {
        let audio = AudioUi::default();
        assert_eq!(
            audio.channel_a.frequency,
            default_of(Signal::PARAMETERS, FREQUENCY)
        );
        assert_eq!(
            audio.channel_a.gain_db,
            default_of(ChannelStrip::PARAMETERS, GAIN_DB)
        );
        assert_eq!(
            audio.channel_a.attack_ms,
            default_of(Envelope::PARAMETERS, ATTACK)
        );
        assert_eq!(
            audio.master_gain_db,
            default_of(Mixer::PARAMETERS, MASTER_GAIN_DB)
        );
        assert_eq!(audio.filter_cutoff_hz, default_of(Filter::PARAMETERS, CUTOFF));
        assert_eq!(audio.prepared_filter_form, audio.filter_form);
        assert_eq!(audio.filter_key, FILTER_KEY);
    }

    #[test]
    fn the_reference_graph_reports_nine_nodes_and_a_timing_summary() {
        let audio = AudioUi::default();
        assert_eq!(audio.graph.nodes.len(), 9);
        assert_eq!(audio.graph.latency_frames, 0);
        assert_eq!(audio.graph.tail, Tail::Unbounded);
        let filter = audio.graph.node(FILTER_KEY).expect("the filter node");
        assert_eq!(filter.key, FILTER_KEY);
        assert_eq!(filter.latency_frames, 0);
        assert_eq!(filter.tail, Tail::Unbounded);
    }

    #[test]
    fn the_prepared_graph_replaces_the_filter_and_reports_the_transition() {
        let mut audio = AudioUi::default();
        assert!(!audio.prepared_changed());
        audio.prepared_filter_form = if audio.filter_form == 0.0 { 1.0 } else { 0.0 };
        assert!(audio.prepared_changed());
        audio.transition = GraphTransition::CutRetain;
        assert_eq!(audio.prepared_preserved_nodes(), 8);
        audio.transition = GraphTransition::CutFresh;
        assert_eq!(audio.prepared_preserved_nodes(), 0);
        audio.transition = GraphTransition::Fade;
        assert_eq!(audio.prepared_preserved_nodes(), 0);
        assert!(audio.apply_prepared_graph().is_err());

        let replacement = test_signal_plan(
            48_000,
            FilterSettings {
                node: NodeKey::new(10),
                form: 1.0,
                ..FilterSettings::default()
            },
        )
        .expect("the replacement plan");
        assert_eq!(replacement.node_count(), 9);
        assert!(replacement.node_id(FILTER_KEY).is_none());
        assert_eq!(replacement.node_id(NodeKey::new(10)).map(NodeId::get), Some(8));
        let summary = GraphSummary::of_plan(&replacement);
        assert_eq!(summary.nodes.len(), 9);
        assert!(summary.node(NodeKey::new(10)).is_some());
    }

    fn sine(rate: u32, window: usize, bin: usize, amplitude: f64) -> Vec<f64> {
        let frequency = bin as f64 * f64::from(rate) / window as f64;
        (0..window)
            .map(|index| {
                amplitude * (std::f64::consts::TAU * frequency * index as f64 / f64::from(rate)).sin()
            })
            .collect()
    }

    #[test]
    fn the_spectrum_channel_selector_switches_between_left_and_right() {
        let mut audio = AudioUi::default();
        let mut left = SpectrumAnalyzer::new(48_000, 1_024).unwrap();
        let mut right = SpectrumAnalyzer::new(48_000, 1_024).unwrap();
        left.push(&sine(48_000, 1_024, 20, 0.5));
        right.push(&sine(48_000, 1_024, 40, 0.5));
        audio.analyzers = vec![left, right];
        assert_eq!(audio.spectrum_channels(), 2);

        audio.spectrum_channel = SpectrumChannel::Left;
        assert_eq!(audio.spectrum_peak().unwrap().bin, 20);
        audio.spectrum_channel = SpectrumChannel::Right;
        assert_eq!(audio.spectrum_peak().unwrap().bin, 40);
    }

    #[test]
    fn the_analysis_controls_start_at_a_known_window_and_no_smoothing() {
        let audio = AudioUi::default();
        assert_eq!(audio.spectrum_channel, SpectrumChannel::Left);
        assert_eq!(audio.spectrum_window_frames, DEFAULT_WINDOW_FRAMES);
        assert_eq!(audio.spectrum_smoothing_percent, 0);
        assert!(SPECTRUM_WINDOWS.contains(&audio.spectrum_window_frames));
        assert!(SPECTRUM_SMOOTHING.contains(&audio.spectrum_smoothing_percent));
    }

    #[test]
    fn the_synth_graph_has_two_shared_lfos_one_poly_lfo_and_the_default_routes() {
        let graph = synth_graph(48_000).expect("the synth graph");
        let routes = default_synth_routes();
        assert_eq!(graph.atlas.voice_count(), SYNTH_VOICES);
        assert_eq!(graph.atlas.shared_lfo_count(), SYNTH_SHARED_LFOS);
        assert_eq!(graph.atlas.shared_lfos().len(), SYNTH_SHARED_LFOS);
        let mixer = graph.atlas.mixer();
        for (index, key) in graph.atlas.shared_lfos().iter().enumerate() {
            assert_eq!(*key, NodeKey::new(mixer.get() + 2 + index as u64));
            assert!(graph.plan.node_id(*key).is_some());
        }
        for voice in 0..SYNTH_VOICES {
            let nodes = graph.atlas.voice(voice).expect("the voice");
            let matrix = nodes.matrix.expect("the voice matrix");
            for row in 0..MAX_MODULATION_ROWS {
                let expected = routes.get(row).map_or(0.0, |route| route.depth);
                assert_eq!(
                    graph.plan.parameter_value(matrix, ParameterId::new(row as u16)),
                    Some(expected),
                    "voice {voice} row {row}"
                );
            }
            assert!(nodes.filter.is_some());
            assert!(nodes.filter_envelope.is_some());
            assert!(nodes.mod_envelope.is_some());
            assert!(nodes.poly_lfo.is_some());
            assert!(nodes.envelope.get() > 0);
            assert_eq!(nodes.poly_lfo, Some(NodeKey::new(voice as u64 * 1_024 + 11)));
        }
        let effects = graph.atlas.effects().expect("the effects chain");
        for key in [
            effects.distortion,
            effects.delay,
            effects.reverb,
            effects.formant,
            effects.stutter,
        ] {
            assert!(graph.plan.node_id(key).is_some());
        }
        let readback = graph.modulation.as_ref().expect("the modulation readback");
        assert_eq!(readback.voice_count(), SYNTH_VOICES);
    }

    #[test]
    fn the_synth_allocator_tracks_keys_without_an_open_stream() {
        let mut audio = AudioUi::default();
        assert!(audio.synth.layout.is_some());
        audio.synth_note_on(60, 0.8);
        assert!(audio.synth.pressed[60]);
        assert_eq!(audio.synth.allocator.held_voices(), 1);
        assert_eq!(audio.synth.last_note, Some(60));
        audio.synth_note_on(64, 0.5);
        assert_eq!(audio.synth.allocator.active_voices(), 2);
        audio.synth_note_off(60);
        assert!(!audio.synth.pressed[60]);
        assert_eq!(audio.synth.allocator.held_voices(), 1);
        assert_eq!(audio.synth.allocator.released_voices(), 1);
        audio.set_synth_sustain(true);
        audio.synth_note_off(64);
        assert_eq!(
            audio.synth.allocator.held_voices(),
            1,
            "the pedal defers the release"
        );
        audio.set_synth_sustain(false);
        assert_eq!(audio.synth.allocator.held_voices(), 0);
        assert_eq!(audio.synth.allocator.released_voices(), 2);
        audio.synth_all_off();
        assert_eq!(audio.synth.allocator.active_voices(), 0);
        assert!(audio.synth.pressed.iter().all(|held| !held));
        audio.set_synth_aftertouch(2.0);
        assert_eq!(audio.synth.aftertouch, 1.0);
        audio.set_synth_aftertouch(f64::NAN);
        assert_eq!(audio.synth.aftertouch, 1.0);
    }

    #[test]
    fn the_polyphony_limit_velocity_track_and_portamento_type_change_the_allocation() {
        let mut audio = AudioUi::default();
        assert_eq!(audio.synth.allocator.voice_count(), SYNTH_VOICES);
        assert_eq!(audio.synth.allocator.polyphony(), DEFAULT_SYNTH_POLYPHONY);
        audio.set_synth_polyphony(2.0);
        assert_eq!(audio.synth.polyphony, 2.0);
        assert_eq!(audio.synth.allocator.polyphony(), 2);
        audio.synth.velocity_track = 0.0;
        audio.synth_note_on(60, 0.5);
        assert_eq!(audio.synth.allocator.voice_state(0).unwrap().velocity, 1.0);
        audio.synth.velocity_track = 1.0;
        audio.synth_note_on(64, 0.5);
        assert_eq!(audio.synth.allocator.voice_state(1).unwrap().velocity, 0.5);
        audio.synth_note_on(67, 0.5);
        assert_eq!(audio.synth.allocator.active_voices(), 2);
        assert_eq!(audio.synth.allocator.voice_state(0).unwrap().note, Some(67));
        audio.set_synth_polyphony(4.0);
        assert_eq!(audio.synth.allocator.polyphony(), 4);
        assert_eq!(audio.synth.allocator.active_voices(), 0);

        let reused = VoiceAssignment {
            voice: 0,
            note: 60,
            velocity: 0.8,
            stolen: None,
            retrigger: true,
            legato: false,
        };
        let fresh = VoiceAssignment {
            retrigger: false,
            ..reused
        };
        audio.synth.osc.portamento_ms = 250.0;
        audio.synth.portamento_type = PortamentoType::Auto.code();
        assert_eq!(audio.portamento_time(&reused), 250.0);
        assert_eq!(audio.portamento_time(&fresh), 0.0);
        audio.synth.mode = VoiceMode::Legato;
        assert_eq!(audio.portamento_time(&fresh), 250.0);
        audio.synth.portamento_type = PortamentoType::On.code();
        assert_eq!(audio.portamento_time(&fresh), 250.0);
        audio.synth.portamento_type = PortamentoType::Off.code();
        assert_eq!(audio.portamento_time(&reused), 0.0);
    }

    #[test]
    fn the_tempo_sync_controls_map_to_the_effective_targets() {
        let mut audio = AudioUi::default();
        audio.synth.tempo_bpm = 120.0;
        audio.synth.lfos[0].sync = TempoSync::Tempo.code();
        audio.synth.lfos[0].tempo = 7.0;
        assert!((audio.lfo_effective_rate(&audio.synth.lfos[0]) - 2.0).abs() < 1e-12);
        audio.synth.lfos[0].sync = TempoSync::TempoTriplet.code();
        assert!((audio.lfo_effective_rate(&audio.synth.lfos[0]) - 3.0).abs() < 1e-12);
        audio.synth.lfos[0].sync = TempoSync::Seconds.code();
        audio.synth.lfos[0].rate_hz = 1.25;
        assert_eq!(audio.lfo_effective_rate(&audio.synth.lfos[0]), 1.25);

        audio.synth.step.sync = TempoSync::Seconds.code();
        audio.synth.step.free_hz = 5.0;
        assert!((audio.step_effective_hz() - 5.0).abs() < 1e-12);
        audio.synth.step.sync = TempoSync::Tempo.code();
        audio.synth.step.tempo = 9.0;
        assert!((audio.step_effective_hz() - 8.0).abs() < 1e-12);

        audio.synth.arp.sync = TempoSync::Tempo.code();
        audio.synth.arp.tempo = 9.0;
        assert!((audio.arp_effective_hz() - 8.0).abs() < 1e-12);
        assert_eq!(audio.arp_step_frames(48_000.0), 6_000.0);
        audio.synth.arp.sync = TempoSync::Seconds.code();
        audio.synth.arp.free_hz = 5.0;
        assert_eq!(audio.arp_effective_hz(), 5.0);

        audio.synth.effects.delay_sync = TempoSync::Tempo.code();
        audio.synth.effects.delay_tempo = 7.0;
        assert_eq!(audio.delay_effective_ms(), 500.0);
        audio.synth.effects.delay_sync = TempoSync::Seconds.code();
        audio.synth.effects.delay_time_ms = 350.0;
        assert_eq!(audio.delay_effective_ms(), 350.0);
        audio.synth.effects.stutter_sync = TempoSync::Tempo.code();
        audio.synth.effects.stutter_tempo = 9.0;
        assert_eq!(audio.stutter_effective_hz(), 8.0);
        audio.synth.effects.stutter_resample_sync = TempoSync::Tempo.code();
        audio.synth.effects.stutter_resample_tempo = 7.0;
        assert_eq!(audio.stutter_resample_effective_hz(), 2.0);
    }

    #[test]
    fn the_tempo_grid_helper_rounds_forward_to_the_period() {
        assert_eq!(next_grid_frame(0, 0.0, 2.0), 0);
        assert_eq!(next_grid_frame(0, 48_000.0, 0.0), 0);
        assert_eq!(next_grid_frame(0, 48_000.0, 2.0), 0);
        assert_eq!(next_grid_frame(1, 48_000.0, 2.0), 24_000);
        assert_eq!(next_grid_frame(24_000, 48_000.0, 2.0), 24_000);
    }

    #[test]
    fn the_synth_mode_release_and_zero_time_notes_still_follow_the_descriptor_defaults() {
        let mut audio = AudioUi::default();
        audio.synth_note_on(60, 0.8);
        audio.set_synth_mode(VoiceMode::Mono);
        assert_eq!(audio.synth.allocator.mode(), VoiceMode::Mono);
        assert_eq!(audio.synth.allocator.active_voices(), 0);
        audio.synth_note_on(60, 0.8);
        audio.synth_note_on(64, 0.8);
        assert_eq!(audio.synth.allocator.active_voices(), 1);
        assert_eq!(audio.synth.allocator.voice_state(0).unwrap().note, Some(64));
        assert_eq!(audio.synth.osc.waveform, default_of(OSC_PARAMETERS, OSC_WAVEFORM));
        assert_eq!(audio.synth.lfos[0].rate_hz, default_of(LFO_PARAMETERS, LFO_RATE));
        assert_eq!(
            audio.synth.routes,
            vec![
                SynthRoute::new(ModulationSource::Velocity, ModulationTarget::AmpGain, 1.0),
                SynthRoute::new(ModulationSource::StepSequencer, ModulationTarget::Cutoff, 0.5),
            ]
        );
        assert_eq!(
            audio.synth.tempo_bpm,
            default_of(STEP_SEQUENCER_PARAMETERS, PATTERN_BPM)
        );
        assert!(!audio.synth.arp.enabled);
        assert_eq!(
            audio.synth.filter_envelope.attack_ms,
            default_of(Envelope::PARAMETERS, ATTACK)
        );
        assert_eq!(
            audio.synth.mod_envelope.attack_ms,
            default_of(Envelope::PARAMETERS, ATTACK)
        );
        assert_eq!(
            audio.filter_env_depth,
            default_of(Filter::PARAMETERS, FILTER_ENV_DEPTH)
        );
        assert_eq!(
            audio.synth.osc.noise_level,
            default_of(OSC_PARAMETERS, OSC_NOISE_LEVEL)
        );
        assert_eq!(
            audio.synth.osc.a_transpose,
            default_of(OSC_PARAMETERS, OSC_TRANSPOSE)
        );
        assert!(!audio.synth.osc.a_harmonize);
        assert_eq!(audio.synth.osc.level, default_of(OSC_PARAMETERS, OSC_LEVEL));
    }

    #[test]
    fn the_synth_graph_renders_an_allocated_note() {
        let graph = synth_graph(48_000).expect("the synth graph");
        let atlas = graph.atlas.clone();
        let mut engine = Engine::new(graph.plan);
        let mut allocator = VoiceAllocator::new(SYNTH_VOICES);
        let assignment = allocator.note_on(60, 0.8);
        let events = atlas.note_on(assignment, 0);
        let mut output = [0.0; 2 * 128];
        let mut peak = 0.0_f64;
        for block in 0..8 {
            let events = if block == 0 { events.as_slice() } else { &[] };
            engine
                .process(
                    InputBlock::empty(128),
                    OutputBlock::new(&mut output, 2, 128, 128),
                    events,
                )
                .expect("a prepared block");
            peak = peak.max(output.iter().fold(0.0_f64, |peak, sample| peak.max(sample.abs())));
        }
        assert!(peak > 1e-4, "the synth graph stayed silent: peak {peak}");
    }

    #[test]
    fn the_transition_choice_maps_to_the_install_options() {
        let fade = GraphTransition::Fade.options(48_000);
        assert_eq!(fade.transition, Transition::Fade { frames: 960 });
        assert_eq!(fade.state, StateTransfer::Fresh);
        let cut = GraphTransition::CutRetain.options(48_000);
        assert_eq!(cut.transition, Transition::Cut);
        assert_eq!(cut.state, StateTransfer::Retain);
        let fresh = GraphTransition::CutFresh.options(48_000);
        assert_eq!(fresh.state, StateTransfer::Fresh);
    }

    #[test]
    fn a_midi_hex_list_accepts_pairs_contiguous_bytes_and_prefixes() {
        assert_eq!(
            parse_midi_hex("90 3C 7F; E0,00,40").expect("the bytes"),
            [0x90, 0x3C, 0x7F, 0xE0, 0x00, 0x40]
        );
        assert_eq!(parse_midi_hex("0x903C7F").expect("the bytes"), [0x90, 0x3C, 0x7F]);
        assert!(parse_midi_hex("90 3").is_err());
        assert!(parse_midi_hex("ZZ").is_err());
    }

    #[test]
    fn injected_midi_reaches_the_parser_and_the_allocator() {
        let mut audio = AudioUi {
            midi_hex: "90 3C 7F".to_owned(),
            ..AudioUi::default()
        };
        assert_eq!(audio.inject_midi_hex(), Some(3));
        assert!(audio.synth.pressed[60]);
        assert_eq!(audio.midi_channel_notes[0], Some(60));
        audio.midi_hex = "80 3C 00".to_owned();
        assert_eq!(audio.inject_midi_hex(), Some(3));
        assert!(!audio.synth.pressed[60]);
        assert_eq!(audio.midi_channel_notes[0], None);
        audio.midi_hex = "B0 01 40".to_owned();
        assert_eq!(audio.inject_midi_hex(), Some(3));
        assert!((audio.synth.mod_wheel - 64.0 / 127.0).abs() < 1e-12);
        assert!((audio.midi_channel_mod_wheel[0] - 64.0 / 127.0).abs() < 1e-12);
        audio.midi_hex.clear();
        assert_eq!(audio.inject_midi_hex(), None);
    }

    #[test]
    fn rpn_sets_the_bend_range_and_configures_the_mpe_zones() {
        let mut audio = AudioUi::default();
        assert!(
            audio.channel_is_member(7),
            "no zone keeps the legacy member mapping"
        );
        let messages = audio.handle_midi_bytes(&[0xB0, 101, 0, 0xB0, 100, 0, 0xB0, 6, 12, 0xB0, 38, 50]);
        assert_eq!(messages, 4, "two selections and two data entries");
        assert!((audio.synth.pitch_bend_range - 12.5).abs() < 1e-12);

        let messages = audio.handle_midi_bytes(&[0xB0, 101, 0, 0xB0, 100, 6, 0xB0, 6, 4]);
        assert_eq!(messages, 3);
        assert_eq!(audio.mpe_lower_members, 4);
        assert!(audio.channel_is_member(1));
        assert!(audio.channel_is_member(4));
        assert!(!audio.channel_is_member(5));
        assert!(!audio.channel_is_member(0));
        let ignored = audio.handle_midi_bytes(&[0xB2, 101, 0, 0xB2, 100, 6, 0xB2, 6, 2]);
        assert_eq!(ignored, 3);
        assert_eq!(
            audio.mpe_lower_members, 4,
            "a member channel cannot configure a zone"
        );

        let _ = audio.handle_midi_bytes(&[0xBF, 101, 0, 0xBF, 100, 6, 0xBF, 6, 3]);
        assert_eq!(audio.mpe_upper_members, 3);
        assert!(audio.channel_is_member(12));
        assert!(audio.channel_is_member(14));
        assert!(!audio.channel_is_member(15));
        assert!(audio.channel_is_master(15));

        let _ = audio.handle_midi_bytes(&[0xB0, 101, 0, 0xB0, 100, 6, 0xB0, 6, 15]);
        assert_eq!(
            audio.mpe_lower_members, 11,
            "the upper zone's members are not taken"
        );

        let _ = audio.handle_midi_bytes(&[0xB0, 101, 0, 0xB0, 100, 0, 0xB0, 6, 127]);
        assert_eq!(audio.synth.pitch_bend_range, 48.0, "the page's range caps an RPN");
        audio.handle_midi_bytes(&[0xB0, 74, 64]);
        assert!((audio.synth.timbre - 64.0 / 127.0).abs() < 1e-12);
        assert!((audio.midi_channel_timbre[0] - 64.0 / 127.0).abs() < 1e-12);
    }

    #[test]
    fn the_mod_wheel_is_clamped_and_keeps_the_last_valid_value() {
        let mut audio = AudioUi::default();
        audio.set_synth_mod_wheel(2.0);
        assert_eq!(audio.synth.mod_wheel, 1.0);
        audio.set_synth_mod_wheel(-1.0);
        assert_eq!(audio.synth.mod_wheel, 0.0);
        audio.set_synth_mod_wheel(0.25);
        audio.set_synth_mod_wheel(f64::NAN);
        assert_eq!(audio.synth.mod_wheel, 0.25);
    }

    #[test]
    fn a_patch_captures_applies_and_missing_fields_fall_back() {
        let mut original = AudioUi::default();
        original.synth.osc.waveform = 4.0;
        original.synth.step.pattern[0] = 0.5;
        original.synth.effects.delay_enabled = true;
        original.synth.effects.formant_band_tune[0] = 5.0;
        original.synth.effects.formant_band_resonance[1] = 220.0;
        original.synth.effects.formant_band_level[2] = -6.0;
        original.synth.pitch_bend_range = 7.0;
        original.synth.velocity_track = 0.25;
        original.synth.portamento_type = PortamentoType::Auto.code();
        original.synth.lfos[0].sync = TempoSync::TempoDotted.code();
        original.synth.effects.delay_sync = TempoSync::Tempo.code();
        original.set_synth_polyphony(8.0);
        original.patch_name = "Test patch".to_owned();
        let patch = original.synth_patch();
        assert_eq!(patch.name, "Test patch");
        assert_eq!(patch.polyphony, 8.0);
        let mut target = AudioUi::default();
        target.apply_synth_patch(&patch).expect("the captured patch");
        assert_eq!(target.synth.osc.waveform, 4.0);
        assert_eq!(target.synth.step.pattern[0], 0.5);
        assert!(target.synth.effects.delay_enabled);
        assert_eq!(target.synth.effects.formant_band_tune[0], 5.0);
        assert_eq!(target.synth.effects.formant_band_resonance[1], 220.0);
        assert_eq!(target.synth.effects.formant_band_level[2], -6.0);
        assert_eq!(target.synth.pitch_bend_range, 7.0);
        assert_eq!(target.synth.velocity_track, 0.25);
        assert_eq!(target.synth.portamento_type, PortamentoType::Auto.code());
        assert_eq!(target.synth.lfos[0].sync, TempoSync::TempoDotted.code());
        assert_eq!(target.synth.effects.delay_sync, TempoSync::Tempo.code());
        assert_eq!(target.synth.allocator.polyphony(), 8);
        let minimal: SynthPatch = serde_json::from_str(r#"{"name":"Minimal"}"#).expect("a patch");
        assert_eq!(minimal.version, PATCH_VERSION);
        assert_eq!(minimal.name, "Minimal");
        assert_eq!(minimal.osc, OscControls::default());
    }

    #[test]
    fn the_voice_envelope_history_is_bounded_oldest_first_and_resets_on_selection() {
        let mut history = VoiceEnvelopeHistory::default();
        for index in 0..VOICE_TRACE_FRAMES {
            let value = index as f64 / 100.0;
            history.push(value, value, value);
        }
        let traces = history.traces();
        assert_eq!(traces[0][0], 0.0);
        assert!((traces[0][VOICE_TRACE_FRAMES - 1] - (VOICE_TRACE_FRAMES - 1) as f64 / 100.0).abs() < 1e-12);
        history.push(f64::NAN, -1.0, 2.0);
        let traces = history.traces();
        assert_eq!(traces[0][VOICE_TRACE_FRAMES - 1], 0.0);
        assert_eq!(traces[1][VOICE_TRACE_FRAMES - 1], 0.0);
        assert_eq!(traces[2][VOICE_TRACE_FRAMES - 1], 1.0);
        let mut synth = SynthUi::default();
        synth.voice_envelopes.push(0.5, 0.5, 0.5);
        synth.select_voice(3);
        assert_eq!(synth.selected_voice, 3);
        assert_eq!(synth.voice_envelopes.traces()[0], [0.0; VOICE_TRACE_FRAMES]);
    }

    #[test]
    fn arpeggiator_mode_keeps_held_notes_until_toggled_off() {
        let mut audio = AudioUi::default();
        audio.set_synth_arp(true);
        audio.synth_note_on(60, 0.8);
        assert!(audio.synth.pressed[60]);
        assert!(audio.synth.arp.enabled);
        assert_eq!(audio.synth.allocator.active_voices(), 0);
        audio.set_synth_arp(false);
        assert!(!audio.synth.arp.enabled);
        assert!(!audio.synth.pressed[60]);
        assert_eq!(audio.synth.allocator.active_voices(), 0);
    }

    #[test]
    fn a_version_2_patch_migrates_its_fixed_rows_to_routes() {
        let mut patch = SynthPatch {
            version: 2,
            matrix_depths: [0.0; SYNTH_MATRIX_ROWS],
            routes: Vec::new(),
            ..SynthPatch::default()
        };
        patch.matrix_depths[0] = 1.0;
        patch.matrix_depths[4] = 0.25;
        patch.upgrade();
        assert_eq!(patch.version, PATCH_VERSION);
        assert_eq!(
            patch.routes,
            vec![
                SynthRoute::new(ModulationSource::Velocity, ModulationTarget::AmpGain, 1.0),
                SynthRoute::new(ModulationSource::FilterEnvelope, ModulationTarget::Cutoff, 0.25),
            ]
        );
    }

    #[test]
    fn a_minimal_patch_defaults_to_the_current_version_and_routes() {
        let minimal: SynthPatch = serde_json::from_str(r#"{"name":"Minimal"}"#).expect("a patch");
        assert_eq!(minimal.version, PATCH_VERSION);
        assert_eq!(minimal.routes, default_synth_routes());
        let value = serde_json::to_value(&minimal).expect("a serialized patch");
        assert!(value.get("routes").is_some());
        assert!(value.get("matrix_depths").is_none());
    }

    #[test]
    fn applying_a_version_2_patch_upgrades_its_routes_offline() {
        let mut audio = AudioUi::default();
        let mut patch = SynthPatch {
            version: 2,
            matrix_depths: [0.0; SYNTH_MATRIX_ROWS],
            routes: Vec::new(),
            ..SynthPatch::default()
        };
        patch.matrix_depths[0] = 1.0;
        patch.matrix_depths[4] = 0.5;
        audio.apply_synth_patch(&patch).expect("the migrated patch");
        assert_eq!(
            audio.synth.routes,
            vec![
                SynthRoute::new(ModulationSource::Velocity, ModulationTarget::AmpGain, 1.0),
                SynthRoute::new(ModulationSource::FilterEnvelope, ModulationTarget::Cutoff, 0.5),
            ]
        );
        assert!(audio.synth.layout.is_some());
    }

    #[test]
    fn an_invalid_route_set_is_refused_and_leaves_the_current_route_list() {
        let mut audio = AudioUi::default();
        let before = audio.synth.routes.clone();
        let patch = SynthPatch {
            routes: vec![SynthRoute {
                source: "velocity".to_owned(),
                target: "not_a_target".to_owned(),
                depth: 0.5,
            }],
            ..SynthPatch::default()
        };
        let error = audio
            .apply_synth_patch(&patch)
            .expect_err("the unknown target is refused");
        assert!(error.contains("unknown modulation target"));
        assert_eq!(audio.synth.routes, before);
    }

    #[test]
    fn apply_synth_routes_updates_the_offline_layout() {
        let mut audio = AudioUi::default();
        let routes = vec![
            SynthRoute::new(ModulationSource::Velocity, ModulationTarget::AmpGain, 1.0),
            SynthRoute::new(ModulationSource::MonoLfo1, ModulationTarget::Cutoff, 0.3),
        ];
        audio
            .apply_synth_routes(routes.clone())
            .expect("the offline route plan");
        assert_eq!(audio.synth.routes, routes);
        assert!(audio.synth.layout.is_some());
    }

    #[test]
    fn animation_off_returns_the_shell_to_the_quiet_cadence() {
        let mut audio = AudioUi::default();
        assert!(!audio.wants_animation(), "no stream, no animation");
        audio.starting = true;
        assert!(audio.wants_animation(), "a starting stream animates by default");
        audio.animate_graphics = false;
        assert!(
            !audio.wants_animation(),
            "the Info-panel toggle stops the live trace"
        );
    }

    #[test]
    fn a_patch_round_trips_the_voice_mode() {
        let patch = SynthPatch {
            voice_mode: VoiceMode::Legato.code(),
            ..SynthPatch::default()
        };
        let mut audio = AudioUi::default();
        audio.apply_synth_patch(&patch).expect("the legato patch applies");
        assert_eq!(audio.synth.mode, VoiceMode::Legato);
        assert_eq!(audio.synth_patch().voice_mode, VoiceMode::Legato.code());
    }

    #[test]
    fn midi_learn_binds_each_cc_to_its_target_and_rebinds_cleanly() {
        let mut audio = AudioUi {
            midi_learn_target: Some(ModulationTarget::Cutoff),
            ..AudioUi::default()
        };
        audio.handle_midi_bytes(&[0xB0, 20, 64]);
        assert_eq!(audio.midi_learn_target, None);
        assert_eq!(
            audio.midi_learn_bindings,
            vec![MidiLearnBinding {
                controller: 20,
                target: ModulationTarget::Cutoff,
            }]
        );
        let expected = midi_scaled(Filter::PARAMETERS, CUTOFF, 64.0 / 127.0);
        assert!((audio.filter_cutoff_hz - expected).abs() < 1e-9);

        let cutoff = audio.filter_cutoff_hz;
        audio.midi_learn_target = Some(ModulationTarget::Resonance);
        audio.handle_midi_bytes(&[0xB0, 20, 0]);
        assert_eq!(
            audio.midi_learn_bindings,
            vec![MidiLearnBinding {
                controller: 20,
                target: ModulationTarget::Resonance,
            }]
        );
        assert_eq!(audio.filter_cutoff_hz, cutoff, "the old assignment is gone");
        assert_eq!(audio.filter_q, midi_scaled(Filter::PARAMETERS, Q, 0.0));

        audio.handle_midi_bytes(&[0xB0, 21, 127]);
        assert_eq!(
            audio.midi_learn_bindings.len(),
            1,
            "an unlearned controller changes no target"
        );
    }

    #[test]
    fn midi_learn_drives_several_target_families() {
        let mut audio = AudioUi::default();
        audio.synth.lfos[0].depth_percent = 0.0;
        audio.midi_learn_target = Some(ModulationTarget::MonoLfo1Amplitude);
        audio.handle_midi_bytes(&[0xB1, 22, 64]);
        assert!(audio.synth.lfos[0].depth_percent > 0.0);
        audio.midi_learn_target = Some(ModulationTarget::DistortionDrive);
        audio.handle_midi_bytes(&[0xB2, 23, 127]);
        assert!(
            audio.synth.effects.distortion_drive
                >= DISTORTION_PARAMETERS
                    .iter()
                    .find(|parameter| parameter.id == DISTORTION_DRIVE)
                    .map_or(0.0, |parameter| parameter.max)
                    - 1e-9
        );
    }

    #[test]
    fn the_offline_wav_renderers_produce_stereo_pcm24_at_48k() {
        let tone = render_test_tone_wav().expect("the test tone renders");
        let patch = render_patch_wav(&SynthPatch::default()).expect("the patch renders");
        for (bytes, expected_frames) in [(&tone, 96_000_u64), (&patch, 168_000)] {
            let mut decoder = vn_audio_file::WavDecoder::new(Cursor::new(bytes), Limits::default())
                .expect("a readable WAV");
            assert_eq!(decoder.spec().sample_rate, RENDER_SAMPLE_RATE);
            assert_eq!(decoder.spec().channels, 2);
            assert_eq!(decoder.spec().format, SampleFormat::Pcm24);
            assert_eq!(decoder.frames(), expected_frames);
            let total = usize::try_from(decoder.frames()).expect("a bounded frame count");
            let mut left = vec![0.0; 4_096];
            let mut right = vec![0.0; 4_096];
            let mut energy = 0.0;
            let mut read = 0usize;
            while read < total {
                let want = (total - read).min(4_096);
                let mut slices: [&mut [f64]; 2] = [&mut left[..want], &mut right[..want]];
                let count = decoder.read_into(&mut slices, want).expect("WAV frames");
                if count == 0 {
                    break;
                }
                energy += left[..count]
                    .iter()
                    .chain(right[..count].iter())
                    .map(|sample| sample * sample)
                    .sum::<f64>();
                read += count;
            }
            assert_eq!(read, total);
            assert!(energy > 1e-6, "the render is silent");
        }
    }
}
