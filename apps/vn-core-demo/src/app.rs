//! The application's state and frame loop.
//!
//! One window, two halves: the reference application's own state — the chrome, the job
//! board, the live log, the graph worksheet — and the product's, which is a [`World`] built
//! by the worker and drawn by [`crate::pages`]. The frame reduces both, hands the screen to
//! the page that draws it, and carries out what the page asked for.

use std::time::{Duration, Instant};

use vn_core::notice::{Notice, Tone};
use vn_graph::{GraphFile, Limits};
use vn_platform::instance::InstanceGuard;
use vn_platform::log::LogHandle;
use vn_platform::paths::Paths;
use vn_platform::store::JsonFile;
use vn_shell::chrome::{Chrome, FrameOutput, ShellEvent, View};
use vn_shell::geometry::{GeometryLimits, GeometryPrefs, WindowState};
use vn_shell::jobs::{JobEvent, Jobs};
use vn_shell::logs::Logs;
use vn_shell::meta::AppMeta;
use vn_shell::prefs::Prefs;

use crate::action::{Action, Screen};
use crate::domain::settings::AppConfig;
use crate::graph::GraphSession;
#[cfg(feature = "audio")]
use crate::host::helm;
#[cfg(feature = "audio")]
use crate::host::patches;
use crate::host::paths::Paths as HostPaths;
use crate::pages::{self, DemoState};
use crate::window::Window as PageState;
use crate::worker::{Event, Worker};
use crate::world::{PathsView, World};

/// The application: chrome state, the world, the job board, the preferences and the log.
pub struct App {
    chrome: Chrome,
    jobs: Jobs,
    prefs: Prefs,
    geometry: GeometryPrefs,
    window: WindowState,
    geometry_changed: Option<Instant>,
    paths: Paths,
    /// Set once the data folder refused a write: settings then live in memory for this
    /// session, and retrying would only repeat the same failure and the same notice.
    settings_read_only: bool,
    /// The live log, and the handle that keeps the writer alive for the life of the window.
    logs: Logs,
    notice: Option<Notice>,
    graph: GraphSession,
    /// The graph document, and the file it is saved to.
    graph_file: JsonFile<GraphFile>,
    /// The facts the product's pages draw.
    world: World,
    /// The controls the product's pages hold: a filter, a composer, the conversion options.
    pages: PageState,
    /// The configuration in force, as the worker last read or wrote it.
    config: AppConfig,
    /// The only thread that touches the machine.
    worker: Worker,
    started: Instant,
    _guard: Option<InstanceGuard>,
}

impl App {
    /// Build the application after the brand has been installed.
    ///
    /// The arguments are the launch sequence itself — the brand, the folders, the lock, the
    /// preferences, the configuration and the two facts a screenshot mode pins. A struct
    /// holding them would be the same list with a name and one more import.
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn new(
        meta: AppMeta,
        prefs: Prefs,
        geometry: GeometryPrefs,
        host: HostPaths,
        log: Option<LogHandle>,
        guard: Option<InstanceGuard>,
        context: egui::Context,
        config: AppConfig,
        config_error: Option<String>,
        initial: Option<Screen>,
        dark: bool,
    ) -> Self {
        let mut chrome = Chrome::new(meta, initial.unwrap_or(Screen::Overview), prefs.value());
        // `--page` wins over the remembered screen: the flag exists to open a named page, and a
        // chrome that preferred the preferences file would ignore it on every launch after the
        // first — which is exactly how a screenshot of one page came out as another.
        if let Some(screen) = initial {
            chrome.set_screen(screen);
        }
        chrome.set_dark(dark);
        let window = WindowState::new(
            *geometry.value(),
            GeometryLimits::from_brand(&meta.brand.geometry),
        );
        let settings_read_only = host.read_only;
        let graph_file = JsonFile::new(host.data_file("graph.json"));
        let paths: Paths = (*host).clone();
        let mut world = World {
            settings: config.clone(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            error: config_error,
            ..World::default()
        };
        world.paths = PathsView {
            config: host.config_file.display().to_string(),
            data: host.data_dir.display().to_string(),
            sessions: host.sessions_dir.display().to_string(),
            repo: host.repo_root.as_ref().map(|path| path.display().to_string()),
            library: host.library_dir.as_ref().map(|path| path.display().to_string()),
            desktop: host.desktop.display().to_string(),
            output: host.output_dir.display().to_string(),
            downloads: host.downloads_dir.display().to_string(),
        };
        let mut pages = PageState::new(&context, &world);
        if let Some(screen) = initial {
            pages.set_page(screen);
        }
        let worker = Worker::spawn(host.clone(), config.clone());
        let mut app = Self {
            chrome,
            jobs: Jobs::new(context),
            notice: None,
            logs: Logs::new(log),
            graph: GraphSession::new(),
            graph_file,
            started: Instant::now(),
            prefs,
            geometry,
            window,
            geometry_changed: None,
            paths,
            settings_read_only,
            world,
            pages,
            config,
            worker,
            _guard: guard,
        };
        #[cfg(feature = "audio")]
        app.pages.audio.set_patch_entries(patches::catalogue(&app.paths));
        if let Some(warning) = app.prefs.warning() {
            app.notice = Some(Notice::warn(warning.to_owned()));
        } else if let Some(warning) = app.geometry.warning() {
            app.notice = Some(Notice::warn(warning.to_owned()));
        } else if let Some(note) = &app.paths.fallback_note {
            app.notice = Some(Notice::warn(note.clone()));
        }
        if app.settings_read_only {
            // One sentence, once, about the one thing that will not work: the app opens, draws
            // and runs; it just cannot remember anything after the window closes.
            log::warn!(
                target: "vn_core_demo::prefs",
                "settings are read-only: {} refused a write",
                app.paths.data_dir.display()
            );
            app.notice = Some(Notice::warn(
                "Settings can't be saved: the data folder is not writable. Everything else \
                 works, and changes last until the window closes.",
            ));
        }
        if let Some(path) = app.logs.path() {
            let path = path.display().to_string();
            app.log_line("vn_core_demo", format!("log: {path}"));
        }
        app.log_line("vn_core_demo", format!("data: {}", app.paths.data_dir.display()));
        app.load_graph();
        app
    }

    /// The largest graph document this application reads, in bytes.
    const GRAPH_BYTES: u64 = 4 * 1024 * 1024;

    /// Load the graph document, keeping the seed when there is none.
    fn load_graph(&mut self) {
        let loaded = self.graph_file.load_bounded(Self::GRAPH_BYTES);
        if let Some(why) = loaded.warning() {
            log::warn!(target: "vn_core_demo::graph", "graph not loaded: {why}");
            if self.notice.is_none() {
                self.notice = Some(Notice::warn(format!("The graph could not be loaded: {why}")));
            }
            return;
        }
        if !loaded.is_loaded() {
            return;
        }
        match loaded.value.into_graph(&Limits::default()) {
            Ok(graph) => {
                let nodes = graph.node_count();
                let links = graph.link_count();
                self.graph.replace(graph);
                self.graph.mark_saved();
                log::info!(target: "vn_core_demo::graph", "loaded {nodes} nodes and {links} links");
            }
            Err(error) => {
                log::warn!(target: "vn_core_demo::graph", "graph document refused: {error}");
                if self.notice.is_none() {
                    self.notice = Some(Notice::warn(format!("The graph could not be loaded: {error}")));
                }
            }
        }
    }

    /// Write the graph document.
    fn save_graph(&mut self) {
        let document = self.graph.graph.to_file();
        match self.graph_file.save(&document) {
            Ok(()) => {
                self.graph.mark_saved();
                log::info!(
                    target: "vn_core_demo::graph",
                    "saved {} nodes and {} links",
                    self.graph.graph.node_count(),
                    self.graph.graph.link_count()
                );
            }
            Err(error) if error.is_read_only() => {
                log::warn!(target: "vn_core_demo::graph", "graph not saved: {error}");
                self.notice = Some(Notice::warn(
                    "The graph can't be saved: the data folder is not writable.",
                ));
            }
            Err(error) => {
                log::error!(target: "vn_core_demo::graph", "graph not saved: {error}");
                self.notice = Some(Notice::error(format!("The graph was not saved: {error}")));
            }
        }
    }

    /// Save the current Synth controls under a patch name.
    #[cfg(feature = "audio")]
    fn save_synth_patch(&mut self, requested: &str) {
        let name = requested.trim();
        if name.is_empty() {
            self.pages.audio.patch_notice = Some("Give the patch a name before saving.".to_owned());
            return;
        }
        let mut patch = self.pages.audio.synth_patch();
        patch.name = name.to_owned();
        patch.version = crate::audio::PATCH_VERSION;
        match patches::save(&self.paths, patch) {
            Ok(()) => {
                let entries = patches::catalogue(&self.paths);
                self.pages.audio.set_patch_entries(entries);
                self.pages.audio.patch_name = name.to_owned();
                self.pages.audio.patch_notice = Some(format!("Saved {name:?}."));
            }
            Err(error) => {
                self.pages.audio.patch_notice = Some(error);
            }
        }
    }

    /// Load one named Synth patch over the page's controls.
    #[cfg(feature = "audio")]
    fn delete_synth_patch(&mut self, requested: &str) {
        let name = requested.trim();
        if name.is_empty() {
            self.pages.audio.patch_notice = Some("Give the patch a name before deleting.".to_owned());
            return;
        }
        match patches::delete(&self.paths, name) {
            Ok(()) => {
                let entries = patches::catalogue(&self.paths);
                self.pages.audio.set_patch_entries(entries);
                self.pages.audio.patch_notice = Some(format!("Deleted {name:?}."));
            }
            Err(error) => {
                self.pages.audio.patch_notice = Some(error);
            }
        }
    }

    #[cfg(feature = "audio")]
    fn load_synth_patch(&mut self, name: &str) {
        match patches::load(&self.paths, name) {
            Ok(patch) => match self.pages.audio.apply_synth_patch(&patch) {
                Ok(()) => {
                    self.pages.audio.patch_name = patch.name;
                    self.pages.audio.patch_notice = Some(format!("Loaded {name:?}."));
                }
                Err(error) => {
                    self.pages.audio.patch_notice = Some(error);
                }
            },
            Err(error) => {
                self.pages.audio.patch_notice = Some(error);
            }
        }
    }

    /// Resolve a path typed in the page against the suite's home folder.
    #[cfg(feature = "audio")]
    fn helm_path(&mut self, requested: &str) -> Option<std::path::PathBuf> {
        match helm::resolve_path(&self.paths, requested) {
            Ok(path) => Some(path),
            Err(error) => {
                self.pages.audio.patch_notice = Some(error);
                None
            }
        }
    }

    #[cfg(feature = "audio")]
    fn import_helm_patch(&mut self, requested: &str) {
        let Some(path) = self.helm_path(requested) else {
            return;
        };
        match helm::read_patch_file(&path) {
            Ok(patch) => {
                let name = patch.name.clone();
                match self.pages.audio.apply_synth_patch(&patch) {
                    Ok(()) => {
                        self.pages.audio.patch_notice = Some(format!(
                            "Imported Helm patch {name:?}. Save it to keep it in the user bank."
                        ));
                    }
                    Err(error) => {
                        self.pages.audio.patch_notice = Some(error);
                    }
                }
            }
            Err(error) => {
                self.pages.audio.patch_notice = Some(error);
            }
        }
    }

    #[cfg(feature = "audio")]
    fn export_helm_patch(&mut self, requested: &str) {
        let Some(path) = self.helm_path(requested) else {
            return;
        };
        let patch = self.pages.audio.synth_patch();
        match helm::write_patch_file(&path, &patch) {
            Ok(()) => {
                self.pages.audio.patch_notice =
                    Some(format!("Exported {:?} to {}.", patch.name, path.display()));
            }
            Err(error) => {
                self.pages.audio.patch_notice = Some(error);
            }
        }
    }

    #[cfg(feature = "audio")]
    fn import_helm_bank(&mut self, requested: &str) {
        let Some(path) = self.helm_path(requested) else {
            return;
        };
        match helm::import_bank_file(&path, &self.paths) {
            Ok(count) => {
                let entries = patches::catalogue(&self.paths);
                self.pages.audio.set_patch_entries(entries);
                self.pages.audio.patch_bank = crate::audio::PatchBank::User;
                self.pages.audio.patch_notice =
                    Some(format!("Imported {count} Helm patch(es) into the user bank."));
            }
            Err(error) => {
                self.pages.audio.patch_notice = Some(error);
            }
        }
    }

    #[cfg(feature = "audio")]
    fn export_helm_bank(&mut self, requested: &str) {
        let Some(path) = self.helm_path(requested) else {
            return;
        };
        match helm::export_bank_file(&path, &self.paths) {
            Ok(count) => {
                self.pages.audio.patch_notice =
                    Some(format!("Exported {count} Helm patch(es) to {}.", path.display()));
            }
            Err(error) => {
                self.pages.audio.patch_notice = Some(error);
            }
        }
    }

    /// The shortcuts the whole window owns: save, undo and redo.
    fn shortcuts(&mut self, ui: &egui::Ui) {
        if ui
            .ctx()
            .input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::S))
        {
            self.save_graph();
        }
        let focused = ui.ctx().memory(|memory| memory.focused());
        let canvas_focused = focused.is_some() && focused == self.graph.canvas.focus_id();
        if ui.ctx().egui_wants_keyboard_input() && !canvas_focused {
            return;
        }
        let shift = egui::Modifiers {
            command: true,
            shift: true,
            ..Default::default()
        };
        let redo = ui.ctx().input_mut(|input| {
            input.consume_key(shift, egui::Key::Z)
                || input.consume_key(egui::Modifiers::COMMAND, egui::Key::Y)
        });
        let undo = !redo
            && ui
                .ctx()
                .input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::Z));
        if undo {
            match self.graph.canvas.undo(&mut self.graph.graph) {
                Ok(true) => {
                    self.graph.report = None;
                    log::info!(target: "vn_core_demo::graph", "undo");
                }
                Ok(false) => {}
                Err(error) => self.notice = Some(Notice::warn(error.to_string())),
            }
        }
        if redo {
            match self.graph.canvas.redo(&mut self.graph.graph) {
                Ok(true) => {
                    self.graph.report = None;
                    log::info!(target: "vn_core_demo::graph", "redo");
                }
                Ok(false) => {}
                Err(error) => self.notice = Some(Notice::warn(error.to_string())),
            }
        }
    }

    /// Write one record under a module target, so the Log screen has more than one module to
    /// filter.
    fn log_line(&mut self, target: &str, line: String) {
        log::info!(target: target, "{line}");
    }

    /// Say, once, that the settings folder refused a write.
    fn settings_are_read_only(&mut self) {
        if self.settings_read_only {
            return;
        }
        self.settings_read_only = true;
        let folder = self.paths.data_dir.display().to_string();
        log::warn!(target: "vn_core_demo::prefs", "settings are read-only: {folder} refused a write");
        self.notice = Some(Notice::warn(
            "Settings can't be saved: the data folder is not writable. Everything else works, \
             and changes last until the window closes.",
        ));
    }

    /// Replace the startup notice, for a launch problem `new` could not know about.
    #[must_use]
    pub fn notice(mut self, notice: Option<Notice>) -> Self {
        if let Some(notice) = notice {
            self.notice = Some(notice);
        }
        self
    }

    /// Take everything the worker has said since the last frame.
    fn drain(&mut self) {
        while let Some(event) = self.worker.try_recv() {
            self.apply(event);
        }
    }

    fn apply(&mut self, event: Event) {
        match event {
            Event::Sys(load) => self.world.system = load,
            Event::Git(load) => self.world.git = load,
            Event::Library(load) => self.world.library = load,
            #[cfg(feature = "pdf")]
            Event::ReaderDoc(load) => self.world.reader.doc = load,
            #[cfg(feature = "pdf")]
            Event::ReaderImage { page, zoom, image } => {
                self.world.reader.page = page;
                self.world.reader.zoom = zoom;
                self.world.reader.image = image;
            }
            Event::Downloads(load) => self.world.downloads = load,
            #[cfg(feature = "doc")]
            Event::DocProc(load) => self.world.docproc = load,
            #[cfg(feature = "doc")]
            Event::DocProcSource(load) => self.world.docproc_source = load,
            #[cfg(feature = "doc")]
            Event::DocProcPrompt(prompt) => self.world.docproc_prompt = Some(*prompt),
            #[cfg(feature = "doc")]
            Event::DocProcPromptClear => self.world.docproc_prompt = None,
            Event::DownloadStarted => {
                self.world.download.running = true;
                self.world.download.received = 0;
                self.world.download.total = None;
                self.world.download.file = None;
                self.world.download.error = None;
            }
            Event::DownloadProgress { received, total } => {
                self.world.download.running = true;
                self.world.download.received = received;
                self.world.download.total = total;
            }
            Event::DownloadFinished { file, error } => {
                self.world.download.running = false;
                self.world.download.file = file;
                self.world.download.error = error;
            }
            Event::Probe(load) => self.world.probe = load,
            Event::Bib(state) => self.world.bib = state,
            Event::BibLibraries(load) => self.world.bib_libraries = load,
            Event::Ai(status) => {
                if self.world.ai.selected.is_none()
                    && let crate::domain::state::AiStatus::Ready { models, .. } = &status
                {
                    self.world.ai.selected = models
                        .iter()
                        .find(|model| model.tools)
                        .or_else(|| models.first())
                        .map(|model| model.name.clone());
                }
                self.world.ai.status = status;
            }
            Event::AiSelected(model) => self.world.ai.selected = model,
            Event::AiPulling(model) => self.world.ai.pulling = model,
            Event::ChatStart(model) => {
                self.world.ai.chat.apply(crate::chat::Delta::Started(model));
            }
            Event::ChatContent(piece) => {
                self.world.ai.chat.apply(crate::chat::Delta::Content(piece));
            }
            Event::ChatThinking(piece) => {
                self.world.ai.chat.apply(crate::chat::Delta::Thinking(piece));
            }
            Event::ChatRestore { turns, usage } => {
                self.world.ai.chat.restore(turns, usage);
                self.world.ai.trimmed = 0;
            }
            #[cfg(feature = "net")]
            Event::Sessions(list) => {
                self.world.ai.current_session = list
                    .iter()
                    .find(|session| session.current)
                    .map(|session| session.id.clone());
                self.world.ai.sessions = list;
            }
            Event::ChatTrimmed(dropped) => {
                self.world.ai.trimmed = dropped;
            }
            Event::ChatToolRunning { name, arguments } => {
                self.world.ai.chat.mark_tool_running(&name, &arguments);
            }
            Event::ChatTool { name, arguments } => {
                self.world
                    .ai
                    .chat
                    .apply(crate::chat::Delta::Tool(name, arguments));
            }
            Event::ChatToolResult {
                name,
                arguments,
                outcome,
            } => {
                self.world.ai.chat.resolve_tool(&name, &arguments, outcome);
            }
            Event::ChatStats(usage) => {
                self.world.ai.chat.apply(crate::chat::Delta::Stats(usage));
            }
            Event::ChatAppend(turn) => {
                self.world.ai.chat.apply(crate::chat::Delta::Finished(turn));
            }
            Event::ChatBusy(busy) => {
                self.world.ai.busy = busy;
                if !busy {
                    // A turn that died before it could be appended must not leave a
                    // half-written answer on the page for ever.
                    self.world.ai.chat.apply(crate::chat::Delta::Aborted);
                }
            }
            Event::JobStarted(row) => {
                self.log_line("vn_core_demo::jobs", format!("job started: {}", row.label));
                self.world.jobs.push(row);
                let finished = self.world.jobs.iter().filter(|job| !job.is_running()).count();
                if finished > 40 {
                    self.world.jobs.retain(|job| job.is_running());
                }
            }
            Event::JobFinished(id, outcome) => {
                self.log_line("vn_core_demo::jobs", format!("{id} {}", outcome.label()));
                if let Some(job) = self.world.jobs.iter_mut().find(|job| job.id == id) {
                    job.outcome = Some(outcome.clone());
                }
                if let crate::domain::state::JobOutcome::Failed(reason) = outcome {
                    self.world.notice = Some(Notice {
                        text: reason,
                        tone: Tone::Danger,
                    });
                }
            }
            Event::Line(entry) => self.world.output.push(entry),
            Event::Notice(text, tone) => {
                self.log_line("vn_core_demo::notice", text.clone());
                self.world.notice = Some(Notice { text, tone });
            }
            Event::Config(config) => {
                self.world.settings = *config;
                self.config = self.world.settings.clone();
                self.pages.apply_config(&self.world.settings);
            }
            #[cfg(feature = "net")]
            Event::Net {
                lines,
                hosts,
                running,
            } => {
                self.world.net.lines = lines;
                self.world.net.hosts = hosts;
                self.world.net.running = running;
            }
            #[cfg(feature = "net")]
            Event::NetHost(host) => {
                if !self.world.net.hosts.iter().any(|seen| seen.host == host.host) {
                    self.world.net.hosts.push(host);
                }
            }
            #[cfg(feature = "net")]
            Event::NetLine(line) => {
                self.world.net.lines.push(line);
                if self.world.net.lines.len() > 2_000 {
                    self.world.net.lines.drain(0..500);
                }
            }
            #[cfg(feature = "net")]
            Event::NetChecking(checking) => self.world.net.checking = checking,
            #[cfg(feature = "net")]
            Event::NetCheck(report) => {
                self.world.net.checking = false;
                self.world.net.internet = Some(report);
            }
            Event::Dependencies(found) => self.world.dependencies = Some(found),
            #[cfg(feature = "sys")]
            Event::Peripherals(devices) => self.world.peripherals = Some(devices),
            #[cfg(feature = "audio")]
            Event::AudioDevices(devices) => self.pages.audio.set_devices(devices),
            #[cfg(feature = "audio")]
            Event::AudioReady(ready) => self.pages.audio.set_handle(ready),
            #[cfg(feature = "audio")]
            Event::AudioMidiDevices(devices) => self.pages.audio.set_midi_devices(devices),
            #[cfg(feature = "audio")]
            Event::AudioMidiStatus { connected, error } => {
                self.pages.audio.set_midi_status(connected, error);
            }
            #[cfg(feature = "audio")]
            Event::AudioMidiBytes(bytes) => {
                self.pages.audio.handle_midi_bytes(&bytes);
            }
            Event::ClearOutput => self.world.output.clear(),
        }
    }

    fn record(&mut self, event: JobEvent) {
        match event {
            JobEvent::Started(row) => {
                self.log_line(
                    "vn_core_demo::jobs",
                    format!("job {} started: {}", row.id, row.label),
                );
                self.world.jobs.push(row);
            }
            JobEvent::Progress(id, progress) => {
                self.log_line("vn_core_demo::jobs", format!("job {id}: {}", progress.label));
            }
            JobEvent::Finished(id, outcome) => {
                self.log_line("vn_core_demo::jobs", format!("job {id} finished"));
                if let Some(job) = self.world.jobs.iter_mut().find(|job| job.id == id) {
                    job.outcome = Some(outcome);
                }
            }
        }
    }

    /// How many things a screen holds, for the rail badge.
    fn count_for(&self, screen: Screen, running: usize, log_lines: usize) -> Option<usize> {
        match screen {
            Screen::Tasks => Some(running + self.world.running_jobs()),
            Screen::Log => Some(log_lines),
            Screen::Activity => (self.world.output.unread > 0).then_some(self.world.output.unread),
            Screen::Documents => self.world.library.ready().map(|library| library.docs.len()),
            Screen::Ai => self.world.ai.status.is_up().then(|| self.world.models().len()),
            _ => None,
        }
    }

    /// Take the files a person dropped on the window, and open the converter on them.
    ///
    /// A drop is a request to work on those files, so the page switches: dropping a document
    /// and staying on the network scan would hide the thing the person just did. Only
    /// Markdown files and folders are taken; anything else is one sentence, not silence.
    #[cfg(feature = "doc")]
    fn accept_dropped(&mut self, context: &egui::Context) {
        let dropped = context.input(|input| input.raw.dropped_files.clone());
        if dropped.is_empty() {
            return;
        }
        let mut accepted = 0_usize;
        let mut refused = 0_usize;
        for file in dropped {
            let path = file.path();
            if path.as_os_str().is_empty() {
                refused += 1;
                continue;
            }
            let markdown = path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    extension.eq_ignore_ascii_case("md") || extension.eq_ignore_ascii_case("markdown")
                });
            if path.is_dir() || markdown {
                let text = path.display().to_string();
                if !self.pages.docproc_dropped.contains(&text) {
                    self.pages.docproc_dropped.push(text);
                }
                accepted += 1;
            } else {
                refused += 1;
            }
        }
        if accepted > 0 {
            self.pages.set_page(Screen::Process);
            self.chrome.set_screen(Screen::Process);
            self.worker.send(Action::SetPage(Screen::Process));
            self.pages.docproc_drop_note = None;
        }
        if refused > 0 {
            self.pages.docproc_drop_note =
                Some(format!("{refused} file(s) ignored: only .md files or folders."));
        }
    }

    fn handle(&mut self, action: Action, context: &egui::Context) {
        match action {
            Action::CancelJob(job) => self.jobs.cancel(job),
            Action::ClearFinished => self.jobs.clear_finished(),
            Action::SaveGraph => self.save_graph(),
            #[cfg(feature = "audio")]
            Action::AudioPatchSave { name } => self.save_synth_patch(&name),
            #[cfg(feature = "audio")]
            Action::AudioPatchLoad { name } => self.load_synth_patch(&name),
            #[cfg(feature = "audio")]
            Action::AudioPatchDelete { name } => self.delete_synth_patch(&name),
            #[cfg(feature = "audio")]
            Action::AudioHelmPatchImport { path } => self.import_helm_patch(&path),
            #[cfg(feature = "audio")]
            Action::AudioHelmPatchExport { path } => self.export_helm_patch(&path),
            #[cfg(feature = "audio")]
            Action::AudioHelmBankImport { path } => self.import_helm_bank(&path),
            #[cfg(feature = "audio")]
            Action::AudioHelmBankExport { path } => self.export_helm_bank(&path),
            Action::SetPage(screen) => {
                self.pages.set_page(screen);
                self.chrome.set_screen(screen);
                self.worker.send(Action::SetPage(screen));
            }
            Action::SetTheme(theme) => {
                self.chrome.set_dark(theme.is_dark());
                self.worker.send(Action::SetTheme(theme));
            }
            Action::CopyText(text) => {
                context.copy_text(text);
                self.notice = Some(Notice {
                    text: "Copied.".to_owned(),
                    tone: Tone::Ok,
                });
                self.worker.send(Action::CopyText("".to_owned()));
            }
            other => self.worker.send(other),
        }
    }

    fn frame(&mut self, ui: &mut egui::Ui) {
        self.drain();
        for event in self.jobs.pump() {
            self.record(event);
        }
        #[cfg(feature = "doc")]
        self.accept_dropped(ui.ctx());
        self.shortcuts(ui);

        if let Some(guard) = &self._guard
            && guard.take_wake()
        {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
        }

        let viewport = ui.ctx().input(|input| input.viewport().clone());
        let changed = self.window.observe(&viewport) | self.window.take_dirty();
        if changed && !self.settings_read_only {
            self.geometry_changed = Some(Instant::now());
        }
        if let Some(since) = self.geometry_changed
            && (since.elapsed() >= Duration::from_millis(400) || viewport.close_requested())
        {
            self.geometry.set(self.window.geometry());
            match self.geometry.save() {
                Ok(()) => {}
                Err(error) if error.is_read_only() => self.settings_are_read_only(),
                Err(error) => {
                    self.notice = Some(Notice::error(format!("window geometry not saved: {error}")));
                }
            }
            self.geometry_changed = None;
        }

        let running = self.jobs.running();
        let log_lines = self.logs.len();
        let uptime = self.started.elapsed().as_secs();
        let notice = self.notice.clone();
        let counts: Vec<Option<usize>> = Screen::ALL
            .iter()
            .map(|screen| self.count_for(*screen, running, log_lines))
            .collect();
        let badges = move |screen: Screen| {
            Screen::ALL
                .iter()
                .position(|candidate| *candidate == screen)
                .and_then(|index| counts[index])
        };
        let ollama = self.world.ai.status.is_up();
        let busy = running > 0 || self.world.busy() || self.world.ai.busy;
        #[cfg(feature = "net")]
        let busy = busy || self.world.net.running;
        let status = move |ui: &mut egui::Ui| status(ui, uptime, running, ollama);
        // The audio page's header carries the live device facts the mockup shows: rate, channel
        // layout, buffer and state. The closure reads copies, so it never borrows `self`.
        #[cfg(feature = "audio")]
        let audio_header_active = self.chrome.screen_slug() == Screen::Audio.slug();
        #[cfg(feature = "audio")]
        self.chrome
            .set_focus_mode(audio_header_active && self.pages.audio.synth_focus_mode);
        #[cfg(feature = "audio")]
        let audio_header_values = (
            self.pages.audio.sample_rate,
            self.pages.audio.buffer_frames,
            self.pages.audio.is_running(),
            self.pages.audio.signal_on,
        );
        #[cfg(feature = "audio")]
        let audio_header = move |ui: &mut egui::Ui| {
            let (sample_rate, buffer_frames, open, sounding) = audio_header_values;
            crate::pages::audio::header_chips(ui, sample_rate, buffer_frames, open, sounding);
        };
        #[cfg(feature = "audio")]
        let header_tools: Option<&dyn Fn(&mut egui::Ui)> = if audio_header_active {
            Some(&audio_header)
        } else {
            None
        };
        #[cfg(not(feature = "audio"))]
        let header_tools: Option<&dyn Fn(&mut egui::Ui)> = None;
        let view = View {
            badges: Some(&badges),
            status: Some(&status),
            header_tools,
            busy,
            notice,
        };

        let output: FrameOutput<Screen, Action> = self.chrome.show(ui, &view, &mut |ui, screen| {
            if screen == Screen::Log {
                self.logs.show(ui);
                return Vec::new();
            }
            let mut demo = DemoState {
                graph: &mut self.graph,
            };
            pages::show(&mut self.pages, ui, &self.world, screen, &mut demo)
        });

        for event in output.events {
            match event {
                ShellEvent::DismissNotice => self.notice = None,
                ShellEvent::SetDark(dark) => {
                    self.log_line(
                        "vn_core_demo::shell",
                        format!("theme: {}", if dark { "dark" } else { "light" }),
                    );
                }
                ShellEvent::SetScreen(screen) => {
                    self.pages.set_page(screen);
                    self.worker.send(Action::SetPage(screen));
                    self.log_line("vn_core_demo::shell", format!("screen: {}", screen.slug()));
                }
            }
        }

        let prefs = self.chrome.prefs();
        if prefs != *self.prefs.value() {
            self.prefs.set(prefs);
            if !self.settings_read_only {
                match self.prefs.save() {
                    Ok(()) => {}
                    Err(error) if error.is_read_only() => self.settings_are_read_only(),
                    Err(error) => {
                        self.notice = Some(Notice::error(format!("preferences not saved: {error}")));
                    }
                }
            }
        }

        let context = ui.ctx().clone();
        for action in output.actions {
            self.handle(action, &context);
        }

        // The worker cannot wake the frame by itself: a channel receive is not an egui event.
        // Polling four times a second while busy, once a second when quiet, keeps the window
        // current without animating it; a streamed answer needs a faster clock than that.
        // The audio meter is the one live view; while a stream runs the page asks for frames
        // often enough to move, and when it stops the window returns to its quiet cadence.
        #[cfg(feature = "audio")]
        let audio_active = self.pages.audio.wants_animation();
        #[cfg(not(feature = "audio"))]
        let audio_active = false;
        let interval = if audio_active || self.world.ai.chat.is_writing() {
            Duration::from_millis(33)
        } else if busy || self.started.elapsed() < Duration::from_secs(3) {
            Duration::from_millis(120)
        } else {
            Duration::from_millis(800)
        };
        ui.ctx().request_repaint_after(interval);
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }
}

/// The status facts the top bar shows: how long the window has been up, what is running, and
/// whether the model server answers.
fn status(ui: &mut egui::Ui, uptime: u64, running: usize, ollama: bool) {
    let palette = vn_ui::theme::palette(ui.ctx());
    let colour = if running > 0 { palette.warn } else { palette.ok };
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(8.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, colour);
    ui.label(
        egui::RichText::new(format!("up {uptime}s · {running} running"))
            .size(10.5)
            .color(palette.text_3),
    );
    ui.add_space(8.0);
    let colour = if ollama { palette.ok } else { palette.text_4 };
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(8.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, colour);
    ui.label(
        egui::RichText::new(format!("Ollama {}", if ollama { "on" } else { "off" }))
            .size(10.5)
            .color(palette.text_3),
    );
}
