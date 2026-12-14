//! The render path is allocation-free. This is a separate test binary because it installs
//! the allocator guard for its own process only.
//!
//! A test binary is allowed to panic on a failed assertion; the library lints relaxing that
//! are stated here rather than inherited from the crate under test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use assert_no_alloc::assert_no_alloc;
use vn_audio::{
    Engine, EngineBuilder, Event, FREQUENCY, GAIN, Gain, InputBlock, NodeId, OutputBlock, Signal, Sine,
    Source, WAVEFORM, Waveform,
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
