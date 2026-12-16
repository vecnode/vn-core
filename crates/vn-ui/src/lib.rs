//! The suite's interface kit, in egui.
//!
//! This crate draws; it does not own a window and it does not read the machine. That
//! boundary is what makes it testable in a headless `Context` and reusable by any host —
//! and it is enforced: `xtask audit` refuses `std::fs`, `std::process`, `std::net` or a
//! blocking sleep anywhere under `crates/vn-ui`.
//!
//! What a downstream application supplies is a [`theme::Brand`]: a name, a tagline, an
//! accent family, a mark and a geometry. Everything else — the 30-token palette, the type
//! scale, the widget vocabulary, the icon set, the fonts, the modal surface, the charts and
//! the node canvas — is here and identical across the suite.
//!
//! The node canvas (`nodes`, behind the `nodes` feature) is the exception to "the kit draws
//! data the application owns": it edits the graph it is given, which is why it borrows a
//! `vn_graph::Graph` for one call rather than storing one. It still does no I/O: the document
//! is the application's `JsonFile`. The audio views (`audio`, behind the `audio` feature) are
//! the other optional family: pure waveform, filter, envelope, scope, sequencer, matrix and
//! meter drawings for an instrument page, driven by the caller's parameter values and samples.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

#[cfg(feature = "audio")]
pub mod audio;
pub mod brand;
pub mod chart;
pub mod code;
#[cfg(feature = "document")]
pub mod document;
pub mod fonts;
pub mod icons;
pub mod labels;
#[cfg(feature = "markdown")]
pub mod markdown;
pub mod modal;
#[cfg(feature = "nodes")]
pub mod nodes;
pub mod screen;
pub mod theme;
pub mod widgets;

pub use brand::tile_inline;
pub use screen::Screen;
pub use theme::{Accent, Brand, Geometry, Mark, Palette};
