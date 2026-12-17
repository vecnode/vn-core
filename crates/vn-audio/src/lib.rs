//! The suite's pure real-time audio engine.
//!
//! This crate is the *engine*, not the device layer and not a plugin wrapper. It owns the
//! things a standalone audio application must get right before it can make a sound:
//!
//! - [`InputBlock`] and [`OutputBlock`] are views over caller-owned planar buffers; a
//!   processor never allocates a block;
//! - [`Processor`] is one stateful unit — an oscillator, a gain, a filter, a hosted plugin;
//! - [`GraphPlan`] compiles processors and their connections into an immutable processing order
//!   and owns every scratch buffer it needs;
//! - [`Engine`] owns the plan, the frame clock and the event timeline; [`Engine::install_plan`]
//!   replaces the plan at a block boundary without allocating or losing the timeline;
//! - [`ScheduledEvent`] is the absolute-time event input: the engine retains future events,
//!   orders same-frame arrivals, and converts each event to a block-local [`Event`] for the
//!   addressed processor;
//! - [`Event`] is that block-local processor view, never an absolute timeline position;
//! - [`ParameterTarget`] is the immediate control rail: accepted targets apply at the start of
//!   the next block and do not travel through the timed-event queue;
//! - [`Processor::parameters`] hands out the engine-owned [`ParameterDescriptor`]s that name
//!   a node's controls, with their units, ranges, defaults and choice labels;
//! - [`Engine::parameters`], [`Processor::parameter_value`] and [`Engine::parameter_value`]
//!   expose the compiled parameter map and read back current targets;
//! - [`Engine::render_offline`] is a deterministic planar-buffer driver over the same block
//!   path: it starts at the current frame, applies the first targets and schedule, and retains
//!   future events. It allocates its block scratch once and is not a callback function;
//! - [`Gain`], [`Sine`], [`Signal`], [`Envelope`], [`ChannelStrip`], [`Mixer`], [`DcBlocker`] and
//!   [`Filter`] are the reference processors; `Signal` covers sine, triangle, square, sawtooth,
//!   three deterministic noise colors, DC, impulse and a logarithmic sweep.
//!
//! # The real-time contract
//!
//! [`Engine::process_with_targets`] accepts pre-built blocks, a slice of absolute
//! [`ScheduledEvent`]s and the targets for the next block; [`Engine::process`] is the same
//! call with no targets. The engine retains future events in a schedule preallocated with the
//! graph. It performs no heap allocation, takes no lock, opens no file, reads no clock and
//! logs nothing. The plan is built and `Processor::prepare` is called off the audio thread;
//! after that the engine is moved to the audio callback and owns itself. A replacement plan is
//! built off the audio thread and moved in at a block boundary; it allocates, locks and drops
//! nothing in the callback. A processor implementor has the same duty:
//! [prepare](Processor::prepare) may allocate, [process](Processor::process) must not, must not
//! panic, and must finish in bounded time for the frames it was given.
//!
//! # What this crate does not do
//!
//! No devices, threads, files, sockets, clocks, MIDI I/O, decoding, resampling, plugin loading
//! or UI. Those are separate crates or layers. `vn-audio` deliberately does not depend on
//! `vn-graph`: the value graph is an authoring model, while this engine needs block buffers,
//! an absolute event schedule and a fixed render plan.
//!
//! Graphs are directed acyclic and ordered by insertion: a node may consume an output of an
//! earlier node or an external input, never a later node or itself. A feedback loop belongs
//! inside one processor, where its state and its delay are explicit.
#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![allow(unreachable_pub)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod arpeggiator;
mod block;
mod channel;
mod clip;
mod dc;
mod effects;
mod envelope;
mod error;
mod event;
mod filter;
mod gain;
mod graph;
mod lfo;
mod meter;
mod midi;
mod mixer;
mod modulation;
mod offline;
mod osc;
mod parameter;
mod pattern;
mod poly;
mod processor;
mod routing;
mod signal;
mod sine;
mod smooth;
mod tempo;
mod trace;
mod voice;

pub use arpeggiator::{
    ARP_AFTERTOUCH, ARP_ALL_OFF, ARP_ENABLED, ARP_GATE_PERCENT, ARP_LFO_RETRIGGER, ARP_MOD_WHEEL, ARP_MODE,
    ARP_NOTE_OFF, ARP_NOTE_ON, ARP_NOTE_VELOCITY, ARP_OCTAVES, ARP_PARAMETERS, ARP_PATTERN, ARP_PITCH_BEND,
    ARP_PITCH_WHEEL, ARP_POLYPHONY, ARP_PORTAMENTO_MS, ARP_PORTAMENTO_TYPE, ARP_RATE_HZ, ARP_RETRIGGER,
    ARP_STEP_RETRIGGER, ARP_TIMBRE, ARP_VELOCITY_TRACK, ArpReadback, ArpeggiatorNode,
};
pub use block::{InputBlock, OutputBlock};
pub use channel::{ChannelStrip, GAIN_DB, PAN};
pub use clip::{HardClip, MASTER_CLIP_LIMIT};
pub use dc::{DcBlocker, ENABLED};
pub use effects::{
    DELAY_ENABLED, DELAY_FEEDBACK, DELAY_FEEDBACK_MODULATION_PERCENT, DELAY_MIX, DELAY_MIX_MODULATION,
    DELAY_PARAMETERS, DELAY_TIME_MODULATION_MS, DELAY_TIME_MS, DISTORTION_DRIVE,
    DISTORTION_DRIVE_MODULATION_DB, DISTORTION_ENABLED, DISTORTION_MIX, DISTORTION_MIX_MODULATION,
    DISTORTION_PARAMETERS, DISTORTION_TYPE, Delay, Distortion, DistortionType, EffectModulationInputs,
    EffectModulationTarget, EffectNode, FORMANT_BAND_COUNT, FORMANT_BAND_LEVEL, FORMANT_BAND_RESONANCE,
    FORMANT_BAND_TUNE, FORMANT_ENABLED, FORMANT_PARAMETERS, FORMANT_X, FORMANT_X_MODULATION, FORMANT_Y,
    FORMANT_Y_MODULATION, Formant, FormantBand, FormantTuning, REVERB_DAMPING, REVERB_DAMPING_MODULATION,
    REVERB_ENABLED, REVERB_FEEDBACK, REVERB_FEEDBACK_MODULATION, REVERB_INPUT_GAIN, REVERB_MIX,
    REVERB_MIX_MODULATION, REVERB_PARAMETERS, Reverb, STUTTER_ENABLED, STUTTER_PARAMETERS, STUTTER_RATE,
    STUTTER_RATE_MODULATION_HZ, STUTTER_RESAMPLE_MODULATION_HZ, STUTTER_RESAMPLE_RATE, STUTTER_SOFTNESS,
    STUTTER_SOFTNESS_MODULATION_PERCENT, Stutter, formant_bands, formant_response_db,
};
pub use envelope::{
    ATTACK, CURVE, DECAY, DELAY, Envelope, GATE, HOLD,
    MODULATION_INPUT_COUNT as ENVELOPE_MODULATION_INPUT_COUNT,
    MODULATION_PARAMETERS as ENVELOPE_MODULATION_PARAMETERS, RELEASE, SUSTAIN,
};
pub use error::{GraphError, InstallError, OfflineError, RenderError};
pub use event::{Event, GeneratedEvent, NodeId, NodeKey, ParameterId, ParameterTarget, ScheduledEvent};
pub use filter::{
    BLEND as FILTER_BLEND, BLEND_MODULATION_RANGE, CUTOFF, CUTOFF_MODULATION_OCTAVES, DRIVE as FILTER_DRIVE,
    DRIVE_MODULATION_PERCENT, ENV_DEPTH as FILTER_ENV_DEPTH, ENV_DEPTH_MODULATION_SEMITONES, FILTER_FORM,
    FILTER_TYPE, Filter, FilterModulationInputs, FilterModulationTarget, KEYTRACK as FILTER_KEYTRACK,
    KEYTRACK_MODULATION_PERCENT, Q, Q_MODULATION_OCTAVES, SHELF_GAIN as FILTER_SHELF_GAIN,
    filter_response_db, filter_response_db_with,
};
pub use gain::{GAIN, GAIN_MODULATION_OCTAVES, Gain};
pub use graph::{Engine, EngineBuilder, GraphPlan, InstallOptions, Source, StateTransfer, Transition};
pub use lfo::{
    DEPTH as LFO_DEPTH, DEPTH_MODULATION_PERCENT, Lfo, LfoModulationInputs, LfoModulationTarget, LfoWaveform,
    PARAMETERS as LFO_PARAMETERS, PHASE as LFO_PHASE, RATE as LFO_RATE, RATE_MODULATION_OCTAVES,
    RESET as LFO_RESET, WAVEFORM as LFO_WAVEFORM,
};
pub use meter::{
    MODULATION_SOURCE_AFTERTOUCH, MODULATION_SOURCE_AMPLITUDE_ENVELOPE, MODULATION_SOURCE_COUNT,
    MODULATION_SOURCE_FILTER_ENVELOPE, MODULATION_SOURCE_GATE, MODULATION_SOURCE_KEY,
    MODULATION_SOURCE_LFO_1, MODULATION_SOURCE_LFO_2, MODULATION_SOURCE_LFO_3, MODULATION_SOURCE_MOD_WHEEL,
    MODULATION_SOURCE_MODULATION_ENVELOPE, MODULATION_SOURCE_PITCH_WHEEL, MODULATION_SOURCE_POLY_LFO,
    MODULATION_SOURCE_RANDOM, MODULATION_SOURCE_STEP_SEQUENCER, MODULATION_SOURCE_TIMBRE,
    MODULATION_SOURCE_VELOCITY, ModulationReadback,
};
pub use midi::{MidiMessage, MidiParser, RPN_MPE_CONFIGURATION, RPN_NULL, RPN_PITCH_BEND_SENSITIVITY};
pub use mixer::{MASTER_GAIN_DB, MASTER_GAIN_MODULATION_DB, Mixer};
pub use modulation::{
    AFTERTOUCH as VOICE_AFTERTOUCH, GATE as VOICE_GATE, MAX_MODULATION_ROWS, MOD_WHEEL as VOICE_MOD_WHEEL,
    MODULATION_PARAMETERS, ModulationMatrix, ModulationRow, NOTE as VOICE_NOTE, PERFORMANCE_MOD_WHEEL,
    PERFORMANCE_PITCH_WHEEL, PITCH_BEND as VOICE_PITCH_BEND, PITCH_WHEEL as VOICE_PITCH_WHEEL,
    RANDOM as VOICE_RANDOM, SHARED_PERFORMANCE_PARAMETERS, SharedPerformance, TIMBRE as VOICE_TIMBRE,
    VELOCITY as VOICE_VELOCITY, VOICE_SIGNAL_PARAMETERS, VoiceSignal,
};
pub use osc::{
    B_DETUNE as OSC_B_DETUNE, B_HARMONIZE as OSC_B_HARMONIZE, B_LEVEL as OSC_B_LEVEL, B_RATIO as OSC_B_RATIO,
    B_SPREAD as OSC_B_SPREAD, B_TRANSPOSE as OSC_B_TRANSPOSE, B_TUNE as OSC_B_TUNE, B_UNISON as OSC_B_UNISON,
    B_WAVEFORM as OSC_B_WAVEFORM, CROSS_MOD as OSC_CROSS_MOD, DETUNE as OSC_DETUNE, DETUNE_MODULATION_CENTS,
    FEEDBACK as OSC_FEEDBACK, FEEDBACK_TRANSPOSE as OSC_FEEDBACK_TRANSPOSE,
    FEEDBACK_TRANSPOSE_MODULATION_SEMITONES, FEEDBACK_TUNE as OSC_FEEDBACK_TUNE,
    FEEDBACK_TUNE_MODULATION_CENTS, FM_AMOUNT as OSC_FM_AMOUNT, FREQUENCY as OSC_FREQUENCY,
    FREQUENCY_MODULATION_OCTAVES, HARMONIZE as OSC_HARMONIZE, LEVEL as OSC_LEVEL, MAX_UNISON,
    NOISE_LEVEL as OSC_NOISE_LEVEL, OSCILLATOR_MODULATION_PERCENT, OscModulationInputs, OscModulationTarget,
    OscStack, OscWaveform, PARAMETERS as OSC_PARAMETERS, PORTAMENTO_MS as OSC_PORTAMENTO_MS,
    PULSE_WIDTH as OSC_PULSE_WIDTH, SATURATION as OSC_SATURATION, SPREAD as OSC_SPREAD,
    SUB_LEVEL as OSC_SUB_LEVEL, SUB_OCTAVE as OSC_SUB_OCTAVE, SUB_SHUFFLE as OSC_SUB_SHUFFLE,
    SUB_WAVEFORM as OSC_SUB_WAVEFORM, SYNC as OSC_SYNC, TRANSPOSE as OSC_TRANSPOSE,
    TRANSPOSE_MODULATION_SEMITONES, TUNE as OSC_TUNE, TUNE_MODULATION_CENTS, UNISON as OSC_UNISON,
    WAVEFORM as OSC_WAVEFORM,
};
pub use parameter::{
    ParameterChoice, ParameterDescriptor, ParameterFormat, ParameterInfo, ParameterKind, ParameterScale,
};
pub use pattern::{
    ArpNote, ArpPattern, Arpeggiator, BPM as PATTERN_BPM, MAX_STEPS as MAX_PATTERN_STEPS, NUM_STEPS,
    PARAMETERS as STEP_SEQUENCER_PARAMETERS, RESET as STEP_RESET, SMOOTHING_MS as STEP_SMOOTHING_MS,
    STEP_PARAMETERS, STEPS_PER_BEAT, StepPositionReadback, StepSequencer, step_frames,
};
pub use poly::{
    A4_HZ, A4_NOTE, MAX_NOTE, MAX_VOICES, Portamento, PortamentoType, VoiceAllocator, VoiceAssignment,
    VoiceMode, VoicePhase, VoiceRelease, VoiceState, note_to_hz, tracked_velocity,
};
pub use processor::{GeneratedEvents, PrepareContext, ProcessContext, Processor, Tail};
pub use routing::{
    MAX_SHARED_MODULATION_ROWS, ModulationRoute, ModulationRouteError, ModulationSource,
    ModulationSourceKind, ModulationTarget, ModulationTargetKind, RouteFeatures, VoiceBuildError,
    validate_voice_routes,
};
pub use signal::{SWEEP_END_HZ, SWEEP_SECONDS, SWEEP_START_HZ, Signal, WAVEFORM, Waveform};
pub use sine::{FREQUENCY, Sine};
pub use tempo::{
    SYNC_DIVISION_LABELS, SYNC_DIVISION_RATIOS, TempoSync, step_timing, sync_division_label,
    sync_division_ratio, synced_hz, synced_ms,
};
pub use trace::{VOICE_TRACE_CAPACITY, VOICE_TRACE_DECIMATION, VoiceTraceReadback};
pub use voice::{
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
    MATRIX_TARGET_SATURATION, MATRIX_TARGET_SUB_LEVEL, MATRIX_TARGET_SUB_SHUFFLE, MAX_SHARED_LFOS,
    MAX_VOICE_EVENTS, MasterEffectsKeys, SimpleVoice, VOICE_KEY_STRIDE, VoiceAtlas, VoiceBuilder,
    VoiceEvents, VoiceGraph, VoiceKeySpace, VoiceNodes, VoiceTemplate,
};
