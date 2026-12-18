//! Shared drawing and value helpers for the audio widgets: numeric formatting and scaling,
//! the common control popups, parameter text and the small painters reused by several views.

use crate::theme::{self, TextRole};
use egui::{Align2, Color32, FontId, Pos2, Rect, Response, Shape, Stroke, Vec2, pos2};
use vn_audio::{ParameterDescriptor, ParameterFormat, ParameterKind};

use super::controls::pan_text;
use super::modulation::*;

/// The shared right-click menu for a parameter control.
///
/// It offers the per-control modulation items when a menu was attached and the reset item
/// when a finite default was supplied. The modulation items queue a [`ModulationMenuAction`];
/// the reset result is returned for the caller to apply to its own value.
pub(super) fn control_popup(
    response: &Response,
    default: Option<f64>,
    menu: Option<ModulationMenu<'_>>,
) -> bool {
    let mut reset = false;
    response.context_menu(|ui| {
        if let Some(menu) = menu {
            modulation_menu_items(ui, menu);
            if default.is_some() {
                ui.separator();
            }
        }
        if default.is_some_and(|default| default.is_finite()) && ui.button("Reset to default").clicked() {
            reset = true;
            ui.close();
        }
    });
    reset
}

/// The right-click menu for a two-axis pad: one section per modulation target, then a reset.
pub(super) fn xy_control_popup(
    response: &Response,
    x: Option<ModulationMenu<'_>>,
    y: Option<ModulationMenu<'_>>,
    default: Option<f64>,
) -> bool {
    let mut reset = false;
    response.context_menu(|ui| {
        let mut any = false;
        for menu in [x, y].into_iter().flatten() {
            modulation_menu_items(ui, menu);
            any = true;
        }
        if any && default.is_some() {
            ui.separator();
        }
        if default.is_some_and(|default| default.is_finite()) && ui.button("Reset to default").clicked() {
            reset = true;
            ui.close();
        }
    });
    reset
}

pub(super) fn finite_value(value: f64) -> f64 {
    if value.is_finite() { value } else { 0.0 }
}

pub(super) fn finite_time(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

pub(super) fn value_fraction(value: f64, min: f64, max: f64, logarithmic: bool) -> f64 {
    if !value.is_finite() || !min.is_finite() || !max.is_finite() || max <= min {
        return 0.0;
    }
    let value = value.clamp(min, max);
    let fraction = if logarithmic && min > 0.0 && max > 0.0 && max > min {
        (value.ln() - min.ln()) / (max.ln() - min.ln())
    } else {
        (value - min) / (max - min)
    };
    if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

pub(super) fn value_from_fraction(fraction: f64, min: f64, max: f64, logarithmic: bool) -> f64 {
    if !min.is_finite() || !max.is_finite() || max <= min {
        return min;
    }
    let fraction = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if logarithmic && min > 0.0 && max > 0.0 && max > min {
        (min.ln() + fraction * (max.ln() - min.ln())).exp()
    } else {
        min + fraction * (max - min)
    }
}

pub(super) fn value_text(value: f64, decimals: usize, unit: &str) -> String {
    let unit = match unit {
        "semitones" => "st",
        "cents" => "ct",
        "milliseconds" => "ms",
        "seconds" => "s",
        other => other,
    };
    let mut text = format!("{value:.decimals$}");
    if !unit.is_empty() {
        if !matches!(unit, "%" | "°") {
            text.push(' ');
        }
        text.push_str(unit);
    }
    text
}

/// The shared right-click reset menu for a parameter control.
///
/// The menu is only offered when the descriptor supplied a finite default. It returns
/// whether the caller should restore that default on this frame.
pub(super) fn reset_popup(response: &Response, default: Option<f64>) -> bool {
    let Some(default) = default else {
        return false;
    };
    if !default.is_finite() {
        return false;
    }
    let mut reset = false;
    response.context_menu(|ui| {
        if ui.button("Reset to default").clicked() {
            reset = true;
            ui.close();
        }
    });
    reset
}

/// The text for a parameter value in its descriptor's display form.
///
/// Numeric parameters use their precision and unit; pan parameters use the centred L/R
/// form; choice and switch parameters use the matching descriptor label. A value that does
/// not match a choice is shown as a plain number so an invalid document cannot invent a
/// label.
#[must_use]
pub fn parameter_value_text(descriptor: &ParameterDescriptor, value: f64) -> String {
    if matches!(descriptor.kind, ParameterKind::Choice | ParameterKind::Switch)
        && let Some(choice) = descriptor
            .choices
            .iter()
            .find(|choice| (choice.value - value).abs() < 1e-9)
    {
        return choice.label.to_owned();
    }
    if descriptor.kind == ParameterKind::Number && descriptor.format == ParameterFormat::Pan {
        return pan_text(value);
    }
    value_text(value, usize::from(descriptor.precision), descriptor.unit)
}

pub(super) fn draw_radial_dial(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    inner: Color32,
    outer: Color32,
) {
    if radius <= 0.0 {
        return;
    }
    let mut mesh = egui::Mesh::default();
    let center_index = mesh.vertices.len() as u32;
    mesh.colored_vertex(center, inner);
    let segments = 24;
    for index in 0..=segments {
        let angle = std::f32::consts::TAU * index as f32 / segments as f32;
        mesh.colored_vertex(
            pos2(center.x + radius * angle.cos(), center.y + radius * angle.sin()),
            outer,
        );
    }
    for index in 0..segments {
        mesh.add_triangle(center_index, center_index + 1 + index, center_index + 2 + index);
    }
    painter.add(Shape::mesh(mesh));
}

pub(super) fn draw_arc(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    start: f64,
    end: f64,
    stroke: Stroke,
) {
    if (end - start).abs() < 1e-4 {
        return;
    }
    let segments = 28;
    let mut points = Vec::with_capacity(segments + 1);
    for index in 0..=segments {
        let t = index as f64 / segments as f64;
        let angle = start + (end - start) * t;
        points.push(pos2(
            center.x + radius * angle.cos() as f32,
            center.y + radius * angle.sin() as f32,
        ));
    }
    painter.add(Shape::line(points, stroke));
}

pub(super) fn draw_graph_panel(painter: &egui::Painter, rect: Rect, palette: &theme::Palette) {
    painter.rect_filled(rect, theme::radius_small(), palette.surface_2);
    painter.rect_stroke(
        rect,
        theme::radius_small(),
        Stroke::new(1.0, palette.border),
        egui::StrokeKind::Inside,
    );
}

pub(super) fn draw_grid(painter: &egui::Painter, rect: Rect, horizontal: Color32, vertical: Color32) {
    for tick in 1..4 {
        let y = rect.top() + rect.height() * tick as f32 / 4.0;
        painter.line_segment(
            [pos2(rect.left(), y), pos2(rect.right(), y)],
            Stroke::new(1.0, horizontal.gamma_multiply(0.6)),
        );
        let x = rect.left() + rect.width() * tick as f32 / 4.0;
        painter.line_segment(
            [pos2(x, rect.top()), pos2(x, rect.bottom())],
            Stroke::new(1.0, vertical.gamma_multiply(0.45)),
        );
    }
}

pub(super) fn draw_center_line(painter: &egui::Painter, rect: Rect, colour: Color32) {
    let y = rect.center().y;
    painter.line_segment(
        [pos2(rect.left(), y), pos2(rect.right(), y)],
        Stroke::new(1.0, colour),
    );
}

pub(super) fn sample_y(sample: f64, top: f32, height: f32) -> f32 {
    let sample = sample.clamp(-1.0, 1.0) as f32;
    top + height * (0.5 - sample * 0.5)
}

pub(super) fn draw_wave_points(painter: &egui::Painter, rect: Rect, values: &[f64], colour: Color32) {
    if values.is_empty() {
        return;
    }
    let top = rect.top() + 2.0;
    let height = (rect.height() - 4.0).max(1.0);
    let points: Vec<Pos2> = values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let x = if values.len() == 1 {
                rect.center().x
            } else {
                rect.left() + rect.width() * index as f32 / (values.len() - 1) as f32
            };
            pos2(x, sample_y(*value, top, height))
        })
        .collect();
    painter.add(Shape::line(points, Stroke::new(1.5, colour)));
}

pub(super) fn draw_response_points(painter: &egui::Painter, rect: Rect, values: &[f64], colour: Color32) {
    if values.is_empty() {
        return;
    }
    let top = rect.top() + 2.0;
    let height = (rect.height() - 4.0).max(1.0);
    let points: Vec<Pos2> = values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let x = if values.len() == 1 {
                rect.center().x
            } else {
                rect.left() + rect.width() * index as f32 / (values.len() - 1) as f32
            };
            let db = if value.is_finite() { *value } else { -60.0 };
            let normalised = ((db + 60.0) / 84.0).clamp(0.0, 1.0) as f32;
            pos2(x, top + height * (1.0 - normalised))
        })
        .collect();
    painter.add(Shape::line(points, Stroke::new(1.5, colour)));
}

pub(super) fn draw_step_bar(painter: &egui::Painter, rect: Rect, playhead: bool, palette: &theme::Palette) {
    if rect.height() <= 0.0 || rect.width() <= 0.0 {
        return;
    }
    let (top, bottom) = if playhead {
        (palette.warn, palette.warn.gamma_multiply(0.62))
    } else {
        (palette.accent, palette.accent.gamma_multiply(0.58))
    };
    painter.rect_filled(rect, egui::CornerRadius::same(1), bottom);
    let highlight = Rect::from_min_size(rect.min, Vec2::new(rect.width(), (rect.height() * 0.55).max(1.0)));
    painter.rect_filled(highlight, egui::CornerRadius::same(1), top);
}

pub(super) fn draw_step_numbers(painter: &egui::Painter, rect: Rect, count: usize, palette: &theme::Palette) {
    if count == 0 {
        return;
    }
    let gap = 2.0;
    let width = ((rect.width() - gap * (count as f32 - 1.0)) / count as f32).max(1.0);
    let interval = if count > 16 { 8 } else { 4 };
    let last = count - 1;
    let mut indices: Vec<usize> = (0..count).step_by(interval).collect();
    if !last.is_multiple_of(interval) {
        indices.push(last);
    }
    for index in indices {
        let x = rect.left() + (width + gap) * index as f32 + width * 0.5;
        painter.text(
            pos2(x, rect.bottom() - 1.0),
            Align2::CENTER_BOTTOM,
            (index + 1).to_string(),
            FontId::new(6.5, egui::FontFamily::Monospace),
            palette.text_4,
        );
    }
}

pub(super) fn draw_signed_depth(painter: &egui::Painter, rect: Rect, depth: f64, palette: &theme::Palette) {
    painter.rect_filled(rect, egui::CornerRadius::same(2), palette.border);
    let centre = rect.center().x;
    painter.line_segment(
        [pos2(centre, rect.top()), pos2(centre, rect.bottom())],
        Stroke::new(1.0, palette.border_2),
    );
    let depth = if depth.is_finite() {
        depth.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let half = rect.width() * 0.5;
    let width = (depth.abs() as f32) * half;
    let start = if depth >= 0.0 { centre } else { centre - width };
    let bar = Rect::from_min_size(pos2(start, rect.top()), Vec2::new(width, rect.height()));
    painter.rect_filled(
        bar,
        egui::CornerRadius::same(2),
        if depth >= 0.0 {
            palette.accent
        } else {
            palette.warn
        },
    );
}

/// The text role used by callers that want the same caption size the views use.
#[must_use]
pub fn caption_size(ctx: &egui::Context) -> f32 {
    theme::theme(ctx).size(TextRole::Caption)
}
