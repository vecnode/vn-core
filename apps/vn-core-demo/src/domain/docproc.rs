//! What a conversion hands back.
//!
//! The engine itself is [`vn_doc`]: the Markdown model, the page layout, the templates, the
//! bundled faces and the writer all live in the suite, and every caller names them there.
//! What stays here are the two values that are about a *job* rather than a document — the
//! report a finished conversion leaves, and the prompt for a folder Windows refused.

use vn_doc::ConvertOptions;

/// One Markdown file that became a PDF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertedFile {
    /// The source path, as the person named it.
    pub source: String,
    /// The PDF's path.
    pub output: String,
    /// How many pages the PDF has.
    pub pages: usize,
}

/// What one conversion run produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertReport {
    /// The folder the PDFs were written to.
    pub folder: String,
    /// One entry per converted file.
    pub files: Vec<ConvertedFile>,
    /// How many warnings the PDF writer reported.
    pub warnings: usize,
}

/// The Markdown a preview is laid out from.
///
/// The worker reads it and the window lays it out: the text is the queued files in the order
/// the conversion would read them, so the preview and the PDF cannot disagree about which
/// document is being looked at.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SourcePreview {
    /// The Markdown itself, with the files joined by a blank line.
    pub text: String,
    /// The first file's name, which a document with no front matter falls back on.
    pub name: String,
    /// How many files were read.
    pub files: usize,
    /// Whether a file or the whole sequence was cut at the preview's cap.
    pub truncated: bool,
    /// Anything the reader had to say about what it could not include.
    pub note: Option<String>,
}

/// A conversion the operating system refused to start.
///
/// The output folder — or the one the person chose — would not take the PDFs, so the page
/// asks for another one instead of ending in an error nobody can act on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderPrompt {
    /// The files or folders the person asked to convert, in the order the PDF should read
    /// them.
    pub sources: Vec<String>,
    /// The page size, type size, margin and link colour they chose.
    pub options: ConvertOptions,
    /// The folder that refused the write, as the person named it.
    pub refused: String,
    /// The folder the prompt starts on: `output/` beside the executable.
    pub default: String,
    /// The operating system's own words.
    pub reason: String,
    /// Folders that answered a write test, best first.
    pub suggested: Vec<String>,
}
