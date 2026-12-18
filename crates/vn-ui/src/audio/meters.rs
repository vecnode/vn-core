//! Level and voice meters: the vertical parameter bar, the per-voice peak meter and their
//! shared drawing conventions.

use crate::theme::{self};
use egui::{Align2, CursorIcon, FontId, Rect, Response, Sense, Ui, Vec2, pos2};
use vn_audio::{ParameterDescriptor, ParameterKind};

use super::modulation::*;
use super::support::*;

/// A vertical level bar bound to a parameter descriptor.
///
/// This is the Helm-style `LinearBarVertical` control used by the mixer: a narrow filled track
/// whose height is the value, with a short label below. The caller owns the value; dragging
/// anywhere on the track sets it from the pointer height. A non-finite value reads as the
/// declared default when the bar is drawn, and out-of-range values are clamped on interaction.
pub struct LevelBar<'a> {
    descriptor: &'a ParameterDescriptor,
    value: &'a mut f64,
    label: Option<&'a str>,
    width: f32,
    height: f32,
    enabled: bool,
    modulation: Option<f64>,
    modulation_menu: Option<ModulationMenu<'a>>,
}

impl<'a> LevelBar<'a> {
    /// Bind a numeric descriptor to the caller's value.
    #[must_use]
    pub fn from_descriptor(descriptor: &'a ParameterDescriptor, value: &'a mut f64) -> Self {
        Self {
            descriptor,
            value,
            label: None,
            width: 30.0,
            height: 57.0,
            enabled: true,
            modulation: None,
            modulation_menu: None,
        }
    }

    /// Replace the short label under the bar while keeping the descriptor's name for tooltips
    /// and accessibility.
    #[must_use]
    pub fn label(mut self, label: &'a str) -> Self {
        self.label = Some(label);
        self
    }

    /// The width of the bar cell, including its label margin.
    ///
    /// The mixer shrinks its bars toward the 24 px hit target before it wraps, so the four
    /// bars keep the mockup's single row at the reference width and still fit a narrow card.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = width.clamp(24.0, 64.0);
        self
    }

    /// The height of the filled track.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.clamp(24.0, 240.0);
        self
    }

    /// Whether the bar accepts pointer and keyboard input.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Highlight the bar as a modulation destination with the signed route depth.
    #[must_use]
    pub fn modulation(mut self, depth: Option<f64>) -> Self {
        self.modulation = depth;
        self
    }

    /// Attach the per-control modulation menu, badge and drag gesture.
    ///
    /// The gesture rules are the knob's: while a compatible source is selected, a vertical drag
    /// adjusts that source's route depth, a plain click connects it and a double click removes
    /// it. The right-click menu offers connect, disconnect and default-reset items.
    #[must_use]
    pub fn modulation_menu(mut self, menu: ModulationMenu<'a>) -> Self {
        self.modulation_menu = Some(menu);
        self
    }

    /// Draw the bar and return whether the value changed.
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
        let palette = theme::palette(ui.ctx());
        let min = self.descriptor.min;
        let max = self.descriptor.max;
        let span = max - min;
        if !span.is_finite() || span <= 0.0 {
            return false;
        }
        let width = self.width;
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(width, self.height + 14.0), Sense::click_and_drag());
        let cursor = if response.dragged() {
            CursorIcon::Grabbing
        } else {
            CursorIcon::ResizeVertical
        };
        let response = response.on_hover_cursor(cursor);
        let before = *self.value;
        let mut value = if self.value.is_finite() {
            self.value.clamp(min, max)
        } else {
            self.descriptor.default.clamp(min, max)
        };
        let track = Rect::from_min_size(
            pos2(rect.center().x - 4.5, rect.top() + 1.0),
            Vec2::new(9.0, self.height),
        );
        let pointer = response.interact_pointer_pos();
        let menu = self.modulation_menu;
        let modulating = menu.is_some_and(|menu| menu.source.is_some() && menu.compatible);
        if response.dragged() && modulating {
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
            && let Some(pointer) = pointer
        {
            let fraction = ((track.bottom() - pointer.y) / track.height()).clamp(0.0, 1.0);
            let step = 10_f64.powi(-i32::from(self.descriptor.precision));
            let raw = min + f64::from(fraction) * span;
            value = ((raw / step).round() * step).clamp(min, max);
        }
        if response.has_focus() {
            let step = span / 100.0;
            let delta = ui.input(|input| {
                f64::from(
                    i32::from(
                        input.key_pressed(egui::Key::ArrowUp) || input.key_pressed(egui::Key::ArrowRight),
                    ) - i32::from(
                        input.key_pressed(egui::Key::ArrowDown) || input.key_pressed(egui::Key::ArrowLeft),
                    ),
                )
            });
            if delta != 0.0 {
                value = (value + delta * step).clamp(min, max);
            }
            if ui.input(|input| input.key_pressed(egui::Key::Home)) {
                value = min;
            }
            if ui.input(|input| input.key_pressed(egui::Key::End)) {
                value = max;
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
        }
        let changed = (value - before).abs() > 1e-12;
        if changed {
            *self.value = value;
        }
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(track, egui::CornerRadius::same(3), palette.border);
        if let Some(depth) = self.modulation {
            ModulationHighlight::new(depth).paint_rect(ui, rect.shrink(1.0));
        }
        paint_modulation_badge(ui, rect, menu);
        let fraction = (((value - min) / span).clamp(0.0, 1.0)) as f32;
        if fraction > 0.0 {
            let fill = Rect::from_min_size(
                pos2(track.left(), track.bottom() - track.height() * fraction),
                Vec2::new(track.width(), track.height() * fraction),
            );
            draw_step_bar(&painter, fill, false, &palette);
        }
        painter.text(
            pos2(rect.center().x, rect.bottom() - 1.0),
            Align2::CENTER_BOTTOM,
            self.label.unwrap_or(self.descriptor.name),
            FontId::new(7.5, egui::FontFamily::Monospace),
            palette.text_4,
        );
        let shown = value_text(
            value,
            usize::from(self.descriptor.precision),
            self.descriptor.unit,
        );
        let badge_note = modulation_badge_note(menu, self.modulation);
        response.widget_info(|| {
            egui::WidgetInfo::slider(
                true,
                value,
                format!("{}: {shown}{badge_note}", self.descriptor.name),
            )
        });
        if response.clicked() {
            response.request_focus();
        }
        let _ = response.on_hover_text(format!("{}: {shown}{badge_note}", self.descriptor.name));
        changed
    }
}

/// A compact voice/peak meter: one tick per voice and a peak-level bar.
pub struct VoiceMeter {
    voices: usize,
    capacity: usize,
    peak_db: f64,
}

impl VoiceMeter {
    /// A meter for `voices` of `capacity`, with the latest `peak_db`.
    #[must_use]
    pub fn new(voices: usize, capacity: usize, peak_db: f64) -> Self {
        Self {
            voices,
            capacity: capacity.max(1),
            peak_db,
        }
    }

    /// Draw the meter.
    pub fn show(self, ui: &mut Ui) -> Response {
        let palette = theme::palette(ui.ctx());
        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::hover());
        let painter = ui.painter().with_clip_rect(rect);
        let text_font = FontId::new(theme::CAPTION, egui::FontFamily::Monospace);
        painter.text(
            pos2(rect.left(), rect.top()),
            Align2::LEFT_TOP,
            format!("{} / {} voices", self.voices.min(self.capacity), self.capacity),
            text_font.clone(),
            palette.text_3,
        );
        painter.text(
            pos2(rect.right(), rect.top()),
            Align2::RIGHT_TOP,
            format!("{:.1} dBFS", self.peak_db),
            text_font,
            palette.text_2,
        );
        let ticks = self.capacity.min(32);
        let gap = 2.0;
        let tick_width = ((rect.width() - gap * (ticks as f32 - 1.0)) / ticks as f32).max(1.0);
        let tick_rect =
            Rect::from_min_size(pos2(rect.left(), rect.top() + 18.0), Vec2::new(rect.width(), 6.0));
        for index in 0..ticks {
            let x = tick_rect.left() + (tick_width + gap) * index as f32;
            let bar = Rect::from_min_size(pos2(x, tick_rect.top()), Vec2::new(tick_width, 6.0));
            let on = index < self.voices;
            painter.rect_filled(
                bar,
                egui::CornerRadius::same(1),
                if on { palette.accent } else { palette.border },
            );
        }
        let peak = if self.peak_db.is_finite() {
            ((self.peak_db + 60.0) / 60.0).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let track = Rect::from_min_size(pos2(rect.left(), rect.top() + 30.0), Vec2::new(rect.width(), 5.0));
        painter.rect_filled(track, egui::CornerRadius::same(2), palette.border);
        let filled = Rect::from_min_size(track.min, Vec2::new(track.width() * peak, track.height()));
        painter.rect_filled(filled, egui::CornerRadius::same(2), palette.accent);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Meter,
                true,
                format!(
                    "{} of {} voices, {:.1} dBFS peak",
                    self.voices.min(self.capacity),
                    self.capacity,
                    self.peak_db
                ),
            )
        });
        response
    }
}
