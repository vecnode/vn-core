//! The headless dataflow graph of the `vn-*` suite.
//!
//! A graph is a program written as a picture: a **node** is a function, a **pin** is a typed
//! argument or result, and a **link** is a wire from an output pin to an input pin. This
//! crate owns the model, the plan and the executor; it does not draw. `vn-ui::nodes` draws,
//! and an application supplies the evaluator its nodes mean.
//!
//! Three properties are deliberate:
//!
//! - **Pure.** No egui, no file, no clock, no thread. Every edit is a value in, a value out,
//!   and a graph can be built and checked in a test with no window.
//! - **Deterministic.** Nodes and links live in insertion order, ids are numbers, and the
//!   maps are [`std::collections::BTreeMap`], so two runs over the same graph visit the same
//!   things in the same order.
//! - **Bounded.** [`Limits`] caps nodes, links and pins; an id that runs out is an error, not
//!   a panic. A wire that would create a cycle is refused with the nodes in the cycle.
//!
//! With the `file` feature (on by default) the crate also owns the document format:
//! [`GraphFile`] is the versioned wire shape, [`Graph::to_file`] writes it and
//! [`GraphFile::into_graph`] checks every id, link and limit before it builds a graph. Turn
//! the feature off to keep `serde` out of a build that only needs the model.
#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod error;
pub mod eval;
#[cfg(feature = "file")]
pub mod file;
pub mod ids;
pub mod limits;
pub mod memo;
pub mod model;
pub mod pin;
pub mod spec;
pub mod value;

pub use error::{GraphError, LimitKind};
pub use eval::{Budget, Env, EvalError, Evaluator, NodeError, Plan, Report, ValueSink, evaluate};
#[cfg(feature = "file")]
pub use file::{
    FileError, FileLimit, FilePart, FloatFile, GraphFile, LinkFile, NodeFile, ParamFile, PinAddrFile,
    PinFile, PinSideFile, PinTypeFile, SCHEMA, ValueFile,
};
pub use ids::{LinkId, NodeId, PinId, PinKind};
pub use limits::Limits;
pub use memo::{Memo, evaluate_memo};
pub use model::{Graph, Layout2d, Link, Node, RemovedNode};
pub use pin::{Pin, PinType};
pub use spec::{DefaultValue, NodeRegistry, NodeSpec, ParamSpec, PinSpec};
pub use value::{Params, Value};
