//! A dependency-free stopping watch on representative audio chains.
//!
//! No harness and no dependency: `cargo bench -p vn-audio` prints one line per chain.
//! The numbers are wall time on the machine that runs it, not a promise about another one.
//! They belong to a measurement record, not to the correctness gate.
//!
//! The memory figure is the fixed node I/O footprint of the fixture, calculated from its
//! declared channel counts and the prepared block. Event slots, processor state and allocator
//! metadata are not included.

use std::hint::black_box;
use std::mem::size_of;
use std::time::Instant;

use vn_audio::{
    ATTACK, CUTOFF, ChannelStrip, DcBlocker, ENABLED, Engine, EngineBuilder, Envelope, Event, FILTER_FORM,
    FILTER_TYPE, FREQUENCY, Filter, GAIN_DB, GATE, Gain, GraphError, InputBlock, MASTER_GAIN_DB, Mixer,
    NodeId, OutputBlock, PAN, Q, SUSTAIN, Signal, Sine, Source, WAVEFORM, Waveform,
};

const SAMPLE_RATE: f64 = 48_000.0;
const BLOCK_FRAMES: usize = 64;
const ITERATIONS: u32 = 20_000;

struct FullChain {
    engine: Engine,
    signal_a: NodeId,
    envelope_a: NodeId,
    strip_a: NodeId,
    signal_b: NodeId,
    envelope_b: NodeId,
    strip_b: NodeId,
    mixer: NodeId,
    dc: NodeId,
    filter: NodeId,
}

fn build(name: &str, make: impl FnOnce() -> Result<Engine, GraphError>) -> Engine {
    match make() {
        Ok(engine) => engine,
        Err(error) => {
            eprintln!("could not build {name}: {error}");
            std::process::exit(1);
        }
    }
}

fn sine_gain() -> Result<Engine, GraphError> {
    let mut builder = EngineBuilder::new(SAMPLE_RATE, BLOCK_FRAMES, 0, 2)?;
    let sine = builder.add(Box::new(Sine::new(2, 440.0)));
    let gain = builder.add(Box::new(Gain::new(2, 0.125)));
    builder.connect(gain, 0, Source::node(sine, 0))?;
    builder.connect(gain, 1, Source::node(sine, 1))?;
    builder.connect_output(0, Source::node(gain, 0))?;
    builder.connect_output(1, Source::node(gain, 1))?;
    builder.build()
}

fn signal_gain() -> Result<Engine, GraphError> {
    let mut builder = EngineBuilder::new(SAMPLE_RATE, BLOCK_FRAMES, 0, 2)?;
    let signal = builder.add(Box::new(Signal::new(2, 440.0, Waveform::Sawtooth)));
    let gain = builder.add(Box::new(Gain::new(2, 0.125)));
    builder.connect(gain, 0, Source::node(signal, 0))?;
    builder.connect(gain, 1, Source::node(signal, 1))?;
    builder.connect_output(0, Source::node(gain, 0))?;
    builder.connect_output(1, Source::node(gain, 1))?;
    builder.build()
}

fn full_chain() -> Result<FullChain, GraphError> {
    let mut builder = EngineBuilder::new(SAMPLE_RATE, BLOCK_FRAMES, 0, 2)?;

    let signal_a = builder.add(Box::new(Signal::new(2, 440.0, Waveform::Pink)));
    let envelope_a = builder.add(Box::new(Envelope::new(2)));
    builder.connect(envelope_a, 0, Source::node(signal_a, 0))?;
    builder.connect(envelope_a, 1, Source::node(signal_a, 1))?;
    let strip_a = builder.add(Box::new(ChannelStrip::new(-12.0, -25.0)));
    builder.connect(strip_a, 0, Source::node(envelope_a, 0))?;
    builder.connect(strip_a, 1, Source::node(envelope_a, 1))?;

    let signal_b = builder.add(Box::new(Signal::new(2, 880.0, Waveform::Noise)));
    let envelope_b = builder.add(Box::new(Envelope::new(2)));
    builder.connect(envelope_b, 0, Source::node(signal_b, 0))?;
    builder.connect(envelope_b, 1, Source::node(signal_b, 1))?;
    let strip_b = builder.add(Box::new(ChannelStrip::new(-18.0, 20.0)));
    builder.connect(strip_b, 0, Source::node(envelope_b, 0))?;
    builder.connect(strip_b, 1, Source::node(envelope_b, 1))?;

    let mixer = builder.add(Box::new(Mixer::new(2, -6.0)));
    for (input, (node, channel)) in [(strip_a, 0), (strip_a, 1), (strip_b, 0), (strip_b, 1)]
        .into_iter()
        .enumerate()
    {
        builder.connect(mixer, input, Source::node(node, channel))?;
    }
    let dc = builder.add(Box::new(DcBlocker::new(2)));
    builder.connect(dc, 0, Source::node(mixer, 0))?;
    builder.connect(dc, 1, Source::node(mixer, 1))?;
    let filter = builder.add(Box::new(
        Filter::new(2)
            .with_type(1.0)
            .with_form(1.0)
            .with_cutoff(800.0)
            .with_q(0.71),
    ));
    builder.connect(filter, 0, Source::node(dc, 0))?;
    builder.connect(filter, 1, Source::node(dc, 1))?;
    builder.connect_output(0, Source::node(filter, 0))?;
    builder.connect_output(1, Source::node(filter, 1))?;

    Ok(FullChain {
        engine: builder.build()?,
        signal_a,
        envelope_a,
        strip_a,
        signal_b,
        envelope_b,
        strip_b,
        mixer,
        dc,
        filter,
    })
}

fn full_chain_events(chain: &FullChain) -> Vec<Event> {
    let mut events = vec![
        Event::parameter(chain.signal_a, WAVEFORM, 0, Waveform::Brown.code()),
        Event::parameter(chain.signal_a, FREQUENCY, 16, 660.0),
        Event::parameter(chain.envelope_a, GATE, 0, 1.0),
        Event::parameter(chain.envelope_a, ATTACK, 0, 5.0),
        Event::parameter(chain.envelope_a, SUSTAIN, 0, 80.0),
        Event::parameter(chain.strip_a, GAIN_DB, 0, -6.0),
        Event::parameter(chain.strip_a, PAN, 0, 35.0),
        Event::parameter(chain.signal_b, WAVEFORM, 0, Waveform::Sweep.code()),
        Event::parameter(chain.signal_b, FREQUENCY, 32, 880.0),
        Event::parameter(chain.envelope_b, GATE, 0, 1.0),
        Event::parameter(chain.envelope_b, ATTACK, 0, 5.0),
        Event::parameter(chain.strip_b, GAIN_DB, 0, -6.0),
        Event::parameter(chain.strip_b, PAN, 0, -35.0),
        Event::parameter(chain.mixer, MASTER_GAIN_DB, 0, -3.0),
        Event::parameter(chain.dc, ENABLED, 0, 0.0),
        Event::parameter(chain.filter, FILTER_TYPE, 0, 3.0),
        Event::parameter(chain.filter, FILTER_FORM, 0, 0.0),
        Event::parameter(chain.filter, CUTOFF, 0, 2_000.0),
        Event::parameter(chain.filter, Q, 0, 2.0),
    ];
    events.sort_by_key(|event| event.frame());
    events
}

fn measure(name: &str, engine: &mut Engine, events: &[Event], node_io_channels: usize) {
    let frames = engine.max_block_frames();
    let channels = engine.output_channels();
    let mut output = vec![0.0_f64; channels * frames];
    let warmup = ITERATIONS.min(2_000);

    for _ in 0..warmup {
        if let Err(error) = engine.process(
            InputBlock::empty(frames),
            OutputBlock::new(&mut output, channels, frames, frames),
            black_box(events),
        ) {
            eprintln!("{name} failed during warm-up: {error}");
            std::process::exit(1);
        }
    }

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        if let Err(error) = engine.process(
            InputBlock::empty(black_box(frames)),
            OutputBlock::new(&mut output, channels, frames, frames),
            black_box(events),
        ) {
            eprintln!("{name} failed during measurement: {error}");
            std::process::exit(1);
        }
    }
    let elapsed = start.elapsed();
    black_box(output[0]);

    let ns_per_frame = elapsed.as_nanos() as f64 / (f64::from(ITERATIONS) * frames as f64);
    let realtime = (1.0e9 / ns_per_frame) / SAMPLE_RATE;
    let io_bytes = node_io_channels * frames * size_of::<f64>();
    println!("{name:<28} {ns_per_frame:>8.2} ns/frame  {realtime:>8.0}x real-time  {io_bytes:>7} B node I/O");
}

fn run(name: &str, engine: &mut Engine, events: &[Event], node_io_channels: usize) {
    measure(name, engine, events, node_io_channels);
}

fn main() {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    println!(
        "vn-audio render baseline: {os}/{arch}, {SAMPLE_RATE:.0} Hz, {BLOCK_FRAMES}-frame blocks, \
         {ITERATIONS} measured blocks after warm-up"
    );

    let mut engine = build("sine + gain", sine_gain);
    run("sine + gain", &mut engine, &[], 6);

    let mut engine = build("signal + gain", signal_gain);
    run("signal + gain", &mut engine, &[], 6);

    let chain = full_chain();
    let mut chain = match chain {
        Ok(chain) => chain,
        Err(error) => {
            eprintln!("could not build full chain: {error}");
            std::process::exit(1);
        }
    };
    run("full chain, no events", &mut chain.engine, &[], 34);

    let mut chain = match full_chain() {
        Ok(chain) => chain,
        Err(error) => {
            eprintln!("could not build full chain with events: {error}");
            std::process::exit(1);
        }
    };
    let events = full_chain_events(&chain);
    measure("full chain, 19 events", &mut chain.engine, &events, 34);
}
