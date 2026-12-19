//! The voice template contract and the default voice: stable key spaces, the per-voice node
//! handles, the template trait and the simple voice chain with its voice signal, oscillator,
//! envelope, filter and strip.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::channel::ChannelStrip;
use crate::envelope::{Envelope, MODULATION_INPUT_COUNT as ENVELOPE_MODULATION_INPUT_COUNT};
use crate::error::GraphError;
use crate::event::{NodeId, NodeKey};
use crate::filter::Filter;
use crate::gain::Gain;
use crate::graph::{EngineBuilder, Source};
use crate::lfo::{Lfo, LfoWaveform};
use crate::meter::{
    MODULATION_SOURCE_AMPLITUDE_ENVELOPE, MODULATION_SOURCE_FILTER_ENVELOPE,
    MODULATION_SOURCE_MODULATION_ENVELOPE, MODULATION_SOURCE_POLY_LFO, ModulationReadback,
};
use crate::modulation::{ModulationMatrix, VoiceSignal};
use crate::osc::OscStack;
use crate::signal::{Signal, Waveform};
use crate::trace::VoiceTraceReadback;

use super::*;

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
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    pub(crate) fn set(&self, active: bool) {
        self.active.store(active, Ordering::Relaxed);
    }
}

/// The stable key range reserved for one voice.
#[derive(Debug, Clone)]
pub struct VoiceKeySpace {
    pub(crate) base: u64,
    pub(crate) voice: usize,
    pub(crate) shared_lfos: [Option<NodeKey>; MAX_SHARED_LFOS],
    pub(crate) shared_lfo_nodes: [Option<NodeId>; MAX_SHARED_LFOS],
    pub(crate) shared_lfo_count: usize,
    pub(crate) step_sequencer_node: Option<NodeId>,
    pub(crate) filter_envelope: bool,
    pub(crate) mod_envelope: bool,
    pub(crate) poly_lfo: bool,
    pub(crate) envelope_time_modulation: bool,
    pub(crate) modulation_readback: Option<ModulationReadback>,
    pub(crate) voice_trace: Option<VoiceTraceReadback>,
    pub(crate) activity: VoiceActivity,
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
pub(crate) fn voice_strip(keys: &VoiceKeySpace, voice: usize) -> ChannelStrip {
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
