//! The canvas screen: the node graph as a picture a person can edit.
//!
//! Three columns when the window is wide — palette, canvas, inspector — and a stacked layout
//! when it is not, because a canvas squeezed to two hundred points shows nothing. The canvas
//! itself takes whatever width is left and clamps its own size, so the page does not have to
//! know the pixel density, the platform or the font.
//!
//! The page owns no graph state beyond the session it is handed: the model is
//! [`GraphSession`], the view is `vn_ui::nodes::CanvasState`, and every edit lands in the same
//! undo log whether it came from the canvas, the palette or the inspector.

use egui::{Align, Layout, Ui, vec2};
use vn_ui::nodes::{self, CanvasStyle};
use vn_ui::{theme, widgets};

use crate::action::Action;
use crate::graph::{CanvasPanel, GraphSession};

/// The width below which the page stacks instead of showing three columns.
///
/// In points, not pixels: egui's points already account for the display's scale factor, so a
/// 150 % Windows desktop and a Retina Mac reach the same layout at the same window size.
const WIDE: f32 = 1_020.0;

/// The palette column's width.
const PALETTE: f32 = 224.0;

/// The inspector column's width.
const INSPECTOR: f32 = 252.0;

/// The status line under the canvas.
const STATUS: f32 = 22.0;

/// Draw the canvas page.
pub fn show(ui: &mut Ui, session: &mut GraphSession) -> Vec<Action> {
    let style = CanvasStyle::from_context(ui.ctx());
    let mut actions = Vec::new();
    if session.live && session.report.is_none() {
        // The seeded graph has never run: evaluate once so the canvas opens with values on
        // the wires and a timing in the status line.
        session.evaluate();
    }
    let before = session.revisions();
    toolbar(ui, session, &style, &mut actions);
    ui.add_space(6.0);
    if ui.available_width() >= WIDE {
        wide(ui, session, &style);
    } else {
        narrow(ui, session, &style);
    }
    // One place notices every edit the page made, whether it came from the canvas, the
    // palette or the inspector: the revisions moved, so a live page evaluates once.
    session.evaluate_if_live(before);
    actions
}

fn toolbar(ui: &mut Ui, session: &mut GraphSession, style: &CanvasStyle, actions: &mut Vec<Action>) {
    ui.horizontal_wrapped(|ui| {
        if widgets::primary_button(ui, "Evaluate").clicked() {
            session.evaluate();
        }
        ui.checkbox(&mut session.live, "Live");
        if widgets::button(ui, "Frame all").clicked() {
            let rect = session.canvas.canvas;
            if rect.width() > 64.0 && rect.height() > 64.0 {
                session.canvas.frame_all(&session.graph, rect, &style.metrics);
            }
        }
        if widgets::button_enabled(ui, "Undo", session.canvas.history.can_undo()).clicked() {
            let _ = session.canvas.undo(&mut session.graph);
        }
        if widgets::button_enabled(ui, "Redo", session.canvas.history.can_redo()).clicked() {
            let _ = session.canvas.redo(&mut session.graph);
        }
        if widgets::button(ui, if session.is_dirty() { "Save" } else { "Saved" }).clicked() {
            actions.push(Action::SaveGraph);
        }
        if widgets::button(ui, "Duplicate").clicked()
            && session
                .canvas
                .duplicate_selection(&mut session.graph, &session.registry, &style.metrics)
        {
            session.report = None;
        }
        if widgets::button(ui, "Reset").clicked() {
            session.reset();
        }
        ui.add_space(4.0);
        widgets::caption(ui, "drag · scroll to zoom · Del removes · Ctrl+Z · Ctrl+C/V/D");
    });
}

fn wide(ui: &mut Ui, session: &mut GraphSession, style: &CanvasStyle) {
    let height = canvas_height(ui);
    ui.horizontal_top(|ui| {
        fixed(ui, PALETTE, height, |ui| {
            nodes::palette(
                ui,
                &mut session.graph,
                &mut session.canvas,
                &session.registry,
                style,
            );
        });
        ui.add_space(8.0);
        let centre = (ui.available_width() - INSPECTOR - 8.0).max(320.0);
        fixed(ui, centre, height, |ui| canvas_block(ui, session, style));
        ui.add_space(8.0);
        fixed(ui, INSPECTOR, height, |ui| {
            nodes::inspector(
                ui,
                &mut session.graph,
                &mut session.canvas,
                session.report.as_ref(),
                style,
            );
            ui.add_space(6.0);
            let rest = (ui.available_height() - 6.0).max(120.0);
            egui::ScrollArea::vertical()
                .id_salt("canvas-outline")
                .max_height(rest)
                .show(ui, |ui| {
                    nodes::outline(ui, &session.graph, &mut session.canvas);
                });
        });
    });
}

fn narrow(ui: &mut Ui, session: &mut GraphSession, style: &CanvasStyle) {
    let height = (canvas_height(ui) * 0.62).clamp(220.0, 560.0);
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), height),
        Layout::top_down(Align::LEFT),
        |ui| canvas_block(ui, session, style),
    );
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        for (panel, label) in [
            (CanvasPanel::Palette, "Palette"),
            (CanvasPanel::Inspector, "Inspector"),
            (CanvasPanel::Outline, "Outline"),
        ] {
            if widgets::chip(ui, session.panel == panel, label).clicked() {
                session.panel = panel;
            }
        }
    });
    let rest = 220.0;
    egui::ScrollArea::vertical()
        .id_salt("canvas-panel")
        .max_height(rest)
        .show(ui, |ui| match session.panel {
            CanvasPanel::Palette => nodes::palette(
                ui,
                &mut session.graph,
                &mut session.canvas,
                &session.registry,
                style,
            ),
            CanvasPanel::Inspector => nodes::inspector(
                ui,
                &mut session.graph,
                &mut session.canvas,
                session.report.as_ref(),
                style,
            ),
            CanvasPanel::Outline => nodes::outline(ui, &session.graph, &mut session.canvas),
        });
}

fn canvas_block(ui: &mut Ui, session: &mut GraphSession, style: &CanvasStyle) {
    let height = (ui.available_height() - STATUS).max(160.0);
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), height),
        Layout::top_down(Align::LEFT),
        |ui| canvas(ui, session, style),
    );
    ui.add_space(2.0);
    status_row(ui, session);
}

fn canvas(ui: &mut Ui, session: &mut GraphSession, style: &CanvasStyle) {
    let response = nodes::show_with_report(
        ui,
        &mut session.graph,
        &mut session.canvas,
        &session.registry,
        style,
        session.report.as_ref(),
    );
    if !response.change.is_empty() {
        // The canvas reports *what* changed; the pane writes the sentence. A log line per
        // gesture (not per frame) is what makes the Log page show the editor working.
        let what = session
            .canvas
            .history
            .last()
            .map_or("edit", vn_ui::nodes::Command::kind);
        log::info!(
            target: "vn_core_demo::canvas",
            "{what} · {} nodes · {} links · {} selected",
            session.graph.node_count(),
            session.graph.link_count(),
            session.canvas.selection.len()
        );
    }
    // Frame from the rectangle the canvas actually took, not from a guess made before the
    // layout settled: a scroll area's available rectangle is not the widget's rectangle, and
    // fitting the graph into the wrong one is a graph drawn in the corner.
    let rect = response.response.rect;
    if !session.framed {
        // The first frame a window draws is not the size it will keep: a restored geometry is
        // applied after the first layout, and fitting the graph into that rectangle zoomed it
        // into a corner. Framing waits for one frame that agrees with the one before it.
        let settled = session.framed_rect == Some(rect);
        if settled && rect.width() > 64.0 && rect.height() > 64.0 {
            frame_initial(session, rect, &style.metrics);
            session.framed = true;
        }
        session.framed_rect = Some(rect);
    }
}

/// Frame the whole graph into the canvas.
///
/// Fitting it exactly, with no minimum zoom, is deliberate: cropping the producers to make the
/// labels two points larger is a worse first impression than a graph that is all there and can
/// be zoomed. `Frame all` re-fits at any time, and a person who pans keeps their view.
fn frame_initial(session: &mut GraphSession, rect: egui::Rect, metrics: &vn_ui::nodes::Metrics) {
    session.canvas.frame_all(&session.graph, rect, metrics);
}

fn status_row(ui: &mut Ui, session: &GraphSession) {
    let palette = theme::palette(ui.ctx());
    let selected = session.canvas.selection.len();
    let errors = session.report.as_ref().map_or(0, |report| report.errors.len());
    let budget = session.report.as_ref().is_some_and(|report| report.budget_hit);
    let mut line = format!(
        "{} nodes · {} links",
        session.graph.node_count(),
        session.graph.link_count()
    );
    if selected > 0 {
        line.push_str(&format!(" · {selected} selected"));
    }
    if let Some(time) = session.last_eval {
        line.push_str(&format!(" · evaluated in {} µs", time.as_micros()));
    }
    if session.is_dirty() {
        line.push_str(" · unsaved");
    }
    line.push_str(&format!(" · {errors} errors"));
    ui.horizontal_wrapped(|ui| {
        ui.label(
            egui::RichText::new(line)
                .size(theme::CAPTION)
                .color(palette.text_3),
        );
        if budget {
            ui.label(
                egui::RichText::new("budget reached")
                    .size(theme::CAPTION)
                    .color(palette.warn),
            );
        }
        if let Some(notice) = &session.notice {
            ui.label(
                egui::RichText::new(notice)
                    .size(theme::CAPTION)
                    .color(palette.danger),
            );
        }
    });
}

/// A column of a fixed width and the page's height.
fn fixed<R>(ui: &mut Ui, width: f32, height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.allocate_ui_with_layout(vec2(width, height), Layout::top_down(Align::LEFT), |ui| {
        ui.set_min_width(width);
        ui.set_max_width(width);
        add(ui)
    })
    .inner
}

/// The height the canvas gets, derived from the window rather than from a scroll area.
///
/// A page can be drawn inside a scroll area whose height is the content's, not the viewport's;
/// asking it for `available_height` on the first frame gives a number that changes once the
/// content exists. The window's own height is stable, already in points, and the same on every
/// platform, so the canvas is sized from that and the page scrolls only if the window is small.
fn canvas_height(ui: &Ui) -> f32 {
    let screen = ui.ctx().content_rect().height();
    (screen - 250.0).clamp(240.0, 760.0)
}
