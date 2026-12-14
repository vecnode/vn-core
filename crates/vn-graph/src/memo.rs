//! A memoised evaluation: a second pass re-runs only the nodes whose inputs changed.
//!
//! [`crate::eval::evaluate`] is stateless: it visits every node in plan order, every pass.
//! That is the right default for a one-shot run and the wrong one for a canvas, which
//! re-evaluates on every edit and every frame. [`evaluate_memo`] keeps one entry per node —
//! the key it last ran with and the outputs it produced — and reuses that entry when the key
//! is unchanged.
//!
//! The key is the node's kind, label, parameters and input values, compared by equality
//! rather than by a hash: a hash collision would reuse a value the node never produced, and
//! no speed-up is worth a wrong answer. Values are bounded by the graph, because there is at
//! most one entry per node.
//!
//! **Caching is opt-in.** The key cannot see [`Env`], so a node that reads the clock or the
//! frame counter must not be cached. An evaluator says so per node by returning `false` from
//! [`Evaluator::cacheable`]; the default is `false`, which makes [`evaluate_memo`] behave
//! exactly like [`crate::eval::evaluate`] for an evaluator that has not opted in.
//!
//! ```ignore
//! let plan = Plan::build(&graph)?;
//! let mut memo = Memo::new();
//! let first = evaluate_memo(&graph, &plan, &mut app, &env, Budget::default(), &mut memo)?;
//! let second = evaluate_memo(&graph, &plan, &mut app, &env, Budget::default(), &mut memo)?;
//! assert_eq!(memo.hits(), graph.node_count() as u64); // nothing ran twice
//! ```

use std::collections::BTreeMap;

use crate::Plan;
use crate::error::GraphError;
use crate::eval::{Budget, Env, Evaluator, NodeError, Report, ValueSink};
use crate::ids::NodeId;
#[cfg(test)]
use crate::ids::PinId;
use crate::model::{Graph, Node};
use crate::value::{Params, Value};

/// The key a node last ran with, and the outputs it produced.
#[derive(Clone, Debug, PartialEq)]
struct Entry {
    kind: String,
    label: String,
    params: Params,
    inputs: Vec<Option<Value>>,
    outputs: Vec<Value>,
}

impl Entry {
    /// Whether this entry was produced by the same function over the same values.
    ///
    /// `outputs.len()` is part of the test because a pin list is fixed when the node is
    /// created: an entry from another shape can only be a stale one, never a match.
    fn matches(&self, node: &Node, inputs: &[Option<Value>]) -> bool {
        self.outputs.len() == node.outputs().len()
            && self.kind == node.kind()
            && self.label == node.label()
            && &self.params == node.params()
            && self.inputs.as_slice() == inputs
    }
}

/// The per-node outputs of the last pass, kept for the next one.
///
/// One instance belongs to one graph. [`Memo::clear`] forgets everything; a node that is
/// removed from the graph is pruned on the next [`evaluate_memo`], so the map cannot outgrow
/// the graph it describes.
#[derive(Clone, Debug, Default)]
pub struct Memo {
    entries: BTreeMap<NodeId, Entry>,
    hits: u64,
    runs: u64,
}

impl Memo {
    /// An empty memo.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// How many nodes were served from the memo across every pass.
    #[must_use]
    pub fn hits(&self) -> u64 {
        self.hits
    }

    /// How many nodes actually ran across every pass.
    #[must_use]
    pub fn runs(&self) -> u64 {
        self.runs
    }

    /// How many nodes are remembered.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether nothing is remembered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Forget one node's outputs, so the next pass runs it.
    ///
    /// Returns whether the node was remembered.
    pub fn forget(&mut self, node: NodeId) -> bool {
        self.entries.remove(&node).is_some()
    }

    /// Forget every node.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Run the graph like [`crate::eval::evaluate`], reusing the nodes that did not change.
///
/// A node is reused when its evaluator opted in with [`Evaluator::cacheable`] and its kind,
/// label, parameters and input values equal the ones it last ran with. Everything else —
/// the plan order, the budget, the failure policy and the shape of the report — is the same
/// as [`crate::eval::evaluate`], so a caller can switch between them without changing what
/// it draws.
///
/// # Errors
///
/// [`GraphError::Cycle`] when the graph cannot be ordered.
pub fn evaluate_memo(
    graph: &Graph,
    plan: &Plan,
    evaluator: &mut dyn Evaluator,
    env: &Env,
    budget: Budget,
    memo: &mut Memo,
) -> Result<Report, GraphError> {
    memo.entries.retain(|id, _| graph.node(*id).is_some());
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
        let cacheable = evaluator.cacheable(node);

        if cacheable
            && let Some(entry) = memo.entries.get(id)
            && entry.matches(node, &inputs)
        {
            for (pin, value) in node.outputs().iter().zip(&entry.outputs) {
                report.values.insert(pin.id, value.clone());
            }
            memo.hits = memo.hits.saturating_add(1);
            report.visited += 1;
            report.steps = report.steps.saturating_add(1);
            continue;
        }

        let mut sink = ValueSink::new(node.outputs().len());
        match evaluator.eval(node, &inputs, env, &mut sink) {
            Ok(()) => {
                for (pin, value) in node.outputs().iter().zip(sink.values()) {
                    report.values.insert(pin.id, value.clone());
                }
                // The values are cloned once, here: a cached node would otherwise re-run on
                // the next pass and the memo would never pay for itself.
                if cacheable {
                    memo.entries.insert(
                        *id,
                        Entry {
                            kind: node.kind().to_owned(),
                            label: node.label().to_owned(),
                            params: node.params().clone(),
                            inputs,
                            outputs: sink.values().to_vec(),
                        },
                    );
                    memo.runs = memo.runs.saturating_add(1);
                }
            }
            Err(error) => {
                // A failure is not remembered: it may be transient (a provider that is down,
                // a budget that was too small) and the next pass is the caller's retry.
                memo.entries.remove(id);
                report.errors.push(NodeError {
                    node: node.id(),
                    error,
                });
                if cacheable {
                    memo.runs = memo.runs.saturating_add(1);
                }
            }
        }
        report.visited += 1;
        report.steps = report.steps.saturating_add(1);
    }
    Ok(report)
}

/// The output pin a node writes its first value to.
///
/// Used by the tests to name a value without repeating the pin arithmetic.
#[cfg(test)]
fn out(node: &Node, index: usize) -> PinId {
    node.outputs()[index].id
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Layout2d;
    use crate::pin::PinType;
    use crate::value::Value;
    use std::collections::BTreeMap;

    use crate::eval::EvalError;
    use crate::spec::DefaultValue;

    /// An evaluator that counts how often each node ran and can read the clock on demand.
    #[derive(Default)]
    struct Counting {
        runs: BTreeMap<NodeId, u64>,
        fail_once: bool,
    }

    impl Counting {
        fn count(&self, node: NodeId) -> u64 {
            self.runs.get(&node).copied().unwrap_or(0)
        }

        fn total(&self) -> u64 {
            self.runs.values().sum()
        }
    }

    impl Evaluator for Counting {
        fn eval(
            &mut self,
            node: &Node,
            inputs: &[Option<Value>],
            env: &Env,
            out: &mut ValueSink,
        ) -> Result<(), EvalError> {
            *self.runs.entry(node.id()).or_default() += 1;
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
                "clock" => out.push(Value::Float(env.now_ms as f64)),
                "bad" if self.fail_once => {
                    self.fail_once = false;
                    Err(EvalError::Custom("not this time".to_owned()))
                }
                "bad" => out.push(Value::Float(1.0)),
                "sink" => Ok(()),
                other => Err(EvalError::UnknownKind {
                    kind: other.to_owned(),
                }),
            }
        }

        fn cacheable(&self, node: &Node) -> bool {
            // The clock is the one kind whose value is not a function of its node and inputs.
            node.kind() != "clock"
        }
    }

    /// number(2) + number(3) -> sink
    fn graph() -> (Graph, NodeId, NodeId, NodeId) {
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
        (graph, a, b, add)
    }

    fn run(graph: &Graph, evaluator: &mut Counting, memo: &mut Memo) -> Report {
        let plan = Plan::build(graph).expect("plan");
        evaluate_memo(graph, &plan, evaluator, &Env::default(), Budget::default(), memo).expect("evaluation")
    }

    #[test]
    fn a_second_pass_runs_nothing() {
        let (graph, _, _, add) = graph();
        let mut evaluator = Counting::default();
        let mut memo = Memo::new();
        let first = run(&graph, &mut evaluator, &mut memo);
        assert_eq!(evaluator.total(), 4);
        assert_eq!(memo.runs(), 4);
        assert_eq!(memo.hits(), 0);

        let second = run(&graph, &mut evaluator, &mut memo);
        assert_eq!(evaluator.total(), 4, "nothing may run again");
        assert_eq!(memo.hits(), 4);
        assert_eq!(first.values, second.values);
        assert_eq!(
            second.value(graph.node(add).expect("add").outputs()[0].id),
            Some(&Value::Float(5.0))
        );
    }

    #[test]
    fn a_changed_parameter_re_runs_only_its_branch() {
        let (mut graph, a, b, add) = graph();
        let mut evaluator = Counting::default();
        let mut memo = Memo::new();
        run(&graph, &mut evaluator, &mut memo);
        assert_eq!(evaluator.total(), 4);

        graph.set_label(a, "10").expect("relabel");
        let report = run(&graph, &mut evaluator, &mut memo);

        assert_eq!(evaluator.count(a), 2, "the edited node re-ran");
        assert_eq!(evaluator.count(b), 1, "the sibling branch was reused");
        assert_eq!(evaluator.count(add), 2, "its consumer re-ran");
        assert_eq!(
            report.value(graph.node(add).expect("add").outputs()[0].id),
            Some(&Value::Float(13.0))
        );
        assert_eq!(memo.hits(), 1);
    }

    #[test]
    fn a_changed_link_re_runs_the_consumer() {
        let (mut graph, a, b, add) = graph();
        let mut evaluator = Counting::default();
        let mut memo = Memo::new();
        run(&graph, &mut evaluator, &mut memo);

        let to = graph.node(add).expect("add").inputs()[1].id;
        let link = graph
            .links()
            .iter()
            .find(|link| link.to == to)
            .expect("the second input's link")
            .id;
        graph.disconnect_link(link).expect("disconnect");
        graph
            .connect(graph.node(a).expect("a").outputs()[0].id, to)
            .expect("a to add");
        run(&graph, &mut evaluator, &mut memo);

        assert_eq!(evaluator.count(add), 2, "the rewired node re-ran");
        assert_eq!(
            evaluator.count(b),
            1,
            "the branch that lost its consumer was reused"
        );
    }

    #[test]
    fn a_failure_is_not_remembered() {
        let mut graph = Graph::new();
        let bad = graph
            .add_node("bad", "bad", Layout2d::default(), &[], &[PinType::Float])
            .expect("bad");
        let mut evaluator = Counting {
            fail_once: true,
            ..Counting::default()
        };
        let mut memo = Memo::new();

        let first = run(&graph, &mut evaluator, &mut memo);
        assert_eq!(first.errors.len(), 1);
        assert_eq!(memo.len(), 0, "a failure leaves no entry");

        let second = run(&graph, &mut evaluator, &mut memo);
        assert_eq!(evaluator.count(bad), 2, "the retry ran");
        assert_eq!(second.errors, []);
        assert_eq!(memo.len(), 1);
    }

    #[test]
    fn a_node_that_reads_the_clock_is_never_cached() {
        let mut graph = Graph::new();
        let clock = graph
            .add_node("clock", "now", Layout2d::default(), &[], &[PinType::Float])
            .expect("clock");
        let add = graph
            .add_node(
                "add",
                "+",
                Layout2d::default(),
                &[PinType::Float, PinType::Float],
                &[PinType::Float],
            )
            .expect("add");
        graph
            .connect(
                graph.node(clock).expect("clock").outputs()[0].id,
                graph.node(add).expect("add").inputs()[0].id,
            )
            .expect("clock to add");
        graph
            .connect(
                graph.node(clock).expect("clock").outputs()[0].id,
                graph.node(add).expect("add").inputs()[1].id,
            )
            .expect("clock to add again");

        let mut evaluator = Counting::default();
        let mut memo = Memo::new();
        let plan = Plan::build(&graph).expect("plan");
        let env = Env { now_ms: 1, frame: 1 };
        evaluate_memo(&graph, &plan, &mut evaluator, &env, Budget::default(), &mut memo).expect("first");
        assert_eq!(evaluator.count(clock), 1);
        assert_eq!(evaluator.count(add), 1);

        // Same inputs, same clock: the consumer is a hit even though the clock re-ran.
        evaluate_memo(&graph, &plan, &mut evaluator, &env, Budget::default(), &mut memo).expect("second");
        assert_eq!(evaluator.count(clock), 2, "the clock is always asked");
        assert_eq!(evaluator.count(add), 1, "its value did not change");

        // A new clock reading reaches the consumer.
        let later = Env { now_ms: 2, frame: 2 };
        evaluate_memo(
            &graph,
            &plan,
            &mut evaluator,
            &later,
            Budget::default(),
            &mut memo,
        )
        .expect("third");
        assert_eq!(evaluator.count(add), 2);
    }

    #[test]
    fn a_removed_node_is_pruned() {
        let (mut graph, _, _, _) = graph();
        let mut evaluator = Counting::default();
        let mut memo = Memo::new();
        run(&graph, &mut evaluator, &mut memo);
        assert_eq!(memo.len(), 4);

        let sink = graph.nodes().last().expect("sink").id();
        graph.remove_node(sink).expect("remove");
        run(&graph, &mut evaluator, &mut memo);
        assert_eq!(memo.len(), 3);
    }

    #[test]
    fn clearing_the_memo_runs_every_node_again() {
        let (graph, _, _, _) = graph();
        let mut evaluator = Counting::default();
        let mut memo = Memo::new();
        run(&graph, &mut evaluator, &mut memo);
        memo.clear();
        assert!(memo.is_empty());
        run(&graph, &mut evaluator, &mut memo);
        assert_eq!(evaluator.total(), 8);
    }

    #[test]
    fn an_evaluator_that_never_opts_in_behaves_like_evaluate() {
        struct Never;
        impl Evaluator for Never {
            fn eval(
                &mut self,
                _node: &Node,
                _inputs: &[Option<Value>],
                _env: &Env,
                _out: &mut ValueSink,
            ) -> Result<(), EvalError> {
                Ok(())
            }
        }
        let (graph, _, _, _) = graph();
        let plan = Plan::build(&graph).expect("plan");
        let mut memo = Memo::new();
        let mut evaluator = Never;
        let report = evaluate_memo(
            &graph,
            &plan,
            &mut evaluator,
            &Env::default(),
            Budget::default(),
            &mut memo,
        )
        .expect("evaluation");
        assert_eq!(report.visited, 4);
        assert_eq!(memo.len(), 0);
        assert_eq!(memo.hits(), 0);
    }

    #[test]
    fn the_budget_still_stops_the_pass() {
        let (graph, _, _, _) = graph();
        let plan = Plan::build(&graph).expect("plan");
        let mut evaluator = Counting::default();
        let mut memo = Memo::new();
        let report = evaluate_memo(
            &graph,
            &plan,
            &mut evaluator,
            &Env::default(),
            Budget { max_steps: 0 },
            &mut memo,
        )
        .expect("evaluation");
        assert!(report.budget_hit);
        assert_eq!(report.visited, 0);
    }

    #[test]
    fn an_unconnected_input_does_not_leave_a_stale_entry() {
        // `add` with both inputs unconnected has no defaults and fails; the point is that a
        // failure is re-tried and that `None` is compared rather than skipped.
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
        let mut evaluator = Counting::default();
        let mut memo = Memo::new();
        let first = run(&graph, &mut evaluator, &mut memo);
        assert_eq!(first.errors.len(), 1);
        let second = run(&graph, &mut evaluator, &mut memo);
        assert_eq!(evaluator.count(add), 2, "no entry was stored for a failure");
        assert_eq!(second.errors.len(), 1);
    }

    #[test]
    fn a_default_on_the_pin_is_read_once_and_kept() {
        use crate::spec::{NodeSpec, PinSpec};
        const IN: &[PinSpec] = &[
            PinSpec::with_default("a", PinType::Float, DefaultValue::Float(20.0)),
            PinSpec::with_default("b", PinType::Float, DefaultValue::Float(22.0)),
        ];
        const OUT: &[PinSpec] = &[PinSpec::new("sum", PinType::Float)];
        const SPEC: NodeSpec = NodeSpec::new("add", "Add", "Math", IN, OUT, &[]);
        let mut graph = Graph::new();
        graph
            .add_spec(&SPEC, Layout2d::default())
            .expect("the spec graph");
        let mut evaluator = Counting::default();
        let mut memo = Memo::new();
        let report = run(&graph, &mut evaluator, &mut memo);
        assert_eq!(
            report.value(out(graph.nodes().first().expect("node"), 0)),
            Some(&Value::Float(42.0))
        );
        run(&graph, &mut evaluator, &mut memo);
        assert_eq!(evaluator.total(), 1);
    }
}
