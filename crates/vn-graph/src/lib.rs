//! The headless dataflow graph of the `vn-*` suite.
//!
//! A graph is a program written as a picture: a **node** is a function, a **pin** is a typed
//! argument or result, and a **link** is a wire from an output pin to an input pin. This
//! crate owns the model and the edits; it does not draw, schedule or evaluate. Those live
//! above it: `vn-ui::nodes` draws, and an application supplies the evaluator its nodes mean.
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
//! The evaluator and the file format are the next layer; this crate owns the model the canvas
//! edits and the plan will run.
#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod error;
pub mod ids;
pub mod limits;
pub mod model;
pub mod pin;

pub use error::{GraphError, LimitKind};
pub use ids::{LinkId, NodeId, PinId};
pub use limits::Limits;
pub use model::{Graph, Layout2d, Link, Node, RemovedNode};
pub use pin::{Pin, PinKind, PinType};
