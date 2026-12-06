//! The command log behind undo and redo.
//!
//! A snapshot per edit would be correct and wasteful: a graph of four thousand nodes copied
//! on every drag frame is the cost this log exists to avoid. Each [`Command`] stores exactly
//! what it changed — a node, a link, a position before and after — and knows how to apply
//! and invert itself.
//!
//! The log is capped at [`DEFAULT_LIMIT`] commands and is not persisted: it is a session's
//! memory of what a person did, not part of the document. A drag records one [`Command`] on
//! release, not one per frame, and two edits to the same parameter merge, so typing a number
//! into the inspector is one undo.

use vn_graph::{Graph, GraphError, Layout2d, Link, Node, NodeId, RemovedNode, Value};

/// How many commands a fresh [`History`] remembers.
pub const DEFAULT_LIMIT: usize = 100;

/// One reversible edit.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// A node that was added; the undo removes it.
    Added(Node),
    /// A node that was removed, with the links that came out with it.
    Removed(RemovedNode),
    /// Several nodes that were removed as one gesture, in the order they were taken.
    RemovedMany(Vec<RemovedNode>),
    /// A link that was made; the undo disconnects it.
    Connected(Link),
    /// A link that was removed; the undo puts it back with the same id.
    Disconnected(Link),
    /// One or more nodes that moved, each with its position before and after.
    Moved(Vec<(NodeId, Layout2d, Layout2d)>),
    /// A node's label.
    Labelled {
        /// The node.
        node: NodeId,
        /// The label before the edit.
        before: String,
        /// The label after it.
        after: String,
    },
    /// One parameter, present or absent on either side.
    Parameter {
        /// The node.
        node: NodeId,
        /// The parameter's key.
        key: String,
        /// The value before the edit, if the parameter existed.
        before: Option<Value>,
        /// The value after it, if it still exists.
        after: Option<Value>,
    },
    /// A node's collapsed state.
    Collapsed {
        /// The node.
        node: NodeId,
        /// Whether it was collapsed before.
        before: bool,
        /// Whether it is collapsed after.
        after: bool,
    },
    /// Several edits that one gesture made, applied and reverted as a unit.
    ///
    /// A paste or a duplicate adds nodes and the wires between them; undoing it one node at
    /// a time would leave half a copy behind. The batch is atomic: it is applied to a staging
    /// copy and only replaces the graph when every step succeeded.
    Batch(Vec<Command>),
}

impl Command {
    /// Apply the change this command describes.
    ///
    /// # Errors
    ///
    /// The [`GraphError`] the underlying edit returns, which is a stale id or a graph that
    /// no longer has room.
    pub fn apply(&self, graph: &mut Graph) -> Result<(), GraphError> {
        match self {
            Self::Added(node) => graph.insert_existing(node.clone(), &[]),
            Self::Removed(removed) => graph.remove_node(removed.node.id()).map(|_| ()),
            Self::RemovedMany(removed) => {
                for entry in removed {
                    graph.remove_node(entry.node.id())?;
                }
                Ok(())
            }
            Self::Connected(link) => graph.insert_link(*link),
            Self::Disconnected(link) => graph.disconnect_link(link.id).map(|_| ()),
            Self::Moved(nodes) => move_to(graph, nodes, |entry| entry.2),
            Self::Labelled { node, after, .. } => graph.set_label(*node, after),
            Self::Parameter { node, key, after, .. } => match after {
                Some(value) => graph.set_param(*node, key, value.clone()),
                None => graph.remove_param(*node, key).map(|_| ()),
            },
            Self::Collapsed { node, after, .. } => graph.set_collapsed(*node, *after),
            Self::Batch(commands) => {
                let mut staged = graph.clone();
                for command in commands {
                    command.apply(&mut staged)?;
                }
                *graph = staged;
                Ok(())
            }
        }
    }

    /// Put the graph back the way it was before this command.
    ///
    /// # Errors
    ///
    /// The [`GraphError`] the inverse edit returns.
    pub fn revert(&self, graph: &mut Graph) -> Result<(), GraphError> {
        match self {
            Self::Added(node) => graph.remove_node(node.id()).map(|_| ()),
            Self::Removed(removed) => graph.insert_existing(removed.node.clone(), &removed.links),
            Self::RemovedMany(removed) => {
                // Two passes, on a staging copy: every node comes back before any wire is
                // re-made, because a wire may point at a node that has not been re-inserted
                // yet — ids do not follow the direction of the data. A refused link leaves the
                // graph exactly as it was.
                let mut staged = graph.clone();
                for entry in removed {
                    staged.insert_existing(entry.node.clone(), &[])?;
                }
                for entry in removed {
                    for link in &entry.links {
                        staged.insert_link(*link)?;
                    }
                }
                *graph = staged;
                Ok(())
            }
            Self::Connected(link) => graph.disconnect_link(link.id).map(|_| ()),
            Self::Disconnected(link) => graph.insert_link(*link),
            Self::Moved(nodes) => move_to(graph, nodes, |entry| entry.1),
            Self::Labelled { node, before, .. } => graph.set_label(*node, before),
            Self::Parameter {
                node, key, before, ..
            } => match before {
                Some(value) => graph.set_param(*node, key, value.clone()),
                None => graph.remove_param(*node, key).map(|_| ()),
            },
            Self::Collapsed { node, before, .. } => graph.set_collapsed(*node, *before),
            Self::Batch(commands) => {
                let mut staged = graph.clone();
                for command in commands.iter().rev() {
                    command.revert(&mut staged)?;
                }
                *graph = staged;
                Ok(())
            }
        }
    }

    /// A short, stable name for the kind of edit, for a log line or a status bar.
    ///
    /// The word is a code, not a sentence: the application owns the copy, and a page that
    /// prints "move" in its own language looks the word up rather than translating a string
    /// the kit chose.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Added(_) => "add",
            Self::Removed(_) | Self::RemovedMany(_) => "remove",
            Self::Connected(_) => "connect",
            Self::Disconnected(_) => "disconnect",
            Self::Moved(_) => "move",
            Self::Labelled { .. } => "label",
            Self::Parameter { .. } => "parameter",
            Self::Collapsed { .. } => "collapse",
            Self::Batch(_) => "batch",
        }
    }

    /// Whether this command is about `node`, which the canvas' selection rules ask.
    #[must_use]
    pub fn is_about(&self, node: NodeId) -> bool {
        match self {
            Self::Added(entry) => entry.id() == node,
            Self::Removed(entry) => entry.node.id() == node,
            Self::RemovedMany(entries) => entries.iter().any(|entry| entry.node.id() == node),
            Self::Moved(nodes) => nodes.iter().any(|entry| entry.0 == node),
            Self::Labelled { node: id, .. }
            | Self::Parameter { node: id, .. }
            | Self::Collapsed { node: id, .. } => *id == node,
            Self::Connected(_) | Self::Disconnected(_) => false,
            Self::Batch(commands) => commands.iter().any(|command| command.is_about(node)),
        }
    }

    /// Merge `next` into this command when it is the same parameter of the same node.
    ///
    /// Returns whether it merged. The inspector relies on this so that typing `1`, `2`, `3`
    /// into one field is a single undo rather than three.
    pub fn merge(&mut self, next: &Self) -> bool {
        match (self, next) {
            (
                Self::Parameter { node, key, after, .. },
                Self::Parameter {
                    node: next_node,
                    key: next_key,
                    after: next_after,
                    ..
                },
            ) if node == next_node && key == next_key => {
                *after = next_after.clone();
                true
            }
            (
                Self::Labelled { node, after, .. },
                Self::Labelled {
                    node: next_node,
                    after: next_after,
                    ..
                },
            ) if node == next_node => {
                *after = next_after.clone();
                true
            }
            _ => false,
        }
    }
}

/// Set every node's position from the entry's chosen slot.
fn move_to(
    graph: &mut Graph,
    nodes: &[(NodeId, Layout2d, Layout2d)],
    pick: impl Fn(&(NodeId, Layout2d, Layout2d)) -> Layout2d,
) -> Result<(), GraphError> {
    for entry in nodes {
        graph.set_layout(entry.0, pick(entry))?;
    }
    Ok(())
}

/// The undo and redo stacks.
#[derive(Clone, Debug)]
pub struct History {
    done: Vec<Command>,
    undone: Vec<Command>,
    limit: usize,
}

impl Default for History {
    fn default() -> Self {
        Self::new(DEFAULT_LIMIT)
    }
}

impl History {
    /// An empty history that remembers at most `limit` commands.
    ///
    /// A limit of zero is treated as one: a history that remembers nothing cannot undo, and
    /// a caller that passed zero meant "small", not "broken".
    #[must_use]
    pub fn new(limit: usize) -> Self {
        Self {
            done: Vec::new(),
            undone: Vec::new(),
            limit: limit.max(1),
        }
    }

    /// Record a command that has already been applied to the graph.
    ///
    /// A command for the same parameter as the newest one merges into it; anything else
    /// clears the redo stack, because a new edit after an undo is a new branch.
    pub fn record(&mut self, command: Command) {
        self.undone.clear();
        if let Some(last) = self.done.last_mut()
            && last.merge(&command)
        {
            return;
        }
        if self.done.len() >= self.limit {
            self.done.remove(0);
        }
        self.done.push(command);
    }

    /// Undo the newest command, returning whether there was one.
    ///
    /// A command whose inverse is refused stays on the stack: the alternative is an undo that
    /// silently loses the edit it could not revert, so the next attempt would skip it.
    ///
    /// # Errors
    ///
    /// The [`GraphError`] the inverse edit returns.
    pub fn undo(&mut self, graph: &mut Graph) -> Result<bool, GraphError> {
        let Some(command) = self.done.pop() else {
            return Ok(false);
        };
        if let Err(error) = command.revert(graph) {
            self.done.push(command);
            return Err(error);
        }
        self.undone.push(command);
        Ok(true)
    }

    /// Redo the most recently undone command, returning whether there was one.
    ///
    /// A command whose edit is refused stays on the redo stack, for the same reason an undo
    /// does.
    ///
    /// # Errors
    ///
    /// The [`GraphError`] the edit returns.
    pub fn redo(&mut self, graph: &mut Graph) -> Result<bool, GraphError> {
        let Some(command) = self.undone.pop() else {
            return Ok(false);
        };
        if let Err(error) = command.apply(graph) {
            self.undone.push(command);
            return Err(error);
        }
        self.done.push(command);
        Ok(true)
    }

    /// The newest command, for a page that prints what was just edited.
    #[must_use]
    pub fn last(&self) -> Option<&Command> {
        self.done.last()
    }

    /// Whether there is something to undo.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }

    /// Whether there is something to redo.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    /// Forget every command, as a document load or a reset does.
    pub fn clear(&mut self) {
        self.done.clear();
        self.undone.clear();
    }

    /// How many commands are waiting to be undone.
    #[must_use]
    pub fn len(&self) -> usize {
        self.done.len()
    }

    /// Whether nothing has been recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.done.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vn_graph::{PinId, PinKind, PinType};

    fn graph_with_node() -> (Graph, NodeId) {
        let mut graph = Graph::new();
        let id = graph
            .add_node(
                "math.add",
                "Add",
                Layout2d::new(10.0, 20.0),
                &[PinType::Float],
                &[PinType::Float],
            )
            .expect("node");
        (graph, id)
    }

    #[test]
    fn an_added_node_is_removed_by_undo_and_returns_with_its_id() {
        let (mut graph, id) = graph_with_node();
        let node = graph.node(id).expect("node").clone();
        let mut history = History::default();
        history.record(Command::Added(node));
        assert!(history.undo(&mut graph).expect("undo"));
        assert_eq!(graph.node_count(), 0);
        assert!(history.redo(&mut graph).expect("redo"));
        assert_eq!(graph.node(id).map(Node::label), Some("Add"));
    }

    #[test]
    fn a_removed_node_returns_with_its_links() {
        let mut graph = Graph::new();
        let first = graph
            .add_node("a", "A", Layout2d::default(), &[], &[PinType::Float])
            .expect("a");
        let second = graph
            .add_node("b", "B", Layout2d::default(), &[PinType::Float], &[])
            .expect("b");
        let from = graph.node(first).expect("a").outputs()[0].id;
        let to = graph.node(second).expect("b").inputs()[0].id;
        graph.connect(from, to).expect("wire");
        let removed = graph.remove_node(first).expect("remove");
        let mut history = History::default();
        history.record(Command::Removed(removed));
        assert_eq!(graph.link_count(), 0);
        assert!(history.undo(&mut graph).expect("undo"));
        assert_eq!(graph.node_count(), 2);
        assert_eq!(graph.link_count(), 1);
        assert_eq!(graph.links()[0].from, from);
        assert_eq!(graph.links()[0].to, to);
    }

    #[test]
    fn a_move_returns_to_the_position_before_it() {
        let (mut graph, id) = graph_with_node();
        let before = graph.node(id).expect("node").layout();
        let after = Layout2d::new(200.0, 300.0);
        graph.set_layout(id, after).expect("move");
        let mut history = History::default();
        history.record(Command::Moved(vec![(id, before, after)]));
        assert!(history.undo(&mut graph).expect("undo"));
        assert_eq!(graph.node(id).expect("node").layout(), before);
        assert!(history.redo(&mut graph).expect("redo"));
        assert_eq!(graph.node(id).expect("node").layout(), after);
    }

    #[test]
    fn a_parameter_edit_restores_and_removes_the_value() {
        let (mut graph, id) = graph_with_node();
        graph.set_param(id, "value", Value::Float(1.0)).expect("set");
        let mut history = History::default();
        history.record(Command::Parameter {
            node: id,
            key: "value".to_owned(),
            before: None,
            after: Some(Value::Float(1.0)),
        });
        assert!(history.undo(&mut graph).expect("undo"));
        assert_eq!(graph.param(id, "value"), None);
        assert!(history.redo(&mut graph).expect("redo"));
        assert_eq!(graph.param(id, "value"), Some(&Value::Float(1.0)));
    }

    #[test]
    fn two_edits_to_one_parameter_are_one_undo() {
        let mut history = History::default();
        history.record(Command::Parameter {
            node: NodeId::new(1).expect("id"),
            key: "value".to_owned(),
            before: Some(Value::Float(0.0)),
            after: Some(Value::Float(1.0)),
        });
        history.record(Command::Parameter {
            node: NodeId::new(1).expect("id"),
            key: "value".to_owned(),
            before: Some(Value::Float(1.0)),
            after: Some(Value::Float(2.0)),
        });
        assert_eq!(history.len(), 1);
    }

    #[test]
    fn the_history_is_capped() {
        let mut history = History::new(2);
        for value in 0..5 {
            history.record(Command::Parameter {
                node: NodeId::new(1).expect("id"),
                key: format!("key{value}"),
                before: None,
                after: Some(Value::Int(i64::from(value))),
            });
        }
        assert_eq!(history.len(), 2);
    }

    #[test]
    fn a_new_edit_clears_redo() {
        let (mut graph, id) = graph_with_node();
        let mut history = History::default();
        history.record(Command::Moved(vec![(
            id,
            Layout2d::new(0.0, 0.0),
            Layout2d::new(8.0, 8.0),
        )]));
        graph.set_layout(id, Layout2d::new(8.0, 8.0)).expect("move");
        assert!(history.undo(&mut graph).expect("undo"));
        assert!(history.can_redo());
        history.record(Command::Labelled {
            node: id,
            before: "Add".to_owned(),
            after: "Sum".to_owned(),
        });
        assert!(!history.can_redo());
    }

    #[test]
    fn undoing_an_empty_history_is_not_an_error() {
        let mut graph = Graph::new();
        let mut history = History::default();
        assert!(!history.undo(&mut graph).expect("undo"));
        assert!(!history.redo(&mut graph).expect("redo"));
    }

    #[test]
    fn a_batch_removal_returns_every_node_and_wire_even_when_ids_run_backwards() {
        // The wire runs from a newer node into an older one, so re-inserting the batch in any
        // single pass would look up a pin on a node that is not there yet.
        let mut graph = Graph::new();
        let older = graph
            .add_node("k", "Older", Layout2d::default(), &[PinType::Float], &[])
            .expect("older");
        let middle = graph
            .add_node("k", "Middle", Layout2d::default(), &[], &[])
            .expect("middle");
        let newer = graph
            .add_node("k", "Newer", Layout2d::default(), &[], &[PinType::Float])
            .expect("newer");
        let from = graph.node(newer).expect("newer").outputs()[0].id;
        let to = graph.node(older).expect("older").inputs()[0].id;
        graph.connect(from, to).expect("wire");
        let mut removed = Vec::new();
        for id in [older, middle, newer] {
            removed.push(graph.remove_node(id).expect("remove"));
        }
        assert_eq!(graph.node_count(), 0);
        let mut history = History::default();
        history.record(Command::RemovedMany(removed));
        assert!(history.undo(&mut graph).expect("undo"));
        assert_eq!(graph.node_count(), 3);
        assert_eq!(graph.link_count(), 1);
        assert_eq!(graph.links()[0].from, from);
        assert_eq!(graph.links()[0].to, to);
    }

    #[test]
    fn a_refused_undo_keeps_its_command_on_the_stack() {
        // The node was removed outside the log, so the inverse of "added" cannot run. Losing
        // the command would silently drop the edit; it stays, and the caller is told.
        let (mut graph, id) = graph_with_node();
        let mut history = History::default();
        history.record(Command::Added(graph.node(id).expect("node").clone()));
        graph.remove_node(id).expect("remove");
        let error = history.undo(&mut graph).expect_err("refused");
        assert!(matches!(error, GraphError::UnknownNode(_)));
        assert!(history.can_undo(), "the command is still there to retry");
        assert!(!history.can_redo());
    }

    #[test]
    fn a_connected_wire_undo_disconnects_it() {
        let mut graph = Graph::new();
        let a = graph
            .add_node("a", "A", Layout2d::default(), &[], &[PinType::Float])
            .expect("a");
        let b = graph
            .add_node("b", "B", Layout2d::default(), &[PinType::Float], &[])
            .expect("b");
        let from = PinId::new(a, PinKind::Output, 0);
        let to = PinId::new(b, PinKind::Input, 0);
        let id = graph.connect(from, to).expect("wire");
        let link = *graph.link(id).expect("link");
        let mut history = History::default();
        history.record(Command::Connected(link));
        assert!(history.undo(&mut graph).expect("undo"));
        assert_eq!(graph.link_count(), 0);
        assert!(history.redo(&mut graph).expect("redo"));
        assert_eq!(graph.link_count(), 1);
    }
}
