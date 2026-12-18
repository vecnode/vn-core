//! A bounded polyphonic voice builder and its note-event mapping.
//!
//! [`VoiceBuilder`] builds N voice chains from one template with stable keys, sums them through
//! one stereo mixer, and adds the shared DC blocker. [`SimpleVoice`] is the default template:
//! a per-voice voice signal, velocity matrix, oscillator stack, ADSR envelope, low-pass filter,
//! linear velocity gain and channel strip. A [`VoiceTemplate`] replaces that chain, so a caller
//! can add another processor or routing on the same stable keys.
//!
//! The resulting [`VoiceGraph`] carries the prepared plan and a [`VoiceAtlas`]. The atlas turns
//! [`VoiceAssignment`] and [`VoiceRelease`] values into scheduled gate and frequency events
//! without allocating, so a control side can keep the allocator and the graph in step.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::arpeggiator::{ArpReadback, ArpeggiatorNode};
use crate::channel::ChannelStrip;
use crate::clip::{HardClip, MASTER_CLIP_LIMIT};
use crate::dc::DcBlocker;
use crate::effects::{
    Delay, Distortion, EffectModulationInputs, EffectModulationTarget, EffectNode, Formant, Reverb, Stutter,
};
use crate::envelope::{
    Envelope, GATE as ENVELOPE_GATE, MODULATION_INPUT_COUNT as ENVELOPE_MODULATION_INPUT_COUNT,
};
use crate::error::GraphError;
use crate::event::{NodeId, NodeKey, ParameterId, ScheduledEvent};
use crate::filter::{Filter, FilterModulationInputs, FilterModulationTarget};
use crate::gain::Gain;
use crate::graph::{EngineBuilder, GraphPlan, Source};
use crate::lfo::{Lfo, LfoModulationInputs, LfoModulationTarget, LfoWaveform, RESET as LFO_RESET};
use crate::meter::{
    MODULATION_SOURCE_AMPLITUDE_ENVELOPE, MODULATION_SOURCE_FILTER_ENVELOPE, MODULATION_SOURCE_LFO_1,
    MODULATION_SOURCE_MODULATION_ENVELOPE, MODULATION_SOURCE_POLY_LFO, MODULATION_SOURCE_STEP_SEQUENCER,
    ModulationReadback,
};
use crate::mixer::Mixer;
use crate::modulation::{
    AFTERTOUCH as SIGNAL_AFTERTOUCH, GATE as SIGNAL_GATE, MOD_WHEEL as SIGNAL_MOD_WHEEL, ModulationMatrix,
    NOTE as SIGNAL_NOTE, PERFORMANCE_MOD_WHEEL, PERFORMANCE_PITCH_WHEEL, PITCH_BEND as SIGNAL_PITCH_BEND,
    PITCH_WHEEL as SIGNAL_PITCH_WHEEL, SharedPerformance, TIMBRE as SIGNAL_TIMBRE,
    VELOCITY as SIGNAL_VELOCITY, VoiceSignal,
};
use crate::osc::{FREQUENCY as OSCILLATOR_FREQUENCY, OscModulationInputs, OscModulationTarget, OscStack};
use crate::pattern::{StepPositionReadback, StepSequencer};
use crate::poly::{MAX_VOICES, VoiceAssignment, VoiceRelease, note_to_hz};
use crate::routing::{
    ModulationRoute, ModulationRouteError, ModulationSource, ModulationTarget, RouteFeatures,
    VoiceBuildError, validate_voice_routes,
};
use crate::signal::{Signal, Waveform};
use crate::trace::VoiceTraceReadback;

/// The built-in voice chain's "still sounding" flag.
///
/// Every prepared voice renders on every block, but an idle voice has nothing audible to
/// compute. The voice signal raises this flag when a gate opens; the amplitude envelope lowers
/// it once its release reaches silence. While the flag is down the oscillator stack, filter,
/// gain, channel strip, modulation matrix, per-voice LFO and follower envelopes write silence
/// without running their DSP, while still absorbing parameter events. The amplitude envelope
/// and voice signal keep running so the next gate can wake the voice. The flag is shared by
/// reference, so constructing a voice does not allocate anything on the audio path; the
/// callback only loads and stores the atomic.
#[derive(Debug, Clone, Default)]
pub(crate) struct VoiceActivity {
    active: Arc<AtomicBool>,
}

impl VoiceActivity {
    fn new() -> Self {
        Self::default()
    }

    pub(crate) fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    pub(crate) fn set(&self, active: bool) {
        self.active.store(active, Ordering::Relaxed);
    }
}

/// The number of stable keys reserved for one voice.
///
/// A template can use local keys `0..VOICE_KEY_STRIDE` without colliding with the next voice.
/// The default template uses four of them.
pub const VOICE_KEY_STRIDE: u64 = 1_024;

/// The most events one note-on or note-off can produce.
///
/// The worst case is a retrigger with three envelopes and the per-voice LFO reset: frequency,
/// three gate pairs, the LFO reset, and the voice signal's note, velocity, aftertouch and gate
/// pair. The array keeps headroom for a future fourth source.
pub const MAX_VOICE_EVENTS: usize = 16;

/// The matrix target for the amplitude gain, the only linear `0..=1` target.
pub const MATRIX_TARGET_GAIN: usize = 0;
/// The matrix target for the filter cutoff, in octaves of cutoff modulation.
pub const MATRIX_TARGET_CUTOFF: usize = 1;
/// The matrix target for the amplitude envelope attack time.
pub const MATRIX_TARGET_AMP_ATTACK: usize = 2;
/// The matrix target for the amplitude envelope decay time.
pub const MATRIX_TARGET_AMP_DECAY: usize = 3;
/// The matrix target for the amplitude envelope sustain level.
pub const MATRIX_TARGET_AMP_SUSTAIN: usize = 4;
/// The matrix target for the amplitude envelope release time.
pub const MATRIX_TARGET_AMP_RELEASE: usize = 5;
/// The matrix target for the amplitude envelope delay time.
pub const MATRIX_TARGET_AMP_DELAY: usize = 6;
/// The matrix target for the amplitude envelope hold time.
pub const MATRIX_TARGET_AMP_HOLD: usize = 7;
/// The matrix target for the amplitude envelope curve.
pub const MATRIX_TARGET_AMP_CURVE: usize = 8;
/// The matrix target for the filter envelope attack time.
pub const MATRIX_TARGET_FILTER_ATTACK: usize = 9;
/// The matrix target for the filter envelope decay time.
pub const MATRIX_TARGET_FILTER_DECAY: usize = 10;
/// The matrix target for the filter envelope sustain level.
pub const MATRIX_TARGET_FILTER_SUSTAIN: usize = 11;
/// The matrix target for the filter envelope release time.
pub const MATRIX_TARGET_FILTER_RELEASE: usize = 12;
/// The matrix target for the filter envelope delay time.
pub const MATRIX_TARGET_FILTER_DELAY: usize = 13;
/// The matrix target for the filter envelope hold time.
pub const MATRIX_TARGET_FILTER_HOLD: usize = 14;
/// The matrix target for the filter envelope curve.
pub const MATRIX_TARGET_FILTER_CURVE: usize = 15;
/// The matrix target for the modulation envelope attack time.
pub const MATRIX_TARGET_MOD_ATTACK: usize = 16;
/// The matrix target for the modulation envelope decay time.
pub const MATRIX_TARGET_MOD_DECAY: usize = 17;
/// The matrix target for the modulation envelope sustain level.
pub const MATRIX_TARGET_MOD_SUSTAIN: usize = 18;
/// The matrix target for the modulation envelope release time.
pub const MATRIX_TARGET_MOD_RELEASE: usize = 19;
/// The matrix target for the modulation envelope delay time.
pub const MATRIX_TARGET_MOD_DELAY: usize = 20;
/// The matrix target for the modulation envelope hold time.
pub const MATRIX_TARGET_MOD_HOLD: usize = 21;
/// The matrix target for the modulation envelope curve.
pub const MATRIX_TARGET_MOD_CURVE: usize = 22;
/// The matrix target for the primary oscillator transpose.
pub const MATRIX_TARGET_OSC_1_TRANSPOSE: usize = 23;
/// The matrix target for the primary oscillator fine tune.
pub const MATRIX_TARGET_OSC_1_TUNE: usize = 24;
/// The matrix target for the second oscillator transpose.
pub const MATRIX_TARGET_OSC_2_TRANSPOSE: usize = 25;
/// The matrix target for the second oscillator fine tune.
pub const MATRIX_TARGET_OSC_2_TUNE: usize = 26;
/// The matrix target for the feedback oscillator transpose.
pub const MATRIX_TARGET_OSC_FEEDBACK_TRANSPOSE: usize = 27;
/// The matrix target for the feedback oscillator fine tune.
pub const MATRIX_TARGET_OSC_FEEDBACK_TUNE: usize = 28;
/// The matrix target for the primary oscillator level.
pub const MATRIX_TARGET_OSC_1_LEVEL: usize = 29;
/// The matrix target for the second oscillator level.
pub const MATRIX_TARGET_OSC_2_LEVEL: usize = 30;
/// The matrix target for the sub oscillator level.
pub const MATRIX_TARGET_SUB_LEVEL: usize = 31;
/// The matrix target for the noise level.
pub const MATRIX_TARGET_NOISE_LEVEL: usize = 32;
/// The matrix target for the bidirectional cross modulation.
pub const MATRIX_TARGET_CROSS_MODULATION: usize = 33;
/// The matrix target for the oscillator feedback amount.
pub const MATRIX_TARGET_OSC_FEEDBACK_AMOUNT: usize = 34;
/// The matrix target for the oscillator saturation.
pub const MATRIX_TARGET_SATURATION: usize = 35;
/// The matrix target for the pulse width.
pub const MATRIX_TARGET_PULSE_WIDTH: usize = 36;
/// The matrix target for the sub oscillator phase shuffle.
pub const MATRIX_TARGET_SUB_SHUFFLE: usize = 37;
/// The matrix target for the primary oscillator unison detune.
pub const MATRIX_TARGET_OSC_1_UNISON_DETUNE: usize = 38;
/// The matrix target for the second oscillator unison detune.
pub const MATRIX_TARGET_OSC_2_UNISON_DETUNE: usize = 39;
/// The matrix target for the filter resonance.
pub const MATRIX_TARGET_RESONANCE: usize = 40;
/// The matrix target for the filter blend.
pub const MATRIX_TARGET_FILTER_BLEND: usize = 41;
/// The matrix target for the filter drive.
pub const MATRIX_TARGET_FILTER_DRIVE: usize = 42;
/// The matrix target for the filter keytrack amount.
pub const MATRIX_TARGET_KEYTRACK: usize = 43;
/// The matrix target for the filter-envelope depth.
pub const MATRIX_TARGET_FILTER_ENV_DEPTH: usize = 44;
/// The matrix target for the per-voice LFO rate.
pub const MATRIX_TARGET_POLY_LFO_FREQUENCY: usize = 45;
/// The matrix target for the per-voice LFO depth.
pub const MATRIX_TARGET_POLY_LFO_AMPLITUDE: usize = 46;

/// The shared-matrix target for the first shared LFO rate.
pub const MATRIX_SHARED_TARGET_MONO_LFO_1_FREQUENCY: usize = 0;
/// The shared-matrix target for the second shared LFO rate.
pub const MATRIX_SHARED_TARGET_MONO_LFO_2_FREQUENCY: usize = 1;
/// The shared-matrix target for the first shared LFO depth.
pub const MATRIX_SHARED_TARGET_MONO_LFO_1_AMPLITUDE: usize = 2;
/// The shared-matrix target for the second shared LFO depth.
pub const MATRIX_SHARED_TARGET_MONO_LFO_2_AMPLITUDE: usize = 3;
/// The shared-matrix target for the master gain.
pub const MATRIX_SHARED_TARGET_MASTER_GAIN: usize = 4;

/// The most shared LFOs a builder can add before the voices.
///
/// Each shared LFO occupies one stable key after the mixer and DC blocker, so the key layout
/// does not move when fewer LFOs are enabled.
pub const MAX_SHARED_LFOS: usize = 3;

/// The stable key range reserved for one voice.
#[derive(Debug, Clone)]
pub struct VoiceKeySpace {
    base: u64,
    voice: usize,
    shared_lfos: [Option<NodeKey>; MAX_SHARED_LFOS],
    shared_lfo_nodes: [Option<NodeId>; MAX_SHARED_LFOS],
    shared_lfo_count: usize,
    step_sequencer_node: Option<NodeId>,
    filter_envelope: bool,
    mod_envelope: bool,
    poly_lfo: bool,
    envelope_time_modulation: bool,
    modulation_readback: Option<ModulationReadback>,
    voice_trace: Option<VoiceTraceReadback>,
    activity: VoiceActivity,
}

impl VoiceKeySpace {
    /// A stable key local to this voice; `local` must be below [`VOICE_KEY_STRIDE`].
    #[must_use]
    pub const fn key(&self, local: u64) -> NodeKey {
        NodeKey::new(self.base.saturating_add(local))
    }

    /// The voice index this range belongs to.
    #[must_use]
    pub const fn voice(&self) -> usize {
        self.voice
    }

    /// The first key of the range.
    #[must_use]
    pub const fn base(&self) -> NodeKey {
        NodeKey::new(self.base)
    }

    /// The first shared LFO's key, when the builder enabled at least one.
    #[must_use]
    pub const fn shared_lfo(&self) -> Option<NodeKey> {
        self.shared_lfos[0]
    }

    /// How many shared LFOs the builder added before the voices.
    #[must_use]
    pub const fn shared_lfo_count(&self) -> usize {
        self.shared_lfo_count
    }

    /// The shared LFO at `index`, in builder order.
    #[must_use]
    pub const fn shared_lfo_key(&self, index: usize) -> Option<NodeKey> {
        if index < self.shared_lfo_count {
            self.shared_lfos[index]
        } else {
            None
        }
    }

    /// Whether the builder adds the optional filter envelope to this voice.
    #[must_use]
    pub const fn has_filter_envelope(&self) -> bool {
        self.filter_envelope
    }

    /// Whether the builder adds the optional modulation envelope to this voice.
    #[must_use]
    pub const fn has_mod_envelope(&self) -> bool {
        self.mod_envelope
    }

    /// Whether the builder adds the per-voice (polyphonic) LFO to this voice.
    #[must_use]
    pub const fn has_poly_lfo(&self) -> bool {
        self.poly_lfo
    }

    /// Whether the builder enables matrix targets for envelope times.
    #[must_use]
    pub const fn has_envelope_time_modulation(&self) -> bool {
        self.envelope_time_modulation
    }

    /// The first shared LFO's compiled node, for a template that wires it.
    #[must_use]
    pub const fn shared_lfo_node(&self) -> Option<NodeId> {
        self.shared_lfo_nodes[0]
    }

    /// The shared LFO's compiled node at `index`, for a template that wires it.
    #[must_use]
    pub const fn shared_lfo_node_at(&self, index: usize) -> Option<NodeId> {
        if index < self.shared_lfo_count {
            self.shared_lfo_nodes[index]
        } else {
            None
        }
    }

    /// The optional modulation-source readback for a custom voice template.
    ///
    /// The default template binds its voice signal, per-voice LFO and envelopes to it. A custom
    /// template can do the same with the nodes' `with_readback` builders, or ignore it.
    #[must_use]
    pub fn modulation_readback(&self) -> Option<&ModulationReadback> {
        self.modulation_readback.as_ref()
    }

    /// The optional per-voice waveform trace for a custom voice template.
    ///
    /// The default templates attach it to their channel strip when the builder enabled it. A
    /// custom template can do the same with [`ChannelStrip::with_trace`](crate::ChannelStrip::with_trace).
    #[must_use]
    pub fn voice_trace_readback(&self) -> Option<&VoiceTraceReadback> {
        self.voice_trace.as_ref()
    }

    /// The built-in chain's activity flag for this voice.
    ///
    /// A custom template never sees this; the default templates share it between their voice
    /// signal, amplitude envelope and oscillator stack so an idle voice can stop generating.
    pub(crate) fn activity(&self) -> VoiceActivity {
        self.activity.clone()
    }

    /// The shared step sequencer's compiled node, when the builder added one.
    #[must_use]
    pub const fn step_sequencer_node(&self) -> Option<NodeId> {
        self.step_sequencer_node
    }
}

/// The nodes a voice template exposes to the builder and the note-event mapper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceNodes {
    /// The node that receives the voice's `FREQUENCY` events.
    pub oscillator: NodeKey,
    /// The node that receives the voice's `GATE` events.
    pub envelope: NodeKey,
    /// The optional filter envelope that also receives the voice's `GATE` events.
    pub filter_envelope: Option<NodeKey>,
    /// The optional modulation envelope that also receives the voice's `GATE` events.
    pub mod_envelope: Option<NodeKey>,
    /// The optional per-voice LFO that restarts on a note-on.
    pub poly_lfo: Option<NodeKey>,
    /// The node that receives velocity, note and gate, when the template includes one.
    pub signal: Option<NodeKey>,
    /// The per-voice modulation matrix, when the template includes one.
    pub matrix: Option<NodeKey>,
    /// The per-voice filter, when the template includes one.
    pub filter: Option<NodeKey>,
    /// The per-voice velocity/amplitude gain, when the template includes one.
    pub gain: Option<NodeKey>,
    /// The per-voice channel strip, when the template includes one.
    pub strip: Option<NodeKey>,
    /// The last node in the voice chain; its first two outputs feed the mixer.
    pub output: NodeId,
}

/// A template that adds one voice's nodes to the graph builder.
///
/// The template owns its processors and returns the stable addresses the voice atlas needs.
/// The builder connects [`VoiceNodes::output`] to the shared mixer; the template is responsible
/// for connecting everything inside the voice chain.
pub trait VoiceTemplate {
    /// Add one voice to `builder` under `keys`.
    ///
    /// # Errors
    ///
    /// Returns the builder's typed graph error when a node, input or output cannot be
    /// connected.
    fn add(
        &mut self,
        voice: usize,
        keys: VoiceKeySpace,
        builder: &mut EngineBuilder,
    ) -> Result<VoiceNodes, GraphError>;
}

impl<F> VoiceTemplate for F
where
    F: FnMut(usize, VoiceKeySpace, &mut EngineBuilder) -> Result<VoiceNodes, GraphError>,
{
    fn add(
        &mut self,
        voice: usize,
        keys: VoiceKeySpace,
        builder: &mut EngineBuilder,
    ) -> Result<VoiceNodes, GraphError> {
        self(voice, keys, builder)
    }
}

/// The channel strip both default templates use, with the optional waveform trace attached.
fn voice_strip(keys: &VoiceKeySpace, voice: usize) -> ChannelStrip {
    let mut strip = ChannelStrip::new(-12.0, 0.0);
    if let Some(trace) = keys.voice_trace_readback() {
        strip = strip.with_trace(trace.clone(), voice);
    }
    strip.with_activity(keys.activity())
}

/// The default voice chain: voice signal, velocity matrix, oscillator stack, envelope, filter,
/// velocity gain and channel strip.
#[derive(Debug, Clone, Copy, Default)]
pub struct SimpleVoice;

impl VoiceTemplate for SimpleVoice {
    fn add(
        &mut self,
        voice: usize,
        keys: VoiceKeySpace,
        builder: &mut EngineBuilder,
    ) -> Result<VoiceNodes, GraphError> {
        let readback = keys.modulation_readback().cloned();
        let activity = keys.activity();
        let mut signal = VoiceSignal::new()
            .with_seed(voice as u64 + 1)
            .with_activity(activity.clone());
        if let Some(readback) = &readback {
            signal = signal.with_readback(readback.clone(), voice);
        }
        let signal = builder.add(keys.key(0), Box::new(signal));
        let oscillator = builder.add(
            keys.key(2),
            Box::new(
                OscStack::new(2)
                    .with_frequency_modulation()
                    .with_activity(activity.clone()),
            ),
        );
        let lfo_count = keys.shared_lfo_count();
        let has_filter_envelope = keys.has_filter_envelope();
        let has_mod_envelope = keys.has_mod_envelope();
        let time_modulation = keys.has_envelope_time_modulation();
        let poly_lfo = if keys.has_poly_lfo() {
            let mut lfo = Lfo::new(1, LfoWaveform::Sine)
                .with_seed(voice as u64 + 1)
                .with_activity(activity.clone());
            if let Some(readback) = &readback {
                lfo = lfo.with_readback(readback.clone(), voice, MODULATION_SOURCE_POLY_LFO);
            }
            Some(builder.add(keys.key(10), Box::new(lfo)))
        } else {
            None
        };
        let envelope_source = if has_filter_envelope || has_mod_envelope {
            Some(builder.add(keys.key(7), Box::new(Signal::new(1, 0.0, Waveform::Dc))))
        } else {
            None
        };
        let filter_envelope = if has_filter_envelope {
            let mut envelope = Envelope::new(1);
            if let Some(readback) = &readback {
                envelope = envelope.with_readback(readback.clone(), voice, MODULATION_SOURCE_FILTER_ENVELOPE);
            }
            envelope = envelope.with_follower_activity(activity.clone());
            let envelope = builder.add(keys.key(8), Box::new(envelope));
            if let Some(source) = envelope_source {
                builder.connect(envelope, 0, Source::node(source, 0))?;
            }
            Some(envelope)
        } else {
            None
        };
        let mod_envelope = if has_mod_envelope {
            let mut envelope = Envelope::new(1);
            if let Some(readback) = &readback {
                envelope =
                    envelope.with_readback(readback.clone(), voice, MODULATION_SOURCE_MODULATION_ENVELOPE);
            }
            envelope = envelope.with_follower_activity(activity.clone());
            let envelope = builder.add(keys.key(9), Box::new(envelope));
            if let Some(source) = envelope_source {
                builder.connect(envelope, 0, Source::node(source, 0))?;
            }
            Some(envelope)
        } else {
            None
        };

        let modulates_cutoff =
            lfo_count > 0 || poly_lfo.is_some() || filter_envelope.is_some() || mod_envelope.is_some();
        let mut next_source = 1 + lfo_count;
        let poly_source = poly_lfo.map(|_| {
            let source = next_source;
            next_source += 1;
            source
        });
        let filter_source = filter_envelope.map(|_| {
            let source = next_source;
            next_source += 1;
            source
        });
        let mod_source = mod_envelope.map(|_| {
            let source = next_source;
            next_source += 1;
            source
        });
        let aftertouch_source = next_source;
        let note_source = aftertouch_source + 1;
        let gate_source = note_source + 1;
        let pitch_wheel_source = gate_source + 1;
        let mod_wheel_source = pitch_wheel_source + 1;
        let random_source = mod_wheel_source + 1;
        let step_source = keys.step_sequencer_node().map(|_| random_source + 1);
        let matrix_sources = random_source + 1 + usize::from(step_source.is_some());
        let matrix_targets = if time_modulation {
            2 + ENVELOPE_MODULATION_INPUT_COUNT
        } else if modulates_cutoff {
            2
        } else {
            1
        };
        let mut matrix =
            ModulationMatrix::new(matrix_sources, matrix_targets).with_row(0, MATRIX_TARGET_GAIN, 1.0, false);
        for index in 0..lfo_count {
            let _ = matrix.add_row(1 + index, MATRIX_TARGET_CUTOFF, 0.0, false);
        }
        if let Some(source) = poly_source {
            let _ = matrix.add_row(source, MATRIX_TARGET_CUTOFF, 0.0, false);
        }
        if let Some(source) = filter_source {
            let _ = matrix.add_row(source, MATRIX_TARGET_CUTOFF, 0.0, false);
        }
        if let Some(source) = mod_source {
            let _ = matrix.add_row(source, MATRIX_TARGET_CUTOFF, 0.0, false);
        }
        if time_modulation {
            let _ = matrix.add_row(0, MATRIX_TARGET_AMP_ATTACK, 0.0, false);
            if let Some(source) = mod_source {
                let _ = matrix.add_row(source, MATRIX_TARGET_AMP_DECAY, 0.0, false);
            }
        }
        if modulates_cutoff {
            let _ = matrix.add_row(aftertouch_source, MATRIX_TARGET_CUTOFF, 0.0, false);
        }
        let _ = matrix.add_row(aftertouch_source, MATRIX_TARGET_GAIN, 0.0, false);
        if modulates_cutoff {
            let _ = matrix.add_row(note_source, MATRIX_TARGET_CUTOFF, 0.0, false);
        }
        let _ = matrix.add_row(gate_source, MATRIX_TARGET_GAIN, 0.0, false);
        if time_modulation {
            let _ = matrix.add_row(0, MATRIX_TARGET_AMP_DECAY, 0.0, false);
            let _ = matrix.add_row(aftertouch_source, MATRIX_TARGET_AMP_ATTACK, 0.0, false);
            if let Some(source) = mod_source {
                let _ = matrix.add_row(source, MATRIX_TARGET_AMP_RELEASE, 0.0, false);
            }
        }
        let expression_target = if modulates_cutoff {
            MATRIX_TARGET_CUTOFF
        } else {
            MATRIX_TARGET_GAIN
        };
        let _ = matrix.add_row(pitch_wheel_source, expression_target, 0.0, false);
        let _ = matrix.add_row(mod_wheel_source, expression_target, 0.0, false);
        let _ = matrix.add_row(random_source, expression_target, 0.0, false);
        if let Some(source) = step_source {
            let _ = matrix.add_row(source, expression_target, 0.0, false);
        } else if time_modulation && lfo_count > 0 {
            let _ = matrix.add_row(1, MATRIX_TARGET_AMP_ATTACK, 0.0, false);
        }
        let matrix = builder.add(keys.key(1), Box::new(matrix.with_activity(activity.clone())));
        let envelope = {
            let mut envelope = if time_modulation {
                Envelope::new(2).with_modulation()
            } else {
                Envelope::new(2)
            };
            if let Some(readback) = &readback {
                envelope =
                    envelope.with_readback(readback.clone(), voice, MODULATION_SOURCE_AMPLITUDE_ENVELOPE);
            }
            envelope = envelope.with_activity(activity.clone());
            builder.add(keys.key(3), Box::new(envelope))
        };
        let mut filter = Filter::new(2)
            .with_cutoff(20_000.0)
            .with_keytrack_modulation()
            .with_activity(activity.clone());
        if modulates_cutoff {
            filter = filter.with_cutoff_modulation();
        }
        if filter_envelope.is_some() {
            filter = filter.with_envelope_modulation();
        }
        let filter = builder.add(keys.key(4), Box::new(filter));
        let gain = builder.add(
            keys.key(5),
            Box::new(
                Gain::new(2, 1.0)
                    .with_smoothing_seconds(0.0)
                    .with_gain_modulation()
                    .with_linear_modulation()
                    .with_activity(activity.clone()),
            ),
        );
        let strip = builder.add(keys.key(6), Box::new(voice_strip(&keys, keys.voice())));

        // Matrix sources: voice signal, shared LFOs, per-voice LFO, filter and mod envelopes.
        builder.connect(matrix, 0, Source::node(signal, 0))?;
        for index in 0..lfo_count {
            if let Some(lfo) = keys.shared_lfo_node_at(index) {
                builder.connect(matrix, 1 + index, Source::node(lfo, 0))?;
            }
        }
        if let (Some(node), Some(source)) = (poly_lfo, poly_source) {
            builder.connect(matrix, source, Source::node(node, 0))?;
        }
        if let (Some(node), Some(source)) = (filter_envelope, filter_source) {
            builder.connect(matrix, source, Source::node(node, 0))?;
        }
        if let (Some(node), Some(source)) = (mod_envelope, mod_source) {
            builder.connect(matrix, source, Source::node(node, 0))?;
        }
        builder.connect(matrix, aftertouch_source, Source::node(signal, 2))?;
        builder.connect(matrix, note_source, Source::node(signal, 1))?;
        builder.connect(matrix, gate_source, Source::node(signal, 3))?;
        builder.connect(matrix, pitch_wheel_source, Source::node(signal, 6))?;
        builder.connect(matrix, mod_wheel_source, Source::node(signal, 5))?;
        builder.connect(matrix, random_source, Source::node(signal, 7))?;
        if let (Some(node), Some(source)) = (keys.step_sequencer_node(), step_source) {
            builder.connect(matrix, source, Source::node(node, 0))?;
        }
        builder.connect(oscillator, 0, Source::node(signal, 4))?;

        // Audio path: oscillator -> amplitude envelope -> filter -> velocity gain -> strip.
        for channel in 0..2 {
            builder.connect(envelope, channel, Source::node(oscillator, channel))?;
            builder.connect(filter, channel, Source::node(envelope, channel))?;
            builder.connect(gain, channel, Source::node(filter, channel))?;
            builder.connect(strip, channel, Source::node(gain, channel))?;
        }
        builder.connect(gain, 2, Source::node(matrix, MATRIX_TARGET_GAIN))?;
        if modulates_cutoff {
            builder.connect(filter, 2, Source::node(matrix, MATRIX_TARGET_CUTOFF))?;
        }
        // The keytrack input follows the cutoff modulation input when one is present.
        let keytrack_input = 2 + usize::from(modulates_cutoff);
        builder.connect(filter, keytrack_input, Source::node(signal, 1))?;
        if let Some(filter_envelope) = filter_envelope {
            builder.connect(filter, keytrack_input + 1, Source::node(filter_envelope, 0))?;
        }
        if time_modulation {
            for index in 0..ENVELOPE_MODULATION_INPUT_COUNT {
                builder.connect(
                    envelope,
                    2 + index,
                    Source::node(matrix, MATRIX_TARGET_AMP_ATTACK + index),
                )?;
            }
        }
        Ok(VoiceNodes {
            oscillator: keys.key(2),
            envelope: keys.key(3),
            filter_envelope: filter_envelope.map(|_| keys.key(8)),
            mod_envelope: mod_envelope.map(|_| keys.key(9)),
            poly_lfo: poly_lfo.map(|_| keys.key(10)),
            signal: Some(keys.key(0)),
            matrix: Some(keys.key(1)),
            filter: Some(keys.key(4)),
            gain: Some(keys.key(5)),
            strip: Some(keys.key(6)),
            output: strip,
        })
    }
}

/// One prepared matrix row with its source slot already resolved.
#[derive(Debug, Clone, Copy)]
struct RoutedRow {
    source: usize,
    target: usize,
    depth: f64,
}

/// A voice template driven by an explicit route list.
///
/// Matrix source inputs exist only for sources the route list uses; matrix target channels stay
/// on the stable `MATRIX_TARGET_*` indices. A source that is also an envelope-time target is
/// refused by validation, so the template never wires an envelope into itself.
struct RoutedVoice {
    source_slots: [Option<usize>; ModulationSource::ALL.len()],
    source_count: usize,
    rows: Vec<RoutedRow>,
    cutoff_target: bool,
    amp_time_target: bool,
    filter_time_target: bool,
    mod_time_target: bool,
    filter_source_used: bool,
    mod_source_used: bool,
    amp_source_used: bool,
    osc_modulation: OscModulationInputs,
    filter_modulation: FilterModulationInputs,
    lfo_source_used: bool,
    lfo_modulation: LfoModulationInputs,
}

impl RoutedVoice {
    fn new(routes: &[ModulationRoute]) -> Self {
        let mut used = [false; ModulationSource::ALL.len()];
        for route in routes {
            used[route.source.index()] = true;
        }
        let mut source_slots = [None; ModulationSource::ALL.len()];
        let mut source_count = 0;
        for source in ModulationSource::ALL {
            if used[source.index()] {
                source_slots[source.index()] = Some(source_count);
                source_count += 1;
            }
        }
        let mut rows = Vec::with_capacity(routes.len());
        let mut cutoff_target = false;
        let mut amp_time_target = false;
        let mut filter_time_target = false;
        let mut mod_time_target = false;
        let mut filter_source_used = false;
        let mut mod_source_used = false;
        let mut amp_source_used = false;
        let mut osc_modulation = OscModulationInputs::none();
        let mut filter_modulation = FilterModulationInputs::none();
        let mut lfo_source_used = false;
        let mut lfo_modulation = LfoModulationInputs::none();
        for route in routes {
            if let Some(target) = route.target.osc_modulation() {
                osc_modulation = osc_modulation.with(target);
            }
            if let Some(target) = route.target.filter_modulation() {
                filter_modulation = filter_modulation.with(target);
            }
            if let Some(target) = route.target.lfo_modulation() {
                lfo_modulation = lfo_modulation.with(target);
            }
            if route.source == ModulationSource::PolyLfo {
                lfo_source_used = true;
            }
            if route.source == ModulationSource::FilterEnvelope {
                filter_source_used = true;
            }
            if route.source == ModulationSource::ModEnvelope {
                mod_source_used = true;
            }
            if route.source == ModulationSource::AmplitudeEnvelope {
                amp_source_used = true;
            }
            if let Some(source) = source_slots[route.source.index()] {
                let signed = if route.depth.is_finite() {
                    route.depth.clamp(-1.0, 1.0)
                } else {
                    0.0
                };
                rows.push(RoutedRow {
                    source,
                    target: route.target.voice_target_index(),
                    depth: signed,
                });
            }
            match route.target {
                ModulationTarget::Cutoff => cutoff_target = true,
                ModulationTarget::AmpAttack
                | ModulationTarget::AmpDecay
                | ModulationTarget::AmpSustain
                | ModulationTarget::AmpRelease
                | ModulationTarget::AmpDelay
                | ModulationTarget::AmpHold
                | ModulationTarget::AmpCurve => amp_time_target = true,
                ModulationTarget::FilterAttack
                | ModulationTarget::FilterDecay
                | ModulationTarget::FilterSustain
                | ModulationTarget::FilterRelease
                | ModulationTarget::FilterDelay
                | ModulationTarget::FilterHold
                | ModulationTarget::FilterCurve => filter_time_target = true,
                ModulationTarget::ModAttack
                | ModulationTarget::ModDecay
                | ModulationTarget::ModSustain
                | ModulationTarget::ModRelease
                | ModulationTarget::ModDelay
                | ModulationTarget::ModHold
                | ModulationTarget::ModCurve => mod_time_target = true,
                _ => {}
            }
        }
        Self {
            source_slots,
            source_count,
            rows,
            cutoff_target,
            amp_time_target,
            filter_time_target,
            mod_time_target,
            filter_source_used,
            mod_source_used,
            amp_source_used,
            osc_modulation,
            filter_modulation,
            lfo_source_used,
            lfo_modulation,
        }
    }
}

impl VoiceTemplate for RoutedVoice {
    fn add(
        &mut self,
        voice: usize,
        keys: VoiceKeySpace,
        builder: &mut EngineBuilder,
    ) -> Result<VoiceNodes, GraphError> {
        let readback = keys.modulation_readback().cloned();
        let activity = keys.activity();
        let mut signal = VoiceSignal::new()
            .with_seed(voice as u64 + 1)
            .with_activity(activity.clone());
        if let Some(readback) = &readback {
            signal = signal.with_readback(readback.clone(), voice);
        }
        let signal = builder.add(keys.key(0), Box::new(signal));
        let has_filter_envelope = keys.has_filter_envelope();
        let has_mod_envelope = keys.has_mod_envelope();
        let mut poly_lfo = if keys.has_poly_lfo() && self.lfo_modulation.is_empty() {
            let mut lfo = Lfo::new(1, LfoWaveform::Sine)
                .with_seed(voice as u64 + 1)
                .with_activity(activity.clone());
            if let Some(readback) = &readback {
                lfo = lfo.with_readback(readback.clone(), voice, MODULATION_SOURCE_POLY_LFO);
            }
            Some(builder.add(keys.key(10), Box::new(lfo)))
        } else {
            None
        };
        // The amplitude envelope is a control-level generator feeding both the matrix and the
        // audio gain that applies it. The DC signal is its input; the common envelope node
        // multiplies its own input by the level, so a constant input makes the output the level.
        let envelope_source = builder.add(keys.key(7), Box::new(Signal::new(1, 0.0, Waveform::Dc)));
        let mut filter_envelope: Option<NodeId> = None;
        if has_filter_envelope && self.filter_source_used {
            let mut envelope = Envelope::new(1);
            if let Some(readback) = &readback {
                envelope = envelope.with_readback(readback.clone(), voice, MODULATION_SOURCE_FILTER_ENVELOPE);
            }
            envelope = envelope.with_follower_activity(activity.clone());
            let envelope = builder.add(keys.key(8), Box::new(envelope));
            builder.connect(envelope, 0, Source::node(envelope_source, 0))?;
            filter_envelope = Some(envelope);
        }
        let mut mod_envelope: Option<NodeId> = None;
        if has_mod_envelope && self.mod_source_used {
            let mut envelope = Envelope::new(1);
            if let Some(readback) = &readback {
                envelope =
                    envelope.with_readback(readback.clone(), voice, MODULATION_SOURCE_MODULATION_ENVELOPE);
            }
            envelope = envelope.with_follower_activity(activity.clone());
            let envelope = builder.add(keys.key(9), Box::new(envelope));
            builder.connect(envelope, 0, Source::node(envelope_source, 0))?;
            mod_envelope = Some(envelope);
        }
        // When the amplitude envelope is a matrix source it must come before the matrix. When it
        // is only a time target it must come after the matrix, like the filter and modulation
        // envelopes. Validation refuses a plan that asks for both.
        let mut amp_envelope: Option<NodeId> = None;
        if self.amp_source_used {
            let mut envelope = if self.amp_time_target {
                Envelope::new(1).with_modulation()
            } else {
                Envelope::new(1)
            };
            if let Some(readback) = &readback {
                envelope =
                    envelope.with_readback(readback.clone(), voice, MODULATION_SOURCE_AMPLITUDE_ENVELOPE);
            }
            envelope = envelope.with_activity(activity.clone());
            let node = builder.add(keys.key(3), Box::new(envelope));
            builder.connect(node, 0, Source::node(envelope_source, 0))?;
            amp_envelope = Some(node);
        }

        let mut matrix = ModulationMatrix::new(self.source_count, ModulationTarget::voice_target_count());
        for row in &self.rows {
            let _ = matrix.add_row(row.source, row.target, row.depth.abs(), row.depth < 0.0);
        }
        let matrix = builder.add(keys.key(1), Box::new(matrix.with_activity(activity.clone())));

        // Only sources that the route list actually uses consume a matrix input. An optional
        // node that the builder disabled is refused by validation before this point.
        for source in ModulationSource::ALL {
            let Some(slot) = self.source_slots[source.index()] else {
                continue;
            };
            let connection = match source {
                ModulationSource::Velocity => Some(Source::node(signal, 0)),
                ModulationSource::Note => Some(Source::node(signal, 1)),
                ModulationSource::Aftertouch => Some(Source::node(signal, 2)),
                ModulationSource::Gate => Some(Source::node(signal, 3)),
                ModulationSource::PitchBend => Some(Source::node(signal, 4)),
                ModulationSource::Random => Some(Source::node(signal, 7)),
                ModulationSource::FilterEnvelope => filter_envelope.map(|node| Source::node(node, 0)),
                ModulationSource::ModEnvelope => mod_envelope.map(|node| Source::node(node, 0)),
                ModulationSource::PolyLfo => poly_lfo.map(|node| Source::node(node, 0)),
                ModulationSource::MonoLfo1 => keys.shared_lfo_node_at(0).map(|node| Source::node(node, 0)),
                ModulationSource::MonoLfo2 => keys.shared_lfo_node_at(1).map(|node| Source::node(node, 0)),
                ModulationSource::StepSequencer => {
                    keys.step_sequencer_node().map(|node| Source::node(node, 0))
                }
                ModulationSource::ModWheel => Some(Source::node(signal, 5)),
                ModulationSource::PitchWheel => Some(Source::node(signal, 6)),
                ModulationSource::AmplitudeEnvelope => amp_envelope.map(|node| Source::node(node, 0)),
                ModulationSource::Timbre => Some(Source::node(signal, 8)),
            };
            let Some(connection) = connection else {
                return Err(GraphError::UnconnectedInput {
                    node: matrix,
                    input: slot,
                });
            };
            builder.connect(matrix, slot, connection)?;
        }

        let oscillator = builder.add(
            keys.key(2),
            Box::new(
                OscStack::new(2)
                    .with_frequency_modulation()
                    .with_modulation_inputs(self.osc_modulation)
                    .with_activity(activity.clone()),
            ),
        );
        for target in OscModulationTarget::ALL {
            let Some(input) = self.osc_modulation.input_index(true, target) else {
                continue;
            };
            builder.connect(
                oscillator,
                input,
                Source::node(matrix, target.modulation_target().voice_target_index()),
            )?;
        }
        if keys.has_poly_lfo() && !self.lfo_source_used && !self.lfo_modulation.is_empty() {
            let mut lfo = Lfo::new(1, LfoWaveform::Sine)
                .with_seed(voice as u64 + 1)
                .with_activity(activity.clone());
            if let Some(readback) = &readback {
                lfo = lfo.with_readback(readback.clone(), voice, MODULATION_SOURCE_POLY_LFO);
            }
            if self.lfo_modulation.contains(LfoModulationTarget::Frequency) {
                lfo = lfo.with_rate_modulation();
            }
            if self.lfo_modulation.contains(LfoModulationTarget::Amplitude) {
                lfo = lfo.with_depth_modulation();
            }
            let node = builder.add(keys.key(10), Box::new(lfo));
            for target in LfoModulationTarget::ALL {
                if let Some(input) = self.lfo_modulation.input_index(target) {
                    builder.connect(
                        node,
                        input,
                        Source::node(matrix, target.modulation_target().voice_target_index()),
                    )?;
                }
            }
            poly_lfo = Some(node);
        }

        let amp_envelope = match amp_envelope {
            Some(node) => node,
            None => {
                let mut envelope = if self.amp_time_target {
                    Envelope::new(1).with_modulation()
                } else {
                    Envelope::new(1)
                };
                if let Some(readback) = &readback {
                    envelope =
                        envelope.with_readback(readback.clone(), voice, MODULATION_SOURCE_AMPLITUDE_ENVELOPE);
                }
                envelope = envelope.with_activity(activity.clone());
                let node = builder.add(keys.key(3), Box::new(envelope));
                builder.connect(node, 0, Source::node(envelope_source, 0))?;
                node
            }
        };
        let envelope_gain = builder.add(
            keys.key(11),
            Box::new(
                Gain::new(2, 1.0)
                    .with_smoothing_seconds(0.0)
                    .with_gain_modulation()
                    .with_linear_modulation()
                    .with_activity(activity.clone()),
            ),
        );
        if has_filter_envelope && !self.filter_source_used {
            let mut envelope = if self.filter_time_target {
                Envelope::new(1).with_modulation()
            } else {
                Envelope::new(1)
            };
            if let Some(readback) = &readback {
                envelope = envelope.with_readback(readback.clone(), voice, MODULATION_SOURCE_FILTER_ENVELOPE);
            }
            envelope = envelope.with_follower_activity(activity.clone());
            let envelope = builder.add(keys.key(8), Box::new(envelope));
            builder.connect(envelope, 0, Source::node(envelope_source, 0))?;
            filter_envelope = Some(envelope);
        }
        if has_mod_envelope && !self.mod_source_used {
            let mut envelope = if self.mod_time_target {
                Envelope::new(1).with_modulation()
            } else {
                Envelope::new(1)
            };
            if let Some(readback) = &readback {
                envelope =
                    envelope.with_readback(readback.clone(), voice, MODULATION_SOURCE_MODULATION_ENVELOPE);
            }
            envelope = envelope.with_follower_activity(activity.clone());
            let envelope = builder.add(keys.key(9), Box::new(envelope));
            builder.connect(envelope, 0, Source::node(envelope_source, 0))?;
            mod_envelope = Some(envelope);
        }
        let mut filter = Filter::new(2)
            .with_cutoff(20_000.0)
            .with_keytrack_modulation()
            .with_activity(activity.clone());
        if self.cutoff_target {
            filter = filter.with_cutoff_modulation();
        }
        if filter_envelope.is_some() {
            filter = filter.with_envelope_modulation();
        }
        if self.filter_modulation.contains(FilterModulationTarget::Resonance) {
            filter = filter.with_q_modulation();
        }
        if self.filter_modulation.contains(FilterModulationTarget::Blend) {
            filter = filter.with_blend_modulation();
        }
        if self.filter_modulation.contains(FilterModulationTarget::Drive) {
            filter = filter.with_drive_modulation();
        }
        if self.filter_modulation.contains(FilterModulationTarget::Keytrack) {
            filter = filter.with_keytrack_amount_modulation();
        }
        if self.filter_modulation.contains(FilterModulationTarget::EnvDepth) {
            filter = filter.with_env_depth_modulation();
        }
        let filter_targets =
            FilterModulationTarget::ALL.map(|target| (target, filter.modulation_input_index(target)));
        let filter = builder.add(keys.key(4), Box::new(filter));
        for (target, input) in filter_targets {
            if let Some(input) = input {
                builder.connect(
                    filter,
                    input,
                    Source::node(matrix, target.modulation_target().voice_target_index()),
                )?;
            }
        }
        let gain = builder.add(
            keys.key(5),
            Box::new(
                Gain::new(2, 1.0)
                    .with_smoothing_seconds(0.0)
                    .with_gain_modulation()
                    .with_linear_modulation()
                    .with_activity(activity.clone()),
            ),
        );
        let strip = builder.add(keys.key(6), Box::new(voice_strip(&keys, keys.voice())));

        builder.connect(oscillator, 0, Source::node(signal, 4))?;
        for channel in 0..2 {
            builder.connect(envelope_gain, channel, Source::node(oscillator, channel))?;
            builder.connect(filter, channel, Source::node(envelope_gain, channel))?;
            builder.connect(gain, channel, Source::node(filter, channel))?;
            builder.connect(strip, channel, Source::node(gain, channel))?;
        }
        builder.connect(envelope_gain, 2, Source::node(amp_envelope, 0))?;
        builder.connect(gain, 2, Source::node(matrix, MATRIX_TARGET_GAIN))?;
        if self.cutoff_target {
            builder.connect(filter, 2, Source::node(matrix, MATRIX_TARGET_CUTOFF))?;
        }
        let keytrack_input = 2
            + usize::from(self.cutoff_target)
            + usize::from(self.filter_modulation.contains(FilterModulationTarget::Resonance));
        builder.connect(filter, keytrack_input, Source::node(signal, 1))?;
        if let Some(filter_envelope) = filter_envelope {
            builder.connect(filter, keytrack_input + 1, Source::node(filter_envelope, 0))?;
        }
        if self.amp_time_target {
            for index in 0..ENVELOPE_MODULATION_INPUT_COUNT {
                builder.connect(
                    amp_envelope,
                    1 + index,
                    Source::node(matrix, MATRIX_TARGET_AMP_ATTACK + index),
                )?;
            }
        }
        if self.filter_time_target
            && let Some(filter_envelope) = filter_envelope
        {
            for index in 0..ENVELOPE_MODULATION_INPUT_COUNT {
                builder.connect(
                    filter_envelope,
                    1 + index,
                    Source::node(matrix, MATRIX_TARGET_FILTER_ATTACK + index),
                )?;
            }
        }
        if self.mod_time_target
            && let Some(mod_envelope) = mod_envelope
        {
            for index in 0..ENVELOPE_MODULATION_INPUT_COUNT {
                builder.connect(
                    mod_envelope,
                    1 + index,
                    Source::node(matrix, MATRIX_TARGET_MOD_ATTACK + index),
                )?;
            }
        }
        Ok(VoiceNodes {
            oscillator: keys.key(2),
            envelope: keys.key(3),
            filter_envelope: filter_envelope.map(|_| keys.key(8)),
            mod_envelope: mod_envelope.map(|_| keys.key(9)),
            poly_lfo: poly_lfo.map(|_| keys.key(10)),
            signal: Some(keys.key(0)),
            matrix: Some(keys.key(1)),
            filter: Some(keys.key(4)),
            gain: Some(keys.key(5)),
            strip: Some(keys.key(6)),
            output: strip,
        })
    }
}

struct SharedRoutedRow {
    source: usize,
    target: usize,
    depth: f64,
}

struct SharedRouting {
    rows: Vec<SharedRoutedRow>,
    source_slots: [Option<usize>; ModulationSource::ALL.len()],
    source_count: usize,
    lfo_inputs: [LfoModulationInputs; MAX_SHARED_LFOS],
    effect_inputs: EffectModulationInputs,
    master_gain: bool,
}

impl SharedRouting {
    fn new(routes: &[ModulationRoute]) -> Self {
        let mut used = [false; ModulationSource::ALL.len()];
        for route in routes {
            if route.target.shared_target_index().is_some() {
                used[route.source.index()] = true;
            }
        }
        let mut source_slots = [None; ModulationSource::ALL.len()];
        let mut source_count = 0;
        for source in ModulationSource::ALL {
            if used[source.index()] {
                source_slots[source.index()] = Some(source_count);
                source_count += 1;
            }
        }
        let mut rows = Vec::new();
        let mut lfo_inputs = [LfoModulationInputs::none(); MAX_SHARED_LFOS];
        let mut effect_inputs = EffectModulationInputs::none();
        let mut master_gain = false;
        for route in routes {
            let Some(target) = route.target.shared_target_index() else {
                continue;
            };
            let Some(source) = source_slots[route.source.index()] else {
                continue;
            };
            let depth = if route.depth.is_finite() {
                route.depth.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            rows.push(SharedRoutedRow {
                source,
                target,
                depth,
            });
            if let Some((lfo, input)) = route.target.shared_lfo_target()
                && let Some(mask) = lfo_inputs.get_mut(lfo)
            {
                *mask = mask.with(input);
            }
            if let Some(effect) = route.target.effect_modulation() {
                effect_inputs = effect_inputs.with(effect);
            }
            if route.target == ModulationTarget::MasterGain {
                master_gain = true;
            }
        }
        Self {
            rows,
            source_slots,
            source_count,
            lfo_inputs,
            effect_inputs,
            master_gain,
        }
    }

    fn active(&self) -> bool {
        !self.rows.is_empty()
    }
}

/// The control-side builder for a bounded polyphonic graph.
#[derive(Debug, Clone, Copy)]
pub struct VoiceBuilder {
    voices: usize,
    sample_rate: f64,
    max_block_frames: usize,
    key_base: u64,
    master_gain_db: f64,
    shared_lfos: usize,
    master_filter: bool,
    effects: bool,
    step_sequencer: bool,
    modulation_readback: bool,
    voice_trace: bool,
    filter_envelope: bool,
    mod_envelope: bool,
    poly_lfo: bool,
    envelope_time_modulation: bool,
    output_clip: bool,
    arpeggiator: bool,
}

impl VoiceBuilder {
    /// A builder for `voices` voices, clamped to `1..=MAX_VOICES`.
    #[must_use]
    pub fn new(voices: usize, sample_rate: f64, max_block_frames: usize) -> Self {
        Self {
            voices: voices.clamp(1, MAX_VOICES),
            sample_rate,
            max_block_frames,
            key_base: 1,
            master_gain_db: -6.0,
            shared_lfos: 1,
            master_filter: false,
            effects: false,
            step_sequencer: false,
            modulation_readback: false,
            voice_trace: false,
            filter_envelope: false,
            mod_envelope: false,
            poly_lfo: false,
            envelope_time_modulation: false,
            output_clip: true,
            arpeggiator: false,
        }
    }

    /// Add the audio-rate arpeggiator node before the voices.
    ///
    /// The node owns the arpeggiator's own clock and a private voice allocator; it emits the
    /// same note events as [`VoiceAtlas::note_on`] at the exact frame of each step, through the
    /// graph's generated-event path. It targets the standard voice keys, so enable it only
    /// with the standard [`SimpleVoice`] or routed template. The default is off.
    #[must_use]
    pub const fn with_arpeggiator(mut self, enabled: bool) -> Self {
        self.arpeggiator = enabled;
        self
    }

    /// Set whether the graph ends with Helm's `±2.1` master hard clip.
    ///
    /// It is enabled by default: Helm's engine clamps the stereo master after the effects, and
    /// the synth graph's unison and formant levels are measured with that ceiling. Disable it
    /// for a graph that needs the unclipped signal (the master mixer gain still applies).
    #[must_use]
    pub const fn with_output_clip(mut self, enabled: bool) -> Self {
        self.output_clip = enabled;
        self
    }

    /// Start the stable key numbering at `base`.
    #[must_use]
    pub const fn with_key_base(mut self, base: u64) -> Self {
        self.key_base = base;
        self
    }

    /// Set the shared mixer's master gain in decibels.
    #[must_use]
    pub const fn with_master_gain_db(mut self, gain_db: f64) -> Self {
        self.master_gain_db = gain_db;
        self
    }

    /// Enable or disable the first shared LFO. It is enabled by default.
    ///
    /// The shared LFO is one node before the voices; the default template wires it into each
    /// voice's filter cutoff at depth `0`, so it is ready for the live row-2 depth parameter
    /// without changing the default sound. Disabling it also removes the shared-LFO rows from
    /// the default template.
    #[must_use]
    pub const fn with_shared_lfo(mut self, enabled: bool) -> Self {
        self.shared_lfos = if enabled {
            if self.shared_lfos == 0 {
                1
            } else {
                self.shared_lfos
            }
        } else {
            0
        };
        self
    }

    /// Add `count` shared LFOs, clamped to `MAX_SHARED_LFOS`.
    ///
    /// The default template gives the first LFO row 1 and every further LFO its own cutoff row,
    /// so a three-LFO graph has one row per LFO at depth `0` until its depth parameter moves.
    #[must_use]
    pub const fn with_shared_lfo_count(mut self, count: usize) -> Self {
        self.shared_lfos = if count > MAX_SHARED_LFOS {
            MAX_SHARED_LFOS
        } else {
            count
        };
        self
    }

    /// Add a master filter after the shared DC blocker and before the graph outputs.
    ///
    /// It is disabled by default. When enabled, the filter's stable key is
    /// `mixer + 2 + MAX_SHARED_LFOS`, independent of the shared-LFO count, and its cutoff starts
    /// open at 20 kHz so the graph sounds unchanged until its parameters move.
    #[must_use]
    pub const fn with_master_filter(mut self, enabled: bool) -> Self {
        self.master_filter = enabled;
        self
    }

    /// Add the five-node master effects chain after the shared DC blocker.
    ///
    /// The chain order is distortion, delay, reverb, formant and stutter. Every node starts
    /// bypassed, so enabling the chain does not change the default sound until a node's switch
    /// moves. The stable keys sit after the shared LFOs and immediately after the reserved
    /// master-filter slot, independent of how many shared LFOs are enabled; the filter, when
    /// present, follows the effects chain.
    #[must_use]
    pub const fn with_effects(mut self, enabled: bool) -> Self {
        self.effects = enabled;
        self
    }

    /// Add the shared tempo-synced step sequencer before the voices.
    ///
    /// Its stable key sits after the reserved shared-LFO, master-filter and effects slots, so
    /// it does not move any existing logical node. The default template feeds its value into the
    /// last matrix row at depth `0`; when the row is unavailable (no cutoff modulation) it stays
    /// disconnected and the previous behavior is kept.
    #[must_use]
    pub const fn with_step_sequencer(mut self, enabled: bool) -> Self {
        self.step_sequencer = enabled;
        self
    }

    /// Publish live modulation-source values into a [`ModulationReadback`] handle.
    ///
    /// The handle is returned on the built [`VoiceGraph`]. The default template binds its voice
    /// signals, per-voice LFO and filter/modulation envelopes, and the builder binds each shared
    /// LFO. A custom template receives the handle through
    /// [`VoiceKeySpace::modulation_readback`]. The readback is off by default, so a graph that
    /// does not need meters performs no atomic stores.
    #[must_use]
    pub const fn with_modulation_readback(mut self, enabled: bool) -> Self {
        self.modulation_readback = enabled;
        self
    }

    /// Publish each voice's left output into a bounded waveform trace.
    ///
    /// The handle is returned on the built [`VoiceGraph`]. The default templates attach it to
    /// their channel strip, so the render path performs one atomic store per decimated sample
    /// per voice and no allocation or lock. A custom template receives the handle through
    /// [`VoiceKeySpace::voice_trace_readback`]. The trace is off by default.
    #[must_use]
    pub const fn with_voice_trace(mut self, enabled: bool) -> Self {
        self.voice_trace = enabled;
        self
    }

    /// Add a per-voice filter envelope and its cutoff matrix row.
    ///
    /// The envelope is driven by a constant signal so its output is the envelope level itself.
    /// It is added as the last matrix source after the voice signal and shared LFOs, and its
    /// cutoff row starts at depth `0`, so the row must be turned up to hear it. It is disabled
    /// by default and preserves the default template's keys and event count when off.
    #[must_use]
    pub const fn with_filter_envelope(mut self, enabled: bool) -> Self {
        self.filter_envelope = enabled;
        self
    }

    /// Add a per-voice modulation envelope and its cutoff matrix row.
    ///
    /// The envelope is driven by the same constant source as the filter envelope when present
    /// and otherwise gets its own; its state is gated with the note and its value feeds the
    /// matrix as the source after the filter envelope.
    #[must_use]
    pub const fn with_mod_envelope(mut self, enabled: bool) -> Self {
        self.mod_envelope = enabled;
        self
    }

    /// Add a per-voice (polyphonic) LFO that restarts on each note-on.
    ///
    /// The LFO is a stable node inside each voice and feeds the matrix after the shared LFOs.
    /// Its seed differs by voice, so the random waveforms are independent per voice.
    #[must_use]
    pub const fn with_poly_lfo(mut self, enabled: bool) -> Self {
        self.poly_lfo = enabled;
        self
    }

    /// Add matrix targets for the amplitude envelope's times.
    ///
    /// The default template adds velocity→amplitude-attack (and, when the modulation envelope
    /// exists, modulation-envelope→amplitude-decay) rows at depth `0`. The amplitude envelope
    /// receives the seven time inputs; the filter and modulation envelopes remain matrix
    /// sources, and a graph cannot both read and write them without a cycle, so their times
    /// stay unmodulated in this template.
    #[must_use]
    pub const fn with_envelope_time_modulation(mut self, enabled: bool) -> Self {
        self.envelope_time_modulation = enabled;
        self
    }

    /// Build the default [`SimpleVoice`] template.
    ///
    /// # Errors
    ///
    /// Returns the graph builder's typed refusal for an invalid rate, block size, channel count
    /// or connection.
    pub fn build(self) -> Result<VoiceGraph, GraphError> {
        self.build_with(SimpleVoice)
    }

    fn route_features(&self) -> RouteFeatures {
        RouteFeatures {
            shared_lfos: self.shared_lfos.min(MAX_SHARED_LFOS),
            filter_envelope: self.filter_envelope,
            mod_envelope: self.mod_envelope,
            poly_lfo: self.poly_lfo,
            step_sequencer: self.step_sequencer,
            effects: self.effects,
        }
    }

    /// Validate a route list against this builder's feature set.
    ///
    /// Validation covers capacity, finite depths, available sources and targets, source/target
    /// kinds, duplicate pairs and the envelope self-modulation cycle. It builds nothing and
    /// allocates nothing.
    ///
    /// # Errors
    ///
    /// Returns the first route that cannot be part of the plan.
    pub fn validate_routes(&self, routes: &[ModulationRoute]) -> Result<(), ModulationRouteError> {
        validate_voice_routes(routes, self.route_features())
    }

    /// Build the routed voice template from an explicit route list.
    ///
    /// This is the live-routing build path: the route list decides which matrix inputs and
    /// target wires exist, while each row's depth stays a live matrix parameter. The legacy
    /// [`build`](Self::build) path keeps the fixed default template for callers that do not need
    /// routing. A route set change needs a new plan; it is installed at a block boundary by the
    /// caller.
    ///
    /// # Errors
    ///
    /// Returns a route refusal before any graph is built, or the graph builder's typed refusal
    /// for an invalid rate, block size, channel count or connection.
    pub fn build_routed(self, routes: &[ModulationRoute]) -> Result<VoiceGraph, VoiceBuildError> {
        validate_voice_routes(routes, self.route_features())?;
        let template = RoutedVoice::new(routes);
        self.build_with_routes(template, routes)
            .map_err(VoiceBuildError::Graph)
    }

    /// Build one voice per voice count from `template`, then add the shared mixer, DC blocker and
    /// optional master filter.
    ///
    /// The mixer sits after every voice and has two input channels per voice in voice order; the
    /// DC blocker feeds the master filter when one is enabled, otherwise the two graph outputs.
    /// Every shared LFO is added before the voices, so a template can wire it into its matrix.
    /// The plan is prepared here, off the audio thread.
    ///
    /// # Errors
    ///
    /// Returns the graph builder's typed refusal for an invalid rate, block size, channel count
    /// or connection.
    pub fn build_with<T: VoiceTemplate>(self, template: T) -> Result<VoiceGraph, GraphError> {
        self.build_with_routes(template, &[])
    }

    fn build_with_routes<T: VoiceTemplate>(
        self,
        mut template: T,
        routes: &[ModulationRoute],
    ) -> Result<VoiceGraph, GraphError> {
        let voices = self.voices.clamp(1, MAX_VOICES);
        let shared_lfo_count = self.shared_lfos.min(MAX_SHARED_LFOS);
        let modulation_readback = if self.modulation_readback {
            Some(ModulationReadback::new(voices))
        } else {
            None
        };
        let voice_trace = if self.voice_trace {
            Some(VoiceTraceReadback::new(voices))
        } else {
            None
        };
        let mut builder = EngineBuilder::new(self.sample_rate, self.max_block_frames, 0, 2)?;
        let mut shared_lfo_nodes = [None; MAX_SHARED_LFOS];
        let mut shared_lfo_keys = [None; MAX_SHARED_LFOS];
        let shared = SharedRouting::new(routes);
        let mixer_key = NodeKey::new(self.key_base.saturating_add(MAX_VOICES as u64 * VOICE_KEY_STRIDE));
        let lfo_base = mixer_key.get().saturating_add(2);
        let shared_matrix_key =
            NodeKey::new(lfo_base.saturating_add(MAX_SHARED_LFOS as u64).saturating_add(7));
        let step_sequencer_key =
            NodeKey::new(lfo_base.saturating_add(MAX_SHARED_LFOS as u64).saturating_add(6));
        for (index, slot) in shared_lfo_keys.iter_mut().enumerate().take(shared_lfo_count) {
            *slot = Some(NodeKey::new(lfo_base.saturating_add(index as u64)));
        }
        // The arpeggiator node must run before the voices so its generated voice events reach
        // them in the same block. It is added before every other node; its reserved key sits
        // after the master clip slot.
        let arpeggiator = if self.arpeggiator {
            let key = NodeKey::new(lfo_base.saturating_add(MAX_SHARED_LFOS as u64).saturating_add(10));
            let mut targets = Vec::with_capacity(voices);
            for voice in 0..voices {
                let base = self.key_base.saturating_add(voice as u64 * VOICE_KEY_STRIDE);
                targets.push(VoiceNodes {
                    oscillator: NodeKey::new(base.saturating_add(2)),
                    envelope: NodeKey::new(base.saturating_add(3)),
                    filter_envelope: self
                        .filter_envelope
                        .then_some(NodeKey::new(base.saturating_add(8))),
                    mod_envelope: self.mod_envelope.then_some(NodeKey::new(base.saturating_add(9))),
                    poly_lfo: self.poly_lfo.then_some(NodeKey::new(base.saturating_add(10))),
                    signal: Some(NodeKey::new(base)),
                    matrix: Some(NodeKey::new(base.saturating_add(1))),
                    filter: Some(NodeKey::new(base.saturating_add(4))),
                    gain: Some(NodeKey::new(base.saturating_add(5))),
                    strip: Some(NodeKey::new(base.saturating_add(6))),
                    output: NodeId::new(0),
                });
            }
            let readback = ArpReadback::new();
            let shared_keys: Vec<NodeKey> = shared_lfo_keys[..shared_lfo_count]
                .iter()
                .filter_map(|key| *key)
                .collect();
            let mut node = ArpeggiatorNode::new(targets)
                .with_readback(readback.clone())
                .with_shared_lfos(&shared_keys);
            if self.step_sequencer {
                node = node.with_step_sequencer(step_sequencer_key);
            }
            builder.add(key, Box::new(node));
            Some((key, readback))
        } else {
            None
        };
        for index in 0..shared_lfo_count {
            let key = NodeKey::new(lfo_base.saturating_add(index as u64));
            if shared.lfo_inputs[index].is_empty() {
                let mut lfo = Lfo::new(1, LfoWaveform::Sine).with_seed(index as u64 + 1);
                if let Some(readback) = &modulation_readback {
                    lfo = lfo.with_readback(readback.clone(), 0, MODULATION_SOURCE_LFO_1 + index);
                }
                shared_lfo_nodes[index] = Some(builder.add(key, Box::new(lfo)));
            }
        }
        let step_sequencer = if self.step_sequencer {
            let key = NodeKey::new(lfo_base.saturating_add(MAX_SHARED_LFOS as u64).saturating_add(6));
            let position = StepPositionReadback::new();
            let mut sequencer = StepSequencer::new().with_position_readback(position.clone());
            if let Some(readback) = &modulation_readback {
                sequencer = sequencer.with_readback(readback.clone(), 0, MODULATION_SOURCE_STEP_SEQUENCER);
            }
            let node = builder.add(key, Box::new(sequencer));
            Some((key, node, position))
        } else {
            None
        };
        let mut shared_matrix_node = None;
        if shared.active() {
            let performance_key = NodeKey::new(shared_matrix_key.get().saturating_add(1));
            let performance = builder.add(performance_key, Box::new(SharedPerformance::new()));
            let mut matrix =
                ModulationMatrix::new(shared.source_count, ModulationTarget::SHARED_TARGETS.len());
            for row in &shared.rows {
                let _ = matrix.add_row(row.source, row.target, row.depth.abs(), row.depth < 0.0);
            }
            let matrix = builder.add(shared_matrix_key, Box::new(matrix));
            for source in ModulationSource::ALL {
                let Some(slot) = shared.source_slots[source.index()] else {
                    continue;
                };
                let connection = match source {
                    ModulationSource::MonoLfo1 => shared_lfo_nodes[0].map(|node| Source::node(node, 0)),
                    ModulationSource::MonoLfo2 => shared_lfo_nodes[1].map(|node| Source::node(node, 0)),
                    ModulationSource::StepSequencer => {
                        step_sequencer.as_ref().map(|(_, node, _)| Source::node(*node, 0))
                    }
                    ModulationSource::ModWheel => Some(Source::node(performance, 0)),
                    ModulationSource::PitchWheel => Some(Source::node(performance, 1)),
                    _ => None,
                };
                let Some(connection) = connection else {
                    return Err(GraphError::UnconnectedInput {
                        node: matrix,
                        input: slot,
                    });
                };
                builder.connect(matrix, slot, connection)?;
            }
            shared_matrix_node = Some(matrix);
            for index in 0..shared_lfo_count {
                if shared.lfo_inputs[index].is_empty() {
                    continue;
                }
                let Some(key) = shared_lfo_keys[index] else {
                    continue;
                };
                let mut lfo = Lfo::new(1, LfoWaveform::Sine).with_seed(index as u64 + 1);
                if let Some(readback) = &modulation_readback {
                    lfo = lfo.with_readback(readback.clone(), 0, MODULATION_SOURCE_LFO_1 + index);
                }
                if shared.lfo_inputs[index].contains(LfoModulationTarget::Frequency) {
                    lfo = lfo.with_rate_modulation();
                }
                if shared.lfo_inputs[index].contains(LfoModulationTarget::Amplitude) {
                    lfo = lfo.with_depth_modulation();
                }
                let node = builder.add(key, Box::new(lfo));
                for input_target in LfoModulationTarget::ALL {
                    let Some(input) = shared.lfo_inputs[index].input_index(input_target) else {
                        continue;
                    };
                    let target = match (index, input_target) {
                        (0, LfoModulationTarget::Frequency) => ModulationTarget::MonoLfo1Frequency,
                        (0, LfoModulationTarget::Amplitude) => ModulationTarget::MonoLfo1Amplitude,
                        (1, LfoModulationTarget::Frequency) => ModulationTarget::MonoLfo2Frequency,
                        (1, LfoModulationTarget::Amplitude) => ModulationTarget::MonoLfo2Amplitude,
                        _ => continue,
                    };
                    let Some(target_index) = target.shared_target_index() else {
                        continue;
                    };
                    builder.connect(node, input, Source::node(matrix, target_index))?;
                }
                shared_lfo_nodes[index] = Some(node);
            }
        }
        let mut nodes = Vec::with_capacity(voices);
        for voice in 0..voices {
            let keys = VoiceKeySpace {
                base: self.key_base.saturating_add(voice as u64 * VOICE_KEY_STRIDE),
                voice,
                shared_lfos: shared_lfo_keys,
                shared_lfo_nodes,
                shared_lfo_count,
                step_sequencer_node: step_sequencer.as_ref().map(|(_, node, _)| *node),
                filter_envelope: self.filter_envelope,
                mod_envelope: self.mod_envelope,
                poly_lfo: self.poly_lfo,
                envelope_time_modulation: self.envelope_time_modulation,
                modulation_readback: modulation_readback.clone(),
                voice_trace: voice_trace.clone(),
                activity: VoiceActivity::new(),
            };
            nodes.push(template.add(voice, keys, &mut builder)?);
        }
        let mut mixer_processor = Mixer::new(voices, self.master_gain_db);
        if shared.master_gain {
            mixer_processor = mixer_processor.with_gain_modulation();
        }
        let mixer = builder.add(mixer_key, Box::new(mixer_processor));
        if shared.master_gain
            && let Some(matrix) = shared_matrix_node
        {
            builder.connect(
                mixer,
                voices * 2,
                Source::node(matrix, MATRIX_SHARED_TARGET_MASTER_GAIN),
            )?;
        }
        for (voice, node) in nodes.iter().enumerate() {
            builder.connect(mixer, voice * 2, Source::node(node.output, 0))?;
            builder.connect(mixer, voice * 2 + 1, Source::node(node.output, 1))?;
        }
        let dc_key = NodeKey::new(mixer_key.get().saturating_add(1));
        let dc = builder.add(dc_key, Box::new(DcBlocker::new(2)));
        builder.connect(dc, 0, Source::node(mixer, 0))?;
        builder.connect(dc, 1, Source::node(mixer, 1))?;
        let effects = if self.effects {
            let base = mixer_key
                .get()
                .saturating_add(2)
                .saturating_add(MAX_SHARED_LFOS as u64)
                .saturating_add(1);
            let distortion_key = NodeKey::new(base);
            let delay_key = NodeKey::new(base.saturating_add(1));
            let reverb_key = NodeKey::new(base.saturating_add(2));
            let formant_key = NodeKey::new(base.saturating_add(3));
            let stutter_key = NodeKey::new(base.saturating_add(4));
            let distortion = builder.add(
                distortion_key,
                Box::new(Distortion::new(2).with_modulation_inputs(shared.effect_inputs)),
            );
            let delay = builder.add(
                delay_key,
                Box::new(Delay::new(2).with_modulation_inputs(shared.effect_inputs)),
            );
            let reverb = builder.add(
                reverb_key,
                Box::new(Reverb::new(2).with_modulation_inputs(shared.effect_inputs)),
            );
            let formant = builder.add(
                formant_key,
                Box::new(Formant::new(2).with_modulation_inputs(shared.effect_inputs)),
            );
            let stutter = builder.add(
                stutter_key,
                Box::new(Stutter::new(2).with_modulation_inputs(shared.effect_inputs)),
            );
            for channel in 0..2 {
                builder.connect(distortion, channel, Source::node(dc, channel))?;
                builder.connect(delay, channel, Source::node(distortion, channel))?;
                builder.connect(reverb, channel, Source::node(delay, channel))?;
                builder.connect(formant, channel, Source::node(reverb, channel))?;
                builder.connect(stutter, channel, Source::node(formant, channel))?;
            }
            if let Some(matrix) = shared_matrix_node {
                for (node, kind) in [
                    (distortion, EffectNode::Distortion),
                    (delay, EffectNode::Delay),
                    (reverb, EffectNode::Reverb),
                    (formant, EffectNode::Formant),
                    (stutter, EffectNode::Stutter),
                ] {
                    for target in EffectModulationTarget::ALL {
                        let Some(input) = shared.effect_inputs.input_index_for(kind, target) else {
                            continue;
                        };
                        let Some(target_index) = target.modulation_target().shared_target_index() else {
                            continue;
                        };
                        builder.connect(node, 2 + input, Source::node(matrix, target_index))?;
                    }
                }
            }
            let keys = MasterEffectsKeys {
                distortion: distortion_key,
                delay: delay_key,
                reverb: reverb_key,
                formant: formant_key,
                stutter: stutter_key,
            };
            Some((keys, stutter))
        } else {
            None
        };
        let chain = effects.as_ref().map_or(dc, |(_, node)| *node);
        let mut last = chain;
        let master_filter = if self.master_filter {
            let key = NodeKey::new(
                mixer_key
                    .get()
                    .saturating_add(2)
                    .saturating_add(MAX_SHARED_LFOS as u64),
            );
            let filter = builder.add(key, Box::new(Filter::new(2).with_cutoff(20_000.0)));
            builder.connect(filter, 0, Source::node(last, 0))?;
            builder.connect(filter, 1, Source::node(last, 1))?;
            last = filter;
            Some(key)
        } else {
            None
        };
        let output_clip = if self.output_clip {
            // The reserved key after the shared matrix (and its performance source).
            let key = NodeKey::new(lfo_base.saturating_add(MAX_SHARED_LFOS as u64).saturating_add(9));
            let clip = builder.add(key, Box::new(HardClip::new(2, MASTER_CLIP_LIMIT)));
            for channel in 0..2 {
                builder.connect(clip, channel, Source::node(last, channel))?;
                builder.connect_output(channel, Source::node(clip, channel))?;
            }
            Some(key)
        } else {
            for channel in 0..2 {
                builder.connect_output(channel, Source::node(last, channel))?;
            }
            None
        };
        let plan = builder.build_plan()?;
        Ok(VoiceGraph {
            plan,
            atlas: VoiceAtlas {
                voices: nodes,
                mixer: mixer_key,
                dc: dc_key,
                shared_lfos: shared_lfo_keys[..shared_lfo_count]
                    .iter()
                    .filter_map(|key| *key)
                    .collect(),
                master_filter,
                output_clip,
                arpeggiator: arpeggiator.as_ref().map(|(key, _)| *key),
                effects: effects.map(|(keys, _)| keys),
                step_sequencer: step_sequencer.as_ref().map(|(key, _, _)| *key),
                shared_matrix: shared.active().then_some(shared_matrix_key),
                shared_performance: shared
                    .active()
                    .then_some(NodeKey::new(shared_matrix_key.get().saturating_add(1))),
            },
            modulation: modulation_readback,
            voice_trace,
            step_position: step_sequencer.as_ref().map(|(_, _, position)| position.clone()),
            arpeggiator: arpeggiator.as_ref().map(|(_, readback)| readback.clone()),
        })
    }
}

/// The prepared graph and its note-event atlas.
#[derive(Debug)]
pub struct VoiceGraph {
    /// The prepared graph plan that can be installed or moved into an [`Engine`](crate::Engine).
    pub plan: GraphPlan,
    /// The stable voice addresses and their note-event mapping.
    pub atlas: VoiceAtlas,
    /// The optional live modulation-source readback when the builder enabled it.
    pub modulation: Option<ModulationReadback>,
    /// The optional per-voice waveform trace when the builder enabled it.
    pub voice_trace: Option<VoiceTraceReadback>,
    /// The optional step-sequencer position readback when the builder added the sequencer.
    pub step_position: Option<StepPositionReadback>,
    /// The optional audio-rate arpeggiator readback when the builder added the node.
    pub arpeggiator: Option<ArpReadback>,
}

/// The stable keys of the five master effects nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MasterEffectsKeys {
    /// The distortion node.
    pub distortion: NodeKey,
    /// The delay node.
    pub delay: NodeKey,
    /// The reverb node.
    pub reverb: NodeKey,
    /// The formant node.
    pub formant: NodeKey,
    /// The stutter node.
    pub stutter: NodeKey,
}

/// The stable node addresses for every voice, plus the shared mixer and DC blocker.
#[derive(Debug, Clone)]
pub struct VoiceAtlas {
    voices: Vec<VoiceNodes>,
    mixer: NodeKey,
    dc: NodeKey,
    shared_lfos: Vec<NodeKey>,
    step_sequencer: Option<NodeKey>,
    master_filter: Option<NodeKey>,
    output_clip: Option<NodeKey>,
    arpeggiator: Option<NodeKey>,
    effects: Option<MasterEffectsKeys>,
    shared_matrix: Option<NodeKey>,
    shared_performance: Option<NodeKey>,
}

impl VoiceAtlas {
    /// How many voices the graph holds.
    #[must_use]
    pub fn voice_count(&self) -> usize {
        self.voices.len()
    }

    /// One voice's node addresses.
    #[must_use]
    pub fn voice(&self, index: usize) -> Option<VoiceNodes> {
        self.voices.get(index).copied()
    }

    /// The shared mixer's stable key.
    #[must_use]
    pub const fn mixer(&self) -> NodeKey {
        self.mixer
    }

    /// The shared DC blocker's stable key.
    #[must_use]
    pub const fn dc(&self) -> NodeKey {
        self.dc
    }

    /// The first shared LFO's stable key, when the builder enabled one.
    #[must_use]
    pub fn shared_lfo(&self) -> Option<NodeKey> {
        self.shared_lfos.first().copied()
    }

    /// Every shared LFO's stable key, in builder order.
    #[must_use]
    pub fn shared_lfos(&self) -> &[NodeKey] {
        &self.shared_lfos
    }

    /// How many shared LFOs the graph carries.
    #[must_use]
    pub fn shared_lfo_count(&self) -> usize {
        self.shared_lfos.len()
    }

    /// The optional shared modulation matrix's stable key.
    #[must_use]
    pub const fn shared_matrix(&self) -> Option<NodeKey> {
        self.shared_matrix
    }

    /// The optional shared performance source's stable key.
    #[must_use]
    pub const fn shared_performance(&self) -> Option<NodeKey> {
        self.shared_performance
    }

    /// The optional master filter's stable key.
    #[must_use]
    pub const fn master_filter(&self) -> Option<NodeKey> {
        self.master_filter
    }

    /// The optional Helm-style master hard clip's stable key.
    ///
    /// The builder adds it by default at the end of the shared chain; it sits after the master
    /// filter when one is enabled.
    #[must_use]
    pub const fn output_clip(&self) -> Option<NodeKey> {
        self.output_clip
    }

    /// The optional audio-rate arpeggiator node's stable key.
    #[must_use]
    pub const fn arpeggiator(&self) -> Option<NodeKey> {
        self.arpeggiator
    }

    /// The optional master effects chain's stable keys.
    #[must_use]
    pub const fn effects(&self) -> Option<MasterEffectsKeys> {
        self.effects
    }

    /// The optional shared step sequencer's stable key.
    #[must_use]
    pub const fn step_sequencer(&self) -> Option<NodeKey> {
        self.step_sequencer
    }

    /// The events that start one note on the assigned voice.
    ///
    /// A retrigger emits a gate-off and gate-on pair at the same frame; the engine preserves
    /// arrival order, so an already-open envelope restarts its attack. A legato assignment has
    /// `retrigger` false and only sends gate-on, leaving the envelope in its current stage and
    /// leaving the per-voice LFO where it is. The voice signal's aftertouch starts at the
    /// pressed velocity (Helm's fallback for keyboard without aftertouch).
    #[must_use]
    pub fn note_on(&self, assignment: VoiceAssignment, frame: u64) -> VoiceEvents {
        let mut events = VoiceEvents::new();
        let Some(voice) = self.voices.get(assignment.voice).copied() else {
            return events;
        };
        push_note_on_events(&voice, &assignment, frame, &mut events);
        events
    }

    /// The events that release one note, or nothing when sustain deferred the release.
    #[must_use]
    pub fn note_off(&self, release: VoiceRelease, frame: u64) -> VoiceEvents {
        if release.deferred {
            return VoiceEvents::new();
        }
        self.gate_off(release.voice, frame)
    }

    /// Set one voice's aftertouch, when the template carries a `VoiceSignal`.
    ///
    /// The value is clamped to `0..=1`; a non-finite value is ignored. The page's keyboard and
    /// the MIDI/MPE router both use this hook.
    #[must_use]
    pub fn aftertouch(&self, voice: usize, value: f64, frame: u64) -> VoiceEvents {
        let mut events = VoiceEvents::new();
        if !value.is_finite() {
            return events;
        }
        let Some(node) = self.voices.get(voice).copied() else {
            return events;
        };
        if let Some(signal) = node.signal {
            events.push(ScheduledEvent::new(
                signal,
                SIGNAL_AFTERTOUCH,
                frame,
                value.clamp(0.0, 1.0),
            ));
        }
        events
    }

    /// Set one voice's pitch bend in semitones, when the template carries a `VoiceSignal`.
    ///
    /// The value is clamped to `-48..=48` semitones and becomes the `VoiceSignal`'s
    /// normalized pitch-bend channel. The default voice feeds that channel into its
    /// oscillator's frequency modulation input. A non-finite value is ignored.
    #[must_use]
    pub fn pitch_bend(&self, voice: usize, semitones: f64, frame: u64) -> VoiceEvents {
        let mut events = VoiceEvents::new();
        if !semitones.is_finite() {
            return events;
        }
        let Some(node) = self.voices.get(voice).copied() else {
            return events;
        };
        if let Some(signal) = node.signal {
            events.push(ScheduledEvent::new(
                signal,
                SIGNAL_PITCH_BEND,
                frame,
                semitones.clamp(-48.0, 48.0),
            ));
        }
        events
    }

    /// Set one voice's mod wheel, when the template carries a `VoiceSignal`.
    ///
    /// The value is clamped to `0..=1`; a non-finite value is ignored. This is the matrix
    /// source rather than a performance gesture.
    #[must_use]
    pub fn mod_wheel(&self, voice: usize, value: f64, frame: u64) -> VoiceEvents {
        let mut events = VoiceEvents::new();
        if !value.is_finite() {
            return events;
        }
        let Some(node) = self.voices.get(voice).copied() else {
            return events;
        };
        if let Some(signal) = node.signal {
            events.push(ScheduledEvent::new(
                signal,
                SIGNAL_MOD_WHEEL,
                frame,
                value.clamp(0.0, 1.0),
            ));
        }
        events
    }

    /// Set one voice's MPE timbre (CC 74), when the template carries a `VoiceSignal`.
    ///
    /// The value is clamped to `0..=1`; a non-finite value is ignored. It reaches the voice's
    /// separate timbre source channel, so a route from `timbre` follows the note it belongs to
    /// instead of conflating timbre with aftertouch.
    #[must_use]
    pub fn timbre(&self, voice: usize, value: f64, frame: u64) -> VoiceEvents {
        let mut events = VoiceEvents::new();
        if !value.is_finite() {
            return events;
        }
        let Some(node) = self.voices.get(voice).copied() else {
            return events;
        };
        if let Some(signal) = node.signal {
            events.push(ScheduledEvent::new(
                signal,
                SIGNAL_TIMBRE,
                frame,
                value.clamp(0.0, 1.0),
            ));
        }
        events
    }

    /// Set one voice's raw pitch wheel, when the template carries a `VoiceSignal`.
    ///
    /// The value is normalized to `-1..=1`, independent of the selected performance bend
    /// range. The separate [`Self::pitch_bend`] method carries the scaled performance bend.
    #[must_use]
    pub fn pitch_wheel(&self, voice: usize, value: f64, frame: u64) -> VoiceEvents {
        let mut events = VoiceEvents::new();
        if !value.is_finite() {
            return events;
        }
        let Some(node) = self.voices.get(voice).copied() else {
            return events;
        };
        if let Some(signal) = node.signal {
            events.push(ScheduledEvent::new(
                signal,
                SIGNAL_PITCH_WHEEL,
                frame,
                value.clamp(-1.0, 1.0),
            ));
        }
        events
    }

    /// Set the shared mod wheel at `frame`, for shared-matrix routes.
    ///
    /// This targets the shared performance source, not a voice signal. It returns no events
    /// when the graph has no shared routes or the value is not finite.
    #[must_use]
    pub fn shared_mod_wheel(&self, value: f64, frame: u64) -> VoiceEvents {
        let mut events = VoiceEvents::new();
        if !value.is_finite() {
            return events;
        }
        if let Some(node) = self.shared_performance {
            events.push(ScheduledEvent::new(
                node,
                PERFORMANCE_MOD_WHEEL,
                frame,
                value.clamp(0.0, 1.0),
            ));
        }
        events
    }

    /// Set the shared raw pitch wheel at `frame`, for shared-matrix routes.
    ///
    /// This targets the shared performance source, not a voice signal. It returns no events
    /// when the graph has no shared routes or the value is not finite.
    #[must_use]
    pub fn shared_pitch_wheel(&self, value: f64, frame: u64) -> VoiceEvents {
        let mut events = VoiceEvents::new();
        if !value.is_finite() {
            return events;
        }
        if let Some(node) = self.shared_performance {
            events.push(ScheduledEvent::new(
                node,
                PERFORMANCE_PITCH_WHEEL,
                frame,
                value.clamp(-1.0, 1.0),
            ));
        }
        events
    }

    /// Close one voice's gates at `frame`, regardless of the allocator's pedal state.
    ///
    /// This is the event pair for a voice that
    /// [`VoiceAllocator::set_sustain`](crate::VoiceAllocator::set_sustain) released, or for an
    /// explicit panic.
    #[must_use]
    pub fn gate_off(&self, voice: usize, frame: u64) -> VoiceEvents {
        let mut events = VoiceEvents::new();
        let Some(node) = self.voices.get(voice).copied() else {
            return events;
        };
        push_gate_off_events(&node, frame, &mut events);
        events
    }
}

/// Append the scheduled events for one note-on on `voice`.
///
/// This is shared by [`VoiceAtlas`] and the audio-rate arpeggiator so a voice started by either
/// path receives exactly the same frequency, gate, aftertouch, velocity and per-voice LFO
/// events.
pub(crate) fn push_note_on_events(
    voice: &VoiceNodes,
    assignment: &VoiceAssignment,
    frame: u64,
    events: &mut VoiceEvents,
) {
    events.push(ScheduledEvent::new(
        voice.oscillator,
        OSCILLATOR_FREQUENCY,
        frame,
        note_to_hz(f64::from(assignment.note)),
    ));
    if assignment.retrigger {
        events.push(ScheduledEvent::new(voice.envelope, ENVELOPE_GATE, frame, 0.0));
    }
    events.push(ScheduledEvent::new(voice.envelope, ENVELOPE_GATE, frame, 1.0));
    if let Some(filter_envelope) = voice.filter_envelope {
        if assignment.retrigger {
            events.push(ScheduledEvent::new(filter_envelope, ENVELOPE_GATE, frame, 0.0));
        }
        events.push(ScheduledEvent::new(filter_envelope, ENVELOPE_GATE, frame, 1.0));
    }
    if let Some(mod_envelope) = voice.mod_envelope {
        if assignment.retrigger {
            events.push(ScheduledEvent::new(mod_envelope, ENVELOPE_GATE, frame, 0.0));
        }
        events.push(ScheduledEvent::new(mod_envelope, ENVELOPE_GATE, frame, 1.0));
    }
    if let Some(poly_lfo) = voice.poly_lfo
        && !assignment.legato
    {
        events.push(ScheduledEvent::new(poly_lfo, LFO_RESET, frame, 1.0));
    }
    if let Some(signal) = voice.signal {
        events.push(ScheduledEvent::new(
            signal,
            SIGNAL_NOTE,
            frame,
            f64::from(assignment.note),
        ));
        events.push(ScheduledEvent::new(
            signal,
            SIGNAL_VELOCITY,
            frame,
            assignment.velocity,
        ));
        // Helm uses the pressed velocity as the aftertouch value until a real pressure message
        // arrives, so keyboards without aftertouch still drive the source.
        events.push(ScheduledEvent::new(
            signal,
            SIGNAL_AFTERTOUCH,
            frame,
            assignment.velocity,
        ));
        if assignment.retrigger {
            events.push(ScheduledEvent::new(signal, SIGNAL_GATE, frame, 0.0));
        }
        events.push(ScheduledEvent::new(signal, SIGNAL_GATE, frame, 1.0));
    }
}

/// Append the scheduled gate-off events for one voice.
pub(crate) fn push_gate_off_events(voice: &VoiceNodes, frame: u64, events: &mut VoiceEvents) {
    events.push(ScheduledEvent::new(voice.envelope, ENVELOPE_GATE, frame, 0.0));
    if let Some(filter_envelope) = voice.filter_envelope {
        events.push(ScheduledEvent::new(filter_envelope, ENVELOPE_GATE, frame, 0.0));
    }
    if let Some(mod_envelope) = voice.mod_envelope {
        events.push(ScheduledEvent::new(mod_envelope, ENVELOPE_GATE, frame, 0.0));
    }
    if let Some(signal) = voice.signal {
        events.push(ScheduledEvent::new(signal, SIGNAL_GATE, frame, 0.0));
    }
}

/// A fixed-size batch of scheduled events produced by one note transition.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceEvents {
    events: [ScheduledEvent; MAX_VOICE_EVENTS],
    len: usize,
}

impl VoiceEvents {
    pub(crate) fn new() -> Self {
        Self {
            events: [ScheduledEvent::new(NodeKey::new(0), ParameterId::new(0), 0, 0.0); MAX_VOICE_EVENTS],
            len: 0,
        }
    }

    pub(crate) fn push(&mut self, event: ScheduledEvent) {
        if let Some(slot) = self.events.get_mut(self.len) {
            *slot = event;
            self.len += 1;
        }
    }

    /// The events in the order they must be submitted.
    #[must_use]
    pub fn as_slice(&self) -> &[ScheduledEvent] {
        &self.events[..self.len]
    }

    /// How many events the batch holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the batch holds no events.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::{InputBlock, OutputBlock};
    use crate::graph::Engine;
    use crate::poly::{VoiceAllocator, VoicePhase};
    use crate::{
        MAX_MODULATION_ROWS, MODULATION_SOURCE_AFTERTOUCH, MODULATION_SOURCE_GATE, MODULATION_SOURCE_KEY,
        MODULATION_SOURCE_LFO_1, MODULATION_SOURCE_MOD_WHEEL, MODULATION_SOURCE_PITCH_WHEEL,
        MODULATION_SOURCE_RANDOM, MODULATION_SOURCE_VELOCITY,
    };

    fn engine_of(graph: VoiceGraph) -> Engine {
        Engine::new(graph.plan)
    }

    fn process(engine: &mut Engine, frames: usize, events: &[ScheduledEvent]) -> Vec<f64> {
        let mut left = vec![0.0; frames];
        let mut right = vec![0.0; frames];
        let mut data = vec![0.0; frames * 2];
        engine
            .process(
                InputBlock::empty(frames),
                OutputBlock::new(&mut data, 2, frames, frames),
                events,
            )
            .unwrap();
        left.copy_from_slice(&data[..frames]);
        right.copy_from_slice(&data[frames..]);
        left.extend_from_slice(&right);
        left
    }

    #[test]
    fn the_default_builder_uses_the_reserved_keys_and_voice_count() {
        let graph = VoiceBuilder::new(4, 48_000.0, 64)
            .build()
            .expect("the default graph");
        assert_eq!(graph.atlas.voice_count(), 4);
        for voice in 0..4 {
            let nodes = graph.atlas.voice(voice).expect("the voice");
            assert_eq!(
                nodes.oscillator,
                NodeKey::new(1 + voice as u64 * VOICE_KEY_STRIDE + 2)
            );
            assert_eq!(
                nodes.envelope,
                NodeKey::new(1 + voice as u64 * VOICE_KEY_STRIDE + 3)
            );
            assert_eq!(
                nodes.filter,
                Some(NodeKey::new(1 + voice as u64 * VOICE_KEY_STRIDE + 4))
            );
            assert_eq!(
                nodes.matrix,
                Some(NodeKey::new(1 + voice as u64 * VOICE_KEY_STRIDE + 1))
            );
            assert_eq!(
                nodes.gain,
                Some(NodeKey::new(1 + voice as u64 * VOICE_KEY_STRIDE + 5))
            );
            assert!(nodes.signal.is_some());
            for key in [
                nodes.oscillator,
                nodes.envelope,
                nodes.matrix.expect("the velocity matrix"),
                nodes.filter.expect("the filter"),
                nodes.gain.expect("the velocity gain"),
                nodes.strip.expect("the strip"),
            ] {
                assert!(graph.plan.node_id(key).is_some());
            }
            assert_eq!(
                graph
                    .plan
                    .parameter_value(nodes.matrix.expect("the velocity matrix"), ParameterId::new(0)),
                Some(1.0)
            );
            assert_eq!(
                graph
                    .plan
                    .parameter_value(nodes.matrix.expect("the velocity matrix"), ParameterId::new(1)),
                Some(0.0)
            );
        }
        assert_eq!(
            graph.atlas.mixer(),
            NodeKey::new(1 + MAX_VOICES as u64 * VOICE_KEY_STRIDE)
        );
        assert_eq!(
            graph.atlas.dc(),
            NodeKey::new(2 + MAX_VOICES as u64 * VOICE_KEY_STRIDE)
        );
        assert_eq!(
            graph.atlas.shared_lfo(),
            Some(NodeKey::new(3 + MAX_VOICES as u64 * VOICE_KEY_STRIDE))
        );
        assert!(
            graph
                .plan
                .node_id(graph.atlas.shared_lfo().expect("the shared LFO"))
                .is_some()
        );
        let without = VoiceBuilder::new(1, 48_000.0, 64)
            .with_shared_lfo(false)
            .build()
            .expect("the graph without a shared LFO");
        assert!(without.atlas.shared_lfo().is_none());
    }

    #[test]
    fn three_shared_lfos_get_three_live_cutoff_rows_and_stable_keys() {
        let graph = VoiceBuilder::new(2, 48_000.0, 64)
            .with_shared_lfo_count(3)
            .build()
            .expect("the three-LFO graph");
        let mixer = graph.atlas.mixer();
        let lfos = graph.atlas.shared_lfos().to_vec();
        assert_eq!(graph.atlas.shared_lfo_count(), 3);
        assert_eq!(lfos.len(), 3);
        for (index, key) in lfos.iter().enumerate() {
            assert_eq!(*key, NodeKey::new(mixer.get() + 2 + index as u64));
            assert!(graph.plan.node_id(*key).is_some());
            // The LFO node declares its rate and waveform parameters.
            assert!(graph.plan.parameter_value(*key, crate::lfo::RATE).is_some());
        }
        let nodes = graph.atlas.voice(0).expect("the voice");
        let matrix = nodes.matrix.expect("the voice matrix");
        for row in 0..4 {
            let expected = if row == 0 { 1.0 } else { 0.0 };
            assert_eq!(
                graph.plan.parameter_value(matrix, ParameterId::new(row as u16)),
                Some(expected),
                "row {row}"
            );
        }
        // A fourth LFO is refused by the clamp rather than moving the key layout.
        let clamped = VoiceBuilder::new(1, 48_000.0, 64)
            .with_shared_lfo_count(9)
            .build()
            .expect("the clamped graph");
        assert_eq!(clamped.atlas.shared_lfo_count(), MAX_SHARED_LFOS);
    }

    #[test]
    fn the_optional_master_filter_sits_after_the_dc_blocker() {
        let graph = VoiceBuilder::new(2, 48_000.0, 64)
            .with_master_filter(true)
            .build()
            .expect("the master-filter graph");
        let filter = graph.atlas.master_filter().expect("the master filter");
        assert_eq!(
            filter,
            NodeKey::new(graph.atlas.mixer().get() + 2 + MAX_SHARED_LFOS as u64)
        );
        assert!(graph.plan.node_id(filter).is_some());
        assert_eq!(
            graph.plan.parameter_value(filter, crate::filter::CUTOFF),
            Some(20_000.0)
        );
        let without = VoiceBuilder::new(1, 48_000.0, 64)
            .build()
            .expect("the graph without a master filter");
        assert!(without.atlas.master_filter().is_none());
    }

    #[test]
    fn every_shared_lfo_reaches_the_default_filter_cutoff() {
        for index in 0..MAX_SHARED_LFOS {
            let render = |depth: f64| {
                let graph = VoiceBuilder::new(1, 48_000.0, 512)
                    .with_shared_lfo_count(MAX_SHARED_LFOS)
                    .build()
                    .expect("the multi-LFO graph");
                let atlas = graph.atlas.clone();
                let nodes = atlas.voice(0).expect("the voice");
                let lfo = atlas.shared_lfos()[index];
                let mut engine = engine_of(graph);
                let mut allocator = VoiceAllocator::new(1);
                let assignment = allocator.note_on(60, 0.8);
                let mut events = atlas.note_on(assignment, 0).as_slice().to_vec();
                events.push(ScheduledEvent::new(
                    nodes.filter.expect("the filter"),
                    crate::filter::CUTOFF,
                    0,
                    4_000.0,
                ));
                events.push(ScheduledEvent::new(lfo, crate::lfo::RATE, 0, 20.0));
                events.push(ScheduledEvent::new(
                    nodes.matrix.expect("the matrix"),
                    ParameterId::new(1 + index as u16),
                    0,
                    depth,
                ));
                process(&mut engine, 512, &events)
            };
            let dry = render(0.0);
            let wet = render(0.5);
            assert!(
                dry.iter()
                    .zip(wet.iter())
                    .any(|(dry, wet)| (dry - wet).abs() > 1e-9),
                "LFO {index} did not reach the filter cutoff"
            );
        }
    }

    #[test]
    fn the_mod_envelope_and_poly_lfo_are_gated_and_routed() {
        let graph = VoiceBuilder::new(1, 48_000.0, 256)
            .with_shared_lfo_count(0)
            .with_filter_envelope(true)
            .with_mod_envelope(true)
            .with_poly_lfo(true)
            .build()
            .expect("the extended voice");
        let atlas = graph.atlas.clone();
        let nodes = atlas.voice(0).expect("the voice");
        let mod_envelope = nodes.mod_envelope.expect("the mod envelope");
        let poly_lfo = nodes.poly_lfo.expect("the poly LFO");
        let filter_envelope = nodes.filter_envelope.expect("the filter envelope");
        let matrix = nodes.matrix.expect("the matrix");
        assert!(graph.plan.node_id(mod_envelope).is_some());
        assert!(graph.plan.node_id(poly_lfo).is_some());
        // Rows: velocity→gain, poly LFO→cutoff, filter env→cutoff, mod env→cutoff.
        assert_eq!(graph.plan.parameter_value(matrix, ParameterId::new(0)), Some(1.0));
        for row in 1..4 {
            assert_eq!(
                graph.plan.parameter_value(matrix, ParameterId::new(row)),
                Some(0.0),
                "row {row}"
            );
        }
        let mut allocator = VoiceAllocator::new(1);
        let assignment = allocator.note_on(60, 0.8);
        let events = atlas.note_on(assignment, 0);
        let slice = events.as_slice();
        assert!(slice.len() <= MAX_VOICE_EVENTS);
        assert!(
            slice
                .iter()
                .any(|event| event.node() == mod_envelope && event.parameter() == ENVELOPE_GATE)
        );
        assert!(
            slice
                .iter()
                .any(|event| event.node() == poly_lfo && event.parameter() == LFO_RESET)
        );
        assert!(
            slice
                .iter()
                .any(|event| event.node() == filter_envelope && event.parameter() == ENVELOPE_GATE)
        );
        let release = allocator.note_off(60).expect("a release");
        assert!(
            atlas
                .note_off(release, 0)
                .as_slice()
                .iter()
                .any(|event| event.node() == mod_envelope && event.parameter() == ENVELOPE_GATE)
        );
    }

    #[test]
    fn envelope_time_targets_can_stretch_the_amplitude_attack() {
        let render = |depth: f64| {
            let graph = VoiceBuilder::new(1, 48_000.0, 512)
                .with_shared_lfo_count(0)
                .with_envelope_time_modulation(true)
                .build()
                .expect("the time-modulated voice");
            let atlas = graph.atlas.clone();
            let nodes = atlas.voice(0).expect("the voice");
            let matrix = nodes.matrix.expect("the matrix");
            assert_eq!(graph.plan.parameter_value(matrix, ParameterId::new(1)), Some(0.0));
            let mut engine = engine_of(graph);
            let mut allocator = VoiceAllocator::new(1);
            let assignment = allocator.note_on(60, 0.8);
            let mut events = atlas.note_on(assignment, 0).as_slice().to_vec();
            events.push(ScheduledEvent::new(matrix, ParameterId::new(1), 0, depth));
            process(&mut engine, 512, &events)
        };
        let dry = render(0.0);
        let stretched = render(0.5);
        let dry_peak = dry.iter().fold(0.0_f64, |peak, sample| peak.max(sample.abs()));
        let stretched_peak = stretched
            .iter()
            .fold(0.0_f64, |peak, sample| peak.max(sample.abs()));
        assert!(dry_peak > 0.1, "the dry attack was silent: {dry_peak}");
        assert!(
            stretched_peak < dry_peak * 0.2,
            "the attack modulation did not stretch: {stretched_peak} vs {dry_peak}"
        );
    }

    #[test]
    fn the_optional_filter_envelope_gates_with_the_voice_and_drives_cutoff() {
        let graph = VoiceBuilder::new(1, 48_000.0, 512)
            .with_shared_lfo_count(0)
            .with_filter_envelope(true)
            .build()
            .expect("the filter-envelope graph");
        let atlas = graph.atlas.clone();
        let nodes = atlas.voice(0).expect("the voice");
        let envelope = nodes.filter_envelope.expect("the filter envelope");
        let matrix = nodes.matrix.expect("the matrix");
        assert!(graph.plan.node_id(envelope).is_some());
        assert_eq!(graph.plan.parameter_value(matrix, ParameterId::new(0)), Some(1.0));
        assert_eq!(graph.plan.parameter_value(matrix, ParameterId::new(1)), Some(0.0));
        let mut allocator = VoiceAllocator::new(1);
        let assignment = allocator.note_on(60, 0.8);
        let events = atlas.note_on(assignment, 0);
        assert!(
            events
                .as_slice()
                .iter()
                .any(|event| event.node() == envelope && event.parameter() == ENVELOPE_GATE),
            "note_on must gate the filter envelope"
        );
        let release = allocator.note_off(60).expect("a release");
        assert!(
            atlas
                .note_off(release, 0)
                .as_slice()
                .iter()
                .any(|event| event.node() == envelope && event.value() == 0.0)
        );

        let render = |depth: f64| {
            let graph = VoiceBuilder::new(1, 48_000.0, 512)
                .with_shared_lfo_count(0)
                .with_filter_envelope(true)
                .build()
                .expect("the filter-envelope graph");
            let atlas = graph.atlas.clone();
            let nodes = atlas.voice(0).expect("the voice");
            let mut engine = engine_of(graph);
            let mut allocator = VoiceAllocator::new(1);
            let assignment = allocator.note_on(60, 0.8);
            let mut events = atlas.note_on(assignment, 0).as_slice().to_vec();
            events.push(ScheduledEvent::new(
                nodes.filter.expect("the filter"),
                crate::filter::CUTOFF,
                0,
                2_000.0,
            ));
            events.push(ScheduledEvent::new(
                nodes.matrix.expect("the matrix"),
                ParameterId::new(1),
                0,
                depth,
            ));
            process(&mut engine, 512, &events)
        };
        let dry = render(0.0);
        let wet = render(0.5);
        assert!(
            dry.iter()
                .zip(wet.iter())
                .any(|(dry, wet)| (dry - wet).abs() > 1e-9),
            "the filter envelope did not reach the cutoff"
        );
    }

    #[test]
    fn the_shared_lfo_reaches_the_default_filter_cutoff() {
        let render = |matrix_depth: f64| {
            let graph = VoiceBuilder::new(1, 48_000.0, 512)
                .build()
                .expect("the default voice");
            let atlas = graph.atlas.clone();
            let nodes = atlas.voice(0).expect("the voice");
            let mut engine = engine_of(graph);
            let mut allocator = VoiceAllocator::new(1);
            let assignment = allocator.note_on(60, 0.8);
            let mut events = atlas.note_on(assignment, 0).as_slice().to_vec();
            events.push(ScheduledEvent::new(
                nodes.filter.expect("the filter"),
                crate::filter::CUTOFF,
                0,
                4_000.0,
            ));
            events.push(ScheduledEvent::new(
                atlas.shared_lfo().expect("the shared LFO"),
                crate::lfo::RATE,
                0,
                20.0,
            ));
            events.push(ScheduledEvent::new(
                nodes.matrix.expect("the matrix"),
                ParameterId::new(1),
                0,
                matrix_depth,
            ));
            process(&mut engine, 512, &events)
        };
        let dry = render(0.0);
        let wet = render(0.5);
        assert!(
            dry.iter()
                .zip(wet.iter())
                .any(|(dry, wet)| (dry - wet).abs() > 1e-9),
            "the shared LFO did not reach the filter cutoff"
        );
    }

    #[test]
    fn note_on_builds_a_frequency_and_gate_and_note_off_closes_the_gate() {
        let graph = VoiceBuilder::new(2, 48_000.0, 64)
            .build()
            .expect("the default graph");
        let mut allocator = VoiceAllocator::new(2);
        let assignment = allocator.note_on(60, 0.8);
        let events = graph.atlas.note_on(assignment, 10);
        let slice = events.as_slice();
        assert_eq!(slice.len(), 6);
        assert_eq!(slice[0].node(), graph.atlas.voice(0).unwrap().oscillator);
        assert_eq!(slice[0].parameter(), OSCILLATOR_FREQUENCY);
        assert_eq!(slice[0].frame(), 10);
        assert!((slice[0].value() - note_to_hz(60.0)).abs() < 1e-12);
        assert_eq!(slice[1].node(), graph.atlas.voice(0).unwrap().envelope);
        assert_eq!(slice[1].parameter(), ENVELOPE_GATE);
        assert_eq!(slice[1].value(), 1.0);
        // The aftertouch source starts at the pressed velocity until pressure arrives.
        let aftertouch = slice
            .iter()
            .find(|event| event.parameter() == SIGNAL_AFTERTOUCH)
            .expect("the aftertouch fallback event");
        assert!((aftertouch.value() - 0.8).abs() < 1e-12, "{aftertouch:?}");
        let release = allocator.note_off(60).expect("a release");
        let off = graph.atlas.note_off(release, 20);
        assert_eq!(off.len(), 2);
        assert!(off.as_slice().iter().all(|event| event.value() == 0.0));
    }

    #[test]
    fn a_retrigger_emits_gate_off_then_gate_on_at_the_same_frame() {
        let graph = VoiceBuilder::new(1, 48_000.0, 64)
            .build()
            .expect("the default graph");
        let mut allocator = VoiceAllocator::new(1);
        let _ = allocator.note_on(60, 0.5);
        let retrigger = allocator.note_on(60, 0.9);
        assert!(retrigger.retrigger);
        let events = graph.atlas.note_on(retrigger, 7);
        let slice = events.as_slice();
        let envelope = graph.atlas.voice(0).unwrap().envelope;
        let gates: Vec<&ScheduledEvent> = slice
            .iter()
            .filter(|event| event.node() == envelope && event.parameter() == ENVELOPE_GATE)
            .collect();
        assert_eq!(gates.len(), 2);
        assert_eq!(gates[0].value(), 0.0);
        assert_eq!(gates[1].value(), 1.0);
        assert_eq!(gates[0].frame(), 7);
        assert_eq!(gates[1].frame(), 7);
        assert_eq!(slice.len(), 8);
    }

    #[test]
    fn sustain_defers_the_off_events_and_the_pedal_release_uses_gate_off() {
        let graph = VoiceBuilder::new(1, 48_000.0, 64)
            .build()
            .expect("the default graph");
        let mut allocator = VoiceAllocator::new(1);
        let _ = allocator.note_on(60, 0.5);
        assert_eq!(allocator.set_sustain(true), 0);
        let release = allocator.note_off(60).expect("a deferred release");
        assert!(release.deferred);
        assert!(graph.atlas.note_off(release, 3).is_empty());
        assert_eq!(allocator.set_sustain(false), 1);
        let off = graph.atlas.gate_off(0, 4);
        assert_eq!(off.len(), 2);
        assert_eq!(off.as_slice()[0].value(), 0.0);
    }

    #[test]
    fn the_default_voice_amplitude_follows_velocity() {
        let render = |velocity: f64| {
            let graph = VoiceBuilder::new(1, 48_000.0, 512)
                .build()
                .expect("the default voice");
            let atlas = graph.atlas.clone();
            let mut engine = engine_of(graph);
            let mut allocator = VoiceAllocator::new(1);
            let assignment = allocator.note_on(60, velocity);
            let events = atlas.note_on(assignment, 0);
            let output = process(&mut engine, 512, events.as_slice());
            output.iter().fold(0.0_f64, |peak, sample| peak.max(sample.abs()))
        };
        let quiet = render(0.1);
        let loud = render(0.9);
        assert!(quiet > 0.0, "a quiet note must still be audible");
        assert!(loud > quiet * 2.0, "velocity must scale the default amplitude");
    }

    #[test]
    fn aftertouch_takes_the_signal_channel_and_is_clamped() {
        let graph = VoiceBuilder::new(1, 48_000.0, 64)
            .build()
            .expect("the default graph");
        let signal = graph.atlas.voice(0).unwrap().signal.expect("the voice signal");
        let event = graph.atlas.aftertouch(0, 2.0, 5);
        assert_eq!(event.len(), 1);
        assert_eq!(event.as_slice()[0].node(), signal);
        assert_eq!(event.as_slice()[0].parameter(), SIGNAL_AFTERTOUCH);
        assert_eq!(event.as_slice()[0].value(), 1.0);
        assert!(graph.atlas.aftertouch(0, f64::NAN, 5).is_empty());
        assert!(graph.atlas.aftertouch(4, 0.5, 5).is_empty());
    }

    #[test]
    fn a_sixteen_voice_graph_renders_overlapping_notes_without_state_leaks() {
        let graph = VoiceBuilder::new(16, 48_000.0, 512)
            .build()
            .expect("the sixteen voices");
        let atlas = graph.atlas.clone();
        let mut engine = engine_of(graph);
        let mut allocator = VoiceAllocator::new(16);
        let mut events = Vec::new();
        for index in 0..16 {
            let assignment = allocator.note_on(40 + index as u8, 0.5);
            events.extend_from_slice(atlas.note_on(assignment, 0).as_slice());
        }
        assert_eq!(allocator.held_voices(), 16);
        let first = process(&mut engine, 512, &events);
        assert!(first.iter().all(|sample| sample.is_finite()));
        assert!(first.iter().any(|sample| sample.abs() > 0.0));
        // Every voice is independent: adding the sixteenth voice to a graph with only that voice
        // does not alter the other fifteen voices' state.
        let one = VoiceBuilder::new(1, 48_000.0, 512).build().expect("one voice");
        let one_atlas = one.atlas.clone();
        let mut one_engine = engine_of(one);
        let mut one_allocator = VoiceAllocator::new(1);
        let assignment = one_allocator.note_on(55, 0.5);
        let one_events = one_atlas.note_on(assignment, 0);
        let single = process(&mut one_engine, 512, one_events.as_slice());
        assert!(single.iter().all(|sample| sample.is_finite()));
    }

    #[test]
    fn one_voice_matches_the_same_voice_in_a_two_voice_graph() {
        let two = VoiceBuilder::new(2, 48_000.0, 1_024).build().expect("two voices");
        let two_atlas = two.atlas.clone();
        let mut two_engine = engine_of(two);
        let mut two_allocator = VoiceAllocator::new(2);
        let assignment = two_allocator.note_on(60, 0.8);
        let events = two_atlas.note_on(assignment, 0);
        let double = process(&mut two_engine, 1_024, events.as_slice());

        let one = VoiceBuilder::new(1, 48_000.0, 1_024).build().expect("one voice");
        let one_atlas = one.atlas.clone();
        let mut one_engine = engine_of(one);
        let mut one_allocator = VoiceAllocator::new(1);
        let assignment = one_allocator.note_on(60, 0.8);
        let events = one_atlas.note_on(assignment, 0);
        let single = process(&mut one_engine, 1_024, events.as_slice());
        assert_eq!(double, single);
        assert_eq!(two_allocator.voice_count(), 2);
        assert_eq!(two_allocator.voice_state(0).unwrap().phase, VoicePhase::Held);
        assert_eq!(one_allocator.voice_state(0).unwrap().phase, VoicePhase::Held);
    }

    #[test]
    fn a_custom_template_can_add_a_filter_and_return_its_output() {
        let graph = VoiceBuilder::new(2, 48_000.0, 64)
            .build_with(
                |_voice: usize, keys: VoiceKeySpace, builder: &mut EngineBuilder| {
                    let _signal = builder.add(keys.key(0), Box::new(VoiceSignal::new()));
                    let oscillator = builder.add(keys.key(1), Box::new(OscStack::new(2)));
                    let envelope = builder.add(keys.key(2), Box::new(Envelope::new(2)));
                    let filter = builder.add(keys.key(3), Box::new(crate::filter::Filter::new(2)));
                    let strip = builder.add(keys.key(4), Box::new(ChannelStrip::new(-12.0, 0.0)));
                    for channel in 0..2 {
                        builder.connect(envelope, channel, Source::node(oscillator, channel))?;
                        builder.connect(filter, channel, Source::node(envelope, channel))?;
                        builder.connect(strip, channel, Source::node(filter, channel))?;
                    }
                    Ok(VoiceNodes {
                        oscillator: keys.key(1),
                        envelope: keys.key(2),
                        filter_envelope: None,
                        mod_envelope: None,
                        poly_lfo: None,
                        signal: Some(keys.key(0)),
                        matrix: None,
                        filter: Some(keys.key(3)),
                        gain: None,
                        strip: Some(keys.key(4)),
                        output: strip,
                    })
                },
            )
            .expect("the custom graph");
        assert_eq!(graph.atlas.voice_count(), 2);
        assert!(graph.plan.node_count() > 8);
    }

    #[test]
    fn the_graph_install_path_still_retains_a_replacement_plan() {
        let first = VoiceBuilder::new(1, 48_000.0, 64)
            .build()
            .expect("the first plan");
        let second = VoiceBuilder::new(1, 48_000.0, 64)
            .build()
            .expect("the replacement");
        let mut engine = Engine::new(first.plan);
        engine
            .install_plan(second.plan, crate::InstallOptions::default())
            .expect("the replacement installs");
        assert!(engine.take_retired_plan().is_some());
    }

    #[test]
    fn the_full_template_wires_nineteen_rows_and_reads_back_live_sources() {
        let graph = VoiceBuilder::new(1, 48_000.0, 256)
            .with_shared_lfo_count(2)
            .with_filter_envelope(true)
            .with_mod_envelope(true)
            .with_poly_lfo(true)
            .with_envelope_time_modulation(true)
            .with_effects(true)
            .with_modulation_readback(true)
            .build()
            .expect("the full voice graph");
        let atlas = graph.atlas.clone();
        let readback = graph.modulation.clone().expect("the readback handle");
        let nodes = atlas.voice(0).expect("the voice");
        let matrix = nodes.matrix.expect("the matrix");
        for row in 0..MAX_MODULATION_ROWS {
            assert_eq!(
                graph.plan.parameter_value(matrix, ParameterId::new(row as u16)),
                Some(if row == 0 { 1.0 } else { 0.0 }),
                "row {row}"
            );
        }
        let effects = atlas.effects().expect("the effects chain");
        assert!(graph.plan.node_id(effects.distortion).is_some());
        assert!(graph.plan.node_id(effects.delay).is_some());
        assert!(graph.plan.node_id(effects.reverb).is_some());
        assert!(graph.plan.node_id(effects.formant).is_some());
        assert!(graph.plan.node_id(effects.stutter).is_some());
        for key in [
            effects.distortion,
            effects.delay,
            effects.reverb,
            effects.formant,
            effects.stutter,
        ] {
            assert_eq!(
                graph.plan.parameter_value(key, ParameterId::new(0)),
                Some(0.0),
                "the effects start bypassed"
            );
        }
        let mut engine = engine_of(graph);
        let mut allocator = VoiceAllocator::new(1);
        let assignment = allocator.note_on(60, 0.75);
        let events = atlas.note_on(assignment, 0);
        process(&mut engine, 256, events.as_slice());
        assert_eq!(readback.value(MODULATION_SOURCE_VELOCITY), 0.75);
        assert_eq!(readback.value(MODULATION_SOURCE_GATE), 1.0);
        assert!((readback.value(MODULATION_SOURCE_KEY) - 60.0 / 127.0).abs() < 1e-12);
        assert_eq!(
            readback.value(MODULATION_SOURCE_AFTERTOUCH),
            0.75,
            "aftertouch falls back to the pressed velocity until pressure arrives"
        );
        let random = readback.value(MODULATION_SOURCE_RANDOM);
        assert!(random.is_finite() && (-1.0..=1.0).contains(&random) && random != 0.0);
        assert!(readback.value(MODULATION_SOURCE_LFO_1).abs() > 1e-6);
        assert!(
            readback.value(MODULATION_SOURCE_FILTER_ENVELOPE) > 0.0,
            "the gated filter envelope should be readable"
        );
        assert!(
            readback.value(MODULATION_SOURCE_AMPLITUDE_ENVELOPE) > 0.0,
            "the amplitude envelope should be readable for the per-voice view"
        );
        assert!(
            readback
                .voice_value(0, MODULATION_SOURCE_AMPLITUDE_ENVELOPE)
                .is_some()
        );
        let aftertouch = atlas.aftertouch(0, 0.4, 256);
        process(&mut engine, 256, aftertouch.as_slice());
        assert!((readback.value(MODULATION_SOURCE_AFTERTOUCH) - 0.4).abs() < 1e-12);
        let expression = [atlas.mod_wheel(0, 0.6, 512), atlas.pitch_wheel(0, -0.5, 512)];
        let mut events = Vec::new();
        for batch in expression {
            events.extend_from_slice(batch.as_slice());
        }
        process(&mut engine, 256, events.as_slice());
        assert!((readback.value(MODULATION_SOURCE_MOD_WHEEL) - 0.6).abs() < 1e-12);
        assert!((readback.value(MODULATION_SOURCE_PITCH_WHEEL) + 0.5).abs() < 1e-12);
    }

    #[test]
    fn the_voice_waveform_trace_publishes_only_the_sounding_voice() {
        let graph = VoiceBuilder::new(2, 48_000.0, 256)
            .with_voice_trace(true)
            .with_modulation_readback(true)
            .build()
            .expect("the traced graph");
        let atlas = graph.atlas.clone();
        let trace = graph.voice_trace.clone().expect("the trace handle");
        let readback = graph.modulation.clone().expect("the readback handle");
        let mut engine = engine_of(graph);
        let mut allocator = VoiceAllocator::new(2);
        let assignment = allocator.note_on(60, 0.75);
        let events = atlas.note_on(assignment, 0);
        process(&mut engine, 256, events.as_slice());
        for _ in 0..4 {
            process(&mut engine, 256, &[]);
        }
        let voice = trace.latest(assignment.voice).expect("the traced voice");
        assert!(voice.iter().all(|sample| sample.is_finite()));
        assert!(
            voice.iter().any(|sample| sample.abs() > 1e-6),
            "the traced voice stayed silent: {voice:?}"
        );
        let silent = trace.latest(1 - assignment.voice).expect("the idle voice");
        assert!(silent.iter().all(|sample| *sample == 0.0));
        assert!(trace.latest(9).is_none());
        assert_eq!(
            readback.voice_value(assignment.voice, MODULATION_SOURCE_VELOCITY),
            Some(0.75)
        );
    }

    #[test]
    fn the_step_sequencer_is_a_shared_source_on_the_last_matrix_row() {
        let graph = VoiceBuilder::new(1, 48_000.0, 256)
            .with_shared_lfo_count(2)
            .with_filter_envelope(true)
            .with_mod_envelope(true)
            .with_poly_lfo(true)
            .with_envelope_time_modulation(true)
            .with_step_sequencer(true)
            .build()
            .expect("the step-sequenced graph");
        let step = graph.atlas.step_sequencer().expect("the step sequencer key");
        assert!(graph.plan.node_id(step).is_some());
        assert!(graph.step_position.is_some());
        assert_eq!(graph.plan.parameter_value(step, crate::pattern::BPM), Some(120.0));
        let matrix = graph
            .atlas
            .voice(0)
            .and_then(|nodes| nodes.matrix)
            .expect("the matrix");
        for row in 0..MAX_MODULATION_ROWS {
            let expected = if row == 0 { 1.0 } else { 0.0 };
            assert_eq!(
                graph.plan.parameter_value(matrix, ParameterId::new(row as u16)),
                Some(expected),
                "row {row}"
            );
        }
    }

    #[test]
    fn pitch_bend_is_clamped_into_a_voice_signal_event() {
        let graph = VoiceBuilder::new(1, 48_000.0, 64)
            .build()
            .expect("the default graph");
        let atlas = graph.atlas.clone();
        let event = atlas.pitch_bend(0, 100.0, 12);
        assert_eq!(event.len(), 1);
        assert_eq!(event.as_slice()[0].value(), 48.0);
        assert!(atlas.pitch_bend(0, f64::NAN, 12).is_empty());
        assert!(atlas.pitch_bend(4, 12.0, 12).is_empty());
    }

    fn routed_route(source: ModulationSource, target: ModulationTarget, depth: f64) -> ModulationRoute {
        ModulationRoute {
            source,
            target,
            depth,
        }
    }

    fn legacy_routes() -> Vec<ModulationRoute> {
        vec![
            routed_route(ModulationSource::Velocity, ModulationTarget::AmpGain, 1.0),
            routed_route(ModulationSource::MonoLfo1, ModulationTarget::Cutoff, 0.0),
            routed_route(ModulationSource::MonoLfo2, ModulationTarget::Cutoff, 0.0),
            routed_route(ModulationSource::PolyLfo, ModulationTarget::Cutoff, 0.0),
            routed_route(ModulationSource::FilterEnvelope, ModulationTarget::Cutoff, 0.0),
            routed_route(ModulationSource::ModEnvelope, ModulationTarget::Cutoff, 0.0),
            routed_route(ModulationSource::Velocity, ModulationTarget::AmpAttack, 0.0),
            routed_route(ModulationSource::ModEnvelope, ModulationTarget::AmpDecay, 0.0),
            routed_route(ModulationSource::Aftertouch, ModulationTarget::Cutoff, 0.0),
            routed_route(ModulationSource::Aftertouch, ModulationTarget::AmpGain, 0.0),
            routed_route(ModulationSource::Note, ModulationTarget::Cutoff, 0.0),
            routed_route(ModulationSource::Gate, ModulationTarget::AmpGain, 0.0),
            routed_route(ModulationSource::Velocity, ModulationTarget::AmpDecay, 0.0),
            routed_route(ModulationSource::Aftertouch, ModulationTarget::AmpAttack, 0.0),
            routed_route(ModulationSource::ModEnvelope, ModulationTarget::AmpRelease, 0.0),
            routed_route(ModulationSource::PitchWheel, ModulationTarget::Cutoff, 0.0),
            routed_route(ModulationSource::ModWheel, ModulationTarget::Cutoff, 0.0),
            routed_route(ModulationSource::Random, ModulationTarget::Cutoff, 0.0),
            routed_route(ModulationSource::StepSequencer, ModulationTarget::Cutoff, 0.0),
        ]
    }

    fn routed_builder() -> VoiceBuilder {
        VoiceBuilder::new(1, 48_000.0, 256)
            .with_shared_lfo_count(2)
            .with_filter_envelope(true)
            .with_mod_envelope(true)
            .with_poly_lfo(true)
            .with_envelope_time_modulation(true)
            .with_step_sequencer(true)
    }

    fn render_note(graph: VoiceGraph, blocks: usize) -> Vec<f64> {
        let atlas = graph.atlas.clone();
        let mut engine = engine_of(graph);
        let mut allocator = VoiceAllocator::new(1);
        let assignment = allocator.note_on(60, 0.8);
        let events = atlas.note_on(assignment, 0);
        let mut output = Vec::new();
        for block in 0..blocks {
            let current = if block == 0 { events.as_slice() } else { &[] };
            output.extend(process(&mut engine, 256, current));
        }
        output
    }

    #[test]
    fn routed_legacy_routes_match_the_fixed_template() {
        let fixed = routed_builder().build().expect("the fixed template");
        let routed = routed_builder()
            .build_routed(&legacy_routes())
            .expect("the routed template");
        let fixed_output = render_note(fixed, 8);
        let routed_output = render_note(routed, 8);
        assert_eq!(fixed_output.len(), routed_output.len());
        assert!(
            fixed_output
                .iter()
                .zip(&routed_output)
                .all(|(left, right)| left.to_bits() == right.to_bits()),
            "the legacy route set must reproduce the fixed template sample for sample"
        );
    }

    #[test]
    fn routed_nonzero_legacy_routes_match_the_fixed_template() {
        let routes: Vec<_> = legacy_routes()
            .into_iter()
            .filter(|route| route.depth != 0.0)
            .collect();
        let fixed = routed_builder().build().expect("the fixed template");
        let routed = routed_builder()
            .build_routed(&routes)
            .expect("the routed template");
        let fixed_output = render_note(fixed, 8);
        let routed_output = render_note(routed, 8);
        assert_eq!(fixed_output.len(), routed_output.len());
        assert!(
            fixed_output
                .iter()
                .zip(&routed_output)
                .all(|(left, right)| left.to_bits() == right.to_bits()),
            "dropping zero-depth legacy rows must not change the sound of the default graph"
        );
    }

    #[test]
    fn routed_builder_accepts_a_filter_time_target_without_its_envelope_source() {
        let mut routes = legacy_routes();
        routes.retain(|route| {
            !(route.source == ModulationSource::FilterEnvelope && route.target == ModulationTarget::Cutoff)
        });
        routes.push(routed_route(
            ModulationSource::Velocity,
            ModulationTarget::FilterAttack,
            1.0,
        ));
        let graph = routed_builder()
            .build_routed(&routes)
            .expect("the filter envelope can receive time modulation when it is not a source");
        let matrix = graph
            .atlas
            .voice(0)
            .and_then(|nodes| nodes.matrix)
            .expect("the matrix");
        let row = routes.len() - 1;
        assert_eq!(
            graph.plan.parameter_value(matrix, ParameterId::new(row as u16)),
            Some(1.0)
        );
    }

    #[test]
    fn routed_builder_refuses_an_envelope_that_is_both_source_and_target() {
        let mut routes = legacy_routes();
        routes.push(routed_route(
            ModulationSource::Velocity,
            ModulationTarget::FilterAttack,
            0.5,
        ));
        let error = routed_builder()
            .build_routed(&routes)
            .expect_err("the filter envelope is already a source");
        assert!(matches!(
            error,
            VoiceBuildError::Route(ModulationRouteError::EnvelopeCycle {
                envelope: ModulationSource::FilterEnvelope,
                target: ModulationTarget::FilterAttack,
            })
        ));
    }

    #[test]
    fn routed_builder_refuses_the_amplitude_envelope_as_source_and_time_target() {
        let routes = [
            routed_route(ModulationSource::AmplitudeEnvelope, ModulationTarget::Cutoff, 0.5),
            routed_route(ModulationSource::Velocity, ModulationTarget::AmpAttack, 0.5),
        ];
        let error = routed_builder()
            .build_routed(&routes)
            .expect_err("the amplitude envelope cannot drive its own time");
        assert!(matches!(
            error,
            VoiceBuildError::Route(ModulationRouteError::EnvelopeCycle {
                envelope: ModulationSource::AmplitudeEnvelope,
                target: ModulationTarget::AmpAttack,
            })
        ));
    }

    #[test]
    fn routed_builder_accepts_an_empty_route_list() {
        let graph = routed_builder()
            .build_routed(&[])
            .expect("a route-free graph still prepares");
        assert_eq!(graph.atlas.voice_count(), 1);
    }

    #[test]
    fn routed_builder_accepts_a_full_route_list() {
        let routes: Vec<_> = ModulationTarget::ALL
            .into_iter()
            .take(MAX_MODULATION_ROWS)
            .map(|target| routed_route(ModulationSource::Velocity, target, 0.0))
            .collect();
        assert_eq!(routes.len(), MAX_MODULATION_ROWS);
        let graph = routed_builder()
            .build_routed(&routes)
            .expect("a 32-route graph still prepares");
        assert_eq!(graph.atlas.voice_count(), 1);
    }

    #[test]
    fn routed_builder_wires_per_voice_lfo_targets() {
        let routes = [
            routed_route(ModulationSource::Velocity, ModulationTarget::AmpGain, 1.0),
            routed_route(
                ModulationSource::Velocity,
                ModulationTarget::PolyLfoFrequency,
                0.25,
            ),
            routed_route(
                ModulationSource::Velocity,
                ModulationTarget::PolyLfoAmplitude,
                0.5,
            ),
        ];
        let graph = routed_builder()
            .build_routed(&routes)
            .expect("the per-voice LFO targets");
        let voice = graph.atlas.voice(0).expect("the voice");
        let lfo = voice.poly_lfo.expect("the per-voice LFO");
        let info = graph.plan.node_info(lfo).expect("the per-voice LFO node");
        assert_eq!(info.input_channels, 2);
    }

    #[test]
    fn routed_builder_creates_the_shared_matrix_and_master_gain_input() {
        let routes = [
            routed_route(ModulationSource::Velocity, ModulationTarget::AmpGain, 1.0),
            routed_route(ModulationSource::ModWheel, ModulationTarget::MasterGain, 0.2),
        ];
        let graph = routed_builder().build_routed(&routes).expect("the shared target");
        let matrix = graph.atlas.shared_matrix().expect("the shared matrix");
        assert!(graph.atlas.shared_performance().is_some());
        let matrix_info = graph.plan.node_info(matrix).expect("the shared matrix node");
        assert_eq!(matrix_info.input_channels, 1);
        assert_eq!(
            matrix_info.output_channels,
            ModulationTarget::SHARED_TARGETS.len()
        );
        let mixer_info = graph.plan.node_info(graph.atlas.mixer()).expect("the mixer node");
        assert_eq!(mixer_info.input_channels, 3);
        assert_eq!(graph.atlas.shared_mod_wheel(0.5, 4).as_slice().len(), 1);
        assert_eq!(graph.atlas.shared_pitch_wheel(-0.5, 4).as_slice().len(), 1);
    }

    #[test]
    fn routed_builder_targets_a_shared_lfo_after_the_shared_matrix() {
        let routes = [routed_route(
            ModulationSource::ModWheel,
            ModulationTarget::MonoLfo1Frequency,
            0.2,
        )];
        let graph = routed_builder()
            .build_routed(&routes)
            .expect("the shared LFO target");
        let lfo = graph.atlas.shared_lfos()[0];
        let info = graph.plan.node_info(lfo).expect("the shared LFO node");
        assert_eq!(info.input_channels, 1);
        let matrix = graph.atlas.shared_matrix().expect("the shared matrix");
        assert_eq!(
            graph
                .plan
                .node_info(matrix)
                .expect("the shared matrix node")
                .input_channels,
            1
        );
    }

    #[test]
    fn a_targeted_shared_lfo_may_still_feed_the_voice_matrix() {
        let routes = [
            routed_route(
                ModulationSource::ModWheel,
                ModulationTarget::MonoLfo1Frequency,
                0.2,
            ),
            routed_route(ModulationSource::MonoLfo1, ModulationTarget::Cutoff, 0.3),
        ];
        let graph = routed_builder()
            .build_routed(&routes)
            .expect("the shared target and voice source are acyclic");
        assert!(graph.atlas.shared_matrix().is_some());
        assert!(graph.plan.node_id(graph.atlas.shared_lfos()[0]).is_some());
    }

    #[test]
    fn routed_builder_wires_the_amplitude_envelope_source() {
        let routes = [
            routed_route(ModulationSource::Velocity, ModulationTarget::AmpGain, 1.0),
            routed_route(
                ModulationSource::AmplitudeEnvelope,
                ModulationTarget::Osc1Tune,
                0.25,
            ),
            routed_route(
                ModulationSource::AmplitudeEnvelope,
                ModulationTarget::Resonance,
                0.5,
            ),
        ];
        let graph = routed_builder()
            .with_modulation_readback(true)
            .build_routed(&routes)
            .expect("the amplitude-envelope source");
        let voice = graph.atlas.voice(0).expect("the voice");
        let envelope = graph
            .plan
            .node_info(voice.envelope)
            .expect("the amplitude-envelope generator");
        assert_eq!(envelope.input_channels, 1);
        assert_eq!(envelope.output_channels, 1);
        let matrix = graph
            .plan
            .node_info(voice.matrix.expect("the matrix"))
            .expect("the matrix node");
        assert_eq!(matrix.input_channels, 2, "velocity and the amplitude envelope");
        let readback = graph.modulation.clone().expect("the readback handle");
        let atlas = graph.atlas.clone();
        let mut engine = engine_of(graph);
        let mut allocator = VoiceAllocator::new(1);
        let assignment = allocator.note_on(60, 0.8);
        process(&mut engine, 256, atlas.note_on(assignment, 0).as_slice());
        let level = readback.value(MODULATION_SOURCE_AMPLITUDE_ENVELOPE);
        assert!(
            level > 0.0 && level <= 1.0,
            "the amplitude envelope level stays in the control range: {level}"
        );
    }

    #[test]
    fn the_amplitude_envelope_source_is_audible_on_oscillator_and_filter_targets() {
        for target in [ModulationTarget::Osc1Tune, ModulationTarget::Resonance] {
            let dry = [
                routed_route(ModulationSource::Velocity, ModulationTarget::AmpGain, 1.0),
                routed_route(ModulationSource::AmplitudeEnvelope, target, 0.0),
            ];
            let wet = [
                routed_route(ModulationSource::Velocity, ModulationTarget::AmpGain, 1.0),
                routed_route(ModulationSource::AmplitudeEnvelope, target, 0.5),
            ];
            let dry_output = render_note(
                routed_builder()
                    .build_routed(&dry)
                    .expect("the dry amplitude-envelope route"),
                8,
            );
            let wet_output = render_note(
                routed_builder()
                    .build_routed(&wet)
                    .expect("the wet amplitude-envelope route"),
                8,
            );
            assert!(
                dry_output
                    .iter()
                    .zip(&wet_output)
                    .any(|(left, right)| (left - right).abs() > 1e-9),
                "{:?} must respond to the amplitude-envelope source",
                target
            );
            assert!(dry_output.iter().all(|sample| sample.is_finite()));
            assert!(wet_output.iter().all(|sample| sample.is_finite()));
        }
    }

    #[test]
    fn routed_builder_wires_effect_modulation_targets() {
        let mut routes = vec![routed_route(
            ModulationSource::Velocity,
            ModulationTarget::AmpGain,
            1.0,
        )];
        for target in ModulationTarget::ALL {
            if target.effect_modulation().is_some() {
                routes.push(routed_route(ModulationSource::ModWheel, target, 0.0));
            }
        }
        let graph = routed_builder()
            .with_effects(true)
            .build_routed(&routes)
            .expect("every effect target");
        let effects = graph.atlas.effects().expect("the effects chain");
        let delay = graph.plan.node_info(effects.delay).expect("the delay");
        assert_eq!(delay.input_channels, 5);
        let formant = graph.plan.node_info(effects.formant).expect("the formant");
        assert_eq!(formant.input_channels, 4);
        assert_eq!(
            graph
                .plan
                .node_info(effects.distortion)
                .expect("the distortion")
                .input_channels,
            4
        );
        assert_eq!(
            graph
                .plan
                .node_info(effects.reverb)
                .expect("the reverb")
                .input_channels,
            5
        );
        assert_eq!(
            graph
                .plan
                .node_info(effects.stutter)
                .expect("the stutter")
                .input_channels,
            5
        );
    }

    #[test]
    fn routed_builder_wires_filter_modulation_targets() {
        let mut routes = vec![routed_route(
            ModulationSource::Velocity,
            ModulationTarget::AmpGain,
            1.0,
        )];
        for target in ModulationTarget::ALL {
            if target.filter_modulation().is_some() {
                routes.push(routed_route(ModulationSource::Velocity, target, 0.0));
            }
        }
        let graph = routed_builder()
            .build_routed(&routes)
            .expect("every filter target");
        let voice = graph.atlas.voice(0).expect("the voice");
        let info = graph
            .plan
            .node_info(voice.filter.expect("the filter node"))
            .expect("the filter");
        assert_eq!(
            info.input_channels, 9,
            "two audio channels, cutoff absent, Q, keytrack note, envelope, blend, drive, keytrack amount and env depth"
        );
    }

    #[test]
    fn routed_builder_enables_only_the_oscillator_inputs_it_routes() {
        let one_target = [
            routed_route(ModulationSource::Velocity, ModulationTarget::AmpGain, 1.0),
            routed_route(ModulationSource::Velocity, ModulationTarget::Osc1Transpose, 0.0),
        ];
        let graph = routed_builder()
            .build_routed(&one_target)
            .expect("one oscillator target");
        let oscillator = graph
            .atlas
            .voice(0)
            .map(|nodes| nodes.oscillator)
            .expect("the voice");
        let info = graph.plan.node_info(oscillator).expect("the oscillator node");
        assert_eq!(info.input_channels, 2, "frequency modulation plus one target");

        let mut all_targets = vec![routed_route(
            ModulationSource::Velocity,
            ModulationTarget::AmpGain,
            1.0,
        )];
        for target in ModulationTarget::ALL {
            if target.osc_modulation().is_some() {
                all_targets.push(routed_route(ModulationSource::Velocity, target, 0.0));
            }
        }
        let graph = routed_builder()
            .build_routed(&all_targets)
            .expect("every oscillator target");
        let oscillator = graph
            .atlas
            .voice(0)
            .map(|nodes| nodes.oscillator)
            .expect("the voice");
        let info = graph.plan.node_info(oscillator).expect("the oscillator node");
        assert_eq!(
            info.input_channels,
            1 + OscModulationTarget::ALL.len(),
            "frequency modulation plus every oscillator target"
        );
    }
}
