//! The compiled graph plan: every node, its scratch/output buffer, the parameter table, the
//! delayed and generated-event bookkeeping and the per-block render loop.

use std::cmp::Ordering;

use crate::block::{InputBlock, OutputBlock};
use crate::error::{InstallError, RenderError};
use crate::event::{Event, GeneratedEvent, NodeId, NodeKey, ParameterId, ParameterTarget, ScheduledEvent};
use crate::parameter::ParameterInfo;
use crate::processor::{GeneratedEvents, ProcessContext, Processor, Tail};

use super::builder::*;
use super::engine::has_parameter;
use super::*;

#[derive(Debug, Clone, Copy)]
pub(crate) struct PendingEvent {
    pub(crate) event: ScheduledEvent,
    pub(crate) sequence: u64,
}

impl PartialEq for PendingEvent {
    fn eq(&self, other: &Self) -> bool {
        (self.event.frame(), self.sequence) == (other.event.frame(), other.sequence)
    }
}

impl Eq for PendingEvent {}

impl PartialOrd for PendingEvent {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for PendingEvent {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.event.frame(), self.sequence).cmp(&(other.event.frame(), other.sequence))
    }
}

/// One node's compiled timing metadata, for an editor or a host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeInfo {
    /// The node's stable key.
    pub key: NodeKey,
    /// The latency the node itself declared.
    pub latency_frames: usize,
    /// The compiled path latency from the graph input or source to this node's output.
    pub path_latency_frames: usize,
    /// The tail the node itself declared.
    pub tail: Tail,
    /// The conservative path tail from a stopped source to this node's output.
    pub path_tail: Tail,
    /// The node's input channel count.
    pub input_channels: usize,
    /// The node's output channel count.
    pub output_channels: usize,
}

pub(crate) struct DelayLine {
    pub(crate) frames: usize,
    pub(crate) buffer: Vec<f64>,
    pub(crate) position: usize,
}

impl DelayLine {
    pub(crate) fn new(frames: usize) -> Self {
        Self {
            frames,
            buffer: vec![0.0; frames],
            position: 0,
        }
    }

    pub(crate) fn reset(&mut self) {
        self.buffer.fill(0.0);
        self.position = 0;
    }

    pub(crate) fn process(&mut self, input: &[f64], output: &mut [f64]) {
        if self.frames == 0 {
            output.copy_from_slice(input);
            return;
        }
        for (index, sample) in input.iter().enumerate() {
            let delayed = self.buffer.get(self.position).copied().unwrap_or(0.0);
            if let Some(slot) = self.buffer.get_mut(self.position) {
                *slot = *sample;
            }
            self.position += 1;
            if self.position >= self.frames {
                self.position = 0;
            }
            if let Some(destination) = output.get_mut(index) {
                *destination = delayed;
            }
        }
    }
}

pub(crate) struct Node {
    pub(crate) id: NodeId,
    pub(crate) key: NodeKey,
    pub(crate) processor: Box<dyn Processor>,
    pub(crate) inputs: usize,
    pub(crate) outputs: usize,
    pub(crate) sources: Vec<Source>,
    pub(crate) io: Vec<f64>,
    pub(crate) events: Vec<Event>,
    pub(crate) event_capacity: usize,
    pub(crate) latency_frames: usize,
    pub(crate) tail: Tail,
    pub(crate) path_latency_frames: usize,
    pub(crate) path_tail: Tail,
    pub(crate) input_delays: Vec<DelayLine>,
}

impl Node {
    pub(crate) fn output_slice(&self, channel: usize, stride: usize, frames: usize) -> Option<&[f64]> {
        if channel >= self.outputs {
            return None;
        }
        let start = self
            .inputs
            .checked_mul(stride)?
            .checked_add(channel.checked_mul(stride)?)?;
        let end = start.checked_add(frames)?;
        self.io.get(start..end)
    }
}

/// A prepared graph: nodes, connections, scratch, the parameter map and the output buffer.
///
/// A plan is built off the audio thread by [`EngineBuilder::build_plan`] and can be installed
/// into a running [`Engine`] at a block boundary. Installing moves the plan into the engine; a
/// failed install returns it. The plan holds no timeline: the clock, pending schedule, target
/// counters and transition belong to the engine.
pub struct GraphPlan {
    pub(crate) sample_rate: f64,
    pub(crate) max_block_frames: usize,
    pub(crate) input_channels: usize,
    pub(crate) output_channels: usize,
    pub(crate) schedule_capacity: usize,
    pub(crate) nodes: Vec<Node>,
    pub(crate) key_order: Vec<(NodeKey, NodeId)>,
    pub(crate) outputs: Vec<Source>,
    pub(crate) parameters: Vec<ParameterInfo>,
    pub(crate) output_buffer: Vec<f64>,
    pub(crate) latency_frames: usize,
    pub(crate) tail: Tail,
    pub(crate) output_delays: Vec<DelayLine>,
    pub(crate) generated: Vec<GeneratedEvent>,
}

impl core::fmt::Debug for GraphPlan {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter
            .debug_struct("GraphPlan")
            .field("sample_rate", &self.sample_rate)
            .field("max_block_frames", &self.max_block_frames)
            .field("input_channels", &self.input_channels)
            .field("output_channels", &self.output_channels)
            .field("schedule_capacity", &self.schedule_capacity)
            .field("nodes", &self.nodes.len())
            .field("parameters", &self.parameters.len())
            .field("latency_frames", &self.latency_frames)
            .field("tail", &self.tail)
            .finish()
    }
}

pub(crate) fn node_info(node: &Node) -> NodeInfo {
    NodeInfo {
        key: node.key,
        latency_frames: node.latency_frames,
        path_latency_frames: node.path_latency_frames,
        tail: node.tail,
        path_tail: node.path_tail,
        input_channels: node.inputs,
        output_channels: node.outputs,
    }
}

impl GraphPlan {
    /// The sample rate the plan was prepared for.
    #[must_use]
    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    /// The largest block the plan was prepared for.
    #[must_use]
    pub fn max_block_frames(&self) -> usize {
        self.max_block_frames
    }

    /// The number of external input channels the plan expects.
    #[must_use]
    pub fn input_channels(&self) -> usize {
        self.input_channels
    }

    /// The number of output channels the plan writes.
    #[must_use]
    pub fn output_channels(&self) -> usize {
        self.output_channels
    }

    /// The scheduled-event capacity the plan's per-node event slots are sized for.
    #[must_use]
    pub fn schedule_capacity(&self) -> usize {
        self.schedule_capacity
    }

    /// The compiled path latency from any external input or source to the latest output.
    ///
    /// Parallel paths and output channels are aligned to this latency with preallocated delay
    /// lines. A device layer still has to add its own measured round-trip latency.
    #[must_use]
    pub fn latency_frames(&self) -> usize {
        self.latency_frames
    }

    /// The conservative ring-out after every source stops.
    #[must_use]
    pub fn tail(&self) -> Tail {
        self.tail
    }

    /// One node's compiled timing metadata, if its stable key exists.
    #[must_use]
    pub fn node_info(&self, key: NodeKey) -> Option<NodeInfo> {
        let node = self.nodes.get(self.key_index(key)?)?;
        Some(node_info(node))
    }

    /// Every node's compiled timing metadata, in compiled order.
    pub fn node_infos(&self) -> impl Iterator<Item = NodeInfo> + '_ {
        self.nodes.iter().map(node_info)
    }

    /// How many nodes the plan owns.
    #[must_use]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// The stable key of a node in this plan, if the compiled slot exists.
    #[must_use]
    pub fn node_key(&self, node: NodeId) -> Option<NodeKey> {
        self.nodes.get(node.get()).map(|node| node.key)
    }

    /// The compiled slot of a stable key in this plan, if the key exists.
    #[must_use]
    pub fn node_id(&self, key: NodeKey) -> Option<NodeId> {
        self.key_order
            .binary_search_by_key(&key, |entry| entry.0)
            .ok()
            .and_then(|index| self.key_order.get(index))
            .map(|entry| entry.1)
    }

    /// The parameter addresses and descriptors this plan declares, sorted by node key and then
    /// by parameter id.
    #[must_use]
    pub fn parameters(&self) -> &[ParameterInfo] {
        &self.parameters
    }

    /// The target value of one node parameter, or `None` when the node or value is unknown.
    ///
    /// The value is the node's target, not the smoother's instantaneous state. This is an
    /// off-audio readback; it takes no lock and allocates nothing.
    #[must_use]
    pub fn parameter_value(&self, node: NodeKey, parameter: ParameterId) -> Option<f64> {
        let index = self.key_order.binary_search_by_key(&node, |entry| entry.0).ok()?;
        self.nodes
            .get(self.key_order.get(index)?.1.get())?
            .processor
            .parameter_value(parameter)
    }

    pub(crate) fn reset(&mut self) {
        for node in &mut self.nodes {
            node.processor.reset();
            for delay in &mut node.input_delays {
                delay.reset();
            }
        }
        for delay in &mut self.output_delays {
            delay.reset();
        }
        self.generated.clear();
    }

    pub(crate) fn output_slice(&self, channel: usize, frames: usize) -> Option<&[f64]> {
        let start = channel.checked_mul(self.max_block_frames)?;
        let end = start.checked_add(frames)?;
        if end > self.output_buffer.len() {
            return None;
        }
        self.output_buffer.get(start..end)
    }

    pub(crate) fn key_index(&self, key: NodeKey) -> Option<usize> {
        self.key_order
            .binary_search_by_key(&key, |entry| entry.0)
            .ok()
            .and_then(|index| self.key_order.get(index))
            .map(|entry| entry.1.get())
    }

    /// Render one block into the plan's output buffer.
    ///
    /// The engine has already validated the block shape and the top-level target/schedule
    /// rules. `event_filter` carries the active plan's addresses during a fade, so the retiring
    /// plan receives only events and targets the installed graph still declares. The returned
    /// counters cover only this plan's per-node capacity; the engine counts the active plan's.
    pub(crate) fn render_block(
        &mut self,
        inputs: InputBlock<'_>,
        frame_position: u64,
        frames: usize,
        targets: &[ParameterTarget],
        due: &[ScheduledEvent],
        event_filter: Option<&[ParameterInfo]>,
        dropped_targets: &mut u64,
        dropped_events: &mut u64,
    ) -> Result<(), RenderError> {
        let stride = self.max_block_frames;
        let context = ProcessContext {
            sample_rate: self.sample_rate,
            frame: frame_position,
            block_frames: frames,
        };
        let parameters = &self.parameters;
        let nodes = &mut self.nodes;
        let generated = &mut self.generated;
        generated.clear();
        for index in 0..nodes.len() {
            let (earlier, later) = nodes.split_at_mut(index);
            let Some(node) = later.first_mut() else {
                return Err(RenderError::InvalidGraph);
            };
            let earlier: &[Node] = earlier;

            for port in 0..node.inputs {
                let Some(source) = node.sources.get(port).copied() else {
                    return Err(RenderError::InvalidGraph);
                };
                let Some(start) = port.checked_mul(stride) else {
                    return Err(RenderError::InvalidGraph);
                };
                let Some(end) = start.checked_add(frames) else {
                    return Err(RenderError::InvalidGraph);
                };
                let Some(delay) = node.input_delays.get_mut(port) else {
                    return Err(RenderError::InvalidGraph);
                };
                let Some(destination) = node.io.get_mut(start..end) else {
                    return Err(RenderError::InvalidGraph);
                };
                match source {
                    Source::Input { channel } => {
                        let Some(sample) = inputs.channel(channel) else {
                            return Err(RenderError::InvalidGraph);
                        };
                        if sample.len() != frames {
                            return Err(RenderError::InvalidGraph);
                        }
                        delay.process(sample, destination);
                    }
                    Source::Node {
                        node: source_node,
                        channel,
                    } => {
                        let Some(source_node) = earlier.get(source_node.get()) else {
                            return Err(RenderError::InvalidGraph);
                        };
                        let Some(sample) = source_node.output_slice(channel, stride, frames) else {
                            return Err(RenderError::InvalidGraph);
                        };
                        delay.process(sample, destination);
                    }
                }
            }

            node.events.clear();
            for target in targets {
                if target.node() != node.key {
                    continue;
                }
                if !target.value().is_finite()
                    || !has_parameter(parameters, target.node(), target.parameter())
                    || event_filter
                        .is_some_and(|filter| !has_parameter(filter, target.node(), target.parameter()))
                {
                    continue;
                }
                let event = Event::parameter(node.id, target.parameter(), 0, target.value());
                let existing = node.events.iter_mut().find(|candidate| {
                    matches!(
                        candidate,
                        Event::Parameter { parameter, .. } if *parameter == target.parameter()
                    )
                });
                if let Some(slot) = existing {
                    *slot = event;
                } else if node.events.len() < node.event_capacity {
                    node.events.push(event);
                } else {
                    *dropped_targets = dropped_targets.saturating_add(1);
                }
            }
            for pending_event in due {
                if pending_event.node() != node.key {
                    continue;
                }
                if !pending_event.value().is_finite()
                    || !has_parameter(parameters, pending_event.node(), pending_event.parameter())
                    || event_filter.is_some_and(|filter| {
                        !has_parameter(filter, pending_event.node(), pending_event.parameter())
                    })
                {
                    continue;
                }
                let Some(offset) = pending_event.frame().checked_sub(frame_position) else {
                    *dropped_events = dropped_events.saturating_add(1);
                    continue;
                };
                let Ok(local) = u32::try_from(offset) else {
                    *dropped_events = dropped_events.saturating_add(1);
                    continue;
                };
                if node.events.len() < node.event_capacity {
                    node.events.push(Event::parameter(
                        node.id,
                        pending_event.parameter(),
                        local,
                        pending_event.value(),
                    ));
                } else {
                    *dropped_events = dropped_events.saturating_add(1);
                }
            }
            // Deliver the events earlier nodes generated for this node, preserving their order.
            let mut write = 0_usize;
            for read in 0..generated.len() {
                let generated_event = generated[read];
                if generated_event.node == node.key {
                    let valid = generated_event.value.is_finite()
                        && (generated_event.frame as usize) < frames
                        && has_parameter(parameters, generated_event.node, generated_event.parameter)
                        && event_filter.is_none_or(|filter| {
                            has_parameter(filter, generated_event.node, generated_event.parameter)
                        });
                    if valid && node.events.len() < node.event_capacity {
                        node.events.push(Event::parameter(
                            node.id,
                            generated_event.parameter,
                            generated_event.frame,
                            generated_event.value,
                        ));
                    } else {
                        *dropped_events = dropped_events.saturating_add(1);
                    }
                } else {
                    generated[write] = generated_event;
                    write += 1;
                }
            }
            generated.truncate(write);

            let Some(input_length) = node.inputs.checked_mul(stride) else {
                return Err(RenderError::InvalidGraph);
            };
            let (input_region, output_region) = node.io.split_at_mut(input_length);
            let Some(output_length) = node.outputs.checked_mul(stride) else {
                return Err(RenderError::InvalidGraph);
            };
            let Some(output_region) = output_region.get_mut(..output_length) else {
                return Err(RenderError::InvalidGraph);
            };
            output_region.fill(0.0);
            let input_block = InputBlock::new(input_region, node.inputs, stride, frames);
            let output_block = OutputBlock::new(output_region, node.outputs, stride, frames);
            node.processor
                .process(&context, input_block, output_block, &node.events);
            let mut sink = GeneratedEvents::new(generated, GENERATED_EVENT_CAPACITY);
            node.processor.drain_generated_events(&mut sink);
            *dropped_events = dropped_events.saturating_add(sink.dropped());
        }
        // Events aimed at a node that already ran, or at no node in this plan, cannot be
        // delivered in this block; count them rather than silently holding them.
        *dropped_events = dropped_events.saturating_add(generated.len() as u64);
        generated.clear();

        for channel in 0..self.output_channels {
            let Some(source) = self.outputs.get(channel).copied() else {
                return Err(RenderError::InvalidGraph);
            };
            let Some(start) = channel.checked_mul(self.max_block_frames) else {
                return Err(RenderError::InvalidGraph);
            };
            let Some(end) = start.checked_add(frames) else {
                return Err(RenderError::InvalidGraph);
            };
            let Some(delay) = self.output_delays.get_mut(channel) else {
                return Err(RenderError::InvalidGraph);
            };
            let Some(destination) = self.output_buffer.get_mut(start..end) else {
                return Err(RenderError::InvalidGraph);
            };
            match source {
                Source::Input { channel: external } => {
                    let Some(sample) = inputs.channel(external) else {
                        return Err(RenderError::InvalidGraph);
                    };
                    if sample.len() != frames {
                        return Err(RenderError::InvalidGraph);
                    }
                    delay.process(sample, destination);
                }
                Source::Node {
                    node: source_node,
                    channel: source_channel,
                } => {
                    let Some(source_node) = self.nodes.get(source_node.get()) else {
                        return Err(RenderError::InvalidGraph);
                    };
                    let Some(sample) = source_node.output_slice(source_channel, stride, frames) else {
                        return Err(RenderError::InvalidGraph);
                    };
                    delay.process(sample, destination);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn transfer_processors_from(&mut self, old: &mut GraphPlan) -> Result<(), InstallError> {
        for node in &self.nodes {
            let Some(old_index) = old.key_index(node.key) else {
                continue;
            };
            let Some(old_node) = old.nodes.get(old_index) else {
                return Err(InstallError::InvalidPlan);
            };
            if node.inputs != old_node.inputs
                || node.outputs != old_node.outputs
                || node.latency_frames != old_node.latency_frames
                || node.tail != old_node.tail
                || node.processor.parameters() != old_node.processor.parameters()
            {
                return Err(InstallError::NodeContractMismatch { key: node.key });
            }
        }
        for index in 0..self.nodes.len() {
            let Some(key) = self.nodes.get(index).map(|node| node.key) else {
                return Err(InstallError::InvalidPlan);
            };
            let Some(old_index) = old.key_index(key) else {
                continue;
            };
            let Some(new_node) = self.nodes.get_mut(index) else {
                return Err(InstallError::InvalidPlan);
            };
            let Some(old_node) = old.nodes.get_mut(old_index) else {
                return Err(InstallError::InvalidPlan);
            };
            std::mem::swap(&mut new_node.processor, &mut old_node.processor);
        }
        Ok(())
    }
}
