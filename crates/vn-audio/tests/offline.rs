//! Tests for the public offline render driver.
//!
//! The driver is a thin wrapper over the same block path: it must start at the engine's current
//! frame, copy planar external input, apply the first targets and schedule once, retain future
//! events and report a bad buffer shape before rendering.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use vn_audio::{
    Engine, EngineBuilder, GAIN, Gain, InputBlock, NodeKey, OfflineError, OutputBlock, ParameterTarget,
    ScheduledEvent, Sine, Source,
};

const BLOCK: usize = 8;

fn gain_engine(max_block: usize) -> (Engine, NodeKey) {
    let mut builder = EngineBuilder::new(48_000.0, max_block, 0, 1).unwrap();
    let sine = builder.add(NodeKey::new(1), Box::new(Sine::new(1, 440.0)));
    let gain = builder.add(
        NodeKey::new(2),
        Box::new(Gain::new(1, 0.5).with_smoothing_seconds(0.0)),
    );
    builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
    builder.connect_output(0, Source::node(gain, 0)).unwrap();
    (builder.build().unwrap(), NodeKey::new(2))
}

fn input_gain_engine(max_block: usize) -> Engine {
    let mut builder = EngineBuilder::new(48_000.0, max_block, 1, 1).unwrap();
    let gain = builder.add(
        NodeKey::new(1),
        Box::new(Gain::new(1, 0.5).with_smoothing_seconds(0.0)),
    );
    builder.connect(gain, 0, Source::input(0)).unwrap();
    builder.connect_output(0, Source::node(gain, 0)).unwrap();
    builder.build().unwrap()
}

fn output_slices(outputs: &mut [Vec<f64>]) -> Vec<&mut [f64]> {
    outputs.iter_mut().map(Vec::as_mut_slice).collect()
}

fn value(engine: &Engine, node: NodeKey) -> f64 {
    engine
        .parameter_value(node, GAIN)
        .expect("the gain node declares its gain")
}

#[test]
fn the_driver_starts_at_the_current_frame_and_retains_future_events() {
    let (mut engine, gain) = gain_engine(BLOCK);
    let mut warm = [0.0; BLOCK];
    engine
        .process(
            InputBlock::empty(BLOCK),
            OutputBlock::new(&mut warm, 1, BLOCK, BLOCK),
            &[],
        )
        .unwrap();
    assert_eq!(engine.frame_position(), BLOCK as u64);

    let no_inputs: [&[f64]; 0] = [];
    let events = [ScheduledEvent::new(gain, GAIN, 20, 0.25)];
    let targets = [ParameterTarget::new(gain, GAIN, 0.4)];
    let mut outputs = vec![vec![0.0; BLOCK]];
    engine
        .render_offline(
            &no_inputs,
            &mut output_slices(&mut outputs),
            BLOCK,
            &events,
            &targets,
        )
        .unwrap();

    assert_eq!(engine.frame_position(), 2 * BLOCK as u64);
    assert_eq!(
        value(&engine, gain),
        0.4,
        "the first target must apply at the driver's current frame"
    );

    engine
        .render_offline(&no_inputs, &mut output_slices(&mut outputs), BLOCK, &[], &[])
        .unwrap();

    assert_eq!(engine.frame_position(), 3 * BLOCK as u64);
    assert_eq!(value(&engine, gain), 0.25);
    assert_eq!(engine.dropped_events(), 0);
}

#[test]
fn the_driver_copies_external_input_across_several_blocks() {
    let mut engine = input_gain_engine(BLOCK);
    let input: Vec<f64> = (0..10).map(|index| index as f64).collect();
    let inputs = [input.as_slice()];
    let mut outputs = vec![vec![0.0; input.len()]];

    engine
        .render_offline(&inputs, &mut output_slices(&mut outputs), input.len(), &[], &[])
        .unwrap();

    let expected: Vec<f64> = input.iter().map(|sample| sample * 0.5).collect();
    assert_eq!(outputs[0], expected);
    assert_eq!(engine.frame_position(), input.len() as u64);
}

#[test]
fn output_beyond_the_span_is_untouched() {
    let mut engine = input_gain_engine(BLOCK);
    let input: Vec<f64> = (0..10).map(|index| index as f64).collect();
    let inputs = [input.as_slice()];
    let mut outputs = vec![vec![9.0; input.len()]];

    engine
        .render_offline(&inputs, &mut output_slices(&mut outputs), BLOCK, &[], &[])
        .unwrap();

    let expected: Vec<f64> = input[..BLOCK].iter().map(|sample| sample * 0.5).collect();
    assert_eq!(&outputs[0][..BLOCK], expected.as_slice());
    assert_eq!(&outputs[0][BLOCK..], &[9.0, 9.0][..]);
}

#[test]
fn the_driver_rejects_bad_buffer_shapes_before_rendering() {
    let mut engine = input_gain_engine(BLOCK);
    let input = [1.0; BLOCK];
    let inputs = [input.as_slice()];
    let no_inputs: [&[f64]; 0] = [];
    let frames = BLOCK;

    let mut left = [0.0; BLOCK];
    let mut right = [0.0; BLOCK];
    let mut two_outputs = [left.as_mut_slice(), right.as_mut_slice()];
    assert_eq!(
        engine
            .render_offline(&inputs, &mut two_outputs, frames, &[], &[])
            .unwrap_err(),
        OfflineError::OutputChannels { expected: 1, got: 2 }
    );

    let mut output = [0.0; BLOCK];
    let mut one_output = [output.as_mut_slice()];
    assert_eq!(
        engine
            .render_offline(&no_inputs, &mut one_output, frames, &[], &[])
            .unwrap_err(),
        OfflineError::InputChannels { expected: 1, got: 0 }
    );

    let short = [1.0; 4];
    let short_inputs = [short.as_slice()];
    let mut output = [0.0; BLOCK];
    let mut one_output = [output.as_mut_slice()];
    assert_eq!(
        engine
            .render_offline(&short_inputs, &mut one_output, frames, &[], &[])
            .unwrap_err(),
        OfflineError::InputChannelTooShort {
            channel: 0,
            available: 4,
            required: BLOCK,
        }
    );

    let mut short_output = [0.0; 4];
    let full_inputs = [input.as_slice()];
    let mut short_outputs = [short_output.as_mut_slice()];
    assert_eq!(
        engine
            .render_offline(&full_inputs, &mut short_outputs, frames, &[], &[])
            .unwrap_err(),
        OfflineError::OutputChannelTooShort {
            channel: 0,
            available: 4,
            required: BLOCK,
        }
    );

    assert_eq!(engine.frame_position(), 0);
    assert_eq!(engine.dropped_events(), 0);
    assert_eq!(engine.dropped_targets(), 0);
}

#[test]
fn a_zero_span_does_not_apply_controls() {
    let (mut engine, gain) = gain_engine(BLOCK);
    let no_inputs: [&[f64]; 0] = [];
    let mut outputs = vec![Vec::new()];
    engine
        .render_offline(
            &no_inputs,
            &mut output_slices(&mut outputs),
            0,
            &[ScheduledEvent::new(gain, GAIN, 0, 0.75)],
            &[ParameterTarget::new(gain, GAIN, 0.25)],
        )
        .unwrap();

    assert_eq!(engine.frame_position(), 0);
    assert_eq!(value(&engine, gain), 0.5);

    let mut outputs = vec![vec![0.0; BLOCK]];
    engine
        .render_offline(&no_inputs, &mut output_slices(&mut outputs), BLOCK, &[], &[])
        .unwrap();
    assert_eq!(value(&engine, gain), 0.5);
}
