//! The graph builder: sources, install options and the explicit wiring step that turns a
//! sequence of processors into a `GraphPlan` while refusing open inputs, invalid sources and
//! cycles.

use crate::error::GraphError;
use crate::event::{NodeId, NodeKey};
use crate::parameter::ParameterInfo;
use crate::processor::{PrepareContext, Processor, Tail};

use super::plan::*;
use super::*;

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

pub(crate) struct BuilderNode {
    key: NodeKey,
    processor: Box<dyn Processor>,
    inputs: usize,
    outputs: usize,
    sources: Vec<Option<Source>>,
}

/// Builds one prepared graph.
///
/// A node may only read an earlier node's output, so insertion order is the processing order
/// and a cycle is refused when the connection is made. The builder inserts the plan's alignment
/// delays when it is built; it never reorders a node's own processing.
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
    /// to wire this build and to address the processor-facing [`crate::event::Event`], not the identity a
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
            let latency_frames = processor.latency_frames();
            let tail = processor.tail();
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
                latency_frames,
                tail,
                path_latency_frames: 0,
                path_tail: Tail::Frames(0),
                input_delays: Vec::new(),
            });
        }
        for index in 0..nodes.len() {
            let (earlier, later) = nodes.split_at_mut(index);
            let Some(node) = later.first_mut() else {
                continue;
            };
            let mut input_latency = 0_usize;
            let mut input_tail = Tail::Frames(0);
            let mut source_latencies = Vec::with_capacity(node.sources.len());
            for source in &node.sources {
                let (latency, tail) = match source {
                    Source::Input { .. } => (0, Tail::Frames(0)),
                    Source::Node {
                        node: source_node, ..
                    } => {
                        let Some(source_node) = earlier.get(source_node.get()) else {
                            return Err(GraphError::UnknownNode(*source_node));
                        };
                        (source_node.path_latency_frames, source_node.path_tail)
                    }
                };
                input_latency = input_latency.max(latency);
                input_tail = input_tail.max(tail);
                source_latencies.push(latency);
            }
            let Some(path_latency) = input_latency.checked_add(node.latency_frames) else {
                return Err(GraphError::LatencyOverflow { node: node.id });
            };
            node.path_latency_frames = path_latency;
            node.path_tail = if node.inputs == 0 {
                Tail::Frames(0)
            } else {
                input_tail.after(node.tail)
            };
            node.input_delays = source_latencies
                .into_iter()
                .map(|latency| DelayLine::new(input_latency.saturating_sub(latency)))
                .collect();
        }

        let mut graph_latency = 0_usize;
        let mut graph_tail = Tail::Frames(0);
        let mut output_latencies = Vec::with_capacity(outputs.len());
        for source in &outputs {
            let (latency, tail) = match source {
                Source::Input { .. } => (0, Tail::Frames(0)),
                Source::Node { node, .. } => {
                    let Some(node) = nodes.get(node.get()) else {
                        return Err(GraphError::UnknownNode(*node));
                    };
                    (node.path_latency_frames, node.path_tail)
                }
            };
            graph_latency = graph_latency.max(latency);
            graph_tail = graph_tail.max(tail);
            output_latencies.push(latency);
        }
        let output_delays = output_latencies
            .into_iter()
            .map(|latency| DelayLine::new(graph_latency.saturating_sub(latency)))
            .collect();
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
            latency_frames: graph_latency,
            tail: graph_tail,
            output_delays,
            generated: Vec::with_capacity(GENERATED_EVENT_CAPACITY),
        })
    }
}
