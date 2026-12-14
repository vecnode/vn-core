//! The render path is allocation-free. This is a separate test binary because it installs
//! the allocator guard for its own process only.
//!
//! A test binary is allowed to panic on a failed assertion; the library lints relaxing that
//! are stated here rather than inherited from the crate under test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use assert_no_alloc::assert_no_alloc;
use vn_audio::{
    ATTACK, CUTOFF, ChannelStrip, DcBlocker, ENABLED, Engine, EngineBuilder, Envelope, Event, FILTER_FORM,
    FILTER_TYPE, FREQUENCY, Filter, GAIN, GAIN_DB, GATE, Gain, InputBlock, MASTER_GAIN_DB, Mixer, NodeId,
    OutputBlock, PAN, Q, SUSTAIN, Signal, Sine, Source, WAVEFORM, Waveform,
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

fn full_mix_engine() -> Engine {
    let mut builder = EngineBuilder::new(48_000.0, 64, 0, 2).unwrap();

    let signal_a = builder.add(Box::new(Signal::new(2, 440.0, Waveform::Pink)));
    let envelope_a = builder.add(Box::new(Envelope::new(2)));
    builder.connect(envelope_a, 0, Source::node(signal_a, 0)).unwrap();
    builder.connect(envelope_a, 1, Source::node(signal_a, 1)).unwrap();
    let strip_a = builder.add(Box::new(ChannelStrip::new(-12.0, -25.0)));
    builder.connect(strip_a, 0, Source::node(envelope_a, 0)).unwrap();
    builder.connect(strip_a, 1, Source::node(envelope_a, 1)).unwrap();

    let signal_b = builder.add(Box::new(Signal::new(2, 880.0, Waveform::Noise)));
    let envelope_b = builder.add(Box::new(Envelope::new(2)));
    builder.connect(envelope_b, 0, Source::node(signal_b, 0)).unwrap();
    builder.connect(envelope_b, 1, Source::node(signal_b, 1)).unwrap();
    let strip_b = builder.add(Box::new(ChannelStrip::new(-18.0, 20.0)));
    builder.connect(strip_b, 0, Source::node(envelope_b, 0)).unwrap();
    builder.connect(strip_b, 1, Source::node(envelope_b, 1)).unwrap();

    let mixer = builder.add(Box::new(Mixer::new(2, -6.0)));
    for (input, (node, channel)) in [(strip_a, 0), (strip_a, 1), (strip_b, 0), (strip_b, 1)]
        .into_iter()
        .enumerate()
    {
        builder
            .connect(mixer, input, Source::node(node, channel))
            .unwrap();
    }
    let dc = builder.add(Box::new(DcBlocker::new(2)));
    builder.connect(dc, 0, Source::node(mixer, 0)).unwrap();
    builder.connect(dc, 1, Source::node(mixer, 1)).unwrap();
    let filter = builder.add(Box::new(
        Filter::new(2)
            .with_type(1.0)
            .with_form(1.0)
            .with_cutoff(800.0)
            .with_q(0.71),
    ));
    builder.connect(filter, 0, Source::node(dc, 0)).unwrap();
    builder.connect(filter, 1, Source::node(dc, 1)).unwrap();
    builder.connect_output(0, Source::node(filter, 0)).unwrap();
    builder.connect_output(1, Source::node(filter, 1)).unwrap();
    builder.build().unwrap()
}

#[test]
fn rendering_the_full_mix_chain_allocates_nothing() {
    let mut engine = full_mix_engine();
    let mut output = vec![0.0; 2 * 64];
    let events = [
        Event::parameter(NodeId::new(0), WAVEFORM, 0, Waveform::Brown.code()),
        Event::parameter(NodeId::new(0), FREQUENCY, 16, 660.0),
        Event::parameter(NodeId::new(1), GATE, 0, 1.0),
        Event::parameter(NodeId::new(1), ATTACK, 0, 5.0),
        Event::parameter(NodeId::new(1), SUSTAIN, 0, 80.0),
        Event::parameter(NodeId::new(2), GAIN_DB, 0, -6.0),
        Event::parameter(NodeId::new(2), PAN, 0, 35.0),
        Event::parameter(NodeId::new(3), WAVEFORM, 0, Waveform::Sweep.code()),
        Event::parameter(NodeId::new(3), FREQUENCY, 32, 880.0),
        Event::parameter(NodeId::new(4), GATE, 0, 1.0),
        Event::parameter(NodeId::new(4), ATTACK, 0, 5.0),
        Event::parameter(NodeId::new(5), GAIN_DB, 0, -6.0),
        Event::parameter(NodeId::new(5), PAN, 0, -35.0),
        Event::parameter(NodeId::new(6), MASTER_GAIN_DB, 0, -3.0),
        Event::parameter(NodeId::new(7), ENABLED, 0, 0.0),
        Event::parameter(NodeId::new(8), FILTER_TYPE, 0, 3.0),
        Event::parameter(NodeId::new(8), FILTER_FORM, 0, 0.0),
        Event::parameter(NodeId::new(8), CUTOFF, 0, 2_000.0),
        Event::parameter(NodeId::new(8), Q, 0, 2.0),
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
