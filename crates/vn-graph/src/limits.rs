//! The budgets a graph is held to.
//!
//! A graph can arrive from a file, a clipboard or a person dragging nodes; every one of those
//! is an input. These limits are checked before a node or a link is allocated, so a hostile
//! graph is a typed refusal rather than a process that grows until it stops.

/// The maximum nodes, links, pins and label lengths in one graph.
///
/// The defaults are the suite's: 4 096 nodes, 16 384 links, 32 pins on either side of one
/// node, a 256-character label and a 64-character kind. A caller that needs a different
/// graph builds one with `Graph::with_limits`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The most nodes the graph accepts.
    pub nodes: usize,
    /// The most links the graph accepts.
    pub links: usize,
    /// The most pins on one side of one node.
    pub pins_per_node: usize,
    /// The longest node label, in characters.
    pub label_chars: usize,
    /// The longest node kind key, in characters.
    pub kind_chars: usize,
    /// The longest text a parameter may hold, in characters.
    pub text_chars: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            nodes: 4_096,
            links: 16_384,
            pins_per_node: 32,
            label_chars: 256,
            kind_chars: 64,
            text_chars: 4_096,
        }
    }
}
