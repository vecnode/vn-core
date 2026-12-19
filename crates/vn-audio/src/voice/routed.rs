//! The routed voice template: the per-voice modulation rows and the shared matrix/LFO rows
//! that implement every modulation target the route list can name.

use crate::effects::EffectModulationInputs;
use crate::envelope::{Envelope, MODULATION_INPUT_COUNT as ENVELOPE_MODULATION_INPUT_COUNT};
use crate::error::GraphError;
use crate::event::NodeId;
use crate::filter::{Filter, FilterModulationInputs, FilterModulationTarget};
use crate::gain::Gain;
use crate::graph::{EngineBuilder, Source};
use crate::lfo::{Lfo, LfoModulationInputs, LfoModulationTarget, LfoWaveform};
use crate::meter::{
    MODULATION_SOURCE_AMPLITUDE_ENVELOPE, MODULATION_SOURCE_FILTER_ENVELOPE,
    MODULATION_SOURCE_MODULATION_ENVELOPE, MODULATION_SOURCE_POLY_LFO,
};
use crate::modulation::{ModulationMatrix, VoiceSignal};
use crate::osc::{OscModulationInputs, OscModulationTarget, OscStack};
use crate::routing::{ModulationRoute, ModulationSource, ModulationTarget};
use crate::signal::{Signal, Waveform};

use super::templates::*;
use super::*;

/// One prepared matrix row with its source slot already resolved.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RoutedRow {
    source: usize,
    target: usize,
    depth: f64,
}

/// A voice template driven by an explicit route list.
///
/// Matrix source inputs exist only for sources the route list uses; matrix target channels stay
/// on the stable `MATRIX_TARGET_*` indices. A source that is also an envelope-time target is
/// refused by validation, so the template never wires an envelope into itself.
pub(crate) struct RoutedVoice {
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
    pub(crate) fn new(routes: &[ModulationRoute]) -> Self {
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

pub(crate) struct SharedRoutedRow {
    pub(crate) source: usize,
    pub(crate) target: usize,
    pub(crate) depth: f64,
}

pub(crate) struct SharedRouting {
    pub(crate) rows: Vec<SharedRoutedRow>,
    pub(crate) source_slots: [Option<usize>; ModulationSource::ALL.len()],
    pub(crate) source_count: usize,
    pub(crate) lfo_inputs: [LfoModulationInputs; MAX_SHARED_LFOS],
    pub(crate) effect_inputs: EffectModulationInputs,
    pub(crate) master_gain: bool,
}

impl SharedRouting {
    pub(crate) fn new(routes: &[ModulationRoute]) -> Self {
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

    pub(crate) fn active(&self) -> bool {
        !self.rows.is_empty()
    }
}
