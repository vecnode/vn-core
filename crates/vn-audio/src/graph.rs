//! The compiled graph plan, the timeline and the block-boundary replacement.
//!
//! Building is explicit: nodes are added under stable keys in order, each input is wired to an
//! output of an earlier node or to an external input, and the output channels are wired the
//! same way. The builder lives in `builder`, the immutable/compiled plan in `plan` and the
//! running engine with its schedule and prepared-plan replacement in `engine`. The public
//! names are re-exported here so `vn_audio::Engine` and its companions keep one path.

mod builder;
mod engine;
mod plan;

pub use builder::{EngineBuilder, InstallOptions, Source, StateTransfer, Transition};
pub use engine::Engine;
pub use plan::GraphPlan;

/// How many scheduled events the engine retains by default.
const DEFAULT_SCHEDULE_CAPACITY: usize = 1_024;

/// How many events a processor may generate for later nodes in one block.
///
/// The audio-rate arpeggiator's worst case is a fast rate inside a full 4096-frame block;
/// this bound covers every note-on/off and expression event for that block without growing.
const GENERATED_EVENT_CAPACITY: usize = 4_096;

#[cfg(test)]
mod tests {
    use super::*;

    use crate::block::{InputBlock, OutputBlock};
    use crate::error::{GraphError, InstallError, RenderError};
    use crate::event::{Event, NodeId, NodeKey, ScheduledEvent};
    use crate::gain::{GAIN, Gain};

    use crate::processor::{PrepareContext, ProcessContext, Processor, Tail};
    use crate::sine::{FREQUENCY, Sine};

    fn chain() -> Engine {
        let mut builder = EngineBuilder::new(48_000.0, 64, 0, 1).unwrap();
        let sine = builder.add(
            NodeKey::new(1),
            Box::new(Sine::new(1, 1_000.0).with_smoothing_seconds(0.0)),
        );
        let gain = builder.add(
            NodeKey::new(2),
            Box::new(Gain::new(1, 0.5).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        builder.build().unwrap()
    }

    fn process(engine: &mut Engine, frames: usize, events: &[ScheduledEvent]) -> Vec<f64> {
        let mut output = vec![0.0; frames];
        engine
            .process(
                InputBlock::empty(frames),
                OutputBlock::new(&mut output, 1, frames, frames),
                events,
            )
            .unwrap();
        output
    }

    #[test]
    fn a_chain_renders_and_an_event_reaches_the_addressed_node() {
        let mut builder = EngineBuilder::new(48_000.0, 64, 0, 1).unwrap();
        let sine = builder.add(
            NodeKey::new(1),
            Box::new(Sine::new(1, 1_000.0).with_smoothing_seconds(0.0)),
        );
        let gain = builder.add(
            NodeKey::new(2),
            Box::new(Gain::new(1, 0.5).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let mut engine = builder.build().unwrap();
        let event = ScheduledEvent::new(NodeKey::new(2), GAIN, 2, 0.25);
        let output = process(&mut engine, 4, &[event]);
        let reference = process(&mut chain(), 4, &[]);
        assert_eq!(&output[0..2], &reference[0..2]);
        assert!((output[2] - reference[2] * 0.5).abs() < 1e-12);
        assert!((output[3] - reference[3] * 0.5).abs() < 1e-12);
        assert_eq!(engine.frame_position(), 4);
    }

    #[test]
    fn an_external_input_can_reach_an_output_through_a_node() {
        let mut builder = EngineBuilder::new(48_000.0, 4, 1, 1).unwrap();
        let gain = builder.add(
            NodeKey::new(2),
            Box::new(Gain::new(1, 0.25).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::input(0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let mut engine = builder.build().unwrap();
        let input = [1.0, 2.0, 3.0, 4.0];
        let mut output = [0.0; 4];
        engine
            .process(
                InputBlock::new(&input, 1, 4, 4),
                OutputBlock::new(&mut output, 1, 4, 4),
                &[],
            )
            .unwrap();
        assert_eq!(output, [0.25, 0.5, 0.75, 1.0]);
    }

    #[test]
    fn building_refuses_open_inputs_outputs_and_later_sources() {
        let mut builder = EngineBuilder::new(48_000.0, 4, 0, 1).unwrap();
        let gain = builder.add(NodeKey::new(2), Box::new(Gain::new(1, 1.0)));
        assert_eq!(
            builder.connect(gain, 0, Source::node(gain, 0)),
            Err(GraphError::SourceNotEarlier {
                target: gain,
                source: gain
            })
        );
        assert_eq!(builder.connect_output(0, Source::node(gain, 0)), Ok(()));
        assert_eq!(
            builder.build().unwrap_err(),
            GraphError::UnconnectedInput { node: gain, input: 0 }
        );

        let mut builder = EngineBuilder::new(48_000.0, 4, 0, 1).unwrap();
        let _ = builder.add(NodeKey::new(1), Box::new(Sine::new(1, 440.0)));
        assert_eq!(
            builder.build().unwrap_err(),
            GraphError::UnconnectedOutput { channel: 0 }
        );
    }

    #[test]
    fn graph_refusals_are_typed() {
        let mut builder = EngineBuilder::new(48_000.0, 4, 0, 1).unwrap();
        let a = builder.add(NodeKey::new(1), Box::new(Sine::new(1, 440.0)));
        let b = builder.add(NodeKey::new(2), Box::new(Gain::new(1, 1.0)));
        assert_eq!(
            builder.connect(NodeId::new(99), 0, Source::input(0)),
            Err(GraphError::UnknownNode(NodeId::new(99)))
        );
        assert_eq!(
            builder.connect(b, 1, Source::node(a, 0)),
            Err(GraphError::UnknownNodeInput { node: b, input: 1 })
        );
        assert_eq!(
            builder.connect(b, 0, Source::node(a, 3)),
            Err(GraphError::UnknownNodeOutput { node: a, output: 3 })
        );
        assert_eq!(
            builder.connect(b, 0, Source::input(2)),
            Err(GraphError::UnknownInputChannel { channel: 2 })
        );
        assert_eq!(
            builder.connect_output(1, Source::node(a, 0)),
            Err(GraphError::UnknownOutputChannel { channel: 1 })
        );
    }

    #[test]
    fn bad_blocks_are_refused_before_the_nodes_run() {
        let mut engine = chain();
        let mut output = [0.0; 8];
        assert_eq!(
            engine.process(
                InputBlock::new(&[0.0; 8], 1, 8, 8),
                OutputBlock::new(&mut output, 1, 8, 8),
                &[]
            ),
            Err(RenderError::InputChannels { expected: 0, got: 1 })
        );
        assert_eq!(
            engine.process(
                InputBlock::empty(100),
                OutputBlock::new(&mut [0.0; 100], 1, 100, 100),
                &[]
            ),
            Err(RenderError::BlockTooLong {
                frames: 100,
                max_frames: 64
            })
        );
        assert_eq!(
            engine.process(
                InputBlock::empty(4),
                OutputBlock::new(&mut [0.0; 8], 1, 8, 8),
                &[]
            ),
            Err(RenderError::FramesMismatch {
                inputs: 4,
                outputs: 8
            })
        );
        assert_eq!(engine.frame_position(), 0);
    }

    #[test]
    fn a_schedule_overflow_is_counted_not_waiting() {
        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1)
            .unwrap()
            .with_scheduled_event_capacity(2);
        let sine = builder.add(NodeKey::new(1), Box::new(Sine::new(1, 440.0)));
        let gain = builder.add(
            NodeKey::new(2),
            Box::new(Gain::new(1, 0.5).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let mut engine = builder.build().unwrap();
        let events: Vec<ScheduledEvent> = (0..3)
            .map(|frame| ScheduledEvent::new(NodeKey::new(2), GAIN, frame, 0.25))
            .collect();
        let _ = process(&mut engine, 8, &events);
        assert_eq!(engine.dropped_events(), 1);
    }

    #[test]
    fn reset_rewinds_both_the_clock_and_every_node() {
        let mut engine = chain();
        let first = process(&mut engine, 4, &[]);
        let _ = process(&mut engine, 4, &[]);
        engine.reset();
        assert_eq!(engine.frame_position(), 0);
        let again = process(&mut engine, 4, &[]);
        assert_eq!(first, again);
    }

    #[test]
    fn duplicate_stable_keys_are_refused() {
        let mut builder = EngineBuilder::new(48_000.0, 8, 1, 1).unwrap();
        let _ = builder.add(NodeKey::new(7), Box::new(Gain::new(1, 1.0)));
        let gain = builder.add(NodeKey::new(7), Box::new(Gain::new(1, 0.5)));
        builder.connect(gain, 0, Source::input(0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        assert_eq!(
            builder.build().unwrap_err(),
            GraphError::DuplicateNodeKey { key: NodeKey::new(7) }
        );
    }

    #[test]
    fn a_stable_key_finds_the_same_logical_node_after_the_slots_move() {
        let key_sine = NodeKey::new(1);
        let key_gain = NodeKey::new(2);
        let key_extra = NodeKey::new(3);

        let mut first = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let sine = first.add(key_sine, Box::new(Sine::new(1, 440.0)));
        let gain = first.add(key_gain, Box::new(Gain::new(1, 0.5)));
        first.connect(gain, 0, Source::node(sine, 0)).unwrap();
        first.connect_output(0, Source::node(gain, 0)).unwrap();
        let first = first.build().unwrap();

        let mut second = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let sine = second.add(key_sine, Box::new(Sine::new(1, 440.0)));
        let extra = second.add(key_extra, Box::new(Gain::new(1, 0.25)));
        second.connect(extra, 0, Source::node(sine, 0)).unwrap();
        let gain = second.add(key_gain, Box::new(Gain::new(1, 0.5)));
        second.connect(gain, 0, Source::node(sine, 0)).unwrap();
        second.connect_output(0, Source::node(gain, 0)).unwrap();
        let second = second.build().unwrap();

        assert_eq!(first.node_id(key_sine).map(NodeId::get), Some(0));
        assert_eq!(first.node_id(key_gain).map(NodeId::get), Some(1));
        assert_eq!(second.node_id(key_sine).map(NodeId::get), Some(0));
        assert_eq!(second.node_id(key_gain).map(NodeId::get), Some(2));
        assert_eq!(first.parameter_value(key_gain, GAIN), Some(0.5));
        assert_eq!(second.parameter_value(key_gain, GAIN), Some(0.5));
        assert_eq!(first.node_key(NodeId::new(1)), Some(key_gain));
        assert_eq!(second.node_key(NodeId::new(2)), Some(key_gain));
    }

    struct Counter {
        step: f64,
        value: f64,
    }

    impl Processor for Counter {
        fn input_channels(&self) -> usize {
            0
        }

        fn output_channels(&self) -> usize {
            1
        }

        fn prepare(&mut self, _context: &PrepareContext) {}

        fn process(
            &mut self,
            context: &ProcessContext,
            _inputs: InputBlock<'_>,
            mut outputs: OutputBlock<'_>,
            _events: &[Event],
        ) {
            for frame in 0..context.block_frames {
                self.value += self.step;
                for channel in 0..outputs.channels() {
                    if let Some(samples) = outputs.channel_mut(channel)
                        && let Some(slot) = samples.get_mut(frame)
                    {
                        *slot = self.value;
                    }
                }
            }
        }
    }

    struct Delayed {
        channels: usize,
        delay: usize,
        buffers: Vec<Vec<f64>>,
        positions: Vec<usize>,
    }

    impl Delayed {
        fn new(channels: usize, delay: usize) -> Self {
            Self {
                channels,
                delay,
                buffers: Vec::new(),
                positions: vec![0; channels],
            }
        }
    }

    impl Processor for Delayed {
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
                if self.delay == 0 {
                    output.copy_from_slice(input);
                    continue;
                }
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

    struct Sum;

    impl Processor for Sum {
        fn input_channels(&self) -> usize {
            2
        }

        fn output_channels(&self) -> usize {
            1
        }

        fn prepare(&mut self, _context: &PrepareContext) {}

        fn process(
            &mut self,
            _context: &ProcessContext,
            inputs: InputBlock<'_>,
            mut outputs: OutputBlock<'_>,
            _events: &[Event],
        ) {
            let Some(left) = inputs.channel(0) else {
                return;
            };
            let Some(right) = inputs.channel(1) else {
                return;
            };
            let Some(output) = outputs.channel_mut(0) else {
                return;
            };
            for frame in 0..output.len().min(left.len()).min(right.len()) {
                output[frame] = left[frame] + right[frame];
            }
        }
    }

    struct TailNode {
        tail: Tail,
    }

    impl Processor for TailNode {
        fn input_channels(&self) -> usize {
            1
        }

        fn output_channels(&self) -> usize {
            1
        }

        fn tail(&self) -> Tail {
            self.tail
        }

        fn prepare(&mut self, _context: &PrepareContext) {}

        fn process(
            &mut self,
            _context: &ProcessContext,
            inputs: InputBlock<'_>,
            mut outputs: OutputBlock<'_>,
            _events: &[Event],
        ) {
            let Some(input) = inputs.channel(0) else {
                return;
            };
            let Some(output) = outputs.channel_mut(0) else {
                return;
            };
            output.copy_from_slice(input);
        }
    }

    struct HugeLatency;

    impl Processor for HugeLatency {
        fn input_channels(&self) -> usize {
            1
        }

        fn output_channels(&self) -> usize {
            1
        }

        fn latency_frames(&self) -> usize {
            usize::MAX
        }

        fn prepare(&mut self, _context: &PrepareContext) {}

        fn process(
            &mut self,
            _context: &ProcessContext,
            _inputs: InputBlock<'_>,
            _outputs: OutputBlock<'_>,
            _events: &[Event],
        ) {
        }
    }

    struct UnboundedSource;

    impl Processor for UnboundedSource {
        fn input_channels(&self) -> usize {
            0
        }

        fn output_channels(&self) -> usize {
            1
        }

        fn tail(&self) -> Tail {
            Tail::Unbounded
        }

        fn prepare(&mut self, _context: &PrepareContext) {}

        fn process(
            &mut self,
            _context: &ProcessContext,
            _inputs: InputBlock<'_>,
            _outputs: OutputBlock<'_>,
            _events: &[Event],
        ) {
        }
    }

    struct PassThrough;

    impl Processor for PassThrough {
        fn input_channels(&self) -> usize {
            1
        }

        fn output_channels(&self) -> usize {
            1
        }

        fn prepare(&mut self, _context: &PrepareContext) {}

        fn process(
            &mut self,
            _context: &ProcessContext,
            inputs: InputBlock<'_>,
            mut outputs: OutputBlock<'_>,
            _events: &[Event],
        ) {
            let Some(input) = inputs.channel(0) else {
                return;
            };
            let Some(output) = outputs.channel_mut(0) else {
                return;
            };
            for (destination, source) in output.iter_mut().zip(input.iter()) {
                *destination = *source;
            }
        }
    }

    fn counter_plan(step: f64) -> GraphPlan {
        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let node = builder.add(NodeKey::new(1), Box::new(Counter { step, value: 0.0 }));
        builder.connect_output(0, Source::node(node, 0)).unwrap();
        builder.build_plan().unwrap()
    }

    fn counter_engine(step: f64) -> Engine {
        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let node = builder.add(NodeKey::new(1), Box::new(Counter { step, value: 0.0 }));
        builder.connect_output(0, Source::node(node, 0)).unwrap();
        builder.build().unwrap()
    }

    fn counter_process(engine: &mut Engine, frames: usize) -> Vec<f64> {
        let mut output = vec![0.0; frames];
        engine
            .process(
                InputBlock::empty(frames),
                OutputBlock::new(&mut output, 1, frames, frames),
                &[],
            )
            .unwrap();
        output
    }

    fn gain_plan(value: f64) -> GraphPlan {
        let mut builder = EngineBuilder::new(48_000.0, 8, 1, 1).unwrap();
        let gain = builder.add(
            NodeKey::new(1),
            Box::new(Gain::new(1, value).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::input(0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        builder.build_plan().unwrap()
    }

    fn gain_engine(value: f64) -> Engine {
        let mut builder = EngineBuilder::new(48_000.0, 8, 1, 1).unwrap();
        let gain = builder.add(
            NodeKey::new(1),
            Box::new(Gain::new(1, value).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::input(0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        builder.build().unwrap()
    }

    fn gain_process(engine: &mut Engine, frames: usize, value: f64) -> Vec<f64> {
        let input = vec![value; frames];
        let mut output = vec![0.0; frames];
        engine
            .process(
                InputBlock::new(&input, 1, frames, frames),
                OutputBlock::new(&mut output, 1, frames, frames),
                &[],
            )
            .unwrap();
        output
    }

    fn delayed_plan(delay: usize) -> GraphPlan {
        let mut builder = EngineBuilder::new(48_000.0, 8, 1, 1).unwrap();
        let node = builder.add(NodeKey::new(1), Box::new(Delayed::new(1, delay)));
        builder.connect(node, 0, Source::input(0)).unwrap();
        builder.connect_output(0, Source::node(node, 0)).unwrap();
        builder.build_plan().unwrap()
    }

    fn tail_plan(tail: Tail) -> GraphPlan {
        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let source = builder.add(
            NodeKey::new(1),
            Box::new(Counter {
                step: 1.0,
                value: 0.0,
            }),
        );
        let node = builder.add(NodeKey::new(2), Box::new(TailNode { tail }));
        builder.connect(node, 0, Source::node(source, 0)).unwrap();
        builder.connect_output(0, Source::node(node, 0)).unwrap();
        builder.build_plan().unwrap()
    }

    fn tail_engine(tail: Tail) -> Engine {
        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let source = builder.add(
            NodeKey::new(1),
            Box::new(Counter {
                step: 1.0,
                value: 0.0,
            }),
        );
        let node = builder.add(NodeKey::new(2), Box::new(TailNode { tail }));
        builder.connect(node, 0, Source::node(source, 0)).unwrap();
        builder.connect_output(0, Source::node(node, 0)).unwrap();
        builder.build().unwrap()
    }

    #[test]
    fn parallel_paths_are_aligned_to_the_longest_path_at_each_reference_rate() {
        for rate in [44_100.0, 48_000.0, 96_000.0] {
            let mut builder = EngineBuilder::new(rate, 8, 1, 1).unwrap();
            let delayed = builder.add(NodeKey::new(1), Box::new(Delayed::new(1, 4)));
            let sum = builder.add(NodeKey::new(2), Box::new(Sum));
            builder.connect(delayed, 0, Source::input(0)).unwrap();
            builder.connect(sum, 0, Source::input(0)).unwrap();
            builder.connect(sum, 1, Source::node(delayed, 0)).unwrap();
            builder.connect_output(0, Source::node(sum, 0)).unwrap();
            let mut engine = builder.build().unwrap();
            assert_eq!(engine.latency_frames(), 4);

            let input = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
            let mut output = [0.0; 8];
            engine
                .process(
                    InputBlock::new(&input, 1, 8, 8),
                    OutputBlock::new(&mut output, 1, 8, 8),
                    &[],
                )
                .unwrap();
            for (index, sample) in output.iter().enumerate() {
                let expected = if index == 4 { 2.0 } else { 0.0 };
                assert!(
                    (sample - expected).abs() < 1e-12,
                    "rate {rate}, frame {index}: {sample}"
                );
            }
            let delayed_info = engine.node_info(NodeKey::new(1)).unwrap();
            assert_eq!(delayed_info.latency_frames, 4);
            assert_eq!(delayed_info.path_latency_frames, 4);
            assert_eq!(engine.node_info(NodeKey::new(2)).unwrap().path_latency_frames, 4);
        }
    }

    #[test]
    fn a_serial_delay_chain_reports_the_sum() {
        let mut builder = EngineBuilder::new(48_000.0, 8, 1, 1).unwrap();
        let first = builder.add(NodeKey::new(1), Box::new(Delayed::new(1, 4)));
        let second = builder.add(NodeKey::new(2), Box::new(Delayed::new(1, 3)));
        builder.connect(first, 0, Source::input(0)).unwrap();
        builder.connect(second, 0, Source::node(first, 0)).unwrap();
        builder.connect_output(0, Source::node(second, 0)).unwrap();
        let mut engine = builder.build().unwrap();
        assert_eq!(engine.latency_frames(), 7);

        let input = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let mut output = [0.0; 8];
        engine
            .process(
                InputBlock::new(&input, 1, 8, 8),
                OutputBlock::new(&mut output, 1, 8, 8),
                &[],
            )
            .unwrap();
        assert!((output[7] - 1.0).abs() < 1e-12);
        assert_eq!(engine.node_info(NodeKey::new(1)).unwrap().path_latency_frames, 4);
        assert_eq!(engine.node_info(NodeKey::new(2)).unwrap().path_latency_frames, 7);
    }

    #[test]
    fn unrepresentable_path_latency_is_refused_with_a_typed_error() {
        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let source = builder.add(
            NodeKey::new(1),
            Box::new(Counter {
                step: 1.0,
                value: 0.0,
            }),
        );
        let first = builder.add(NodeKey::new(2), Box::new(HugeLatency));
        let second = builder.add(NodeKey::new(3), Box::new(HugeLatency));
        builder.connect(first, 0, Source::node(source, 0)).unwrap();
        builder.connect(second, 0, Source::node(first, 0)).unwrap();
        builder.connect_output(0, Source::node(second, 0)).unwrap();
        assert!(matches!(
            builder.build_plan(),
            Err(GraphError::LatencyOverflow { .. })
        ));
    }

    #[test]
    fn graph_outputs_are_aligned_to_the_longest_path() {
        let mut builder = EngineBuilder::new(48_000.0, 8, 1, 2).unwrap();
        let delayed = builder.add(NodeKey::new(1), Box::new(Delayed::new(1, 4)));
        builder.connect(delayed, 0, Source::input(0)).unwrap();
        builder.connect_output(0, Source::input(0)).unwrap();
        builder.connect_output(1, Source::node(delayed, 0)).unwrap();
        let mut engine = builder.build().unwrap();
        assert_eq!(engine.latency_frames(), 4);

        let input = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let mut output = [0.0; 16];
        engine
            .process(
                InputBlock::new(&input, 1, 8, 8),
                OutputBlock::new(&mut output, 2, 8, 8),
                &[],
            )
            .unwrap();
        for channel in 0..2 {
            for frame in 0..8 {
                let sample = output[channel * 8 + frame];
                let expected = if frame == 4 { 1.0 } else { 0.0 };
                assert!(
                    (sample - expected).abs() < 1e-12,
                    "channel {channel} frame {frame}: {sample}"
                );
            }
        }
    }

    #[test]
    fn a_graph_chain_sums_node_tails() {
        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let source = builder.add(
            NodeKey::new(1),
            Box::new(Counter {
                step: 1.0,
                value: 0.0,
            }),
        );
        let first = builder.add(
            NodeKey::new(2),
            Box::new(TailNode {
                tail: Tail::Frames(10),
            }),
        );
        let second = builder.add(
            NodeKey::new(3),
            Box::new(TailNode {
                tail: Tail::Frames(20),
            }),
        );
        builder.connect(first, 0, Source::node(source, 0)).unwrap();
        builder.connect(second, 0, Source::node(first, 0)).unwrap();
        builder.connect_output(0, Source::node(second, 0)).unwrap();
        let engine = builder.build().unwrap();
        assert_eq!(engine.tail(), Tail::Frames(30));
        assert_eq!(
            engine.node_info(NodeKey::new(2)).unwrap().path_tail,
            Tail::Frames(10)
        );
        assert_eq!(
            engine.node_info(NodeKey::new(3)).unwrap().path_tail,
            Tail::Frames(30)
        );
    }

    #[test]
    fn a_parallel_branch_takes_the_largest_tail() {
        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let source = builder.add(
            NodeKey::new(1),
            Box::new(Counter {
                step: 1.0,
                value: 0.0,
            }),
        );
        let left = builder.add(
            NodeKey::new(2),
            Box::new(TailNode {
                tail: Tail::Frames(10),
            }),
        );
        let right = builder.add(
            NodeKey::new(3),
            Box::new(TailNode {
                tail: Tail::Frames(25),
            }),
        );
        let sum = builder.add(NodeKey::new(4), Box::new(Sum));
        builder.connect(left, 0, Source::node(source, 0)).unwrap();
        builder.connect(right, 0, Source::node(source, 0)).unwrap();
        builder.connect(sum, 0, Source::node(left, 0)).unwrap();
        builder.connect(sum, 1, Source::node(right, 0)).unwrap();
        builder.connect_output(0, Source::node(sum, 0)).unwrap();
        let engine = builder.build().unwrap();
        assert_eq!(engine.tail(), Tail::Frames(25));
    }

    #[test]
    fn an_unbounded_tail_propagates_and_a_source_contributes_zero() {
        let engine = tail_engine(Tail::Unbounded);
        assert_eq!(engine.tail(), Tail::Unbounded);

        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let source = builder.add(NodeKey::new(1), Box::new(UnboundedSource));
        builder.connect_output(0, Source::node(source, 0)).unwrap();
        let engine = builder.build().unwrap();
        assert_eq!(engine.tail(), Tail::Frames(0));
        assert_eq!(engine.node_info(NodeKey::new(1)).unwrap().tail, Tail::Unbounded);
    }

    #[test]
    fn an_iir_filter_declares_an_unbounded_tail() {
        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let source = builder.add(
            NodeKey::new(1),
            Box::new(Counter {
                step: 1.0,
                value: 0.0,
            }),
        );
        let filter = builder.add(NodeKey::new(2), Box::new(crate::filter::Filter::new(1)));
        builder.connect(filter, 0, Source::node(source, 0)).unwrap();
        builder.connect_output(0, Source::node(filter, 0)).unwrap();
        let engine = builder.build().unwrap();
        assert_eq!(engine.tail(), Tail::Unbounded);
    }

    #[test]
    fn a_retained_node_that_changes_its_latency_contract_is_refused() {
        let mut engine = {
            let mut builder = EngineBuilder::new(48_000.0, 8, 1, 1).unwrap();
            let node = builder.add(NodeKey::new(1), Box::new(Delayed::new(1, 4)));
            builder.connect(node, 0, Source::input(0)).unwrap();
            builder.connect_output(0, Source::node(node, 0)).unwrap();
            builder.build().unwrap()
        };
        let (returned, error) = engine
            .install_plan(delayed_plan(8), InstallOptions::cut())
            .unwrap_err();
        assert_eq!(error, InstallError::NodeContractMismatch { key: NodeKey::new(1) });
        assert_eq!(returned.node_count(), 1);
        assert_eq!(engine.latency_frames(), 4);
    }

    #[test]
    fn a_retained_node_that_changes_its_tail_contract_is_refused() {
        let mut engine = tail_engine(Tail::Frames(10));
        let (returned, error) = engine
            .install_plan(tail_plan(Tail::Frames(20)), InstallOptions::cut())
            .unwrap_err();
        assert_eq!(error, InstallError::NodeContractMismatch { key: NodeKey::new(2) });
        assert_eq!(returned.node_count(), 2);
        assert!(engine.can_install());
    }

    fn gain_engine_with_extra() -> Engine {
        let mut builder = EngineBuilder::new(48_000.0, 8, 1, 1).unwrap();
        let gain = builder.add(
            NodeKey::new(1),
            Box::new(Gain::new(1, 0.5).with_smoothing_seconds(0.0)),
        );
        let extra = builder.add(
            NodeKey::new(2),
            Box::new(Gain::new(1, 0.25).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::input(0)).unwrap();
        builder.connect(extra, 0, Source::input(0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        builder.build().unwrap()
    }

    fn gain_plan_without_extra() -> GraphPlan {
        let mut builder = EngineBuilder::new(48_000.0, 8, 1, 1).unwrap();
        let gain = builder.add(
            NodeKey::new(1),
            Box::new(Gain::new(1, 0.5).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::input(0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        builder.build_plan().unwrap()
    }

    fn pass_plan() -> GraphPlan {
        let mut builder = EngineBuilder::new(48_000.0, 8, 1, 1).unwrap();
        let node = builder.add(NodeKey::new(1), Box::new(PassThrough));
        builder.connect(node, 0, Source::input(0)).unwrap();
        builder.connect_output(0, Source::node(node, 0)).unwrap();
        builder.build_plan().unwrap()
    }

    #[test]
    fn a_cut_install_keeps_the_timeline_and_retires_the_old_plan() {
        let mut engine = gain_engine(0.5);
        let event = ScheduledEvent::new(NodeKey::new(1), GAIN, 10, 0.9);
        let _ = {
            let input = vec![1.0; 4];
            let mut output = vec![0.0; 4];
            engine
                .process(
                    InputBlock::new(&input, 1, 4, 4),
                    OutputBlock::new(&mut output, 1, 4, 4),
                    &[event],
                )
                .unwrap();
            output
        };
        assert_eq!(engine.frame_position(), 4);
        engine
            .install_plan(gain_plan(0.2), InstallOptions::cut_fresh())
            .unwrap();
        assert!(!engine.can_install());
        let retired = engine.take_retired_plan();
        assert!(retired.is_some());
        assert!(engine.can_install());

        let _ = gain_process(&mut engine, 8, 1.0);
        assert_eq!(engine.frame_position(), 12);
        assert_eq!(engine.parameter_value(NodeKey::new(1), GAIN), Some(0.9));
        assert_eq!(engine.dropped_events(), 0);
    }

    #[test]
    fn a_removed_key_drops_its_pending_events_at_install() {
        let mut engine = gain_engine_with_extra();
        let event = ScheduledEvent::new(NodeKey::new(2), GAIN, 100, 0.9);
        let _ = {
            let input = vec![1.0; 4];
            let mut output = vec![0.0; 4];
            engine
                .process(
                    InputBlock::new(&input, 1, 4, 4),
                    OutputBlock::new(&mut output, 1, 4, 4),
                    &[event],
                )
                .unwrap();
            output
        };
        engine
            .install_plan(gain_plan_without_extra(), InstallOptions::cut_fresh())
            .unwrap();
        assert_eq!(engine.dropped_events(), 1);
        assert_eq!(engine.node_count(), 1);
        assert!(engine.take_retired_plan().is_some());
    }

    #[test]
    fn a_fade_mixes_the_plans_and_returns_the_old_one_after_the_window() {
        let mut engine = gain_engine(1.0);
        let bad = InstallOptions {
            transition: Transition::Fade { frames: 8 },
            state: StateTransfer::Retain,
        };
        let (returned, error) = engine.install_plan(gain_plan(0.5), bad).unwrap_err();
        assert_eq!(error, InstallError::FadeCannotRetainState);
        assert_eq!(returned.node_count(), 1);

        engine
            .install_plan(gain_plan(0.0), InstallOptions::fade(8))
            .unwrap();
        assert!(!engine.can_install());
        let (returned, error) = engine
            .install_plan(gain_plan(0.5), InstallOptions::cut())
            .unwrap_err();
        assert_eq!(error, InstallError::TransitionInProgress);
        assert_eq!(returned.node_count(), 1);

        let output = gain_process(&mut engine, 8, 1.0);
        for (index, sample) in output.iter().enumerate() {
            let expected = 1.0 - index as f64 / 8.0;
            assert!(
                (sample - expected).abs() < 1e-12,
                "frame {index}: {sample} != {expected}"
            );
        }
        assert!(!engine.can_install(), "the old plan must still be returned");
        assert!(engine.take_retired_plan().is_some());
        assert!(engine.can_install());
        let silent = gain_process(&mut engine, 8, 1.0);
        assert!(silent.iter().all(|sample| sample.abs() < 1e-12));
        assert_eq!(engine.frame_position(), 16);
    }

    #[test]
    fn a_cut_retains_the_processor_state_and_a_cut_fresh_starts_it_over() {
        let mut retained = counter_engine(1.0);
        assert_eq!(counter_process(&mut retained, 4), vec![1.0, 2.0, 3.0, 4.0]);
        retained
            .install_plan(counter_plan(10.0), InstallOptions::cut())
            .unwrap();
        assert_eq!(counter_process(&mut retained, 4), vec![5.0, 6.0, 7.0, 8.0]);

        let mut fresh = counter_engine(1.0);
        assert_eq!(counter_process(&mut fresh, 4), vec![1.0, 2.0, 3.0, 4.0]);
        fresh
            .install_plan(counter_plan(10.0), InstallOptions::cut_fresh())
            .unwrap();
        assert_eq!(counter_process(&mut fresh, 4), vec![10.0, 20.0, 30.0, 40.0]);
    }

    #[test]
    fn an_install_refuses_a_plan_with_a_different_shape() {
        let mut engine = gain_engine(1.0);
        let mut builder = EngineBuilder::new(48_000.0, 4, 1, 1).unwrap();
        let gain = builder.add(
            NodeKey::new(1),
            Box::new(Gain::new(1, 0.5).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::input(0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let plan = builder.build_plan().unwrap();
        let (returned, error) = engine.install_plan(plan, InstallOptions::cut()).unwrap_err();
        assert_eq!(error, InstallError::MaxBlockFramesMismatch { engine: 8, plan: 4 });
        assert_eq!(returned.max_block_frames(), 4);
        assert!(engine.can_install());
    }

    #[test]
    fn a_fade_reduces_the_step_of_a_mismatched_replacement() {
        let mut cut = gain_engine(1.0);
        cut.install_plan(gain_plan(0.0), InstallOptions::cut_fresh())
            .unwrap();
        let cut_output = gain_process(&mut cut, 8, 1.0);

        let mut fade = gain_engine(1.0);
        fade.install_plan(gain_plan(0.0), InstallOptions::fade(8))
            .unwrap();
        let fade_output = gain_process(&mut fade, 8, 1.0);

        let step = |samples: &[f64]| {
            let mut previous = 1.0_f64;
            let mut maximum = 0.0_f64;
            for sample in samples {
                maximum = maximum.max((sample - previous).abs());
                previous = *sample;
            }
            maximum
        };
        let cut_step = step(&cut_output);
        let fade_step = step(&fade_output);
        assert!((cut_step - 1.0).abs() < 1e-12);
        assert!(fade_step < cut_step);
        assert!((fade_step - 0.125).abs() < 1e-12);
    }

    #[test]
    fn a_fade_spanning_two_blocks_finishes_before_the_old_plan_is_returned() {
        let mut engine = gain_engine(1.0);
        engine
            .install_plan(gain_plan(0.0), InstallOptions::fade(16))
            .unwrap();
        let first = gain_process(&mut engine, 8, 1.0);
        for (index, sample) in first.iter().enumerate() {
            assert!((sample - (1.0 - index as f64 / 16.0)).abs() < 1e-12);
        }
        assert!(!engine.can_install());
        let second = gain_process(&mut engine, 8, 1.0);
        for (index, sample) in second.iter().enumerate() {
            assert!((sample - (1.0 - (8 + index) as f64 / 16.0)).abs() < 1e-12);
        }
        assert!(engine.take_retired_plan().is_some());
        assert!(engine.can_install());
        let silent = gain_process(&mut engine, 8, 1.0);
        assert!(silent.iter().all(|sample| sample.abs() < 1e-12));
    }

    #[test]
    fn a_retained_node_that_changes_its_parameter_contract_is_refused() {
        let mut engine = gain_engine(1.0);
        let plan = pass_plan();
        let (returned, error) = engine.install_plan(plan, InstallOptions::cut()).unwrap_err();
        assert_eq!(error, InstallError::NodeContractMismatch { key: NodeKey::new(1) });
        assert_eq!(returned.node_count(), 1);
        assert!(engine.can_install());
    }

    #[test]
    fn a_generator_event_and_a_gain_event_are_independent() {
        let mut builder = EngineBuilder::new(48_000.0, 8, 0, 1).unwrap();
        let sine = builder.add(
            NodeKey::new(1),
            Box::new(Sine::new(1, 1_000.0).with_smoothing_seconds(0.0)),
        );
        let gain = builder.add(
            NodeKey::new(2),
            Box::new(Gain::new(1, 1.0).with_smoothing_seconds(0.0)),
        );
        builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let mut engine = builder.build().unwrap();
        let events = [
            ScheduledEvent::new(NodeKey::new(2), GAIN, 0, 0.5),
            ScheduledEvent::new(NodeKey::new(1), FREQUENCY, 2, 500.0),
        ];
        let output = process(&mut engine, 4, &events);
        assert!(output.iter().all(|sample| sample.is_finite()));
    }
}
