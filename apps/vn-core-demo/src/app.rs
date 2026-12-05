//! The reference application's state and frame loop.

use std::time::{Duration, Instant};

use vn_core::job::{JobOutcome, Progress};
use vn_core::notice::Notice;
use vn_platform::instance::InstanceGuard;
use vn_platform::log::LogHandle;
use vn_platform::paths::Paths;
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
    /// The live log, and the handle that keeps the writer alive for the life of the window.
    logs: Logs,
    notice: Option<Notice>,
    clicks: u64,
    graph: GraphSession,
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
        let mut app = Self {
            meta,
            chrome,
            jobs: Jobs::new(context),
            notice: None,
            logs: Logs::new(log),
            clicks: 0,
            graph: GraphSession::new(),
            started: Instant::now(),
            prefs,
            geometry,
            window,
            geometry_changed: None,
            paths,
            _guard: guard,
        };
        if let Some(warning) = app.prefs.warning() {
            app.notice = Some(Notice::warn(warning.to_owned()));
        } else if let Some(warning) = app.geometry.warning() {
            app.notice = Some(Notice::warn(warning.to_owned()));
        } else if let Some(note) = &app.paths.fallback_note {
            app.notice = Some(Notice::warn(note.clone()));
        }
        if let Some(path) = app.logs.path() {
            let path = path.display().to_string();
            app.log_line("vn_core_demo", format!("log: {path}"));
        }
        app.log_line("vn_core_demo", format!("data: {}", app.paths.data_dir.display()));
        app
    }

    /// Write one record under a module target, so the Log page has more than one module
    /// to filter. The target is the same shape `log` gives a crate's own module.
    fn log_line(&mut self, target: &str, line: String) {
        log::info!(target: target, "{line}");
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
        }
    }

    fn frame(&mut self, ui: &mut egui::Ui) {
        for event in self.jobs.pump() {
            self.record(event);
        }

        if let Some(guard) = &self._guard
            && guard.take_wake()
        {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
        }

        let viewport = ui.ctx().input(|input| input.viewport().clone());
        let changed = self.window.observe(&viewport) | self.window.take_dirty();
        if changed {
            self.geometry_changed = Some(Instant::now());
        }
        if let Some(since) = self.geometry_changed
            && (since.elapsed() >= Duration::from_millis(400) || viewport.close_requested())
        {
            self.geometry.set(self.window.geometry());
            if let Err(error) = self.geometry.save() {
                self.notice = Some(Notice::error(format!("window geometry not saved: {error}")));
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
            if let Err(error) = self.prefs.save() {
                self.notice = Some(Notice::error(format!("preferences not saved: {error}")));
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
