//! Everything a page may draw.
//!
//! The shell builds this from the world and from the events a worker reports; a page
//! reads it and returns an [`crate::action::Action`]. A render test can build one by hand.

#[cfg(feature = "doc")]
use crate::domain::docproc::ConvertReport;
#[cfg(feature = "doc")]
use crate::domain::docproc::SourcePreview;
use crate::domain::settings::AppConfig;
use crate::domain::state::{
    AiStatus, BibLibrary, BibState, DownloadsState, GitReport, JobRow, LibraryState, Load, Notice,
    ReaderDocument, RenderedPage, SysFacts,
};
use vn_core::output::LogEntry;

/// Where the program keeps its files, as the pages show them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PathsView {
    /// `config.toml`.
    pub config: String,
    /// The data folder.
    pub data: String,
    /// The folder conversations are kept in.
    pub sessions: String,
    /// The repository, when one was found.
    pub repo: Option<String>,
    /// `library/`.
    pub library: Option<String>,
    /// The Desktop.
    pub desktop: String,
    /// `output/` beside the executable, where the converted PDFs go.
    pub output: String,
    /// `downloads/` beside the executable, where the downloader writes.
    pub downloads: String,
}

/// The assistant's view.
///
/// The conversation itself lives in [`crate::chat::Chat`], not here: the page draws it, the
/// worker feeds it, and a test can drive it without either.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AiView {
    /// The endpoint's state.
    pub status: AiStatus,
    /// The model the next turn uses.
    pub selected: Option<String>,
    /// The conversation: the finished turns, the turn being written, and the counts.
    pub chat: crate::chat::Chat,
    /// Whether a turn or a tool is in flight.
    pub busy: bool,
    /// The model being downloaded, when one is.
    pub pulling: Option<String>,
    /// The conversations on disk, newest first.
    pub sessions: Vec<crate::domain::session::SessionSummary>,
    /// The identifier of the conversation on screen.
    pub current_session: Option<String>,
    /// How many old messages the last prompt left out to fit the context.
    pub trimmed: usize,
}

/// The activity log.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutputState {
    /// The entries, oldest first.
    pub entries: Vec<LogEntry>,
    /// A case-insensitive filter over the text.
    pub filter: String,
    /// Whether new lines keep the view at the bottom.
    pub follow: bool,
    /// How many entries arrived since the page was last seen.
    pub unread: usize,
}

impl OutputState {
    /// The most entries kept in memory.
    pub const CAP: usize = 5_000;

    /// Add one entry, trimming the oldest beyond [`Self::CAP`].
    pub fn push(&mut self, entry: LogEntry) {
        self.entries.push(entry);
        if self.entries.len() > Self::CAP {
            let excess = self.entries.len() - Self::CAP;
            self.entries.drain(0..excess);
        }
        self.unread = self.unread.saturating_add(1);
    }

    /// The entries that pass the filter.
    #[must_use]
    pub fn visible(&self) -> Vec<&LogEntry> {
        if self.filter.trim().is_empty() {
            return self.entries.iter().collect();
        }
        let needle = self.filter.to_lowercase();
        self.entries
            .iter()
            .filter(|entry| entry.text().to_lowercase().contains(&needle))
            .collect()
    }

    /// Forget the in-memory history (the log file is not touched).
    pub fn clear(&mut self) {
        self.entries.clear();
        self.unread = 0;
    }
}

/// The network page.
#[cfg(feature = "net")]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetView {
    /// The target field.
    pub target: String,
    /// The scan's output lines.
    pub lines: Vec<String>,
    /// The hosts that answered, with the ports that completed a connection.
    pub hosts: Vec<vn_net::scan::Found>,
    /// Whether a scan is running.
    pub running: bool,
    /// Whether the internet check is running.
    pub checking: bool,
    /// The last internet check, when one has run.
    pub internet: Option<vn_net::connectivity::Connectivity>,
}

/// The media downloader.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DownloadView {
    /// Whether a download is in flight.
    pub running: bool,
    /// Bytes written so far.
    pub received: u64,
    /// The server's content length, when it said.
    pub total: Option<u64>,
    /// The file that was written.
    pub file: Option<String>,
    /// Why the last download failed.
    pub error: Option<String>,
}

/// The PDF reader.
#[derive(Debug, Clone, PartialEq)]
pub struct ReaderView {
    /// The document's text and page sizes.
    pub doc: Load<ReaderDocument>,
    /// The page currently drawn.
    pub image: Load<RenderedPage>,
    /// The zero-based page index.
    pub page: usize,
    /// How far the page is scaled.
    pub zoom: f32,
}

impl Default for ReaderView {
    fn default() -> Self {
        Self {
            doc: Load::Unknown,
            image: Load::Unknown,
            page: 0,
            zoom: 1.0,
        }
    }
}

/// The whole window's data.
#[derive(Debug, Clone)]
pub struct World {
    /// The running and finished jobs.
    pub jobs: Vec<JobRow>,
    /// The activity log.
    pub output: OutputState,
    /// The assistant.
    pub ai: AiView,
    /// The bibliography.
    pub bib: BibState,
    /// The bibliography managers the last scan found.
    pub bib_libraries: Load<Vec<BibLibrary>>,
    /// The machine.
    pub system: Load<SysFacts>,
    /// The git repositories.
    pub git: Load<GitReport>,
    /// The network scan.
    #[cfg(feature = "net")]
    pub net: NetView,
    /// `library/`.
    pub library: Load<LibraryState>,
    /// The open PDF, when one is.
    pub reader: ReaderView,
    /// The Desktop downloads.
    pub downloads: Load<DownloadsState>,
    /// The last Markdown-to-PDF run.
    #[cfg(feature = "doc")]
    pub docproc: Load<ConvertReport>,
    /// The Markdown the preview is laid out from, as the worker read it.
    #[cfg(feature = "doc")]
    pub docproc_source: Load<SourcePreview>,
    /// A conversion that needs a folder the operating system will accept.
    #[cfg(feature = "doc")]
    pub docproc_prompt: Option<crate::domain::docproc::FolderPrompt>,
    /// The media downloader.
    pub download: DownloadView,
    /// What the inspector found in the current link.
    pub probe: Load<crate::domain::state::MediaReport>,
    /// The programs the dependency check found, when it has run.
    pub dependencies: Option<Vec<crate::domain::dependencies::Dependency>>,
    /// The peripherals the check found, when it has run.
    #[cfg(feature = "sys")]
    pub peripherals: Option<Vec<vn_sys::devices::Device>>,
    /// The configuration.
    pub settings: AppConfig,
    /// The paths.
    pub paths: PathsView,
    /// A sentence about the last thing that happened.
    pub notice: Option<Notice>,
    /// Something that went wrong.
    pub error: Option<String>,
    /// The application version.
    pub version: String,
}

impl Default for World {
    fn default() -> Self {
        Self {
            jobs: Vec::new(),
            output: OutputState {
                follow: true,
                ..OutputState::default()
            },
            ai: AiView::default(),
            bib: BibState::default(),
            bib_libraries: Load::Unknown,
            system: Load::Unknown,
            git: Load::Unknown,
            #[cfg(feature = "net")]
            net: NetView::default(),
            library: Load::Unknown,
            reader: ReaderView::default(),
            downloads: Load::Unknown,
            #[cfg(feature = "doc")]
            docproc: Load::Unknown,
            #[cfg(feature = "doc")]
            docproc_source: Load::Unknown,
            #[cfg(feature = "doc")]
            docproc_prompt: None,
            download: DownloadView::default(),
            probe: Load::Unknown,
            dependencies: None,
            #[cfg(feature = "sys")]
            peripherals: None,
            settings: AppConfig::default(),
            paths: PathsView::default(),
            notice: None,
            error: None,
            version: env!("CARGO_PKG_VERSION").to_owned(),
        }
    }
}

impl World {
    /// Whether any job is running.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.jobs.iter().any(JobRow::is_running)
    }

    /// The number of running jobs.
    #[must_use]
    pub fn running_jobs(&self) -> usize {
        self.jobs.iter().filter(|job| job.is_running()).count()
    }

    /// The models the endpoint reported.
    #[must_use]
    pub fn models(&self) -> &[crate::domain::state::ModelInfo] {
        match &self.ai.status {
            AiStatus::Ready { models, .. } => models,
            _ => &[],
        }
    }

    /// The model the composer would use.
    #[must_use]
    pub fn active_model(&self) -> Option<&str> {
        self.ai
            .selected
            .as_deref()
            .or_else(|| self.models().first().map(|model| model.name.as_str()))
    }
}
