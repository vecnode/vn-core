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
    ChannelStrip, DcBlocker, Engine, EngineBuilder, Envelope, Event, FREQUENCY, Filter, GAIN_DB, GATE, Gain,
    GraphError, InputBlock, MASTER_GAIN_DB, Mixer, ModulationRoute, ModulationSource, ModulationTarget,
    NodeKey, OutputBlock, ParameterTarget, PrepareContext, ProcessContext, Processor, Q, RenderError,
    ScheduledEvent, Signal, Sine, Source, VoiceAllocator, VoiceBuilder, Waveform,
};

const SAMPLE_RATE: f64 = 48_000.0;
const BLOCK_FRAMES: usize = 64;
const ITERATIONS: u32 = 20_000;
const WARMUP_ITERATIONS: u32 = 2_000;

struct FullChain {
    engine: Engine,
    signal_a: NodeKey,
    envelope_a: NodeKey,
    strip_a: NodeKey,
    mixer: NodeKey,
    filter: NodeKey,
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
    let sine = builder.add(NodeKey::new(1), Box::new(Sine::new(2, 440.0)));
    let gain = builder.add(NodeKey::new(2), Box::new(Gain::new(2, 0.125)));
    builder.connect(gain, 0, Source::node(sine, 0))?;
    builder.connect(gain, 1, Source::node(sine, 1))?;
    builder.connect_output(0, Source::node(gain, 0))?;
    builder.connect_output(1, Source::node(gain, 1))?;
    builder.build()
}

fn signal_gain() -> Result<Engine, GraphError> {
    let mut builder = EngineBuilder::new(SAMPLE_RATE, BLOCK_FRAMES, 0, 2)?;
    let signal = builder.add(
        NodeKey::new(1),
        Box::new(Signal::new(2, 440.0, Waveform::Sawtooth)),
    );
    let gain = builder.add(NodeKey::new(2), Box::new(Gain::new(2, 0.125)));
    builder.connect(gain, 0, Source::node(signal, 0))?;
    builder.connect(gain, 1, Source::node(signal, 1))?;
    builder.connect_output(0, Source::node(gain, 0))?;
    builder.connect_output(1, Source::node(gain, 1))?;
    builder.build()
}

/// A delay line that declares its own latency, so the compiler aligns the parallel path.
///
/// The reference nodes declare no latency; this fixture is the measurement stand-in for a
/// lookahead node. Its buffer is allocated in `prepare`, off the audio thread.
struct CompensatingDelay {
    channels: usize,
    delay: usize,
    buffers: Vec<Vec<f64>>,
    positions: Vec<usize>,
}

impl CompensatingDelay {
    fn new(channels: usize, delay: usize) -> Self {
        Self {
            channels,
            delay,
            buffers: Vec::new(),
            positions: vec![0; channels],
        }
    }
}

impl Processor for CompensatingDelay {
    fn input_channels(&self) -> usize {
        self.channels
    }

    fn output_channels(&self) -> usize {
        self.channels
    }

    fn latency_frames(&self) -> usize {
        self.delay
    }

    fn prepare(&mut self, _context: &PrepareContext) {
        self.buffers = (0..self.channels).map(|_| vec![0.0; self.delay]).collect();
        self.positions.fill(0);
    }

    fn process(
        &mut self,
        context: &ProcessContext,
        inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        _events: &[Event],
    ) {
        for channel in 0..self.channels {
            let Some(input) = inputs.channel(channel) else {
                return;
            };
            let Some(output) = outputs.channel_mut(channel) else {
                return;
            };
            let Some(buffer) = self.buffers.get_mut(channel) else {
                return;
            };
            let Some(position) = self.positions.get_mut(channel) else {
                return;
            };
            for frame in 0..context.block_frames {
                let Some(index) = buffer.get(*position).copied() else {
                    return;
                };
                let Some(slot) = buffer.get_mut(*position) else {
                    return;
                };
                *slot = input.get(frame).copied().unwrap_or(0.0);
                *position += 1;
                if *position >= self.delay {
                    *position = 0;
                }
                if let Some(destination) = output.get_mut(frame) {
                    *destination = index;
                }
            }
        }
    }
}

/// A generator split into a direct path and a declared-latency path, summed by the mixer.
///
/// The direct path receives the compiler's alignment delay, so this row measures the cost of
/// the compensation buffers on the render path rather than an unaligned graph.
fn compensated_parallel() -> Result<Engine, GraphError> {
    let mut builder = EngineBuilder::new(SAMPLE_RATE, BLOCK_FRAMES, 0, 2)?;
    let source = builder.add(NodeKey::new(1), Box::new(Sine::new(2, 440.0)));
    let delayed = builder.add(NodeKey::new(2), Box::new(CompensatingDelay::new(2, 32)));
    builder.connect(delayed, 0, Source::node(source, 0))?;
    builder.connect(delayed, 1, Source::node(source, 1))?;
    let mixer = builder.add(NodeKey::new(3), Box::new(Mixer::new(2, 0.0)));
    builder.connect(mixer, 0, Source::node(source, 0))?;
    builder.connect(mixer, 1, Source::node(source, 1))?;
    builder.connect(mixer, 2, Source::node(delayed, 0))?;
    builder.connect(mixer, 3, Source::node(delayed, 1))?;
    builder.connect_output(0, Source::node(mixer, 0))?;
    builder.connect_output(1, Source::node(mixer, 1))?;
    builder.build()
}

fn full_chain(schedule_capacity: Option<usize>) -> Result<FullChain, GraphError> {
    let mut builder = EngineBuilder::new(SAMPLE_RATE, BLOCK_FRAMES, 0, 2)?;
    if let Some(capacity) = schedule_capacity {
        builder = builder.with_scheduled_event_capacity(capacity);
    }

    let signal_a_key = NodeKey::new(1);
    let envelope_a_key = NodeKey::new(2);
    let strip_a_key = NodeKey::new(3);
    let signal_b_key = NodeKey::new(4);
    let envelope_b_key = NodeKey::new(5);
    let strip_b_key = NodeKey::new(6);
    let mixer_key = NodeKey::new(7);
    let dc_key = NodeKey::new(8);
    let filter_key = NodeKey::new(9);

    let signal_a = builder.add(signal_a_key, Box::new(Signal::new(2, 440.0, Waveform::Pink)));
    let envelope_a = builder.add(envelope_a_key, Box::new(Envelope::new(2)));
    builder.connect(envelope_a, 0, Source::node(signal_a, 0))?;
    builder.connect(envelope_a, 1, Source::node(signal_a, 1))?;
    let strip_a = builder.add(strip_a_key, Box::new(ChannelStrip::new(-12.0, -25.0)));
    builder.connect(strip_a, 0, Source::node(envelope_a, 0))?;
    builder.connect(strip_a, 1, Source::node(envelope_a, 1))?;

    let signal_b = builder.add(signal_b_key, Box::new(Signal::new(2, 880.0, Waveform::Noise)));
    let envelope_b = builder.add(envelope_b_key, Box::new(Envelope::new(2)));
    builder.connect(envelope_b, 0, Source::node(signal_b, 0))?;
    builder.connect(envelope_b, 1, Source::node(signal_b, 1))?;
    let strip_b = builder.add(strip_b_key, Box::new(ChannelStrip::new(-18.0, 20.0)));
    builder.connect(strip_b, 0, Source::node(envelope_b, 0))?;
    builder.connect(strip_b, 1, Source::node(envelope_b, 1))?;

    let mixer = builder.add(mixer_key, Box::new(Mixer::new(2, -6.0)));
    for (input, (node, channel)) in [(strip_a, 0), (strip_a, 1), (strip_b, 0), (strip_b, 1)]
        .into_iter()
        .enumerate()
    {
        builder.connect(mixer, input, Source::node(node, channel))?;
    }
    let dc = builder.add(dc_key, Box::new(DcBlocker::new(2)));
    builder.connect(dc, 0, Source::node(mixer, 0))?;
    builder.connect(dc, 1, Source::node(mixer, 1))?;
    let filter = builder.add(
        filter_key,
        Box::new(
            Filter::new(2)
                .with_type(1.0)
                .with_form(1.0)
                .with_cutoff(800.0)
                .with_q(0.71),
        ),
    );
    builder.connect(filter, 0, Source::node(dc, 0))?;
    builder.connect(filter, 1, Source::node(dc, 1))?;
    builder.connect_output(0, Source::node(filter, 0))?;
    builder.connect_output(1, Source::node(filter, 1))?;

    Ok(FullChain {
        engine: builder.build()?,
        signal_a: signal_a_key,
        envelope_a: envelope_a_key,
        strip_a: strip_a_key,
        mixer: mixer_key,
        filter: filter_key,
    })
}

fn scheduled_strip_events(chain: &FullChain, count: usize, base_frame: u64) -> Vec<ScheduledEvent> {
    (0..count)
        .map(|index| {
            let frame = base_frame + index as u64 * BLOCK_FRAMES as u64;
            let gain = if index % 2 == 0 { -6.0 } else { -3.0 };
            ScheduledEvent::new(chain.strip_a, GAIN_DB, frame, gain)
        })
        .collect()
}

fn render_once(
    engine: &mut Engine,
    output: &mut [f64],
    frames: usize,
    channels: usize,
    events: &[ScheduledEvent],
    targets: &[ParameterTarget],
) -> Result<(), RenderError> {
    if targets.is_empty() {
        engine.process(
            InputBlock::empty(frames),
            OutputBlock::new(output, channels, frames, frames),
            events,
        )
    } else {
        engine.process_with_targets(
            InputBlock::empty(frames),
            OutputBlock::new(output, channels, frames, frames),
            events,
            targets,
        )
    }
}

fn measure(
    name: &str,
    engine: &mut Engine,
    preloaded_events: &[ScheduledEvent],
    targets: &[ParameterTarget],
    node_io_channels: usize,
) {
    let frames = engine.max_block_frames();
    let channels = engine.output_channels();
    let mut output = vec![0.0_f64; channels * frames];
    let warmup = WARMUP_ITERATIONS.min(ITERATIONS);

    // Preloaded events are for frames after the warm-up. Submit them with the first warm-up
    // block; the engine retains them until the measured blocks that contain their frames.
    for iteration in 0..warmup {
        let events = if iteration == 0 { preloaded_events } else { &[] };
        if let Err(error) = render_once(engine, &mut output, frames, channels, events, targets) {
            eprintln!("{name} failed during warm-up: {error}");
            std::process::exit(1);
        }
    }

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        if let Err(error) = render_once(engine, &mut output, black_box(frames), channels, &[], targets) {
            eprintln!("{name} failed during measurement: {error}");
            std::process::exit(1);
        }
    }
    let elapsed = start.elapsed();
    black_box(output[0]);

    if engine.dropped_events() != 0 || engine.dropped_targets() != 0 {
        eprintln!(
            "{name} rejected {} event(s) and {} target(s) during the baseline",
            engine.dropped_events(),
            engine.dropped_targets()
        );
        std::process::exit(1);
    }

    let ns_per_frame = elapsed.as_nanos() as f64 / (f64::from(ITERATIONS) * frames as f64);
    let realtime = (1.0e9 / ns_per_frame) / SAMPLE_RATE;
    let io_bytes = node_io_channels * frames * size_of::<f64>();
    println!("{name:<28} {ns_per_frame:>8.2} ns/frame  {realtime:>8.0}x real-time  {io_bytes:>7} B node I/O");
}

fn route(source: ModulationSource, target: ModulationTarget, depth: f64) -> ModulationRoute {
    ModulationRoute {
        source,
        target,
        depth,
    }
}

fn routed_synth() -> Result<(Engine, Vec<ScheduledEvent>, usize), String> {
    let routes = [
        route(ModulationSource::Velocity, ModulationTarget::AmpGain, 1.0),
        route(ModulationSource::PolyLfo, ModulationTarget::Cutoff, 0.2),
        route(ModulationSource::MonoLfo1, ModulationTarget::Cutoff, 0.2),
        route(
            ModulationSource::AmplitudeEnvelope,
            ModulationTarget::Osc1Tune,
            0.1,
        ),
        route(ModulationSource::StepSequencer, ModulationTarget::Cutoff, 0.2),
        route(ModulationSource::ModWheel, ModulationTarget::MasterGain, 0.1),
        route(ModulationSource::ModWheel, ModulationTarget::DistortionDrive, 0.1),
    ];
    let graph = VoiceBuilder::new(8, SAMPLE_RATE, BLOCK_FRAMES)
        .with_shared_lfo_count(2)
        .with_filter_envelope(true)
        .with_mod_envelope(true)
        .with_poly_lfo(true)
        .with_envelope_time_modulation(true)
        .with_effects(true)
        .with_step_sequencer(true)
        .with_modulation_readback(true)
        .build_routed(&routes)
        .map_err(|error| error.to_string())?;
    let io_channels = graph
        .plan
        .node_infos()
        .map(|info| info.input_channels + info.output_channels)
        .sum();
    let atlas = graph.atlas.clone();
    let mut allocator = VoiceAllocator::new(8);
    let mut events = Vec::new();
    for note in 60_u8..68 {
        let assignment = allocator.note_on(note, 0.8);
        let batch = atlas.note_on(assignment, 0);
        events.extend_from_slice(batch.as_slice());
    }
    Ok((Engine::new(graph.plan), events, io_channels))
}

fn main() {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    println!(
        "vn-audio render baseline: {os}/{arch}, {SAMPLE_RATE:.0} Hz, {BLOCK_FRAMES}-frame blocks, \
         {ITERATIONS} measured blocks after warm-up"
    );

    let mut engine = build("sine + gain", sine_gain);
    measure("sine + gain", &mut engine, &[], &[], 6);

    let mut engine = build("signal + gain", signal_gain);
    measure("signal + gain", &mut engine, &[], &[], 6);

    let mut engine = build("parallel delay, compensated", compensated_parallel);
    measure("parallel delay, compensated", &mut engine, &[], &[], 12);

    let mut chain = match full_chain(None) {
        Ok(chain) => chain,
        Err(error) => {
            eprintln!("could not build full chain: {error}");
            std::process::exit(1);
        }
    };
    measure("full chain, no events", &mut chain.engine, &[], &[], 34);

    let mut chain = match full_chain(None) {
        Ok(chain) => chain,
        Err(error) => {
            eprintln!("could not build full chain with targets: {error}");
            std::process::exit(1);
        }
    };
    let targets = [
        ParameterTarget::new(chain.signal_a, FREQUENCY, 660.0),
        ParameterTarget::new(chain.envelope_a, GATE, 1.0),
        ParameterTarget::new(chain.strip_a, GAIN_DB, -6.0),
        ParameterTarget::new(chain.mixer, MASTER_GAIN_DB, -3.0),
        ParameterTarget::new(chain.filter, Q, 2.0),
    ];
    measure("full chain, 5 targets", &mut chain.engine, &[], &targets, 34);

    let mut chain = match full_chain(Some(ITERATIONS as usize)) {
        Ok(chain) => chain,
        Err(error) => {
            eprintln!("could not build full chain with a schedule: {error}");
            std::process::exit(1);
        }
    };
    let base_frame = u64::from(WARMUP_ITERATIONS.min(ITERATIONS)) * BLOCK_FRAMES as u64;
    let events = scheduled_strip_events(&chain, ITERATIONS as usize, base_frame);
    measure("full chain, 1 event/block", &mut chain.engine, &events, &[], 34);

    let (mut engine, events, io_channels) = match routed_synth() {
        Ok(result) => result,
        Err(error) => {
            eprintln!("could not build routed synth: {error}");
            std::process::exit(1);
        }
    };
    measure("routed synth, 8 voices", &mut engine, &events, &[], io_channels);
}
