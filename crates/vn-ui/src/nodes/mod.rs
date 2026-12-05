//! The node canvas: transform, layout, hit test, painting, and the editor's gestures.
//!
//! A graph is a program written as a picture, and this module is the picture. It is the kit's
//! first canvas, and it is written to four rules:
//!
//! - **It owns no graph.** The application holds [`vn_graph::Graph`]; [`show`] borrows it for
//!   the call, edits it through its own API, and returns [`GraphChange`] so the application
//!   knows whether its plan and its values are stale. There is no second model to disagree.
//! - **Geometry is a function, not a measure.** [`node_rect`], [`pin_pos`] and [`hit_test`] are
//!   pure and need no egui context, so the rules a click follows are tested without a window.
//! - **The paint pass is bounded.** A node outside the visible rectangle is skipped before any
//!   text is looked up, text is cached by `(text, size, colour)` and the grid is capped at
//!   [`paint::MAX_GRID_DOTS`] dots. A still frame lays out no text at all.
//! - **The picture is not the only interface.** [`outline`] is a focusable list of every node,
//!   [`palette`] creates nodes with a keyboard and a click, and [`inspector`] edits a node's
//!   fields. A screen reader can operate a graph through them.
//!
//! What is not here: no file, no socket, no thread, no clock, and no `unsafe`. The document is
//! [`vn_graph::GraphFile`]; persisting it is the application's `JsonFile`, not the canvas's.
//!
//! # The one entry point
//!
//! ```no_run
//! # use vn_graph::{Graph, NodeRegistry, NodeSpec};
//! # use vn_ui::nodes::{CanvasState, CanvasStyle, show};
//! # fn page(ui: &mut egui::Ui, graph: &mut Graph) {
//! let mut state = CanvasState::new();
//! let registry = NodeRegistry::new(&[]);
//! let style = CanvasStyle::from_context(ui.ctx());
//! let response = show(ui, graph, &mut state, &registry, &style);
//! if response.change.topology {
//!     // the plan is stale: rebuild it before the next evaluation
//! }
//! # }
//! ```

pub mod interact;
pub mod layout;
pub mod paint;
pub mod panels;
pub mod state;
pub mod style;
pub mod transform;
pub mod undo;

pub use interact::{CanvasResponse, show, show_with_report};
pub use layout::{Hit, distance_to_wire, graph_bounds, hit_test, node_rect, node_size, pin_pos};
pub use panels::{inspector, outline, palette, pin_types};
pub use state::{CanvasState, GraphChange, Scratch};
pub use style::{CanvasStyle, Metrics};
pub use transform::Transform;
pub use undo::{Command, History};
