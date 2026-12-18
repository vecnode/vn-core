//! The worker: the only place that talks to the machine.
//!
//! The window sends [`Action`]s; the worker carries them out on its own threads and sends
//! [`Event`]s back. Nothing that can block runs on the frame.
//!
//! The worker is split by capability: `audio` owns the device/MIDI side, `media` owns the
//! reader/download/conversion jobs, `chat` owns the assistant and tools, and `system` owns
//! the library, git, machine and connectivity snapshots. The event loop and the action
//! dispatch stay in this file.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

#[cfg(feature = "doc")]
use crate::domain::docproc::{ConvertReport, SourcePreview};
#[cfg(feature = "net")]
use crate::domain::session::{SessionFile, SessionSummary};
use crate::domain::settings::AppConfig;
use crate::domain::state::{
    AiStatus, BibLibrary, BibState, ChatTurn, ChatUsage, DownloadsState, GitReport, JobId, JobOutcome,
    JobRow, LibraryState, Load, MediaReport, SysFacts, Tone, ToolOutcome,
};
#[cfg(feature = "pdf")]
use crate::domain::state::{ReaderDocument, RenderedPage};
#[cfg(feature = "audio")]
use midir::MidiInputConnection;
#[cfg(feature = "audio")]
use vn_audio_io::Output;
use vn_core::output::LogEntry;

use crate::action::Action;
#[cfg(feature = "doc")]
use crate::host::bib;
use crate::host::{browser, paths, store};
#[cfg(feature = "net")]
use crate::host::{ollama, sessions};

#[cfg(feature = "audio")]
mod audio;
#[cfg(any(feature = "net", feature = "doc"))]
mod chat;
#[cfg(any(feature = "pdf", feature = "net", feature = "doc"))]
mod media;
mod system;

use system::name_of;

/// What the worker tells the window.
#[derive(Debug)]
pub enum Event {
    /// The machine.
    Sys(Load<SysFacts>),
    /// The repositories.
    Git(Load<GitReport>),
    /// The library.
    Library(Load<LibraryState>),
    /// The document open in the reader.
    #[cfg(feature = "pdf")]
    ReaderDoc(Load<ReaderDocument>),
    /// One rendered page of the open document.
    #[cfg(feature = "pdf")]
    ReaderImage {
        /// The zero-based page index.
        page: usize,
        /// The zoom the page was rendered at.
        zoom: f32,
        /// The image, or why it could not be drawn.
        image: Load<RenderedPage>,
    },
    /// The Desktop.
    Downloads(Load<DownloadsState>),
    /// The last Markdown-to-PDF run.
    #[cfg(feature = "doc")]
    DocProc(Load<ConvertReport>),
    /// The Markdown the converter's preview is laid out from.
    #[cfg(feature = "doc")]
    DocProcSource(Load<SourcePreview>),
    /// A conversion needs a folder the operating system will accept.
    #[cfg(feature = "doc")]
    DocProcPrompt(Box<crate::domain::docproc::FolderPrompt>),
    /// The folder prompt was answered or dismissed.
    #[cfg(feature = "doc")]
    DocProcPromptClear,
    /// A media download started.
    DownloadStarted,
    /// Bytes written so far.
    DownloadProgress {
        /// Bytes written.
        received: u64,
        /// The server's content length, when it said.
        total: Option<u64>,
    },
    /// A media download finished, one way or the other.
    DownloadFinished {
        /// The file that was written.
        file: Option<String>,
        /// Why it failed.
        error: Option<String>,
    },
    /// The media inspector's answer.
    Probe(Load<MediaReport>),
    /// The bibliography.
    Bib(BibState),
    /// The bibliography managers the scan found.
    BibLibraries(Load<Vec<BibLibrary>>),
    /// Ollama.
    Ai(AiStatus),
    /// The chosen model.
    AiSelected(Option<String>),
    /// A model is downloading.
    AiPulling(Option<String>),
    /// One chat turn arrived, complete.
    ChatAppend(ChatTurn),
    /// The conversation was replaced by a stored one, or by an empty new one.
    ChatRestore {
        /// Its turns, oldest first.
        turns: Vec<ChatTurn>,
        /// The counts a session file remembers.
        usage: ChatUsage,
    },
    /// The conversations on disk, newest first.
    #[cfg(feature = "net")]
    Sessions(Vec<SessionSummary>),
    /// How many old turns the last prompt left out to fit the model's window.
    ChatTrimmed(usize),
    /// A tool the model proposed started running on its thread.
    ChatToolRunning {
        /// The function's name.
        name: String,
        /// Its arguments, as JSON text.
        arguments: String,
    },
    /// A turn has started, from the model named.
    ChatStart(String),
    /// A piece of the model's answer, as it is written.
    ChatContent(String),
    /// A piece of the model's reasoning, as it is written.
    ChatThinking(String),
    /// A tool the model called, as it asked for it.
    ChatTool {
        /// The function's name.
        name: String,
        /// Its arguments, as JSON text.
        arguments: String,
    },
    /// What running an approved tool returned.
    ChatToolResult {
        /// The function's name.
        name: String,
        /// Its arguments, so the card that asked for it is the card that is resolved.
        arguments: String,
        /// The outcome.
        outcome: ToolOutcome,
    },
    /// What the finished turn cost, in tokens.
    ChatStats(ChatUsage),
    /// A turn is in flight.
    ChatBusy(bool),
    /// A job started.
    JobStarted(JobRow),
    /// A job ended.
    JobFinished(JobId, JobOutcome),
    /// One activity line.
    Line(LogEntry),
    /// A sentence in the corner.
    Notice(String, Tone),
    /// A configuration change.
    Config(Box<AppConfig>),
    /// The network scan's lines and whether it is running.
    #[cfg(feature = "net")]
    Net {
        /// The scan's output lines.
        lines: Vec<String>,
        /// The hosts that answered, with the ports that completed a connection.
        hosts: Vec<vn_net::scan::Found>,
        /// Whether the scan is still running.
        running: bool,
    },
    /// One network line.
    #[cfg(feature = "net")]
    NetLine(String),
    /// One host answered, as it answered.
    #[cfg(feature = "net")]
    NetHost(vn_net::scan::Found),
    /// The internet check is running.
    #[cfg(feature = "net")]
    NetChecking(bool),
    /// The internet check's answer.
    #[cfg(feature = "net")]
    NetCheck(vn_net::connectivity::Connectivity),
    /// What the dependency check found.
    Dependencies(Vec<crate::domain::dependencies::Dependency>),
    /// What the peripheral check found.
    #[cfg(feature = "sys")]
    Peripherals(Vec<vn_sys::devices::Device>),
    /// The output audio devices the host currently lists.
    #[cfg(feature = "audio")]
    AudioDevices(Vec<vn_audio_io::OutputDevice>),
    /// A live stream handle and its graph summary, or `None` when the stream stopped or could
    /// not start.
    #[cfg(feature = "audio")]
    AudioReady(Option<crate::audio::AudioReady>),
    /// The MIDI input ports the machine currently lists.
    #[cfg(feature = "audio")]
    AudioMidiDevices(Vec<String>),
    /// The currently open MIDI input names, or the refusal that stopped an open.
    #[cfg(feature = "audio")]
    AudioMidiStatus {
        /// The connected port names, when connections are open.
        connected: Vec<String>,
        /// Why opening or listing failed, when it did.
        error: Option<String>,
    },
    /// Raw bytes delivered by the open MIDI input.
    #[cfg(feature = "audio")]
    AudioMidiBytes(Vec<u8>),
    /// Forget the activity log.
    ClearOutput,
}

/// The shell's handle on the worker.
pub struct Worker {
    actions: mpsc::Sender<Action>,
    events: mpsc::Receiver<Event>,
}

impl Worker {
    /// Start the worker and ask it for a first snapshot.
    #[must_use]
    pub fn spawn(paths: paths::Paths, config: AppConfig) -> Self {
        let (action_tx, action_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let worker_tx = action_tx.clone();
        thread::spawn(move || run(paths, config, worker_tx, action_rx, event_tx));
        Self {
            actions: action_tx,
            events: event_rx,
        }
    }

    /// Ask for something.
    pub fn send(&self, action: Action) {
        let _ = self.actions.send(action);
    }

    /// Take one event, if there is one.
    #[must_use]
    pub fn try_recv(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }
}

struct State {
    pub(crate) paths: paths::Paths,
    pub(crate) config: AppConfig,
    pub(crate) events: mpsc::Sender<Event>,
    pub(crate) actions: mpsc::Sender<Action>,
    pub(crate) cancels: Arc<Mutex<HashMap<JobId, Arc<AtomicBool>>>>,
    pub(crate) next_job: AtomicU64,
    #[cfg(feature = "net")]
    pub(crate) sessions: Arc<Mutex<SessionFile>>,
    #[cfg(feature = "net")]
    pub(crate) session_seq: u64,
    #[cfg(feature = "net")]
    pub(crate) chat_model: Option<String>,
    #[cfg(feature = "net")]
    pub(crate) chat_context: Option<u64>,
    #[cfg(feature = "net")]
    pub(crate) chat_stop: Option<ollama::Stop>,
    #[cfg(feature = "net")]
    pub(crate) chat_active: Arc<AtomicBool>,
    #[cfg(feature = "net")]
    pub(crate) tool_run: Option<ToolRun>,
    #[cfg(feature = "net")]
    pub(crate) next_tool_run: u64,
    #[cfg(feature = "net")]
    pub(crate) net_cancel: Option<Arc<AtomicBool>>,
    #[cfg(feature = "net")]
    pub(crate) net_lines: Vec<String>,
    #[cfg(feature = "pdf")]
    pub(crate) reader_rel: Option<String>,
    #[cfg(feature = "pdf")]
    pub(crate) reader_page: usize,
    #[cfg(feature = "pdf")]
    pub(crate) reader_zoom: f32,
    #[cfg(feature = "audio")]
    pub(crate) audio: Option<Output>,
    #[cfg(feature = "audio")]
    pub(crate) midi: Vec<(String, MidiInputConnection<()>)>,
    #[cfg(feature = "audio")]
    pub(crate) midi_wanted: Vec<String>,
    #[cfg(feature = "audio")]
    pub(crate) midi_devices: Vec<String>,
    #[cfg(feature = "audio")]
    pub(crate) midi_last_connected: Vec<String>,
    #[cfg(feature = "audio")]
    pub(crate) midi_last_error: Option<String>,
}

/// How long one tool call may run before the card says it timed out.
#[cfg(feature = "net")]
const TOOL_TIMEOUT: Duration = Duration::from_secs(30);

/// One tool call, running on its own thread.
#[cfg(feature = "net")]
struct ToolRun {
    id: u64,
    name: String,
    arguments: String,
    cancel: Arc<AtomicBool>,
}

fn run(
    paths: paths::Paths,
    config: AppConfig,
    actions_tx: mpsc::Sender<Action>,
    actions: mpsc::Receiver<Action>,
    events: mpsc::Sender<Event>,
) {
    #[cfg(feature = "net")]
    let (restore, summaries, sessions, session_seq) = {
        let mut sessions = sessions::load(&paths);
        sessions.version = sessions.version.max(1);
        let session_seq = 1_u64;
        let id = format!("{}-{session_seq}", store::now_unix());
        sessions.ensure(&id, &store::now_iso());
        let _ = sessions::save(&paths, &sessions);
        let restore = sessions
            .current()
            .map(|session| (session.turns.clone(), session.usage()))
            .unwrap_or_default();
        let summaries = sessions.summaries();
        (restore, summaries, sessions, session_seq)
    };
    let state = State {
        paths,
        config,
        events: events.clone(),
        actions: actions_tx,
        cancels: Arc::new(Mutex::new(HashMap::new())),
        next_job: AtomicU64::new(1),
        #[cfg(feature = "net")]
        sessions: Arc::new(Mutex::new(sessions)),
        #[cfg(feature = "net")]
        session_seq,
        #[cfg(feature = "net")]
        chat_model: None,
        #[cfg(feature = "net")]
        chat_context: None,
        #[cfg(feature = "net")]
        chat_stop: None,
        #[cfg(feature = "net")]
        chat_active: Arc::new(AtomicBool::new(false)),
        #[cfg(feature = "net")]
        tool_run: None,
        #[cfg(feature = "net")]
        next_tool_run: 1,
        #[cfg(feature = "net")]
        net_cancel: None,
        #[cfg(feature = "net")]
        net_lines: Vec::new(),
        #[cfg(feature = "pdf")]
        reader_rel: None,
        #[cfg(feature = "pdf")]
        reader_page: 0,
        #[cfg(feature = "pdf")]
        reader_zoom: 1.0,
        #[cfg(feature = "audio")]
        audio: None,
        #[cfg(feature = "audio")]
        midi: Vec::new(),
        #[cfg(feature = "audio")]
        midi_wanted: Vec::new(),
        #[cfg(feature = "audio")]
        midi_devices: Vec::new(),
        #[cfg(feature = "audio")]
        midi_last_connected: Vec::new(),
        #[cfg(feature = "audio")]
        midi_last_error: None,
    };
    let mut state = state;
    #[cfg(feature = "net")]
    let _ = state.events.send(Event::ChatRestore {
        turns: restore.0,
        usage: restore.1,
    });
    #[cfg(feature = "net")]
    let _ = state.events.send(Event::Sessions(summaries));
    state.refresh_static();
    state.refresh_async();

    loop {
        match actions.recv_timeout(Duration::from_secs(2)) {
            Ok(action) => state.handle(action),
            Err(mpsc::RecvTimeoutError::Timeout) => state.tick(),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

impl State {
    /// The periodic worker work that does not come from an action.
    pub(crate) fn tick(&mut self) {
        #[cfg(feature = "audio")]
        self.poll_midi();
    }

    pub(crate) fn line(&self, entry: LogEntry) {
        let _ = store::append_log(&self.paths, entry.text());
        let _ = self.events.send(Event::Line(entry));
    }

    pub(crate) fn notice(&self, text: impl Into<String>, tone: Tone) {
        let _ = self.events.send(Event::Notice(text.into(), tone));
    }

    pub(crate) fn handle(&mut self, action: Action) {
        match action {
            // The reference application's own demonstrations are carried out by the frame,
            // where the job board and the graph document live, not by the worker.
            Action::ClearFinished | Action::SaveGraph => {}
            #[cfg(feature = "audio")]
            Action::AudioRefreshDevices => self.refresh_audio_devices(),
            #[cfg(feature = "audio")]
            Action::AudioStart {
                device,
                sample_rate,
                buffer_frames,
            } => self.start_audio(device, sample_rate, buffer_frames),
            #[cfg(feature = "audio")]
            Action::AudioStop => self.stop_audio(),
            // Patch save/load is carried out by the frame, which owns the live page controls.
            #[cfg(feature = "audio")]
            Action::AudioPatchSave { .. }
            | Action::AudioPatchLoad { .. }
            | Action::AudioPatchDelete { .. }
            | Action::AudioHelmPatchImport { .. }
            | Action::AudioHelmPatchExport { .. }
            | Action::AudioHelmBankImport { .. }
            | Action::AudioHelmBankExport { .. } => {}
            #[cfg(feature = "audio")]
            Action::AudioMidiRefresh => self.refresh_midi_devices(),
            #[cfg(feature = "audio")]
            Action::AudioMidiStart { ports } => self.start_midi(ports),
            #[cfg(feature = "audio")]
            Action::AudioMidiStop => self.stop_midi(),
            #[cfg(feature = "audio")]
            Action::AudioRenderTestTone { path } => self.save_test_tone_wav(&path),
            #[cfg(feature = "audio")]
            Action::AudioRenderPatchWav { path, patch } => self.save_patch_wav(&path, &patch),
            Action::SetPage(page) => {
                self.config.ui.last_page = page.slug().to_owned();
                let _ = store::save(&self.paths, &self.config);
            }
            Action::CopyText(_) => {}
            Action::SetTheme(theme) => {
                self.config.ui.theme = theme;
                self.save_config();
            }
            Action::SaveSettings(config) => {
                self.config = *config;
                self.save_config();
            }
            Action::RefreshAll => {
                self.refresh_static();
                self.refresh_async();
            }
            #[cfg(feature = "pdf")]
            Action::OpenDocument(rel) => self.open_document(rel),
            #[cfg(feature = "pdf")]
            Action::ReaderPage(page) => self.reader_page(page),
            #[cfg(feature = "pdf")]
            Action::ReaderZoom(zoom) => self.reader_zoom(zoom),
            #[cfg(feature = "pdf")]
            Action::ReaderClose => self.reader_close(),
            #[cfg(feature = "doc")]
            Action::ConvertMarkdown {
                inputs,
                options,
                output,
            } => self.convert_markdown(&inputs, options, output),
            #[cfg(feature = "doc")]
            Action::DismissConvertPrompt => {
                let _ = self.events.send(Event::DocProcPromptClear);
            }
            #[cfg(feature = "doc")]
            Action::PreviewSources { inputs } => self.preview_sources(inputs),
            #[cfg(feature = "net")]
            Action::DownloadMedia {
                url,
                variant,
                open_after,
            } => self.download_media(&url, variant, open_after),
            #[cfg(feature = "net")]
            Action::ProbeMedia(url) => self.probe_media(&url),
            Action::OpenPath(path) => self.open_path(&path),
            Action::RevealPath(path) => {
                if let Err(error) = browser::reveal(std::path::Path::new(&path)) {
                    self.notice(error.to_string(), Tone::Danger);
                } else {
                    self.notice(format!("Revealed {}.", name_of(&path)), Tone::Ok);
                }
            }
            Action::OpenUrl(url) => {
                if let Err(error) = browser::open_url(&url, self.config.ui.browser) {
                    self.notice(error.to_string(), Tone::Danger);
                }
            }
            #[cfg(feature = "net")]
            Action::AiRefresh => self.refresh_ai(),
            #[cfg(feature = "net")]
            Action::AiSelectModel(model) => {
                let _ = self.events.send(Event::AiSelected(Some(model)));
            }
            #[cfg(feature = "net")]
            Action::AiPull(model) => self.pull_model(model),
            #[cfg(feature = "net")]
            Action::AiChat {
                model,
                message,
                context,
            } => self.chat(model, message, context),
            #[cfg(feature = "net")]
            Action::RunTool { name, arguments } => self.run_tool(name, arguments),
            #[cfg(feature = "net")]
            Action::DenyTool { name, arguments } => self.deny_tool(&name, &arguments),
            #[cfg(feature = "net")]
            Action::CancelTool => self.cancel_tool(),
            #[cfg(feature = "net")]
            Action::ToolCompleted {
                run_id,
                name,
                arguments,
                outcome,
            } => self.tool_completed(run_id, name, arguments, outcome),
            #[cfg(feature = "net")]
            Action::AiStop => {
                if let Some(stop) = self.chat_stop.clone() {
                    stop.abort();
                }
            }
            #[cfg(feature = "net")]
            Action::SessionNew => self.new_session(),
            #[cfg(feature = "net")]
            Action::SessionOpen(id) => self.open_session(&id),
            #[cfg(feature = "net")]
            Action::SessionDelete(id) => self.delete_session(&id),
            #[cfg(feature = "doc")]
            Action::BibStatus => {
                let state = bib::status(&self.config, &self.paths);
                let _ = self.events.send(Event::Bib(state));
            }
            #[cfg(feature = "doc")]
            Action::BibScan => self.bib_scan(),
            #[cfg(feature = "doc")]
            Action::BibUse(path) => self.bib_use(path),
            #[cfg(feature = "net")]
            Action::NetScan(target) => self.scan(target),
            #[cfg(feature = "net")]
            Action::NetCheck => self.check_internet(),
            #[cfg(feature = "net")]
            Action::NetCancel => {
                if let Some(cancel) = &self.net_cancel {
                    cancel.store(true, Ordering::Relaxed);
                }
            }
            Action::GitSync => self.git_sync(),
            Action::GitStatus => self.git_status(),
            Action::SetGitRoot(root) => {
                self.config.git.root = root.trim().to_owned();
                self.save_config();
                self.git_status();
            }
            Action::RunNative(task) => self.run_native(task),
            #[cfg(feature = "net")]
            Action::GithubSync(owners) => self.github_sync(&owners),
            Action::CancelJob(id) => {
                if let Some(cancel) = self.cancels.lock().ok().and_then(|map| map.get(&id).cloned()) {
                    cancel.store(true, Ordering::Relaxed);
                }
            }
            Action::ClearOutput => {
                let _ = self.events.send(Event::ClearOutput);
            }
            // A lean build has no handler for a capability's actions. They can still arrive
            // from a stored `last_page`, a drop or a queued message; ignoring one is the
            // honest answer, and the arm disappears when every capability is compiled.
            #[cfg(not(all(feature = "net", feature = "pdf", feature = "doc", feature = "sys")))]
            _ => {}
        }
    }

    pub(crate) fn save_config(&self) {
        match store::save(&self.paths, &self.config) {
            Ok(path) => {
                let _ = self.events.send(Event::Config(Box::new(self.config.clone())));
                if path == self.paths.config_file {
                    self.notice("Configuration saved.", Tone::Ok);
                } else {
                    // The file moved because the usual folder refused the write; saying
                    // "saved" without saying where would hide a setting that is not in
                    // the place the Settings page names.
                    self.notice(
                        format!(
                            "Configuration saved to {} because the usual folder is not writable.",
                            path.display()
                        ),
                        Tone::Slate,
                    );
                }
            }
            Err(error) => self.notice(format!("The configuration was not saved: {error}"), Tone::Danger),
        }
    }

    pub(crate) fn spawn_job(
        &mut self,
        label: String,
        work: impl FnOnce(&AtomicBool, &mut dyn FnMut(LogEntry)) + Send + 'static,
    ) -> JobId {
        let id = JobId(self.next_job.fetch_add(1, Ordering::Relaxed));
        let cancel = Arc::new(AtomicBool::new(false));
        if let Ok(mut map) = self.cancels.lock() {
            map.insert(id, cancel.clone());
        }
        let events = self.events.clone();
        let cancels = self.cancels.clone();
        let started_unix = store::now_unix();
        let _ = events.send(Event::JobStarted(JobRow {
            id,
            label,
            started_unix,
            progress: None,
            outcome: None,
        }));
        thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                work(&cancel, &mut |entry| {
                    let _ = events.send(Event::Line(entry));
                });
            }));
            let outcome = if result.is_err() {
                JobOutcome::Failed("The job stopped unexpectedly.".to_owned())
            } else if cancel.load(Ordering::Relaxed) {
                JobOutcome::Cancelled
            } else {
                JobOutcome::Ok
            };
            let _ = events.send(Event::JobFinished(id, outcome));
            if let Ok(mut map) = cancels.lock() {
                map.remove(&id);
            }
        });
        id
    }
}
