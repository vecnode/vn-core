//! A bounded, pure-Rust reader for the text of a PDF.
//!
//! This is not a PDF library. It answers one question — *what does this document say, and
//! roughly where does it say it* — and says so when it cannot. The scope is deliberate:
//! no renderer, no forms, no annotations, no JavaScript, no colours. A caller that needs
//! those needs a different program.
//!
//! What it does:
//!
//! - scans the object graph (`N 0 obj << … >> stream … endstream`) without an xref table,
//!   so a file with a broken xref still reads;
//! - opens object streams (`/ObjStm`) and follows the cross-reference stream/`/Prev` chain
//!   to find a document whose catalog is itself compressed;
//! - walks the page tree with inherited `/Resources` and `/MediaBox`;
//! - inflates `FlateDecode` streams through `miniz_oxide`, **with a hard output limit**;
//! - reads content streams (`Tf`, `TL`, `Td`, `TD`, `Tm`, `T*`, `Tj`, `TJ`, `'`, `"`,
//!   `q`/`Q`/`cm`) into positioned runs;
//! - decodes text through `/ToUnicode` (bfchar/bfrange) when present, otherwise the font's
//!   `/Encoding` — WinAnsi, MacRoman or Standard, with a `/Differences` array of glyph
//!   names — and refuses to invent characters for a two-byte font with no map;
//! - turns runs sharing a baseline into rows, which is what makes a positioned form
//!   readable.
//!
//! Everything it does not do is **reported**, never guessed: a [`Problem`] is a fact about
//! the document, and a partial [`Document`] that says which pages and fonts failed is more
//! useful than an all-or-nothing error. A [`PdfError`] is reserved for the cases where
//! there is no document to return at all, or where continuing would exceed a budget.
//!
//! # The limits are the contract
//!
//! A PDF is attacker-controlled input. The finance parser this crate grew out of inflated
//! streams with no limit at all, so a few kilobytes could become gigabytes — a
//! decompression bomb. Here every budget in [`Limits`] is enforced *while reading*:
//!
//! ```text
//! file bytes → object headers → values inside objects → inflated bytes
//!            → pages → page-tree depth → extracted text
//! ```
//!
//! `load` returns [`PdfError::LimitExceeded`] when a budget that protects the process is
//! crossed (the file, the object count, the inflated total); a budget about the *result*
//! (pages, text) truncates and adds a [`Problem`], because half a document is still a
//! document.
//!
//! # Example
//!
//! ```no_run
//! let bytes = std::fs::read("invoice.pdf")?;
//! let document = vn_pdf::extract_text(&bytes)?;
//! for page in &document.pages {
//!     println!("page {}: {}", page.number, page.text);
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod cmap;
mod content;
mod document;
mod encoding;
mod filter;
pub mod layout;
mod object;

use std::fmt;

pub use layout::rows;

/// What a document may spend before the reader refuses or truncates.
///
/// The defaults are sized for the documents the suite imports: a form, a receipt, a
/// statement. A caller that trusts its own files can raise them; a caller reading a
/// download should lower them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// The largest file that will be looked at at all.
    pub max_file_bytes: usize,
    /// How many `N 0 obj` headers may be read.
    pub max_objects: usize,
    /// How many values may be parsed inside objects, so a dictionary of dictionaries
    /// cannot become the real size of the document.
    pub max_values: usize,
    /// How deep the page tree may nest before it is treated as damaged.
    pub max_page_depth: usize,
    /// How many pages will be returned.
    pub max_pages: usize,
    /// How many bytes all streams together may inflate to.
    pub max_inflate_bytes: usize,
    /// How many bytes of text will be collected.
    pub max_text_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_file_bytes: 64 * 1024 * 1024,
            max_objects: 100_000,
            max_values: 1_000_000,
            max_page_depth: 32,
            max_pages: 2_000,
            max_inflate_bytes: 256 * 1024 * 1024,
            max_text_bytes: 16 * 1024 * 1024,
        }
    }
}

impl Limits {
    /// The defaults, spelled out at the call site.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

/// One run of text, with where the content stream placed it.
#[derive(Debug, Clone, PartialEq)]
pub struct TextItem {
    /// Horizontal position, in the page's own units.
    pub x: f32,
    /// Vertical position, measured up from the page's origin.
    pub y: f32,
    /// The type size it was shown at.
    pub size: f32,
    /// The font resource name the stream selected, for a caller that wants to know.
    pub font: String,
    /// What it says.
    pub text: String,
}

/// One page.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    /// One-based page number, as a person counts pages.
    pub number: u32,
    /// The page width from `/MediaBox`, or A4's when the page does not say.
    pub width: f32,
    /// The page height from `/MediaBox`, or A4's when the page does not say.
    pub height: f32,
    /// Every positioned run on the page.
    pub items: Vec<TextItem>,
    /// The rows those runs assemble into, joined with `\n`.
    pub text: String,
}

/// The document's own description of itself, when it has one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Metadata {
    /// `/Title`, decoded.
    pub title: Option<String>,
    /// `/Author`, decoded.
    pub author: Option<String>,
    /// `/Producer`, decoded.
    pub producer: Option<String>,
}

/// Something the document has or does that the reader could not use.
///
/// A problem is data, not a string: a caller can decide which ones to show, translate
/// them with [`Problem::sentence`], or count them. The document that produced a problem
/// is still returned, with whatever text could be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// A stream uses a filter this reader does not decode.
    UnsupportedFilter(String),
    /// An object stream (`/ObjStm`) could not be read, so the objects it holds are
    /// missing. The number is the object stream's own number.
    ObjectStream(u32),
    /// A two-byte font has no `/ToUnicode` map, so its glyph ids were not turned into
    /// characters. The name is the font's resource name.
    MissingToUnicode(String),
    /// Content selected a font the page does not declare.
    MissingFont(String),
    /// A content stream could not be inflated.
    UndecodableStream,
    /// The page tree could not be read; objects marked `/Type /Page` were used instead.
    NoPageTree,
    /// The page tree nests deeper than [`Limits::max_page_depth`].
    PageDepth,
    /// The document has more pages than [`Limits::max_pages`]; the rest were not read.
    PageLimit,
    /// The document says more than [`Limits::max_text_bytes`]; the rest was cut.
    TextLimit,
    /// No text was found. A scanned document holds an image and has no text to find.
    NoText,
}

impl Problem {
    /// The one-sentence explanation, in English, for a person.
    ///
    /// A downstream application with its own language matches on the variant and writes
    /// its own sentence; this is the fallback for a log line or a diagnostic.
    #[must_use]
    pub fn sentence(&self) -> String {
        match self {
            Self::UnsupportedFilter(filter) => {
                format!("a stream uses the {filter} filter, which this reader does not decode")
            }
            Self::ObjectStream(number) => {
                format!("the object stream {number} could not be read; some text may be missing")
            }
            Self::MissingToUnicode(font) => {
                format!("the two-byte font {font} has no /ToUnicode map, so its text was not read")
            }
            Self::MissingFont(font) => {
                format!("the content names the font {font}, which the page does not declare")
            }
            Self::UndecodableStream => "a content stream could not be decompressed".to_owned(),
            Self::NoPageTree => {
                "the page tree could not be read; objects marked as pages were used".to_owned()
            }
            Self::PageDepth => "the page tree is deeper than the reader allows".to_owned(),
            Self::PageLimit => "the document has more pages than the reader allows".to_owned(),
            Self::TextLimit => "the document has more text than the reader allows".to_owned(),
            Self::NoText => "no text was found; a scanned document holds an image and has none".to_owned(),
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.sentence())
    }
}

/// Why no document could be returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfError {
    /// The bytes do not begin with a `%PDF-` header.
    NotPdf,
    /// The document is encrypted; this reader does not unlock it.
    Encrypted,
    /// The file has no readable object graph at all.
    Malformed {
        /// What the reader found instead.
        detail: String,
    },
    /// A budget that protects the process was crossed.
    LimitExceeded {
        /// Which budget.
        what: &'static str,
        /// Its value.
        limit: usize,
    },
}

impl fmt::Display for PdfError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotPdf => formatter.write_str("the file does not begin with a %PDF- header"),
            Self::Encrypted => {
                formatter.write_str("the PDF is encrypted, and this reader does not unlock it")
            }
            Self::Malformed { detail } => write!(formatter, "the PDF is not readable: {detail}"),
            Self::LimitExceeded { what, limit } => {
                write!(formatter, "the PDF is above the {limit} limit on {what}")
            }
        }
    }
}

impl std::error::Error for PdfError {}

/// What a readable PDF says.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Document {
    /// The pages that were read, in document order.
    pub pages: Vec<Page>,
    /// What the document says about itself.
    pub metadata: Metadata,
    /// Everything the reader could not use. Empty when the document was read whole.
    pub problems: Vec<Problem>,
}

impl Document {
    /// Every page's rows, in document order, joined with `\n`.
    #[must_use]
    pub fn text(&self) -> String {
        self.pages
            .iter()
            .map(|page| page.text.as_str())
            .collect::<Vec<&str>>()
            .join("\n")
    }

    /// Whether the reader used the whole document, with nothing refused or truncated.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.problems.is_empty()
    }
}

/// Whether the bytes begin with a `%PDF-` header and a version number.
///
/// A cheap test for "should this go to [`load`]": a file that fails it is not a PDF this
/// reader will even try.
#[must_use]
pub fn looks_like_pdf(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(1024)];
    let start = head
        .iter()
        .position(|byte| !encoding::is_pdf_whitespace(*byte))
        .unwrap_or(head.len());
    let rest = &head[start..];
    if !rest.starts_with(b"%PDF-") {
        return false;
    }
    let version = &rest[5..];
    let digits = version.iter().take_while(|byte| byte.is_ascii_digit()).count();
    digits > 0 && version.get(digits) == Some(&b'.')
}

/// Read a PDF's text, with the caller's budgets.
///
/// # Errors
///
/// The bytes are not a PDF, the file is encrypted, there is no readable object graph, or a
/// budget that protects the process (file, objects, inflated bytes) is crossed.
pub fn load(bytes: &[u8], limits: &Limits) -> Result<Document, PdfError> {
    document::load(bytes, limits)
}

/// Read a PDF's text with [`Limits::default`].
///
/// # Errors
///
/// As [`load`].
pub fn extract_text(bytes: &[u8]) -> Result<Document, PdfError> {
    load(bytes, &Limits::default())
}

/// Drawing a page, when the `render` feature is on.
#[cfg(feature = "render")]
pub mod render;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pdf_header_with_a_version_is_recognised() {
        assert!(looks_like_pdf(b"%PDF-1.7\n"));
        assert!(looks_like_pdf(b"  \n\t%PDF-1.4\n"));
        assert!(looks_like_pdf(b"%PDF-2.0"));
    }

    #[test]
    fn a_header_without_a_version_is_not_a_pdf() {
        assert!(!looks_like_pdf(b"%PDF"));
        assert!(!looks_like_pdf(b"%PDF-"));
        assert!(!looks_like_pdf(b"%PDFX1.7"));
        assert!(!looks_like_pdf(b"not a pdf at all"));
        assert!(!looks_like_pdf(b""));
    }

    #[test]
    fn the_defaults_are_the_documented_budgets() {
        let limits = Limits::new();
        assert_eq!(limits.max_file_bytes, 64 * 1024 * 1024);
        assert_eq!(limits.max_pages, 2_000);
        assert_eq!(limits.max_inflate_bytes, 256 * 1024 * 1024);
    }

    #[test]
    fn not_a_pdf_is_an_error_and_not_an_empty_document() {
        assert_eq!(extract_text(b"isto nao e um pdf"), Err(PdfError::NotPdf));
    }

    #[test]
    fn a_file_above_the_limit_is_refused_before_anything_is_parsed() {
        let limits = Limits {
            max_file_bytes: 8,
            ..Limits::default()
        };
        assert!(matches!(
            load(b"%PDF-1.7\n1 0 obj <<>> endobj\n", &limits),
            Err(PdfError::LimitExceeded {
                what: "file bytes",
                ..
            })
        ));
    }
}
