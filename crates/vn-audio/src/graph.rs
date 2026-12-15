//! The compiled graph plan, the timeline and the block-boundary replacement.
//!
//! Building is explicit: nodes are added under stable keys in order, each input is wired to an
//! output of an earlier node or to an external input, and the output channels are wired the
//! same way. [`GraphPlan`] owns every node, scratch buffer, parameter map and output buffer.
//! [`Engine`] owns that plan, the clock, the pending schedule, the transition state and the
//! dropped counters, so a prepared plan can replace the graph without losing the timeline.
//! [`Engine::process`] still needs no allocator in exchange for the block views and events it
//! is given.

use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;

use crate::block::{InputBlock, OutputBlock};
use crate::error::{GraphError, InstallError, RenderError};
use crate::event::{Event, NodeId, NodeKey, ParameterId, ParameterTarget, ScheduledEvent};
use crate::parameter::ParameterInfo;
use crate::processor::{PrepareContext, ProcessContext, Processor};

/// How many scheduled events the engine retains by default.
const DEFAULT_SCHEDULE_CAPACITY: usize = 1_024;

/// Where one input reads from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// One channel of the caller's input block.
    Input {
        /// The zero-based external input channel.
        channel: usize,
    },
    /// One output channel of a node.
    Node {
        /// The producing node.
        node: NodeId,
        /// The zero-based output channel of that node.
        channel: usize,
    },
}

impl Source {
    /// One channel of the caller's input block.
    #[must_use]
    pub const fn input(channel: usize) -> Self {
        Self::Input { channel }
    }

    /// One output channel of a node.
    #[must_use]
    pub const fn node(node: NodeId, channel: usize) -> Self {
        Self::Node { node, channel }
    }
}

/// How a prepared graph replaces the graph that is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transition {
    /// Install at the next block boundary. The caller owns the continuity question.
    Cut,
    /// Render both graphs for this many frames and mix them with an equal-gain linear fade.
    Fade {
        /// The fade length in frames. Zero is treated as a cut.
        frames: usize,
    },
}

/// What a cut does with the DSP state of an unchanged node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateTransfer {
    /// Move an unchanged processor into the new plan; a new or replaced node starts fresh.
    Retain,
    /// Start every node in the new plan from its prepared construction state.
    Fresh,
}

/// The transition and state policy of one graph install.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallOptions {
    /// Cut or fade.
    pub transition: Transition,
    /// Whether unchanged node processors retain their history.
    pub state: StateTransfer,
}

impl InstallOptions {
    /// A cut that retains the state of unchanged nodes.
    #[must_use]
    pub const fn cut() -> Self {
        Self {
            transition: Transition::Cut,
            state: StateTransfer::Retain,
        }
    }

    /// A cut that starts every node from its prepared construction state.
    #[must_use]
    pub const fn cut_fresh() -> Self {
        Self {
            transition: Transition::Cut,
            state: StateTransfer::Fresh,
        }
    }

    /// A fade that starts the new plan from fresh state. A fade cannot retain node state.
    #[must_use]
    pub const fn fade(frames: usize) -> Self {
        Self {
            transition: Transition::Fade { frames },
            state: StateTransfer::Fresh,
        }
    }
}

impl Default for InstallOptions {
    fn default() -> Self {
        Self::cut()
    }
}

struct BuilderNode {
    key: NodeKey,
    processor: Box<dyn Processor>,
    inputs: usize,
    outputs: usize,
    sources: Vec<Option<Source>>,
}

/// Builds one prepared graph.
///
/// A node may only read an earlier node's output, so insertion order is the processing order
/// and a cycle is refused when the connection is made. The builder does not reorder nodes or
/// insert latency compensation; those are later A2 work, not hidden behaviour.
pub struct EngineBuilder {
    sample_rate: f64,
    max_block_frames: usize,
    input_channels: usize,
    output_channels: usize,
    nodes: Vec<BuilderNode>,
    outputs: Vec<Option<Source>>,
    schedule_capacity: usize,
}

impl EngineBuilder {
    /// Start a graph for `sample_rate` Hz, blocks of at most `max_block_frames`, and the
    /// declared external input and output channel counts.
    ///
    /// # Errors
    ///
    /// Returns [`GraphError::InvalidSampleRate`] for a non-finite or non-positive rate and
    /// [`GraphError::InvalidBlockFrames`] for an empty maximum block.
    pub fn new(
        sample_rate: f64,
        max_block_frames: usize,
        input_channels: usize,
        output_channels: usize,
    ) -> Result<Self, GraphError> {
        if !sample_rate.is_finite() || sample_rate <= 0.0 {
            return Err(GraphError::InvalidSampleRate(sample_rate));
        }
        if max_block_frames == 0 {
            return Err(GraphError::InvalidBlockFrames(max_block_frames));
        }
        Ok(Self {
            sample_rate,
            max_block_frames,
            input_channels,
            output_channels,
            nodes: Vec::new(),
            outputs: vec![None; output_channels],
            schedule_capacity: DEFAULT_SCHEDULE_CAPACITY,
        })
    }

    /// Set how many scheduled events the engine can retain before rejecting new ones.
    ///
    /// The same number of per-node event slots, plus one per declared parameter, is reserved,
    /// so a full schedule and target commands cannot displace each other. A capacity of zero
    /// refuses every scheduled event while targets still work. The default is 1024.
    #[must_use]
    pub fn with_scheduled_event_capacity(mut self, capacity: usize) -> Self {
        self.schedule_capacity = capacity;
        self
    }

    /// Add a processor under a stable key and return its compiled slot.
    ///
    /// The key is the node's stable identity across graph builds; it must be unique in one
    /// builder and is checked when the graph is built. The returned [`NodeId`] is the slot used
    /// to wire this build and to address the processor-facing [`Event`], not the identity a
    /// control surface keeps. The processor's channel counts are read once, here, and are
    /// expected not to change.
    pub fn add(&mut self, key: NodeKey, processor: Box<dyn Processor>) -> NodeId {
        let inputs = processor.input_channels();
        let outputs = processor.output_channels();
        let id = NodeId::new(self.nodes.len());
        self.nodes.push(BuilderNode {
            key,
            processor,
            inputs,
            outputs,
            sources: vec![None; inputs],
        });
        id
    }

    fn validate_source(
        nodes: &[BuilderNode],
        input_channels: usize,
        target: Option<NodeId>,
        source: Source,
    ) -> Result<(), GraphError> {
        match source {
            Source::Input { channel } => {
                if channel < input_channels {
                    Ok(())
                } else {
                    Err(GraphError::UnknownInputChannel { channel })
                }
            }
            Source::Node { node, channel } => {
                let Some(source_node) = nodes.get(node.get()) else {
                    return Err(GraphError::UnknownNode(node));
                };
                if let Some(target) = target
                    && node.get() >= target.get()
                {
                    return Err(GraphError::SourceNotEarlier { target, source: node });
                }
                if channel < source_node.outputs {
                    Ok(())
                } else {
                    Err(GraphError::UnknownNodeOutput {
                        node,
                        output: channel,
                    })
                }
            }
        }
    }

    /// Connect one input of a node to a source.
    ///
    /// A later connection replaces an earlier one. The source must be an earlier node's
    /// output or one of the declared external input channels.
    ///
    /// # Errors
    ///
    /// Returns a typed [`GraphError`] for an unknown node, an input or output that does not
    /// exist, an external channel outside the declared count, or a source that is not earlier
    /// than the target.
    pub fn connect(&mut self, target: NodeId, input: usize, source: Source) -> Result<(), GraphError> {
        let Some(node) = self.nodes.get(target.get()) else {
            return Err(GraphError::UnknownNode(target));
        };
        if input >= node.inputs {
            return Err(GraphError::UnknownNodeInput { node: target, input });
        }
        Self::validate_source(&self.nodes, self.input_channels, Some(target), source)?;
        let Some(node) = self.nodes.get_mut(target.get()) else {
            return Err(GraphError::UnknownNode(target));
        };
        let Some(slot) = node.sources.get_mut(input) else {
            return Err(GraphError::UnknownNodeInput { node: target, input });
        };
        *slot = Some(source);
        Ok(())
    }

    /// Connect one graph output channel to a source.
    ///
    /// # Errors
    ///
    /// Returns a typed [`GraphError`] for a channel outside the declared output count or a
    /// source that does not exist.
    pub fn connect_output(&mut self, channel: usize, source: Source) -> Result<(), GraphError> {
        if channel >= self.output_channels {
            return Err(GraphError::UnknownOutputChannel { channel });
        }
        Self::validate_source(&self.nodes, self.input_channels, None, source)?;
        let Some(slot) = self.outputs.get_mut(channel) else {
            return Err(GraphError::UnknownOutputChannel { channel });
        };
        *slot = Some(source);
        Ok(())
    }

    /// Validate every connection, preallocate every node, call [`Processor::prepare`], and
    /// return an immutable-order engine with an empty timeline.
    ///
    /// # Errors
    ///
    /// Returns an unconnected input or output, or a node whose scratch buffer cannot be
    /// sized. Preparation is off the audio thread and may allocate.
    pub fn build(self) -> Result<Engine, GraphError> {
        let plan = self.build_plan()?;
        Ok(Engine::new(plan))
    }

    /// Build a prepared [`GraphPlan`] that can later replace a running graph.
    ///
    /// The plan owns its nodes, scratch buffers, parameter map and preallocated output buffer.
    /// It is built off the audio thread and may allocate. It becomes the initial graph through
    /// [`EngineBuilder::build`], or a replacement through [`Engine::install_plan`].
    ///
    /// # Errors
    ///
    /// Returns a duplicate key, an unconnected input or output, or a node whose scratch buffer
    /// cannot be sized. Preparation is off the audio thread and may allocate.
    pub fn build_plan(self) -> Result<GraphPlan, GraphError> {
        let Self {
            sample_rate,
            max_block_frames,
            input_channels,
            output_channels,
            nodes: builders,
            outputs: output_slots,
            schedule_capacity,
        } = self;

        let mut seen_keys = Vec::with_capacity(builders.len());
        for builder in &builders {
            if seen_keys.contains(&builder.key) {
                return Err(GraphError::DuplicateNodeKey { key: builder.key });
            }
            seen_keys.push(builder.key);
        }

        let mut outputs = Vec::with_capacity(output_channels);
        for (channel, slot) in output_slots.into_iter().enumerate() {
            let Some(source) = slot else {
                return Err(GraphError::UnconnectedOutput { channel });
            };
            outputs.push(source);
        }

        let prepare = PrepareContext {
            sample_rate,
            max_block_frames,
        };
        let mut nodes = Vec::with_capacity(builders.len());
        let mut parameters = Vec::new();
        for (index, builder) in builders.into_iter().enumerate() {
            let id = NodeId::new(index);
            let mut sources = Vec::with_capacity(builder.inputs);
            for input in 0..builder.inputs {
                let Some(source) = builder.sources.get(input).copied().flatten() else {
                    return Err(GraphError::UnconnectedInput { node: id, input });
                };
                sources.push(source);
            }
            let channels = builder
                .inputs
                .checked_add(builder.outputs)
                .ok_or(GraphError::NodeChannelsOverflow { node: id })?;
            let length = channels
                .checked_mul(max_block_frames)
                .ok_or(GraphError::NodeChannelsOverflow { node: id })?;
            let mut processor = builder.processor;
            let parameter_count = {
                let descriptors = processor.parameters();
                for descriptor in descriptors {
                    parameters.push(ParameterInfo {
                        node: builder.key,
                        descriptor: *descriptor,
                    });
                }
                descriptors.len()
            };
            let event_capacity = schedule_capacity.saturating_add(parameter_count);
            processor.prepare(&prepare);
            nodes.push(Node {
                id,
                key: builder.key,
                processor,
                inputs: builder.inputs,
                outputs: builder.outputs,
                sources,
                io: vec![0.0; length],
                events: Vec::with_capacity(event_capacity),
                event_capacity,
            });
        }
        parameters.sort_by_key(|info| (info.node, info.descriptor.id));
        let mut key_order: Vec<(NodeKey, NodeId)> = nodes.iter().map(|node| (node.key, node.id)).collect();
        key_order.sort_by_key(|entry| entry.0);
        let output_length = output_channels
            .checked_mul(max_block_frames)
            .ok_or(GraphError::OutputBufferOverflow)?;

        Ok(GraphPlan {
            sample_rate,
            max_block_frames,
            input_channels,
            output_channels,
            schedule_capacity,
            nodes,
            key_order,
            outputs,
            parameters,
            output_buffer: vec![0.0; output_length],
        })
    }
}

#[derive(Debug, Clone, Copy)]
struct PendingEvent {
    event: ScheduledEvent,
    sequence: u64,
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

struct Node {
    id: NodeId,
    key: NodeKey,
    processor: Box<dyn Processor>,
    inputs: usize,
    outputs: usize,
    sources: Vec<Source>,
    io: Vec<f64>,
    events: Vec<Event>,
    event_capacity: usize,
}

impl Node {
    fn output_slice(&self, channel: usize, stride: usize, frames: usize) -> Option<&[f64]> {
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
    sample_rate: f64,
    max_block_frames: usize,
    input_channels: usize,
    output_channels: usize,
    schedule_capacity: usize,
    nodes: Vec<Node>,
    key_order: Vec<(NodeKey, NodeId)>,
    outputs: Vec<Source>,
    parameters: Vec<ParameterInfo>,
    output_buffer: Vec<f64>,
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
            .finish()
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

    fn reset(&mut self) {
        for node in &mut self.nodes {
            node.processor.reset();
        }
    }

    fn output_slice(&self, channel: usize, frames: usize) -> Option<&[f64]> {
        let start = channel.checked_mul(self.max_block_frames)?;
        let end = start.checked_add(frames)?;
        if end > self.output_buffer.len() {
            return None;
        }
        self.output_buffer.get(start..end)
    }

    fn key_index(&self, key: NodeKey) -> Option<usize> {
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
    fn render_block(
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
                        destination.copy_from_slice(sample);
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
                        destination.copy_from_slice(sample);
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
        }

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
                    destination.copy_from_slice(sample);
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
                    destination.copy_from_slice(sample);
                }
            }
        }
        Ok(())
    }

    fn transfer_processors_from(&mut self, old: &mut GraphPlan) -> Result<(), InstallError> {
        for node in &self.nodes {
            let Some(old_index) = old.key_index(node.key) else {
                continue;
            };
            let Some(old_node) = old.nodes.get(old_index) else {
                return Err(InstallError::InvalidPlan);
            };
            if node.inputs != old_node.inputs
                || node.outputs != old_node.outputs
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

/// A running engine: the prepared plan, the timeline and the transition state.
///
/// The engine is `Send` (every processor is) and is meant to be moved to the audio thread
/// after [`EngineBuilder::build`] returns. It is not intended to be shared between threads.
/// One engine processes one block at a time; callers on one audio thread need no lock. A
/// replacement [`GraphPlan`] is installed at a block boundary with [`Engine::install_plan`];
/// the timeline, frame count and dropped counters stay in this engine.
pub struct Engine {
    plan: GraphPlan,
    retiring: Option<GraphPlan>,
    retired: Option<GraphPlan>,
    fade: Option<FadeState>,
    pending: BinaryHeap<Reverse<PendingEvent>>,
    due: Vec<ScheduledEvent>,
    pending_filter: Vec<PendingEvent>,
    schedule_capacity: usize,
    next_sequence: u64,
    frame_position: u64,
    dropped_events: u64,
    dropped_targets: u64,
    plan_generation: u64,
}

#[derive(Debug, Clone, Copy)]
struct FadeState {
    elapsed: usize,
    total: usize,
}

impl core::fmt::Debug for Engine {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter
            .debug_struct("Engine")
            .field("sample_rate", &self.plan.sample_rate)
            .field("max_block_frames", &self.plan.max_block_frames)
            .field("input_channels", &self.plan.input_channels)
            .field("output_channels", &self.plan.output_channels)
            .field("nodes", &self.plan.nodes.len())
            .field("parameters", &self.plan.parameters.len())
            .field("scheduled_events", &self.pending.len())
            .field("schedule_capacity", &self.schedule_capacity)
            .field("frame_position", &self.frame_position)
            .field("dropped_events", &self.dropped_events)
            .field("dropped_targets", &self.dropped_targets)
            .field("plan_generation", &self.plan_generation)
            .field("fading", &self.fade.is_some())
            .field("retired_pending", &self.retired.is_some())
            .finish()
    }
}

impl Engine {
    fn new(plan: GraphPlan) -> Self {
        let schedule_capacity = plan.schedule_capacity;
        Self {
            plan,
            retiring: None,
            retired: None,
            fade: None,
            pending: BinaryHeap::with_capacity(schedule_capacity),
            due: Vec::with_capacity(schedule_capacity),
            pending_filter: Vec::with_capacity(schedule_capacity),
            schedule_capacity,
            next_sequence: 0,
            frame_position: 0,
            dropped_events: 0,
            dropped_targets: 0,
            plan_generation: 0,
        }
    }

    /// The sample rate the engine was built for.
    #[must_use]
    pub fn sample_rate(&self) -> f64 {
        self.plan.sample_rate()
    }

    /// The largest block [`Self::process`] accepts.
    #[must_use]
    pub fn max_block_frames(&self) -> usize {
        self.plan.max_block_frames()
    }

    /// The number of external input channels the engine expects.
    #[must_use]
    pub fn input_channels(&self) -> usize {
        self.plan.input_channels()
    }

    /// The number of output channels the engine writes.
    #[must_use]
    pub fn output_channels(&self) -> usize {
        self.plan.output_channels()
    }

    /// The absolute frame at which the next block starts.
    #[must_use]
    pub fn frame_position(&self) -> u64 {
        self.frame_position
    }

    /// How many graph plans this engine has installed. It changes at every successful install
    /// and gives a control-side target table a cheap way to know that surviving targets must be
    /// sent again for the new plan.
    #[must_use]
    pub fn plan_generation(&self) -> u64 {
        self.plan_generation
    }

    /// How many nodes the active plan owns.
    #[must_use]
    pub fn node_count(&self) -> usize {
        self.plan.node_count()
    }

    /// The stable key of a node in the active plan, if the slot exists.
    #[must_use]
    pub fn node_key(&self, node: NodeId) -> Option<NodeKey> {
        self.plan.node_key(node)
    }

    /// The compiled slot of a stable key in the active plan, if the key exists.
    #[must_use]
    pub fn node_id(&self, key: NodeKey) -> Option<NodeId> {
        self.plan.node_id(key)
    }

    /// The parameter addresses and descriptors the active plan declares, sorted by node key and
    /// then by parameter id.
    #[must_use]
    pub fn parameters(&self) -> &[ParameterInfo] {
        self.plan.parameters()
    }

    /// The target value of one node parameter, or `None` when the node or value is unknown.
    ///
    /// The value is the node's target, not the smoother's instantaneous state. This is an
    /// off-audio readback; it takes no lock and allocates nothing.
    #[must_use]
    pub fn parameter_value(&self, node: NodeKey, parameter: ParameterId) -> Option<f64> {
        self.plan.parameter_value(node, parameter)
    }

    /// Whether a prepared plan can be installed now: no fade is running and the previous graph
    /// has already been returned to the control side.
    #[must_use]
    pub fn can_install(&self) -> bool {
        self.fade.is_none() && self.retiring.is_none() && self.retired.is_none()
    }

    /// Install a prepared plan at the next block boundary.
    ///
    /// The plan's sample rate, maximum block, external channel counts and scheduled-event
    /// capacity must match the running engine. A cut can retain unchanged processors by stable
    /// key; a fade starts the new processors from their prepared state. The old plan is kept
    /// in the engine until [`take_retired_plan`](Self::take_retired_plan) returns it; while it
    /// is held, further installs are refused. A failed install returns the plan unchanged.
    ///
    /// This is an audio-thread operation: it allocates nothing, takes no lock and drops
    /// nothing. It does not touch the timeline, frame count or dropped counters; pending
    /// events for addresses the new plan does not declare are rejected and counted.
    ///
    /// # Errors
    ///
    /// Returns the plan with the typed reason when the shape differs, a transition is still
    /// running, a retired plan has not been returned, or a retained node changed its contract.
    // The error carries the rejected plan so the audio thread drops nothing on a failed
    // install. Boxing it would allocate exactly on that failure path, so the large error stays.
    #[allow(clippy::result_large_err)]
    pub fn install_plan(
        &mut self,
        plan: GraphPlan,
        options: InstallOptions,
    ) -> Result<(), (GraphPlan, InstallError)> {
        if (self.plan.sample_rate - plan.sample_rate).abs() > 1e-6 {
            let error = InstallError::SampleRateMismatch {
                engine: self.plan.sample_rate,
                plan: plan.sample_rate,
            };
            return Err((plan, error));
        }
        if self.plan.max_block_frames != plan.max_block_frames {
            let error = InstallError::MaxBlockFramesMismatch {
                engine: self.plan.max_block_frames,
                plan: plan.max_block_frames,
            };
            return Err((plan, error));
        }
        if self.plan.input_channels != plan.input_channels {
            let error = InstallError::InputChannelsMismatch {
                engine: self.plan.input_channels,
                plan: plan.input_channels,
            };
            return Err((plan, error));
        }
        if self.plan.output_channels != plan.output_channels {
            let error = InstallError::OutputChannelsMismatch {
                engine: self.plan.output_channels,
                plan: plan.output_channels,
            };
            return Err((plan, error));
        }
        if self.schedule_capacity != plan.schedule_capacity {
            let error = InstallError::ScheduleCapacityMismatch {
                engine: self.schedule_capacity,
                plan: plan.schedule_capacity,
            };
            return Err((plan, error));
        }
        if self.fade.is_some() || self.retiring.is_some() {
            return Err((plan, InstallError::TransitionInProgress));
        }
        if self.retired.is_some() {
            return Err((plan, InstallError::RetiredPlanPending));
        }
        if matches!(options.transition, Transition::Fade { .. }) && options.state == StateTransfer::Retain {
            return Err((plan, InstallError::FadeCannotRetainState));
        }

        let mut plan = plan;
        if options.state == StateTransfer::Retain
            && let Err(error) = plan.transfer_processors_from(&mut self.plan)
        {
            return Err((plan, error));
        }
        let old = std::mem::replace(&mut self.plan, plan);
        match options.transition {
            Transition::Cut => {
                self.retired = Some(old);
            }
            Transition::Fade { frames: 0 } => {
                self.retired = Some(old);
            }
            Transition::Fade { frames } => {
                self.retiring = Some(old);
                self.fade = Some(FadeState {
                    elapsed: 0,
                    total: frames,
                });
            }
        }
        self.filter_timeline_for_active_plan();
        self.plan_generation = self.plan_generation.saturating_add(1);
        Ok(())
    }

    /// Take the retired plan once the audio side has returned it.
    ///
    /// The caller must destroy it on the control side, not in the audio callback.
    #[must_use]
    pub fn take_retired_plan(&mut self) -> Option<GraphPlan> {
        self.retired.take()
    }

    fn filter_timeline_for_active_plan(&mut self) {
        self.pending_filter.clear();
        while let Some(Reverse(pending)) = self.pending.pop() {
            self.pending_filter.push(pending);
        }
        for pending in self.pending_filter.drain(..) {
            if has_parameter(
                self.plan.parameters(),
                pending.event.node(),
                pending.event.parameter(),
            ) {
                self.pending.push(Reverse(pending));
            } else {
                self.dropped_events = self.dropped_events.saturating_add(1);
            }
        }
        let before = self.due.len();
        self.due
            .retain(|event| has_parameter(self.plan.parameters(), event.node(), event.parameter()));
        self.dropped_events = self
            .dropped_events
            .saturating_add((before - self.due.len()) as u64);
    }

    /// Scheduled events rejected since this engine was built because the schedule was full, an
    /// address or value was invalid, or the event frame had already passed. [`reset`](Self::reset)
    /// does not clear this counter.
    #[must_use]
    pub fn dropped_events(&self) -> u64 {
        self.dropped_events
    }

    /// Parameter targets rejected since this engine was built because their address or value
    /// was invalid, or because a target could not be reserved in a node's event buffer.
    /// [`reset`](Self::reset) does not clear this counter.
    #[must_use]
    pub fn dropped_targets(&self) -> u64 {
        self.dropped_targets
    }

    /// Reset the active and retiring plans, the pending scheduled timeline and the engine's
    /// frame counter. This is off the audio thread and frees nothing. It clears DSP history and
    /// scheduled events, not parameter targets: the values set by events and parameter targets
    /// stay in place. It also keeps the cumulative dropped-event and dropped-target counters;
    /// build a fresh engine to start them at zero. Use the target rail, or a fresh engine, to
    /// change parameters.
    pub fn reset(&mut self) {
        self.plan.reset();
        if let Some(retiring) = &mut self.retiring {
            retiring.reset();
        }
        self.pending.clear();
        self.due.clear();
        self.next_sequence = 0;
        self.frame_position = 0;
    }

    /// Render one block with no immediate parameter targets.
    ///
    /// `inputs` and `outputs` must have the channel counts the builder declared, the same
    /// frame count, and fit their backing data. Scheduled events use absolute frames; future
    /// events are retained, and an event whose frame has already passed is rejected and
    /// counted.
    ///
    /// # Errors
    ///
    /// The block is refused before any node runs when its shape is wrong. A successful call
    /// advances [`frame_position`](Self::frame_position) by the frame count.
    pub fn process(
        &mut self,
        inputs: InputBlock<'_>,
        outputs: OutputBlock<'_>,
        events: &[ScheduledEvent],
    ) -> Result<(), RenderError> {
        self.process_with_targets(inputs, outputs, events, &[])
    }

    /// Render one block with scheduled events and immediate parameter targets.
    ///
    /// Accepted targets become parameter events at the first frame of the block, before any
    /// scheduled event at that frame. A finite value outside the descriptor's range is
    /// delivered; the processor applies its own safety clamp. A target for an unknown node or
    /// parameter, or with a non-finite value, is rejected and counted in
    /// [`dropped_targets`](Self::dropped_targets).
    ///
    /// Scheduled events are ordered by absolute frame and arrival order. An event for a frame
    /// in the current block is applied there; a future event is retained. An event whose frame
    /// is before the current block start is late, and an event that would exceed the schedule
    /// capacity is rejected; both are counted in [`dropped_events`](Self::dropped_events).
    /// Unknown addresses and non-finite values are rejected the same way.
    ///
    /// Every node reserves capacity for all of its parameter targets and for every event the
    /// pending schedule can hold, so a full schedule and a target cannot displace each other.
    /// A zero-frame block applies no target or event and accepts no schedule change.
    ///
    /// # Errors
    ///
    /// The block is refused before any node runs when its shape is wrong. A successful call
    /// advances [`frame_position`](Self::frame_position) by the frame count.
    pub fn process_with_targets(
        &mut self,
        inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[ScheduledEvent],
        targets: &[ParameterTarget],
    ) -> Result<(), RenderError> {
        let frames = inputs.frames();
        if outputs.frames() != frames {
            return Err(RenderError::FramesMismatch {
                inputs: frames,
                outputs: outputs.frames(),
            });
        }
        if frames > self.plan.max_block_frames {
            return Err(RenderError::BlockTooLong {
                frames,
                max_frames: self.plan.max_block_frames,
            });
        }
        if inputs.channels() != self.plan.input_channels {
            return Err(RenderError::InputChannels {
                expected: self.plan.input_channels,
                got: inputs.channels(),
            });
        }
        if outputs.channels() != self.plan.output_channels {
            return Err(RenderError::OutputChannels {
                expected: self.plan.output_channels,
                got: outputs.channels(),
            });
        }
        if !inputs.is_valid() {
            return Err(RenderError::InvalidInputBlock);
        }
        if !outputs.is_valid() {
            return Err(RenderError::InvalidOutputBlock);
        }
        if frames == 0 {
            return Ok(());
        }

        let mut dropped_events = 0_u64;
        let mut dropped_targets = 0_u64;
        for target in targets {
            if !target.value().is_finite()
                || !has_parameter(self.plan.parameters(), target.node(), target.parameter())
            {
                dropped_targets = dropped_targets.saturating_add(1);
            }
        }
        for &event in events {
            if !event.value().is_finite()
                || !has_parameter(self.plan.parameters(), event.node(), event.parameter())
                || event.frame() < self.frame_position
                || self.pending.len() >= self.schedule_capacity
            {
                dropped_events = dropped_events.saturating_add(1);
                continue;
            }
            let sequence = self.next_sequence;
            self.next_sequence = self.next_sequence.saturating_add(1);
            self.pending.push(Reverse(PendingEvent { event, sequence }));
        }
        let block_end = self.frame_position.saturating_add(frames as u64);
        self.due.clear();
        while self
            .pending
            .peek()
            .is_some_and(|pending| pending.0.event.frame() < block_end)
        {
            let Some(Reverse(pending)) = self.pending.pop() else {
                break;
            };
            self.due.push(pending.event);
        }

        let frame_position = self.frame_position;
        let mut plan_dropped_targets = 0_u64;
        let mut plan_dropped_events = 0_u64;
        self.plan.render_block(
            inputs,
            frame_position,
            frames,
            targets,
            &self.due,
            None,
            &mut plan_dropped_targets,
            &mut plan_dropped_events,
        )?;
        if self.fade.is_some() {
            let active_parameters = self.plan.parameters();
            if let Some(retiring) = self.retiring.as_mut() {
                let mut ignored_targets = 0_u64;
                let mut ignored_events = 0_u64;
                retiring.render_block(
                    inputs,
                    frame_position,
                    frames,
                    targets,
                    &self.due,
                    Some(active_parameters),
                    &mut ignored_targets,
                    &mut ignored_events,
                )?;
            }
        }

        self.due.clear();

        let fade = self.fade;
        for channel in 0..self.plan.output_channels {
            let Some(active) = self.plan.output_slice(channel, frames) else {
                return Err(RenderError::InvalidGraph);
            };
            let Some(destination) = outputs.channel_mut(channel) else {
                return Err(RenderError::InvalidOutputBlock);
            };
            if let Some(fade) = fade {
                let Some(retiring) = self
                    .retiring
                    .as_ref()
                    .and_then(|plan| plan.output_slice(channel, frames))
                else {
                    return Err(RenderError::InvalidGraph);
                };
                let total = fade.total.max(1) as f64;
                for (index, sample) in destination.iter_mut().enumerate() {
                    let mix = ((fade.elapsed + index) as f64 / total).clamp(0.0, 1.0);
                    *sample = active[index] * mix + retiring[index] * (1.0 - mix);
                }
            } else {
                destination.copy_from_slice(active);
            }
        }
        if let Some(fade) = &mut self.fade {
            fade.elapsed = fade.elapsed.saturating_add(frames);
            if fade.elapsed >= fade.total {
                self.retired = self.retiring.take();
                self.fade = None;
            }
        }

        self.frame_position = self.frame_position.saturating_add(frames as u64);
        self.dropped_events = self
            .dropped_events
            .saturating_add(dropped_events)
            .saturating_add(plan_dropped_events);
        self.dropped_targets = self
            .dropped_targets
            .saturating_add(dropped_targets)
            .saturating_add(plan_dropped_targets);
        Ok(())
    }
}

/// Whether the built graph declares `node` and `parameter`.
fn has_parameter(parameters: &[ParameterInfo], node: NodeKey, parameter: ParameterId) -> bool {
    parameters
        .binary_search_by_key(&(node, parameter), |info| (info.node, info.descriptor.id))
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gain::{GAIN, Gain};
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
