//! Input controls: chips, switches, dropdowns, menu buttons, the integer and floating
//! sliders, the search field and the labelled text field.

use crate::theme::{self, TextRole, palette};
use egui::{Color32, FontId, Rect, RichText, Sense, Stroke, TextStyle, Ui, Vec2};

use super::buttons::*;

/// A chip, for the row of choices above a list.
pub fn chip(ui: &mut Ui, selected: bool, text: &str) -> egui::Response {
    chip_sized(ui, selected, text, 24.0)
}

/// A chip at the compact height used by modal title rows and other dense headers.
pub fn chip_compact(ui: &mut Ui, selected: bool, text: &str) -> egui::Response {
    chip_sized(ui, selected, text, 16.0)
}

pub(super) fn chip_sized(ui: &mut Ui, selected: bool, text: &str, min_height: f32) -> egui::Response {
    let palette = palette(ui.ctx());
    let (colour, fill, stroke) = if selected {
        (
            palette.accent,
            palette.accent_bg,
            Stroke::new(1.0, palette.accent_border),
        )
    } else {
        (
            palette.text_2,
            Color32::TRANSPARENT,
            Stroke::new(1.0, palette.border),
        )
    };
    ui.scope(|ui| {
        if min_height < 24.0 {
            ui.spacing_mut().button_padding = Vec2::new(5.0, 1.0);
        }
        let widgets = &mut ui.style_mut().visuals.widgets;
        widgets.inactive.weak_bg_fill = fill;
        widgets.hovered.weak_bg_fill = if selected {
            palette.accent_border
        } else {
            palette.surface_2
        };
        widgets.active.weak_bg_fill = palette.surface_3;
        widgets.inactive.bg_stroke = stroke;
        widgets.hovered.bg_stroke = Stroke::new(
            1.0,
            if selected {
                palette.accent
            } else {
                palette.accent_border
            },
        );
        widgets.active.bg_stroke = Stroke::new(1.0, palette.accent_border);
        ui.add(
            egui::Button::new(RichText::new(text).size(theme::MICRO).color(colour))
                .corner_radius(theme::radius_small())
                .min_size(Vec2::new(0.0, min_height)),
        )
    })
    .inner
}

/// A switch: a track and a knob, with its label beside it. Returns whether it was clicked.
///
/// Drawn from the palette rather than from the platform's checkbox, so it follows the light
/// and dark themes and reads as one control with the chip and the button beside it. The
/// caller owns the state: this draws what it is told and reports the click.
pub fn switch(ui: &mut Ui, on: bool, label: &str) -> bool {
    let palette = palette(ui.ctx());
    // The instrument mockup's toggle: a 22 x 12 track with an 8 px thumb, tinted with the
    // accent surface when on instead of a bright white pill. The label stays beside it.
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        FontId::proportional(9.5),
        if on { palette.accent_2 } else { palette.text_3 },
    );
    let track = Vec2::new(22.0, 12.0);
    let width = track.x + 6.0 + galley.size().x;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 16.0), Sense::click());
    let track_rect = Rect::from_center_size(egui::pos2(rect.left() + track.x / 2.0, rect.center().y), track);
    let fill = if on { palette.accent_bg } else { palette.surface_3 };
    ui.painter().rect_filled(track_rect, 6.0, fill);
    ui.painter().rect_stroke(
        track_rect,
        6.0,
        Stroke::new(
            1.0,
            if on {
                palette.accent_border
            } else {
                palette.border_2
            },
        ),
        egui::StrokeKind::Inside,
    );
    let knob = if on {
        track_rect.right() - 8.0
    } else {
        track_rect.left() + 6.0
    };
    ui.painter().circle_filled(
        egui::pos2(knob, track_rect.center().y),
        4.0,
        if on { palette.accent } else { palette.text_3 },
    );
    ui.painter().galley(
        egui::pos2(track_rect.right() + 6.0, rect.center().y - galley.size().y / 2.0),
        galley,
        if on { palette.accent_2 } else { palette.text_3 },
    );
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, label));
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.clicked()
}

/// A select box in the suite's language.
///
/// The button is the same surface, border and corner as the other controls, and the open
/// list uses the page surface instead of egui's neutral grey. The options are `(value, label)`
/// pairs; the label of the selected value is what the button shows. Returns whether the
/// selection changed.
///
/// The value type is compared with `PartialEq` and cloned only when an option is chosen, so
/// an option list can carry `String` device names or small `Copy` enums.
pub fn dropdown<T>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    selected: &mut T,
    options: &[(T, String)],
) -> bool
where
    T: Clone + PartialEq,
{
    dropdown_with_text_size(ui, id, selected, options, 9.5)
}

/// The same dropdown at the instrument bar's 8 px select size.
///
/// The command bar's ARP strip follows the mockup's 20 px selects; a full 9.5 px dropdown
/// needs wider boxes and steals width from the output monitor. The menu, surface and
/// selection language are shared with [`dropdown`]; only the text is smaller.
pub fn dropdown_compact<T>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    selected: &mut T,
    options: &[(T, String)],
) -> bool
where
    T: Clone + PartialEq,
{
    dropdown_with_text_size(ui, id, selected, options, 8.0)
}

pub(super) fn dropdown_with_text_size<T>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    selected: &mut T,
    options: &[(T, String)],
    text_size: f32,
) -> bool
where
    T: Clone + PartialEq,
{
    let theme = theme::theme(ui.ctx());
    let palette = theme.palette;
    let selected_text = options
        .iter()
        .find(|(value, _)| value == selected)
        .map(|(_, label)| label.clone())
        .unwrap_or_default();
    let mut changed = false;
    ui.scope(|ui| {
        let visuals = &mut ui.style_mut().visuals;
        visuals.window_fill = palette.surface;
        visuals.window_stroke = Stroke::new(1.0, palette.border);
        visuals.window_corner_radius = egui::CornerRadius::same(2);
        visuals.menu_corner_radius = egui::CornerRadius::same(2);
        visuals.selection.bg_fill = palette.accent_bg;
        visuals.selection.stroke = Stroke::new(1.0, palette.accent_border);
        let widgets = &mut visuals.widgets;
        widgets.inactive.weak_bg_fill = palette.surface_3;
        widgets.hovered.weak_bg_fill = palette.accent_bg;
        widgets.active.weak_bg_fill = palette.accent_bg;
        widgets.open.weak_bg_fill = palette.accent_bg;
        widgets.inactive.bg_fill = palette.surface_3;
        widgets.hovered.bg_fill = palette.accent_bg;
        widgets.active.bg_fill = palette.accent_bg;
        widgets.open.bg_fill = palette.accent_bg;
        widgets.inactive.bg_stroke = Stroke::new(1.0, palette.border_2);
        widgets.hovered.bg_stroke = Stroke::new(1.0, palette.accent_border);
        widgets.active.bg_stroke = Stroke::new(1.0, palette.accent_border);
        widgets.open.bg_stroke = Stroke::new(1.0, palette.accent_border);
        widgets.inactive.fg_stroke = Stroke::new(1.0, palette.text_2);
        widgets.hovered.fg_stroke = Stroke::new(1.0, palette.text);
        widgets.active.fg_stroke = Stroke::new(1.0, palette.text);
        widgets.open.fg_stroke = Stroke::new(1.0, palette.text);
        for widget in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
            &mut widgets.open,
        ] {
            widget.corner_radius = egui::CornerRadius::same(4);
        }
        let chevron = palette.text_4;
        egui::ComboBox::from_id_salt(id)
            .width(ui.available_width())
            .truncate()
            .selected_text(RichText::new(selected_text).size(text_size).color(palette.text_2))
            .icon(move |ui, rect, _visuals, _open| {
                let center = rect.center();
                let half_width = 4.0;
                let half_height = 2.2;
                let stroke = Stroke::new(1.0, chevron);
                let bottom = egui::pos2(center.x, center.y + half_height);
                ui.painter().line_segment(
                    [egui::pos2(center.x - half_width, center.y - half_height), bottom],
                    stroke,
                );
                ui.painter().line_segment(
                    [bottom, egui::pos2(center.x + half_width, center.y - half_height)],
                    stroke,
                );
            })
            .show_ui(ui, |ui| {
                for (value, label) in options {
                    changed |= ui
                        .selectable_value(
                            selected,
                            value.clone(),
                            RichText::new(label).size(text_size).color(palette.text_2),
                        )
                        .changed();
                }
            });
    });
    changed
}

/// A menu button in the suite's language.
///
/// The closed button uses the secondary-button surface and the opened list uses the page
/// surface, border and accent selection instead of egui's neutral grey menu. The caller keeps
/// control of the label's size and colour, so a compact `…` trigger and a full-word trigger
/// share the same theming.
pub fn menu_button<R>(
    ui: &mut Ui,
    label: impl Into<egui::WidgetText>,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<Option<R>> {
    menu_button_sized(ui, label, Vec2::ZERO, add_contents)
}

/// The same themed menu button with an explicit minimum hit rectangle.
///
/// Use this for compact icon triggers such as `…` so the target can stay readable even when the
/// glyph alone would produce a very narrow button.
pub fn menu_button_sized<R>(
    ui: &mut Ui,
    label: impl Into<egui::WidgetText>,
    min_size: Vec2,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<Option<R>> {
    let palette = palette(ui.ctx());
    ui.scope(|ui| {
        button_style(ui, false);
        let visuals = &mut ui.style_mut().visuals;
        visuals.window_fill = palette.surface;
        visuals.window_stroke = Stroke::new(1.0, palette.border);
        visuals.window_corner_radius = egui::CornerRadius::same(2);
        visuals.menu_corner_radius = egui::CornerRadius::same(2);
        visuals.selection.bg_fill = palette.accent_bg;
        visuals.selection.stroke = Stroke::new(1.0, palette.accent_border);
        let widgets = &mut visuals.widgets;
        widgets.inactive.fg_stroke = Stroke::new(1.0, palette.text_2);
        widgets.hovered.fg_stroke = Stroke::new(1.0, palette.text);
        widgets.active.fg_stroke = Stroke::new(1.0, palette.text);
        widgets.open.fg_stroke = Stroke::new(1.0, palette.text);
        let (response, inner) =
            egui::menu::MenuButton::from_button(egui::Button::new(label).min_size(min_size))
                .ui(ui, add_contents);
        egui::InnerResponse::new(inner.map(|inner| inner.inner), response)
    })
    .inner
}

/// A slider in the switch's language: a label, the value in the accent, and a track wide
/// enough to place a value on.
///
/// The label is part of the control rather than a cell beside it: a row of sliders whose
/// names live in a fixed column puts the number a person is changing far from the word that
/// says what it changes. The track is the full width, the value is a badge at the right, and
/// the minimum and maximum are printed under the ends so a drag has a scale.
///
/// Keyboard: arrows by one, Page Up/Down by five, Home and End for the ends. Returns whether
/// the value changed.
pub fn slider(ui: &mut Ui, label: &str, value: &mut u16, min: u16, max: u16, suffix: &str) -> bool {
    let palette = palette(ui.ctx());
    let available = ui.available_width();
    let width = if available.is_finite() {
        available.max(24.0)
    } else {
        120.0
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 52.0), Sense::click_and_drag());
    let span = f32::from(max.saturating_sub(min)).max(1.0);
    let mut changed = false;

    // The name, and the value as the accent badge a person reads before dragging.
    ui.painter().text(
        egui::pos2(rect.left(), rect.top() + 1.0),
        egui::Align2::LEFT_TOP,
        label,
        FontId::proportional(theme::BODY_SMALL),
        palette.text_2,
    );
    let value_text = format!("{value}{suffix}");
    let value_galley = ui.painter().layout_no_wrap(
        value_text.clone(),
        FontId::new(theme::CAPTION, egui::FontFamily::Monospace),
        palette.accent,
    );
    let badge_width = value_galley.size().x + 18.0;
    let badge = Rect::from_min_size(
        egui::pos2(rect.right() - badge_width, rect.top() - 1.0),
        Vec2::new(badge_width, 21.0),
    );
    ui.painter()
        .rect_filled(badge, theme::radius_small(), palette.accent_bg);
    ui.painter().galley(
        egui::pos2(
            badge.center().x - value_galley.size().x / 2.0,
            badge.center().y - value_galley.size().y / 2.0,
        ),
        value_galley,
        palette.accent,
    );

    // The track, its filled part, and the knob.
    let track_y = rect.top() + 33.0;
    let track = Rect::from_min_max(
        egui::pos2(rect.left() + 2.0, track_y - 3.0),
        egui::pos2(rect.right() - 2.0, track_y + 3.0),
    );
    let fraction = (f32::from(value.saturating_sub(min)) / span).clamp(0.0, 1.0);
    ui.painter().rect_filled(track, 3.0, palette.surface_3);
    let knob_x = track.left() + track.width() * fraction;
    let filled = Rect::from_min_max(track.min, egui::pos2(knob_x, track.max.y));
    ui.painter().rect_filled(filled, 3.0, palette.accent);
    let hot = response.hovered() || response.dragged();
    let radius = if hot { 9.0 } else { 7.5 };
    ui.painter()
        .circle_filled(egui::pos2(knob_x, track_y), radius, Color32::WHITE);
    ui.painter().circle_stroke(
        egui::pos2(knob_x, track_y),
        radius,
        Stroke::new(2.0, palette.accent),
    );
    ui.painter().text(
        egui::pos2(track.left(), rect.bottom() - 1.0),
        egui::Align2::LEFT_BOTTOM,
        min.to_string(),
        FontId::proportional(theme::MICRO),
        palette.text_4,
    );
    ui.painter().text(
        egui::pos2(track.right(), rect.bottom() - 1.0),
        egui::Align2::RIGHT_BOTTOM,
        max.to_string(),
        FontId::proportional(theme::MICRO),
        palette.text_4,
    );

    // A click or a drag sets the value from the pointer's place on the track.
    if (response.clicked() || response.dragged())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let fraction = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0);
        let next = min + (fraction * span).round() as u16;
        if next != *value {
            *value = next;
            changed = true;
        }
    }
    if response.clicked() {
        response.request_focus();
    }
    if response.has_focus() {
        let mut step = 0_i32;
        ui.input(|input| {
            if input.key_pressed(egui::Key::ArrowLeft) || input.key_pressed(egui::Key::ArrowDown) {
                step -= 1;
            }
            if input.key_pressed(egui::Key::ArrowRight) || input.key_pressed(egui::Key::ArrowUp) {
                step += 1;
            }
            if input.key_pressed(egui::Key::PageDown) {
                step -= 5;
            }
            if input.key_pressed(egui::Key::PageUp) {
                step += 5;
            }
            if input.key_pressed(egui::Key::Home) {
                step = i32::from(min) - i32::from(*value);
            }
            if input.key_pressed(egui::Key::End) {
                step = i32::from(max) - i32::from(*value);
            }
        });
        if step != 0 {
            let next = (i32::from(*value) + step).clamp(i32::from(min), i32::from(max)) as u16;
            if next != *value {
                *value = next;
                changed = true;
            }
        }
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            theme::radius_small(),
            Stroke::new(1.0, palette.accent),
            egui::StrokeKind::Inside,
        );
    }
    response
        .widget_info(|| egui::WidgetInfo::slider(true, f64::from(*value), format!("{label}: {value_text}")));
    if response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if hot || response.has_focus() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    changed
}

/// A decimal slider in the same language as [`slider`].
///
/// The value is printed in the accent badge with `decimals` places, the track is linear
/// between `min` and `max`, and the pointer and keyboard steps quantise to the displayed
/// precision. The caller owns the value; the return value says whether it changed.
pub fn slider_f64(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    min: f64,
    max: f64,
    suffix: &str,
    decimals: usize,
) -> bool {
    slider_f64_impl(ui, label, value, min, max, suffix, decimals, None)
}

#[cfg(feature = "audio")]
pub(crate) fn slider_f64_with_default(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    min: f64,
    max: f64,
    suffix: &str,
    decimals: usize,
    default_value: f64,
) -> bool {
    slider_f64_impl(ui, label, value, min, max, suffix, decimals, Some(default_value))
}

pub(super) fn slider_f64_impl(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    min: f64,
    max: f64,
    suffix: &str,
    decimals: usize,
    default_value: Option<f64>,
) -> bool {
    let palette = palette(ui.ctx());
    let decimals = decimals.min(6);
    if !value.is_finite() {
        *value = min;
    }
    let span = max - min;
    let span = if span.is_finite() && span > 0.0 { span } else { 1.0 };
    let available = ui.available_width();
    let width = if available.is_finite() {
        available.max(24.0)
    } else {
        120.0
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 52.0), Sense::click_and_drag());
    let mut changed = false;

    ui.painter().text(
        egui::pos2(rect.left(), rect.top() + 1.0),
        egui::Align2::LEFT_TOP,
        label,
        FontId::proportional(theme::BODY_SMALL),
        palette.text_2,
    );
    let value_text = format!("{:.*}{}", decimals, *value, suffix);
    let value_galley = ui.painter().layout_no_wrap(
        value_text.clone(),
        FontId::new(theme::CAPTION, egui::FontFamily::Monospace),
        palette.accent,
    );
    let badge_width = value_galley.size().x + 18.0;
    let badge = Rect::from_min_size(
        egui::pos2(rect.right() - badge_width, rect.top() - 1.0),
        Vec2::new(badge_width, 21.0),
    );
    ui.painter()
        .rect_filled(badge, theme::radius_small(), palette.accent_bg);
    ui.painter().galley(
        egui::pos2(
            badge.center().x - value_galley.size().x / 2.0,
            badge.center().y - value_galley.size().y / 2.0,
        ),
        value_galley,
        palette.accent,
    );

    let track_y = rect.top() + 33.0;
    let track = Rect::from_min_max(
        egui::pos2(rect.left() + 2.0, track_y - 3.0),
        egui::pos2(rect.right() - 2.0, track_y + 3.0),
    );
    let fraction = if span > 0.0 {
        ((*value - min) / span).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    ui.painter().rect_filled(track, 3.0, palette.surface_3);
    let knob_x = track.left() + track.width() * fraction;
    let filled = Rect::from_min_max(track.min, egui::pos2(knob_x, track.max.y));
    ui.painter().rect_filled(filled, 3.0, palette.accent);
    let hot = response.hovered() || response.dragged();
    let radius = if hot { 9.0 } else { 7.5 };
    ui.painter()
        .circle_filled(egui::pos2(knob_x, track_y), radius, Color32::WHITE);
    ui.painter().circle_stroke(
        egui::pos2(knob_x, track_y),
        radius,
        Stroke::new(2.0, palette.accent),
    );
    ui.painter().text(
        egui::pos2(track.left(), rect.bottom() - 1.0),
        egui::Align2::LEFT_BOTTOM,
        min.to_string(),
        FontId::proportional(theme::MICRO),
        palette.text_4,
    );
    ui.painter().text(
        egui::pos2(track.right(), rect.bottom() - 1.0),
        egui::Align2::RIGHT_BOTTOM,
        max.to_string(),
        FontId::proportional(theme::MICRO),
        palette.text_4,
    );

    let step = 10_f64.powi(-(decimals as i32));
    if (response.clicked() || response.dragged())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let fraction = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0);
        let raw = min + f64::from(fraction) * span;
        let next = ((raw / step).round() * step).clamp(min, max);
        if (next - *value).abs() > 1e-12 {
            *value = next;
            changed = true;
        }
    }
    if response.clicked() {
        response.request_focus();
    }
    if response.has_focus() {
        let mut delta = 0.0_f64;
        ui.input(|input| {
            if input.key_pressed(egui::Key::ArrowLeft) || input.key_pressed(egui::Key::ArrowDown) {
                delta -= step;
            }
            if input.key_pressed(egui::Key::ArrowRight) || input.key_pressed(egui::Key::ArrowUp) {
                delta += step;
            }
            if input.key_pressed(egui::Key::PageDown) {
                delta -= step * 10.0;
            }
            if input.key_pressed(egui::Key::PageUp) {
                delta += step * 10.0;
            }
            if input.key_pressed(egui::Key::Home) {
                delta = min - *value;
            }
            if input.key_pressed(egui::Key::End) {
                delta = max - *value;
            }
        });
        if delta != 0.0 {
            let next = (*value + delta).clamp(min, max);
            if (next - *value).abs() > 1e-12 {
                *value = next;
                changed = true;
            }
        }
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            theme::radius_small(),
            Stroke::new(1.0, palette.accent),
            egui::StrokeKind::Inside,
        );
    }
    if let Some(default_value) = default_value.filter(|default| default.is_finite()) {
        let mut reset = false;
        response.context_menu(|ui| {
            if ui.button("Reset to default").clicked() {
                reset = true;
                ui.close();
            }
        });
        if reset {
            let next = default_value.clamp(min, max);
            if (next - *value).abs() > 1e-12 {
                *value = next;
                changed = true;
            }
        }
    }
    response.widget_info(|| egui::WidgetInfo::slider(true, *value, format!("{label}: {value_text}")));
    if response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if hot || response.has_focus() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    changed
}

/// A decimal slider on a logarithmic track.
///
/// The value is printed in the accent badge, the pointer maps linearly in `ln(value)` between
/// `min` and `max`, and the track labels its endpoints plus every power of ten between them.
/// This is the frequency-like control: `20 Hz` to `20 kHz` gets useful resolution at the low
/// end rather than a single pixel for the whole audible bass range. `min` must be positive;
/// an unusable range leaves the value alone and draws nothing. The caller owns the value and
/// the return value says whether it changed.
pub fn slider_log_f64(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    min: f64,
    max: f64,
    suffix: &str,
    decimals: usize,
) -> bool {
    slider_log_f64_impl(ui, label, value, min, max, suffix, decimals, None)
}

#[cfg(feature = "audio")]
pub(crate) fn slider_log_f64_with_default(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    min: f64,
    max: f64,
    suffix: &str,
    decimals: usize,
    default_value: f64,
) -> bool {
    slider_log_f64_impl(ui, label, value, min, max, suffix, decimals, Some(default_value))
}

pub(super) fn slider_log_f64_impl(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    min: f64,
    max: f64,
    suffix: &str,
    decimals: usize,
    default_value: Option<f64>,
) -> bool {
    if !min.is_finite() || !max.is_finite() || min <= 0.0 || max <= min {
        return false;
    }
    let palette = palette(ui.ctx());
    let decimals = decimals.min(6);
    if !value.is_finite() {
        *value = min;
    }
    *value = value.clamp(min, max);
    let available = ui.available_width();
    let width = if available.is_finite() {
        available.max(24.0)
    } else {
        120.0
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 58.0), Sense::click_and_drag());
    let mut changed = false;

    ui.painter().text(
        egui::pos2(rect.left(), rect.top() + 1.0),
        egui::Align2::LEFT_TOP,
        label,
        FontId::proportional(theme::BODY_SMALL),
        palette.text_2,
    );
    let value_text = format!("{:.*}{}", decimals, *value, suffix);
    let value_galley = ui.painter().layout_no_wrap(
        value_text.clone(),
        FontId::new(theme::CAPTION, egui::FontFamily::Monospace),
        palette.accent,
    );
    let badge_width = value_galley.size().x + 18.0;
    let badge = Rect::from_min_size(
        egui::pos2(rect.right() - badge_width, rect.top() - 1.0),
        Vec2::new(badge_width, 21.0),
    );
    ui.painter()
        .rect_filled(badge, theme::radius_small(), palette.accent_bg);
    ui.painter().galley(
        egui::pos2(
            badge.center().x - value_galley.size().x / 2.0,
            badge.center().y - value_galley.size().y / 2.0,
        ),
        value_galley,
        palette.accent,
    );

    let track_y = rect.top() + 31.0;
    let track = Rect::from_min_max(
        egui::pos2(rect.left() + 2.0, track_y - 3.0),
        egui::pos2(rect.right() - 2.0, track_y + 3.0),
    );
    let fraction = log_fraction(*value, min, max);
    ui.painter().rect_filled(track, 3.0, palette.surface_3);
    let knob_x = track.left() + track.width() * fraction as f32;
    let filled = Rect::from_min_max(track.min, egui::pos2(knob_x, track.max.y));
    ui.painter().rect_filled(filled, 3.0, palette.accent);
    let hot = response.hovered() || response.dragged();
    let radius = if hot { 9.0 } else { 7.5 };
    ui.painter()
        .circle_filled(egui::pos2(knob_x, track_y), radius, Color32::WHITE);
    ui.painter().circle_stroke(
        egui::pos2(knob_x, track_y),
        radius,
        Stroke::new(2.0, palette.accent),
    );

    let mut ticks = Vec::new();
    ticks.push(min);
    let mut power = 10_f64.powi(min.log10().ceil() as i32);
    while power < max {
        if power > min {
            ticks.push(power);
        }
        power *= 10.0;
    }
    ticks.push(max);
    for (index, tick) in ticks.iter().enumerate() {
        let x = track.left() + track.width() * log_fraction(*tick, min, max) as f32;
        ui.painter().line_segment(
            [
                egui::pos2(x, track.bottom() + 2.0),
                egui::pos2(x, track.bottom() + 5.0),
            ],
            Stroke::new(1.0, palette.border_2),
        );
        let alignment = if index + 1 == ticks.len() {
            egui::Align2::RIGHT_TOP
        } else if index == 0 {
            egui::Align2::LEFT_TOP
        } else {
            egui::Align2::CENTER_TOP
        };
        ui.painter().text(
            egui::pos2(x, track.bottom() + 6.0),
            alignment,
            log_tick_label(*tick),
            FontId::new(theme::MICRO, egui::FontFamily::Monospace),
            palette.text_4,
        );
    }

    let step = 10_f64.powi(-(decimals as i32));
    if (response.clicked() || response.dragged())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let fraction = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64;
        let raw = min * (max / min).powf(fraction);
        let next = ((raw / step).round() * step).clamp(min, max);
        if (next - *value).abs() > 1e-12 {
            *value = next;
            changed = true;
        }
    }
    if response.clicked() {
        response.request_focus();
    }
    if response.has_focus() {
        let current_fraction = log_fraction(*value, min, max);
        let mut target_fraction = current_fraction;
        let mut use_target = false;
        ui.input(|input| {
            if input.key_pressed(egui::Key::ArrowLeft) || input.key_pressed(egui::Key::ArrowDown) {
                target_fraction -= 0.005;
                use_target = true;
            }
            if input.key_pressed(egui::Key::ArrowRight) || input.key_pressed(egui::Key::ArrowUp) {
                target_fraction += 0.005;
                use_target = true;
            }
            if input.key_pressed(egui::Key::PageDown) {
                target_fraction -= 0.05;
                use_target = true;
            }
            if input.key_pressed(egui::Key::PageUp) {
                target_fraction += 0.05;
                use_target = true;
            }
            if input.key_pressed(egui::Key::Home) {
                target_fraction = 0.0;
                use_target = true;
            }
            if input.key_pressed(egui::Key::End) {
                target_fraction = 1.0;
                use_target = true;
            }
        });
        if use_target {
            let raw = min * (max / min).powf(target_fraction.clamp(0.0, 1.0));
            let next = ((raw / step).round() * step).clamp(min, max);
            if (next - *value).abs() > 1e-12 {
                *value = next;
                changed = true;
            }
        }
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            theme::radius_small(),
            Stroke::new(1.0, palette.accent),
            egui::StrokeKind::Inside,
        );
    }
    if let Some(default_value) = default_value.filter(|default| default.is_finite()) {
        let mut reset = false;
        response.context_menu(|ui| {
            if ui.button("Reset to default").clicked() {
                reset = true;
                ui.close();
            }
        });
        if reset {
            let next = default_value.clamp(min, max);
            if (next - *value).abs() > 1e-12 {
                *value = next;
                changed = true;
            }
        }
    }
    response.widget_info(|| egui::WidgetInfo::slider(true, *value, format!("{label}: {value_text}")));
    if response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if hot || response.has_focus() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    changed
}

pub(super) fn log_fraction(value: f64, min: f64, max: f64) -> f64 {
    if value <= 0.0 || max <= min || min <= 0.0 {
        return 0.0;
    }
    ((value.ln() - min.ln()) / (max / min).ln()).clamp(0.0, 1.0)
}

pub(super) fn log_tick_label(value: f64) -> String {
    let rounded = value.round();
    if (value - rounded).abs() < 1e-9 && rounded >= 1_000.0 {
        format!("{}k", rounded / 1_000.0)
    } else {
        format!("{rounded}")
    }
}

/// A text field for filtering a list, sized for the right-hand end of a page header.
pub fn search_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> egui::Response {
    let theme = theme::theme(ui.ctx());
    ui.add(
        egui::TextEdit::singleline(text)
            .hint_text(hint)
            .desired_width(width)
            .font(theme.font(TextRole::Body))
            .margin(egui::Margin::symmetric(theme.spacing.md as i8, 7)),
    )
}

/// A labelled text field, for the forms.
pub fn field(ui: &mut Ui, label: &str, hint: &str, value: &mut String) {
    let palette = palette(ui.ctx());
    ui.label(
        RichText::new(label)
            .size(theme::BODY_SMALL)
            .strong()
            .color(palette.text_2),
    );
    ui.add_space(6.0);
    ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width(f32::INFINITY)
            .font(TextStyle::Body)
            .margin(egui::Margin::symmetric(10, 7)),
    );
    ui.add_space(8.0);
}
