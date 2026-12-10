//! The worker: the only place that talks to the machine.
//!
//! The window sends [`Action`]s; the worker carries them out on its own threads and sends
//! [`Event`]s back. Nothing that can block runs on the frame.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use crate::domain::docproc::{ConvertReport, FolderPrompt, SourcePreview};
use crate::domain::settings::{AppConfig, DocConfig};
use crate::domain::state::{
    AiStatus, BibLibrary, BibState, ChatRole, ChatTurn, ChatUsage, DownloadsState, GitReport, JobId,
    JobOutcome, JobRow, LibraryState, Load, MediaReport, ReaderDocument, RenderedPage, SysFacts, Tone,
    ToolCallView, ToolOutcome,
};
use vn_core::output::LogEntry;
use vn_doc::ConvertOptions;

use crate::action::Action;
use crate::host::{
    bib, bibscan, browser, dependencies, docproc, downloads, git, github, library, media, net, ollama, paths,
    peripherals, reader, store, sys, tools,
};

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
    ReaderDoc(Load<ReaderDocument>),
    /// One rendered page of the open document.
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
    DocProc(Load<ConvertReport>),
    /// The Markdown the converter's preview is laid out from.
    DocProcSource(Load<SourcePreview>),
    /// A conversion needs a folder the operating system will accept.
    DocProcPrompt(Box<crate::domain::docproc::FolderPrompt>),
    /// The folder prompt was answered or dismissed.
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
    /// The conversation was cleared.
    ChatClear,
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
    Net {
        /// The scan's output lines.
        lines: Vec<String>,
        /// The hosts that answered, with the ports that completed a connection.
        hosts: Vec<vn_net::scan::Found>,
        /// Whether the scan is still running.
        running: bool,
    },
    /// One network line.
    NetLine(String),
    /// One host answered, as it answered.
    NetHost(vn_net::scan::Found),
    /// The internet check is running.
    NetChecking(bool),
    /// The internet check's answer.
    NetCheck(vn_net::connectivity::Connectivity),
    /// What the dependency check found.
    Dependencies(Vec<crate::domain::dependencies::Dependency>),
    /// What the peripheral check found.
    Peripherals(Vec<vn_sys::devices::Device>),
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
        thread::spawn(move || run(paths, config, action_rx, event_tx));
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
    cancels: Arc<Mutex<HashMap<JobId, Arc<AtomicBool>>>>,
    next_job: AtomicU64,
    chat_turns: Arc<Mutex<Vec<ChatTurn>>>,
    chat_model: Option<String>,
    chat_stop: Option<ollama::Stop>,
    net_cancel: Option<Arc<AtomicBool>>,
    net_lines: Vec<String>,
    reader_rel: Option<String>,
    reader_page: usize,
    reader_zoom: f32,
}

fn run(paths: paths::Paths, config: AppConfig, actions: mpsc::Receiver<Action>, events: mpsc::Sender<Event>) {
    let state = State {
        paths,
        config,
        events: events.clone(),
        cancels: Arc::new(Mutex::new(HashMap::new())),
        next_job: AtomicU64::new(1),
        chat_turns: Arc::new(Mutex::new(Vec::new())),
        chat_model: None,
        chat_stop: None,
        net_cancel: None,
        net_lines: Vec::new(),
        reader_rel: None,
        reader_page: 0,
        reader_zoom: 1.0,
    };
    let mut state = state;
    state.refresh_static();
    state.refresh_async();

    while let Ok(action) = actions.recv() {
        state.handle(action);
    }
}

impl State {
    fn line(&self, entry: LogEntry) {
        let _ = store::append_log(&self.paths, entry.text());
        let _ = self.events.send(Event::Line(entry));
    }

    fn notice(&self, text: impl Into<String>, tone: Tone) {
        let _ = self.events.send(Event::Notice(text.into(), tone));
    }

    fn refresh_static(&mut self) {
        let _ = self.events.send(Event::Library(Load::Loading));
        let _ = self.events.send(Event::Downloads(Load::Loading));
        let library = library::scan(&self.paths);
        self.line(LogEntry::Info(format!(
            "[LIBRARY] {} documento(s) em {}",
            library.docs.len(),
            library.folder.as_deref().unwrap_or("—")
        )));
        let _ = self.events.send(Event::Library(Load::Ready(library)));
        let downloads = downloads::scan(&self.paths);
        self.line(LogEntry::Info(format!(
            "[DOWNLOADS] {} ficheiro(s) de mídia em downloads/",
            downloads.files.len()
        )));
        let _ = self.events.send(Event::Downloads(Load::Ready(downloads)));
        let bib_state = bib::status(&self.config, &self.paths);
        if let BibState::Ready(report) = &bib_state {
            self.line(LogEntry::Info(format!(
                "[BIB] {} entrada(s); {} citekey(s)",
                report.entries, report.citekeys
            )));
        }
        let _ = self.events.send(Event::Bib(bib_state));
    }

    fn refresh_async(&self) {
        let events = self.events.clone();
        thread::spawn(move || {
            let _ = events.send(Event::Sys(Load::Loading));
            let _ = events.send(Event::Sys(Load::Ready(sys::facts())));
        });
        let events = self.events.clone();
        let paths = self.paths.clone();
        let root = git_root(&self.config, &self.paths.home);
        thread::spawn(move || {
            let _ = events.send(Event::Git(Load::Loading));
            let report = git::status(root, &paths.home).map_err(|error| error.to_string());
            let _ = events.send(Event::Git(match report {
                Ok(report) => {
                    let _ = events.send(Event::Line(LogEntry::Info(format!(
                        "[GIT] {} repositório(s) em {}",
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
        let events = self.events.clone();
        let config = self.config.clone();
        thread::spawn(move || {
            let _ = fetch_ai(events, config);
        });
    }

    fn handle(&mut self, action: Action) {
        match action {
            // The reference application's own demonstrations are carried out by the frame,
            // where the job board and the graph document live, not by the worker.
            Action::ClearFinished | Action::SaveGraph => {}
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
            Action::OpenDocument(rel) => self.open_document(rel),
            Action::ReaderPage(page) => self.reader_page(page),
            Action::ReaderZoom(zoom) => self.reader_zoom(zoom),
            Action::ReaderClose => self.reader_close(),
            Action::ConvertMarkdown {
                inputs,
                options,
                output,
            } => self.convert_markdown(&inputs, options, output),
            Action::DismissConvertPrompt => {
                let _ = self.events.send(Event::DocProcPromptClear);
            }
            Action::PreviewSources { inputs } => self.preview_sources(inputs),
            Action::DownloadMedia {
                url,
                variant,
                open_after,
            } => self.download_media(&url, variant, open_after),
            Action::ProbeMedia(url) => self.probe_media(&url),
            Action::OpenPath(path) => self.open_path(&path),
            Action::RevealPath(path) => {
                if let Err(error) = browser::reveal(std::path::Path::new(&path)) {
                    self.notice(error.to_string(), Tone::Danger);
                } else {
                    self.notice(format!("Mostrei {}.", name_of(&path)), Tone::Ok);
                }
            }
            Action::OpenUrl(url) => {
                if let Err(error) = browser::open_url(&url, self.config.ui.browser) {
                    self.notice(error.to_string(), Tone::Danger);
                }
            }
            Action::AiRefresh => self.refresh_ai(),
            Action::AiSelectModel(model) => {
                let _ = self.events.send(Event::AiSelected(Some(model)));
            }
            Action::AiPull(model) => self.pull_model(model),
            Action::AiChat { model, message } => self.chat(model, message),
            Action::RunTool { name, arguments } => self.run_tool(name, arguments),
            Action::DenyTool { name, arguments } => self.deny_tool(&name, &arguments),
            Action::AiStop => {
                if let Some(stop) = self.chat_stop.clone() {
                    stop.abort();
                }
            }
            Action::AiReset => {
                if let Ok(mut turns) = self.chat_turns.lock() {
                    turns.clear();
                }
                let _ = self.events.send(Event::ChatClear);
            }
            Action::BibStatus => {
                let state = bib::status(&self.config, &self.paths);
                let _ = self.events.send(Event::Bib(state));
            }
            Action::BibScan => self.bib_scan(),
            Action::BibUse(path) => self.bib_use(path),
            Action::NetScan(target) => self.scan(target),
            Action::NetCheck => self.check_internet(),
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
            Action::GithubSync(owners) => self.github_sync(&owners),
            Action::CancelJob(id) => {
                if let Some(cancel) = self.cancels.lock().ok().and_then(|map| map.get(&id).cloned()) {
                    cancel.store(true, Ordering::Relaxed);
                }
            }
            Action::ClearOutput => {
                let _ = self.events.send(Event::ClearOutput);
            }
        }
    }

    fn save_config(&self) {
        match store::save(&self.paths, &self.config) {
            Ok(path) => {
                let _ = self.events.send(Event::Config(Box::new(self.config.clone())));
                if path == self.paths.config_file {
                    self.notice("Configuração guardada.", Tone::Ok);
                } else {
                    // The file moved because the usual folder refused the write; saying
                    // "saved" without saying where would hide a setting that is not in
                    // the place the Settings page names.
                    self.notice(
                        format!(
                            "Configuração guardada em {} porque a pasta habitual não é gravável.",
                            path.display()
                        ),
                        Tone::Slate,
                    );
                }
            }
            Err(error) => self.notice(format!("A configuração não foi guardada: {error}"), Tone::Danger),
        }
    }

    /// Open a PDF from `library/` in the reader.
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
        let label = format!("Abrir {rel}");
        self.spawn_job(label, move |cancel, report| {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            match reader::open(&paths, &rel) {
                Ok(document) => {
                    report(LogEntry::Info(format!(
                        "[LIBRARY] {} · {} página(s)",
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

    fn reader_page(&mut self, page: usize) {
        let Some(rel) = self.reader_rel.clone() else {
            return;
        };
        self.reader_page = page;
        self.render_reader_page(rel, page, self.reader_zoom);
    }

    fn reader_zoom(&mut self, percent: u16) {
        let zoom = (f32::from(percent) / 100.0).clamp(0.5, 3.0);
        self.reader_zoom = zoom;
        if let Some(rel) = self.reader_rel.clone() {
            self.render_reader_page(rel, self.reader_page, zoom);
        }
    }

    /// Download the media a link points at into `downloads/` beside the executable.
    fn download_media(&mut self, url: &str, variant: Option<usize>, open_after: bool) {
        let folder = self.paths.downloads_dir.clone();
        let paths = self.paths.clone();
        let events = self.events.clone();
        let url = url.to_owned();
        let label = "Descarregar".to_owned();
        let _ = events.send(Event::DownloadStarted);
        self.spawn_job(label, move |cancel, report| {
            let result = media::download(&url, &folder, variant, cancel, &mut |received, total| {
                let _ = events.send(Event::DownloadProgress { received, total });
            });
            match result {
                Ok(path) => {
                    downloads::remember_origin(&paths, &path, &url);
                    report(LogEntry::Info(format!(
                        "[DOWNLOADS] guardado em {}",
                        path.display()
                    )));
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
    fn probe_media(&mut self, url: &str) {
        let events = self.events.clone();
        let url = url.to_owned();
        let _ = events.send(Event::Probe(Load::Loading));
        self.spawn_job("Analisar".to_owned(), move |cancel, report| {
            match media::probe(&url, cancel) {
                Ok(report) => {
                    let _ = events.send(Event::Probe(Load::Ready(report)));
                }
                Err(error) => {
                    report(LogEntry::Error(format!("[ANALISAR] {error}")));
                    let _ = events.send(Event::Probe(Load::Failed(error.to_string())));
                }
            }
        });
    }

    /// Read the queued Markdown for the preview, off the frame.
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
                        format!("{count} PDF(s) criados; {warnings} aviso(s)."),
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

    fn render_reader_page(&mut self, rel: String, page: usize, zoom: f32) {
        let paths = self.paths.clone();
        let events = self.events.clone();
        let _ = events.send(Event::ReaderImage {
            page,
            zoom,
            image: Load::Loading,
        });
        let label = format!("Página {}", page + 1);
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

    fn refresh_ai(&mut self) {
        let events = self.events.clone();
        let config = self.config.clone();
        thread::spawn(move || {
            let _ = fetch_ai(events, config);
        });
    }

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

    /// One question, and the answer streamed back.
    fn chat(&mut self, model: String, message: String) {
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
    fn continue_chat(&mut self, model: String) {
        let history = self.history();
        self.stream_turn(
            model,
            "Usa o resultado da ferramenta para responder à pergunta anterior. Se precisares de \
             outra, pede-a."
                .to_owned(),
            history,
        );
    }

    /// Send one turn and stream the answer, wherever the turn came from.
    fn stream_turn(&mut self, model: String, message: String, history: Vec<(String, String)>) {
        self.chat_model = Some(model.clone());
        let _ = self.events.send(Event::ChatStart(model.clone()));
        let _ = self.events.send(Event::ChatBusy(true));

        let events = self.events.clone();
        let config = self.config.clone();
        let stop = ollama::Stop::new();
        self.chat_stop = Some(stop.clone());
        let offered = tools::spec();
        let system = self.system_prompt();
        // The conversation is one store, shared with the thread that appends the answer: a
        // second copy would be missing the answer when the next question read it.
        let turns = self.chat_turns.clone();
        thread::spawn(move || {
            let client = match ollama::Client::from_url(&config.ollama.host, config.ollama.allow_remote) {
                Ok(client) => client,
                Err(error) => {
                    let _ = events.send(Event::Notice(error.to_string(), Tone::Danger));
                    let _ = events.send(Event::ChatBusy(false));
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
            if result.is_ok() || partial {
                let turn = ChatTurn {
                    role: ChatRole::Assistant,
                    model: Some(model),
                    thinking: reasoning,
                    text,
                    tools: calls,
                    at: store::now_iso(),
                };
                if let Ok(mut shared) = turns.lock() {
                    shared.push(turn.clone());
                }
                let _ = events.send(Event::ChatAppend(turn));
            }
            let _ = events.send(Event::ChatStats(usage));
            let _ = events.send(Event::ChatBusy(false));
            if let Err(error) = result {
                if ollama::is_stopped(&error) {
                    let _ = events.send(Event::Notice("Resposta interrompida.".to_owned(), Tone::Slate));
                } else {
                    let sentence = if partial {
                        format!("A resposta ficou a meio: {error}")
                    } else {
                        error.to_string()
                    };
                    let _ = events.send(Event::Notice(sentence, Tone::Danger));
                }
            }
        });
    }

    /// The conversation as the model's message list, tool results included.
    fn history(&self) -> Vec<(String, String)> {
        let Ok(turns) = self.chat_turns.lock() else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        for turn in turns.iter() {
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
                    ToolOutcome::Failed(reason) => format!("falhou: {reason}"),
                    ToolOutcome::Denied => "a pessoa recusou a chamada.".to_owned(),
                };
                rows.push((
                    "system".to_owned(),
                    format!(
                        "Ferramenta `{}` com os argumentos {}: {result}",
                        call.name, call.arguments
                    ),
                ));
            }
        }
        rows
    }

    /// The configured system prompt with the tool protocol after it.
    fn system_prompt(&self) -> String {
        let base = self.config.prompts.system.as_deref().unwrap_or("").trim();
        if base.is_empty() {
            tools::protocol()
        } else {
            format!("{base}\n\n{}", tools::protocol())
        }
    }

    /// Append a turn to the one conversation the worker and the page share.
    fn push_turn(&self, turn: ChatTurn) {
        if let Ok(mut turns) = self.chat_turns.lock() {
            turns.push(turn.clone());
        }
        let _ = self.events.send(Event::ChatAppend(turn));
    }

    /// Run a tool the person approved, show the result, and let the model continue.
    fn run_tool(&mut self, name: String, arguments: String) {
        if !tools::is_known(&name) {
            self.notice(
                format!("A ferramenta `{name}` não existe nesta janela."),
                Tone::Danger,
            );
            return;
        }
        let outcome = tools::run(&name, &arguments, &self.paths, &self.config);
        if !self.resolve_tool(&name, &arguments, outcome) {
            return;
        }
        let Some(model) = self.chat_model.clone() else {
            return;
        };
        self.continue_chat(model);
    }

    /// Record a tool's outcome in the turn that asked for it, and tell the page.
    ///
    /// Returns whether a pending call was found, so a second click on the same card cannot
    /// run the tool twice.
    fn resolve_tool(&self, name: &str, arguments: &str, outcome: ToolOutcome) -> bool {
        let mut resolved = false;
        if let Ok(mut turns) = self.chat_turns.lock() {
            for turn in turns.iter_mut().rev() {
                let Some(call) = turn
                    .tools
                    .iter_mut()
                    .rev()
                    .find(|call| call.name == name && call.arguments == arguments && call.is_pending())
                else {
                    continue;
                };
                call.outcome = Some(outcome.clone());
                resolved = true;
                break;
            }
        }
        if resolved {
            let _ = self.events.send(Event::ChatToolResult {
                name: name.to_owned(),
                arguments: arguments.to_owned(),
                outcome,
            });
        }
        resolved
    }

    /// Refuse a tool the model proposed; the conversation stays where it was.
    fn deny_tool(&mut self, name: &str, arguments: &str) {
        let _ = self.resolve_tool(name, arguments, ToolOutcome::Denied);
    }
    /// Look for the bibliography managers, off the frame.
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
            NativeTask::Peripherals => self.check_peripherals(),
            NativeTask::OllamaCheck => self.check_ollama(),
        }
    }

    fn check_dependencies(&mut self) {
        let events = self.events.clone();
        self.spawn_job("Dependências".to_owned(), move |_cancel, report| {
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
                    "Todas as dependências estão instaladas.".to_owned(),
                    Tone::Ok,
                ));
            } else {
                let _ = events.send(Event::Notice(
                    format!(
                        "Em falta: {}. Instala com `winget install` ou o gestor do sistema.",
                        missing.join(", ")
                    ),
                    Tone::Danger,
                ));
            }
        });
    }

    fn check_peripherals(&mut self) {
        let events = self.events.clone();
        self.spawn_job(
            "Periféricos".to_owned(),
            move |_cancel, report| match peripherals::check() {
                Ok(devices) if devices.is_empty() => {
                    report(LogEntry::Info("[PERIPH] nenhum periférico ligado".to_owned()));
                    let _ = events.send(Event::Peripherals(devices));
                }
                Ok(devices) => {
                    for (kind, names) in vn_sys::devices::grouped(&devices) {
                        report(LogEntry::Info(format!(
                            "[PERIPH] {}: {}",
                            kind.label(),
                            names.join(", ")
                        )));
                    }
                    let _ = events.send(Event::Peripherals(devices));
                }
                Err(error) => report(LogEntry::Error(format!("[PERIPH] {error}"))),
            },
        );
    }

    fn check_ollama(&self) {
        let events = self.events.clone();
        let config = self.config.clone();
        thread::spawn(move || {
            let status = fetch_ai(events.clone(), config);
            let (text, tone) = match &status {
                AiStatus::Ready { host, models } => (
                    format!("Ollama está a responder em {host} · {} modelo(s).", models.len()),
                    Tone::Ok,
                ),
                AiStatus::Off { reason } => (format!("Ollama não está a responder: {reason}"), Tone::Danger),
                AiStatus::Unknown => ("Ollama não respondeu.".to_owned(), Tone::Slate),
            };
            let _ = events.send(Event::Notice(text, tone));
        });
    }

    fn github_sync(&mut self, owners: &str) {
        let names: Vec<String> = owners
            .split(|character: char| character == ',' || character.is_whitespace())
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect();
        if names.is_empty() {
            self.notice(
                "Escreve a conta ou a organização do GitHub.".to_owned(),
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
                    "[GIT] não consegui criar {}: {error}",
                    target_for_job.display()
                )));
                return;
            }
            match github::sync(&names, &target_for_job, cancel, &mut *report) {
                Ok(summary) => {
                    report(LogEntry::Info(format!(
                        "[GIT] {} clonado(s), {} actualizado(s), {} falha(s) em {}",
                        summary.cloned,
                        summary.pulled,
                        summary.failed,
                        target_for_job.display()
                    )));
                    let _ = events.send(Event::Notice(
                        format!(
                            "GitHub: {} clonado(s), {} actualizado(s) em {}.",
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
        self.spawn_job("Varrimento de portos".to_owned(), move |cancel, report| {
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
            Ok(()) => self.notice(format!("A abrir {}.", name_of(path)), Tone::Ok),
            Err(error) => self.notice(error.to_string(), Tone::Danger),
        }
    }

    /// Run the internet check off the frame: the name lookup and the probes block.
    fn check_internet(&self) {
        let _ = self.events.send(Event::NetChecking(true));
        let events = self.events.clone();
        thread::spawn(move || {
            let report = crate::host::connectivity::check();
            let reach = report.probes.iter().find(|probe| probe.ok).map_or_else(
                || "sem alcance".to_owned(),
                |probe| format!("{} em {} ms", probe.target, probe.milliseconds),
            );
            let names = report.dns.as_ref().map_or_else(
                || "sem nomes".to_owned(),
                |dns| {
                    format!(
                        "{} → {} endereço(s) em {} ms",
                        dns.host,
                        dns.addresses.len(),
                        dns.milliseconds
                    )
                },
            );
            let _ = events.send(Event::Line(LogEntry::Info(format!(
                "[NET] Internet: {} · {reach} · {names} · {} adaptador(es) com endereço",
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

/// The pixel width a page is rendered at, for a zoom.
fn render_width(zoom: f32) -> u32 {
    (760.0 * zoom).clamp(400.0, 2400.0) as u32
}

/// Read Ollama and tell the window what it found.
fn fetch_ai(events: mpsc::Sender<Event>, config: AppConfig) -> AiStatus {
    let status = ollama::Client::from_url(&config.ollama.host, config.ollama.allow_remote)
        .and_then(|client| client.status())
        .unwrap_or_else(|error| AiStatus::Off {
            reason: error.to_string(),
        });
    match &status {
        AiStatus::Ready { host, models } => {
            let _ = events.send(Event::Line(LogEntry::Info(format!(
                "[AI] Ollama em {host} · {} modelo(s)",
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
fn verdict_sentence(verdict: vn_net::connectivity::Verdict) -> &'static str {
    match verdict {
        vn_net::connectivity::Verdict::Online => "Ligado à internet.",
        vn_net::connectivity::Verdict::DnsOnly => {
            "Os nomes resolvem, mas nada responde: firewall ou encaminhamento."
        }
        vn_net::connectivity::Verdict::ReachOnly => "A rede responde, mas os nomes não resolvem: DNS.",
        vn_net::connectivity::Verdict::Offline => "Sem ligação à internet.",
    }
}
