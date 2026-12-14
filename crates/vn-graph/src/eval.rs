//! The plan and the bounded evaluation.
//!
//! [`Plan::build`] sorts the nodes once per topology: every producer comes before its
//! consumers. [`evaluate`] then runs the nodes in that order, with a step budget and a
//! bounded output buffer per node. A node that fails is recorded and its outputs are absent;
//! its consumers see `None` while independent branches continue.

use std::collections::{BTreeMap, VecDeque};
use std::fmt;

use crate::error::GraphError;
use crate::ids::{NodeId, PinId};
use crate::model::{Graph, Node};
use crate::pin::PinType;
use crate::value::Value;

/// A deterministic topological order for one graph revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    order: Vec<NodeId>,
}

impl Plan {
    /// Sort the graph, or name the nodes in a cycle.
    ///
    /// `connect` refuses a cycle, so a plan over an edited graph normally succeeds. A graph
    /// assembled by a loader that skipped the check is the reason this returns `Result`.
    ///
    /// # Errors
    ///
    /// [`GraphError::Cycle`] when the nodes cannot be ordered.
    pub fn build(graph: &Graph) -> Result<Self, GraphError> {
        let mut indegree: BTreeMap<NodeId, usize> = graph.nodes().iter().map(|node| (node.id(), 0)).collect();
        let mut outgoing: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
        for link in graph.links() {
            let from = link.from.node();
            let to = link.to.node();
            if !indegree.contains_key(&from) || !indegree.contains_key(&to) {
                continue;
            }
            outgoing.entry(from).or_default().push(to);
            if let Some(degree) = indegree.get_mut(&to) {
                *degree = degree.saturating_add(1);
            }
        }
        let mut queue: VecDeque<NodeId> = graph
            .nodes()
            .iter()
            .map(Node::id)
            .filter(|id| indegree.get(id).copied().unwrap_or(0) == 0)
            .collect();
        let mut order = Vec::with_capacity(graph.node_count());
        while let Some(id) = queue.pop_front() {
            order.push(id);
            if let Some(next) = outgoing.get(&id) {
                for &next in next {
                    if let Some(degree) = indegree.get_mut(&next) {
                        *degree = degree.saturating_sub(1);
                        if *degree == 0 {
                            queue.push_back(next);
                        }
                    }
                }
            }
        }
        if order.len() != graph.node_count() {
            let placed: BTreeMap<NodeId, ()> = order.iter().map(|id| (*id, ())).collect();
            let cycle = graph
                .nodes()
                .iter()
                .map(Node::id)
                .filter(|id| !placed.contains_key(id))
                .collect();
            return Err(GraphError::Cycle { nodes: cycle });
        }
        Ok(Self { order })
    }

    /// The nodes in evaluation order.
    #[must_use]
    pub fn order(&self) -> &[NodeId] {
        &self.order
    }
}

/// The caller-supplied time a node may read.
///
/// The graph never reads a clock; an evaluator that needs time gets it here, as data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Env {
    /// Milliseconds since the Unix epoch, supplied by the application.
    pub now_ms: i64,
    /// The application's frame counter.
    pub frame: u64,
}

/// A node's implementation.
///
/// `inputs` is parallel to `node.inputs()`: `None` means unconnected and without a default,
/// or a producer that failed. A node writes exactly one value per output, in `out`'s order;
/// returning fewer leaves the missing outputs absent.
pub trait Evaluator {
    /// Evaluate one node.
    ///
    /// # Errors
    ///
    /// [`EvalError`] when the node cannot produce its outputs. The executor records it and
    /// continues with the independent branches.
    fn eval(
        &mut self,
        node: &Node,
        inputs: &[Option<Value>],
        env: &Env,
        out: &mut ValueSink,
    ) -> Result<(), EvalError>;

    /// Whether [`crate::memo::evaluate_memo`] may reuse this node's outputs.
    ///
    /// The memo key is the node's kind, label, parameters and input values, and it cannot see
    /// [`Env`]. A node that reads the clock or the frame counter would be frozen at its first
    /// answer, so it must return `false`; so must anything else whose result is not a function
    /// of those four things.
    ///
    /// Defaults to `false`, so an evaluator that has not considered the question keeps
    /// [`evaluate`]'s stateless behaviour instead of serving a stale value.
    fn cacheable(&self, _node: &Node) -> bool {
        false
    }
}

/// The bounded buffer a node writes its outputs into.
#[derive(Clone, Debug)]
pub struct ValueSink {
    values: Vec<Value>,
    cap: usize,
}

impl ValueSink {
    /// A sink that accepts at most `cap` values.
    #[must_use]
    pub fn new(cap: usize) -> Self {
        Self {
            values: Vec::with_capacity(cap),
            cap,
        }
    }

    /// Append one output.
    ///
    /// # Errors
    ///
    /// [`EvalError::TooManyOutputs`] when the node has more outputs than its pin list.
    pub fn push(&mut self, value: Value) -> Result<(), EvalError> {
        if self.values.len() >= self.cap {
            return Err(EvalError::TooManyOutputs { max: self.cap });
        }
        self.values.push(value);
        Ok(())
    }

    /// The outputs written so far.
    #[must_use]
    pub fn values(&self) -> &[Value] {
        &self.values
    }
}

/// Why a node could not produce its outputs.
#[derive(Clone, Debug, PartialEq)]
pub enum EvalError {
    /// An input was required and unconnected.
    MissingInput {
        /// The input pin.
        pin: PinId,
    },
    /// An input carried the wrong runtime type.
    TypeMismatch {
        /// The input pin.
        pin: PinId,
        /// The type the node expected.
        expected: PinType,
        /// The type it received.
        found: PinType,
    },
    /// A division by zero.
    DivisionByZero,
    /// A node wrote more outputs than it has pins.
    TooManyOutputs {
        /// The number of output pins.
        max: usize,
    },
    /// The evaluator does not know this kind.
    UnknownKind {
        /// The kind key.
        kind: String,
    },
    /// The graph's step budget ran out.
    Budget,
    /// An application-specific sentence.
    Custom(String),
}

impl fmt::Display for EvalError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingInput { pin } => write!(
                formatter,
                "input {} on node {} has no value",
                pin.port(),
                pin.node().get()
            ),
            Self::TypeMismatch { pin, expected, found } => write!(
                formatter,
                "input {} on node {} expected {expected:?}, got {found:?}",
                pin.port(),
                pin.node().get()
            ),
            Self::DivisionByZero => formatter.write_str("division by zero"),
            Self::TooManyOutputs { max } => {
                write!(formatter, "the node wrote more than its {max} outputs")
            }
            Self::UnknownKind { kind } => write!(formatter, "no evaluator for node kind {kind}"),
            Self::Budget => formatter.write_str("the evaluation budget ran out"),
            Self::Custom(sentence) => formatter.write_str(sentence),
        }
    }
}

impl std::error::Error for EvalError {}

/// One node's failure, with its id.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeError {
    /// The node that failed.
    pub node: NodeId,
    /// Why it failed.
    pub error: EvalError,
}

/// The step budget for one evaluation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// The most nodes the executor may visit.
    pub max_steps: u64,
}

impl Default for Budget {
    fn default() -> Self {
        Self { max_steps: 100_000 }
    }
}

/// What one evaluation produced.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Every output that was produced, by pin.
    pub values: BTreeMap<PinId, Value>,
    /// Every node that failed, in evaluation order.
    pub errors: Vec<NodeError>,
    /// How many nodes were visited.
    pub visited: usize,
    /// How many steps were spent.
    pub steps: u64,
    /// Whether the budget stopped the pass early.
    pub budget_hit: bool,
}

impl Report {
    /// The value on an output pin.
    #[must_use]
    pub fn value(&self, pin: PinId) -> Option<&Value> {
        self.values.get(&pin)
    }

    /// The first error for a node.
    #[must_use]
    pub fn error(&self, node: NodeId) -> Option<&EvalError> {
        self.errors
            .iter()
            .find(|error| error.node == node)
            .map(|error| &error.error)
    }
}

/// Run the graph through `evaluator`, in plan order, under `budget`.
///
/// # Errors
///
/// [`GraphError::Cycle`] when the graph cannot be ordered.
pub fn evaluate(
    graph: &Graph,
    plan: &Plan,
    evaluator: &mut dyn Evaluator,
    env: &Env,
    budget: Budget,
) -> Result<Report, GraphError> {
    let mut report = Report::default();
    for id in plan.order() {
        if report.steps >= budget.max_steps {
            report.budget_hit = true;
            break;
        }
        let Some(node) = graph.node(*id) else {
            continue;
        };
        let inputs: Vec<Option<Value>> = node
            .inputs()
            .iter()
            .map(|pin| match graph.input_source(pin.id) {
                Some(source) => report.values.get(&source).cloned(),
                None => pin.default.clone(),
            })
            .collect();
        let mut sink = ValueSink::new(node.outputs().len());
        match evaluator.eval(node, &inputs, env, &mut sink) {
            Ok(()) => {
                for (pin, value) in node.outputs().iter().zip(sink.values()) {
                    report.values.insert(pin.id, value.clone());
                }
            }
            Err(error) => report.errors.push(NodeError {
                node: node.id(),
                error,
            }),
        }
        report.visited += 1;
        report.steps = report.steps.saturating_add(1);
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Layout2d;

    struct Math;

    impl Evaluator for Math {
        fn eval(
            &mut self,
            node: &Node,
            inputs: &[Option<Value>],
            _env: &Env,
            out: &mut ValueSink,
        ) -> Result<(), EvalError> {
            match node.kind() {
                "number" => {
                    let value = node
                        .label()
                        .parse::<f64>()
                        .map_err(|_| EvalError::Custom("a number node needs a numeric label".to_owned()))?;
                    out.push(Value::Float(value))
                }
                "add" => {
                    let a = inputs
                        .first()
                        .and_then(Option::as_ref)
                        .and_then(Value::as_f64)
                        .ok_or(EvalError::MissingInput {
                            pin: PinId::new(node.id(), crate::PinKind::Input, 0),
                        })?;
                    let b = inputs
                        .get(1)
                        .and_then(Option::as_ref)
                        .and_then(Value::as_f64)
                        .ok_or(EvalError::MissingInput {
                            pin: PinId::new(node.id(), crate::PinKind::Input, 1),
                        })?;
                    out.push(Value::Float(a + b))
                }
                "sink" => Ok(()),
                other => Err(EvalError::UnknownKind {
                    kind: other.to_owned(),
                }),
            }
        }
    }

    fn graph() -> (Graph, NodeId) {
        let mut graph = Graph::new();
        let a = graph
            .add_node("number", "2", Layout2d::default(), &[], &[PinType::Float])
            .expect("a");
        let b = graph
            .add_node("number", "3", Layout2d::default(), &[], &[PinType::Float])
            .expect("b");
        let add = graph
            .add_node(
                "add",
                "+",
                Layout2d::default(),
                &[PinType::Float, PinType::Float],
                &[PinType::Float],
            )
            .expect("add");
        let sink = graph
            .add_node("sink", "sink", Layout2d::default(), &[PinType::Float], &[])
            .expect("sink");
        graph
            .connect(
                graph.node(a).expect("a").outputs()[0].id,
                graph.node(add).expect("add").inputs()[0].id,
            )
            .expect("a to add");
        graph
            .connect(
                graph.node(b).expect("b").outputs()[0].id,
                graph.node(add).expect("add").inputs()[1].id,
            )
            .expect("b to add");
        graph
            .connect(
                graph.node(add).expect("add").outputs()[0].id,
                graph.node(sink).expect("sink").inputs()[0].id,
            )
            .expect("add to sink");
        (graph, add)
    }

    #[test]
    fn a_plan_orders_a_chain() {
        let (graph, add) = graph();
        let sink = graph.nodes().last().expect("sink").id();
        let plan = Plan::build(&graph).expect("plan");
        let order = plan.order();
        assert_eq!(order.len(), 4);
        let add_at = order.iter().position(|id| *id == add).expect("add");
        let sink_at = order.iter().position(|id| *id == sink).expect("sink");
        assert!(add_at < sink_at);
    }

    #[test]
    fn a_chain_produces_the_sum() {
        let (graph, add) = graph();
        let plan = Plan::build(&graph).expect("plan");
        let mut evaluator = Math;
        let report =
            evaluate(&graph, &plan, &mut evaluator, &Env::default(), Budget::default()).expect("evaluation");
        assert_eq!(report.errors, []);
        assert_eq!(report.visited, 4);
        assert_eq!(
            report.value(graph.node(add).expect("add").outputs()[0].id),
            Some(&Value::Float(5.0))
        );
    }

    #[test]
    fn an_unconnected_input_uses_its_spec_default() {
        use crate::spec::{DefaultValue, NodeSpec, PinSpec};
        const DEFAULTS: &[PinSpec] = &[
            PinSpec::with_default("a", PinType::Float, DefaultValue::Float(2.0)),
            PinSpec::with_default("b", PinType::Float, DefaultValue::Float(3.0)),
        ];
        const OUT: &[PinSpec] = &[PinSpec::new("sum", PinType::Float)];
        const SPEC: NodeSpec = NodeSpec::new("add", "Add", "Math", DEFAULTS, OUT, &[]);
        let mut graph = Graph::new();
        graph
            .add_spec(&SPEC, Layout2d::default())
            .expect("the spec graph");
        let plan = Plan::build(&graph).expect("plan");
        let mut evaluator = Math;
        let report =
            evaluate(&graph, &plan, &mut evaluator, &Env::default(), Budget::default()).expect("evaluation");
        assert_eq!(report.errors, []);
        assert_eq!(
            report.value(graph.nodes()[0].outputs()[0].id),
            Some(&Value::Float(5.0))
        );
    }

    #[test]
    fn a_missing_input_is_an_error_not_a_panic() {
        let mut graph = Graph::new();
        let add = graph
            .add_node(
                "add",
                "+",
                Layout2d::default(),
                &[PinType::Float, PinType::Float],
                &[PinType::Float],
            )
            .expect("add");
        let plan = Plan::build(&graph).expect("plan");
        let mut evaluator = Math;
        let report =
            evaluate(&graph, &plan, &mut evaluator, &Env::default(), Budget::default()).expect("evaluation");
        assert_eq!(report.visited, 1);
        assert_eq!(report.errors.len(), 1);
        assert!(matches!(report.error(add), Some(EvalError::MissingInput { .. })));
    }

    #[test]
    fn the_budget_stops_the_pass() {
        let (graph, _) = graph();
        let plan = Plan::build(&graph).expect("plan");
        let mut evaluator = Math;
        let report = evaluate(
            &graph,
            &plan,
            &mut evaluator,
            &Env::default(),
            Budget { max_steps: 0 },
        )
        .expect("evaluation");
        assert!(report.budget_hit);
        assert_eq!(report.visited, 0);
    }

    #[test]
    fn a_node_that_writes_too_many_outputs_is_recorded() {
        let mut graph = Graph::new();
        graph
            .add_node("greedy", "greedy", Layout2d::default(), &[], &[])
            .expect("node");
        let plan = Plan::build(&graph).expect("plan");
        struct Greedy;
        impl Evaluator for Greedy {
            fn eval(
                &mut self,
                _node: &Node,
                _inputs: &[Option<Value>],
                _env: &Env,
                out: &mut ValueSink,
            ) -> Result<(), EvalError> {
                out.push(Value::Int(1))
            }
        }
        let report =
            evaluate(&graph, &plan, &mut Greedy, &Env::default(), Budget::default()).expect("evaluation");
        assert!(matches!(
            report.errors.first().map(|error| &error.error),
            Some(EvalError::TooManyOutputs { max: 0 })
        ));
    }
}
