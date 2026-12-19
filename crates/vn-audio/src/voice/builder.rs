//! The voice builder: key allocation, the graph construction template, the shared routing and
//! the returned `VoiceGraph` with its master-effect keys.

use crate::arpeggiator::{ArpReadback, ArpeggiatorNode};
use crate::clip::{HardClip, MASTER_CLIP_LIMIT};
use crate::dc::DcBlocker;
use crate::effects::{Delay, Distortion, EffectModulationTarget, EffectNode, Formant, Reverb, Stutter};
use crate::error::GraphError;
use crate::event::{NodeId, NodeKey};
use crate::filter::Filter;
use crate::graph::{EngineBuilder, GraphPlan, Source};
use crate::lfo::{Lfo, LfoModulationTarget, LfoWaveform};
use crate::meter::{MODULATION_SOURCE_LFO_1, MODULATION_SOURCE_STEP_SEQUENCER, ModulationReadback};
use crate::mixer::Mixer;
use crate::modulation::{ModulationMatrix, SharedPerformance};
use crate::pattern::{StepPositionReadback, StepSequencer};
use crate::poly::MAX_VOICES;
use crate::routing::{
    ModulationRoute, ModulationRouteError, ModulationSource, ModulationTarget, RouteFeatures,
    VoiceBuildError, validate_voice_routes,
};
use crate::trace::VoiceTraceReadback;

use super::routed::*;
use super::templates::*;
use super::*;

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
