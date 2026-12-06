//! The graph as a document: a versioned DTO, and the checks a load makes.
//!
//! [`Graph`] does not derive `Serialize`, on purpose. Its fields are indexes — a node's
//! position in a vector, a link's id in a map — and every one of them has to be rebuilt
//! after a load. A derived `Serialize` would let a field be skipped or renamed without the
//! graph noticing, and the result is a document that looks loaded and cannot find a node.
//!
//! So the wire format is a separate shape:
//!
//! ```json
//! {
//!   "schema": 1,
//!   "nodes": [
//!     { "id": 1, "kind": "math.add", "label": "Add", "x": 40.0, "y": 80.0,
//!       "collapsed": false,
//!       "params": [],
//!       "inputs":  [{ "label": "a", "ty": "float" }, { "label": "b", "ty": "float" }],
//!       "outputs": [{ "label": "value", "ty": "float" }] }
//!   ],
//!   "links": [{ "id": 1, "from": { "node": 1, "kind": "output", "port": 0 },
//!                       "to":   { "node": 2, "kind": "input",  "port": 0 } }]
//! }
//! ```
//!
//! The JSON above is the contract, not an accident of a derive: every field is named here,
//! a parameter is a `key`/`value` pair rather than a map so two saves of one graph are the
//! same bytes, and a value is a tagged scalar whose list form nests.
//!
//! # What a load refuses
//!
//! [`GraphFile::into_graph`] builds a graph only from a document that passes every check
//! [`Graph`] makes, and it refuses before it allocates the graph: an unknown schema, a zero
//! or duplicate id, a node over [`Limits`], a kind or label over its character cap, a
//! position that is not finite, a link into a pin that does not exist, a wire of the wrong
//! type, a second wire into one input, and a cycle. Each refusal is a [`FileError`] whose
//! sentence names the node or the link, because the file a person edited by hand is the
//! case this module exists for.
//!
//! The parse itself is the serialiser's job, and the file's size is the application's cap:
//! [`crate::Limits`] bounds what the graph holds, not how many bytes a JSON parser reads.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use serde::de::{self, Unexpected, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use vn_core::text::one_line;

use crate::error::GraphError;
use crate::eval::Plan;
use crate::ids::{LinkId, NodeId, PinId, PinKind};
use crate::limits::Limits;
use crate::model::{Graph, Layout2d, Node};
use crate::pin::{Pin, PinType};
use crate::value::{Params, Value};

/// The schema this build writes, and the only one it reads.
///
/// A document with another version is refused with the number it carries. A later schema
/// adds a migration function and a test with a checked-in old document; it never guesses.
pub const SCHEMA: u32 = 1;

/// A whole graph, as it is stored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GraphFile {
    /// The document's schema version.
    #[serde(default)]
    pub schema: u32,
    /// The nodes, in the order the graph holds them.
    #[serde(default)]
    pub nodes: Vec<NodeFile>,
    /// The links, in the order the graph holds them.
    #[serde(default)]
    pub links: Vec<LinkFile>,
}

impl Default for GraphFile {
    /// An empty document at the current schema.
    ///
    /// This is what a reader that found no file starts from, and what [`vn_core::load::Load`]
    /// carries when a file is refused; it is deliberately not "schema zero".
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            nodes: Vec::new(),
            links: Vec::new(),
        }
    }
}

/// One node in a document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NodeFile {
    /// The node's id.
    pub id: u32,
    /// The stable kind key, such as `math.add`.
    #[serde(default)]
    pub kind: String,
    /// The label the canvas draws.
    #[serde(default)]
    pub label: String,
    /// The horizontal position in graph space.
    #[serde(default)]
    pub x: f32,
    /// The vertical position in graph space.
    #[serde(default)]
    pub y: f32,
    /// Whether the node is collapsed on the canvas.
    #[serde(default)]
    pub collapsed: bool,
    /// The parameters, sorted by key.
    #[serde(default)]
    pub params: Vec<ParamFile>,
    /// The input pins, in port order.
    #[serde(default)]
    pub inputs: Vec<PinFile>,
    /// The output pins, in port order.
    #[serde(default)]
    pub outputs: Vec<PinFile>,
}

/// One pin in a document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PinFile {
    /// The label drawn beside the pin.
    #[serde(default)]
    pub label: String,
    /// The wire type.
    pub ty: PinTypeFile,
    /// The value an unconnected input gets, if it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<ValueFile>,
}

/// One parameter in a document.
///
/// A list of pairs rather than a map: the graph keeps its parameters sorted, and a map would
/// make two saves of the same graph depend on a hash order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParamFile {
    /// The stable key.
    pub key: String,
    /// The value.
    pub value: ValueFile,
}

/// One link in a document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkFile {
    /// The link's id.
    pub id: u32,
    /// The output pin the value comes from.
    pub from: PinAddrFile,
    /// The input pin the value goes to.
    pub to: PinAddrFile,
}

/// The address of a pin, as a document writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinAddrFile {
    /// The node the pin belongs to.
    pub node: u32,
    /// Which side of the node the pin is on.
    pub kind: PinSideFile,
    /// The port index within that side.
    pub port: u16,
}

/// Which side of a node a pin is on, as a document writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PinSideFile {
    /// An argument of the node.
    Input,
    /// A result of the node.
    Output,
}

impl PinSideFile {
    const fn to_pin(self) -> PinKind {
        match self {
            Self::Input => PinKind::Input,
            Self::Output => PinKind::Output,
        }
    }
}

/// A pin's type, as a document writes it.
///
/// A separate enum from [`PinType`] so the wire spelling is a decision this module records
/// rather than something a derive happens to produce.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PinTypeFile {
    /// Accepts any value.
    Any,
    /// A trigger with no payload.
    Bang,
    /// A boolean.
    Bool,
    /// A signed integer.
    Int,
    /// A floating-point number.
    Float,
    /// An integer or a float.
    Number,
    /// Text.
    Text,
    /// An ordered list.
    List,
}

impl PinTypeFile {
    const fn to_pin(self) -> PinType {
        match self {
            Self::Any => PinType::Any,
            Self::Bang => PinType::Bang,
            Self::Bool => PinType::Bool,
            Self::Int => PinType::Int,
            Self::Float => PinType::Float,
            Self::Number => PinType::Number,
            Self::Text => PinType::Text,
            Self::List => PinType::List,
        }
    }
}

impl From<PinType> for PinTypeFile {
    fn from(ty: PinType) -> Self {
        match ty {
            PinType::Any => Self::Any,
            PinType::Bang => Self::Bang,
            PinType::Bool => Self::Bool,
            PinType::Int => Self::Int,
            PinType::Float => Self::Float,
            PinType::Number => Self::Number,
            PinType::Text => Self::Text,
            PinType::List => Self::List,
        }
    }
}

/// A value, as a document writes it.
///
/// A tagged scalar: `"bang"`, `{"bool":true}`, `{"int":3}`, `{"float":2.5}`,
/// `{"text":"hello"}` and `{"list":[…]}`. The tag is the type, so a document cannot say one
/// thing and carry another.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueFile {
    /// A trigger with no payload.
    Bang,
    /// A boolean.
    Bool(bool),
    /// A signed integer.
    Int(i64),
    /// A floating-point number.
    Float(FloatFile),
    /// Text.
    Text(String),
    /// An ordered list of values.
    List(Vec<ValueFile>),
}

impl From<&Value> for ValueFile {
    fn from(value: &Value) -> Self {
        match value {
            Value::Bang => Self::Bang,
            Value::Bool(value) => Self::Bool(*value),
            Value::Int(value) => Self::Int(*value),
            Value::Float(value) => Self::Float(FloatFile(*value)),
            Value::Text(value) => Self::Text(value.to_string()),
            Value::List(values) => Self::List(values.iter().map(Self::from).collect()),
        }
    }
}

impl ValueFile {
    /// The runtime value this document value names.
    #[must_use]
    pub fn to_value(&self) -> Value {
        match self {
            Self::Bang => Value::Bang,
            Self::Bool(value) => Value::Bool(*value),
            Self::Int(value) => Value::Int(*value),
            Self::Float(value) => Value::Float(value.0),
            Self::Text(value) => Value::Text(Arc::from(value.as_str())),
            Self::List(values) => Value::List(
                values
                    .iter()
                    .map(Self::to_value)
                    .collect::<Vec<_>>()
                    .into_boxed_slice()
                    .into(),
            ),
        }
    }
}

/// A float, including the three values JSON's own number type cannot spell.
///
/// A finite float is a JSON number; `NaN`, `inf` and `-inf` are the strings `"nan"`, `"inf"`
/// and `"-inf"`. A document therefore round-trips a value a node produced without either
/// lying about it (serde's own choice is `null`) or refusing to save the graph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloatFile(pub f64);

impl FloatFile {
    /// The number behind the document form.
    #[must_use]
    pub const fn get(self) -> f64 {
        self.0
    }
}

impl Serialize for FloatFile {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        if self.0.is_finite() {
            serializer.serialize_f64(self.0)
        } else if self.0.is_nan() {
            serializer.serialize_str("nan")
        } else if self.0.is_sign_positive() {
            serializer.serialize_str("inf")
        } else {
            serializer.serialize_str("-inf")
        }
    }
}

impl<'de> Deserialize<'de> for FloatFile {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(FloatFileVisitor)
    }
}

struct FloatFileVisitor;

impl Visitor<'_> for FloatFileVisitor {
    type Value = FloatFile;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a number, or one of \"nan\", \"inf\" and \"-inf\"")
    }

    fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(FloatFile(value))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(FloatFile(value as f64))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(FloatFile(value as f64))
    }

    fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        match value {
            "nan" => Ok(FloatFile(f64::NAN)),
            "inf" | "infinity" => Ok(FloatFile(f64::INFINITY)),
            "-inf" | "-infinity" => Ok(FloatFile(f64::NEG_INFINITY)),
            other => Err(E::invalid_value(
                Unexpected::Str(other),
                &"a number, or one of \"nan\", \"inf\" and \"-inf\"",
            )),
        }
    }
}

/// Which part of a document a refusal is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilePart {
    /// A node.
    Node,
    /// A link.
    Link,
}

impl fmt::Display for FilePart {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Node => "node",
            Self::Link => "link",
        })
    }
}

/// Which budget a [`FileError::Limit`] names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileLimit {
    /// The number of nodes.
    Nodes,
    /// The number of links.
    Links,
    /// The number of pins on one side of one node.
    Pins,
}

impl fmt::Display for FileLimit {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Nodes => "nodes",
            Self::Links => "links",
            Self::Pins => "pins",
        })
    }
}

/// Why a document could not become a [`Graph`].
///
/// Every variant is a sentence naming what is wrong and where, because the document a person
/// edits by hand is the case this module exists for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileError {
    /// The document says a schema this build does not read.
    Schema {
        /// The version the document carries.
        found: u32,
        /// The version this build reads.
        supported: u32,
    },
    /// A node or a link has the id zero, which the graph reserves.
    ZeroId {
        /// Which part.
        what: FilePart,
    },
    /// Two nodes, or two links, share an id.
    Duplicate {
        /// Which part.
        what: FilePart,
        /// The id that repeats.
        id: u32,
    },
    /// The document asks for more than [`Limits`] allows.
    Limit {
        /// Which budget.
        what: FileLimit,
        /// The cap that was passed.
        max: usize,
    },
    /// A string is longer than the document's cap allows.
    TooLong {
        /// What the string is, as a sentence fragment: "a node label".
        what: &'static str,
        /// The cap in characters.
        max: usize,
    },
    /// A node carries the same parameter key twice.
    DuplicateParam {
        /// The node's id.
        node: u32,
        /// The key that repeats.
        key: String,
    },
    /// A rule the graph itself enforces was refused while the document was applied.
    Graph {
        /// Which part the refusal is about.
        at: FilePart,
        /// The node's or link's id.
        id: u32,
        /// The refusal.
        error: GraphError,
    },
}

impl fmt::Display for FileError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Schema { found, supported } => write!(
                formatter,
                "the file says schema {found}; this build reads schema {supported}"
            ),
            Self::ZeroId { what } => write!(formatter, "a {what} has no id"),
            Self::Duplicate { what, id } => write!(formatter, "two {what}s have the id {id}"),
            Self::Limit { what, max } => {
                write!(formatter, "the file asks for more than {max} {what}")
            }
            Self::TooLong { what, max } => {
                write!(formatter, "{what} is longer than {max} characters")
            }
            Self::DuplicateParam { node, key } => {
                write!(formatter, "node {node} has the parameter {key:?} twice")
            }
            Self::Graph { at, id, error } => write!(formatter, "{at} {id}: {error}"),
        }
    }
}

impl std::error::Error for FileError {}

impl Graph {
    /// The graph as a document, ready for a serialiser.
    ///
    /// The DTO is built in the graph's own order, so two saves of an unchanged graph are
    /// the same bytes.
    #[must_use]
    pub fn to_file(&self) -> GraphFile {
        GraphFile {
            schema: SCHEMA,
            nodes: self.nodes().iter().map(node_file).collect(),
            links: self
                .links()
                .iter()
                .map(|link| LinkFile {
                    id: link.id.get(),
                    from: pin_addr(link.from),
                    to: pin_addr(link.to),
                })
                .collect(),
        }
    }
}

fn node_file(node: &Node) -> NodeFile {
    NodeFile {
        id: node.id().get(),
        kind: node.kind().to_owned(),
        label: node.label().to_owned(),
        x: node.layout().x,
        y: node.layout().y,
        collapsed: node.collapsed(),
        params: node
            .params()
            .iter()
            .map(|(key, value)| ParamFile {
                key: key.to_owned(),
                value: ValueFile::from(value),
            })
            .collect(),
        inputs: node.inputs().iter().map(pin_file).collect(),
        outputs: node.outputs().iter().map(pin_file).collect(),
    }
}

fn pin_file(pin: &Pin) -> PinFile {
    PinFile {
        label: pin.label.clone(),
        ty: PinTypeFile::from(pin.ty),
        default: pin.default.as_ref().map(ValueFile::from),
    }
}

fn pin_addr(pin: PinId) -> PinAddrFile {
    PinAddrFile {
        node: pin.node().get(),
        kind: match pin.kind() {
            PinKind::Input => PinSideFile::Input,
            PinKind::Output => PinSideFile::Output,
        },
        port: pin.port(),
    }
}

impl GraphFile {
    /// Build the graph this document holds, under `limits`.
    ///
    /// Nothing is built until the whole document has been checked: a document with one bad
    /// link leaves no half-graph behind, and the error names the node or the link.
    ///
    /// # Errors
    ///
    /// Any [`FileError`]: an unknown schema, an id of zero, a duplicate id, a budget or a
    /// length over [`Limits`], a repeated parameter key, or a graph rule the document
    /// breaks.
    pub fn into_graph(&self, limits: &Limits) -> Result<Graph, FileError> {
        if self.schema != SCHEMA {
            return Err(FileError::Schema {
                found: self.schema,
                supported: SCHEMA,
            });
        }
        if self.nodes.len() > limits.nodes {
            return Err(FileError::Limit {
                what: FileLimit::Nodes,
                max: limits.nodes,
            });
        }
        if self.links.len() > limits.links {
            return Err(FileError::Limit {
                what: FileLimit::Links,
                max: limits.links,
            });
        }
        let mut graph = Graph::with_limits(*limits);
        let mut seen = BTreeSet::new();
        for node in &self.nodes {
            let rebuilt = node.to_node(limits)?;
            if !seen.insert(rebuilt.id()) {
                return Err(FileError::Duplicate {
                    what: FilePart::Node,
                    id: node.id,
                });
            }
            graph
                .insert_existing(rebuilt, &[])
                .map_err(|error| FileError::Graph {
                    at: FilePart::Node,
                    id: node.id,
                    error,
                })?;
        }
        let mut links = BTreeSet::new();
        for link in &self.links {
            let id = LinkId::new(link.id).ok_or(FileError::ZeroId { what: FilePart::Link })?;
            if !links.insert(id) {
                return Err(FileError::Duplicate {
                    what: FilePart::Link,
                    id: link.id,
                });
            }
            let from = link.from.to_pin()?;
            let to = link.to.to_pin()?;
            // The cycle rule is checked once, below: a path search per wire is quadratic in a
            // document, and a document is exactly where the wire count is large.
            graph
                .push_link_unchecked(id, from, to)
                .map_err(|error| FileError::Graph {
                    at: FilePart::Link,
                    id: link.id,
                    error,
                })?;
        }
        if let Err(GraphError::Cycle { nodes }) = Plan::build(&graph) {
            // Name the wire that closes the cycle: the last one whose two ends are both on it.
            let on_cycle: BTreeSet<NodeId> = nodes.iter().copied().collect();
            let id = graph
                .links()
                .iter()
                .rev()
                .find(|link| on_cycle.contains(&link.from.node()) && on_cycle.contains(&link.to.node()))
                .map_or(0, |link| link.id.get());
            return Err(FileError::Graph {
                at: FilePart::Link,
                id,
                error: GraphError::Cycle { nodes },
            });
        }
        Ok(graph)
    }
}

impl NodeFile {
    fn to_node(&self, limits: &Limits) -> Result<Node, FileError> {
        let id = NodeId::new(self.id).ok_or(FileError::ZeroId { what: FilePart::Node })?;
        let kind = self.kind.trim();
        if kind.is_empty() {
            return Err(FileError::Graph {
                at: FilePart::Node,
                id: self.id,
                error: GraphError::EmptyKind,
            });
        }
        check_len("a node kind", self.kind.chars().count(), limits.kind_chars)?;
        let label = one_line(&self.label).into_owned();
        check_len("a node label", label.chars().count(), limits.label_chars)?;
        if !self.x.is_finite() || !self.y.is_finite() {
            return Err(FileError::Graph {
                at: FilePart::Node,
                id: self.id,
                error: GraphError::InvalidLayout,
            });
        }
        if self.inputs.len() > limits.pins_per_node || self.outputs.len() > limits.pins_per_node {
            return Err(FileError::Limit {
                what: FileLimit::Pins,
                max: limits.pins_per_node,
            });
        }
        // A port index is a `u16`; a caller that raised `pins_per_node` past 65 535 would
        // otherwise have the 65 536th pin truncate onto port 0 and quietly replace it.
        if self.inputs.len() > usize::from(u16::MAX) || self.outputs.len() > usize::from(u16::MAX) {
            return Err(FileError::Limit {
                what: FileLimit::Pins,
                max: usize::from(u16::MAX),
            });
        }
        let inputs = self.pins(id, PinKind::Input, &self.inputs, limits)?;
        let outputs = self.pins(id, PinKind::Output, &self.outputs, limits)?;
        let mut params = Params::default();
        for param in &self.params {
            check_len("a parameter key", param.key.chars().count(), limits.label_chars)?;
            let value = param.value.to_value();
            if let Some(text) = value.as_text() {
                check_len("a parameter value", text.chars().count(), limits.text_chars)?;
            }
            if params.get(&param.key).is_some() {
                return Err(FileError::DuplicateParam {
                    node: self.id,
                    key: param.key.clone(),
                });
            }
            params.set(&param.key, value);
        }
        Ok(Node::from_parts(
            id,
            self.kind.clone(),
            label,
            Layout2d::new(self.x, self.y),
            self.collapsed,
            inputs,
            outputs,
            params,
        ))
    }

    fn pins(
        &self,
        node: NodeId,
        kind: PinKind,
        pins: &[PinFile],
        limits: &Limits,
    ) -> Result<Vec<Pin>, FileError> {
        let mut out = Vec::with_capacity(pins.len());
        for (port, pin) in pins.iter().enumerate() {
            check_len("a pin label", pin.label.chars().count(), limits.label_chars)?;
            out.push(Pin::new(
                PinId::new(node, kind, port as u16),
                pin.label.clone(),
                pin.ty.to_pin(),
                pin.default.as_ref().map(ValueFile::to_value),
            ));
        }
        Ok(out)
    }
}

impl PinAddrFile {
    fn to_pin(self) -> Result<PinId, FileError> {
        let node = NodeId::new(self.node).ok_or(FileError::ZeroId { what: FilePart::Node })?;
        Ok(PinId::new(node, self.kind.to_pin(), self.port))
    }
}

fn check_len(what: &'static str, length: usize, max: usize) -> Result<(), FileError> {
    if length > max {
        return Err(FileError::TooLong { what, max });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value as Json, json};
    use vn_core::text::one_line;

    use super::*;
    use crate::model::Link;

    fn limits() -> Limits {
        Limits::default()
    }

    /// The seed the reference application draws: two numbers into an Add into a Display.
    fn seed() -> Graph {
        let mut graph = Graph::new();
        let two = graph
            .add_node(
                "value.number",
                "Two",
                Layout2d::new(40.0, 40.0),
                &[],
                &[PinType::Float],
            )
            .expect("two");
        let three = graph
            .add_node(
                "value.number",
                "Three",
                Layout2d::new(40.0, 180.0),
                &[],
                &[PinType::Float],
            )
            .expect("three");
        let add = graph
            .add_node(
                "math.add",
                "Add",
                Layout2d::new(280.0, 110.0),
                &[PinType::Float, PinType::Float],
                &[PinType::Float],
            )
            .expect("add");
        let display = graph
            .add_node(
                "output.display",
                "Display",
                Layout2d::new(520.0, 110.0),
                &[PinType::Any],
                &[PinType::Any],
            )
            .expect("display");
        graph.set_param(two, "value", Value::Float(2.0)).expect("param");
        graph.set_param(three, "value", Value::Float(3.0)).expect("param");
        graph
            .set_pin_label(PinId::new(add, PinKind::Input, 0), "a")
            .expect("label");
        graph
            .set_pin_label(PinId::new(add, PinKind::Input, 1), "b")
            .expect("label");
        let two_out = graph
            .node(two)
            .and_then(|node| node.outputs().first())
            .expect("out")
            .id;
        let three_out = graph
            .node(three)
            .and_then(|node| node.outputs().first())
            .expect("out")
            .id;
        let add_a = PinId::new(add, PinKind::Input, 0);
        let add_b = PinId::new(add, PinKind::Input, 1);
        let display_in = PinId::new(display, PinKind::Input, 0);
        let add_out = graph
            .node(add)
            .and_then(|node| node.outputs().first())
            .expect("out")
            .id;
        graph.connect(two_out, add_a).expect("wire");
        graph.connect(three_out, add_b).expect("wire");
        graph.connect(add_out, display_in).expect("wire");
        graph
    }

    #[test]
    fn a_graph_round_trips_through_json_and_back() {
        let graph = seed();
        let file = graph.to_file();
        let text = serde_json::to_string(&file).expect("serialise");
        let parsed: GraphFile = serde_json::from_str(&text).expect("parse");
        let rebuilt = parsed.into_graph(&limits()).expect("load");
        assert_eq!(rebuilt.node_count(), graph.node_count());
        assert_eq!(rebuilt.link_count(), graph.link_count());
        // The DTO is the canonical form: the rebuilt graph saves to the same document.
        assert_eq!(rebuilt.to_file(), file);
    }

    #[test]
    fn the_wire_shape_is_the_contract() {
        let file = seed().to_file();
        let text = serde_json::to_value(&file).expect("serialise");
        let first = &text["nodes"][0];
        assert_eq!(first["id"], json!(1));
        assert_eq!(first["kind"], json!("value.number"));
        assert_eq!(first["outputs"][0]["ty"], json!("float"));
        assert_eq!(text["links"][0]["from"]["kind"], json!("output"));
        assert_eq!(text["links"][0]["to"]["kind"], json!("input"));
        let param = &first["params"][0];
        assert_eq!(param["key"], json!("value"));
        assert_eq!(param["value"], json!({ "float": 2.0 }));
    }

    #[test]
    fn an_unknown_schema_is_refused_with_its_version() {
        let mut file = seed().to_file();
        file.schema = 7;
        let error = file.into_graph(&limits()).expect_err("refused");
        assert_eq!(
            error,
            FileError::Schema {
                found: 7,
                supported: SCHEMA
            }
        );
        assert!(error.to_string().contains("schema 7"));
    }

    #[test]
    fn a_zero_id_is_refused() {
        let mut file = seed().to_file();
        file.nodes[1].id = 0;
        assert_eq!(
            file.into_graph(&limits()).expect_err("refused"),
            FileError::ZeroId { what: FilePart::Node }
        );
    }

    #[test]
    fn a_duplicate_node_id_is_refused() {
        let mut file = seed().to_file();
        file.nodes[1].id = file.nodes[0].id;
        assert_eq!(
            file.into_graph(&limits()).expect_err("refused"),
            FileError::Duplicate {
                what: FilePart::Node,
                id: file.nodes[0].id
            }
        );
    }

    #[test]
    fn a_duplicate_link_id_is_refused() {
        let mut file = seed().to_file();
        file.links[1].id = file.links[0].id;
        assert_eq!(
            file.into_graph(&limits()).expect_err("refused"),
            FileError::Duplicate {
                what: FilePart::Link,
                id: file.links[0].id
            }
        );
    }

    #[test]
    fn a_link_into_a_missing_pin_names_the_link() {
        let mut file = seed().to_file();
        file.links[0].to.port = 9;
        let error = file.into_graph(&limits()).expect_err("refused");
        assert!(error.to_string().starts_with("link 1:"), "{error}");
        assert!(error.to_string().contains("there is no pin 9"), "{error}");
    }

    #[test]
    fn a_wire_of_the_wrong_type_is_refused() {
        let mut graph = Graph::new();
        let text = graph
            .add_node("value.text", "Text", Layout2d::default(), &[], &[PinType::Text])
            .expect("text");
        let number = graph
            .add_node(
                "math.add",
                "Add",
                Layout2d::default(),
                &[PinType::Float],
                &[PinType::Float],
            )
            .expect("add");
        let from = graph
            .node(text)
            .and_then(|n| n.outputs().first())
            .expect("out")
            .id;
        let to = PinId::new(number, PinKind::Input, 0);
        let mut file = graph.to_file();
        file.links.push(LinkFile {
            id: 1,
            from: pin_addr(from),
            to: pin_addr(to),
        });
        let error = file.into_graph(&limits()).expect_err("refused");
        assert_eq!(
            error,
            FileError::Graph {
                at: FilePart::Link,
                id: 1,
                error: GraphError::TypeMismatch {
                    from: PinType::Text,
                    to: PinType::Float
                }
            }
        );
    }

    #[test]
    fn a_cycle_in_a_file_is_refused() {
        let mut file = seed().to_file();
        // Display's output into Add's first input closes the cycle Add -> Display -> Add.
        let add = file.nodes[2].id;
        let display = file.nodes[3].id;
        // The first wire already fills Add's first input, so free it first; the cycle check
        // is then the one that speaks.
        file.links.retain(|link| link.to.node != add || link.to.port != 0);
        file.links.push(LinkFile {
            id: 99,
            from: PinAddrFile {
                node: display,
                kind: PinSideFile::Output,
                port: 0,
            },
            to: PinAddrFile {
                node: add,
                kind: PinSideFile::Input,
                port: 0,
            },
        });
        let error = file.into_graph(&limits()).expect_err("refused");
        let text = error.to_string();
        assert!(text.contains("cycle"), "{text}");
        assert!(text.starts_with("link 99:"), "{text}");
    }

    #[test]
    fn a_file_over_the_node_budget_is_refused_before_it_is_built() {
        let mut file = seed().to_file();
        let node = file.nodes[0].clone();
        file.nodes = (1..=3).map(|_| node.clone()).collect();
        let small = Limits {
            nodes: 2,
            ..Limits::default()
        };
        assert_eq!(
            file.into_graph(&small).expect_err("refused"),
            FileError::Limit {
                what: FileLimit::Nodes,
                max: 2
            }
        );
    }

    #[test]
    fn a_label_over_its_cap_is_refused() {
        let mut file = seed().to_file();
        file.nodes[0].label = "x".repeat(300);
        assert_eq!(
            file.into_graph(&limits()).expect_err("refused"),
            FileError::TooLong {
                what: "a node label",
                max: limits().label_chars
            }
        );
    }

    #[test]
    fn a_label_from_a_file_is_put_on_one_line() {
        let mut file = seed().to_file();
        file.nodes[0].label = "two\nnumbers".to_owned();
        let graph = file.into_graph(&limits()).expect("load");
        let label = graph.nodes()[0].label();
        assert_eq!(label, one_line("two\nnumbers"));
        assert!(!label.contains('\n'));
    }

    #[test]
    fn a_non_finite_position_is_refused() {
        let mut file = seed().to_file();
        file.nodes[0].x = f32::NAN;
        assert_eq!(
            file.into_graph(&limits()).expect_err("refused"),
            FileError::Graph {
                at: FilePart::Node,
                id: 1,
                error: GraphError::InvalidLayout
            }
        );
    }

    #[test]
    fn a_repeated_parameter_key_is_refused() {
        let mut file = seed().to_file();
        let param = file.nodes[0].params[0].clone();
        file.nodes[0].params.push(param);
        assert_eq!(
            file.into_graph(&limits()).expect_err("refused"),
            FileError::DuplicateParam {
                node: 1,
                key: "value".to_owned()
            }
        );
    }

    #[test]
    fn an_unconnected_input_keeps_its_default() {
        let mut graph = Graph::new();
        let add = graph
            .add_node(
                "math.add",
                "Add",
                Layout2d::default(),
                &[PinType::Float],
                &[PinType::Float],
            )
            .expect("add");
        let input = PinId::new(add, PinKind::Input, 0);
        let mut file = graph.to_file();
        file.nodes[0].inputs[0].default = Some(ValueFile::Float(FloatFile(1.5)));
        let rebuilt = file.into_graph(&limits()).expect("load");
        assert_eq!(
            rebuilt.pin(input).and_then(Pin::default),
            Some(&Value::Float(1.5))
        );
    }

    #[test]
    fn a_non_finite_float_round_trips_through_its_own_spelling() {
        let mut graph = Graph::new();
        let node = graph
            .add_node("value.number", "NaN", Layout2d::default(), &[], &[PinType::Float])
            .expect("node");
        graph
            .set_param(node, "value", Value::Float(f64::NAN))
            .expect("param");
        let text = serde_json::to_string(&graph.to_file()).expect("serialise");
        assert!(text.contains("\"nan\""), "{text}");
        let parsed: GraphFile = serde_json::from_str(&text).expect("parse");
        let rebuilt = parsed.into_graph(&limits()).expect("load");
        let value = rebuilt.param(node, "value").and_then(Value::as_f64);
        assert!(value.is_some_and(f64::is_nan));
    }

    #[test]
    fn a_duplicate_wire_into_one_input_is_refused() {
        let mut file = seed().to_file();
        // A second, different output aimed at the input Two already feeds.
        let third_out = file.nodes[1].id;
        let occupied = file.links[0].to;
        file.links.push(LinkFile {
            id: 50,
            from: PinAddrFile {
                node: third_out,
                kind: PinSideFile::Output,
                port: 0,
            },
            to: occupied,
        });
        let error = file.into_graph(&limits()).expect_err("refused");
        assert!(error.to_string().contains("already has a wire"), "{error}");
    }

    #[test]
    fn a_port_index_past_u16_is_refused() {
        // A raised `pins_per_node` must not let the 65 536th pin truncate onto port 0.
        let mut file = seed().to_file();
        file.nodes[0].inputs = (0..70_000)
            .map(|index| PinFile {
                label: format!("p{index}"),
                ty: PinTypeFile::Float,
                default: None,
            })
            .collect();
        let generous = Limits {
            pins_per_node: 100_000,
            ..Limits::default()
        };
        assert_eq!(
            file.into_graph(&generous).expect_err("refused"),
            FileError::Limit {
                what: FileLimit::Pins,
                max: usize::from(u16::MAX)
            }
        );
    }

    #[test]
    fn a_refused_link_in_an_insert_leaves_the_graph_as_it_was() {
        // `insert_existing` is the door an undo uses; a bad link must not leave a node behind.
        let mut graph = Graph::new();
        let other = graph
            .add_node("k", "K", Layout2d::default(), &[PinType::Float], &[])
            .expect("other");
        let node = graph
            .add_node("k", "K2", Layout2d::default(), &[], &[PinType::Text])
            .expect("node");
        let removed = graph.remove_node(node).expect("remove");
        let source = PinId::new(node, PinKind::Output, 0);
        let target = PinId::new(other, PinKind::Input, 0);
        let bad = Link {
            id: LinkId::new(1).expect("id"),
            from: source,
            to: target,
        };
        let error = graph.insert_existing(removed.node, &[bad]).expect_err("refused");
        assert!(matches!(error, GraphError::TypeMismatch { .. }));
        assert_eq!(graph.node_count(), 1, "the node did not stay behind");
        assert_eq!(graph.link_count(), 0);
    }

    #[test]
    fn every_refusal_is_a_sentence() {
        let errors = [
            FileError::Schema {
                found: 2,
                supported: 1,
            },
            FileError::ZeroId { what: FilePart::Link },
            FileError::Duplicate {
                what: FilePart::Node,
                id: 4,
            },
            FileError::Limit {
                what: FileLimit::Links,
                max: 8,
            },
            FileError::TooLong {
                what: "a pin label",
                max: 3,
            },
            FileError::DuplicateParam {
                node: 2,
                key: "value".to_owned(),
            },
            FileError::Graph {
                at: FilePart::Node,
                id: 3,
                error: GraphError::EmptyKind,
            },
        ];
        for error in errors {
            let text = error.to_string();
            assert!(text.ends_with('.') || !text.contains('.'), "{text}");
            assert!(!text.contains("GraphError"), "{text}");
        }
    }

    #[test]
    fn the_document_a_person_writes_is_parsed_as_written() {
        let document = json!({
            "schema": 1,
            "nodes": [
                { "id": 1, "kind": "value.number", "label": "Two", "x": 10.0, "y": 20.0,
                  "outputs": [{ "label": "value", "ty": "float" }],
                  "params": [{ "key": "value", "value": { "float": 2.0 } }] }
            ],
            "links": []
        });
        let file: GraphFile = serde_json::from_value(document).expect("parse");
        let graph = file.into_graph(&limits()).expect("load");
        assert_eq!(graph.node_count(), 1);
        assert_eq!(graph.nodes()[0].label(), "Two");
        assert_eq!(
            graph.param(NodeId::new(1).expect("id"), "value"),
            Some(&Value::Float(2.0))
        );
    }

    #[test]
    fn a_document_with_no_schema_is_refused_as_version_zero() {
        let document: Json = json!({ "nodes": [], "links": [] });
        let file: GraphFile = serde_json::from_value(document).expect("parse");
        assert_eq!(
            file.into_graph(&limits()).expect_err("refused"),
            FileError::Schema {
                found: 0,
                supported: SCHEMA
            }
        );
    }
}
