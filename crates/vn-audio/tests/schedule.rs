//! Tests for the absolute scheduled-event timeline.
//!
//! A scheduled event is held until the block that contains its frame, then converted to a
//! block-local processor event. The tests cover future retention, exact frames, ordering,
//! duplicate resolution, late and invalid events, schedule pressure and the priority of an
//! immediate target over an event at the same frame.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use vn_audio::{
    Engine, EngineBuilder, GAIN, Gain, InputBlock, NodeKey, OutputBlock, ParameterId, ParameterTarget,
    ScheduledEvent, Sine, Source,
};

const RATES: [f64; 3] = [44_100.0, 48_000.0, 96_000.0];
const BLOCK: usize = 8;

fn gain_engine(sample_rate: f64, capacity: usize) -> (Engine, NodeKey) {
    let mut builder = EngineBuilder::new(sample_rate, BLOCK, 0, 1)
        .unwrap()
        .with_scheduled_event_capacity(capacity);
    let sine = builder.add(NodeKey::new(1), Box::new(Sine::new(1, 440.0)));
    let gain = builder.add(
        NodeKey::new(2),
        Box::new(Gain::new(1, 0.5).with_smoothing_seconds(0.0)),
    );
    builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
    builder.connect_output(0, Source::node(gain, 0)).unwrap();
    (builder.build().unwrap(), NodeKey::new(2))
}

fn render(engine: &mut Engine, events: &[ScheduledEvent], targets: &[ParameterTarget]) -> Vec<f64> {
    let mut output = vec![0.0; BLOCK];
    engine
        .process_with_targets(
            InputBlock::empty(BLOCK),
            OutputBlock::new(&mut output, 1, BLOCK, BLOCK),
            events,
            targets,
        )
        .unwrap();
    output
}

fn value(engine: &Engine, node: NodeKey) -> f64 {
    engine
        .parameter_value(node, GAIN)
        .expect("the gain node declares its gain")
}

#[test]
fn a_future_event_is_retained_until_its_block() {
    let (mut engine, gain) = gain_engine(48_000.0, 16);
    let _ = render(&mut engine, &[ScheduledEvent::new(gain, GAIN, 10, 0.25)], &[]);

    assert_eq!(
        value(&engine, gain),
        0.5,
        "an event in the first block must not reach a frame beyond that block"
    );

    let _ = render(&mut engine, &[], &[]);
    assert_eq!(value(&engine, gain), 0.25);
}

#[test]
fn an_event_applies_at_its_exact_sample() {
    let mut builder = EngineBuilder::new(48_000.0, BLOCK, 1, 1).unwrap();
    let gain = builder.add(
        NodeKey::new(1),
        Box::new(Gain::new(1, 0.0).with_smoothing_seconds(0.0)),
    );
    builder.connect(gain, 0, Source::input(0)).unwrap();
    builder.connect_output(0, Source::node(gain, 0)).unwrap();
    let mut engine = builder.build().unwrap();
    let input = [1.0; BLOCK];
    let mut output = [0.0; BLOCK];

    engine
        .process(
            InputBlock::new(&input, 1, BLOCK, BLOCK),
            OutputBlock::new(&mut output, 1, BLOCK, BLOCK),
            &[ScheduledEvent::new(NodeKey::new(1), GAIN, 2, 0.5)],
        )
        .unwrap();

    assert_eq!(output, [0.0, 0.0, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5]);
}

#[test]
fn events_are_ordered_by_absolute_frame_not_by_arrival() {
    let (mut engine, gain) = gain_engine(48_000.0, 16);
    let events = [
        ScheduledEvent::new(gain, GAIN, 10, 0.3),
        ScheduledEvent::new(gain, GAIN, 4, 0.7),
    ];

    let _ = render(&mut engine, &events, &[]);
    assert_eq!(value(&engine, gain), 0.7);

    let _ = render(&mut engine, &[], &[]);
    assert_eq!(value(&engine, gain), 0.3);
}

#[test]
fn same_frame_events_follow_arrival_order() {
    for sample_rate in RATES {
        let (mut engine, gain) = gain_engine(sample_rate, 16);
        let events = [
            ScheduledEvent::new(gain, GAIN, 4, 0.2),
            ScheduledEvent::new(gain, GAIN, 4, 0.8),
        ];

        let _ = render(&mut engine, &events, &[]);

        assert_eq!(
            value(&engine, gain),
            0.8,
            "the last same-frame assignment must win at {sample_rate} Hz"
        );
    }
}

#[test]
fn an_event_at_the_block_end_waits_for_the_next_block() {
    let (mut engine, gain) = gain_engine(48_000.0, 16);
    let _ = render(
        &mut engine,
        &[ScheduledEvent::new(gain, GAIN, BLOCK as u64, 0.25)],
        &[],
    );
    assert_eq!(value(&engine, gain), 0.5);

    let _ = render(&mut engine, &[], &[]);
    assert_eq!(value(&engine, gain), 0.25);
}

#[test]
fn a_late_event_is_rejected_and_counted() {
    for sample_rate in RATES {
        let (mut engine, gain) = gain_engine(sample_rate, 16);
        let _ = render(&mut engine, &[], &[]);
        assert_eq!(engine.frame_position(), BLOCK as u64);

        let _ = render(&mut engine, &[ScheduledEvent::new(gain, GAIN, 4, 0.9)], &[]);

        assert_eq!(engine.dropped_events(), 1);
        assert_eq!(value(&engine, gain), 0.5);
    }
}

#[test]
fn invalid_events_are_rejected_without_changing_a_valid_one() {
    for sample_rate in RATES {
        let (mut engine, gain) = gain_engine(sample_rate, 16);
        let events = [
            ScheduledEvent::new(gain, GAIN, 0, 0.25),
            ScheduledEvent::new(NodeKey::new(99), GAIN, 0, 0.5),
            ScheduledEvent::new(gain, ParameterId::new(99), 0, 0.5),
            ScheduledEvent::new(gain, GAIN, 0, f64::NAN),
        ];

        let _ = render(&mut engine, &events, &[]);

        assert_eq!(engine.dropped_events(), 3);
        assert_eq!(value(&engine, gain), 0.25);
    }
}

#[test]
fn a_finite_out_of_range_value_reaches_the_processor_safety_clamp() {
    let (mut engine, gain) = gain_engine(48_000.0, 16);
    let _ = render(&mut engine, &[ScheduledEvent::new(gain, GAIN, 0, 99.0)], &[]);

    assert_eq!(engine.dropped_events(), 0);
    assert_eq!(
        value(&engine, gain),
        16.0,
        "the descriptor is an editor range; the processor clamps the delivered value"
    );
}

#[test]
fn same_frame_events_from_separate_calls_keep_arrival_order() {
    let (mut engine, gain) = gain_engine(48_000.0, 16);
    let _ = render(&mut engine, &[ScheduledEvent::new(gain, GAIN, 12, 0.2)], &[]);
    assert_eq!(value(&engine, gain), 0.5);

    let _ = render(&mut engine, &[ScheduledEvent::new(gain, GAIN, 12, 0.8)], &[]);
    assert_eq!(value(&engine, gain), 0.8);
    assert_eq!(engine.dropped_events(), 0);
}

#[test]
fn an_overflow_keeps_accepted_events_and_frees_capacity() {
    let (mut engine, gain) = gain_engine(48_000.0, 2);
    let events = [
        ScheduledEvent::new(gain, GAIN, 8, 0.2),
        ScheduledEvent::new(gain, GAIN, 12, 0.8),
        ScheduledEvent::new(gain, GAIN, 16, 0.9),
    ];

    let _ = render(&mut engine, &events, &[ParameterTarget::new(gain, GAIN, 0.25)]);
    assert_eq!(engine.dropped_events(), 1);
    assert_eq!(value(&engine, gain), 0.25);

    let _ = render(&mut engine, &[], &[]);
    assert_eq!(value(&engine, gain), 0.8);

    let _ = render(&mut engine, &[ScheduledEvent::new(gain, GAIN, 16, 0.9)], &[]);
    assert_eq!(value(&engine, gain), 0.9);
    assert_eq!(engine.dropped_events(), 1);
}

#[test]
fn a_zero_capacity_schedule_refuses_events_but_keeps_the_target() {
    let (mut engine, gain) = gain_engine(48_000.0, 0);
    let _ = render(
        &mut engine,
        &[ScheduledEvent::new(gain, GAIN, 0, 0.75)],
        &[ParameterTarget::new(gain, GAIN, 0.25)],
    );

    assert_eq!(engine.dropped_events(), 1);
    assert_eq!(engine.dropped_targets(), 0);
    assert_eq!(value(&engine, gain), 0.25);
}

#[test]
fn reset_keeps_the_cumulative_drop_counters() {
    let (mut engine, gain) = gain_engine(48_000.0, 16);
    let _ = render(
        &mut engine,
        &[ScheduledEvent::new(NodeKey::new(99), GAIN, 0, 0.5)],
        &[ParameterTarget::new(gain, GAIN, f64::NAN)],
    );
    assert_eq!(engine.dropped_events(), 1);
    assert_eq!(engine.dropped_targets(), 1);

    engine.reset();

    assert_eq!(engine.frame_position(), 0);
    assert_eq!(engine.dropped_events(), 1);
    assert_eq!(engine.dropped_targets(), 1);
}

#[test]
fn a_zero_frame_block_accepts_no_control() {
    let (mut engine, gain) = gain_engine(48_000.0, 16);
    let mut output = [0.0; BLOCK];
    engine
        .process_with_targets(
            InputBlock::empty(0),
            OutputBlock::new(&mut output, 1, BLOCK, 0),
            &[ScheduledEvent::new(gain, GAIN, 0, 0.75)],
            &[ParameterTarget::new(gain, GAIN, 0.25)],
        )
        .unwrap();

    assert_eq!(engine.frame_position(), 0);
    assert_eq!(engine.dropped_events(), 0);
    assert_eq!(engine.dropped_targets(), 0);
    assert_eq!(value(&engine, gain), 0.5);

    let _ = render(&mut engine, &[], &[]);
    assert_eq!(value(&engine, gain), 0.5);
}

#[test]
fn reset_discards_pending_events_but_keeps_targets() {
    let (mut engine, gain) = gain_engine(48_000.0, 16);
    let _ = render(
        &mut engine,
        &[ScheduledEvent::new(gain, GAIN, 10, 0.75)],
        &[ParameterTarget::new(gain, GAIN, 0.25)],
    );
    assert_eq!(engine.parameter_value(gain, GAIN), Some(0.25));

    engine.reset();
    let _ = render(&mut engine, &[], &[]);
    let _ = render(&mut engine, &[], &[]);

    assert_eq!(engine.frame_position(), 16);
    assert_eq!(
        value(&engine, gain),
        0.25,
        "the pending event must not survive a reset"
    );
}

#[test]
fn a_full_schedule_rejects_only_the_new_scheduled_event() {
    let (mut engine, gain) = gain_engine(48_000.0, 2);
    let events = [
        ScheduledEvent::new(gain, GAIN, 100, 0.1),
        ScheduledEvent::new(gain, GAIN, 101, 0.2),
        ScheduledEvent::new(gain, GAIN, 102, 0.3),
    ];

    let _ = render(&mut engine, &events, &[ParameterTarget::new(gain, GAIN, 0.25)]);

    assert_eq!(engine.dropped_events(), 1);
    assert_eq!(engine.dropped_targets(), 0);
    assert_eq!(
        value(&engine, gain),
        0.25,
        "a full schedule must not displace the target at the block start"
    );
}
