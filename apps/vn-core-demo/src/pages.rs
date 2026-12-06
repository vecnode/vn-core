//! The pages, drawn with the shared vocabulary.
//!
//! A page draws and returns what it wants done. It never writes a file, starts a process
//! or touches the machine — that is the shell's job, and it is what makes a page testable
//! headlessly.

use egui::Ui;
use vn_core::job::JobId;
use vn_core::notice::Notice;
use vn_graph::{LinkId, NodeId, Value};
use vn_platform::paths::Paths;
use vn_shell::geometry::WindowState;
use vn_shell::jobs::Jobs;
use vn_shell::logs::Logs;
use vn_shell::meta::AppMeta;
use vn_ui::chart;
use vn_ui::{theme, widgets};

use crate::graph::GraphSession;
use crate::screens::Demo;

/// One deterministic series, so the chart looks the same on every launch.
const CHART_POINTS: [chart::Point; 12] = [
    chart::Point::new(0.0, 3.0),
    chart::Point::new(1.0, 5.0),
    chart::Point::new(2.0, 4.0),
    chart::Point::new(3.0, 7.0),
    chart::Point::new(4.0, 6.0),
    chart::Point::new(5.0, 9.0),
    chart::Point::new(6.0, 8.0),
    chart::Point::new(7.0, 11.0),
    chart::Point::new(8.0, 10.0),
    chart::Point::new(9.0, 12.0),
    chart::Point::new(10.0, 9.0),
    chart::Point::new(11.0, 14.0),
];

/// The bars of the second card, one per weekday.
const CHART_BARS: [f64; 7] = [4.0, 7.0, 3.0, 8.0, 6.0, 9.0, 5.0];

/// The labels of [`CHART_BARS`].
const CHART_DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// The sparkline under the two cards.
const CHART_SPARK: [f64; 16] = [
    2.0, 3.0, 3.0, 5.0, 4.0, 6.0, 5.0, 7.0, 6.0, 8.0, 7.0, 9.0, 8.0, 10.0, 9.0, 11.0,
];

/// What a page wants the application to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Start a job that reports its progress and finishes.
    Run,
    /// Start a job that panics, to show a failure is caught and reported.
    Fail,
    /// Walk the data folder, to show a bounded walk running as a job.
    Scan,
    /// Ask one job to stop.
    Cancel(JobId),
    /// Forget the finished rows.
    ClearFinished,
    /// Show a notice, to demonstrate the toast.
    ShowNotice,
    /// Write the graph document.
    SaveGraph,
}

/// Everything a page may read or change, handed in one value.
pub struct State<'a> {
    /// The job board.
    pub jobs: &'a mut Jobs,
    /// The live log, and the file behind it.
    pub logs: &'a mut Logs,
    /// A counter, to show that state lives in the application and not the widget.
    pub clicks: &'a mut u64,
    /// The notice the shell will draw.
    pub notice: &'a mut Option<Notice>,
    /// The folders in force.
    pub paths: &'a Paths,
    /// The application's identity.
    pub meta: &'a AppMeta,
    /// The node graph worksheet.
    pub graph: &'a mut GraphSession,
    /// The window's geometry and the commands that change it.
    pub window: &'a mut WindowState,
}

/// Draw one page.
pub fn show(ui: &mut Ui, screen: Demo, state: &mut State<'_>) -> Vec<Action> {
    match screen {
        Demo::Overview => overview(ui, state),
        Demo::Graph => graph(ui, state),
        Demo::Canvas => crate::canvas_page::show(ui, state.graph),
        Demo::Tasks => tasks(ui, state),
        Demo::Log => log(ui, state),
        Demo::Settings => settings(ui, state),
    }
}

fn overview(ui: &mut Ui, state: &mut State<'_>) -> Vec<Action> {
    let palette = theme::palette(ui.ctx());

    widgets::section(
        ui,
        "What this is",
        Some("a reference application, not a product"),
        Some(
            "Every widget on this page comes from vn-ui; every folder, lock and job from \
             vn-platform and vn-shell. A downstream application supplies a brand and its pages.",
        ),
    );

    ui.horizontal(|ui| {
        kpi(ui, &state.clicks.to_string(), "buttons pressed");
        kpi(ui, &state.jobs.running().to_string(), "jobs running");
        kpi(ui, &state.logs.len().to_string(), "log records");
        kpi(ui, state.meta.version, "version");
    });
    ui.add_space(8.0);
    widgets::section(
        ui,
        "Shared charts",
        Some("one projection, the palette's own colours"),
        Some(
            "A line, a bar series and a sparkline are the same borrowed data and the same \
             arithmetic. The kit owns the axes; the page owns the numbers.",
        ),
    );
    ui.columns(2, |columns| {
        widgets::card(&mut columns[0], |ui| {
            let series = [chart::Series::new("Finished", &CHART_POINTS)];
            chart::LineChart::new(&series)
                .title("Jobs finished")
                .height(170.0)
                .fill(true)
                .show(ui);
        });
        widgets::card(&mut columns[1], |ui| {
            chart::BarChart::new(&CHART_BARS)
                .labels(&CHART_DAYS)
                .title("Per weekday")
                .height(170.0)
                .show(ui);
        });
    });
    widgets::card(ui, |ui| {
        chart::Sparkline::new(&CHART_SPARK).height(30.0).show(ui);
        widgets::caption(ui, "The same series at a third of the height, with no axes.");
    });

    ui.add_space(8.0);
    widgets::card(ui, |ui| {
        ui.label(
            egui::RichText::new("The suite's promise")
                .size(theme::BODY_SMALL)
                .color(palette.text_2),
        );
        ui.add_space(4.0);
        widgets::footnote(
            ui,
            "Pure Rust, no unsafe, no telemetry, one folder per application. The window \
             never blocks: work goes to the job board and comes back as events.",
        );
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if widgets::primary_button(ui, "Press the button").clicked() {
                *state.clicks += 1;
                *state.notice = Some(Notice::ok(format!(
                    "Pressed {} times — the counter lives in the application.",
                    *state.clicks
                )));
            }
        });
    });

    ui.add_space(8.0);
    widgets::section(ui, "Crates", None, None);
    for (name, purpose) in [
        ("vn-core", "pure: time, bytes, jobs, notices, loading"),
        ("vn-platform", "the machine: folders, locks, files, processes"),
        ("vn-ui", "the egui kit: theme, widgets, icons, fonts"),
        ("vn-shell", "the window: chrome, launch, preferences, jobs"),
    ] {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(name)
                    .family(vn_ui::fonts::semibold())
                    .size(theme::BODY_SMALL)
                    .color(palette.accent),
            );
            ui.label(
                egui::RichText::new(purpose)
                    .size(theme::CAPTION)
                    .color(palette.text_3),
            );
        });
    }

    Vec::new()
}

fn graph(ui: &mut Ui, state: &mut State<'_>) -> Vec<Action> {
    let palette = theme::palette(ui.ctx());
    let session = &mut *state.graph;
    let mut actions = Vec::new();

    widgets::section(
        ui,
        "Node worksheet",
        Some("the pure model, live"),
        Some(
            "The graph below is real: typed pins, one wire per input, a topological plan and \
             a bounded evaluation. Add a kind, choose an output and an input, wire them, then \
             evaluate. The Canvas tab draws this same graph with the pointer; this page is the \
             model's controls, where every wire can be chosen by name.",
        ),
    );

    widgets::card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            for spec in session.registry.all() {
                if widgets::button(ui, spec.label).clicked() {
                    session.add(spec.kind);
                }
            }
        });
        if let Some(notice) = &session.notice {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(notice)
                    .size(theme::CAPTION)
                    .color(palette.danger),
            );
        }
    });

    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        if widgets::button_enabled(ui, "Undo", session.canvas.history.can_undo()).clicked() {
            let _ = session.canvas.undo(&mut session.graph);
        }
        if widgets::button_enabled(ui, "Redo", session.canvas.history.can_redo()).clicked() {
            let _ = session.canvas.redo(&mut session.graph);
        }
        if widgets::button(ui, if session.is_dirty() { "Save" } else { "Saved" }).clicked() {
            actions.push(Action::SaveGraph);
        }
        ui.add_space(4.0);
        widgets::caption(ui, "Ctrl+S saves · Ctrl+Z / Ctrl+Shift+Z undo and redo");
    });

    ui.add_space(8.0);
    ui.columns(2, |columns| {
        widgets::card(&mut columns[0], |ui| {
            ui.horizontal(|ui| {
                widgets::micro_label(ui, "nodes", palette.text_4);
                ui.label(
                    egui::RichText::new(format!(
                        "{} · {} links",
                        session.graph.node_count(),
                        session.graph.link_count()
                    ))
                    .size(theme::CAPTION)
                    .color(palette.text_2),
                );
            });
            egui::ScrollArea::vertical().max_height(230.0).show(ui, |ui| {
                let nodes: Vec<(NodeId, String)> = session
                    .graph
                    .nodes()
                    .iter()
                    .map(|node| {
                        (
                            node.id(),
                            format!(
                                "{}  ·  {}   ({} in / {} out)",
                                node.label(),
                                node.kind(),
                                node.inputs().len(),
                                node.outputs().len()
                            ),
                        )
                    })
                    .collect();
                for (id, text) in nodes {
                    if ui.selectable_label(session.selected == Some(id), text).clicked() {
                        session.selected = Some(id);
                    }
                }
            });
            ui.horizontal(|ui| {
                if widgets::button(ui, "Delete selected").clicked() {
                    session.remove_selected();
                }
                if widgets::button(ui, "Reset").clicked() {
                    session.reset();
                }
            });
        });

        widgets::card(&mut columns[1], |ui| {
            let selected = session
                .selected
                .and_then(|id| session.graph.node(id))
                .map(|node| {
                    (
                        node.id(),
                        node.label().to_owned(),
                        node.params()
                            .iter()
                            .map(|(key, value)| (key.to_owned(), value.clone()))
                            .collect::<Vec<_>>(),
                    )
                });
            match selected {
                Some((id, label, params)) => {
                    widgets::micro_label(ui, "selected", palette.text_4);
                    let mut edited = label;
                    if ui.text_edit_singleline(&mut edited).changed() {
                        session.set_label(id, &edited);
                    }
                    if params.is_empty() {
                        widgets::footnote(ui, "This kind has no parameters.");
                    } else {
                        for (key, value) in params {
                            ui.horizontal(|ui| {
                                widgets::micro_label(ui, &key, palette.text_4);
                                match value {
                                    Value::Float(mut value) => {
                                        if ui.add(egui::DragValue::new(&mut value).speed(0.1)).changed() {
                                            session.set_param(id, &key, Value::Float(value));
                                        }
                                    }
                                    Value::Int(mut value) => {
                                        if ui.add(egui::DragValue::new(&mut value)).changed() {
                                            session.set_param(id, &key, Value::Int(value));
                                        }
                                    }
                                    Value::Bool(mut value) => {
                                        if ui.checkbox(&mut value, "").changed() {
                                            session.set_param(id, &key, Value::Bool(value));
                                        }
                                    }
                                    Value::Text(text) => {
                                        let mut text = text.to_string();
                                        if ui.text_edit_singleline(&mut text).changed() {
                                            session.set_param(
                                                id,
                                                &key,
                                                Value::Text(std::sync::Arc::from(text)),
                                            );
                                        }
                                    }
                                    Value::Bang => {
                                        if widgets::button(ui, "send").clicked() {
                                            session.set_param(id, &key, Value::Bang);
                                        }
                                    }
                                    Value::List(_) => {
                                        ui.label(
                                            egui::RichText::new("a list")
                                                .size(theme::CAPTION)
                                                .color(palette.text_3),
                                        );
                                    }
                                }
                            });
                        }
                    }
                }
                None => {
                    widgets::footnote(ui, "Select a node to edit its label and parameters.");
                }
            }
        });
    });

    ui.add_space(8.0);
    ui.columns(2, |columns| {
        widgets::card(&mut columns[0], |ui| {
            widgets::micro_label(ui, "wire", palette.text_4);
            let mut outputs = Vec::new();
            let mut inputs = Vec::new();
            for node in session.graph.nodes() {
                for pin in node.outputs() {
                    outputs.push((pin.id, format!("{} · {}", node.label(), pin.label)));
                }
                for pin in node.inputs() {
                    inputs.push((pin.id, format!("{} · {}", node.label(), pin.label)));
                }
            }
            let from_text = session
                .from
                .and_then(|pin| {
                    outputs
                        .iter()
                        .find(|(id, _)| *id == pin)
                        .map(|(_, text)| text.clone())
                })
                .unwrap_or_else(|| "choose an output".to_owned());
            let to_text = session
                .to
                .and_then(|pin| {
                    inputs
                        .iter()
                        .find(|(id, _)| *id == pin)
                        .map(|(_, text)| text.clone())
                })
                .unwrap_or_else(|| "choose an input".to_owned());
            egui::ComboBox::from_id_salt("graph-from")
                .selected_text(from_text)
                .show_ui(ui, |ui| {
                    for (pin, text) in &outputs {
                        ui.selectable_value(&mut session.from, Some(*pin), text);
                    }
                });
            egui::ComboBox::from_id_salt("graph-to")
                .selected_text(to_text)
                .show_ui(ui, |ui| {
                    for (pin, text) in &inputs {
                        ui.selectable_value(&mut session.to, Some(*pin), text);
                    }
                });
            if widgets::primary_button(ui, "Connect").clicked() {
                session.connect();
            }
            ui.separator();
            let links: Vec<(LinkId, String)> = session
                .graph
                .links()
                .iter()
                .map(|link| {
                    let from = session
                        .graph
                        .node(link.from.node())
                        .map(|node| {
                            format!(
                                "{} · {}",
                                node.label(),
                                session
                                    .graph
                                    .pin(link.from)
                                    .map(|pin| pin.label.as_str())
                                    .unwrap_or("?")
                            )
                        })
                        .unwrap_or_else(|| "?".to_owned());
                    let to = session
                        .graph
                        .node(link.to.node())
                        .map(|node| {
                            format!(
                                "{} · {}",
                                node.label(),
                                session
                                    .graph
                                    .pin(link.to)
                                    .map(|pin| pin.label.as_str())
                                    .unwrap_or("?")
                            )
                        })
                        .unwrap_or_else(|| "?".to_owned());
                    (link.id, format!("{from}  ->  {to}"))
                })
                .collect();
            for (id, text) in links {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(text)
                            .size(theme::CAPTION)
                            .color(palette.text_2),
                    );
                    if widgets::button(ui, "remove").clicked() {
                        session.disconnect(id);
                    }
                });
            }
        });

        widgets::card(&mut columns[1], |ui| {
            ui.horizontal(|ui| {
                if widgets::primary_button(ui, "Evaluate").clicked() {
                    session.evaluate();
                }
                if let Some(report) = &session.report {
                    widgets::caption(
                        ui,
                        &format!("{} visited · {} errors", report.visited, report.errors.len()),
                    );
                }
            });
            if let Some(report) = &session.report {
                if !report.errors.is_empty() {
                    for error in &report.errors {
                        ui.label(
                            egui::RichText::new(format!("node {}: {}", error.node.get(), error.error))
                                .size(theme::CAPTION)
                                .color(palette.danger),
                        );
                    }
                }
                for (pin, value) in &report.values {
                    let node_label = session
                        .graph
                        .node(pin.node())
                        .map(|node| node.label().to_owned())
                        .unwrap_or_else(|| format!("node {}", pin.node().get()));
                    let pin_label = session
                        .graph
                        .pin(*pin)
                        .map(|pin| pin.label.as_str())
                        .unwrap_or("?");
                    ui.label(
                        egui::RichText::new(format!("{node_label} · {pin_label} = {value}"))
                            .size(theme::CAPTION)
                            .color(palette.text_2),
                    );
                }
                if report.values.is_empty() && report.errors.is_empty() {
                    widgets::footnote(ui, "The evaluation produced no value.");
                }
            } else {
                widgets::footnote(ui, "Press Evaluate to run the graph in plan order.");
            }
        });
    });

    actions
}

fn tasks(ui: &mut Ui, state: &mut State<'_>) -> Vec<Action> {
    let palette = theme::palette(ui.ctx());
    let mut actions = Vec::new();

    ui.horizontal(|ui| {
        if widgets::primary_button(ui, "Start a job").clicked() {
            actions.push(Action::Run);
        }
        if widgets::button(ui, "Start one that fails").clicked() {
            actions.push(Action::Fail);
        }
        if widgets::button(ui, "Scan the data folder").clicked() {
            actions.push(Action::Scan);
        }
        if widgets::button(ui, "Clear finished").clicked() {
            actions.push(Action::ClearFinished);
        }
    });
    ui.add_space(10.0);

    if state.jobs.rows().is_empty() {
        widgets::empty(
            ui,
            "No jobs yet",
            "Start one: it runs on its own thread, reports a phase and ends with an outcome.",
        );
        return actions;
    }

    let mut cancel = None;
    for row in state.jobs.rows() {
        widgets::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(&row.label)
                        .size(theme::BODY_SMALL)
                        .family(vn_ui::fonts::semibold())
                        .color(palette.text),
                );
                ui.with_layout(
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| match &row.outcome {
                        Some(outcome) => {
                            let tone = if outcome.is_failure() {
                                widgets::Tone::Danger
                            } else if matches!(outcome, vn_core::job::JobOutcome::Cancelled) {
                                widgets::Tone::Warn
                            } else {
                                widgets::Tone::Ok
                            };
                            widgets::pill(ui, outcome.label(), tone);
                        }
                        None => {
                            if widgets::button(ui, "Cancel").clicked() {
                                cancel = Some(row.id);
                            }
                            if let Some(progress) = &row.progress {
                                ui.add(
                                    egui::ProgressBar::new(progress.fraction.unwrap_or(0.0))
                                        .desired_width(160.0),
                                );
                                ui.label(
                                    egui::RichText::new(&progress.label)
                                        .size(theme::CAPTION)
                                        .color(palette.text_3),
                                );
                            }
                        }
                    },
                );
            });
        });
    }
    if let Some(id) = cancel {
        actions.push(Action::Cancel(id));
    }
    actions
}

fn log(ui: &mut Ui, state: &mut State<'_>) -> Vec<Action> {
    let mut actions = Vec::new();
    ui.horizontal(|ui| {
        widgets::caption(
            ui,
            "Live from the modules; the file is the record that survives the window.",
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if widgets::button(ui, "Show a notice").clicked() {
                actions.push(Action::ShowNotice);
            }
        });
    });
    ui.add_space(6.0);
    state.logs.show(ui);
    actions
}

fn settings(ui: &mut Ui, state: &mut State<'_>) -> Vec<Action> {
    let palette = theme::palette(ui.ctx());
    let actions = Vec::new();

    widgets::section(ui, "Folders", None, None);
    widgets::card(ui, |ui| {
        for (label, value) in [
            ("data", state.paths.data_dir.display().to_string()),
            ("log", state.paths.log_dir.display().to_string()),
            ("cache", state.paths.cache_dir.display().to_string()),
        ] {
            ui.horizontal(|ui| {
                widgets::micro_label(ui, label, palette.text_4);
                ui.label(
                    egui::RichText::new(value)
                        .size(theme::CAPTION)
                        .color(palette.text_2),
                );
            });
        }
        if let Some(note) = &state.paths.fallback_note {
            ui.add_space(4.0);
            widgets::footnote(ui, note);
        }
        if state.paths.read_only {
            // A toast disappears; this is where a person looks when they wonder why the
            // window does not remember its size.
            ui.add_space(6.0);
            widgets::notes(
                ui,
                widgets::Tone::Warn,
                &[
                    "This folder refused a write, so settings and window geometry are not saved. \
                   Everything else works, and changes last until the window closes."
                        .to_owned(),
                ],
            );
        }
    });

    ui.add_space(10.0);
    widgets::section(
        ui,
        "Palette",
        Some("the brand's accent, applied everywhere"),
        None,
    );
    ui.horizontal(|ui| {
        for (label, colour) in [
            ("accent", palette.accent),
            ("ok", palette.ok),
            ("warn", palette.warn),
            ("danger", palette.danger),
            ("tool", palette.tool),
        ] {
            let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(72.0, 40.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, theme::radius(), colour);
            ui.painter().text(
                rect.center_bottom() + egui::Vec2::new(0.0, 4.0),
                egui::Align2::CENTER_TOP,
                label,
                egui::FontId::proportional(theme::MICRO),
                palette.text_3,
            );
            ui.add_space(10.0);
        }
    });

    ui.add_space(12.0);
    widgets::section(
        ui,
        "Window",
        Some("saved between runs"),
        Some(
            "The position, size and state are geometry, not a preference: the window manager \
             is the authority and this is the last thing it told the application.",
        ),
    );
    widgets::card(ui, |ui| {
        let geometry = state.window.geometry();
        let position = geometry
            .position
            .map(|[x, y]| format!("{x:.0}, {y:.0}"))
            .unwrap_or_else(|| "the operating system's choice".to_owned());
        for (label, value) in [
            ("position", position),
            (
                "size",
                format!("{:.0} × {:.0}", geometry.size[0], geometry.size[1]),
            ),
            (
                "maximized",
                if geometry.maximized { "yes" } else { "no" }.to_owned(),
            ),
            (
                "fullscreen",
                if geometry.fullscreen { "yes" } else { "no" }.to_owned(),
            ),
        ] {
            ui.horizontal(|ui| {
                widgets::micro_label(ui, label, palette.text_4);
                ui.label(
                    egui::RichText::new(value)
                        .size(theme::CAPTION)
                        .color(palette.text_2),
                );
            });
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, "Center").clicked() {
                let info = ui.ctx().input(|input| input.viewport().clone());
                if state.window.center(&info) {
                    state.window.apply(ui.ctx());
                }
            }
            if widgets::button(ui, "Maximize").clicked() {
                state.window.maximize(ui.ctx(), true);
            }
            if widgets::button(ui, "Restore").clicked() {
                state.window.restore(ui.ctx());
            }
            if widgets::button(ui, "Fullscreen").clicked() {
                state.window.fullscreen(ui.ctx(), !geometry.fullscreen);
            }
        });
        widgets::footnote(ui, "A move or resize is written 400 ms after it stops moving.");
    });

    ui.add_space(12.0);
    widgets::section(ui, "Identity", None, None);
    widgets::card(ui, |ui| {
        for (label, value) in [
            ("name", state.meta.brand.name.to_owned()),
            ("app id", state.meta.app_id.to_owned()),
            ("version", state.meta.version.to_owned()),
            (
                "window",
                format!(
                    "{:.0} × {:.0}",
                    state.meta.brand.geometry.window_start[0], state.meta.brand.geometry.window_start[1]
                ),
            ),
        ] {
            ui.horizontal(|ui| {
                widgets::micro_label(ui, label, palette.text_4);
                ui.label(
                    egui::RichText::new(value)
                        .size(theme::BODY_SMALL)
                        .color(palette.text_2),
                );
            });
        }
    });
    actions
}

fn kpi(ui: &mut Ui, value: &str, label: &str) {
    let palette = theme::palette(ui.ctx());
    ui.vertical(|ui| {
        ui.label(
            egui::RichText::new(value)
                .size(theme::FIGURE)
                .family(vn_ui::fonts::semibold())
                .color(palette.text),
        );
        widgets::micro_label(ui, label, palette.text_4);
    });
    ui.add_space(24.0);
}
