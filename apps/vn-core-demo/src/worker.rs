//! The worker: the only place that talks to the machine.
//!
//! The window sends [`Action`]s; the worker carries them out on its own threads and sends
//! [`Event`]s back. Nothing that can block runs on the frame.

use std::collections::HashMap;
#[cfg(any(feature = "pdf", feature = "doc", feature = "net"))]
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

#[cfg(feature = "doc")]
use crate::domain::docproc::{ConvertReport, FolderPrompt, SourcePreview};
#[cfg(feature = "net")]
use crate::domain::session::{SessionFile, SessionSummary, StoredSession};
use crate::domain::settings::AppConfig;
#[cfg(feature = "doc")]
use crate::domain::settings::DocConfig;
use crate::domain::state::{
    AiStatus, BibLibrary, BibState, ChatTurn, ChatUsage, DownloadsState, GitReport, JobId, JobOutcome,
    JobRow, LibraryState, Load, MediaReport, SysFacts, Tone, ToolOutcome,
};
#[cfg(feature = "net")]
use crate::domain::state::{ChatRole, ToolCallView};
#[cfg(feature = "pdf")]
use crate::domain::state::{ReaderDocument, RenderedPage};
#[cfg(feature = "audio")]
use midir::{Ignore, MidiInput, MidiInputConnection};
#[cfg(feature = "audio")]
use vn_audio_io::Output;
use vn_core::output::LogEntry;
#[cfg(feature = "doc")]
use vn_doc::ConvertOptions;

use crate::action::Action;
#[cfg(feature = "sys")]
use crate::host::peripherals;
#[cfg(feature = "pdf")]
use crate::host::reader;
#[cfg(feature = "sys")]
use crate::host::sys;
#[cfg(feature = "doc")]
use crate::host::{bib, bibscan, docproc};
use crate::host::{browser, dependencies, git, library, paths, store};
#[cfg(feature = "net")]
use crate::host::{downloads, github, media, net, ollama, sessions, tools};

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
    paths: paths::Paths,
    config: AppConfig,
    events: mpsc::Sender<Event>,
    actions: mpsc::Sender<Action>,
    cancels: Arc<Mutex<HashMap<JobId, Arc<AtomicBool>>>>,
    next_job: AtomicU64,
    #[cfg(feature = "net")]
    sessions: Arc<Mutex<SessionFile>>,
    #[cfg(feature = "net")]
    session_seq: u64,
    #[cfg(feature = "net")]
    chat_model: Option<String>,
    #[cfg(feature = "net")]
    chat_context: Option<u64>,
    #[cfg(feature = "net")]
    chat_stop: Option<ollama::Stop>,
    #[cfg(feature = "net")]
    chat_active: Arc<AtomicBool>,
    #[cfg(feature = "net")]
    tool_run: Option<ToolRun>,
    #[cfg(feature = "net")]
    next_tool_run: u64,
    #[cfg(feature = "net")]
    net_cancel: Option<Arc<AtomicBool>>,
    #[cfg(feature = "net")]
    net_lines: Vec<String>,
    #[cfg(feature = "pdf")]
    reader_rel: Option<String>,
    #[cfg(feature = "pdf")]
    reader_page: usize,
    #[cfg(feature = "pdf")]
    reader_zoom: f32,
    #[cfg(feature = "audio")]
    audio: Option<Output>,
    #[cfg(feature = "audio")]
    midi: Vec<(String, MidiInputConnection<()>)>,
    #[cfg(feature = "audio")]
    midi_wanted: Vec<String>,
    #[cfg(feature = "audio")]
    midi_devices: Vec<String>,
    #[cfg(feature = "audio")]
    midi_last_connected: Vec<String>,
    #[cfg(feature = "audio")]
    midi_last_error: Option<String>,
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

/// The input ports the machine currently lists.
#[cfg(feature = "audio")]
fn list_midi_ports() -> Result<Vec<String>, String> {
    let input = MidiInput::new("vn-core-demo MIDI input")
        .map_err(|error| format!("could not open MIDI support: {error}"))?;
    let mut names = Vec::new();
    for port in input.ports() {
        match input.port_name(&port) {
            Ok(name) => names.push(name),
            Err(error) => names.push(format!("unreadable MIDI port: {error}")),
        }
    }
    Ok(names)
}

/// Open one named port; each port owns its connection so several can stay active together.
#[cfg(feature = "audio")]
fn open_midi_port(events: mpsc::Sender<Event>, name: &str) -> Result<MidiInputConnection<()>, String> {
    let mut input = MidiInput::new("vn-core-demo MIDI input")
        .map_err(|error| format!("could not open MIDI support: {error}"))?;
    input.ignore(Ignore::None);
    let port = input
        .ports()
        .into_iter()
        .find(|port| input.port_name(port).is_ok_and(|candidate| candidate == name))
        .ok_or_else(|| format!("MIDI input {name:?} is no longer available"))?;
    let sender = events.clone();
    input
        .connect(
            &port,
            "vn-core-demo input",
            move |_timestamp, message, _| {
                let _ = sender.send(Event::AudioMidiBytes(message.to_vec()));
            },
            (),
        )
        .map_err(|error| format!("could not open MIDI input {name:?}: {error}"))
}

impl State {
    /// The periodic worker work that does not come from an action.
    fn tick(&mut self) {
        #[cfg(feature = "audio")]
        self.poll_midi();
    }

    fn line(&self, entry: LogEntry) {
        let _ = store::append_log(&self.paths, entry.text());
        let _ = self.events.send(Event::Line(entry));
    }

    fn notice(&self, text: impl Into<String>, tone: Tone) {
        let _ = self.events.send(Event::Notice(text.into(), tone));
    }

    fn refresh_static(&mut self) {
        let _ = self.events.send(Event::Library(Load::Loading));
        #[cfg(feature = "net")]
        let _ = self.events.send(Event::Downloads(Load::Loading));
        let library = library::scan(&self.paths);
        self.line(LogEntry::Info(format!(
            "[LIBRARY] {} document(s) in {}",
            library.docs.len(),
            library.folder.as_deref().unwrap_or("—")
        )));
        let _ = self.events.send(Event::Library(Load::Ready(library)));
        #[cfg(feature = "net")]
        {
            let downloads = downloads::scan(&self.paths);
            self.line(LogEntry::Info(format!(
                "[DOWNLOADS] {} media file(s) in downloads/",
                downloads.files.len()
            )));
            let _ = self.events.send(Event::Downloads(Load::Ready(downloads)));
        }
        #[cfg(feature = "doc")]
        {
            let bib_state = bib::status(&self.config, &self.paths);
            if let BibState::Ready(report) = &bib_state {
                self.line(LogEntry::Info(format!(
                    "[BIB] {} entry(ies); {} citekey(s)",
                    report.entries, report.citekeys
                )));
            }
            let _ = self.events.send(Event::Bib(bib_state));
        }
    }

    fn refresh_async(&self) {
        #[cfg(feature = "sys")]
        {
            let events = self.events.clone();
            thread::spawn(move || {
                let _ = events.send(Event::Sys(Load::Loading));
                let _ = events.send(Event::Sys(Load::Ready(sys::facts())));
            });
        }
        let events = self.events.clone();
        let paths = self.paths.clone();
        let root = git_root(&self.config, &self.paths.home);
        thread::spawn(move || {
            let _ = events.send(Event::Git(Load::Loading));
            let report = git::status(root, &paths.home).map_err(|error| error.to_string());
            let _ = events.send(Event::Git(match report {
                Ok(report) => {
                    let _ = events.send(Event::Line(LogEntry::Info(format!(
                        "[GIT] {} repository(ies) in {}",
                        report.repos.len(),
                        report.root
                    ))));
                    Load::Ready(report)
                }
                Err(reason) => {
                    let _ = events.send(Event::Line(LogEntry::Error(format!("[GIT] {reason}"))));
                    Load::Failed(reason)
                }
            }));
        });
        #[cfg(feature = "net")]
        {
            let events = self.events.clone();
            let config = self.config.clone();
            thread::spawn(move || {
                let _ = fetch_ai(events, config);
            });
        }
    }

    #[cfg(feature = "audio")]
    fn refresh_audio_devices(&self) {
        let devices = match vn_audio_io::output_devices() {
            Ok(devices) => devices,
            Err(error) => {
                self.notice(format!("Could not list the audio devices: {error}"), Tone::Danger);
                Vec::new()
            }
        };
        let _ = self.events.send(Event::AudioDevices(devices));
    }

    #[cfg(feature = "audio")]
    fn refresh_midi_devices(&mut self) {
        match list_midi_ports() {
            Ok(devices) => {
                self.midi_devices = devices.clone();
                let _ = self.events.send(Event::AudioMidiDevices(devices));
                self.reconcile_midi();
            }
            Err(error) => {
                self.notice(format!("Could not list MIDI inputs: {error}"), Tone::Warn);
                self.midi_devices.clear();
                let _ = self.events.send(Event::AudioMidiDevices(Vec::new()));
            }
        }
    }

    #[cfg(feature = "audio")]
    fn start_midi(&mut self, ports: Vec<String>) {
        let mut wanted = Vec::new();
        for name in ports {
            let name = name.trim().to_owned();
            if !name.is_empty() && !wanted.contains(&name) {
                wanted.push(name);
            }
        }
        self.midi_wanted = wanted;
        self.midi.clear();
        self.reconcile_midi();
    }

    #[cfg(feature = "audio")]
    fn stop_midi(&mut self) {
        self.midi.clear();
        self.midi_wanted.clear();
        self.publish_midi_status(Vec::new(), None);
    }

    /// Refresh the available inputs and re-open any selected input that came back.
    #[cfg(feature = "audio")]
    fn poll_midi(&mut self) {
        if let Ok(devices) = list_midi_ports()
            && devices != self.midi_devices
        {
            self.midi_devices = devices.clone();
            let _ = self.events.send(Event::AudioMidiDevices(devices));
        }
        if !self.midi_wanted.is_empty() || !self.midi.is_empty() {
            self.reconcile_midi();
        }
    }

    /// Match the open connections to the selected names and the currently listed ports.
    ///
    /// A missing selected input is not an error: it stays in the wanted list so the next
    /// reconciliation after a hot-plug opens it without any user action. An open refusal is
    /// reported once, then retried on later ticks.
    #[cfg(feature = "audio")]
    fn reconcile_midi(&mut self) {
        let ports = match list_midi_ports() {
            Ok(ports) => ports,
            Err(error) => {
                self.publish_midi_status(self.midi_connected_names(), Some(error));
                return;
            }
        };
        self.midi
            .retain(|(name, _)| self.midi_wanted.contains(name) && ports.contains(name));
        let mut error = None;
        for name in self.midi_wanted.clone() {
            if self.midi.iter().any(|(open, _)| open == &name) || !ports.contains(&name) {
                continue;
            }
            match open_midi_port(self.events.clone(), &name) {
                Ok(connection) => self.midi.push((name, connection)),
                Err(refusal) => error = Some(refusal),
            }
        }
        self.publish_midi_status(self.midi_connected_names(), error);
    }

    #[cfg(feature = "audio")]
    fn midi_connected_names(&self) -> Vec<String> {
        self.midi.iter().map(|(name, _)| name.clone()).collect()
    }

    /// Send the connection answer only when the open set or the error changed.
    #[cfg(feature = "audio")]
    fn publish_midi_status(&mut self, connected: Vec<String>, error: Option<String>) {
        if connected != self.midi_last_connected || error != self.midi_last_error {
            self.midi_last_connected = connected.clone();
            self.midi_last_error = error.clone();
            let _ = self.events.send(Event::AudioMidiStatus { connected, error });
        }
    }

    #[cfg(feature = "audio")]
    fn stop_audio(&mut self) {
        self.audio = None;
        let _ = self.events.send(Event::AudioReady(None));
    }

    #[cfg(feature = "audio")]
    fn start_audio(&mut self, device: Option<String>, sample_rate: u32, buffer_frames: Option<u32>) {
        // A start replaces the old stream. Dropping it stops the device callback before the
        // new engine is even built, so two streams never hold the device at once.
        self.audio = None;
        let _ = self.events.send(Event::AudioReady(None));
        let engine = match crate::audio::test_signal_engine(sample_rate) {
            Ok(engine) => engine,
            Err(error) => {
                self.notice(format!("Could not build the audio engine: {error}"), Tone::Danger);
                return;
            }
        };
        let request = vn_audio_io::Request {
            device: device.into(),
            sample_rate,
            buffer_frames,
        };
        let graph = crate::audio::GraphSummary::of_engine(&engine);
        match Output::start_with_tap(request, engine, Some(crate::audio::SPECTRUM_TAP_FRAMES)) {
            Ok((output, tap)) => {
                let handle = output.handle();
                let info = handle.info().clone();
                let tap_attached = tap.is_some();
                self.audio = Some(output);
                let _ = self.events.send(Event::AudioReady(Some(crate::audio::AudioReady {
                    handle,
                    graph,
                    tap,
                })));
                self.line(LogEntry::Info(format!(
                    "[AUDIO] {} · {} Hz · {} channel(s) · {} · analysis {}",
                    info.device,
                    info.sample_rate,
                    info.channels,
                    info.sample_format,
                    if tap_attached { "on" } else { "no tap" }
                )));
            }
            Err(error) => {
                self.notice(format!("Could not start the audio: {error}"), Tone::Danger);
            }
        }
    }

    #[cfg(feature = "audio")]
    fn save_test_tone_wav(&self, requested: &str) {
        match crate::audio::render_test_tone_wav() {
            Ok(bytes) => self.write_wav(requested, &bytes),
            Err(error) => self.notice(format!("The test tone was not rendered: {error}"), Tone::Danger),
        }
    }

    #[cfg(feature = "audio")]
    fn save_patch_wav(&self, requested: &str, patch_json: &str) {
        let patch = match serde_json::from_str::<crate::audio::SynthPatch>(patch_json) {
            Ok(patch) => patch,
            Err(error) => {
                self.notice(
                    format!("The patch document was not readable: {error}"),
                    Tone::Danger,
                );
                return;
            }
        };
        match crate::audio::render_patch_wav(&patch) {
            Ok(bytes) => self.write_wav(requested, &bytes),
            Err(error) => self.notice(format!("The patch was not rendered: {error}"), Tone::Danger),
        }
    }

    #[cfg(feature = "audio")]
    fn write_wav(&self, requested: &str, bytes: &[u8]) {
        let relative = std::path::Path::new(requested);
        let path = if relative.is_absolute() {
            relative.to_path_buf()
        } else {
            self.paths.home.join(relative)
        };
        if let Some(parent) = path.parent()
            && let Err(error) = std::fs::create_dir_all(parent)
        {
            self.notice(
                format!("Could not create {}: {error}", parent.display()),
                Tone::Danger,
            );
            return;
        }
        match std::fs::write(&path, bytes) {
            Ok(()) => {
                self.line(LogEntry::Info(format!("[AUDIO] saved WAV {}", path.display())));
                self.notice(format!("Saved WAV: {}.", path.display()), Tone::Ok);
            }
            Err(error) => self.notice(
                format!("Could not write {}: {error}", path.display()),
                Tone::Danger,
            ),
        }
    }

    fn handle(&mut self, action: Action) {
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

    fn save_config(&self) {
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

    /// Open a PDF from `library/` in the reader.
    #[cfg(feature = "pdf")]
    fn open_document(&mut self, rel: String) {
        self.reader_rel = Some(rel.clone());
        self.reader_page = 0;
        self.reader_zoom = 1.0;
        let _ = self.events.send(Event::ReaderDoc(Load::Loading));
        let _ = self.events.send(Event::ReaderImage {
            page: 0,
            zoom: 1.0,
            image: Load::Loading,
        });
        let paths = self.paths.clone();
        let events = self.events.clone();
        let label = format!("Open {rel}");
        self.spawn_job(label, move |cancel, report| {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            match reader::open(&paths, &rel) {
                Ok(document) => {
                    report(LogEntry::Info(format!(
                        "[LIBRARY] {} · {} page(s)",
                        document.title,
                        document.pages.len()
                    )));
                    let _ = events.send(Event::ReaderDoc(Load::Ready(document)));
                    let image = reader::render(&paths, &rel, 0, render_width(1.0));
                    let _ = events.send(Event::ReaderImage {
                        page: 0,
                        zoom: 1.0,
                        image: match image {
                            Ok(image) => Load::Ready(image),
                            Err(error) => Load::Failed(error.to_string()),
                        },
                    });
                }
                Err(error) => {
                    report(LogEntry::Error(format!("[LIBRARY] {error}")));
                    let _ = events.send(Event::ReaderDoc(Load::Failed(error.to_string())));
                }
            }
        });
    }

    #[cfg(feature = "pdf")]
    fn reader_page(&mut self, page: usize) {
        let Some(rel) = self.reader_rel.clone() else {
            return;
        };
        self.reader_page = page;
        self.render_reader_page(rel, page, self.reader_zoom);
    }

    #[cfg(feature = "pdf")]
    fn reader_zoom(&mut self, percent: u16) {
        let zoom = (f32::from(percent) / 100.0).clamp(0.5, 3.0);
        self.reader_zoom = zoom;
        if let Some(rel) = self.reader_rel.clone() {
            self.render_reader_page(rel, self.reader_page, zoom);
        }
    }

    /// Download the media a link points at into `downloads/` beside the executable.
    #[cfg(feature = "net")]
    fn download_media(&mut self, url: &str, variant: Option<usize>, open_after: bool) {
        let folder = self.paths.downloads_dir.clone();
        let paths = self.paths.clone();
        let events = self.events.clone();
        let url = url.to_owned();
        let label = "Download".to_owned();
        let _ = events.send(Event::DownloadStarted);
        self.spawn_job(label, move |cancel, report| {
            let result = media::download(&url, &folder, variant, cancel, &mut |received, total| {
                let _ = events.send(Event::DownloadProgress { received, total });
            });
            match result {
                Ok(path) => {
                    downloads::remember_origin(&paths, &path, &url);
                    report(LogEntry::Info(format!("[DOWNLOADS] saved to {}", path.display())));
                    if open_after {
                        let _ = browser::open_path(&path);
                    }
                    let _ = events.send(Event::DownloadFinished {
                        file: Some(path.display().to_string()),
                        error: None,
                    });
                    let _ = events.send(Event::Downloads(Load::Ready(downloads::scan(&paths))));
                }
                Err(error) => {
                    report(LogEntry::Error(format!("[DOWNLOADS] {error}")));
                    let _ = events.send(Event::DownloadFinished {
                        file: None,
                        error: Some(error.to_string()),
                    });
                }
            }
        });
    }

    /// Inspect a link off the frame: the probe opens sockets and reads a container.
    #[cfg(feature = "net")]
    fn probe_media(&mut self, url: &str) {
        let events = self.events.clone();
        let url = url.to_owned();
        let _ = events.send(Event::Probe(Load::Loading));
        self.spawn_job("Analyze".to_owned(), move |cancel, report| {
            match media::probe(&url, cancel) {
                Ok(report) => {
                    let _ = events.send(Event::Probe(Load::Ready(report)));
                }
                Err(error) => {
                    report(LogEntry::Error(format!("[ANALYZE] {error}")));
                    let _ = events.send(Event::Probe(Load::Failed(error.to_string())));
                }
            }
        });
    }

    /// Read the queued Markdown for the preview, off the frame.
    #[cfg(feature = "doc")]
    fn preview_sources(&mut self, inputs: Vec<String>) {
        let events = self.events.clone();
        thread::spawn(move || {
            let _ = events.send(Event::DocProcSource(Load::Loading));
            let load = match docproc::read_sources(&inputs) {
                Ok(preview) => Load::Ready(preview),
                Err(error) => Load::Failed(error.to_string()),
            };
            let _ = events.send(Event::DocProcSource(load));
        });
    }

    /// Convert a Markdown file or folder to PDF.
    ///
    /// The output is `output/` beside the executable unless the person named a folder. Before
    /// any of the work starts, the folder is asked to take one small file: a folder this
    /// process may not write (a lowered-integrity window, a protected folder, a read-only
    /// drive) refuses the output, and the person is asked where to put the
    /// PDFs instead of reading an error after a conversion that never began.
    #[cfg(feature = "doc")]
    fn convert_markdown(&mut self, inputs: &[String], options: ConvertOptions, output: Option<String>) {
        let root = output
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map_or_else(|| self.paths.output_dir.clone(), PathBuf::from);
        if let Err(error) = docproc::prepare_output_root(&root) {
            let _ = self.events.send(Event::DocProcPrompt(Box::new(FolderPrompt {
                sources: inputs.to_vec(),
                options: options.clone(),
                refused: root.display().to_string(),
                default: self.paths.output_dir.display().to_string(),
                reason: error.to_string(),
                suggested: docproc::suggested_roots(&self.paths),
            })));
            return;
        }
        let _ = self.events.send(Event::DocProcPromptClear);
        // The next launch opens on the choices this conversion used: the template and the
        // overrides are the converter's preferences, so they are written where the settings
        // file keeps them. A refused write is not worth interrupting the job for.
        self.config.doc = DocConfig::from_options(&options);
        if store::save(&self.paths, &self.config).is_ok() {
            let _ = self.events.send(Event::Config(Box::new(self.config.clone())));
        }
        let paths = self.paths.clone();
        let inputs = inputs.to_vec();
        let events = self.events.clone();
        let _ = events.send(Event::DocProc(Load::Loading));
        self.spawn_job(
            "Markdown → PDF".to_owned(),
            move |cancel, report| match docproc::convert(&paths, &inputs, &root, &options, cancel, report) {
                Ok(result) => {
                    let count = result.files.len();
                    let warnings = result.warnings;
                    let folder = result.folder.clone();
                    let _ = events.send(Event::DocProc(Load::Ready(result)));
                    let _ = events.send(Event::Notice(
                        format!("{count} PDF(s) created; {warnings} warning(s)."),
                        Tone::Ok,
                    ));
                    if options.open_after {
                        let _ = browser::open_path(Path::new(&folder));
                    }
                }
                Err(error) => {
                    report(LogEntry::Error(format!("[DOC] {error}")));
                    let _ = events.send(Event::DocProc(Load::Failed(error.to_string())));
                }
            },
        );
    }

    #[cfg(feature = "pdf")]
    fn reader_close(&mut self) {
        self.reader_rel = None;
        self.reader_page = 0;
        self.reader_zoom = 1.0;
        let _ = self.events.send(Event::ReaderDoc(Load::Unknown));
        let _ = self.events.send(Event::ReaderImage {
            page: 0,
            zoom: 1.0,
            image: Load::Unknown,
        });
    }

    #[cfg(feature = "pdf")]
    fn render_reader_page(&mut self, rel: String, page: usize, zoom: f32) {
        let paths = self.paths.clone();
        let events = self.events.clone();
        let _ = events.send(Event::ReaderImage {
            page,
            zoom,
            image: Load::Loading,
        });
        let label = format!("Page {}", page + 1);
        self.spawn_job(label, move |_cancel, report| {
            match reader::render(&paths, &rel, page, render_width(zoom)) {
                Ok(image) => {
                    let _ = events.send(Event::ReaderImage {
                        page,
                        zoom,
                        image: Load::Ready(image),
                    });
                }
                Err(error) => {
                    report(LogEntry::Error(format!("[LIBRARY] {error}")));
                    let _ = events.send(Event::ReaderImage {
                        page,
                        zoom,
                        image: Load::Failed(error.to_string()),
                    });
                }
            }
        });
    }

    fn spawn_job(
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

    #[cfg(feature = "net")]
    fn refresh_ai(&mut self) {
        let events = self.events.clone();
        let config = self.config.clone();
        thread::spawn(move || {
            let _ = fetch_ai(events, config);
        });
    }

    #[cfg(feature = "net")]
    fn pull_model(&mut self, name: String) {
        let events = self.events.clone();
        let config = self.config.clone();
        let _ = events.send(Event::AiPulling(Some(name.clone())));
        self.spawn_job(format!("Download {name}"), move |cancel, report| {
            let client = match ollama::Client::from_url(&config.ollama.host, config.ollama.allow_remote) {
                Ok(client) => client,
                Err(error) => {
                    report(LogEntry::Error(error.to_string()));
                    let _ = events.send(Event::AiPulling(None));
                    return;
                }
            };
            let result = client.pull(&name, &mut |line| {
                report(LogEntry::Info(format!("[AI] {line}")));
                let _ = cancel;
            });
            if let Err(error) = result {
                report(LogEntry::Error(error.to_string()));
            }
            let _ = events.send(Event::AiPulling(None));
            if let Ok(status) = client.status() {
                let _ = events.send(Event::Ai(status));
            }
        });
    }

    /// Start a new conversation, keeping the one that was open.
    #[cfg(feature = "net")]
    fn new_session(&mut self) {
        if self.chat_active.load(Ordering::Relaxed) || self.tool_run.is_some() {
            self.notice("Wait for the answer before changing conversation.", Tone::Warn);
            return;
        }
        // An empty conversation is already a new one; a second click must not fill the list
        // with blanks that hold nothing.
        if self
            .sessions
            .lock()
            .ok()
            .and_then(|book| book.current().map(|session| session.turns.is_empty()))
            .unwrap_or(false)
        {
            self.send_restore();
            self.send_sessions();
            return;
        }
        let id = self.next_session_id();
        let now = store::now_iso();
        if let Ok(mut book) = self.sessions.lock() {
            book.new_session(&id, &now);
        }
        self.chat_context = None;
        self.save_sessions();
        self.send_restore();
        self.send_sessions();
    }

    /// Open a stored conversation.
    #[cfg(feature = "net")]
    fn open_session(&mut self, id: &str) {
        if self.chat_active.load(Ordering::Relaxed) || self.tool_run.is_some() {
            self.notice("Wait for the answer before changing conversation.", Tone::Warn);
            return;
        }
        let opened = self
            .sessions
            .lock()
            .map(|mut book| book.open(id))
            .unwrap_or(false);
        if opened {
            self.chat_context = None;
            self.adopt_current_model();
            self.save_sessions();
            self.send_restore();
            self.send_sessions();
        }
    }

    /// Delete a stored conversation, keeping the window on a valid one.
    #[cfg(feature = "net")]
    fn delete_session(&mut self, id: &str) {
        let current = self.current_session_id().as_deref() == Some(id);
        if current && (self.chat_active.load(Ordering::Relaxed) || self.tool_run.is_some()) {
            self.notice(
                "Wait for the answer before deleting this conversation.",
                Tone::Warn,
            );
            return;
        }
        let needs_new = self
            .sessions
            .lock()
            .map(|mut book| {
                book.delete(id);
                !book.has_current()
            })
            .unwrap_or(false);
        if needs_new {
            let next = self.next_session_id();
            if let Ok(mut book) = self.sessions.lock() {
                book.ensure(&next, &store::now_iso());
            }
        }
        self.save_sessions();
        if current {
            self.chat_context = None;
            self.adopt_current_model();
            self.send_restore();
        }
        self.send_sessions();
    }

    /// The model that last answered the open conversation, for a tool continuation after a
    /// session is opened or its predecessor deleted.
    #[cfg(feature = "net")]
    fn adopt_current_model(&mut self) {
        self.chat_model = self.sessions.lock().ok().and_then(|book| {
            book.current()
                .and_then(|session| session.turns.iter().rev().find_map(|turn| turn.model.clone()))
        });
    }

    /// A fresh identifier from the clock and a counter, so two in one second differ.
    #[cfg(feature = "net")]
    fn next_session_id(&mut self) -> String {
        loop {
            self.session_seq = self.session_seq.saturating_add(1);
            let id = format!("{}-{}", store::now_unix(), self.session_seq);
            let exists = self
                .sessions
                .lock()
                .map(|book| book.sessions.iter().any(|session| session.id == id))
                .unwrap_or(false);
            if !exists {
                return id;
            }
        }
    }

    /// The conversation the window is showing.
    #[cfg(feature = "net")]
    fn current_session_id(&self) -> Option<String> {
        self.sessions.lock().ok().and_then(|book| book.current.clone())
    }

    /// Write the book down. A failure is a line, not a dialog: the next turn tries again.
    #[cfg(feature = "net")]
    fn save_sessions(&self) {
        let snapshot = self.sessions.lock().ok().map(|book| book.clone());
        if let Some(book) = snapshot
            && let Err(error) = sessions::save(&self.paths, &book)
        {
            self.line(LogEntry::Error(format!(
                "[AI] could not save the conversations: {error}"
            )));
        }
    }

    /// Tell the page what the conversations file now holds.
    #[cfg(feature = "net")]
    fn send_sessions(&self) {
        if let Ok(book) = self.sessions.lock() {
            let _ = self.events.send(Event::Sessions(book.summaries()));
        }
    }

    /// Replace the page's conversation with the open one.
    #[cfg(feature = "net")]
    fn send_restore(&self) {
        let restore = self
            .sessions
            .lock()
            .ok()
            .and_then(|book| {
                book.current()
                    .map(|session| (session.turns.clone(), session.usage()))
            })
            .unwrap_or_default();
        let _ = self.events.send(Event::ChatRestore {
            turns: restore.0,
            usage: restore.1,
        });
        let _ = self.events.send(Event::ChatTrimmed(0));
    }

    /// One question, and the answer streamed back.
    #[cfg(feature = "net")]
    fn chat(&mut self, model: String, message: String, context: Option<u64>) {
        if self.chat_active.load(Ordering::Relaxed) || self.tool_run.is_some() {
            self.notice("Wait for the previous answer.", Tone::Warn);
            return;
        }
        self.chat_context = context;
        let history = self.history();
        let user_turn = ChatTurn {
            role: ChatRole::User,
            model: None,
            thinking: None,
            text: message.clone(),
            tools: Vec::new(),
            at: store::now_iso(),
        };
        self.push_turn(user_turn);
        self.stream_turn(model, message, history);
    }

    /// Ask the model to answer again, now that a tool result is in the conversation.
    #[cfg(feature = "net")]
    fn continue_chat(&mut self, model: String) {
        let history = self.history();
        self.stream_turn(
            model,
            "Use the tool result to answer the previous question. If you need another one, \
             ask for it."
                .to_owned(),
            history,
        );
    }

    /// Send one turn and stream the answer, wherever the turn came from.
    #[cfg(feature = "net")]
    fn stream_turn(&mut self, model: String, message: String, history: Vec<(String, String)>) {
        self.chat_model = Some(model.clone());
        let _ = self.events.send(Event::ChatStart(model.clone()));
        let _ = self.events.send(Event::ChatBusy(true));

        let events = self.events.clone();
        let config = self.config.clone();
        let stop = ollama::Stop::new();
        self.chat_stop = Some(stop.clone());
        self.chat_active.store(true, Ordering::Relaxed);
        let active = self.chat_active.clone();
        let system = self.system_prompt();
        let fitted = crate::domain::context::fit(&history, &message, &system, self.chat_context);
        let _ = self.events.send(Event::ChatTrimmed(fitted.dropped));
        let history = fitted.history;
        let num_ctx = Some(crate::domain::context::budget(self.chat_context));
        let offered = tools::spec();
        let book_handle = self.sessions.clone();
        let paths = self.paths.clone();
        let session_id = self.current_session_id();
        thread::spawn(move || {
            let client = match ollama::Client::from_url(&config.ollama.host, config.ollama.allow_remote) {
                Ok(client) => client,
                Err(error) => {
                    let _ = events.send(Event::Notice(error.to_string(), Tone::Danger));
                    let _ = events.send(Event::ChatBusy(false));
                    active.store(false, Ordering::Relaxed);
                    return;
                }
            };
            let mut answer = String::new();
            let mut thinking = String::new();
            let mut calls: Vec<ToolCallView> = Vec::new();
            let result = client.chat_stream(
                &model,
                Some(&system),
                &history,
                &message,
                &offered,
                num_ctx,
                &stop,
                &mut |delta| match delta {
                    ollama::ChatDelta::Content(piece) => {
                        answer.push_str(&piece);
                        let _ = events.send(Event::ChatContent(piece));
                    }
                    ollama::ChatDelta::Thinking(piece) => {
                        thinking.push_str(&piece);
                        let _ = events.send(Event::ChatThinking(piece));
                    }
                    ollama::ChatDelta::Tool(call) => {
                        calls.push(ToolCallView::pending(call.name.clone(), call.arguments.clone()));
                        let _ = events.send(Event::ChatTool {
                            name: call.name,
                            arguments: call.arguments,
                        });
                    }
                },
            );
            let stats = result.as_ref().copied().unwrap_or_default();
            let usage = ChatUsage {
                tokens: u64::from(stats.prompt_tokens) + u64::from(stats.reply_tokens),
                generated: u64::from(stats.reply_tokens),
                eval_nanos: stats.eval_nanos,
                prompt: u64::from(stats.prompt_tokens),
            };
            // Some models write the whole answer into the reasoning channel and leave
            // `content` empty; an answer that turned out to be empty is shown as the text,
            // because a turn nobody can read is not a turn.
            let mut text = answer;
            let mut reasoning = (!thinking.trim().is_empty()).then_some(thinking);
            if text.trim().is_empty()
                && let Some(reasoning) = reasoning.take()
            {
                text = reasoning;
            }
            // A reply that stopped halfway is still what the person watched arrive, so it
            // becomes a turn rather than a sentence in a corner.
            let partial = !text.trim().is_empty() || !calls.is_empty();
            let mut summaries = Vec::new();
            let mut still_current = false;
            if result.is_ok() || partial {
                let turn = ChatTurn {
                    role: ChatRole::Assistant,
                    model: Some(model),
                    thinking: reasoning,
                    text,
                    tools: calls,
                    at: store::now_iso(),
                };
                if let Ok(mut book) = book_handle.lock() {
                    if let Some(session) = session_id
                        .as_deref()
                        .and_then(|id| book.sessions.iter_mut().find(|session| session.id == id))
                    {
                        session.turns.push(turn.clone());
                        session.set_usage(usage);
                        session.updated = store::now_iso();
                    }
                    still_current = book.current.as_deref() == session_id.as_deref();
                    summaries = book.summaries();
                    let snapshot = book.clone();
                    drop(book);
                    let _ = sessions::save(&paths, &snapshot);
                }
                if still_current {
                    let _ = events.send(Event::ChatAppend(turn));
                }
            }
            let _ = events.send(Event::ChatStats(usage));
            if !summaries.is_empty() {
                let _ = events.send(Event::Sessions(summaries));
            }
            let _ = events.send(Event::ChatBusy(false));
            active.store(false, Ordering::Relaxed);
            if let Err(error) = result {
                if ollama::is_stopped(&error) {
                    let _ = events.send(Event::Notice("Answer interrupted.".to_owned(), Tone::Slate));
                } else {
                    let sentence = if partial {
                        format!("The answer was cut off: {error}")
                    } else {
                        error.to_string()
                    };
                    let _ = events.send(Event::Notice(sentence, Tone::Danger));
                }
            }
        });
    }

    /// The conversation as the model's message list, tool results included.
    #[cfg(feature = "net")]
    fn history(&self) -> Vec<(String, String)> {
        let Ok(book) = self.sessions.lock() else {
            return Vec::new();
        };
        let Some(session) = book.current() else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        for turn in &session.turns {
            let role = match turn.role {
                ChatRole::Assistant => "assistant",
                ChatRole::System => "system",
                ChatRole::User => "user",
            };
            rows.push((role.to_owned(), turn.text.clone()));
            for call in &turn.tools {
                let Some(outcome) = &call.outcome else {
                    continue;
                };
                let result = match outcome {
                    ToolOutcome::Done(text) => text.clone(),
                    ToolOutcome::Failed(reason) => format!("failed: {reason}"),
                    ToolOutcome::Denied => "the person declined the call.".to_owned(),
                    ToolOutcome::Cancelled => "the person cancelled the call.".to_owned(),
                };
                rows.push((
                    "system".to_owned(),
                    format!(
                        "Tool `{}` with the arguments {}: {result}",
                        call.name, call.arguments
                    ),
                ));
            }
        }
        rows
    }

    /// The configured system prompt with the tool protocol after it.
    #[cfg(feature = "net")]
    fn system_prompt(&self) -> String {
        let base = self.config.prompts.system.as_deref().unwrap_or("").trim();
        if base.is_empty() {
            tools::protocol()
        } else {
            format!("{base}\n\n{}", tools::protocol())
        }
    }

    /// Append a turn to the open conversation, write it down, and tell the page.
    #[cfg(feature = "net")]
    fn push_turn(&self, turn: ChatTurn) {
        if let Ok(mut book) = self.sessions.lock()
            && let Some(session) = book.current_mut()
        {
            if session.title.is_empty() && turn.role == ChatRole::User {
                session.title = StoredSession::title_from(std::slice::from_ref(&turn));
            }
            session.turns.push(turn.clone());
            session.updated = store::now_iso();
        }
        self.save_sessions();
        let _ = self.events.send(Event::ChatAppend(turn));
        self.send_sessions();
    }

    /// Run a tool the person approved, on its own thread, and let the model continue when it
    /// finishes. The worker's action loop stays free: Stop and another page's work still run
    /// while a slow folder is being read.
    #[cfg(feature = "net")]
    fn run_tool(&mut self, name: String, arguments: String) {
        if self.tool_run.is_some() {
            self.notice("A tool is already running.", Tone::Warn);
            return;
        }
        if !tools::is_known(&name) {
            self.notice(
                format!("The tool `{name}` does not exist in this window."),
                Tone::Danger,
            );
            return;
        }
        if !self.mark_tool_running(&name, &arguments) {
            return;
        }
        let id = self.next_tool_run;
        self.next_tool_run = self.next_tool_run.saturating_add(1);
        let cancel = Arc::new(AtomicBool::new(false));
        self.tool_run = Some(ToolRun {
            id,
            name: name.clone(),
            arguments: arguments.clone(),
            cancel: cancel.clone(),
        });
        let _ = self.events.send(Event::ChatBusy(true));

        let paths = self.paths.clone();
        let config = self.config.clone();
        let work_name = name.clone();
        let work_arguments = arguments.clone();
        let work_cancel = cancel.clone();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let outcome = tools::run(&work_name, &work_arguments, &paths, &config, &work_cancel);
            let _ = tx.send(outcome);
        });
        let actions = self.actions.clone();
        thread::spawn(move || {
            let outcome = match rx.recv_timeout(TOOL_TIMEOUT) {
                Ok(outcome) => outcome,
                Err(_) => {
                    cancel.store(true, Ordering::Relaxed);
                    ToolOutcome::Failed("timed out (30 s).".to_owned())
                }
            };
            let _ = actions.send(Action::ToolCompleted {
                run_id: id,
                name,
                arguments,
                outcome,
            });
        });
    }

    /// Mark the newest open call as running, and tell the page.
    #[cfg(feature = "net")]
    fn mark_tool_running(&self, name: &str, arguments: &str) -> bool {
        let mut found = false;
        if let Ok(mut book) = self.sessions.lock()
            && let Some(session) = book.current_mut()
        {
            for turn in session.turns.iter_mut().rev() {
                let Some(call) = turn
                    .tools
                    .iter_mut()
                    .rev()
                    .find(|call| call.name == name && call.arguments == arguments && call.is_open())
                else {
                    continue;
                };
                call.running = true;
                found = true;
                break;
            }
        }
        if found {
            self.save_sessions();
            let _ = self.events.send(Event::ChatToolRunning {
                name: name.to_owned(),
                arguments: arguments.to_owned(),
            });
        }
        found
    }

    /// A tool finished: resolve its card, and ask the model to answer with the result.
    #[cfg(feature = "net")]
    fn tool_completed(&mut self, run_id: u64, name: String, arguments: String, outcome: ToolOutcome) {
        if !self.tool_run.as_ref().is_some_and(|run| run.id == run_id) {
            return;
        }
        self.tool_run = None;
        let cancelled = matches!(outcome, ToolOutcome::Cancelled);
        self.resolve_tool(&name, &arguments, outcome);
        if cancelled {
            let _ = self.events.send(Event::ChatBusy(false));
            self.notice("Tool cancelled.", Tone::Slate);
        } else if let Some(model) = self.chat_model.clone() {
            self.continue_chat(model);
        }
    }

    /// Stop a running tool. Its thread sees the flag at the next bounded step and its late
    /// result is ignored, because the run identifier no longer matches.
    #[cfg(feature = "net")]
    fn cancel_tool(&mut self) {
        let Some(run) = self.tool_run.take() else {
            return;
        };
        run.cancel.store(true, Ordering::Relaxed);
        self.resolve_tool(&run.name, &run.arguments, ToolOutcome::Cancelled);
        let _ = self.events.send(Event::ChatBusy(false));
        self.notice("Tool cancelled.", Tone::Slate);
    }

    /// Record a tool's outcome in the turn that asked for it, and tell the page.
    ///
    /// Returns whether an open call was found, so a second click on the same card cannot run
    /// the tool twice.
    #[cfg(feature = "net")]
    fn resolve_tool(&self, name: &str, arguments: &str, outcome: ToolOutcome) -> bool {
        let mut resolved = false;
        if let Ok(mut book) = self.sessions.lock()
            && let Some(session) = book.current_mut()
        {
            for turn in session.turns.iter_mut().rev() {
                let Some(call) = turn
                    .tools
                    .iter_mut()
                    .rev()
                    .find(|call| call.name == name && call.arguments == arguments && call.is_open())
                else {
                    continue;
                };
                call.outcome = Some(outcome.clone());
                call.running = false;
                resolved = true;
                break;
            }
        }
        if resolved {
            self.save_sessions();
            let _ = self.events.send(Event::ChatToolResult {
                name: name.to_owned(),
                arguments: arguments.to_owned(),
                outcome,
            });
        }
        resolved
    }

    /// Refuse a tool the model proposed; the conversation stays where it was.
    #[cfg(feature = "net")]
    fn deny_tool(&mut self, name: &str, arguments: &str) {
        let _ = self.resolve_tool(name, arguments, ToolOutcome::Denied);
    }
    /// Look for the bibliography managers, off the frame.
    #[cfg(feature = "doc")]
    fn bib_scan(&mut self) {
        let events = self.events.clone();
        let paths = self.paths.clone();
        thread::spawn(move || {
            let _ = events.send(Event::BibLibraries(Load::Loading));
            let found = bibscan::scan(&paths);
            let _ = events.send(Event::BibLibraries(Load::Ready(found)));
        });
    }

    /// Point the bibliography at a `.bib` the scan found.
    #[cfg(feature = "doc")]
    fn bib_use(&mut self, path: String) {
        self.config.zotero.bib_path = Some(path);
        self.save_config();
        let state = bib::status(&self.config, &self.paths);
        let _ = self.events.send(Event::Bib(state));
    }

    fn git_status(&self) {
        let events = self.events.clone();
        let home = self.paths.home.clone();
        let root = git_root(&self.config, &home);
        thread::spawn(move || {
            let _ = events.send(Event::Git(Load::Loading));
            let report = git::status(root, &home).map_err(|error| error.to_string());
            let _ = events.send(Event::Git(match report {
                Ok(report) => Load::Ready(report),
                Err(reason) => Load::Failed(reason),
            }));
        });
    }

    fn git_sync(&mut self) {
        let events = self.events.clone();
        let home = self.paths.home.clone();
        let root = git_root(&self.config, &home);
        self.spawn_job("git pull --ff-only".to_owned(), move |_cancel, report| {
            if let Err(error) = git::sync(root, &home, &mut |entry| report(entry)) {
                report(LogEntry::Error(error.to_string()));
            }
            let _ = events;
        });
    }

    /// Run a task that lives in the process.
    fn run_native(&mut self, task: crate::domain::tasks::NativeTask) {
        use crate::domain::tasks::NativeTask;
        match task {
            NativeTask::Dependencies => self.check_dependencies(),
            NativeTask::Peripherals => {
                #[cfg(feature = "sys")]
                self.check_peripherals();
            }
            NativeTask::OllamaCheck => {
                #[cfg(feature = "net")]
                self.check_ollama();
            }
        }
    }

    fn check_dependencies(&mut self) {
        let events = self.events.clone();
        self.spawn_job("Dependencies".to_owned(), move |_cancel, report| {
            let found = dependencies::check();
            let mut missing = Vec::new();
            for dependency in &found {
                report(LogEntry::Info(dependency.line()));
                if dependency.is_problem() {
                    missing.push(dependency.program);
                }
            }
            let _ = events.send(Event::Dependencies(found));
            if missing.is_empty() {
                let _ = events.send(Event::Notice(
                    "All dependencies are installed.".to_owned(),
                    Tone::Ok,
                ));
            } else {
                let _ = events.send(Event::Notice(
                    format!(
                        "Missing: {}. Install with `winget install` or the system's package manager.",
                        missing.join(", ")
                    ),
                    Tone::Danger,
                ));
            }
        });
    }

    #[cfg(feature = "sys")]
    fn check_peripherals(&mut self) {
        let events = self.events.clone();
        self.spawn_job(
            "Peripherals".to_owned(),
            move |_cancel, report| match peripherals::check() {
                Ok(devices) if devices.is_empty() => {
                    report(LogEntry::Info("[PERIPH] no peripheral connected".to_owned()));
                    let _ = events.send(Event::Peripherals(devices));
                }
                Ok(devices) => {
                    for (kind, names) in vn_sys::devices::grouped(&devices) {
                        report(LogEntry::Info(format!(
                            "[PERIPH] {}: {}",
                            device_kind_label(kind),
                            names.join(", ")
                        )));
                    }
                    let _ = events.send(Event::Peripherals(devices));
                }
                Err(error) => report(LogEntry::Error(format!("[PERIPH] {error}"))),
            },
        );
    }

    #[cfg(feature = "net")]
    fn check_ollama(&self) {
        let events = self.events.clone();
        let config = self.config.clone();
        thread::spawn(move || {
            let status = fetch_ai(events.clone(), config);
            let (text, tone) = match &status {
                AiStatus::Ready { host, models } => (
                    format!("Ollama is answering at {host} · {} model(s).", models.len()),
                    Tone::Ok,
                ),
                AiStatus::Off { reason } => (format!("Ollama is not answering: {reason}"), Tone::Danger),
                AiStatus::Unknown => ("Ollama did not answer.".to_owned(), Tone::Slate),
            };
            let _ = events.send(Event::Notice(text, tone));
        });
    }

    #[cfg(feature = "net")]
    fn github_sync(&mut self, owners: &str) {
        let names: Vec<String> = owners
            .split(|character: char| character == ',' || character.is_whitespace())
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect();
        if names.is_empty() {
            self.notice(
                "Enter the GitHub account or organization.".to_owned(),
                Tone::Danger,
            );
            return;
        }
        let target = self
            .paths
            .desktop
            .join(format!("git-backup-{}", store::now_unix()));
        let label = format!("GitHub: {}", names.join(", "));
        let target_for_job = target.clone();
        let events = self.events.clone();
        self.spawn_job(label, move |cancel, report| {
            if let Err(error) = std::fs::create_dir_all(&target_for_job) {
                report(LogEntry::Error(format!(
                    "[GIT] could not create {}: {error}",
                    target_for_job.display()
                )));
                return;
            }
            match github::sync(&names, &target_for_job, cancel, &mut *report) {
                Ok(summary) => {
                    report(LogEntry::Info(format!(
                        "[GIT] {} cloned, {} updated, {} failed in {}",
                        summary.cloned,
                        summary.pulled,
                        summary.failed,
                        target_for_job.display()
                    )));
                    let _ = events.send(Event::Notice(
                        format!(
                            "GitHub: {} cloned, {} updated in {}.",
                            summary.cloned,
                            summary.pulled,
                            target_for_job.display()
                        ),
                        if summary.failed == 0 {
                            Tone::Ok
                        } else {
                            Tone::Danger
                        },
                    ));
                }
                Err(error) => {
                    report(LogEntry::Error(format!("[GIT] {error}")));
                    let _ = events.send(Event::Notice(error.to_string(), Tone::Danger));
                }
            }
        });
    }

    #[cfg(feature = "net")]
    fn scan(&mut self, target: String) {
        let target = target.trim().to_owned();
        let cancel = Arc::new(AtomicBool::new(false));
        self.net_cancel = Some(cancel.clone());
        self.net_lines.clear();
        let _ = self.events.send(Event::Net {
            lines: Vec::new(),
            hosts: Vec::new(),
            running: true,
        });
        let events = self.events.clone();
        let scan_target = (!target.is_empty()).then_some(target);
        self.spawn_job("Port scan".to_owned(), move |cancel, report| {
            let mut lines = Vec::new();
            let found = events.clone();
            let result = net::scan(
                scan_target,
                &mut |entry| {
                    report(entry.clone());
                    lines.push(entry.text().to_owned());
                    let _ = events.send(Event::NetLine(entry.text().to_owned()));
                },
                &|host: &vn_net::scan::Found| {
                    // A host that answered is known minutes before the last dead one times
                    // out: the page gets it now, and the raw view gets its line with it.
                    let _ = found.send(Event::NetHost(host.clone()));
                    let list = host
                        .ports
                        .iter()
                        .map(u16::to_string)
                        .collect::<Vec<_>>()
                        .join(",");
                    let _ = found.send(Event::NetLine(format!("{} -> [{list}]", host.host)));
                },
                cancel,
            );
            let hosts = match result {
                Ok((hosts, _outcome)) => hosts,
                Err(error) => {
                    report(LogEntry::Error(error.to_string()));
                    let _ = events.send(Event::Notice(error.to_string(), Tone::Danger));
                    Vec::new()
                }
            };
            let _ = events.send(Event::Net {
                lines,
                hosts,
                running: false,
            });
        });
    }

    /// Open a file or a folder, and say what happened.
    ///
    /// A success is worth a notice as much as a failure is: the operating system's opener
    /// returns success even when nothing appears, so without an answer the person cannot
    /// tell a click that worked from a button that does nothing.
    fn open_path(&self, path: &str) {
        match browser::open_path(std::path::Path::new(path)) {
            Ok(()) => self.notice(format!("Opening {}.", name_of(path)), Tone::Ok),
            Err(error) => self.notice(error.to_string(), Tone::Danger),
        }
    }

    /// Run the internet check off the frame: the name lookup and the probes block.
    #[cfg(feature = "net")]
    fn check_internet(&self) {
        let _ = self.events.send(Event::NetChecking(true));
        let events = self.events.clone();
        thread::spawn(move || {
            let report = crate::host::connectivity::check();
            let reach = report.probes.iter().find(|probe| probe.ok).map_or_else(
                || "no reach".to_owned(),
                |probe| format!("{} in {} ms", probe.target, probe.milliseconds),
            );
            let names = report.dns.as_ref().map_or_else(
                || "no names".to_owned(),
                |dns| {
                    format!(
                        "{} → {} address(es) in {} ms",
                        dns.host,
                        dns.addresses.len(),
                        dns.milliseconds
                    )
                },
            );
            let _ = events.send(Event::Line(LogEntry::Info(format!(
                "[NET] Internet: {} · {reach} · {names} · {} adapter(s) with an address",
                verdict_sentence(report.verdict()),
                report.connected_adapters()
            ))));
            let _ = events.send(Event::NetCheck(report));
        });
    }
}

/// The folder the git repositories are read from, when the configuration names one.
///
/// Empty is not a folder: it is the historical default of `~/dev`, which `git` owns.
fn git_root(config: &AppConfig, home: &std::path::Path) -> Option<std::path::PathBuf> {
    let root = config.git.root.trim();
    (!root.is_empty()).then(|| git::expand(root, home))
}

/// The word the peripheral log uses for a device kind.
#[cfg(feature = "sys")]
fn device_kind_label(kind: vn_sys::devices::Kind) -> &'static str {
    match kind {
        vn_sys::devices::Kind::Monitor => "Monitor",
        vn_sys::devices::Kind::Mouse => "Mouse",
        vn_sys::devices::Kind::Keyboard => "Keyboard",
        vn_sys::devices::Kind::Camera => "Camera",
        vn_sys::devices::Kind::Audio => "Audio",
        vn_sys::devices::Kind::Printer => "Printer",
        vn_sys::devices::Kind::Bluetooth => "Bluetooth",
        vn_sys::devices::Kind::Storage => "Storage",
        vn_sys::devices::Kind::Usb => "USB",
    }
}

/// The pixel width a page is rendered at, for a zoom.
#[cfg(feature = "pdf")]
fn render_width(zoom: f32) -> u32 {
    (760.0 * zoom).clamp(400.0, 2400.0) as u32
}

/// Read Ollama and tell the window what it found.
#[cfg(feature = "net")]
fn fetch_ai(events: mpsc::Sender<Event>, config: AppConfig) -> AiStatus {
    let status = ollama::Client::from_url(&config.ollama.host, config.ollama.allow_remote)
        .and_then(|client| client.status())
        .unwrap_or_else(|error| AiStatus::Off {
            reason: error.to_string(),
        });
    match &status {
        AiStatus::Ready { host, models } => {
            let _ = events.send(Event::Line(LogEntry::Info(format!(
                "[AI] Ollama at {host} · {} model(s)",
                models.len()
            ))));
        }
        AiStatus::Off { reason } => {
            let _ = events.send(Event::Line(LogEntry::Error(format!("[AI] {reason}"))));
        }
        AiStatus::Unknown => {}
    }
    let _ = events.send(Event::Ai(status.clone()));
    status
}

/// The last component of a path, for a sentence a person reads.
fn name_of(value: &str) -> String {
    std::path::Path::new(value)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(value)
        .to_owned()
}

/// The verdict as one sentence: the suite names the bucket and the window writes the words.
#[cfg(feature = "net")]
fn verdict_sentence(verdict: vn_net::connectivity::Verdict) -> &'static str {
    match verdict {
        vn_net::connectivity::Verdict::Online => "Connected to the internet.",
        vn_net::connectivity::Verdict::DnsOnly => "Names resolve, but nothing answers: firewall or routing.",
        vn_net::connectivity::Verdict::ReachOnly => "The network answers, but names do not resolve: DNS.",
        vn_net::connectivity::Verdict::Offline => "No internet connection.",
    }
}
