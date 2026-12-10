//! The facts the interface draws, and the few states a job can be in.
//!
//! These are plain data: `vnp-host` produces them, `vnp-ui` lays them out, and neither
//! has to know how the other works.
//!
//! What the suite already names lives in the suite: a job's identity and outcome, and the
//! one sentence a window shows about what just happened, are `vn_core::job` and
//! `vn_core::notice`. The values re-exported here keep the paths this workspace already
//! uses; there is no second copy to drift.

pub use vn_core::job::{JobId, JobOutcome, JobRow};
pub use vn_core::notice::{Notice, Tone};

/// A value that may not have been fetched yet.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Load<T> {
    /// Nothing has been asked yet.
    #[default]
    Unknown,
    /// A request is in flight.
    Loading,
    /// The answer.
    Ready(T),
    /// The request failed, with a sentence a person can act on.
    Failed(String),
}

impl<T> Load<T> {
    /// The value, when there is one.
    #[must_use]
    pub fn ready(&self) -> Option<&T> {
        match self {
            Self::Ready(value) => Some(value),
            _ => None,
        }
    }

    /// The failure, when there is one.
    #[must_use]
    pub fn failure(&self) -> Option<&str> {
        match self {
            Self::Failed(reason) => Some(reason),
            _ => None,
        }
    }
}

/// The machine's facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SysFacts {
    /// The host name.
    pub host: String,
    /// The operating system and its version.
    pub os: String,
    /// The kernel version.
    pub kernel: String,
    /// Logical CPU cores.
    pub cpu_cores: usize,
    /// Total memory, in bytes.
    pub ram_total: u64,
    /// Used memory, in bytes.
    pub ram_used: u64,
    /// Total disk space, in bytes.
    pub disk_total: u64,
    /// Available disk space, in bytes.
    pub disk_available: u64,
}

/// A git repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRepo {
    /// The folder.
    pub path: String,
    /// The branch, when git reported one.
    pub branch: String,
    /// The number of changed paths.
    pub changes: usize,
    /// A failure for this repository alone.
    pub problem: Option<String>,
}

/// The repositories found under one root.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitReport {
    /// The folder that was searched.
    pub root: String,
    /// The repositories.
    pub repos: Vec<GitRepo>,
}

/// An installed Ollama model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    /// The tag.
    pub name: String,
    /// Whether it reports the tools capability.
    pub tools: bool,
}

/// The Ollama endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum AiStatus {
    /// Not asked.
    #[default]
    Unknown,
    /// The host is not answering.
    Off {
        /// Why.
        reason: String,
    },
    /// The host answered.
    Ready {
        /// The url it answered at.
        host: String,
        /// The installed models.
        models: Vec<ModelInfo>,
    },
}

impl AiStatus {
    /// Whether Ollama answered.
    #[must_use]
    pub fn is_up(&self) -> bool {
        matches!(self, Self::Ready { .. })
    }
}

/// Who wrote a chat turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatRole {
    /// The person.
    User,
    /// The model.
    Assistant,
    /// The system prompt, when shown.
    System,
}

/// One chat turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatTurn {
    /// Who wrote it.
    pub role: ChatRole,
    /// The model that answered, when the turn has one.
    pub model: Option<String>,
    /// The model's reasoning, when it reported one.
    pub thinking: Option<String>,
    /// The text.
    pub text: String,
    /// Tool activity that belongs to this turn.
    pub tools: Vec<String>,
    /// When it arrived.
    pub at: String,
}

/// One citation, as the bibliography page draws it.
///
/// Every field is display-ready: an absent title, year or venue is the empty string, so the
/// page draws the table without deciding again what "missing" means.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BibEntryView {
    /// The citation key, e.g. `arandas2026notas`.
    pub key: String,
    /// The entry type, lowercased: `article`, `book`, …
    pub kind: String,
    /// The title, empty when the entry has none.
    pub title: String,
    /// The authors, joined with `; `.
    pub authors: String,
    /// The year, empty when the entry has none.
    pub year: String,
    /// The venue, empty when the entry has none.
    pub venue: String,
}

/// The bibliography's last report.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BibReport {
    /// Items read from Zotero.
    pub items: usize,
    /// Entries in the file.
    pub entries: usize,
    /// Pinned citation keys.
    pub citekeys: usize,
    /// Where the `.bib` is.
    pub path: Option<String>,
    /// What the last reading found.
    pub note: String,
    /// The entries, one display row each.
    pub citations: Vec<BibEntryView>,
    /// Whether `zotero.sqlite` exists on this machine.
    pub has_library: bool,
    /// The raw `.bib` text, capped, for the page's «ver texto» toggle.
    pub source: String,
}

/// The bibliography's state.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum BibState {
    /// Not asked.
    #[default]
    Unknown,
    /// Neither a readable `.bib` nor a Zotero database was found.
    NoLibrary(String),
    /// A report.
    Ready(BibReport),
}

/// One document in `library/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryDoc {
    /// The path relative to `library/`.
    pub rel: String,
    /// The title, from the sidecar or the filename.
    pub title: String,
    /// The author, when known.
    pub author: String,
    /// The year, when known.
    pub year: String,
    /// The size in bytes.
    pub size: u64,
    /// How many pages the PDF has, when it was small enough to count.
    pub pages: Option<u32>,
    /// The tags.
    pub tags: Vec<String>,
    /// The folder relative to `library/`.
    pub folder: String,
}

/// The library's state.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LibraryState {
    /// The documents.
    pub docs: Vec<LibraryDoc>,
    /// The folder the library lives in.
    pub folder: Option<String>,
    /// Why the folder could not be read.
    pub problem: Option<String>,
}

/// One page of a PDF, as `vn-pdf` read it.
#[derive(Debug, Clone, PartialEq)]
pub struct ReaderPage {
    /// One-based page number.
    pub number: u32,
    /// The page width in PDF points.
    pub width: f32,
    /// The page height in PDF points.
    pub height: f32,
    /// The text the page holds, one row per line. Empty for a scan.
    pub text: String,
}

/// A PDF open in the reader.
#[derive(Debug, Clone, PartialEq)]
pub struct ReaderDocument {
    /// The path relative to `library/`.
    pub rel: String,
    /// The title the document reports, or the file name.
    pub title: String,
    /// The pages that were read.
    pub pages: Vec<ReaderPage>,
    /// Everything the text reader could not use.
    pub problems: Vec<String>,
}

/// One page rendered to pixels by `hayro`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedPage {
    /// The page number this image belongs to.
    pub number: u32,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Premultiplied RGBA8, one buffer per page.
    pub rgba: Vec<u8>,
}

/// One downloaded file on the Desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadFile {
    /// The file name.
    pub name: String,
    /// The size in bytes.
    pub size: u64,
    /// The modified time, as an ISO string.
    pub modified: String,
    /// The extension, lowercase.
    pub extension: String,
    /// The host the file came from, when the downloader recorded it.
    pub source: String,
}

/// The Desktop downloads the downloader writes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DownloadsState {
    /// The files newest first.
    pub files: Vec<DownloadFile>,
    /// The folder.
    pub folder: Option<String>,
    /// Why it could not be read.
    pub problem: Option<String>,
}

/// One link the inspector read, as the page shows it.
///
/// This is the application's own shape: the engine's report has an `f64` duration and a
/// three-state kind, and the page only needs words a person reads.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MediaReport {
    /// The address the bytes came from, after redirects.
    pub host: String,
    /// The container's name: `MP4 (isom)`, `HLS`, …
    pub container: String,
    /// The total size, only when the server said.
    pub size: Option<u64>,
    /// The duration as `1:05`, only when the container said.
    pub duration: Option<String>,
    /// One line per track: `vídeo · avc1 · 1920×1080`.
    pub tracks: Vec<String>,
    /// One line per HLS variant: `1920×1080 · 2.4 Mbps · avc1`.
    pub variants: Vec<String>,
    /// What the probe could not report, and why.
    pub warnings: Vec<String>,
    /// Whether the downloader would refuse this stream (DRM or byte ranges).
    pub refused: bool,
}
