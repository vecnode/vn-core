//! Audio-rate modulation and per-voice routing through the prepared graph.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use vn_audio::{
    ChannelStrip, Engine, EngineBuilder, Envelope, Filter, GATE as ENVELOPE_GATE, Gain, InputBlock, Lfo,
    LfoWaveform, ModulationMatrix, NodeKey, OscStack, OutputBlock, ScheduledEvent, Signal, Source,
    VOICE_VELOCITY, VoiceAllocator, VoiceBuilder, VoiceKeySpace, VoiceNodes, VoiceSignal, Waveform,
};

fn render(engine: &mut Engine, frames: usize, channels: usize, events: &[ScheduledEvent]) -> Vec<f64> {
    let mut data = vec![0.0; frames * channels];
    engine
        .process(
            InputBlock::empty(frames),
            OutputBlock::new(&mut data, channels, frames, frames),
            events,
        )
        .expect("the prepared block");
    data
}

fn lfo_filter_engine(depth: f64, frames: usize) -> Engine {
    let mut builder = EngineBuilder::new(48_000.0, frames, 0, 1).expect("the builder");
    let source = builder.add(NodeKey::new(1), Box::new(Signal::new(1, 440.0, Waveform::Sine)));
    let lfo = builder.add(
        NodeKey::new(2),
        Box::new(
            Lfo::new(1, LfoWaveform::Sine)
                .with_smoothing_seconds(0.0)
                .with_waveform_fade_seconds(0.0),
        ),
    );
    let matrix = builder.add(
        NodeKey::new(3),
        Box::new(ModulationMatrix::new(1, 1).with_row(0, 0, depth, false)),
    );
    let filter = builder.add(
        NodeKey::new(4),
        Box::new(
            Filter::new(1)
                .with_cutoff(1_200.0)
                .with_smoothing_seconds(0.0)
                .with_cutoff_modulation(),
        ),
    );
    builder
        .connect(filter, 0, Source::node(source, 0))
        .expect("the audio path");
    builder
        .connect(matrix, 0, Source::node(lfo, 0))
        .expect("the modulation source");
    builder
        .connect(filter, 1, Source::node(matrix, 0))
        .expect("the cutoff input");
    builder
        .connect_output(0, Source::node(filter, 0))
        .expect("the graph output");
    builder.build().expect("the lfo filter graph")
}

fn q_modulated_filter_engine(modulated: bool, frames: usize) -> Engine {
    let mut builder = EngineBuilder::new(48_000.0, frames, 0, 1).expect("the builder");
    let source = builder.add(NodeKey::new(1), Box::new(Signal::new(1, 440.0, Waveform::Sine)));
    let dc = if modulated {
        Some(builder.add(NodeKey::new(3), Box::new(Signal::new(1, 1.0, Waveform::Dc))))
    } else {
        None
    };
    let mut filter = Filter::new(1)
        .with_type(3.0)
        .with_cutoff(440.0)
        .with_q(1.0)
        .with_smoothing_seconds(0.0);
    if modulated {
        filter = filter.with_q_modulation();
    }
    let filter = builder.add(NodeKey::new(2), Box::new(filter));
    builder
        .connect(filter, 0, Source::node(source, 0))
        .expect("the audio input");
    if let Some(dc) = dc {
        builder
            .connect(filter, 1, Source::node(dc, 0))
            .expect("the Q modulation input");
    }
    builder
        .connect_output(0, Source::node(filter, 0))
        .expect("the graph output");
    builder.build().expect("the Q modulation graph")
}

fn velocity_gain_engine(velocity: f64, inverted: bool, frames: usize) -> Engine {
    let mut builder = EngineBuilder::new(48_000.0, frames, 0, 1).expect("the builder");
    let source = builder.add(NodeKey::new(1), Box::new(Signal::new(1, 440.0, Waveform::Sine)));
    let mut signal = VoiceSignal::new();
    assert!(signal.set_parameter(VOICE_VELOCITY, velocity));
    let signal = builder.add(NodeKey::new(2), Box::new(signal));
    let matrix = builder.add(
        NodeKey::new(3),
        Box::new(ModulationMatrix::new(1, 1).with_row(0, 0, 0.5, inverted)),
    );
    let gain = builder.add(
        NodeKey::new(4),
        Box::new(
            Gain::new(1, 1.0)
                .with_smoothing_seconds(0.0)
                .with_gain_modulation(),
        ),
    );
    builder
        .connect(matrix, 0, Source::node(signal, 0))
        .expect("the velocity input");
    builder
        .connect(gain, 0, Source::node(source, 0))
        .expect("the audio input");
    builder
        .connect(gain, 1, Source::node(matrix, 0))
        .expect("the gain modulation input");
    builder
        .connect_output(0, Source::node(gain, 0))
        .expect("the graph output");
    builder.build().expect("the velocity gain graph")
}

fn envelope_gain_engine(frames: usize) -> (Engine, NodeKey) {
    let mut builder = EngineBuilder::new(48_000.0, frames, 0, 1).expect("the builder");
    let source = builder.add(NodeKey::new(1), Box::new(Signal::new(1, 440.0, Waveform::Sine)));
    let dc = builder.add(NodeKey::new(2), Box::new(Signal::new(1, 1.0, Waveform::Dc)));
    let envelope_key = NodeKey::new(3);
    let envelope = builder.add(envelope_key, Box::new(Envelope::new(1)));
    let matrix = builder.add(
        NodeKey::new(4),
        Box::new(ModulationMatrix::new(1, 1).with_row(0, 0, 1.0, false)),
    );
    let gain = builder.add(
        NodeKey::new(5),
        Box::new(
            Gain::new(1, 1.0)
                .with_smoothing_seconds(0.0)
                .with_gain_modulation(),
        ),
    );
    builder
        .connect(envelope, 0, Source::node(dc, 0))
        .expect("the envelope input");
    builder
        .connect(matrix, 0, Source::node(envelope, 0))
        .expect("the envelope source");
    builder
        .connect(gain, 0, Source::node(source, 0))
        .expect("the audio input");
    builder
        .connect(gain, 1, Source::node(matrix, 0))
        .expect("the gain modulation input");
    builder
        .connect_output(0, Source::node(gain, 0))
        .expect("the graph output");
    (builder.build().expect("the envelope gain graph"), envelope_key)
}

fn custom_voice_engine(velocity: f64, frames: usize) -> (Engine, Vec<ScheduledEvent>) {
    let graph = VoiceBuilder::new(2, 48_000.0, frames)
        .build_with(
            |_voice: usize, keys: VoiceKeySpace, builder: &mut EngineBuilder| {
                let signal_key = keys.key(0);
                let signal = builder.add(signal_key, Box::new(VoiceSignal::new()));
                let matrix_key = keys.key(1);
                let matrix = builder.add(
                    matrix_key,
                    Box::new(
                        ModulationMatrix::new(1, 2)
                            .with_row(0, 0, 1.0, false)
                            .with_row(0, 1, 0.5, false),
                    ),
                );
                let oscillator_key = keys.key(2);
                let oscillator = builder.add(
                    oscillator_key,
                    Box::new(OscStack::new(2).with_frequency_modulation()),
                );
                let envelope_key = keys.key(3);
                let envelope = builder.add(envelope_key, Box::new(Envelope::new(2)));
                let filter_key = keys.key(4);
                let filter = builder.add(filter_key, Box::new(Filter::new(2).with_cutoff_modulation()));
                let strip_key = keys.key(5);
                let strip = builder.add(strip_key, Box::new(ChannelStrip::new(-12.0, 0.0)));

                builder
                    .connect(matrix, 0, Source::node(signal, 0))
                    .expect("the velocity source");
                builder
                    .connect(oscillator, 0, Source::node(matrix, 1))
                    .expect("the pitch modulation input");
                builder
                    .connect(filter, 2, Source::node(matrix, 0))
                    .expect("the cutoff modulation input");
                for channel in 0..2 {
                    builder
                        .connect(envelope, channel, Source::node(oscillator, channel))
                        .expect("the envelope audio input");
                    builder
                        .connect(filter, channel, Source::node(envelope, channel))
                        .expect("the filter audio input");
                    builder
                        .connect(strip, channel, Source::node(filter, channel))
                        .expect("the strip audio input");
                }
                Ok(VoiceNodes {
                    oscillator: oscillator_key,
                    envelope: envelope_key,
                    filter_envelope: None,
                    mod_envelope: None,
                    poly_lfo: None,
                    signal: Some(signal_key),
                    matrix: Some(matrix_key),
                    filter: Some(filter_key),
                    gain: None,
                    strip: Some(strip_key),
                    output: strip,
                })
            },
        )
        .expect("the custom voice graph");
    let atlas = graph.atlas.clone();
    let engine = Engine::new(graph.plan);
    let mut allocator = VoiceAllocator::new(2);
    let assignment = allocator.note_on(60, velocity);
    let events = atlas.note_on(assignment, 0);
    (engine, events.as_slice().to_vec())
}

#[test]
fn an_lfo_filter_graph_has_a_deterministic_cutoff_sweep() {
    let frames = 24_000;
    let dry = render(&mut lfo_filter_engine(0.0, frames), frames, 1, &[]);
    let wet = render(&mut lfo_filter_engine(1.0, frames), frames, 1, &[]);
    assert!(dry.iter().all(|sample| sample.is_finite()));
    assert!(wet.iter().all(|sample| sample.is_finite()));
    assert!(
        dry.iter()
            .zip(wet.iter())
            .any(|(dry, wet)| (dry - wet).abs() > 1e-6),
        "the cutoff modulation did not change the output"
    );
    let again = render(&mut lfo_filter_engine(1.0, frames), frames, 1, &[]);
    assert_eq!(wet, again);
}

#[test]
fn the_filter_q_modulation_input_changes_a_band_pass() {
    let frames = 2_048;
    let dry = render(&mut q_modulated_filter_engine(false, frames), frames, 1, &[]);
    let q_modulated = render(&mut q_modulated_filter_engine(true, frames), frames, 1, &[]);
    assert!(dry.iter().all(|sample| sample.is_finite()));
    assert!(q_modulated.iter().all(|sample| sample.is_finite()));
    assert!(
        dry.iter()
            .zip(q_modulated.iter())
            .any(|(dry, wet)| (dry - wet).abs() > 1e-6)
    );
}

#[test]
fn velocity_modulates_gain_and_inversion_changes_the_result() {
    let frames = 512;
    let quiet = render(&mut velocity_gain_engine(0.2, false, frames), frames, 1, &[]);
    let loud = render(&mut velocity_gain_engine(0.8, false, frames), frames, 1, &[]);
    let inverted = render(&mut velocity_gain_engine(0.8, true, frames), frames, 1, &[]);
    assert!(quiet.iter().all(|sample| sample.is_finite()));
    assert!(loud.iter().all(|sample| sample.is_finite()));
    assert!(inverted.iter().all(|sample| sample.is_finite()));
    assert!(quiet.iter().zip(loud.iter()).any(|(a, b)| (a - b).abs() > 1e-6));
    assert!(
        loud.iter()
            .zip(inverted.iter())
            .any(|(a, b)| (a - b).abs() > 1e-6)
    );
}

#[test]
fn an_envelope_source_modulates_gain() {
    let frames = 4_800;
    let (mut closed, envelope) = envelope_gain_engine(frames);
    let quiet = render(&mut closed, frames, 1, &[]);
    let (mut open, _) = envelope_gain_engine(frames);
    let gate = [ScheduledEvent::new(envelope, ENVELOPE_GATE, 0, 1.0)];
    let loud = render(&mut open, frames, 1, &gate);
    assert!(quiet.iter().all(|sample| sample.is_finite()));
    assert!(loud.iter().all(|sample| sample.is_finite()));
    assert!(loud.iter().zip(quiet.iter()).any(|(a, b)| (a - b).abs() > 1e-6));
}

#[test]
fn a_custom_voice_template_routes_velocity_to_pitch_and_cutoff() {
    let frames = 512;
    let (mut low_audio, low_events) = custom_voice_engine(0.1, frames);
    let low = render(&mut low_audio, frames, 2, &low_events);
    let (mut high_audio, high_events) = custom_voice_engine(0.9, frames);
    let high = render(&mut high_audio, frames, 2, &high_events);
    assert!(low.iter().all(|sample| sample.is_finite()));
    assert!(high.iter().all(|sample| sample.is_finite()));
    assert!(low.iter().zip(high.iter()).any(|(a, b)| (a - b).abs() > 1e-6));
}
