//! Stable identifiers and the sample-offset events the engine carries.

use core::fmt;

/// A node in one compiled [`Engine`](crate::Engine).
///
/// The id is the node's insertion index in its builder. It is stable for the life of that
/// engine and is what a caller puts on a parameter event; it is not a global namespace.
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

/// One event addressed to a parameter.
///
/// `frame` is a zero-based offset **inside the block being processed**, not an absolute
/// timeline position. A value arriving on frame 0 changes the parameter before the first
/// sample; a value on frame 31 changes it before sample 31. A processor that consumes the
/// event at the right sample is sample-accurate; the engine does not split blocks for it.
///
/// Events for one node must be in non-decreasing frame order. Callers that build automation
/// out of order should sort it before the callback. Values that are not finite are ignored by
/// the reference processors; a processor must never let a bad value turn into a panic.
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
    node: NodeId,
    parameter: ParameterId,
    value: f64,
}

impl ParameterTarget {
    /// A target value for one node parameter.
    #[must_use]
    pub const fn new(node: NodeId, parameter: ParameterId, value: f64) -> Self {
        Self {
            node,
            parameter,
            value,
        }
    }

    /// The node this target addresses.
    #[must_use]
    pub const fn node(self) -> NodeId {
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
