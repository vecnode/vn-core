//! What a screen is, and what it may ask for.
//!
//! One enum names every screen — the reference application's six and the ported product's
//! thirteen — so the rail, the keyboard, `--page` and the settings file all read one list.
//! A screen draws and returns [`Action`] values; the shell carries them out.

#[cfg(feature = "doc")]
use vn_doc::ConvertOptions;
use vn_ui::icons::Icon;

use crate::domain::settings::{AppConfig, Theme};
use crate::domain::state::JobId;

/// One screen of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Screen {
    /// The dashboard.
    #[default]
    Overview,
    /// The activity log.
    Activity,
    /// `library/`.
    Documents,
    /// The Desktop downloads.
    Downloads,
    /// Markdown to PDF.
    Process,
    /// Ollama.
    Ai,
    /// Zotero and the `.bib`.
    Bibliography,
    /// The local network.
    Network,
    /// The machine and its git repositories.
    System,
    /// The native checks, and the job board beside them.
    Tasks,
    /// The `vn-graph` worksheet.
    Graph,
    /// The same graph, drawn and edited.
    Canvas,
    /// The real-time audio engine, its device and a live test signal.
    #[cfg(feature = "audio")]
    Audio,
    /// The application's own log, live.
    Log,
    /// Preferences.
    Settings,
    /// What this application is, and is not.
    About,
}

/// The old name for a screen, kept because a page reads better than a window constant.
pub type Page = Screen;

/// Every screen, in rail order.
///
/// One list, named by both [`Screen::ALL`] and the [`vn_ui::screen::Screen`] implementation:
/// two copies would be two orders, and the rail and the keyboard would disagree.
const SCREENS: &[Screen] = &[
    Screen::Overview,
    Screen::Activity,
    #[cfg(feature = "pdf")]
    Screen::Documents,
    #[cfg(feature = "net")]
    Screen::Downloads,
    #[cfg(feature = "doc")]
    Screen::Process,
    #[cfg(feature = "net")]
    Screen::Ai,
    #[cfg(feature = "doc")]
    Screen::Bibliography,
    #[cfg(feature = "net")]
    Screen::Network,
    #[cfg(feature = "sys")]
    Screen::System,
    Screen::Tasks,
    Screen::Graph,
    Screen::Canvas,
    #[cfg(feature = "audio")]
    Screen::Audio,
    Screen::Log,
    Screen::Settings,
    Screen::About,
];

impl Screen {
    /// Every screen, in rail order.
    pub const ALL: &'static [Self] = SCREENS;

    /// The rail label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Activity => "Activity",
            Self::Documents => "Documents",
            Self::Downloads => "Downloads",
            Self::Process => "Process",
            Self::Ai => "AI",
            Self::Bibliography => "Bibliography",
            Self::Network => "Network",
            Self::System => "System",
            Self::Tasks => "Tasks",
            Self::Graph => "Graph",
            Self::Canvas => "Canvas",
            #[cfg(feature = "audio")]
            Self::Audio => "Audio",
            Self::Log => "Log",
            Self::Settings => "Settings",
            Self::About => "About",
        }
    }

    /// The sentence under the screen's heading.
    #[must_use]
    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Overview => "What is running, what it opened and what needs attention.",
            Self::Activity => "Everything the application did, line by line.",
            Self::Documents => "The PDFs in your library, with their metadata.",
            Self::Downloads => "What the downloader saved to downloads/, beside the executable.",
            Self::Process => "Markdown files turned into PDFs, inside this window.",
            Self::Ai => "The local Ollama, the models and the conversation.",
            Self::Bibliography => "Zotero and the repository's reference file.",
            Self::Network => "The internet connection and the ports open on the local network, in Rust.",
            Self::System => "The machine and the git repositories that belong to it.",
            Self::Tasks => "The native checks and the jobs in progress.",
            Self::Graph => "A typed data graph: a pin, a link, an evaluation.",
            Self::Canvas => "The same graph, drawn: drag, link, undo, evaluate.",
            #[cfg(feature = "audio")]
            Self::Audio => "An engine, a prepared graph and an honest device path.",
            Self::Log => "What the application wrote, live and filtered by module.",
            Self::Settings => "The appearance, Ollama and the paths.",
            Self::About => "What this application does, and what it never will.",
        }
    }

    /// The rail group.
    #[must_use]
    pub fn group(self) -> &'static str {
        match self {
            Self::Overview | Self::Activity => "General",
            Self::Documents | Self::Downloads | Self::Process => "Applications",
            Self::Ai | Self::Bibliography | Self::Network | Self::System | Self::Tasks => "Tools",
            Self::Graph | Self::Canvas => "Suite",
            #[cfg(feature = "audio")]
            Self::Audio => "Suite",
            Self::Log | Self::Settings | Self::About => "Support",
        }
    }

    /// The URL-safe name used by `--page` and `last_page`.
    #[must_use]
    pub fn slug(self) -> &'static str {
        match self {
            Self::Overview => "overview",
            Self::Activity => "activity",
            Self::Documents => "documents",
            Self::Downloads => "downloads",
            Self::Process => "process",
            Self::Ai => "ai",
            Self::Bibliography => "bibliography",
            Self::Network => "network",
            Self::System => "system",
            Self::Tasks => "tasks",
            Self::Graph => "graph",
            Self::Canvas => "canvas",
            #[cfg(feature = "audio")]
            Self::Audio => "audio",
            Self::Log => "log",
            Self::Settings => "settings",
            Self::About => "about",
        }
    }

    /// The mark beside it in the rail.
    #[must_use]
    pub fn icon(self) -> Icon {
        match self {
            Self::Overview => Icon::Dashboard,
            Self::Activity => Icon::Activity,
            Self::Documents => Icon::Document,
            Self::Downloads => Icon::Download,
            Self::Process => Icon::Document,
            Self::Ai => Icon::Spark,
            Self::Bibliography => Icon::Book,
            Self::Network => Icon::Network,
            Self::System => Icon::Chip,
            Self::Tasks => Icon::Checklist,
            Self::Graph => Icon::Grid,
            Self::Canvas => Icon::Network,
            #[cfg(feature = "audio")]
            Self::Audio => Icon::Plug,
            Self::Log => Icon::Rows,
            Self::Settings => Icon::Sliders,
            Self::About => Icon::Info,
        }
    }

    /// Find a screen by slug.
    #[must_use]
    pub fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|screen| screen.slug() == slug)
    }
}

/// The rail, as `vn-shell` sees it.
impl vn_ui::screen::Screen for Screen {
    const ALL: &'static [Self] = SCREENS;

    fn slug(self) -> &'static str {
        Screen::slug(self)
    }

    fn label(self) -> &'static str {
        Screen::label(self)
    }

    fn subtitle(self) -> &'static str {
        Screen::subtitle(self)
    }

    fn group(self) -> &'static str {
        Screen::group(self)
    }

    fn icon(self) -> Icon {
        Screen::icon(self)
    }

    fn shows_header(self) -> bool {
        // The conversation and the instrument are their own surfaces: a title above them
        // would only repeat the rail and push the real contents down.
        match self {
            Screen::Ai => false,
            #[cfg(feature = "audio")]
            Screen::Audio => false,
            _ => true,
        }
    }

    fn fills_width(self) -> bool {
        // A chat, a code panel and the instrument are not columns of prose; they take the page.
        match self {
            Screen::Ai => true,
            #[cfg(feature = "audio")]
            Screen::Audio => true,
            _ => false,
        }
    }
}
/// What a page asks the shell to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Show another page.
    SetPage(Page),
    /// Change the palette and remember it.
    SetTheme(Theme),
    /// Replace the configuration file with this value.
    SaveSettings(Box<AppConfig>),
    /// Re-read everything that is cheap to re-read.
    RefreshAll,
    /// Forget the activity log in memory.
    ClearOutput,
    /// Open one document in the reader.
    OpenDocument(String),
    /// Show another page of the open document.
    ReaderPage(usize),
    /// Change the reader's zoom, as a percentage between 50 and 300.
    ReaderZoom(u16),
    /// Close the reader and return to the list.
    ReaderClose,
    /// Convert the Markdown files or folders to PDF, in this order.
    ///
    /// One file is one PDF; several files are one PDF, read in the order they appear. A
    /// folder alone keeps its old meaning: every `.md` under it becomes its own PDF.
    #[cfg(feature = "doc")]
    ConvertMarkdown {
        /// The files or folders to read, in reading order.
        inputs: Vec<String>,
        /// Page size, type size, margin and link colour.
        options: ConvertOptions,
        /// The folder the PDFs go in; `None` is `output/` beside the executable.
        output: Option<String>,
    },
    /// Close the folder prompt without converting.
    DismissConvertPrompt,
    /// Read the queued Markdown so the preview can lay out the real document.
    PreviewSources {
        /// The files or folders, in the order the preview would read them.
        inputs: Vec<String>,
    },
    /// Inspect the media a link points at, without downloading it.
    ProbeMedia(String),
    /// Download the media a link points at.
    DownloadMedia {
        /// The link.
        url: String,
        /// Which HLS variant to take; `None` takes the highest bandwidth.
        variant: Option<usize>,
        /// Open the finished file with the system handler.
        open_after: bool,
    },
    /// Open a path with the OS handler.
    OpenPath(String),
    /// Reveal a path in the file manager.
    RevealPath(String),
    /// Open a link from an answer in the browser.
    OpenUrl(String),
    /// Copy text to the clipboard.
    CopyText(String),
    /// Ask Ollama again.
    AiRefresh,
    /// Choose a model.
    AiSelectModel(String),
    /// Download a model.
    AiPull(String),
    /// Send one chat turn to the model the composer was showing.
    AiChat {
        /// The model the page named, so the runner cannot answer with another one.
        model: String,
        /// What the person wrote.
        message: String,
        /// The model's context window, when `/api/show` declared one.
        context: Option<u64>,
    },
    /// Stop the turn being written, keeping what arrived.
    AiStop,
    /// Start a new conversation, keeping the one that was open.
    SessionNew,
    /// Open a stored conversation.
    SessionOpen(String),
    /// Delete a stored conversation.
    SessionDelete(String),
    /// Stop a tool that is running.
    CancelTool,
    /// A tool finished on its thread; the worker sends this to itself.
    ToolCompleted {
        /// Which run this belongs to, so a late answer cannot resolve a newer one.
        run_id: u64,
        /// The function's name.
        name: String,
        /// Its arguments, as JSON text.
        arguments: String,
        /// What running it returned.
        outcome: crate::domain::state::ToolOutcome,
    },
    /// Run a tool the model proposed, and continue the conversation with its result.
    RunTool {
        /// The function's name.
        name: String,
        /// Its arguments, as JSON text.
        arguments: String,
    },
    /// Refuse a tool the model proposed.
    DenyTool {
        /// The function's name.
        name: String,
        /// Its arguments, as JSON text.
        arguments: String,
    },
    /// Re-read the bibliography.
    BibStatus,
    /// Look for the bibliography managers on this machine.
    BibScan,
    /// Use this `.bib` as the bibliography's file.
    BibUse(String),
    /// Scan the network.
    NetScan(String),
    /// Check whether this machine is on the internet.
    NetCheck,
    /// Stop the scan.
    NetCancel,
    /// Pull every repository under the default root.
    GitSync,
    /// Re-read the repository status.
    GitStatus,
    /// Remember a different folder for the git repositories; empty means `~/dev`.
    SetGitRoot(String),
    /// Run a task that lives in the process.
    RunNative(crate::domain::tasks::NativeTask),
    /// Clone or update every public repository of these GitHub accounts.
    GithubSync(String),
    /// Cancel a job.
    CancelJob(JobId),
    /// Forget the finished job rows.
    ClearFinished,
    // The reference application's own demonstration, kept so the canvas has something to do
    // without a domain.
    /// Write the graph document.
    SaveGraph,
    /// Ask the worker to list the machine's output audio devices.
    #[cfg(feature = "audio")]
    AudioRefreshDevices,
    /// Build the test-signal graph and open an output stream.
    #[cfg(feature = "audio")]
    AudioStart {
        /// The device name to open; `None` is the host default.
        device: Option<String>,
        /// The sample rate the engine is prepared for.
        sample_rate: u32,
        /// A fixed buffer size, or the host's own default.
        buffer_frames: Option<u32>,
    },
    /// Stop the moving stream, keeping the page's controls.
    #[cfg(feature = "audio")]
    AudioStop,
    /// Save the current Synth controls under a patch name.
    #[cfg(feature = "audio")]
    AudioPatchSave {
        /// The name shown in the browser.
        name: String,
    },
    /// Load a named Synth patch over the page's controls.
    #[cfg(feature = "audio")]
    AudioPatchLoad {
        /// The name in the browser.
        name: String,
    },
    /// Delete a named user Synth patch; factory patches are refused by the host.
    #[cfg(feature = "audio")]
    AudioPatchDelete {
        /// The name in the browser.
        name: String,
    },
    /// Ask the worker to list the machine's MIDI input ports.
    #[cfg(feature = "audio")]
    AudioMidiRefresh,
    /// Open the selected MIDI input ports by name.
    #[cfg(feature = "audio")]
    AudioMidiStart {
        /// The port names to open together; an empty list closes every input.
        ports: Vec<String>,
    },
    /// Close the MIDI input port.
    #[cfg(feature = "audio")]
    AudioMidiStop,
    /// Load one `.helm` file into the Synth controls.
    #[cfg(feature = "audio")]
    AudioHelmPatchImport {
        /// The path typed in the file modal.
        path: String,
    },
    /// Write the current Synth patch as a `.helm` file.
    #[cfg(feature = "audio")]
    AudioHelmPatchExport {
        /// The path typed in the file modal.
        path: String,
    },
    /// Merge one `.helmbank` archive into the user bank.
    #[cfg(feature = "audio")]
    AudioHelmBankImport {
        /// The path typed in the file modal.
        path: String,
    },
    /// Write the user bank as a `.helmbank` archive.
    #[cfg(feature = "audio")]
    AudioHelmBankExport {
        /// The path typed in the file modal.
        path: String,
    },
    /// Render the 440 Hz test tone offline and write it as a WAV.
    #[cfg(feature = "audio")]
    AudioRenderTestTone {
        /// Where to write the WAV.
        path: String,
    },
    /// Render the current Synth patch offline and write it as a WAV.
    #[cfg(feature = "audio")]
    AudioRenderPatchWav {
        /// Where to write the WAV.
        path: String,
        /// The patch document, as JSON, captured by the page.
        patch: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_screen_has_a_unique_stable_slug() {
        // The slug is written to the configuration and accepted by --page; two screens that
        // share one would open the wrong page after a restart.
        for (index, screen) in Screen::ALL.iter().enumerate() {
            assert!(
                !Screen::ALL[..index]
                    .iter()
                    .any(|other| other.slug() == screen.slug()),
                "duplicate slug {}",
                screen.slug()
            );
            assert_eq!(Screen::from_slug(screen.slug()), Some(*screen));
        }
    }

    #[test]
    fn the_rail_and_the_keyboard_use_one_order() {
        assert_eq!(Screen::ALL, <Screen as vn_ui::screen::Screen>::ALL);
        assert_eq!(Screen::ALL.len(), 15 + usize::from(cfg!(feature = "audio")));
    }
}
