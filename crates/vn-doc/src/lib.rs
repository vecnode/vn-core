//! The suite's document engine: Markdown in, pages of placed words out.
//!
//! Three layers, and only the last one knows what a page is:
//!
//! - [`model`] turns Markdown into blocks: paragraphs, headings, lists, tables;
//! - [`layout`] places those blocks on pages, measuring through a [`layout::Metrics`] the
//!   caller supplies, so the engine never needs a font file to break a line;
//! - [`template`] and [`options`](ConvertOptions) are the choices a person makes, as data.
//!
//! Nothing here reads a file, looks at a clock or opens a socket: the pure half of the
//! engine is measurable in a test, and the preview in an application draws the same
//! [`layout::Layout`] the writer will turn into bytes. The PDF writer and the bundled faces
//! join this crate in 0.4.0.

#![warn(missing_docs)]
#![forbid(unsafe_code)]
#![allow(unreachable_pub)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod options;
mod template;

pub mod layout;
pub mod model;
pub mod specimen;

pub use options::{ConvertOptions, LinkColour, Paper, TextAlign};
pub use template::{Flow, Frame, Palette, Spec, Template, Typeface, hex_rgb};
