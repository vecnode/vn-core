//! The typed refusals a graph edit can produce.
//!
//! Every refusal is data: the canvas puts the sentence in a notice, a test matches the
//! variant, and a caller never has to inspect a string to know what happened.

use std::fmt;

use crate::ids::{LinkId, NodeId, PinId};
use crate::pin::PinType;

/// Which budget a [`GraphError::Limit`] names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitKind {
    /// The graph has no room for another node.
    Nodes,
    /// The graph has no room for another link.
    Links,
    /// A node has no room for another pin.
    Pins,
}

impl fmt::Display for LimitKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Nodes => "nodes",
            Self::Links => "links",
            Self::Pins => "pins",
        };
        formatter.write_str(name)
    }
}

/// Why a graph edit was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GraphError {
    /// No node has this id.
    UnknownNode(NodeId),
    /// No pin has this address.
    UnknownPin(PinId),
    /// No link has this id.
    UnknownLink(LinkId),
    /// The source pin is an input; a link starts at an output.
    NotOutput(PinId),
    /// The destination pin is an output; a link ends at an input.
    NotInput(PinId),
    /// The input already has a link; disconnect it first.
    InputOccupied(PinId),
    /// The same output and input are already linked.
    DuplicateLink {
        /// The output pin.
        from: PinId,
        /// The input pin.
        to: PinId,
    },
    /// The same pin was named on both ends.
    SelfLoop,
    /// The output type does not fit the input type.
    TypeMismatch {
        /// The output's type.
        from: PinType,
        /// The input's type.
        to: PinType,
    },
    /// The wire would close a cycle; these are the nodes on the path, in order.
    Cycle {
        /// The nodes on the cycle, beginning and ending with the node the wire leaves.
        nodes: Vec<NodeId>,
    },
    /// A budget was reached.
    Limit {
        /// Which budget.
        what: LimitKind,
        /// The cap that was reached.
        max: usize,
    },
    /// The position is not finite.
    InvalidLayout,
    /// A node kind is empty.
    EmptyKind,
    /// A node with this id is already in the graph.
    IdTaken(NodeId),
    /// A link with this id is already in the graph.
    LinkIdTaken(LinkId),
    /// The id space is exhausted.
    IdExhausted,
}

impl fmt::Display for GraphError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownNode(id) => write!(formatter, "there is no node {}", id.get()),
            Self::UnknownPin(id) => write!(
                formatter,
                "there is no pin {} on node {}",
                id.port(),
                id.node().get()
            ),
            Self::UnknownLink(id) => write!(formatter, "there is no link {}", id.get()),
            Self::NotOutput(id) => write!(
                formatter,
                "pin {} on node {} is an input, not an output",
                id.port(),
                id.node().get()
            ),
            Self::NotInput(id) => write!(
                formatter,
                "pin {} on node {} is an output, not an input",
                id.port(),
                id.node().get()
            ),
            Self::InputOccupied(id) => write!(
                formatter,
                "input {} on node {} already has a wire",
                id.port(),
                id.node().get()
            ),
            Self::DuplicateLink { .. } => formatter.write_str("these pins are already linked"),
            Self::SelfLoop => formatter.write_str("a pin cannot be linked to itself"),
            Self::TypeMismatch { from, to } => {
                write!(formatter, "a {from:?} output does not fit a {to:?} input")
            }
            Self::Cycle { nodes } => {
                formatter.write_str("this wire would create a cycle: ")?;
                for (index, node) in nodes.iter().enumerate() {
                    if index > 0 {
                        formatter.write_str(" -> ")?;
                    }
                    write!(formatter, "{}", node.get())?;
                }
                Ok(())
            }
            Self::Limit { what, max } => write!(formatter, "the graph is at its limit of {max} {what}"),
            Self::InvalidLayout => formatter.write_str("the node position is not a finite number"),
            Self::EmptyKind => formatter.write_str("a node must name a kind"),
            Self::IdTaken(id) => write!(formatter, "node {} is already in the graph", id.get()),
            Self::LinkIdTaken(id) => write!(formatter, "link {} is already in the graph", id.get()),
            Self::IdExhausted => formatter.write_str("the graph has used every id"),
        }
    }
}

impl std::error::Error for GraphError {}
