//! The Graph page's session: a demo registry, a demo evaluator and the controls' state.
//!
//! The node semantics stay here, not in `vn-graph`: `vn-graph` owns the model, this module
//! owns what `math.add` means. The page below it is a worksheet for the model — add a node,
//! wire two pins, edit a parameter, evaluate and read the report.

use vn_graph::{
    Budget, DefaultValue, Env, EvalError, Evaluator, Graph, Layout2d, Node, NodeId, NodeRegistry, NodeSpec,
    ParamSpec, PinId, PinSpec, PinType, Plan, Report, Value, ValueSink, evaluate,
};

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
    /// A sentence about the last refused edit.
    pub notice: Option<String>,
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
            notice: None,
        };
        if session.seed().is_none() {
            session.notice = Some("the seed graph could not be built".to_owned());
        }
        session
    }

    fn seed(&mut self) -> Option<()> {
        let two = self.graph.add_spec(&NUMBER, Layout2d::new(40.0, 40.0)).ok()?;
        let three = self.graph.add_spec(&NUMBER, Layout2d::new(40.0, 180.0)).ok()?;
        let add = self.graph.add_spec(&ADD, Layout2d::new(280.0, 110.0)).ok()?;
        let display = self.graph.add_spec(&DISPLAY, Layout2d::new(520.0, 110.0)).ok()?;
        self.graph.set_param(two, "value", Value::Float(2.0)).ok()?;
        self.graph.set_param(three, "value", Value::Float(3.0)).ok()?;
        let a = self.graph.node(add)?.inputs().first()?.id;
        let b = self.graph.node(add)?.inputs().get(1)?.id;
        let shown = self.graph.node(display)?.inputs().first()?.id;
        let two_out = self.graph.node(two)?.outputs().first()?.id;
        let three_out = self.graph.node(three)?.outputs().first()?.id;
        let add_out = self.graph.node(add)?.outputs().first()?.id;
        self.graph.connect(two_out, a).ok()?;
        self.graph.connect(three_out, b).ok()?;
        self.graph.connect(add_out, shown).ok()?;
        self.selected = Some(add);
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
                self.report = None;
                self.notice = None;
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
            Ok(_) => {
                self.selected = None;
                self.report = None;
                self.notice = None;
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
        self.notice = None;
        if self.seed().is_none() {
            self.notice = Some("the seed graph could not be built".to_owned());
        }
    }

    /// Connect the chosen output and input.
    pub fn connect(&mut self) {
        let (Some(from), Some(to)) = (self.from, self.to) else {
            self.notice = Some("choose an output and an input first".to_owned());
            return;
        };
        match self.graph.connect(from, to) {
            Ok(_) => {
                self.from = None;
                self.to = None;
                self.report = None;
                self.notice = None;
            }
            Err(error) => self.notice = Some(error.to_string()),
        }
    }

    /// Remove one wire.
    pub fn disconnect(&mut self, link: vn_graph::LinkId) {
        if let Err(error) = self.graph.disconnect_link(link) {
            self.notice = Some(error.to_string());
        } else {
            self.report = None;
            self.notice = None;
        }
    }

    /// Evaluate the graph in plan order and keep the report.
    pub fn evaluate(&mut self) {
        let plan = match Plan::build(&self.graph) {
            Ok(plan) => plan,
            Err(error) => {
                self.notice = Some(error.to_string());
                return;
            }
        };
        let mut evaluator = DemoEvaluator;
        match evaluate(
            &self.graph,
            &plan,
            &mut evaluator,
            &Env::default(),
            Budget::default(),
        ) {
            Ok(report) => {
                self.notice = None;
                self.report = Some(report);
            }
            Err(error) => self.notice = Some(error.to_string()),
        }
    }

    /// Rename a node.
    pub fn set_label(&mut self, id: NodeId, label: &str) {
        if let Err(error) = self.graph.set_label(id, label) {
            self.notice = Some(error.to_string());
        }
    }

    /// Set a parameter.
    pub fn set_param(&mut self, id: NodeId, key: &str, value: Value) {
        if let Err(error) = self.graph.set_param(id, key, value) {
            self.notice = Some(error.to_string());
        } else {
            self.report = None;
        }
    }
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
