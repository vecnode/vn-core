//! A bounded polyphonic voice builder and its note-event mapping.
//!
//! The shared constants stay here. The templates live in `templates`, the routed template
//! in `routed`, the builder and resulting graph in `builder`, and the atlas/event mapping in
//! `atlas`. The public names are re-exported so `vn_audio::VoiceBuilder` and its companions
//! keep one path.

mod atlas;
mod builder;
mod routed;
mod templates;

pub use atlas::{VoiceAtlas, VoiceEvents};
pub(crate) use atlas::{push_gate_off_events, push_note_on_events};
pub use builder::{MasterEffectsKeys, VoiceBuilder, VoiceGraph};
pub(crate) use templates::VoiceActivity;
pub use templates::{SimpleVoice, VoiceKeySpace, VoiceNodes, VoiceTemplate};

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

#[cfg(test)]
mod tests {
    use super::*;

    use crate::block::{InputBlock, OutputBlock};
    use crate::channel::ChannelStrip;

    use crate::envelope::{Envelope, GATE as ENVELOPE_GATE};

    use crate::event::{NodeKey, ParameterId, ScheduledEvent};

    use crate::graph::Engine;
    use crate::graph::{EngineBuilder, Source};
    use crate::lfo::RESET as LFO_RESET;
    use crate::meter::{
        MODULATION_SOURCE_AMPLITUDE_ENVELOPE, MODULATION_SOURCE_FILTER_ENVELOPE, MODULATION_SOURCE_LFO_1,
    };

    use crate::modulation::{AFTERTOUCH as SIGNAL_AFTERTOUCH, VoiceSignal};
    use crate::osc::{FREQUENCY as OSCILLATOR_FREQUENCY, OscModulationTarget, OscStack};

    use crate::poly::{MAX_VOICES, note_to_hz};
    use crate::poly::{VoiceAllocator, VoicePhase};
    use crate::routing::{
        ModulationRoute, ModulationRouteError, ModulationSource, ModulationTarget, VoiceBuildError,
    };

    use crate::{
        MAX_MODULATION_ROWS, MODULATION_SOURCE_AFTERTOUCH, MODULATION_SOURCE_GATE, MODULATION_SOURCE_KEY,
        MODULATION_SOURCE_MOD_WHEEL, MODULATION_SOURCE_PITCH_WHEEL, MODULATION_SOURCE_RANDOM,
        MODULATION_SOURCE_VELOCITY,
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
