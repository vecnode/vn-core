//! The Graph page's session: a demo registry, a demo evaluator and the controls' state.
//!
//! The node semantics stay here, not in `vn-graph`: `vn-graph` owns the model, this module
//! owns what `math.add` means. The page below it is a worksheet for the model — add a node,
//! wire two pins, edit a parameter, evaluate and read the report.

use std::time::{Duration, Instant};

use vn_graph::{
    Budget, DefaultValue, Env, EvalError, Evaluator, Graph, Layout2d, Memo, Node, NodeId, NodeRegistry,
    NodeSpec, ParamSpec, PinId, PinSpec, PinType, Plan, Report, Value, ValueSink, evaluate_memo,
};
use vn_ui::nodes::{CanvasState, Command};

const NO_PINS: &[PinSpec] = &[];
const NO_PARAMS: &[ParamSpec] = &[];
const FLOAT_OUT: &[PinSpec] = &[PinSpec::new("value", PinType::Float)];
const TEXT_OUT: &[PinSpec] = &[PinSpec::new("value", PinType::Text)];
const TWO_FLOATS: &[PinSpec] = &[
    PinSpec::new("a", PinType::Float),
    PinSpec::new("b", PinType::Float),
];
const NUMBER_PARAMS: &[ParamSpec] = &[ParamSpec::new(
    "value",
    "Value",
    PinType::Float,
    DefaultValue::Float(0.0),
)];
const TEXT_PARAMS: &[ParamSpec] = &[ParamSpec::new(
    "value",
    "Text",
    PinType::Text,
    DefaultValue::Text("hello"),
)];
const COMPARE_PARAMS: &[ParamSpec] = &[ParamSpec::new(
    "op",
    "Operation",
    PinType::Text,
    DefaultValue::Text("lt"),
)];

const NUMBER: NodeSpec = NodeSpec::new(
    "value.number",
    "Number",
    "Value",
    NO_PINS,
    FLOAT_OUT,
    NUMBER_PARAMS,
);
const TEXT: NodeSpec = NodeSpec::new("value.text", "Text", "Value", NO_PINS, TEXT_OUT, TEXT_PARAMS);
const ADD: NodeSpec = NodeSpec::new("math.add", "Add", "Math", TWO_FLOATS, FLOAT_OUT, NO_PARAMS);
const SUBTRACT: NodeSpec = NodeSpec::new(
    "math.subtract",
    "Subtract",
    "Math",
    TWO_FLOATS,
    FLOAT_OUT,
    NO_PARAMS,
);
const MULTIPLY: NodeSpec = NodeSpec::new(
    "math.multiply",
    "Multiply",
    "Math",
    TWO_FLOATS,
    FLOAT_OUT,
    NO_PARAMS,
);
const DIVIDE: NodeSpec = NodeSpec::new("math.divide", "Divide", "Math", TWO_FLOATS, FLOAT_OUT, NO_PARAMS);
const COMPARE: NodeSpec = NodeSpec::new(
    "logic.compare",
    "Compare",
    "Logic",
    TWO_FLOATS,
    &[PinSpec::new("result", PinType::Bool)],
    COMPARE_PARAMS,
);
const SELECT: NodeSpec = NodeSpec::new(
    "logic.select",
    "Select",
    "Logic",
    &[
        PinSpec::new("condition", PinType::Bool),
        PinSpec::new("yes", PinType::Float),
        PinSpec::new("no", PinType::Float),
    ],
    FLOAT_OUT,
    NO_PARAMS,
);
const DISPLAY: NodeSpec = NodeSpec::new(
    "output.display",
    "Display",
    "Output",
    &[PinSpec::new("value", PinType::Any)],
    &[PinSpec::new("shown", PinType::Any)],
    NO_PARAMS,
);

const SPECS: &[NodeSpec] = &[
    NUMBER, TEXT, ADD, SUBTRACT, MULTIPLY, DIVIDE, COMPARE, SELECT, DISPLAY,
];

/// Which side panel the canvas page shows under the canvas when the window is narrow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CanvasPanel {
    /// The kinds a node can be created from.
    Palette,
    /// The selected node's fields.
    #[default]
    Inspector,
    /// Every node as a focusable row.
    Outline,
}

/// The demo's node kinds and the last evaluation.
pub struct GraphSession {
    /// The model.
    pub graph: Graph,
    /// The kinds the palette offers.
    pub registry: NodeRegistry,
    /// The selected node, if any.
    pub selected: Option<NodeId>,
    /// The output pin chosen for a wire.
    pub from: Option<PinId>,
    /// The input pin chosen for a wire.
    pub to: Option<PinId>,
    /// The last evaluation, if any.
    pub report: Option<Report>,
    /// The nodes whose outputs did not change, kept across evaluations.
    ///
    /// The canvas evaluates on every edit, and an edit moves one branch: the memo is what
    /// makes the rest of the graph free.
    memo: Memo,
    /// A sentence about the last refused edit.
    pub notice: Option<String>,
    /// The canvas view: transform, selection, gesture and the undo log.
    pub canvas: CanvasState,
    /// Whether an edit evaluates immediately.
    pub live: bool,
    /// How long the last evaluation took, measured by the application.
    pub last_eval: Option<Duration>,
    /// Whether the canvas has been framed into the viewport once.
    pub framed: bool,
    /// The rectangle the canvas had on the last frame, so the first framing waits for it to
    /// stop moving. A window that restores its geometry resizes on its first frame, and
    /// fitting the graph into the preview-size rectangle leaves it zoomed into a corner.
    pub framed_rect: Option<egui::Rect>,
    /// Which panel the narrow layout shows.
    pub panel: CanvasPanel,
    /// The revisions of the last save or load, so a page can say "unsaved".
    saved_revisions: Option<(u64, u64)>,
}

impl GraphSession {
    /// A session with a small seeded graph.
    #[must_use]
    pub fn new() -> Self {
        let mut session = Self {
            graph: Graph::new(),
            registry: NodeRegistry::new(SPECS),
            selected: None,
            from: None,
            to: None,
            report: None,
            memo: Memo::new(),
            notice: None,
            canvas: CanvasState::new(),
            live: true,
            last_eval: None,
            framed: false,
            framed_rect: None,
            panel: CanvasPanel::default(),
            saved_revisions: None,
        };
        // The window owns Ctrl+Z so it works on either editing page; the canvas keeps its
        // toolbar and its history.
        session.canvas.set_external_undo(true);
        if session.seed().is_none() {
            session.notice = Some("the seed graph could not be built".to_owned());
        }
        session
    }

    /// Record that the current graph is the one on disk.
    pub fn mark_saved(&mut self) {
        self.saved_revisions = Some(self.revisions());
    }

    /// Whether the graph has changed since the last save or load.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.saved_revisions != Some(self.revisions())
    }

    /// Adopt a graph read from disk, dropping the view state that named the old nodes.
    pub fn replace(&mut self, graph: Graph) {
        self.graph = graph;
        self.selected = None;
        self.from = None;
        self.to = None;
        self.report = None;
        self.memo.clear();
        self.notice = None;
        self.last_eval = None;
        self.framed = false;
        self.canvas.clear_selection();
        self.canvas.history.clear();
        self.saved_revisions = None;
    }

    /// The graph a person meets first: two producers into a sum, a comparison that turns
    /// numbers into a `Bool`, a fan-out from two nodes, and two sinks.
    ///
    /// Every pin type is on screen, every wire direction is visible, and the arithmetic is
    /// small enough to check by eye: 2 + 3 = 5, and 3 < 5 selects ten.
    fn seed(&mut self) -> Option<()> {
        let two = self.graph.add_spec(&NUMBER, Layout2d::new(40.0, 40.0)).ok()?;
        let three = self.graph.add_spec(&NUMBER, Layout2d::new(40.0, 170.0)).ok()?;
        let five = self.graph.add_spec(&NUMBER, Layout2d::new(40.0, 300.0)).ok()?;
        let ten = self.graph.add_spec(&NUMBER, Layout2d::new(40.0, 430.0)).ok()?;
        let add = self.graph.add_spec(&ADD, Layout2d::new(280.0, 70.0)).ok()?;
        let compare = self.graph.add_spec(&COMPARE, Layout2d::new(280.0, 300.0)).ok()?;
        let select = self.graph.add_spec(&SELECT, Layout2d::new(540.0, 280.0)).ok()?;
        let sum = self.graph.add_spec(&DISPLAY, Layout2d::new(800.0, 70.0)).ok()?;
        let choice = self.graph.add_spec(&DISPLAY, Layout2d::new(800.0, 300.0)).ok()?;
        for (id, label, value) in [
            (two, "Two", 2.0),
            (three, "Three", 3.0),
            (five, "Five", 5.0),
            (ten, "Ten", 10.0),
        ] {
            self.graph.set_label(id, label).ok()?;
            self.graph.set_param(id, "value", Value::Float(value)).ok()?;
        }
        for (id, label) in [
            (add, "Add"),
            (compare, "Compare"),
            (select, "Select"),
            (sum, "Sum"),
            (choice, "Choice"),
        ] {
            self.graph.set_label(id, label).ok()?;
        }
        let two_out = output_pin(&self.graph, two)?;
        let three_out = output_pin(&self.graph, three)?;
        let five_out = output_pin(&self.graph, five)?;
        let ten_out = output_pin(&self.graph, ten)?;
        self.graph
            .connect(two_out, input_pin(&self.graph, add, 0)?)
            .ok()?;
        self.graph
            .connect(three_out, input_pin(&self.graph, add, 1)?)
            .ok()?;
        // `Three` and `Five` fan out: one output feeds two inputs.
        self.graph
            .connect(three_out, input_pin(&self.graph, compare, 0)?)
            .ok()?;
        self.graph
            .connect(five_out, input_pin(&self.graph, compare, 1)?)
            .ok()?;
        self.graph
            .connect(five_out, input_pin(&self.graph, select, 2)?)
            .ok()?;
        self.graph
            .connect(output_pin(&self.graph, add)?, input_pin(&self.graph, sum, 0)?)
            .ok()?;
        self.graph
            .connect(
                output_pin(&self.graph, compare)?,
                input_pin(&self.graph, select, 0)?,
            )
            .ok()?;
        self.graph
            .connect(ten_out, input_pin(&self.graph, select, 1)?)
            .ok()?;
        self.graph
            .connect(
                output_pin(&self.graph, select)?,
                input_pin(&self.graph, choice, 0)?,
            )
            .ok()?;
        self.selected = Some(add);
        self.canvas.select_only(add);
        log::info!(
            target: "vn_core_demo::graph",
            "seeded {} nodes and {} links",
            self.graph.node_count(),
            self.graph.link_count()
        );
        Some(())
    }

    /// Add a kind from the registry at the next grid position.
    pub fn add(&mut self, kind: &str) {
        let Some(spec) = self.registry.get(kind) else {
            self.notice = Some(format!("unknown kind {kind}"));
            return;
        };
        let index = self.graph.node_count();
        let column = (index % 3) as f32;
        let row = (index / 3) as f32;
        match self
            .graph
            .add_spec(spec, Layout2d::new(40.0 + column * 240.0, 40.0 + row * 140.0))
        {
            Ok(id) => {
                self.selected = Some(id);
                self.canvas.select_only(id);
                self.report = None;
                self.notice = None;
                if let Some(node) = self.graph.node(id) {
                    self.canvas.record(Command::Added(node.clone()));
                }
                log::info!(target: "vn_core_demo::graph", "added {} as node {}", spec.kind, id.get());
            }
            Err(error) => self.notice = Some(error.to_string()),
        }
    }

    /// Remove the selected node and its wires.
    pub fn remove_selected(&mut self) {
        let Some(id) = self.selected else {
            return;
        };
        match self.graph.remove_node(id) {
            Ok(removed) => {
                self.selected = None;
                self.report = None;
                self.notice = None;
                self.canvas.record(Command::Removed(removed.clone()));
                log::info!(
                    target: "vn_core_demo::graph",
                    "removed node {} and {} links",
                    id.get(),
                    removed.links.len()
                );
            }
            Err(error) => self.notice = Some(error.to_string()),
        }
    }

    /// Replace the graph with the seed.
    pub fn reset(&mut self) {
        self.graph = Graph::new();
        self.selected = None;
        self.from = None;
        self.to = None;
        self.report = None;
        self.memo.clear();
        self.notice = None;
        self.canvas = CanvasState::new();
        self.canvas.set_external_undo(true);
        self.last_eval = None;
        self.framed = false;
        if self.seed().is_none() {
            self.notice = Some("the seed graph could not be built".to_owned());
        } else {
            log::info!(target: "vn_core_demo::graph", "reset: seeded again");
        }
    }

    /// Connect the chosen output and input.
    pub fn connect(&mut self) {
        let (Some(from), Some(to)) = (self.from, self.to) else {
            self.notice = Some("choose an output and an input first".to_owned());
            return;
        };
        match self.graph.connect(from, to) {
            Ok(link_id) => {
                self.from = None;
                self.to = None;
                self.report = None;
                self.notice = None;
                if let Some(link) = self.graph.link(link_id) {
                    self.canvas.record(Command::Connected(*link));
                }
                log::info!(target: "vn_core_demo::graph", "connected link {}", link_id.get());
            }
            Err(error) => self.notice = Some(error.to_string()),
        }
    }

    /// Remove one wire.
    pub fn disconnect(&mut self, link: vn_graph::LinkId) {
        let existing = self.graph.link(link).copied();
        if let Err(error) = self.graph.disconnect_link(link) {
            self.notice = Some(error.to_string());
        } else {
            self.report = None;
            self.notice = None;
            if let Some(existing) = existing {
                self.canvas.record(Command::Disconnected(existing));
            }
            log::info!(target: "vn_core_demo::graph", "disconnected link {}", link.get());
        }
    }

    /// Evaluate the graph in plan order and keep the report.
    ///
    /// The clock is the application's, not the crate's: `vn-graph` is passed a time and never
    /// reads one, so the measurement lives here and the duration is what the canvas screen's
    /// status line prints.
    pub fn evaluate(&mut self) {
        let start = Instant::now();
        let plan = match Plan::build(&self.graph) {
            Ok(plan) => plan,
            Err(error) => {
                self.notice = Some(error.to_string());
                return;
            }
        };
        let mut evaluator = DemoEvaluator;
        match evaluate_memo(
            &self.graph,
            &plan,
            &mut evaluator,
            &Env::default(),
            Budget::default(),
            &mut self.memo,
        ) {
            Ok(report) => {
                let elapsed = start.elapsed();
                self.notice = None;
                log::info!(
                    target: "vn_core_demo::graph",
                    "evaluated {} nodes in {} µs, {} errors",
                    report.visited,
                    elapsed.as_micros(),
                    report.errors.len()
                );
                self.report = Some(report);
                self.last_eval = Some(elapsed);
            }
            Err(error) => self.notice = Some(error.to_string()),
        }
    }

    /// Rename a node.
    pub fn set_label(&mut self, id: NodeId, label: &str) {
        let before = self.graph.node(id).map(|node| node.label().to_owned());
        if let Err(error) = self.graph.set_label(id, label) {
            self.notice = Some(error.to_string());
        } else {
            if let Some(before) = before
                && before != label
            {
                self.canvas.record(Command::Labelled {
                    node: id,
                    before,
                    after: label.to_owned(),
                });
            }
            log::debug!(target: "vn_core_demo::graph", "node {} renamed", id.get());
        }
    }

    /// Set a parameter.
    pub fn set_param(&mut self, id: NodeId, key: &str, value: Value) {
        let before = self.graph.node(id).and_then(|node| node.param(key).cloned());
        if let Err(error) = self.graph.set_param(id, key, value.clone()) {
            self.notice = Some(error.to_string());
        } else {
            if before.as_ref() != Some(&value) {
                self.canvas.record(Command::Parameter {
                    node: id,
                    key: key.to_owned(),
                    before,
                    after: Some(value),
                });
            }
            // Debug, not info: a drag reports a new value on every frame it moves.
            log::debug!(target: "vn_core_demo::graph", "node {} parameter {key} set", id.get());
            self.report = None;
        }
    }

    /// The revisions a page compares around one of its own frames.
    ///
    /// A page edits the graph from three places — the canvas, the inspector and the palette —
    /// and this is how it notices all three without the canvas having to report each one.
    #[must_use]
    pub fn revisions(&self) -> (u64, u64) {
        (self.graph.topology_revision(), self.graph.payload_revision())
    }

    /// Evaluate if an edit happened since `before` and the page is live.
    ///
    /// Returns whether it evaluated, so a page can print what it did.
    pub fn evaluate_if_live(&mut self, before: (u64, u64)) -> bool {
        if self.revisions() == before || !self.live {
            return false;
        }
        self.evaluate();
        true
    }
}

/// The first output pin of a node.
fn output_pin(graph: &Graph, node: NodeId) -> Option<PinId> {
    graph.node(node)?.outputs().first().map(|pin| pin.id)
}

/// The input pin at `port` of a node.
fn input_pin(graph: &Graph, node: NodeId, port: usize) -> Option<PinId> {
    graph.node(node)?.inputs().get(port).map(|pin| pin.id)
}

impl Default for GraphSession {
    fn default() -> Self {
        Self::new()
    }
}

struct DemoEvaluator;

impl Evaluator for DemoEvaluator {
    fn eval(
        &mut self,
        node: &Node,
        inputs: &[Option<Value>],
        _env: &Env,
        out: &mut ValueSink,
    ) -> Result<(), EvalError> {
        match node.kind() {
            "value.number" => {
                let value = node.param("value").cloned().unwrap_or(Value::Float(0.0));
                out.push(value)
            }
            "value.text" => {
                let value = node
                    .param("value")
                    .cloned()
                    .unwrap_or_else(|| Value::Text(std::sync::Arc::from("")));
                out.push(value)
            }
            "math.add" => out.push(Value::Float(number(node, inputs, 0)? + number(node, inputs, 1)?)),
            "math.subtract" => out.push(Value::Float(number(node, inputs, 0)? - number(node, inputs, 1)?)),
            "math.multiply" => out.push(Value::Float(number(node, inputs, 0)? * number(node, inputs, 1)?)),
            "math.divide" => {
                let a = number(node, inputs, 0)?;
                let b = number(node, inputs, 1)?;
                if b == 0.0 {
                    return Err(EvalError::DivisionByZero);
                }
                out.push(Value::Float(a / b))
            }
            "logic.compare" => {
                let a = number(node, inputs, 0)?;
                let b = number(node, inputs, 1)?;
                let op = node.param("op").and_then(Value::as_text).unwrap_or("lt");
                let result = match op {
                    "lt" => a < b,
                    "le" => a <= b,
                    "gt" => a > b,
                    "ge" => a >= b,
                    "eq" => (a - b).abs() < f64::EPSILON,
                    "ne" => (a - b).abs() >= f64::EPSILON,
                    other => {
                        return Err(EvalError::Custom(format!(
                            "unknown comparison {other}; use lt, le, gt, ge, eq or ne"
                        )));
                    }
                };
                out.push(Value::Bool(result))
            }
            "logic.select" => {
                let condition = boolean(node, inputs, 0)?;
                let yes = number(node, inputs, 1)?;
                let no = number(node, inputs, 2)?;
                out.push(Value::Float(if condition { yes } else { no }))
            }
            "output.display" => {
                let value = input(node, inputs, 0)?.0.clone();
                out.push(value)
            }
            other => Err(EvalError::UnknownKind {
                kind: other.to_owned(),
            }),
        }
    }

    /// Every kind here is a function of its node and its inputs.
    ///
    /// None of them reads [`Env`] — the demo has no clock node — so an unchanged key really
    /// does mean an unchanged answer, and the memo may keep it.
    fn cacheable(&self, _node: &Node) -> bool {
        true
    }
}

fn input<'a>(
    node: &Node,
    inputs: &'a [Option<Value>],
    index: usize,
) -> Result<(&'a Value, PinId), EvalError> {
    let pin = node
        .inputs()
        .get(index)
        .map(|pin| pin.id)
        .ok_or_else(|| EvalError::Custom(format!("node {} has no input {index}", node.id().get())))?;
    let value = inputs
        .get(index)
        .and_then(Option::as_ref)
        .ok_or(EvalError::MissingInput { pin })?;
    Ok((value, pin))
}

fn number(node: &Node, inputs: &[Option<Value>], index: usize) -> Result<f64, EvalError> {
    let (value, pin) = input(node, inputs, index)?;
    value.as_f64().ok_or(EvalError::TypeMismatch {
        pin,
        expected: PinType::Float,
        found: value.ty(),
    })
}

fn boolean(node: &Node, inputs: &[Option<Value>], index: usize) -> Result<bool, EvalError> {
    let (value, pin) = input(node, inputs, index)?;
    value.as_bool().ok_or(EvalError::TypeMismatch {
        pin,
        expected: PinType::Bool,
        found: value.ty(),
    })
}
