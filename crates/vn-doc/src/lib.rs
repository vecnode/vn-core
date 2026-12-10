//! The suite's document engine: Markdown in, pages of placed words out, a PDF on request.
//!
//! Four layers, and only the last two know what a page is:
//!
//! - [`model`] turns Markdown into blocks: paragraphs, headings, lists, tables;
//! - [`layout`] places those blocks on pages, measuring through a [`layout::Metrics`] the
//!   caller supplies, so the engine never needs a font file to break a line;
//! - [`font`] is the three bundled faces, read from their own tables: the one [`Metrics`]
//!   the suite ships, and the bytes the writer embeds;
//! - [`pdf`] is the writer: a laid-out document becomes a linear PDF with one object table,
//!   selectable text, bookmarks and clickable links.
//!
//! [`convert`] assembles the book — the cover, the contents page, the page numbers, the
//! running header — from parts the caller has already read and measured. That split is the
//! purity boundary: the disk work is an application's, the decisions are this crate's.
//!
//! Nothing here reads a file, looks at a clock or opens a socket, so the whole engine is
//! measurable in a test, and the preview in an application draws the same [`layout::Layout`]
//! the writer turns into bytes.
//!
//! [`Metrics`]: layout::Metrics

#![warn(missing_docs)]
#![forbid(unsafe_code)]
#![allow(unreachable_pub)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod options;
mod template;

/// Reading BibTeX: the entries a `.bib` file holds, without I/O and without a dependency.
pub mod bib;
pub mod convert;
pub mod font;
pub mod layout;
pub mod model;
pub mod outline;
pub mod pdf;
pub mod preview;
pub mod specimen;

pub use options::{ConvertOptions, LinkColour, Orientation, Paper, TextAlign};
pub use template::{Flow, Frame, Palette, Spec, Template, Typeface, hex_rgb};
