//! Stable identifiers, the block-local event a processor receives, and the absolute timeline
//! event the engine accepts.

use core::fmt;

/// A node's stable identity across graph builds.
///
/// The owner supplies the value when adding a node to a builder. The same key may reappear in a
/// later plan, which is how a control surface, a target table and a state transfer recognise the
/// same logical node. A key is opaque to the engine; it carries no insertion index and no
/// compiled slot. The reference application maps its readable labels to keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeKey(u64);

impl NodeKey {
    /// A stable key for one logical node.
    #[must_use]
    pub const fn new(key: u64) -> Self {
        Self(key)
    }

    /// The owner-supplied value.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for NodeKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "node key {}", self.0)
    }
}

/// A node's compiled slot in one [`Engine`](crate::Engine).
///
/// The id is the node's insertion index in its builder. It is stable for the life of that
/// engine and is the address in the processor-facing [`Event`]; it is not the stable control
/// identity. Control events and targets use a [`NodeKey`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(usize);

impl NodeId {
    /// An id for the node at `index` in insertion order.
    #[must_use]
    pub const fn new(index: usize) -> Self {
        Self(index)
    }

    /// The insertion index this id names.
    #[must_use]
    pub const fn get(self) -> usize {
        self.0
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "node {}", self.0)
    }
}

/// A parameter inside one node.
///
/// Parameter ids are local to their node: gain's `0` and sine's `0` are different parameters
/// because the event also names the node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ParameterId(u16);

impl ParameterId {
    /// The parameter at `index` in the node's own order.
    #[must_use]
    pub const fn new(index: u16) -> Self {
        Self(index)
    }

    /// The node-local index this id names.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

impl fmt::Display for ParameterId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "parameter {}", self.0)
    }
}

/// One block-local event delivered to a processor.
///
/// `frame` is a zero-based offset **inside the block being processed**, not an absolute
/// timeline position. A value on frame 0 changes the parameter before the first sample; a
/// value on frame 31 changes it before sample 31. A processor that consumes the event at the
/// right sample is sample-accurate; the engine does not split blocks for it.
///
/// The engine builds these from [`ScheduledEvent`]s and delivers them to a node in
/// non-decreasing frame order. Direct processor tests may construct them; values that are not
/// finite are ignored by the reference processors, and a processor must never let a bad value
/// turn into a panic.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    /// Change one parameter, at a frame offset within the current block.
    Parameter {
        /// The node that owns the parameter.
        node: NodeId,
        /// The node-local parameter id.
        parameter: ParameterId,
        /// The zero-based offset in the block.
        frame: u32,
        /// The new value in the parameter's own units.
        value: f64,
    },
}

impl Event {
    /// A parameter event at a frame offset in the current block.
    #[must_use]
    pub const fn parameter(node: NodeId, parameter: ParameterId, frame: u32, value: f64) -> Self {
        Self::Parameter {
            node,
            parameter,
            frame,
            value,
        }
    }

    /// The node this event is addressed to.
    #[must_use]
    pub const fn node(self) -> NodeId {
        match self {
            Self::Parameter { node, .. } => node,
        }
    }

    /// The offset of this event inside the current block.
    #[must_use]
    pub const fn frame(self) -> u32 {
        match self {
            Self::Parameter { frame, .. } => frame,
        }
    }

    /// The same event at another offset inside the current block.
    #[must_use]
    pub const fn with_frame(self, frame: u32) -> Self {
        match self {
            Self::Parameter {
                node,
                parameter,
                value,
                ..
            } => Self::Parameter {
                node,
                parameter,
                frame,
                value,
            },
        }
    }
}

/// An immediate desired value for one parameter, from a control surface.
///
/// A target has no frame. The engine applies accepted targets at the start of the next block,
/// before a scheduled event at that block's first frame. It is the lossless control rail that
/// stands beside the scheduled-event queue; it is not a block-local [`Event`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParameterTarget {
    node: NodeKey,
    parameter: ParameterId,
    value: f64,
}

impl ParameterTarget {
    /// A target value for one node parameter.
    #[must_use]
    pub const fn new(node: NodeKey, parameter: ParameterId, value: f64) -> Self {
        Self {
            node,
            parameter,
            value,
        }
    }

    /// The node this target addresses.
    #[must_use]
    pub const fn node(self) -> NodeKey {
        self.node
    }

    /// The parameter this target addresses.
    #[must_use]
    pub const fn parameter(self) -> ParameterId {
        self.parameter
    }

    /// The desired value, in the parameter's own units.
    #[must_use]
    pub const fn value(self) -> f64 {
        self.value
    }
}

/// A timed parameter change on the engine's absolute sample timeline.
///
/// The frame is an absolute render frame, not an offset inside a block. The engine retains a
/// future event and applies it in the block that contains its frame. Events are ordered by
/// frame and arrival sequence; same-frame commands apply in arrival order. The processor sees
/// a block-local [`Event`] built from this value by the engine.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScheduledEvent {
    node: NodeKey,
    parameter: ParameterId,
    frame: u64,
    value: f64,
}

impl ScheduledEvent {
    /// A scheduled parameter change at an absolute frame.
    #[must_use]
    pub const fn new(node: NodeKey, parameter: ParameterId, frame: u64, value: f64) -> Self {
        Self {
            node,
            parameter,
            frame,
            value,
        }
    }

    /// The node this event addresses.
    #[must_use]
    pub const fn node(self) -> NodeKey {
        self.node
    }

    /// The parameter this event addresses.
    #[must_use]
    pub const fn parameter(self) -> ParameterId {
        self.parameter
    }

    /// The absolute frame at which this event takes effect.
    #[must_use]
    pub const fn frame(self) -> u64 {
        self.frame
    }

    /// The requested value, in the parameter's own units.
    #[must_use]
    pub const fn value(self) -> f64 {
        self.value
    }
}

/// A parameter change one processor generated for another node in the same rendered block.
///
/// The audio-rate arpeggiator uses this to start and release notes at exact frames without a
/// control-side clock. A generated event addresses a stable node key, carries a frame offset
/// into the block being rendered and is delivered only to nodes that have not run yet; the
/// engine counts a target that has already run, an unknown parameter and an overflow as a
/// dropped event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GeneratedEvent {
    /// The stable key of the node the event addresses.
    pub node: NodeKey,
    /// The parameter to change.
    pub parameter: ParameterId,
    /// The frame offset within the block being rendered.
    pub frame: u32,
    /// The requested value in the parameter's own units.
    pub value: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_can_be_re_addressed_to_another_frame() {
        let event = Event::parameter(NodeId::new(2), ParameterId::new(1), 7, 0.25);
        let moved = event.with_frame(3);
        assert_eq!(moved.node(), NodeId::new(2));
        assert_eq!(moved.frame(), 3);
        assert_eq!(event.frame(), 7);
    }
}
