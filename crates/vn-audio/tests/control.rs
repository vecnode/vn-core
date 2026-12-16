//! Tests for parameter metadata, target application, readback and reset.
//!
//! A target is the lossless immediate-control input. These tests exercise it through the same
//! engine block path the device layer will use; they do not open a device.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{FullChainNodes, SAMPLE_RATE, full_chain_engine};
use vn_audio::{
    ATTACK, CURVE, CUTOFF, DECAY, DELAY, ENABLED, FILTER_BLEND, FILTER_DRIVE, FILTER_ENV_DEPTH, FILTER_FORM,
    FILTER_KEYTRACK, FILTER_SHELF_GAIN, FILTER_TYPE, FREQUENCY, GAIN, GAIN_DB, GATE, Gain, HOLD, InputBlock,
    MASTER_GAIN_DB, NodeKey, OutputBlock, PAN, ParameterId, ParameterInfo, ParameterTarget, Q, RELEASE,
    SUSTAIN, ScheduledEvent, Sine, Source, WAVEFORM, Waveform,
};

/// Render `frames` from an engine with the given targets and events.
fn process(
    engine: &mut vn_audio::Engine,
    frames: usize,
    targets: &[ParameterTarget],
    events: &[ScheduledEvent],
) -> Vec<f64> {
    let max_block = engine.max_block_frames();
    let channels = engine.output_channels();
    let mut output = vec![0.0; channels * max_block];
    engine
        .process_with_targets(
            InputBlock::empty(frames),
            OutputBlock::new(&mut output, channels, max_block, frames),
            events,
            targets,
        )
        .unwrap();
    output
}

fn value(engine: &vn_audio::Engine, node: NodeKey, parameter: ParameterId) -> f64 {
    engine
        .parameter_value(node, parameter)
        .expect("a declared parameter has a target readback")
}

/// One non-constructor value for every parameter of the reference chain.
fn reference_targets(nodes: &FullChainNodes) -> [ParameterTarget; 35] {
    [
        ParameterTarget::new(nodes.signal_a, FREQUENCY, 660.0),
        ParameterTarget::new(nodes.signal_a, WAVEFORM, Waveform::Triangle.code()),
        ParameterTarget::new(nodes.envelope_a, GATE, 1.0),
        ParameterTarget::new(nodes.envelope_a, ATTACK, 8.0),
        ParameterTarget::new(nodes.envelope_a, DECAY, 120.0),
        ParameterTarget::new(nodes.envelope_a, SUSTAIN, 80.0),
        ParameterTarget::new(nodes.envelope_a, RELEASE, 50.0),
        ParameterTarget::new(nodes.envelope_a, DELAY, 12.0),
        ParameterTarget::new(nodes.envelope_a, HOLD, 8.0),
        ParameterTarget::new(nodes.envelope_a, CURVE, 40.0),
        ParameterTarget::new(nodes.strip_a, GAIN_DB, -6.0),
        ParameterTarget::new(nodes.strip_a, PAN, 35.0),
        ParameterTarget::new(nodes.signal_b, FREQUENCY, 220.0),
        ParameterTarget::new(nodes.signal_b, WAVEFORM, Waveform::Brown.code()),
        ParameterTarget::new(nodes.envelope_b, GATE, 1.0),
        ParameterTarget::new(nodes.envelope_b, ATTACK, 20.0),
        ParameterTarget::new(nodes.envelope_b, DECAY, 80.0),
        ParameterTarget::new(nodes.envelope_b, SUSTAIN, 75.0),
        ParameterTarget::new(nodes.envelope_b, RELEASE, 40.0),
        ParameterTarget::new(nodes.envelope_b, DELAY, 4.0),
        ParameterTarget::new(nodes.envelope_b, HOLD, 6.0),
        ParameterTarget::new(nodes.envelope_b, CURVE, 20.0),
        ParameterTarget::new(nodes.strip_b, GAIN_DB, -9.0),
        ParameterTarget::new(nodes.strip_b, PAN, -20.0),
        ParameterTarget::new(nodes.mixer, MASTER_GAIN_DB, -9.0),
        ParameterTarget::new(nodes.dc, ENABLED, 0.0),
        ParameterTarget::new(nodes.filter, FILTER_TYPE, 3.0),
        ParameterTarget::new(nodes.filter, FILTER_FORM, 0.0),
        ParameterTarget::new(nodes.filter, CUTOFF, 2_000.0),
        ParameterTarget::new(nodes.filter, Q, 2.0),
        ParameterTarget::new(nodes.filter, FILTER_DRIVE, 35.0),
        ParameterTarget::new(nodes.filter, FILTER_KEYTRACK, 50.0),
        ParameterTarget::new(nodes.filter, FILTER_BLEND, 1.25),
        ParameterTarget::new(nodes.filter, FILTER_SHELF_GAIN, -6.0),
        ParameterTarget::new(nodes.filter, FILTER_ENV_DEPTH, 24.0),
    ]
}

#[test]
fn a_built_graph_lists_its_parameters_sorted_by_address() {
    let (engine, nodes) = full_chain_engine(SAMPLE_RATE, 64);
    let parameters = engine.parameters();

    assert_eq!(parameters.len(), 35);
    assert!(
        parameters
            .windows(2)
            .all(|pair| { (pair[0].node, pair[0].parameter()) < (pair[1].node, pair[1].parameter()) }),
        "the parameter list is not sorted by node and parameter id"
    );

    let first: ParameterInfo = parameters[0];
    assert_eq!(first.node, nodes.signal_a);
    assert!(
        parameters
            .iter()
            .any(|info| info.node == nodes.filter && info.parameter() == Q && info.descriptor.name == "Q")
    );
    assert_eq!(
        engine.parameter_value(NodeKey::new(999), Q),
        None,
        "an unknown node has no parameter readback"
    );
}

#[test]
fn the_reference_chain_starts_with_its_constructor_targets() {
    let (engine, nodes) = full_chain_engine(SAMPLE_RATE, 64);

    assert_eq!(value(&engine, nodes.signal_a, FREQUENCY), 440.0);
    assert_eq!(value(&engine, nodes.signal_a, WAVEFORM), Waveform::Pink.code());
    assert_eq!(value(&engine, nodes.envelope_a, GATE), 0.0);
    assert_eq!(value(&engine, nodes.envelope_a, ATTACK), 5.0);
    assert_eq!(value(&engine, nodes.envelope_a, DECAY), 200.0);
    assert_eq!(value(&engine, nodes.envelope_a, SUSTAIN), 100.0);
    assert_eq!(value(&engine, nodes.envelope_a, RELEASE), 100.0);
    assert_eq!(value(&engine, nodes.strip_a, GAIN_DB), -12.0);
    assert_eq!(value(&engine, nodes.strip_a, PAN), -25.0);

    assert_eq!(value(&engine, nodes.signal_b, FREQUENCY), 880.0);
    assert_eq!(value(&engine, nodes.signal_b, WAVEFORM), Waveform::Noise.code());
    assert_eq!(value(&engine, nodes.envelope_b, GATE), 0.0);
    assert_eq!(value(&engine, nodes.strip_b, GAIN_DB), -18.0);
    assert_eq!(value(&engine, nodes.strip_b, PAN), 20.0);

    assert_eq!(value(&engine, nodes.mixer, MASTER_GAIN_DB), -6.0);
    assert_eq!(value(&engine, nodes.dc, ENABLED), 1.0);
    assert_eq!(value(&engine, nodes.filter, FILTER_TYPE), 1.0);
    assert_eq!(value(&engine, nodes.filter, FILTER_FORM), 1.0);
    assert_eq!(value(&engine, nodes.filter, CUTOFF), 800.0);
    assert_eq!(value(&engine, nodes.filter, Q), 0.71);
}

#[test]
fn targets_apply_to_every_reference_parameter_at_the_block_start() {
    let (mut engine, nodes) = full_chain_engine(SAMPLE_RATE, 64);
    let targets = reference_targets(&nodes);

    process(&mut engine, 1, &targets, &[]);

    assert_eq!(engine.dropped_targets(), 0);
    assert_eq!(value(&engine, nodes.signal_a, FREQUENCY), 660.0);
    assert_eq!(
        value(&engine, nodes.signal_a, WAVEFORM),
        Waveform::Triangle.code()
    );
    assert_eq!(value(&engine, nodes.envelope_a, GATE), 1.0);
    assert_eq!(value(&engine, nodes.envelope_a, ATTACK), 8.0);
    assert_eq!(value(&engine, nodes.envelope_a, DECAY), 120.0);
    assert_eq!(value(&engine, nodes.envelope_a, SUSTAIN), 80.0);
    assert_eq!(value(&engine, nodes.envelope_a, RELEASE), 50.0);
    assert_eq!(value(&engine, nodes.strip_a, GAIN_DB), -6.0);
    assert_eq!(value(&engine, nodes.strip_a, PAN), 35.0);
    assert_eq!(value(&engine, nodes.signal_b, FREQUENCY), 220.0);
    assert_eq!(value(&engine, nodes.signal_b, WAVEFORM), Waveform::Brown.code());
    assert_eq!(value(&engine, nodes.envelope_b, GATE), 1.0);
    assert_eq!(value(&engine, nodes.strip_b, GAIN_DB), -9.0);
    assert_eq!(value(&engine, nodes.strip_b, PAN), -20.0);
    assert_eq!(value(&engine, nodes.mixer, MASTER_GAIN_DB), -9.0);
    assert_eq!(value(&engine, nodes.dc, ENABLED), 0.0);
    assert_eq!(value(&engine, nodes.filter, FILTER_TYPE), 3.0);
    assert_eq!(value(&engine, nodes.filter, FILTER_FORM), 0.0);
    assert_eq!(value(&engine, nodes.filter, CUTOFF), 2_000.0);
    assert_eq!(value(&engine, nodes.filter, Q), 2.0);
    assert_eq!(value(&engine, nodes.envelope_a, DELAY), 12.0);
    assert_eq!(value(&engine, nodes.envelope_a, HOLD), 8.0);
    assert_eq!(value(&engine, nodes.envelope_a, CURVE), 40.0);
    assert_eq!(value(&engine, nodes.filter, FILTER_DRIVE), 35.0);
    assert_eq!(value(&engine, nodes.filter, FILTER_KEYTRACK), 50.0);
    assert_eq!(value(&engine, nodes.filter, FILTER_BLEND), 1.25);
    assert_eq!(value(&engine, nodes.filter, FILTER_SHELF_GAIN), -6.0);
    assert_eq!(value(&engine, nodes.filter, FILTER_ENV_DEPTH), 24.0);
    for target in &targets {
        assert_eq!(
            engine.parameter_value(target.node(), target.parameter()),
            Some(target.value()),
            "a target did not reach the readback at {:?}",
            target
        );
    }
}

#[test]
fn a_target_is_applied_before_an_event_at_the_same_frame() {
    let mut builder = vn_audio::EngineBuilder::new(SAMPLE_RATE, 8, 0, 1).unwrap();
    let sine_key = NodeKey::new(1);
    let gain_key = NodeKey::new(2);
    let sine = builder.add(
        sine_key,
        Box::new(Sine::new(1, 440.0).with_smoothing_seconds(0.0)),
    );
    let gain = builder.add(gain_key, Box::new(Gain::new(1, 0.5).with_smoothing_seconds(0.0)));
    builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
    builder.connect_output(0, Source::node(gain, 0)).unwrap();
    let mut engine = builder.build().unwrap();

    assert_eq!(value(&engine, sine_key, FREQUENCY), 440.0);
    assert_eq!(value(&engine, gain_key, GAIN), 0.5);

    process(
        &mut engine,
        1,
        &[ParameterTarget::new(gain_key, GAIN, 0.25)],
        &[ScheduledEvent::new(gain_key, GAIN, 0, 0.5)],
    );
    assert_eq!(
        value(&engine, gain_key, GAIN),
        0.5,
        "the block event must win over a target at the same frame"
    );
}

#[test]
fn rejected_targets_are_counted_without_changing_a_node() {
    let (mut engine, nodes) = full_chain_engine(SAMPLE_RATE, 64);
    let targets = [
        ParameterTarget::new(NodeKey::new(999), Q, 1.0),
        ParameterTarget::new(nodes.filter, ParameterId::new(99), 1.0),
        ParameterTarget::new(nodes.strip_a, GAIN_DB, f64::NAN),
        ParameterTarget::new(nodes.mixer, MASTER_GAIN_DB, -9.0),
    ];

    process(&mut engine, 1, &targets, &[]);

    assert_eq!(engine.dropped_targets(), 3);
    assert_eq!(value(&engine, nodes.strip_a, GAIN_DB), -12.0);
    assert_eq!(value(&engine, nodes.mixer, MASTER_GAIN_DB), -9.0);
}

#[test]
fn reset_keeps_parameter_targets_while_clearing_the_clock() {
    let (mut engine, nodes) = full_chain_engine(SAMPLE_RATE, 64);
    process(
        &mut engine,
        1,
        &[
            ParameterTarget::new(nodes.strip_a, GAIN_DB, -6.0),
            ParameterTarget::new(nodes.mixer, MASTER_GAIN_DB, -9.0),
        ],
        &[],
    );
    assert_eq!(value(&engine, nodes.strip_a, GAIN_DB), -6.0);

    engine.reset();

    assert_eq!(engine.frame_position(), 0);
    assert_eq!(value(&engine, nodes.strip_a, GAIN_DB), -6.0);
    assert_eq!(value(&engine, nodes.mixer, MASTER_GAIN_DB), -9.0);
}

#[test]
fn every_reference_parameter_target_survives_reset() {
    let (mut engine, nodes) = full_chain_engine(SAMPLE_RATE, 64);
    let targets = reference_targets(&nodes);
    process(&mut engine, 1, &targets, &[]);
    for target in &targets {
        assert_eq!(
            engine.parameter_value(target.node(), target.parameter()),
            Some(target.value()),
            "target missing before reset: {target:?}"
        );
    }

    engine.reset();

    assert_eq!(engine.frame_position(), 0);
    for target in &targets {
        assert_eq!(
            engine.parameter_value(target.node(), target.parameter()),
            Some(target.value()),
            "target missing after reset: {target:?}"
        );
    }
}

#[test]
fn reset_keeps_an_open_gate_and_restarts_the_attack() {
    let (mut engine, nodes) = full_chain_engine(SAMPLE_RATE, 64);
    process(
        &mut engine,
        1,
        &[ParameterTarget::new(nodes.envelope_a, GATE, 1.0)],
        &[],
    );
    engine.reset();
    assert_eq!(value(&engine, nodes.envelope_a, GATE), 1.0);

    let output = process(&mut engine, 64, &[], &[]);
    assert!(
        output.iter().any(|sample| sample.abs() > 1e-9),
        "the open gate did not restart the envelope after reset"
    );
}

#[test]
fn the_last_target_for_a_parameter_in_one_slice_wins() {
    let (mut engine, nodes) = full_chain_engine(SAMPLE_RATE, 64);
    process(
        &mut engine,
        1,
        &[
            ParameterTarget::new(nodes.filter, Q, 1.0),
            ParameterTarget::new(nodes.filter, Q, 2.0),
        ],
        &[],
    );

    assert_eq!(engine.dropped_targets(), 0);
    assert_eq!(value(&engine, nodes.filter, Q), 2.0);
}

#[test]
fn a_readback_snapshot_restores_into_a_fresh_graph() {
    let (mut engine, nodes) = full_chain_engine(SAMPLE_RATE, 64);
    process(
        &mut engine,
        1,
        &[
            ParameterTarget::new(nodes.signal_a, WAVEFORM, Waveform::Triangle.code()),
            ParameterTarget::new(nodes.envelope_a, GATE, 1.0),
            ParameterTarget::new(nodes.strip_a, GAIN_DB, -6.0),
            ParameterTarget::new(nodes.filter, CUTOFF, 2_000.0),
        ],
        &[],
    );

    let snapshot: Vec<ParameterTarget> = engine
        .parameters()
        .iter()
        .map(|info| {
            let value = value(&engine, info.node, info.parameter());
            ParameterTarget::new(info.node, info.parameter(), value)
        })
        .collect();
    assert_eq!(snapshot.len(), engine.parameters().len());

    let (mut restored, _) = full_chain_engine(SAMPLE_RATE, 64);
    process(&mut restored, 1, &snapshot, &[]);

    for target in &snapshot {
        assert_eq!(
            restored.parameter_value(target.node(), target.parameter()),
            Some(target.value()),
            "a snapshot value did not restore at {:?}",
            target
        );
    }
    assert_eq!(
        value(&restored, nodes.signal_a, WAVEFORM),
        Waveform::Triangle.code()
    );
    assert_eq!(value(&restored, nodes.strip_a, GAIN_DB), -6.0);
}

#[test]
fn a_gate_target_reads_back_after_the_block_that_applied_it() {
    let (mut engine, nodes) = full_chain_engine(SAMPLE_RATE, 64);
    assert_eq!(value(&engine, nodes.envelope_a, GATE), 0.0);

    process(
        &mut engine,
        1,
        &[ParameterTarget::new(nodes.envelope_a, GATE, 1.0)],
        &[],
    );

    assert_eq!(value(&engine, nodes.envelope_a, GATE), 1.0);
    assert_eq!(
        engine.parameter_value(nodes.envelope_a, ParameterId::new(99)),
        None,
        "an undeclared parameter on a valid node has no readback"
    );
}
