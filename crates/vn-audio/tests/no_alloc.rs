//! The render path is allocation-free. This is a separate test binary because it installs
//! the allocator guard for its own process only.
//!
//! A test binary is allowed to panic on a failed assertion; the library lints relaxing that
//! are stated here rather than inherited from the crate under test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use assert_no_alloc::assert_no_alloc;
use vn_audio::{
    ATTACK, CUTOFF, ENABLED, Engine, EngineBuilder, Event, FILTER_FORM, FILTER_TYPE, FREQUENCY, GAIN,
    GAIN_DB, GATE, Gain, InputBlock, MASTER_GAIN_DB, NodeId, OutputBlock, PAN, ParameterTarget, Q, SUSTAIN,
    Signal, Sine, Source, WAVEFORM, Waveform,
};

#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

fn engine() -> Engine {
    let mut builder = EngineBuilder::new(48_000.0, 64, 0, 2).unwrap();
    let sine = builder.add(Box::new(Sine::new(2, 440.0)));
    let gain = builder.add(Box::new(Gain::new(2, 0.125)));
    builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
    builder.connect(gain, 1, Source::node(sine, 1)).unwrap();
    builder.connect_output(0, Source::node(gain, 0)).unwrap();
    builder.connect_output(1, Source::node(gain, 1)).unwrap();
    builder.build().unwrap()
}

#[test]
fn rendering_allocates_nothing() {
    let mut engine = engine();
    let mut output = vec![0.0; 2 * 64];
    let events = [
        Event::parameter(NodeId::new(1), GAIN, 0, 0.25),
        Event::parameter(NodeId::new(0), FREQUENCY, 32, 660.0),
    ];
    // Warm every code path once outside the guard: the graph, a parameter event and the
    // second channel. A first call that happened to allocate would otherwise fail here for
    // the wrong reason.
    engine
        .process(
            InputBlock::empty(64),
            OutputBlock::new(&mut output, 2, 64, 64),
            &events,
        )
        .unwrap();

    assert_no_alloc(|| {
        for _ in 0..64 {
            engine
                .process(
                    InputBlock::empty(64),
                    OutputBlock::new(&mut output, 2, 64, 64),
                    &events,
                )
                .unwrap();
        }
    });
    assert!(engine.frame_position() >= 64 * 64);
}

fn signal_engine() -> Engine {
    let mut builder = EngineBuilder::new(48_000.0, 64, 0, 2).unwrap();
    let signal = builder.add(Box::new(Signal::new(2, 440.0, Waveform::Sawtooth)));
    let gain = builder.add(Box::new(Gain::new(2, 0.125)));
    builder.connect(gain, 0, Source::node(signal, 0)).unwrap();
    builder.connect(gain, 1, Source::node(signal, 1)).unwrap();
    builder.connect_output(0, Source::node(gain, 0)).unwrap();
    builder.connect_output(1, Source::node(gain, 1)).unwrap();
    builder.build().unwrap()
}

#[test]
fn rendering_a_signal_generator_allocates_nothing() {
    let mut engine = signal_engine();
    let mut output = vec![0.0; 2 * 64];
    let events = [
        Event::parameter(NodeId::new(1), GAIN, 0, 0.25),
        Event::parameter(NodeId::new(0), FREQUENCY, 32, 660.0),
        Event::parameter(NodeId::new(0), WAVEFORM, 16, Waveform::Noise.code()),
    ];
    // Warm the crossfade and the noise path once outside the guard.
    engine
        .process(
            InputBlock::empty(64),
            OutputBlock::new(&mut output, 2, 64, 64),
            &events,
        )
        .unwrap();

    assert_no_alloc(|| {
        for _ in 0..64 {
            engine
                .process(
                    InputBlock::empty(64),
                    OutputBlock::new(&mut output, 2, 64, 64),
                    &events,
                )
                .unwrap();
        }
    });
    assert!(engine.frame_position() >= 64 * 64);
}

fn full_mix_engine() -> (Engine, common::FullChainNodes) {
    common::full_chain_engine(48_000.0, 64)
}

#[test]
fn rendering_the_full_mix_chain_allocates_nothing() {
    let (mut engine, nodes) = full_mix_engine();
    let mut output = vec![0.0; 2 * 64];
    let events = [
        Event::parameter(nodes.signal_a, WAVEFORM, 0, Waveform::Brown.code()),
        Event::parameter(nodes.signal_a, FREQUENCY, 16, 660.0),
        Event::parameter(nodes.envelope_a, GATE, 0, 1.0),
        Event::parameter(nodes.envelope_a, ATTACK, 0, 5.0),
        Event::parameter(nodes.envelope_a, SUSTAIN, 0, 80.0),
        Event::parameter(nodes.strip_a, GAIN_DB, 0, -6.0),
        Event::parameter(nodes.strip_a, PAN, 0, 35.0),
        Event::parameter(nodes.signal_b, WAVEFORM, 0, Waveform::Sweep.code()),
        Event::parameter(nodes.signal_b, FREQUENCY, 32, 880.0),
        Event::parameter(nodes.envelope_b, GATE, 0, 1.0),
        Event::parameter(nodes.envelope_b, ATTACK, 0, 5.0),
        Event::parameter(nodes.strip_b, GAIN_DB, 0, -6.0),
        Event::parameter(nodes.strip_b, PAN, 0, -35.0),
        Event::parameter(nodes.mixer, MASTER_GAIN_DB, 0, -3.0),
        Event::parameter(nodes.dc, ENABLED, 0, 0.0),
        Event::parameter(nodes.filter, FILTER_TYPE, 0, 3.0),
        Event::parameter(nodes.filter, FILTER_FORM, 0, 0.0),
        Event::parameter(nodes.filter, CUTOFF, 0, 2_000.0),
        Event::parameter(nodes.filter, Q, 0, 2.0),
    ];
    engine
        .process(
            InputBlock::empty(64),
            OutputBlock::new(&mut output, 2, 64, 64),
            &events,
        )
        .unwrap();
    assert_no_alloc(|| {
        for _ in 0..64 {
            engine
                .process(
                    InputBlock::empty(64),
                    OutputBlock::new(&mut output, 2, 64, 64),
                    &events,
                )
                .unwrap();
        }
    });
    assert!(engine.frame_position() >= 64 * 64);
    assert!(output.iter().all(|sample| sample.is_finite()));
}

#[test]
fn rendering_with_parameter_targets_allocates_nothing() {
    let (mut engine, nodes) = common::full_chain_engine(48_000.0, 64);
    let mut output = vec![0.0; 2 * 64];
    let targets = [
        ParameterTarget::new(nodes.signal_a, FREQUENCY, 660.0),
        ParameterTarget::new(nodes.envelope_a, GATE, 1.0),
        ParameterTarget::new(nodes.strip_a, GAIN_DB, -6.0),
        ParameterTarget::new(nodes.mixer, MASTER_GAIN_DB, -3.0),
        ParameterTarget::new(nodes.filter, Q, 2.0),
    ];
    // Warm the target-event path and the nodes that receive one, then measure the path.
    engine
        .process_with_targets(
            InputBlock::empty(64),
            OutputBlock::new(&mut output, 2, 64, 64),
            &[],
            &targets,
        )
        .unwrap();
    assert_no_alloc(|| {
        for _ in 0..64 {
            engine
                .process_with_targets(
                    InputBlock::empty(64),
                    OutputBlock::new(&mut output, 2, 64, 64),
                    &[],
                    &targets,
                )
                .unwrap();
        }
    });
    assert_eq!(engine.dropped_targets(), 0);
    assert!(output.iter().all(|sample| sample.is_finite()));
}
