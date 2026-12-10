//! The reference application's own screens: the graph, the canvas and the log.
//!
//! These are demonstration, not domain: the graph is the `vn-graph` worksheet, the canvas is
//! the same graph drawn with the pointer, and the log is the live view the shell keeps. They
//! sit beside the product's pages so one window can be both — a product that runs, and the
//! kit's vocabulary running it.

use egui::Ui;
use vn_shell::jobs::Jobs;
use vn_shell::logs::Logs;
use vn_ui::{theme, widgets};

use vn_graph::{LinkId, NodeId, Value};

use crate::action::Action;
use crate::graph::GraphSession;

/// Everything a demonstration screen may read or change.
pub struct DemoState<'a> {
    /// The job board.
    pub jobs: &'a mut Jobs,
    /// The live log, and the file behind it.
    pub logs: &'a mut Logs,
    /// The node graph worksheet.
    pub graph: &'a mut GraphSession,
}

/// The `vn-graph` worksheet.
pub fn graph(ui: &mut Ui, state: &mut DemoState<'_>) -> Vec<Action> {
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
/// The live log.
pub fn log(ui: &mut Ui, state: &mut DemoState<'_>) -> Vec<Action> {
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
/// One figure and its label, in the demo's own idiom.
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
