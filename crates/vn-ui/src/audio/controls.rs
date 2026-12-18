//! The parameter controls: knobs, choice cyclers, switches, sliders and the compact text
//! slider. The caller owns every value; a widget only paints and reports whether a gesture
//! changed it.

use crate::theme::{self};
use egui::{Align2, Color32, CursorIcon, FontId, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2};
use vn_audio::{ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale};

use super::modulation::*;
use super::support::*;

/// A rotary control with a label, value and a drag/keyboard gesture.
///
/// The knob owns no state: the caller's value is the state and the return value says whether
/// it moved this frame. Dragging vertically changes it, Shift makes the drag fine, the arrow
/// keys change it when focused and a supplied [`Knob::default_value`] is restored by a double
/// click. A logarithmic knob maps its range in log space; a non-positive range falls back to
/// linear so a bad descriptor cannot divide by zero.
pub struct Knob<'a> {
    pub(super) label: &'a str,
    pub(super) value: &'a mut f64,
    pub(super) min: f64,
    pub(super) max: f64,
    pub(super) unit: &'a str,
    pub(super) decimals: usize,
    pub(super) display_value: Option<&'a str>,
    pub(super) logarithmic: bool,
    pub(super) size: f32,
    pub(super) width: Option<f32>,
    pub(super) display_label: Option<&'a str>,
    pub(super) default_value: Option<f64>,
    pub(super) enabled: bool,
    pub(super) tone: KnobTone,
    pub(super) modulation: Option<f64>,
    pub(super) modulation_menu: Option<ModulationMenu<'a>>,
}

/// The colour family of a knob's value ring.
///
/// The mockup uses the accent ring for ordinary parameters and an amber ring for modulation
/// amounts and expression controls (cross modulation, feedback, resonance, envelope depth,
/// velocity). The tone changes only the ring; the dark dial, pointer and text stay shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KnobTone {
    /// The kit accent: the ordinary parameter ring.
    #[default]
    Accent,
    /// The warning/amber family used for modulation amounts and expression.
    Amber,
}

/// A choice control bound to an engine parameter descriptor.
///
/// The choices and the selected label come from the descriptor. The caller owns the value;
/// the widget returns whether the selection changed. A descriptor that is not a choice, or
/// has no labelled choices, draws nothing and returns `false`.
pub struct ParameterSelector<'a> {
    pub(super) descriptor: &'a ParameterDescriptor,
    pub(super) value: &'a mut f64,
    pub(super) salt: &'a str,
    pub(super) enabled: bool,
    pub(super) width: f32,
}

impl<'a> ParameterSelector<'a> {
    /// Bind a choice descriptor to the caller's value.
    #[must_use]
    pub fn from_descriptor(descriptor: &'a ParameterDescriptor, value: &'a mut f64, salt: &'a str) -> Self {
        Self {
            descriptor,
            value,
            salt,
            enabled: true,
            width: 120.0,
        }
    }

    /// The widest the closed selector may be, in pixels.
    ///
    /// The mockup's selectors are compact inline controls rather than full-card fields. The
    /// caller can ask for a narrower one for a dense row; the control never exceeds the
    /// available width.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = width.clamp(64.0, 320.0);
        self
    }

    /// Whether the selector accepts pointer and keyboard input.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Draw the selected value and its open list; return whether the selection changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        if self.enabled {
            self.show_enabled(ui)
        } else {
            ui.add_enabled_ui(false, |ui| self.show_enabled(ui)).inner
        }
    }

    fn show_enabled(self, ui: &mut Ui) -> bool {
        if self.descriptor.kind != ParameterKind::Choice || self.descriptor.choices.is_empty() {
            return false;
        }
        let theme = theme::theme(ui.ctx());
        let palette = theme.palette;
        let selected_text = self
            .descriptor
            .choices
            .iter()
            .find(|choice| (choice.value - *self.value).abs() < 1e-9)
            .map_or("", |choice| choice.label);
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
            for widget in [
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
                &mut widgets.open,
            ] {
                widget.weak_bg_fill = palette.surface_3;
                widget.bg_fill = palette.surface_3;
                widget.bg_stroke = Stroke::new(1.0, palette.border_2);
                widget.fg_stroke = Stroke::new(1.0, palette.text_2);
                widget.corner_radius = egui::CornerRadius::same(2);
            }
            for widget in [&mut widgets.hovered, &mut widgets.active, &mut widgets.open] {
                widget.weak_bg_fill = palette.accent_bg;
                widget.bg_fill = palette.accent_bg;
                widget.bg_stroke = Stroke::new(1.0, palette.accent_border);
                widget.fg_stroke = Stroke::new(1.0, palette.text);
            }
            let combo_id = ui.make_persistent_id(self.salt);
            let interaction = egui::ComboBox::from_id_salt(self.salt)
                .width(ui.available_width().min(self.width))
                .truncate()
                .selected_text(RichText::new(selected_text).size(9.5).color(palette.text_2))
                .show_ui(ui, |ui| {
                    for choice in self.descriptor.choices {
                        changed |= ui
                            .selectable_value(
                                self.value,
                                choice.value,
                                RichText::new(choice.label).size(9.5).color(palette.text_2),
                            )
                            .changed();
                    }
                });
            let response = interaction.response;
            if response.clicked() {
                response.request_focus();
            }
            if ui.is_enabled() && response.has_focus() && !egui::ComboBox::is_open(ui.ctx(), combo_id) {
                let len = self.descriptor.choices.len();
                let current = self
                    .descriptor
                    .choices
                    .iter()
                    .position(|choice| (choice.value - *self.value).abs() < 1e-9)
                    .unwrap_or(0);
                let mut target = None;
                ui.input(|input| {
                    if input.key_pressed(egui::Key::ArrowDown) || input.key_pressed(egui::Key::ArrowRight) {
                        target = Some((current + 1) % len);
                    }
                    if input.key_pressed(egui::Key::ArrowUp) || input.key_pressed(egui::Key::ArrowLeft) {
                        target = Some((current + len - 1) % len);
                    }
                    if input.key_pressed(egui::Key::Home) {
                        target = Some(0);
                    }
                    if input.key_pressed(egui::Key::End) {
                        target = Some(len - 1);
                    }
                });
                if let Some(index) = target
                    && let Some(choice) = self.descriptor.choices.get(index)
                    && (choice.value - *self.value).abs() > 1e-9
                {
                    *self.value = choice.value;
                    changed = true;
                }
            }
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::ComboBox,
                    true,
                    format!("{}: {selected_text}", self.descriptor.name),
                )
            });
        });
        changed
    }
}

/// A choice control that cycles instead of opening a list.
///
/// Helm's waveform selectors use a two-gesture button: a primary click advances to the next
/// choice and a secondary click goes back, wrapping at both ends. The selected label and the
/// choices still come from the engine descriptor; the caller owns the value and the widget
/// returns whether it changed. A descriptor that is not a choice, or has no labelled choices,
/// draws nothing and returns `false`.
pub struct ParameterCycler<'a> {
    descriptor: &'a ParameterDescriptor,
    value: &'a mut f64,
    salt: &'a str,
    enabled: bool,
    width: f32,
}

impl<'a> ParameterCycler<'a> {
    /// Bind a choice descriptor to the caller's value.
    #[must_use]
    pub fn from_descriptor(descriptor: &'a ParameterDescriptor, value: &'a mut f64, salt: &'a str) -> Self {
        Self {
            descriptor,
            value,
            salt,
            enabled: true,
            width: 96.0,
        }
    }

    /// The widest the button may be, in pixels.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = width.clamp(64.0, 320.0);
        self
    }

    /// Whether the button accepts pointer and keyboard input.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Draw the current choice and return whether it changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        if self.enabled {
            self.show_enabled(ui)
        } else {
            ui.add_enabled_ui(false, |ui| self.show_enabled(ui)).inner
        }
    }

    fn show_enabled(self, ui: &mut Ui) -> bool {
        if self.descriptor.kind != ParameterKind::Choice || self.descriptor.choices.is_empty() {
            return false;
        }
        let palette = theme::palette(ui.ctx());
        let len = self.descriptor.choices.len();
        let mut current = self
            .descriptor
            .choices
            .iter()
            .position(|choice| (choice.value - *self.value).abs() < 1e-9)
            .unwrap_or(0);
        let width = ui.available_width().min(self.width).max(0.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 18.0), Sense::hover());
        let response = ui.interact(rect, ui.make_persistent_id(self.salt), Sense::click());
        let hovered = response.hovered() || response.has_focus();
        let fill = if hovered {
            palette.accent_bg
        } else {
            palette.surface_3
        };
        let stroke = if hovered {
            palette.accent_border
        } else {
            palette.border_2
        };
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, egui::CornerRadius::same(2), fill);
        painter.rect_stroke(
            rect,
            egui::CornerRadius::same(2),
            Stroke::new(1.0, stroke),
            egui::StrokeKind::Inside,
        );
        let selected = self.descriptor.choices[current].label;
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            selected,
            FontId::new(9.5, egui::FontFamily::Monospace),
            palette.text_2,
        );
        let mut changed = false;
        if ui.is_enabled() {
            let mut target = None;
            if response.clicked() {
                target = Some((current + 1) % len);
                response.request_focus();
            } else if response.secondary_clicked() {
                target = Some((current + len - 1) % len);
                response.request_focus();
            }
            if response.has_focus() {
                ui.input(|input| {
                    if input.key_pressed(egui::Key::ArrowRight) || input.key_pressed(egui::Key::ArrowDown) {
                        target = Some((current + 1) % len);
                    }
                    if input.key_pressed(egui::Key::ArrowLeft) || input.key_pressed(egui::Key::ArrowUp) {
                        target = Some((current + len - 1) % len);
                    }
                    if input.key_pressed(egui::Key::Home) {
                        target = Some(0);
                    }
                    if input.key_pressed(egui::Key::End) {
                        target = Some(len - 1);
                    }
                });
            }
            if let Some(index) = target
                && let Some(choice) = self.descriptor.choices.get(index)
                && (choice.value - *self.value).abs() > 1e-9
            {
                *self.value = choice.value;
                current = index;
                changed = true;
            }
        }
        let shown = self.descriptor.choices[current].label;
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::ComboBox,
                true,
                format!("{}: {shown}", self.descriptor.name),
            )
        });
        response.on_hover_text(format!(
            "{}: {shown} - click for the next choice, right-click for the previous",
            self.descriptor.name
        ));
        changed
    }
}

/// A binary control bound to an engine parameter descriptor.
///
/// The switch label comes from the descriptor and the caller owns the state. A descriptor
/// that is not a switch draws nothing and returns `false`.
pub struct ParameterSwitch<'a> {
    pub(super) descriptor: &'a ParameterDescriptor,
    pub(super) on: &'a mut bool,
    pub(super) enabled: bool,
}

impl<'a> ParameterSwitch<'a> {
    /// Bind a switch descriptor to the caller's state.
    #[must_use]
    pub fn from_descriptor(descriptor: &'a ParameterDescriptor, on: &'a mut bool) -> Self {
        Self {
            descriptor,
            on,
            enabled: true,
        }
    }

    /// Whether the switch accepts pointer input.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Draw the switch and return whether it toggled.
    pub fn show(self, ui: &mut Ui) -> bool {
        if self.enabled {
            self.show_enabled(ui)
        } else {
            ui.add_enabled_ui(false, |ui| self.show_enabled(ui)).inner
        }
    }

    fn show_enabled(self, ui: &mut Ui) -> bool {
        if self.descriptor.kind != ParameterKind::Switch {
            return false;
        }
        let clicked = crate::widgets::switch(ui, *self.on, self.descriptor.name);
        if clicked {
            *self.on = !*self.on;
        }
        clicked
    }
}

/// A horizontal control bound to an engine parameter descriptor.
///
/// The label, range, unit, precision, logarithmic scale and pan formatting come from the
/// descriptor. The caller owns the value; the widget returns whether it changed. A pan
/// parameter uses the centred L/R presentation instead of a plain range.
pub struct ParameterSlider<'a> {
    pub(super) descriptor: &'a ParameterDescriptor,
    pub(super) value: &'a mut f64,
    pub(super) enabled: bool,
}

impl<'a> ParameterSlider<'a> {
    /// Bind a numeric descriptor to the caller's value.
    #[must_use]
    pub fn from_descriptor(descriptor: &'a ParameterDescriptor, value: &'a mut f64) -> Self {
        Self {
            descriptor,
            value,
            enabled: true,
        }
    }

    /// Whether the slider accepts pointer and keyboard input.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Draw the parameter and return whether the value changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        if self.enabled {
            self.show_enabled(ui)
        } else {
            ui.add_enabled_ui(false, |ui| self.show_enabled(ui)).inner
        }
    }

    fn show_enabled(self, ui: &mut Ui) -> bool {
        if self.descriptor.kind != ParameterKind::Number {
            return false;
        }
        if self.descriptor.format == ParameterFormat::Pan {
            return pan_slider(ui, self.descriptor, self.value);
        }
        let suffix = if self.descriptor.unit.is_empty() {
            String::new()
        } else {
            format!(" {}", self.descriptor.unit)
        };
        let decimals = usize::from(self.descriptor.precision);
        match self.descriptor.scale {
            ParameterScale::Linear => crate::widgets::slider_f64_with_default(
                ui,
                self.descriptor.name,
                self.value,
                self.descriptor.min,
                self.descriptor.max,
                &suffix,
                decimals,
                self.descriptor.default,
            ),
            ParameterScale::Logarithmic => crate::widgets::slider_log_f64_with_default(
                ui,
                self.descriptor.name,
                self.value,
                self.descriptor.min,
                self.descriptor.max,
                &suffix,
                decimals,
                self.descriptor.default,
            ),
        }
    }
}

/// A compact horizontal text slider bound to an engine parameter descriptor.
///
/// Helm presents some numeric controls as text sliders rather than knobs. This is the vn-core
/// equivalent: the descriptor supplies the label, range, precision, unit and logarithmic scale;
/// the value is shown as text above a thin track. The caller owns the value and gets whether it
/// moved. A non-finite value reads as the descriptor default clamped to the range, and dragging
/// or the arrow keys clamp to the descriptor bounds. A non-positive range draws nothing.
pub struct TextSlider<'a> {
    descriptor: &'a ParameterDescriptor,
    value: &'a mut f64,
    width: f32,
    display_label: Option<&'a str>,
    stacked: bool,
    compact: bool,
    enabled: bool,
    modulation: Option<f64>,
    modulation_menu: Option<ModulationMenu<'a>>,
}

impl<'a> TextSlider<'a> {
    /// Bind a numeric descriptor to the caller's value.
    #[must_use]
    pub fn from_descriptor(descriptor: &'a ParameterDescriptor, value: &'a mut f64) -> Self {
        Self {
            descriptor,
            value,
            width: 138.0,
            display_label: None,
            stacked: false,
            compact: false,
            enabled: true,
            modulation: None,
            modulation_menu: None,
        }
    }

    /// Shorten the painted label while the full name stays in the tooltip and accessible label.
    #[must_use]
    pub fn short_label(mut self, label: &'a str) -> Self {
        self.display_label = Some(label);
        self
    }

    /// The widest the control may be, in pixels; it never exceeds the available width.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = width.clamp(48.0, 320.0);
        self
    }

    /// Draw one dense envelope-bar row: the label at left, a thin amber fill and the value at
    /// right, matching the Signal Deck's A/D/S/R rows. Dragging, reset, focus and modulation
    /// gestures remain available on the row.
    #[must_use]
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    /// Stack the label, track and value for a narrow cell beside another knob.
    #[must_use]
    pub fn stacked(mut self) -> Self {
        self.stacked = true;
        self
    }

    /// Highlight the slider as a modulation destination with the signed route depth.
    #[must_use]
    pub fn modulation(mut self, depth: Option<f64>) -> Self {
        self.modulation = depth;
        self
    }

    /// Attach the per-control modulation menu, badge and drag gesture.
    ///
    /// The gesture rules match the knob: while a compatible source is selected, a vertical drag
    /// adjusts that source's route depth, a plain click connects it, a double click removes it
    /// and the right-click menu offers the same items plus reset.
    #[must_use]
    pub fn modulation_menu(mut self, menu: ModulationMenu<'a>) -> Self {
        self.modulation_menu = Some(menu);
        self
    }

    /// Whether the slider accepts pointer and keyboard input.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Draw the slider and return whether the value changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        if self.enabled {
            self.show_enabled(ui)
        } else {
            ui.add_enabled_ui(false, |ui| self.show_enabled(ui)).inner
        }
    }

    fn show_enabled(self, ui: &mut Ui) -> bool {
        if self.descriptor.kind != ParameterKind::Number {
            return false;
        }
        let min = self.descriptor.min;
        let max = self.descriptor.max;
        let span = max - min;
        if !span.is_finite() || span <= 0.0 {
            return false;
        }
        let palette = theme::palette(ui.ctx());
        let width = if ui.available_width().is_finite() {
            ui.available_width().clamp(24.0, self.width)
        } else {
            self.width
        };
        let height = if self.compact {
            14.0
        } else if self.stacked {
            42.0
        } else {
            30.0
        };
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click_and_drag());
        let start = *self.value;
        let mut value = if start.is_finite() {
            start.clamp(min, max)
        } else {
            self.descriptor.default.clamp(min, max)
        };
        let logarithmic = self.descriptor.scale == ParameterScale::Logarithmic;
        let mut fraction = value_fraction(value, min, max, logarithmic);
        let mut changed = false;
        let track = if self.compact {
            let left = rect.left() + 32.0;
            let right = (rect.right() - 48.0).max(left + 4.0);
            Rect::from_min_max(
                pos2(left, rect.center().y - 2.0),
                pos2(right, rect.center().y + 2.0),
            )
        } else {
            Rect::from_min_max(
                pos2(
                    rect.left() + 2.0,
                    rect.top() + if self.stacked { 18.0 } else { 20.0 },
                ),
                pos2(
                    rect.right() - 2.0,
                    rect.top() + if self.stacked { 24.0 } else { 26.0 },
                ),
            )
        };
        let menu = self.modulation_menu;
        let modulating = menu.is_some_and(|menu| menu.source.is_some() && menu.compatible);
        if modulating && response.dragged() {
            let delta = -f64::from(response.drag_delta().y) / 120.0;
            if delta != 0.0
                && let Some(menu) = menu
                && let Some(source) = menu.source
            {
                queue_modulation_action(
                    ui,
                    ModulationMenuAction::Adjust {
                        target: menu.target,
                        source: source.to_owned(),
                        delta,
                    },
                );
            }
        }
        if !modulating
            && (response.clicked() || response.dragged())
            && let Some(pointer) = response.interact_pointer_pos()
        {
            fraction = f64::from(((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0));
            changed = true;
        }
        if response.has_focus() {
            let step = if ui.input(|input| input.modifiers.shift) {
                0.002
            } else {
                0.01
            };
            let delta = ui.input(|input| {
                f64::from(
                    i32::from(input.key_pressed(egui::Key::ArrowRight))
                        - i32::from(input.key_pressed(egui::Key::ArrowLeft)),
                ) * step
            });
            if delta != 0.0 {
                fraction = (fraction + delta).clamp(0.0, 1.0);
                changed = true;
            }
        }
        if response.double_clicked() {
            if modulating
                && let Some(menu) = menu
                && menu.connected
                && let Some(source) = menu.source
            {
                queue_modulation_action(
                    ui,
                    ModulationMenuAction::Disconnect {
                        target: menu.target,
                        source: source.to_owned(),
                    },
                );
            } else if self.descriptor.default.is_finite() {
                value = self.descriptor.default.clamp(min, max);
                fraction = value_fraction(value, min, max, logarithmic);
                changed = true;
            }
        } else if response.clicked()
            && modulating
            && let Some(menu) = menu
            && !menu.connected
            && let Some(source) = menu.source
        {
            queue_modulation_action(
                ui,
                ModulationMenuAction::Connect {
                    target: menu.target,
                    source: source.to_owned(),
                },
            );
        }
        let reset = control_popup(&response, Some(self.descriptor.default), menu);
        if reset && self.descriptor.default.is_finite() {
            value = self.descriptor.default.clamp(min, max);
            fraction = value_fraction(value, min, max, logarithmic);
            changed = true;
        }
        if changed {
            value = value_from_fraction(fraction, min, max, logarithmic);
        }
        *self.value = value;
        let text = value_text(
            value,
            usize::from(self.descriptor.precision),
            self.descriptor.unit,
        );
        let painter = ui.painter().with_clip_rect(rect);
        if let Some(depth) = self.modulation {
            ModulationHighlight::new(depth).paint_rect(ui, rect.shrink(1.0));
        }
        paint_modulation_badge(ui, rect, menu);
        let label = if self.compact {
            self.display_label.unwrap_or(self.descriptor.name).to_uppercase()
        } else {
            self.display_label.unwrap_or(self.descriptor.name).to_owned()
        };
        if self.compact {
            painter.text(
                pos2(rect.left(), rect.center().y),
                Align2::LEFT_CENTER,
                &label,
                FontId::new(6.5, egui::FontFamily::Proportional),
                palette.text_3,
            );
            painter.text(
                pos2(rect.right() - 2.0, rect.center().y),
                Align2::RIGHT_CENTER,
                &text,
                FontId::new(7.5, egui::FontFamily::Monospace),
                palette.text_2,
            );
        } else if self.stacked {
            painter.text(
                pos2(rect.center().x, rect.top() + 1.0),
                Align2::CENTER_TOP,
                &label,
                FontId::new(8.0, egui::FontFamily::Monospace),
                palette.text_3,
            );
            painter.text(
                pos2(rect.center().x, rect.bottom() - 1.0),
                Align2::CENTER_BOTTOM,
                &text,
                FontId::new(8.0, egui::FontFamily::Monospace),
                palette.text_2,
            );
        } else {
            painter.text(
                pos2(rect.left(), rect.top() + 1.0),
                Align2::LEFT_TOP,
                &label,
                FontId::new(8.5, egui::FontFamily::Monospace),
                palette.text_3,
            );
            painter.text(
                pos2(rect.right(), rect.top() + 1.0),
                Align2::RIGHT_TOP,
                &text,
                FontId::new(8.5, egui::FontFamily::Monospace),
                palette.text_2,
            );
        }
        painter.rect_filled(track, egui::CornerRadius::same(2), palette.border);
        let handle_x = track.left() + track.width() * fraction as f32;
        if fraction > 0.0 {
            painter.rect_filled(
                Rect::from_min_max(track.min, pos2(handle_x, track.max.y)),
                egui::CornerRadius::same(2),
                if self.compact {
                    palette.warn
                } else {
                    palette.accent
                },
            );
        }
        if !self.compact {
            painter.circle_filled(pos2(handle_x, track.center().y), 5.0, palette.text);
            painter.circle_stroke(
                pos2(handle_x, track.center().y),
                5.0,
                Stroke::new(1.0, palette.accent_2),
            );
        }
        if response.clicked() {
            response.request_focus();
        }
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        let note = modulation_suffix(self.modulation);
        let badge_note = modulation_badge_note(menu, self.modulation);
        response.widget_info(|| {
            egui::WidgetInfo::slider(
                true,
                value,
                format!("{}: {text}{note}{badge_note}", self.descriptor.name),
            )
        });
        response.on_hover_text(format!("{}: {text}{note}{badge_note}", self.descriptor.name));
        changed
    }
}

/// A compact signed strip for one modulation route depth.
///
/// Helm uses a miniature slider for each matrix route. The descriptor supplies the range and
/// precision, the label is optional (the page names it `Depth`), and the strip fills from a
/// centre mark so the sign is readable. Dragging, the arrow keys and a double click follow the
/// same conventions as the knob; a non-finite depth reads as the descriptor default (zero for a
/// route), and the value is clamped to the descriptor range. The value is painted with an
/// explicit sign and exposed as an accessible slider.
pub struct ModulationSlider<'a> {
    descriptor: &'a ParameterDescriptor,
    value: &'a mut f64,
    label: Option<&'a str>,
    width: f32,
    enabled: bool,
}

impl<'a> ModulationSlider<'a> {
    /// Bind a route-depth descriptor to the caller's value.
    #[must_use]
    pub fn from_descriptor(descriptor: &'a ParameterDescriptor, value: &'a mut f64) -> Self {
        Self {
            descriptor,
            value,
            label: None,
            width: 132.0,
            enabled: true,
        }
    }

    /// Replace the strip's label while keeping the descriptor's range, precision and name for
    /// the tooltip and accessibility.
    #[must_use]
    pub fn label(mut self, label: &'a str) -> Self {
        self.label = Some(label);
        self
    }

    /// The widest the strip may be, in pixels; it never exceeds the available width.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = width.clamp(48.0, 320.0);
        self
    }

    /// Whether the strip accepts pointer and keyboard input.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Draw the strip and return whether the depth changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        if self.enabled {
            self.show_enabled(ui)
        } else {
            ui.add_enabled_ui(false, |ui| self.show_enabled(ui)).inner
        }
    }

    fn show_enabled(self, ui: &mut Ui) -> bool {
        if self.descriptor.kind != ParameterKind::Number {
            return false;
        }
        let min = self.descriptor.min;
        let max = self.descriptor.max;
        let span = max - min;
        if !span.is_finite() || span <= 0.0 {
            return false;
        }
        let palette = theme::palette(ui.ctx());
        let width = if ui.available_width().is_finite() {
            ui.available_width().clamp(24.0, self.width)
        } else {
            self.width
        };
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::click_and_drag());
        let start = *self.value;
        let mut value = if start.is_finite() {
            start.clamp(min, max)
        } else {
            self.descriptor.default.clamp(min, max)
        };
        let mut changed = false;
        let track = Rect::from_min_max(
            pos2(rect.left() + 2.0, rect.top() + 16.0),
            pos2(rect.right() - 2.0, rect.top() + 22.0),
        );
        if (response.clicked() || response.dragged())
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let fraction = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0);
            value = min + f64::from(fraction) * span;
            changed = true;
        }
        if response.has_focus() {
            let step = span / 100.0;
            let delta = ui.input(|input| {
                f64::from(
                    i32::from(
                        input.key_pressed(egui::Key::ArrowRight) || input.key_pressed(egui::Key::ArrowUp),
                    ) - i32::from(
                        input.key_pressed(egui::Key::ArrowLeft) || input.key_pressed(egui::Key::ArrowDown),
                    ),
                )
            });
            if delta != 0.0 {
                value = (value + delta * step).clamp(min, max);
                changed = true;
            }
            if ui.input(|input| input.key_pressed(egui::Key::Home)) {
                value = min;
                changed = true;
            }
            if ui.input(|input| input.key_pressed(egui::Key::End)) {
                value = max;
                changed = true;
            }
        }
        if response.double_clicked() && self.descriptor.default.is_finite() {
            value = self.descriptor.default.clamp(min, max);
            changed = true;
        }
        *self.value = value;
        let decimals = usize::from(self.descriptor.precision);
        let shown = format!("{value:+.*}", decimals);
        let name = self.label.unwrap_or(self.descriptor.name);
        let painter = ui.painter().with_clip_rect(rect);
        painter.text(
            pos2(rect.left(), rect.top() + 1.0),
            Align2::LEFT_TOP,
            name,
            FontId::new(8.5, egui::FontFamily::Monospace),
            palette.text_3,
        );
        painter.text(
            pos2(rect.right(), rect.top() + 1.0),
            Align2::RIGHT_TOP,
            &shown,
            FontId::new(8.5, egui::FontFamily::Monospace),
            palette.text_2,
        );
        painter.rect_filled(track, egui::CornerRadius::same(3), palette.border);
        let fraction = ((value - min) / span).clamp(0.0, 1.0) as f32;
        let zero_fraction = ((0.0 - min) / span).clamp(0.0, 1.0) as f32;
        let zero_x = track.left() + track.width() * zero_fraction;
        painter.line_segment(
            [
                pos2(zero_x, track.top() - 2.0),
                pos2(zero_x, track.bottom() + 2.0),
            ],
            Stroke::new(1.0, palette.border_2),
        );
        let handle_x = track.left() + track.width() * fraction;
        let colour = if value < 0.0 { palette.warn } else { palette.accent };
        painter.rect_filled(
            Rect::from_min_max(
                pos2(zero_x.min(handle_x), track.top()),
                pos2(zero_x.max(handle_x), track.bottom()),
            ),
            egui::CornerRadius::same(3),
            colour,
        );
        painter.circle_filled(pos2(handle_x, track.center().y), 4.5, palette.text);
        painter.circle_stroke(pos2(handle_x, track.center().y), 4.5, Stroke::new(1.0, colour));
        if response.clicked() {
            response.request_focus();
        }
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        response.widget_info(|| {
            egui::WidgetInfo::slider(true, value, format!("{}: {shown}", self.descriptor.name))
        });
        response.on_hover_text(format!("{}: {shown}", self.descriptor.name));
        changed
    }
}

pub(super) fn modulation_suffix(depth: Option<f64>) -> String {
    depth
        .filter(|depth| depth.is_finite())
        .map_or_else(String::new, |depth| format!(" (modulated {depth:+.2})"))
}

pub(super) fn pan_slider(ui: &mut Ui, description: &ParameterDescriptor, value: &mut f64) -> bool {
    let palette = theme::palette(ui.ctx());
    let mut changed = false;
    if !value.is_finite() {
        *value = description.default;
    }
    let min = description.min;
    let max = description.max;
    let span = max - min;
    if !span.is_finite() || span <= 0.0 {
        return false;
    }
    let width = ui.available_width().max(120.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 52.0), Sense::click_and_drag());
    ui.painter().text(
        pos2(rect.left(), rect.top() + 1.0),
        Align2::LEFT_TOP,
        description.name,
        FontId::proportional(theme::BODY_SMALL),
        palette.text_2,
    );
    let value_text = pan_text(*value);
    let value_galley = ui.painter().layout_no_wrap(
        value_text.clone(),
        FontId::new(theme::CAPTION, egui::FontFamily::Monospace),
        palette.accent,
    );
    let badge_width = value_galley.size().x + 18.0;
    let badge = Rect::from_min_size(
        pos2(rect.right() - badge_width, rect.top() - 1.0),
        Vec2::new(badge_width, 21.0),
    );
    ui.painter()
        .rect_filled(badge, theme::radius_small(), palette.accent_bg);
    ui.painter().galley(
        pos2(
            badge.center().x - value_galley.size().x / 2.0,
            badge.center().y - value_galley.size().y / 2.0,
        ),
        value_galley,
        palette.accent,
    );

    let track_y = rect.top() + 33.0;
    let track = Rect::from_min_max(
        pos2(rect.left() + 2.0, track_y - 3.0),
        pos2(rect.right() - 2.0, track_y + 3.0),
    );
    let fraction = (((*value).clamp(min, max) - min) / span).clamp(0.0, 1.0) as f32;
    let center_x = track.left() + track.width() * 0.5;
    let knob_x = track.left() + track.width() * fraction;
    ui.painter().rect_filled(track, 3.0, palette.border);
    if (knob_x - center_x).abs() > 0.5 {
        let left = center_x.min(knob_x);
        let right = center_x.max(knob_x);
        ui.painter().rect_filled(
            Rect::from_min_max(pos2(left, track.top()), pos2(right, track.bottom())),
            3.0,
            palette.accent,
        );
    }
    ui.painter().line_segment(
        [
            pos2(center_x, track.top() - 4.0),
            pos2(center_x, track.bottom() + 4.0),
        ],
        Stroke::new(1.0, palette.text_3),
    );
    let hot = response.hovered() || response.dragged();
    let radius = if hot { 9.0 } else { 7.5 };
    ui.painter()
        .circle_filled(pos2(knob_x, track_y), radius, Color32::WHITE);
    ui.painter()
        .circle_stroke(pos2(knob_x, track_y), radius, Stroke::new(2.0, palette.accent));
    ui.painter().text(
        pos2(track.left(), rect.bottom() - 1.0),
        Align2::LEFT_BOTTOM,
        "L",
        FontId::proportional(theme::MICRO),
        palette.text_4,
    );
    ui.painter().text(
        pos2(track.right(), rect.bottom() - 1.0),
        Align2::RIGHT_BOTTOM,
        "R",
        FontId::proportional(theme::MICRO),
        palette.text_4,
    );

    let step = 10_f64.powi(-i32::from(description.precision));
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
    if ui.is_enabled() && reset_popup(&response, Some(description.default)) && description.default.is_finite()
    {
        let reset = description.default.clamp(min, max);
        if (reset - *value).abs() > 1e-12 {
            *value = reset;
            changed = true;
        }
    }
    response.widget_info(|| {
        egui::WidgetInfo::slider(true, *value, format!("{}: {}", description.name, value_text))
    });
    if response.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    } else if hot || response.has_focus() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
    }
    changed
}

pub(super) fn pan_text(value: f64) -> String {
    let rounded = value.round() as i64;
    if rounded.abs() < 1 {
        "C".to_owned()
    } else if rounded < 0 {
        format!("L {}", -rounded)
    } else {
        format!("R {rounded}")
    }
}

impl<'a> Knob<'a> {
    /// A knob over `min..=max` with no unit and no default-reset value.
    pub fn new(label: &'a str, value: &'a mut f64, min: f64, max: f64) -> Self {
        Self {
            label,
            value,
            min,
            max,
            unit: "",
            decimals: 0,
            display_value: None,
            logarithmic: false,
            size: 30.0,
            width: None,
            display_label: None,
            default_value: None,
            enabled: true,
            tone: KnobTone::Accent,
            modulation: None,
            modulation_menu: None,
        }
    }

    /// Bind a numeric parameter to its engine descriptor.
    ///
    /// The label, range, unit, decimal places, logarithmic scale and double-click default
    /// all come from the descriptor, so the page cannot drift from the engine's declared
    /// range. Use this for numeric descriptors; choice and switch parameters have their own
    /// controls.
    #[must_use]
    pub fn from_descriptor(descriptor: &'a ParameterDescriptor, value: &'a mut f64) -> Self {
        Self::new(descriptor.name, value, descriptor.min, descriptor.max)
            .unit(descriptor.unit)
            .decimals(usize::from(descriptor.precision))
            .logarithmic(descriptor.scale == ParameterScale::Logarithmic)
            .default_value(descriptor.default)
    }

    /// Replace the display label while keeping the descriptor's range and value text.
    #[must_use]
    pub fn label(mut self, label: &'a str) -> Self {
        self.label = label;
        self
    }

    /// Shorten the painted label while the full name stays in the tooltip and accessible label.
    #[must_use]
    pub fn short_label(mut self, label: &'a str) -> Self {
        self.display_label = Some(label);
        self
    }

    /// The unit appended to the value text, separated by a space.
    #[must_use]
    pub fn unit(mut self, unit: &'a str) -> Self {
        self.unit = unit;
        self
    }

    /// How many decimals the value text shows.
    #[must_use]
    pub fn decimals(mut self, decimals: usize) -> Self {
        self.decimals = decimals;
        self
    }

    /// Show a caller-provided value text, for a knob whose numeric value is an index into a
    /// named list. The range, drag/keyboard behaviour and accessible value still use the real
    /// number.
    #[must_use]
    pub fn display_value(mut self, text: &'a str) -> Self {
        self.display_value = Some(text);
        self
    }

    /// Map the range logarithmically. It is ignored when either bound is not positive.
    #[must_use]
    pub fn logarithmic(mut self, logarithmic: bool) -> Self {
        self.logarithmic = logarithmic;
        self
    }

    /// The diameter of the dial, before the label and value lines.
    #[must_use]
    pub fn size(mut self, size: f32) -> Self {
        self.size = size.clamp(24.0, 96.0);
        self
    }

    /// The preferred slot width, for dense rows where two knobs must share a sub-card.
    ///
    /// Without it the knob reserves at least its dial's 60 px label slot. The width is ignored
    /// when the row has less space, where the normal compact behaviour applies.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width.clamp(24.0, 240.0));
        self
    }

    /// The mockup's compact 25 px dial, for the top bar, LFO rows and step/arp controls.
    #[must_use]
    pub fn small(mut self) -> Self {
        self.size = 25.0;
        self
    }

    /// The colour family of the ring: accent for ordinary controls, amber for amounts.
    #[must_use]
    pub fn tone(mut self, tone: KnobTone) -> Self {
        self.tone = tone;
        self
    }

    /// An amber-ringed knob, the mockup's second knob type for modulation amounts.
    #[must_use]
    pub fn amber(self) -> Self {
        self.tone(KnobTone::Amber)
    }

    /// The value a double click restores.
    #[must_use]
    pub fn default_value(mut self, default: f64) -> Self {
        self.default_value = Some(default);
        self
    }

    /// Whether the knob accepts pointer and keyboard input.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Highlight the knob as a modulation destination with the signed route depth.
    ///
    /// `None` leaves the knob unhighlighted; a non-finite depth is ignored by the highlight.
    /// The value, range and accessible label are unchanged.
    #[must_use]
    pub fn modulation(mut self, depth: Option<f64>) -> Self {
        self.modulation = depth;
        self
    }

    /// Attach the per-control modulation menu, badge and drag gesture.
    ///
    /// While the menu names a compatible selected source, a drag adjusts that source's route
    /// depth instead of the knob's own value, a plain click connects it and a double click
    /// removes it. The right-click menu offers the same connect/disconnect items explicitly.
    #[must_use]
    pub fn modulation_menu(mut self, menu: ModulationMenu<'a>) -> Self {
        self.modulation_menu = Some(menu);
        self
    }

    /// Draw the knob and return whether the caller's value changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        if self.enabled {
            self.show_enabled(ui)
        } else {
            ui.add_enabled_ui(false, |ui| self.show_enabled(ui)).inner
        }
    }

    fn show_enabled(self, ui: &mut Ui) -> bool {
        let palette = theme::palette(ui.ctx());
        // A tight row absorbs the knob's margins before the wrapped layout pushes it to the
        // next line: first the top/side padding and label/value depth shrink, then the dial
        // steps down, never below the 24 px hit target.
        let normal_width = self.width.unwrap_or_else(|| self.size.max(48.0));
        let available = ui.available_width();
        let compact = available.is_finite() && available < normal_width;
        let width = if compact {
            available.clamp(24.0, normal_width)
        } else {
            normal_width
        };
        let top_pad = if compact { 1.0 } else { 2.0 };
        let label_depth = if compact { 20.0 } else { 24.0 };
        let dial_size = if compact {
            self.size.min((width - 4.0).max(24.0))
        } else {
            self.size
        };
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(width, dial_size + label_depth), Sense::click_and_drag());
        let start = *self.value;
        let mut value = if start.is_finite() {
            start.clamp(self.min, self.max)
        } else if self.min.is_finite() {
            self.min
        } else {
            0.0
        };
        let fine = if ui.input(|input| input.modifiers.shift) {
            0.2
        } else {
            1.0
        };
        let menu = self.modulation_menu;
        let modulating = menu.is_some_and(|menu| menu.source.is_some() && menu.compatible);
        let mut fraction = value_fraction(value, self.min, self.max, self.logarithmic);
        let mut changed = false;

        if response.dragged() {
            let delta = -f64::from(response.drag_delta().y) * fine / 160.0;
            if delta != 0.0 {
                if modulating {
                    if let Some(menu) = menu
                        && let Some(source) = menu.source
                    {
                        queue_modulation_action(
                            ui,
                            ModulationMenuAction::Adjust {
                                target: menu.target,
                                source: source.to_owned(),
                                delta,
                            },
                        );
                    }
                } else {
                    fraction = (fraction + delta).clamp(0.0, 1.0);
                    changed = true;
                }
            }
        }
        if response.double_clicked() {
            if modulating
                && let Some(menu) = menu
                && menu.connected
                && let Some(source) = menu.source
            {
                queue_modulation_action(
                    ui,
                    ModulationMenuAction::Disconnect {
                        target: menu.target,
                        source: source.to_owned(),
                    },
                );
            } else if let Some(default) = self.default_value {
                value = if default.is_finite() {
                    default.clamp(self.min, self.max)
                } else {
                    value
                };
                fraction = value_fraction(value, self.min, self.max, self.logarithmic);
                changed = true;
            }
        } else if response.clicked()
            && modulating
            && let Some(menu) = menu
            && !menu.connected
            && let Some(source) = menu.source
        {
            queue_modulation_action(
                ui,
                ModulationMenuAction::Connect {
                    target: menu.target,
                    source: source.to_owned(),
                },
            );
        }
        if response.has_focus() {
            let step = if fine < 1.0 { 0.002 } else { 0.01 };
            let up = ui.input(|input| {
                input.key_pressed(egui::Key::ArrowUp) || input.key_pressed(egui::Key::ArrowRight)
            });
            let down = ui.input(|input| {
                input.key_pressed(egui::Key::ArrowDown) || input.key_pressed(egui::Key::ArrowLeft)
            });
            if up {
                fraction = (fraction + step).clamp(0.0, 1.0);
                changed = true;
            }
            if down {
                fraction = (fraction - step).clamp(0.0, 1.0);
                changed = true;
            }
        }
        if changed {
            value = value_from_fraction(fraction, self.min, self.max, self.logarithmic);
        }
        *self.value = value;
        let text = self
            .display_value
            .map_or_else(|| value_text(value, self.decimals, self.unit), str::to_owned);
        let center = pos2(rect.center().x, rect.top() + top_pad + dial_size * 0.5);
        let radius = dial_size * 0.5;
        let painter = ui.painter().with_clip_rect(rect);
        if let Some(depth) = self.modulation {
            ModulationHighlight::new(depth).paint_ellipse(ui, center, radius + 4.0);
        }
        paint_modulation_badge(ui, rect, menu);
        let ring_colour = match self.tone {
            KnobTone::Accent => palette.accent,
            KnobTone::Amber => palette.warn,
        };
        let inset = if dial_size <= 27.0 { 3.0 } else { 4.0 };
        let start_angle = 135.0_f64.to_radians();
        let sweep = 270.0_f64.to_radians();
        let ring_radius = radius - inset * 0.5;
        draw_arc(
            &painter,
            center,
            ring_radius,
            start_angle,
            start_angle + sweep,
            Stroke::new(inset, palette.border_2),
        );
        draw_arc(
            &painter,
            center,
            ring_radius,
            start_angle,
            start_angle + sweep * fraction,
            Stroke::new(inset, ring_colour),
        );
        let dial_radius = (radius - inset).max(1.0);
        draw_radial_dial(
            &painter,
            center,
            dial_radius,
            palette.surface_3,
            palette.surface_2,
        );
        painter.circle_stroke(center, dial_radius, Stroke::new(1.0, palette.border_2));
        let angle = start_angle + sweep * fraction;
        // The mockup marks the direction with a small dot near the centre and a fixed centre
        // pin; there is no radial line. Keeping the same geometry preserves the 24 px hit target
        // and the existing drag/keyboard semantics.
        painter.circle_filled(center, 2.5, palette.border_2);
        let marker = pos2(
            center.x + dial_size * 0.38 * angle.cos() as f32,
            center.y + dial_size * 0.38 * angle.sin() as f32,
        );
        painter.circle_filled(marker, 2.0, ring_colour);

        let (label_font, value_font) = if compact {
            (
                FontId::new(6.5, egui::FontFamily::Proportional),
                FontId::new(7.5, egui::FontFamily::Monospace),
            )
        } else {
            (
                FontId::new(7.0, egui::FontFamily::Proportional),
                FontId::new(8.0, egui::FontFamily::Monospace),
            )
        };
        let label_gap = if compact { 1.0 } else { 2.0 };
        let value_gap = 1.0;
        let label = self.display_label.unwrap_or(self.label).to_uppercase();
        ui.painter().text(
            pos2(rect.center().x, rect.top() + top_pad + dial_size + label_gap),
            Align2::CENTER_TOP,
            &label,
            label_font,
            palette.text_3,
        );
        ui.painter().text(
            pos2(rect.center().x, rect.bottom() - value_gap),
            Align2::CENTER_BOTTOM,
            &text,
            value_font,
            palette.text,
        );
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }
        if response.clicked() {
            response.request_focus();
        }
        let reset = control_popup(&response, self.default_value, menu);
        if reset && let Some(default) = self.default_value {
            *self.value = default.clamp(self.min, self.max);
            changed = true;
        }
        let modulation_note = self
            .modulation
            .filter(|depth| depth.is_finite())
            .map_or_else(String::new, |depth| format!(" (modulated {depth:+.2})"));
        let badge_note = modulation_badge_note(menu, self.modulation);
        response.widget_info(|| {
            egui::WidgetInfo::slider(
                true,
                value,
                format!("{}: {text}{modulation_note}{badge_note}", self.label),
            )
        });
        response.on_hover_text(format!("{}: {text}{modulation_note}{badge_note}", self.label));
        changed
    }
}
