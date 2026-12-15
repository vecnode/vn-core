//! Typed refusals from building, rendering and offline driving.

use core::fmt;

use crate::event::{NodeId, NodeKey};

/// Why a graph could not be built.
#[derive(Debug, Clone, PartialEq)]
pub enum GraphError {
    /// A sample rate must be finite and greater than zero.
    InvalidSampleRate(f64),
    /// A block must contain at least one frame.
    InvalidBlockFrames(usize),
    /// A node id does not name a node added to this builder.
    UnknownNode(NodeId),
    /// Two nodes in the same builder claimed the same stable key.
    DuplicateNodeKey {
        /// The key supplied more than once.
        key: NodeKey,
    },
    /// A connection named an input the target node does not have.
    UnknownNodeInput {
        /// The target node.
        node: NodeId,
        /// The requested input.
        input: usize,
    },
    /// A connection named an output the source node does not have.
    UnknownNodeOutput {
        /// The source node.
        node: NodeId,
        /// The requested output.
        output: usize,
    },
    /// A connection named an external input channel this engine does not have.
    UnknownInputChannel {
        /// The requested channel.
        channel: usize,
    },
    /// A connection named a graph output channel this engine does not have.
    UnknownOutputChannel {
        /// The requested channel.
        channel: usize,
    },
    /// A node's channel count and the maximum block would not fit in one scratch buffer.
    NodeChannelsOverflow {
        /// The node whose scratch buffer could not be sized.
        node: NodeId,
    },
    /// The plan's output mix buffer would not fit a `usize` length.
    OutputBufferOverflow,
    /// A node's latency and its inputs' path latency would overflow the frame counter.
    LatencyOverflow {
        /// The node whose path latency could not be represented.
        node: NodeId,
    },
    /// A node would consume an output of a later (or its own) node.
    ///
    /// Such an edge is a feedback loop. Put the loop inside one processor, where its delay is
    /// explicit, or insert a delay module; the top-level graph stays a directed acyclic plan.
    SourceNotEarlier {
        /// The node receiving the connection.
        target: NodeId,
        /// The node producing it; it is not earlier than `target`.
        source: NodeId,
    },
    /// A node input was never connected when the graph was built.
    UnconnectedInput {
        /// The node.
        node: NodeId,
        /// The input left open.
        input: usize,
    },
    /// A graph output channel was never connected when the graph was built.
    UnconnectedOutput {
        /// The channel left open.
        channel: usize,
    },
}

impl fmt::Display for GraphError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSampleRate(rate) => {
                write!(formatter, "sample rate {rate} Hz is not a finite positive number")
            }
            Self::InvalidBlockFrames(frames) => {
                write!(formatter, "a maximum block of {frames} frames cannot carry audio")
            }
            Self::UnknownNode(node) => write!(formatter, "{node} does not exist in this graph"),
            Self::DuplicateNodeKey { key } => {
                write!(formatter, "{key} was added to this graph more than once")
            }
            Self::UnknownNodeInput { node, input } => {
                write!(formatter, "{node} has no input {input}")
            }
            Self::UnknownNodeOutput { node, output } => {
                write!(formatter, "{node} has no output {output}")
            }
            Self::UnknownInputChannel { channel } => {
                write!(formatter, "this engine has no external input channel {channel}")
            }
            Self::UnknownOutputChannel { channel } => {
                write!(formatter, "this engine has no output channel {channel}")
            }
            Self::NodeChannelsOverflow { node } => {
                write!(
                    formatter,
                    "{node} has more channels than one block buffer can hold"
                )
            }
            Self::OutputBufferOverflow => {
                write!(formatter, "the graph output buffer would not fit in memory")
            }
            Self::LatencyOverflow { node } => {
                write!(formatter, "{node}'s latency path overflows the frame counter")
            }
            Self::SourceNotEarlier { target, source } => write!(
                formatter,
                "{target} cannot read {source}: a node may only read an earlier node's output"
            ),
            Self::UnconnectedInput { node, input } => {
                write!(formatter, "{node} input {input} was never connected")
            }
            Self::UnconnectedOutput { channel } => {
                write!(formatter, "output channel {channel} was never connected")
            }
        }
    }
}

impl std::error::Error for GraphError {}

/// Why a prepared graph plan could not be installed into a running engine.
#[derive(Debug, Clone, PartialEq)]
pub enum InstallError {
    /// The plan was prepared for a different sample rate.
    SampleRateMismatch {
        /// The running engine's rate.
        engine: f64,
        /// The plan's rate.
        plan: f64,
    },
    /// The plan was prepared for a different maximum block.
    MaxBlockFramesMismatch {
        /// The running engine's maximum block.
        engine: usize,
        /// The plan's maximum block.
        plan: usize,
    },
    /// The plan expects a different count of external input channels.
    InputChannelsMismatch {
        /// The running engine's input channels.
        engine: usize,
        /// The plan's input channels.
        plan: usize,
    },
    /// The plan writes a different count of output channels.
    OutputChannelsMismatch {
        /// The running engine's output channels.
        engine: usize,
        /// The plan's output channels.
        plan: usize,
    },
    /// The plan was prepared with a different scheduled-event capacity.
    ScheduleCapacityMismatch {
        /// The running engine's schedule capacity.
        engine: usize,
        /// The plan's schedule capacity.
        plan: usize,
    },
    /// A fade is still running; a second replacement must wait for it to finish.
    TransitionInProgress,
    /// The previous graph has not yet been returned to the control side.
    RetiredPlanPending,
    /// A fade cannot retain node DSP state because both graphs are live.
    FadeCannotRetainState,
    /// A node that the plan would retain changed its processing contract.
    NodeContractMismatch {
        /// The key whose channel or parameter contract changed.
        key: NodeKey,
    },
    /// The plan's internal node index was incomplete. A built plan cannot produce this.
    InvalidPlan,
}

impl fmt::Display for InstallError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SampleRateMismatch { engine, plan } => {
                write!(
                    formatter,
                    "the plan is {plan} Hz but the engine runs at {engine} Hz"
                )
            }
            Self::MaxBlockFramesMismatch { engine, plan } => {
                write!(
                    formatter,
                    "the plan's maximum block is {plan} but the engine uses {engine}"
                )
            }
            Self::InputChannelsMismatch { engine, plan } => {
                write!(
                    formatter,
                    "the plan has {plan} input channels but the engine has {engine}"
                )
            }
            Self::OutputChannelsMismatch { engine, plan } => {
                write!(
                    formatter,
                    "the plan has {plan} output channels but the engine has {engine}"
                )
            }
            Self::ScheduleCapacityMismatch { engine, plan } => {
                write!(
                    formatter,
                    "the plan's schedule capacity is {plan} but the engine uses {engine}"
                )
            }
            Self::TransitionInProgress => write!(formatter, "a graph transition is already running"),
            Self::RetiredPlanPending => {
                write!(
                    formatter,
                    "the previous graph has not been returned to the control side"
                )
            }
            Self::FadeCannotRetainState => {
                write!(
                    formatter,
                    "a fade keeps both graphs live and cannot retain node state"
                )
            }
            Self::NodeContractMismatch { key } => {
                write!(
                    formatter,
                    "{key} changed its channels or parameter contract; it cannot retain state"
                )
            }
            Self::InvalidPlan => write!(formatter, "the prepared graph plan is incomplete"),
        }
    }
}

impl std::error::Error for InstallError {}

/// Why one call to [`Engine::process`](crate::Engine::process) was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderError {
    /// The block has more frames than the engine was built for.
    BlockTooLong {
        /// The requested frames.
        frames: usize,
        /// The engine's maximum.
        max_frames: usize,
    },
    /// The input block has the wrong channel count.
    InputChannels {
        /// What the engine was built with.
        expected: usize,
        /// What the block has.
        got: usize,
    },
    /// The output block has the wrong channel count.
    OutputChannels {
        /// What the engine was built with.
        expected: usize,
        /// What the block has.
        got: usize,
    },
    /// The two blocks describe different numbers of frames.
    FramesMismatch {
        /// The input block's frames.
        inputs: usize,
        /// The output block's frames.
        outputs: usize,
    },
    /// The input block's channels or frames do not fit its backing store.
    InvalidInputBlock,
    /// The output block's channels or frames do not fit its backing store.
    InvalidOutputBlock,
    /// The engine's internal plan was incomplete. A built engine cannot produce this; it is
    /// reported rather than panicking if an invariant is ever broken.
    InvalidGraph,
}

impl fmt::Display for RenderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BlockTooLong { frames, max_frames } => write!(
                formatter,
                "a block of {frames} frames exceeds the prepared maximum of {max_frames}"
            ),
            Self::InputChannels { expected, got } => {
                write!(formatter, "expected {expected} input channels, got {got}")
            }
            Self::OutputChannels { expected, got } => {
                write!(formatter, "expected {expected} output channels, got {got}")
            }
            Self::FramesMismatch { inputs, outputs } => {
                write!(formatter, "input has {inputs} frames and output has {outputs}")
            }
            Self::InvalidInputBlock => write!(formatter, "the input block does not fit its buffer"),
            Self::InvalidOutputBlock => {
                write!(formatter, "the output block does not fit its buffer")
            }
            Self::InvalidGraph => write!(formatter, "the prepared graph is incomplete"),
        }
    }
}

impl std::error::Error for RenderError {}

/// Why [`Engine::render_offline`](crate::Engine::render_offline) refused a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfflineError {
    /// The external input channel count does not match the engine.
    InputChannels {
        /// What the engine was built with.
        expected: usize,
        /// How many channels the caller supplied.
        got: usize,
    },
    /// The output channel count does not match the engine.
    OutputChannels {
        /// What the engine was built with.
        expected: usize,
        /// How many channels the caller supplied.
        got: usize,
    },
    /// An input channel is shorter than the requested span.
    InputChannelTooShort {
        /// The channel index.
        channel: usize,
        /// Frames the channel has.
        available: usize,
        /// Frames the span asks for.
        required: usize,
    },
    /// An output channel is shorter than the requested span.
    OutputChannelTooShort {
        /// The channel index.
        channel: usize,
        /// Frames the channel has.
        available: usize,
        /// Frames the span asks for.
        required: usize,
    },
    /// The engine refused a block the driver built.
    Render(RenderError),
}

impl fmt::Display for OfflineError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InputChannels { expected, got } => {
                write!(formatter, "expected {expected} input channels, got {got}")
            }
            Self::OutputChannels { expected, got } => {
                write!(formatter, "expected {expected} output channels, got {got}")
            }
            Self::InputChannelTooShort {
                channel,
                available,
                required,
            } => write!(
                formatter,
                "input channel {channel} has {available} frames; the offline span needs {required}"
            ),
            Self::OutputChannelTooShort {
                channel,
                available,
                required,
            } => write!(
                formatter,
                "output channel {channel} has {available} frames; the offline span needs {required}"
            ),
            Self::Render(error) => write!(formatter, "the engine refused an offline block: {error}"),
        }
    }
}

impl std::error::Error for OfflineError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Render(error) => Some(error),
            Self::InputChannels { .. }
            | Self::OutputChannels { .. }
            | Self::InputChannelTooShort { .. }
            | Self::OutputChannelTooShort { .. } => None,
        }
    }
}

impl From<RenderError> for OfflineError {
    fn from(error: RenderError) -> Self {
        Self::Render(error)
    }
}
