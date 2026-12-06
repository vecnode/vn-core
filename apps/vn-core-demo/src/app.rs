//! The reference application's state and frame loop.

use std::time::{Duration, Instant};

use vn_core::job::{JobOutcome, Progress};
use vn_core::notice::Notice;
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
use vn_shell::screen::Screen;

use crate::graph::GraphSession;
use crate::pages::{self, Action};
use crate::screens::Demo;

/// The application: chrome state, the job board, the preferences and the event list.
pub struct DemoApp {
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
    started: Instant,
    _guard: Option<InstanceGuard>,
}

impl DemoApp {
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
        let chrome = Chrome::new(meta, Demo::Overview, prefs.value());
        let window = WindowState::new(
            *geometry.value(),
            GeometryLimits::from_brand(&meta.brand.geometry),
        );
        let settings_read_only = paths.read_only;
        let graph_file = JsonFile::new(paths.data_file("graph.json"));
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
    ///
    /// A corrupt or oversized file is a sentence, not a refused window: the seed opens and
    /// the notice says why the document was not used.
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
                log::info!(
                    target: "vn_core_demo::graph",
                    "loaded {nodes} nodes and {links} links"
                );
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
    ///
    /// Undo is the canvas' history, but the shortcut belongs to the window so it works on
    /// either editing page. A focused text field keeps its own Ctrl+Z.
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

    /// Write one record under a module target, so the Log page has more than one module
    /// to filter. The target is the same shape `log` gives a crate's own module.
    fn log_line(&mut self, target: &str, line: String) {
        log::info!(target: target, "{line}");
    }

    /// Say, once, that the settings folder refused a write.
    ///
    /// The technical detail goes to the log and a short sentence to the notice: the person
    /// needs to know that settings will not persist, not which temporary file the store tried
    /// to create. The flag stops the app from trying again on every change, which is what
    /// turned one folder problem into a notice on every geometry change.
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
    ///
    /// The launch sequence builds the application after the window lock, so a lock failure
    /// has to reach the window this way: the alternative is a process that exits with
    /// nothing on screen and nothing in the log a person would find.
    #[must_use]
    pub fn notice(mut self, notice: Option<Notice>) -> Self {
        if let Some(notice) = notice {
            self.notice = Some(notice);
        }
        self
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
                JobOutcome::Ok => self.log_line("vn_core_demo::jobs", format!("job {id} finished")),
                JobOutcome::Cancelled => {
                    self.log_line("vn_core_demo::jobs", format!("job {id} cancelled"));
                }
                JobOutcome::Failed(message) => {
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
                        report(Progress::at("working", step as f32 / 10.0));
                        std::thread::sleep(Duration::from_millis(120));
                    }
                    Ok(())
                });
            }
            Action::Fail => {
                self.jobs.spawn("Job that fails", now, |_cancel, report| {
                    report(Progress::phase("about to fail"));
                    std::thread::sleep(Duration::from_millis(120));
                    Err("this failure was requested, to show the outcome".to_owned())
                });
            }
            Action::Scan => {
                let root = self.paths.data_dir.clone();
                self.jobs
                    .spawn(format!("Scan {}", root.display()), now, move |cancel, report| {
                        // A bounded walk, on a job thread, with the job's own cancel flag:
                        // the window draws while this runs and stops it from the row.
                        let options = vn_platform::walk::WalkOptions::new();
                        let mut files = 0_u64;
                        log::info!(target: "vn_core_demo::walk", "scanning {}", root.display());
                        report(Progress::phase("walking"));
                        let outcome = vn_platform::walk::walk(&root, &options, cancel, &mut |entry| {
                            if entry.kind == vn_platform::walk::EntryKind::File {
                                files += 1;
                                if files.is_multiple_of(200) {
                                    report(Progress::phase(format!("{files} files so far")));
                                }
                            }
                            vn_platform::walk::Visit::Continue
                        });
                        report(Progress::phase(format!(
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
            Action::Cancel(id) => {
                self.jobs.cancel(id);
            }
            Action::ClearFinished => self.jobs.clear_finished(),
            Action::ShowNotice => {
                self.notice = Some(Notice::info("A notice is one sentence, one tone, one place."));
            }
            Action::SaveGraph => self.save_graph(),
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
        let badges = move |screen: Demo| screen.badge(running, log_lines);
        let status = move |ui: &mut egui::Ui| status(ui, uptime, running);
        let view = View {
            badges: Some(&badges),
            status: Some(&status),
            header_tools: None,
            busy: running > 0,
            notice,
        };

        let output: FrameOutput<Demo, Action> = self.chrome.show(ui, &view, &mut |ui, screen| {
            let mut state = pages::State {
                jobs: &mut self.jobs,
                logs: &mut self.logs,
                clicks: &mut self.clicks,
                notice: &mut self.notice,
                graph: &mut self.graph,
                paths: &self.paths,
                meta: &self.meta,
                window: &mut self.window,
            };
            pages::show(ui, screen, &mut state)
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

impl eframe::App for DemoApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }
}

/// The two status facts the top bar shows: how long the window has been up, and whether
/// anything is running.
fn status(ui: &mut egui::Ui, uptime: u64, running: usize) {
    let palette = vn_ui::theme::palette(ui.ctx());
    let colour = if running > 0 { palette.warn } else { palette.ok };
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(8.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, colour);
    ui.label(
        egui::RichText::new(format!("up {uptime}s · {running} running"))
            .size(10.5)
            .color(palette.text_3),
    );
}
