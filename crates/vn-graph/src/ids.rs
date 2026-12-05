//! Stable identifiers for a graph.
//!
//! The ids are small newtypes over `NonZeroU32`, issued by [`Graph`](crate::Graph). They are
//! stable for the graph's life and are not slab indices: a removed node leaves its id absent,
//! and a later node does not reuse it. [`PinId`] is the exception to a global counter — a pin
//! is addressed by its node, its side and its port, so a pin cannot name a different node.

use std::num::NonZeroU32;

/// The identifier of a node in a graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(NonZeroU32);

impl NodeId {
    /// The id for `raw`, or `None` for zero.
    #[must_use]
    pub const fn new(raw: u32) -> Option<Self> {
        match NonZeroU32::new(raw) {
            Some(raw) => Some(Self(raw)),
            None => None,
        }
    }

    /// The number behind the id.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0.get()
    }
}

/// The identifier of a link in a graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LinkId(NonZeroU32);

impl LinkId {
    /// The id for `raw`, or `None` for zero.
    #[must_use]
    pub const fn new(raw: u32) -> Option<Self> {
        match NonZeroU32::new(raw) {
            Some(raw) => Some(Self(raw)),
            None => None,
        }
    }

    /// The number behind the id.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0.get()
    }
}

/// Which side of a node a pin is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PinKind {
    /// An argument of the node.
    Input,
    /// A result of the node.
    Output,
}

/// The address of one pin: its node, its side and its port index.
///
/// A port index is stable because a node's pins are created with the node and never
/// reordered. The [`Pin`](crate::Pin) carries this id, so a pin's side and port are read from
/// the id rather than from a second map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PinId {
    node: NodeId,
    kind: PinKind,
    port: u16,
}

impl PinId {
    /// The pin at `node`'s `kind` side, port `port`.
    ///
    /// This does not check that the pin exists; [`Graph::pin`](crate::Graph::pin) does.
    #[must_use]
    pub const fn new(node: NodeId, kind: PinKind, port: u16) -> Self {
        Self { node, kind, port }
    }

    /// The node this pin belongs to.
    #[must_use]
    pub const fn node(self) -> NodeId {
        self.node
    }

    /// Which side of the node the pin is on.
    #[must_use]
    pub const fn kind(self) -> PinKind {
        self.kind
    }

    /// The port index within its side.
    #[must_use]
    pub const fn port(self) -> u16 {
        self.port
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_cannot_be_zero() {
        assert_eq!(NodeId::new(0), None);
        assert_eq!(LinkId::new(0), None);
        assert_eq!(NodeId::new(1).map(NodeId::get), Some(1));
    }

    #[test]
    fn a_pin_is_addressed_by_its_node_side_and_port() {
        let node = NodeId::new(7).expect("a node id");
        let pin = PinId::new(node, PinKind::Output, 2);
        assert_eq!(pin.node(), node);
        assert_eq!(pin.kind(), PinKind::Output);
        assert_eq!(pin.port(), 2);
    }

    #[test]
    fn ids_order_by_their_number() {
        let first = NodeId::new(1).expect("id");
        let second = NodeId::new(2).expect("id");
        assert!(first < second);
    }

    #[test]
    fn inputs_sort_before_outputs() {
        assert!(PinKind::Input < PinKind::Output);
    }
}
