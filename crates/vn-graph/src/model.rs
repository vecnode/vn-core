//! The graph itself: nodes, typed pins, links and the edits that keep them consistent.
//!
//! The representation is deliberately simple. Nodes and links live in insertion order;
//! [`std::collections::BTreeMap`] indexes them by id, so a lookup is logarithmic and an
//! iteration is deterministic. There is no hash map in the output path and no shared state.
//!
//! Every edit either succeeds with the new id or refuses with a [`GraphError`]. A refused
//! edit leaves the graph untouched: the type check, the budget, the occupied-input check and
//! the cycle check all run before anything is allocated.

use std::collections::{BTreeMap, VecDeque};

use vn_core::text::{elide, one_line};

use crate::error::{GraphError, LimitKind};
use crate::ids::{LinkId, NodeId, PinId, PinKind};
use crate::limits::Limits;
use crate::pin::{Pin, PinType};
use crate::spec::NodeSpec;
use crate::value::{Params, Value};

/// A position on the editor's canvas, in graph space.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Layout2d {
    /// The horizontal coordinate.
    pub x: f32,
    /// The vertical coordinate.
    pub y: f32,
}

impl Layout2d {
    /// A position at `(x, y)`.
    #[must_use]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// Whether both coordinates are finite.
    #[must_use]
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

/// One node: a stable id, a kind key, a label, a position and its two pin lists.
///
/// The fields that affect the topology are private; the accessors return them read-only.
/// Label, position and collapse state have setters on [`Graph`] so a change bumps the payload
/// revision the editor watches.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    id: NodeId,
    kind: String,
    label: String,
    layout: Layout2d,
    collapsed: bool,
    inputs: Vec<Pin>,
    outputs: Vec<Pin>,
    params: Params,
}

impl Node {
    /// The node's stable id.
    #[must_use]
    pub const fn id(&self) -> NodeId {
        self.id
    }

    /// The stable kind key, such as `math.add`.
    #[must_use]
    pub fn kind(&self) -> &str {
        &self.kind
    }

    /// The label a canvas draws.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The position in graph space.
    #[must_use]
    pub const fn layout(&self) -> Layout2d {
        self.layout
    }

    /// Whether the node is collapsed on the canvas.
    #[must_use]
    pub const fn collapsed(&self) -> bool {
        self.collapsed
    }

    /// The input pins, in port order.
    #[must_use]
    pub fn inputs(&self) -> &[Pin] {
        &self.inputs
    }

    /// The output pins, in port order.
    #[must_use]
    pub fn outputs(&self) -> &[Pin] {
        &self.outputs
    }

    /// The node's parameters.
    #[must_use]
    pub fn params(&self) -> &Params {
        &self.params
    }

    /// The value of one parameter.
    #[must_use]
    pub fn param(&self, key: &str) -> Option<&Value> {
        self.params.get(key)
    }

    /// The number of pins on both sides.
    #[must_use]
    pub fn pin_count(&self) -> usize {
        self.inputs.len() + self.outputs.len()
    }

    /// Assemble a node from parts that were already validated.
    ///
    /// The only two callers are a load and an undo: both hold a node whose ids, pin list and
    /// limits were checked before the node was taken apart. Every pin must carry the address
    /// `PinId::new(id, side, port)` for its position, which both callers preserve.
    // A load is the only caller, and the load is the `file` feature: without it there is no
    // document to assemble a node from, so the function is genuinely unused rather than dead.
    #[cfg_attr(not(feature = "file"), allow(dead_code))]
    pub(crate) fn from_parts(
        id: NodeId,
        kind: String,
        label: String,
        layout: Layout2d,
        collapsed: bool,
        inputs: Vec<Pin>,
        outputs: Vec<Pin>,
        params: Params,
    ) -> Self {
        Self {
            id,
            kind,
            label,
            layout,
            collapsed,
            inputs,
            outputs,
            params,
        }
    }
}

/// One wire, from an output pin to an input pin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    /// The link's stable id.
    pub id: LinkId,
    /// The output pin the value comes from.
    pub from: PinId,
    /// The input pin the value goes to.
    pub to: PinId,
}

/// What [`Graph::remove_node`] took out, so a caller can restore it.
#[derive(Clone, Debug, PartialEq)]
pub struct RemovedNode {
    /// The removed node, with its pins intact.
    pub node: Node,
    /// Every link that touched the node, in insertion order.
    pub links: Vec<Link>,
}

/// The graph: nodes, links and the indexes that keep a lookup and an edit cheap.
#[derive(Clone, Debug, PartialEq)]
pub struct Graph {
    nodes: Vec<Node>,
    by_id: BTreeMap<NodeId, usize>,
    links: Vec<Link>,
    by_link: BTreeMap<LinkId, usize>,
    link_at_input: BTreeMap<PinId, LinkId>,
    next_node: u32,
    next_link: u32,
    topology_revision: u64,
    payload_revision: u64,
    limits: Limits,
}

impl Default for Graph {
    fn default() -> Self {
        Self::new()
    }
}

impl Graph {
    /// An empty graph with the suite's [`Limits::default`].
    #[must_use]
    pub fn new() -> Self {
        Self::with_limits(Limits::default())
    }

    /// An empty graph with explicit limits.
    #[must_use]
    pub fn with_limits(limits: Limits) -> Self {
        Self {
            nodes: Vec::new(),
            by_id: BTreeMap::new(),
            links: Vec::new(),
            by_link: BTreeMap::new(),
            link_at_input: BTreeMap::new(),
            next_node: 1,
            next_link: 1,
            topology_revision: 0,
            payload_revision: 0,
            limits,
        }
    }

    /// The limits this graph enforces.
    #[must_use]
    pub const fn limits(&self) -> Limits {
        self.limits
    }

    /// The number of nodes.
    #[must_use]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// The number of links.
    #[must_use]
    pub fn link_count(&self) -> usize {
        self.links.len()
    }

    /// Whether the graph has no nodes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// A counter bumped by a node or link add/remove and by connect/disconnect.
    ///
    /// The editor rebuilds its topological plan when this changes, not when a label changes.
    #[must_use]
    pub const fn topology_revision(&self) -> u64 {
        self.topology_revision
    }

    /// A counter bumped by a label, position, collapse or pin-label change.
    #[must_use]
    pub const fn payload_revision(&self) -> u64 {
        self.payload_revision
    }

    /// The nodes, in insertion order.
    #[must_use]
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// The node with this id.
    #[must_use]
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.by_id.get(&id).and_then(|&index| self.nodes.get(index))
    }

    /// The links, in insertion order.
    #[must_use]
    pub fn links(&self) -> &[Link] {
        &self.links
    }

    /// The link with this id.
    #[must_use]
    pub fn link(&self, id: LinkId) -> Option<&Link> {
        self.by_link.get(&id).and_then(|&index| self.links.get(index))
    }

    /// The pin with this address.
    #[must_use]
    pub fn pin(&self, id: PinId) -> Option<&Pin> {
        let node = self.node(id.node())?;
        match id.kind() {
            PinKind::Input => node.inputs.get(id.port() as usize),
            PinKind::Output => node.outputs.get(id.port() as usize),
        }
    }

    /// The output pin that feeds `input`, if it is linked.
    #[must_use]
    pub fn input_source(&self, input: PinId) -> Option<PinId> {
        let link = *self.link_at_input.get(&input)?;
        self.link(link).map(|link| link.from)
    }

    /// The link that feeds `input`, if it is linked.
    ///
    /// The canvas needs the link itself, not only its source, to lift a wire off an input and
    /// let it be re-aimed: the old link has to be disconnected before the new one is made.
    #[must_use]
    pub fn link_to_input(&self, input: PinId) -> Option<LinkId> {
        self.link_at_input.get(&input).copied()
    }

    /// Add a node and return its id.
    ///
    /// `kind` is a stable key such as `math.add`; `label` is what a canvas draws. The pin
    /// lists determine both the port count and the types. A kind that is empty, a layout that
    /// is not finite, a budget that is already full and a pin list longer than the budget are
    /// each a typed refusal, and nothing is allocated.
    ///
    /// # Errors
    ///
    /// [`GraphError::EmptyKind`], [`GraphError::InvalidLayout`], [`GraphError::Limit`] or
    /// [`GraphError::IdExhausted`].
    pub fn add_node(
        &mut self,
        kind: &str,
        label: &str,
        layout: Layout2d,
        inputs: &[PinType],
        outputs: &[PinType],
    ) -> Result<NodeId, GraphError> {
        let inputs = inputs
            .iter()
            .enumerate()
            .map(|(port, ty)| (format!("in{port}"), *ty, None))
            .collect();
        let outputs = outputs
            .iter()
            .enumerate()
            .map(|(port, ty)| (format!("out{port}"), *ty, None))
            .collect();
        self.insert_node(kind, label, layout, inputs, outputs, Params::default())
    }

    /// Add a node from a borrowed [`NodeSpec`].
    ///
    /// The spec supplies the pin labels, the pin types, the unconnected-input defaults and
    /// the initial parameters. The registry stays in the application; the graph only stores
    /// what the spec described. Unknown kinds are the application's business, so this method
    /// does not consult a registry.
    ///
    /// # Errors
    ///
    /// The same refusals as [`Graph::add_node`].
    pub fn add_spec(&mut self, spec: &NodeSpec, layout: Layout2d) -> Result<NodeId, GraphError> {
        let inputs = spec
            .inputs
            .iter()
            .map(|pin| {
                (
                    pin.label.to_owned(),
                    pin.ty,
                    pin.default.map(|default| default.to_value()),
                )
            })
            .collect();
        let outputs = spec
            .outputs
            .iter()
            .map(|pin| {
                (
                    pin.label.to_owned(),
                    pin.ty,
                    pin.default.map(|default| default.to_value()),
                )
            })
            .collect();
        let mut params = Params::default();
        for param in spec.params {
            params.set(param.key, param.default.to_value());
        }
        self.insert_node(spec.kind, spec.label, layout, inputs, outputs, params)
    }

    fn insert_node(
        &mut self,
        kind: &str,
        label: &str,
        layout: Layout2d,
        inputs: Vec<(String, PinType, Option<Value>)>,
        outputs: Vec<(String, PinType, Option<Value>)>,
        params: Params,
    ) -> Result<NodeId, GraphError> {
        if kind.trim().is_empty() {
            return Err(GraphError::EmptyKind);
        }
        if !layout.is_finite() {
            return Err(GraphError::InvalidLayout);
        }
        if inputs.len() > self.limits.pins_per_node || outputs.len() > self.limits.pins_per_node {
            return Err(GraphError::Limit {
                what: LimitKind::Pins,
                max: self.limits.pins_per_node,
            });
        }
        if inputs.len() > usize::from(u16::MAX) || outputs.len() > usize::from(u16::MAX) {
            return Err(GraphError::Limit {
                what: LimitKind::Pins,
                max: usize::from(u16::MAX),
            });
        }
        if self.nodes.len() >= self.limits.nodes {
            return Err(GraphError::Limit {
                what: LimitKind::Nodes,
                max: self.limits.nodes,
            });
        }
        let kind = sanitise(kind, self.limits.kind_chars);
        if kind.trim().is_empty() {
            return Err(GraphError::EmptyKind);
        }
        let label = sanitise(label, self.limits.label_chars);
        let id = self.alloc_node()?;
        let mut in_pins = Vec::with_capacity(inputs.len());
        for (port, (label, ty, default)) in inputs.into_iter().enumerate() {
            in_pins.push(Pin::new(
                PinId::new(id, PinKind::Input, port as u16),
                sanitise(&label, self.limits.label_chars),
                ty,
                default,
            ));
        }
        let mut out_pins = Vec::with_capacity(outputs.len());
        for (port, (label, ty, default)) in outputs.into_iter().enumerate() {
            out_pins.push(Pin::new(
                PinId::new(id, PinKind::Output, port as u16),
                sanitise(&label, self.limits.label_chars),
                ty,
                default,
            ));
        }
        let index = self.nodes.len();
        self.nodes.push(Node {
            id,
            kind,
            label,
            layout,
            collapsed: false,
            inputs: in_pins,
            outputs: out_pins,
            params,
        });
        self.by_id.insert(id, index);
        self.bump_topology();
        Ok(id)
    }

    /// Connect an output pin to a free input pin.
    ///
    /// One input accepts one wire; an output may fan out to any number of inputs. The type
    /// must fit [`PinType::accepts`], and the wire must not close a cycle.
    ///
    /// # Errors
    ///
    /// Any [`GraphError`] that names an unknown pin, the wrong side, a type mismatch, an
    /// occupied input, a duplicate, a cycle, a budget or an exhausted id.
    pub fn connect(&mut self, from: PinId, to: PinId) -> Result<LinkId, GraphError> {
        self.push_link(None, from, to)
    }

    /// Insert a link that already has an id, as a load or an undo does.
    ///
    /// The rules [`Graph::connect`] applies are checked, and the id must be free. The link
    /// allocator is advanced past `link.id`, so a later [`Graph::connect`] never takes it.
    ///
    /// # Errors
    ///
    /// [`GraphError::LinkIdTaken`] when the id is already in the graph, plus every refusal
    /// [`Graph::connect`] can return.
    pub fn insert_link(&mut self, link: Link) -> Result<(), GraphError> {
        self.push_link(Some(link.id), link.from, link.to)?;
        Ok(())
    }

    /// Insert a node with its id preserved, and the links that came out with it.
    ///
    /// This is the door an undo needs: [`Graph::remove_node`] hands back the node and its
    /// links, and this puts them back with the same ids, so a redo is exact rather than
    /// "an equivalent graph". The insert is atomic — a refused link takes the node and the
    /// links already made with it out again — and it does not copy the graph to get there,
    /// so a document of four thousand nodes is loaded in one pass rather than four thousand.
    ///
    /// # Errors
    ///
    /// [`GraphError::IdTaken`] when the node's id is already in the graph,
    /// [`GraphError::Limit`] or [`GraphError::InvalidLayout`], or any [`GraphError`] a link
    /// insertion returns.
    pub fn insert_existing(&mut self, node: Node, links: &[Link]) -> Result<(), GraphError> {
        if self.by_id.contains_key(&node.id) {
            return Err(GraphError::IdTaken(node.id));
        }
        if self.nodes.len() >= self.limits.nodes {
            return Err(GraphError::Limit {
                what: LimitKind::Nodes,
                max: self.limits.nodes,
            });
        }
        if !node.layout.is_finite() {
            return Err(GraphError::InvalidLayout);
        }
        // A port index is a `u16`, so a caller that raised `pins_per_node` past 65 535 would
        // otherwise have its 65 536th pin truncate onto port 0.
        if node.inputs.len() > self.limits.pins_per_node
            || node.outputs.len() > self.limits.pins_per_node
            || node.inputs.len() > usize::from(u16::MAX)
            || node.outputs.len() > usize::from(u16::MAX)
        {
            return Err(GraphError::Limit {
                what: LimitKind::Pins,
                max: self.limits.pins_per_node.min(usize::from(u16::MAX)),
            });
        }
        let id = node.id;
        self.push_node(node);
        for link in links {
            if let Err(error) = self.push_link(Some(link.id), link.from, link.to) {
                self.rollback_node(id);
                return Err(error);
            }
        }
        Ok(())
    }

    /// Undo a node insert that has already happened, and every link that came with it.
    fn rollback_node(&mut self, id: NodeId) {
        self.links
            .retain(|link| link.from.node() != id && link.to.node() != id);
        self.rebuild_indexes();
        self.nodes.pop();
        self.by_id.remove(&id);
        self.bump_topology();
    }

    fn push_node(&mut self, node: Node) {
        self.next_node = self.next_node.max(node.id.get().saturating_add(1));
        let index = self.nodes.len();
        self.by_id.insert(node.id, index);
        self.nodes.push(node);
        self.bump_topology();
    }

    fn push_link(&mut self, id: Option<LinkId>, from: PinId, to: PinId) -> Result<LinkId, GraphError> {
        self.push_link_with(id, from, to, true)
    }

    /// Insert a link without the per-wire cycle search.
    ///
    /// A document is checked as a whole, once, after every wire is in: searching for a path
    /// from the target back to the source on every one of sixteen thousand wires is a load
    /// that takes seconds. The caller owes the graph a cycle check; [`crate::Plan::build`]
    /// is the one `file` uses.
    // The only caller is the loader, and the loader is the `file` feature: without it there is
    // no document to load, so the function is genuinely unused rather than dead.
    #[cfg_attr(not(feature = "file"), allow(dead_code))]
    pub(crate) fn push_link_unchecked(
        &mut self,
        id: LinkId,
        from: PinId,
        to: PinId,
    ) -> Result<(), GraphError> {
        self.push_link_with(Some(id), from, to, false).map(|_| ())
    }

    fn push_link_with(
        &mut self,
        id: Option<LinkId>,
        from: PinId,
        to: PinId,
        check_cycle: bool,
    ) -> Result<LinkId, GraphError> {
        if from == to {
            return Err(GraphError::SelfLoop);
        }
        if self.links.len() >= self.limits.links {
            return Err(GraphError::Limit {
                what: LimitKind::Links,
                max: self.limits.links,
            });
        }
        let from_pin = self.pin(from).ok_or(GraphError::UnknownPin(from))?;
        let to_pin = self.pin(to).ok_or(GraphError::UnknownPin(to))?;
        if from.kind() != PinKind::Output || !from_pin.is_output() {
            return Err(GraphError::NotOutput(from));
        }
        if to.kind() != PinKind::Input || !to_pin.is_input() {
            return Err(GraphError::NotInput(to));
        }
        if !to_pin.ty.accepts(from_pin.ty) {
            return Err(GraphError::TypeMismatch {
                from: from_pin.ty,
                to: to_pin.ty,
            });
        }
        if let Some(existing) = self.link_at_input.get(&to).copied() {
            if self.link(existing).is_some_and(|link| link.from == from) {
                return Err(GraphError::DuplicateLink { from, to });
            }
            return Err(GraphError::InputOccupied(to));
        }
        if check_cycle {
            if from.node() == to.node() {
                return Err(GraphError::Cycle {
                    nodes: vec![from.node(), to.node()],
                });
            }
            if let Some(mut path) = self.path_between(to.node(), from.node()) {
                path.insert(0, from.node());
                return Err(GraphError::Cycle { nodes: path });
            }
        }
        let id = match id {
            Some(id) => {
                if self.by_link.contains_key(&id) {
                    return Err(GraphError::LinkIdTaken(id));
                }
                id
            }
            None => self.alloc_link()?,
        };
        self.next_link = self.next_link.max(id.get().saturating_add(1));
        self.links.push(Link { id, from, to });
        self.by_link.insert(id, self.links.len() - 1);
        self.link_at_input.insert(to, id);
        self.bump_topology();
        Ok(id)
    }

    /// Remove a link and return it.
    ///
    /// # Errors
    ///
    /// [`GraphError::UnknownLink`] when the id is not in the graph.
    pub fn disconnect_link(&mut self, id: LinkId) -> Result<Link, GraphError> {
        let index = *self.by_link.get(&id).ok_or(GraphError::UnknownLink(id))?;
        let link = self.links.remove(index);
        self.link_at_input.remove(&link.to);
        self.rebuild_indexes();
        self.bump_topology();
        Ok(link)
    }

    /// Remove a node and every link that touched it.
    ///
    /// The removed node and links are returned in insertion order, so a caller can restore
    /// them with its own undo record. The remaining nodes keep their ids and order.
    ///
    /// # Errors
    ///
    /// [`GraphError::UnknownNode`] when the id is not in the graph.
    pub fn remove_node(&mut self, id: NodeId) -> Result<RemovedNode, GraphError> {
        let index = *self.by_id.get(&id).ok_or(GraphError::UnknownNode(id))?;
        let node = self.nodes.remove(index);
        let mut links = Vec::new();
        self.links.retain(|link| {
            if link.from.node() == id || link.to.node() == id {
                links.push(*link);
                false
            } else {
                true
            }
        });
        self.rebuild_indexes();
        self.bump_topology();
        Ok(RemovedNode { node, links })
    }

    /// Replace a node's label, cut to the label cap.
    ///
    /// # Errors
    ///
    /// [`GraphError::UnknownNode`] when the id is not in the graph.
    pub fn set_label(&mut self, id: NodeId, label: &str) -> Result<(), GraphError> {
        let cap = self.limits.label_chars;
        let label = sanitise(label, cap);
        let node = self.node_mut(id).ok_or(GraphError::UnknownNode(id))?;
        node.label = label;
        self.bump_payload();
        Ok(())
    }

    /// Replace a node's position.
    ///
    /// # Errors
    ///
    /// [`GraphError::InvalidLayout`] when the position is not finite, or
    /// [`GraphError::UnknownNode`] when the id is not in the graph.
    pub fn set_layout(&mut self, id: NodeId, layout: Layout2d) -> Result<(), GraphError> {
        if !layout.is_finite() {
            return Err(GraphError::InvalidLayout);
        }
        let node = self.node_mut(id).ok_or(GraphError::UnknownNode(id))?;
        node.layout = layout;
        self.bump_payload();
        Ok(())
    }

    /// Collapse or expand a node on the canvas.
    ///
    /// # Errors
    ///
    /// [`GraphError::UnknownNode`] when the id is not in the graph.
    pub fn set_collapsed(&mut self, id: NodeId, collapsed: bool) -> Result<(), GraphError> {
        let node = self.node_mut(id).ok_or(GraphError::UnknownNode(id))?;
        node.collapsed = collapsed;
        self.bump_payload();
        Ok(())
    }

    /// Replace one pin's label, cut to the label cap.
    ///
    /// # Errors
    ///
    /// [`GraphError::UnknownPin`] when the pin is not in the graph.
    pub fn set_pin_label(&mut self, pin: PinId, label: &str) -> Result<(), GraphError> {
        let cap = self.limits.label_chars;
        let label = sanitise(label, cap);
        let node = self.node_mut(pin.node()).ok_or(GraphError::UnknownPin(pin))?;
        let pins = match pin.kind() {
            PinKind::Input => &mut node.inputs,
            PinKind::Output => &mut node.outputs,
        };
        let slot = pins
            .get_mut(pin.port() as usize)
            .ok_or(GraphError::UnknownPin(pin))?;
        slot.label = label;
        self.bump_payload();
        Ok(())
    }

    /// One parameter of a node.
    #[must_use]
    pub fn param(&self, id: NodeId, key: &str) -> Option<&Value> {
        self.node(id)?.param(key)
    }

    /// Set a parameter, replacing or inserting it, and bump the payload revision.
    ///
    /// Text is cut to [`Limits::text_chars`]; every other value is stored as it is.
    ///
    /// # Errors
    ///
    /// [`GraphError::UnknownNode`] when the id is not in the graph.
    pub fn set_param(&mut self, id: NodeId, key: &str, value: Value) -> Result<(), GraphError> {
        let cap = self.limits.text_chars;
        let value = match value {
            Value::Text(text) => Value::Text(std::sync::Arc::from(elide(&text, cap).as_ref())),
            other => other,
        };
        let node = self.node_mut(id).ok_or(GraphError::UnknownNode(id))?;
        node.params.set(key, value);
        self.bump_payload();
        Ok(())
    }

    /// Remove one parameter, returning the value it held.
    ///
    /// A parameter that is not there is `Ok(None)`, so undoing a removal and undoing a set
    /// are the same call. Removing something bumps the payload revision, like any edit.
    ///
    /// # Errors
    ///
    /// [`GraphError::UnknownNode`] when the id is not in the graph.
    pub fn remove_param(&mut self, id: NodeId, key: &str) -> Result<Option<Value>, GraphError> {
        let node = self.node_mut(id).ok_or(GraphError::UnknownNode(id))?;
        let removed = node.params.remove(key);
        if removed.is_some() {
            self.bump_payload();
        }
        Ok(removed)
    }

    fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.by_id
            .get(&id)
            .copied()
            .and_then(|index| self.nodes.get_mut(index))
    }

    fn alloc_node(&mut self) -> Result<NodeId, GraphError> {
        let raw = self.next_node;
        let next = raw.checked_add(1).ok_or(GraphError::IdExhausted)?;
        let id = NodeId::new(raw).ok_or(GraphError::IdExhausted)?;
        self.next_node = next;
        Ok(id)
    }

    fn alloc_link(&mut self) -> Result<LinkId, GraphError> {
        let raw = self.next_link;
        let next = raw.checked_add(1).ok_or(GraphError::IdExhausted)?;
        let id = LinkId::new(raw).ok_or(GraphError::IdExhausted)?;
        self.next_link = next;
        Ok(id)
    }

    /// The path from `start` to `goal` following output-to-input links, if one exists.
    fn path_between(&self, start: NodeId, goal: NodeId) -> Option<Vec<NodeId>> {
        if start == goal {
            return Some(vec![start]);
        }
        let mut adjacency: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
        for link in &self.links {
            adjacency
                .entry(link.from.node())
                .or_default()
                .push(link.to.node());
        }
        let mut queue = VecDeque::new();
        queue.push_back(start);
        let mut parent: BTreeMap<NodeId, Option<NodeId>> = BTreeMap::new();
        parent.insert(start, None);
        while let Some(node) = queue.pop_front() {
            if node == goal {
                break;
            }
            if let Some(next) = adjacency.get(&node) {
                for &next in next {
                    if let std::collections::btree_map::Entry::Vacant(entry) = parent.entry(next) {
                        entry.insert(Some(node));
                        queue.push_back(next);
                    }
                }
            }
        }
        if !parent.contains_key(&goal) {
            return None;
        }
        let mut path = Vec::new();
        let mut current = goal;
        loop {
            path.push(current);
            let parent = parent.get(&current)?;
            match parent {
                Some(parent) => current = *parent,
                None => break,
            }
        }
        path.reverse();
        Some(path)
    }

    fn rebuild_indexes(&mut self) {
        self.by_id.clear();
        for (index, node) in self.nodes.iter().enumerate() {
            self.by_id.insert(node.id, index);
        }
        self.by_link.clear();
        self.link_at_input.clear();
        for (index, link) in self.links.iter().enumerate() {
            self.by_link.insert(link.id, index);
            self.link_at_input.insert(link.to, link.id);
        }
    }

    fn bump_topology(&mut self) {
        self.topology_revision = self.topology_revision.saturating_add(1);
    }

    fn bump_payload(&mut self) {
        self.payload_revision = self.payload_revision.saturating_add(1);
    }
}

fn sanitise(text: &str, cap: usize) -> String {
    let line = one_line(text);
    elide(line.as_ref(), cap).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits() -> Limits {
        Limits {
            nodes: 64,
            links: 64,
            pins_per_node: 8,
            label_chars: 64,
            kind_chars: 32,
            text_chars: 64,
        }
    }

    fn graph() -> Graph {
        Graph::with_limits(limits())
    }

    fn add(graph: &mut Graph, kind: &str, inputs: &[PinType], outputs: &[PinType]) -> NodeId {
        graph
            .add_node(kind, kind, Layout2d::default(), inputs, outputs)
            .expect("a node")
    }

    fn output(graph: &Graph, node: NodeId, port: usize) -> PinId {
        graph.node(node).expect("node").outputs()[port].id
    }

    fn input(graph: &Graph, node: NodeId, port: usize) -> PinId {
        graph.node(node).expect("node").inputs()[port].id
    }

    #[test]
    fn a_node_keeps_its_pins_and_id() {
        let mut graph = graph();
        let id = add(
            &mut graph,
            "math.add",
            &[PinType::Float, PinType::Float],
            &[PinType::Float],
        );
        let node = graph.node(id).expect("the node");
        assert_eq!(node.kind(), "math.add");
        assert_eq!(node.inputs().len(), 2);
        assert_eq!(node.outputs().len(), 1);
        assert_eq!(node.inputs()[1].label, "in1");
        assert_eq!(node.outputs()[0].id.kind(), PinKind::Output);
        assert_eq!(graph.node_count(), 1);
    }

    #[test]
    fn a_connection_is_readable_from_the_input() {
        let mut graph = graph();
        let a = add(&mut graph, "value.number", &[], &[PinType::Float]);
        let b = add(&mut graph, "math.negate", &[PinType::Float], &[PinType::Float]);
        let from = output(&graph, a, 0);
        let to = input(&graph, b, 0);
        let link = graph.connect(from, to).expect("a link");
        assert_eq!(graph.input_source(to), Some(from));
        assert_eq!(graph.link(link).map(|link| link.from), Some(from));
        assert_eq!(graph.link_count(), 1);
    }

    #[test]
    fn a_float_output_fits_an_int_input_only_through_a_number() {
        let mut graph = graph();
        let a = add(&mut graph, "value.float", &[], &[PinType::Float]);
        let b = add(&mut graph, "math.int", &[PinType::Int], &[]);
        let error = graph.connect(output(&graph, a, 0), input(&graph, b, 0));
        assert!(matches!(
            error,
            Err(GraphError::TypeMismatch {
                from: PinType::Float,
                to: PinType::Int
            })
        ));
    }

    #[test]
    fn an_int_output_widens_into_a_float_input() {
        let mut graph = graph();
        let a = add(&mut graph, "value.int", &[], &[PinType::Int]);
        let b = add(&mut graph, "math.float", &[PinType::Float], &[]);
        graph
            .connect(output(&graph, a, 0), input(&graph, b, 0))
            .expect("an int fits a float");
    }

    #[test]
    fn a_second_wire_to_one_input_is_refused() {
        let mut graph = graph();
        let a = add(&mut graph, "a", &[], &[PinType::Float]);
        let b = add(&mut graph, "b", &[], &[PinType::Float]);
        let sink = add(&mut graph, "sink", &[PinType::Float], &[]);
        let input = input(&graph, sink, 0);
        graph.connect(output(&graph, a, 0), input).expect("first wire");
        let error = graph.connect(output(&graph, b, 0), input);
        assert!(matches!(error, Err(GraphError::InputOccupied(_))));
    }

    #[test]
    fn a_duplicate_wire_is_named_as_one() {
        let mut graph = graph();
        let a = add(&mut graph, "a", &[], &[PinType::Float]);
        let sink = add(&mut graph, "sink", &[PinType::Float], &[]);
        let from = output(&graph, a, 0);
        let to = input(&graph, sink, 0);
        graph.connect(from, to).expect("a wire");
        let error = graph.connect(from, to);
        assert!(matches!(
            error,
            Err(GraphError::InputOccupied(_) | GraphError::DuplicateLink { .. })
        ));
    }

    #[test]
    fn a_cycle_is_refused_with_its_nodes() {
        let mut graph = graph();
        let a = add(&mut graph, "a", &[PinType::Float], &[PinType::Float]);
        let b = add(&mut graph, "b", &[PinType::Float], &[PinType::Float]);
        graph
            .connect(output(&graph, a, 0), input(&graph, b, 0))
            .expect("a to b");
        let error = graph.connect(output(&graph, b, 0), input(&graph, a, 0));
        match error {
            Err(GraphError::Cycle { nodes }) => {
                assert_eq!(nodes.first(), Some(&b));
                assert_eq!(nodes.last(), Some(&b));
                assert!(nodes.contains(&a));
            }
            other => panic!("expected a cycle, got {other:?}"),
        }
    }

    #[test]
    fn a_node_cannot_link_to_itself() {
        let mut graph = graph();
        let a = add(&mut graph, "a", &[PinType::Float], &[PinType::Float]);
        let error = graph.connect(output(&graph, a, 0), input(&graph, a, 0));
        assert!(matches!(error, Err(GraphError::Cycle { .. })));
    }

    #[test]
    fn removing_a_node_removes_its_links() {
        let mut graph = graph();
        let a = add(&mut graph, "a", &[], &[PinType::Float]);
        let b = add(&mut graph, "b", &[PinType::Float], &[]);
        let link = graph
            .connect(output(&graph, a, 0), input(&graph, b, 0))
            .expect("a wire");
        let removed = graph.remove_node(a).expect("remove a");
        assert_eq!(removed.node.id(), a);
        assert_eq!(removed.links.len(), 1);
        assert_eq!(removed.links[0].id, link);
        assert_eq!(graph.link_count(), 0);
        assert!(graph.node(a).is_none());
    }

    #[test]
    fn disconnecting_an_input_makes_it_free_again() {
        let mut graph = graph();
        let a = add(&mut graph, "a", &[], &[PinType::Float]);
        let b = add(&mut graph, "b", &[], &[PinType::Float]);
        let sink = add(&mut graph, "sink", &[PinType::Float], &[]);
        let input = input(&graph, sink, 0);
        let first = graph.connect(output(&graph, a, 0), input).expect("first");
        graph.disconnect_link(first).expect("disconnect");
        graph.connect(output(&graph, b, 0), input).expect("second");
        assert_eq!(graph.input_source(input), Some(output(&graph, b, 0)));
    }

    #[test]
    fn a_budget_is_a_refusal_not_a_panic() {
        let mut graph = Graph::with_limits(Limits {
            nodes: 1,
            links: 1,
            pins_per_node: 1,
            label_chars: 8,
            kind_chars: 8,
            text_chars: 8,
        });
        add(&mut graph, "a", &[], &[PinType::Float]);
        let error = graph.add_node("b", "b", Layout2d::default(), &[], &[]);
        assert!(matches!(
            error,
            Err(GraphError::Limit {
                what: LimitKind::Nodes,
                max: 1
            })
        ));
    }

    #[test]
    fn a_pin_list_beyond_the_budget_is_refused() {
        let mut graph = Graph::with_limits(limits());
        let error = graph.add_node("wide", "wide", Layout2d::default(), &[PinType::Float; 9], &[]);
        assert!(matches!(
            error,
            Err(GraphError::Limit {
                what: LimitKind::Pins,
                ..
            })
        ));
    }

    #[test]
    fn a_link_budget_is_refused() {
        let mut graph = Graph::with_limits(Limits {
            nodes: 8,
            links: 0,
            pins_per_node: 4,
            label_chars: 8,
            kind_chars: 8,
            text_chars: 8,
        });
        let a = add(&mut graph, "a", &[], &[PinType::Float]);
        let b = add(&mut graph, "b", &[PinType::Float], &[]);
        let error = graph.connect(output(&graph, a, 0), input(&graph, b, 0));
        assert!(matches!(
            error,
            Err(GraphError::Limit {
                what: LimitKind::Links,
                max: 0
            })
        ));
    }

    #[test]
    fn a_non_finite_layout_is_refused() {
        let mut graph = graph();
        let error = graph.add_node("a", "a", Layout2d::new(f32::NAN, 0.0), &[], &[]);
        assert_eq!(error, Err(GraphError::InvalidLayout));
        let id = add(&mut graph, "b", &[], &[]);
        assert_eq!(
            graph.set_layout(id, Layout2d::new(0.0, f32::INFINITY)),
            Err(GraphError::InvalidLayout)
        );
    }

    #[test]
    fn an_empty_kind_is_refused() {
        let mut graph = graph();
        assert_eq!(
            graph.add_node("  ", "a", Layout2d::default(), &[], &[]),
            Err(GraphError::EmptyKind)
        );
    }

    #[test]
    fn a_label_is_one_line_and_cut_to_the_cap() {
        let mut graph = Graph::with_limits(Limits {
            label_chars: 5,
            kind_chars: 8,
            ..limits()
        });
        let id = graph
            .add_node("a", "one\ntwo", Layout2d::default(), &[], &[])
            .expect("a node");
        assert_eq!(graph.node(id).expect("node").label(), "one …");
    }

    #[test]
    fn a_label_and_a_layout_bump_the_payload_not_the_topology() {
        let mut graph = graph();
        let id = add(&mut graph, "a", &[], &[]);
        let topology = graph.topology_revision();
        let payload = graph.payload_revision();
        graph.set_label(id, "renamed").expect("label");
        graph.set_layout(id, Layout2d::new(10.0, 20.0)).expect("layout");
        graph.set_collapsed(id, true).expect("collapse");
        assert_eq!(graph.topology_revision(), topology);
        assert_eq!(graph.payload_revision(), payload + 3);
    }

    #[test]
    fn an_edit_bumps_the_topology() {
        let mut graph = graph();
        let a = add(&mut graph, "a", &[], &[PinType::Float]);
        let b = add(&mut graph, "b", &[PinType::Float], &[]);
        let before = graph.topology_revision();
        let link = graph
            .connect(output(&graph, a, 0), input(&graph, b, 0))
            .expect("wire");
        assert_eq!(graph.topology_revision(), before + 1);
        graph.disconnect_link(link).expect("disconnect");
        assert_eq!(graph.topology_revision(), before + 2);
    }

    #[test]
    fn a_pin_label_is_cut_and_payload_bumped() {
        let mut graph = Graph::with_limits(Limits {
            label_chars: 3,
            kind_chars: 8,
            ..limits()
        });
        let id = add(&mut graph, "a", &[], &[PinType::Float]);
        let pin = output(&graph, id, 0);
        let payload = graph.payload_revision();
        graph.set_pin_label(pin, "value").expect("pin label");
        assert_eq!(graph.pin(pin).expect("pin").label, "va…");
        assert_eq!(graph.payload_revision(), payload + 1);
    }

    #[test]
    fn an_unknown_pin_is_an_error() {
        let mut graph = graph();
        let a = add(&mut graph, "a", &[], &[]);
        let node = NodeId::new(a.get()).expect("id");
        let pin = PinId::new(node, PinKind::Output, 9);
        assert_eq!(graph.connect(pin, pin), Err(GraphError::SelfLoop));
        assert_eq!(graph.pin(pin), None);
    }

    #[test]
    fn nodes_keep_insertion_order() {
        let mut graph = graph();
        let a = add(&mut graph, "a", &[], &[]);
        let b = add(&mut graph, "b", &[], &[]);
        let c = add(&mut graph, "c", &[], &[]);
        assert_eq!(
            graph.nodes().iter().map(Node::id).collect::<Vec<_>>(),
            vec![a, b, c]
        );
    }
}
