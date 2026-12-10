//! The application's state and frame loop.
//!
//! One window, two halves: the reference application's own state — the chrome, the job
//! board, the live log, the graph worksheet — and the product's, which is a [`World`] built
//! by the worker and drawn by [`crate::pages`]. The frame reduces both, hands the screen to
//! the page that draws it, and carries out what the page asked for.

use std::time::{Duration, Instant};

use vn_core::notice::Notice;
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
use crate::graph::GraphSession;
use crate::pages::{self, DemoState};
use crate::window::Window as PageState;
use crate::world::World;
use vn_graph::{GraphFile, Limits};

/// The application: chrome state, the world, the job board, the preferences and the log.
pub struct App {
    meta: AppMeta,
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
    clicks: u64,
    graph: GraphSession,
    /// The graph document, and the file it is saved to.
    graph_file: JsonFile<GraphFile>,
    /// The facts the product's pages draw.
    world: World,
    /// The controls the product's pages hold: a filter, a composer, the conversion options.
    pages: PageState,
    started: Instant,
    _guard: Option<InstanceGuard>,
}

impl App {
    /// Build the application after the brand has been installed.
    #[must_use]
    pub fn new(
        meta: AppMeta,
        prefs: Prefs,
        geometry: GeometryPrefs,
        paths: Paths,
        log: Option<LogHandle>,
        guard: Option<InstanceGuard>,
        context: egui::Context,
    ) -> Self {
        let chrome = Chrome::new(meta, Screen::Overview, prefs.value());
        let window = WindowState::new(
            *geometry.value(),
            GeometryLimits::from_brand(&meta.brand.geometry),
        );
        let settings_read_only = paths.read_only;
        let graph_file = JsonFile::new(paths.data_file("graph.json"));
        let world = World::default();
        let pages = PageState::new(&context, &world, Logs::new(None));
        let mut app = Self {
            meta,
            chrome,
            jobs: Jobs::new(context),
            notice: None,
            logs: Logs::new(log),
            clicks: 0,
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
            _guard: guard,
        };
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

    /// Write one record under a module target, so the Log screen has more than one module
    /// to filter.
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

    /// How many things a screen holds, for the rail badge.
    fn count_for(&self, screen: Screen, running: usize, log_lines: usize) -> Option<usize> {
        match screen {
            Screen::Tasks => Some(running),
            Screen::Log => Some(log_lines),
            Screen::Activity => (self.world.output.unread > 0).then_some(self.world.output.unread),
            Screen::Documents => self.world.library.ready().map(|library| library.docs.len()),
            Screen::Ai => self.world.ai.status.is_up().then(|| self.world.models().len()),
            _ => None,
        }
    }

    fn record(&mut self, event: JobEvent) {
        match event {
            JobEvent::Started(row) => {
                self.log_line(
                    "vn_core_demo::jobs",
                    format!("job {} started: {}", row.id, row.label),
                );
            }
            JobEvent::Progress(id, progress) => {
                self.log_line("vn_core_demo::jobs", format!("job {id}: {}", progress.label));
            }
            JobEvent::Finished(id, outcome) => match &outcome {
                vn_core::job::JobOutcome::Ok => {
                    self.log_line("vn_core_demo::jobs", format!("job {id} finished"));
                }
                vn_core::job::JobOutcome::Cancelled => {
                    self.log_line("vn_core_demo::jobs", format!("job {id} cancelled"));
                }
                vn_core::job::JobOutcome::Failed(message) => {
                    self.log_line("vn_core_demo::jobs", format!("job {id} failed: {message}"));
                }
            },
        }
    }

    fn handle(&mut self, action: Action) {
        let now = vn_platform::store::now_unix();
        match action {
            Action::Run => {
                self.jobs.spawn("Sample job", now, |cancel, report| {
                    for step in 0..=10 {
                        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                            return Ok(());
                        }
                        report(vn_core::job::Progress::at("working", step as f32 / 10.0));
                        std::thread::sleep(Duration::from_millis(120));
                    }
                    Ok(())
                });
            }
            Action::Fail => {
                self.jobs.spawn("Job that fails", now, |_cancel, report| {
                    report(vn_core::job::Progress::phase("about to fail"));
                    std::thread::sleep(Duration::from_millis(120));
                    Err("this failure was requested, to show the outcome".to_owned())
                });
            }
            Action::Scan => {
                let root = self.paths.data_dir.clone();
                self.jobs
                    .spawn(format!("Scan {}", root.display()), now, move |cancel, report| {
                        let options = vn_platform::walk::WalkOptions::new();
                        let mut files = 0_u64;
                        report(vn_core::job::Progress::phase("walking"));
                        let outcome = vn_platform::walk::walk(&root, &options, cancel, &mut |entry| {
                            if entry.kind == vn_platform::walk::EntryKind::File {
                                files += 1;
                                if files.is_multiple_of(200) {
                                    report(vn_core::job::Progress::phase(format!("{files} files so far")));
                                }
                            }
                            vn_platform::walk::Visit::Continue
                        });
                        report(vn_core::job::Progress::phase(format!(
                            "{} files, {} folders, {} bytes, {} skipped{}",
                            outcome.files,
                            outcome.directories,
                            outcome.bytes,
                            outcome.skipped_count(),
                            if outcome.truncated { ", truncated" } else { "" }
                        )));
                        Ok(())
                    });
            }
            Action::CancelJob(job) => self.jobs.cancel(job),
            Action::ClearFinished => self.jobs.clear_finished(),
            Action::ShowNotice => {
                self.notice = Some(Notice::info("A notice is one sentence, one tone, one place."));
            }
            Action::SaveGraph => self.save_graph(),
            Action::SetPage(screen) => {
                self.pages.set_page(screen);
                self.chrome.set_screen(screen);
            }
            Action::SetTheme(theme) => {
                self.chrome.set_dark(theme.is_dark());
            }
            Action::DismissNotice => self.notice = None,
            Action::Quit => {
                // The shell owns the viewport command; the app has nothing to save that the
                // frame does not already save.
            }
            other => {
                // Until the worker lands, an action the product's pages can ask for has
                // nowhere to go. It is recorded rather than silently dropped: a page that
                // looks alive and does nothing is the failure this repository writes about.
                self.log_line("vn_core_demo::todo", format!("not wired yet: {other:?}"));
            }
        }
    }

    fn frame(&mut self, ui: &mut egui::Ui) {
        for event in self.jobs.pump() {
            self.record(event);
        }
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
        // The counts are read before the page callback, because the callback borrows the job
        // board and the world mutably and a closure that reached into them would be a second
        // borrow of the same field.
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
        let busy = running > 0 || self.world.busy();
        let status = move |ui: &mut egui::Ui| status(ui, uptime, running, ollama);
        let view = View {
            badges: Some(&badges),
            status: Some(&status),
            header_tools: None,
            busy,
            notice,
        };

        let output: FrameOutput<Screen, Action> = self.chrome.show(ui, &view, &mut |ui, screen| {
            let mut demo = DemoState {
                jobs: &mut self.jobs,
                logs: &mut self.logs,
                graph: &mut self.graph,
            };
            if screen == Screen::Log {
                self.logs.show(ui);
                Vec::new()
            } else {
                pages::show(&mut self.pages, ui, &self.world, screen, &mut demo)
            }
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

        for action in output.actions {
            self.handle(action);
        }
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
