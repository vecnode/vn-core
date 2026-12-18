//! The formant views: the vowel XY pad, the four-band response plot and the per-band tuner.

use crate::theme::{self};
use egui::{Align2, CursorIcon, FontId, Rect, Response, RichText, Sense, Stroke, Ui, Vec2, pos2};
use vn_audio::{
    FORMANT_BAND_COUNT, FORMANT_BAND_LEVEL, FORMANT_BAND_RESONANCE, FORMANT_BAND_TUNE, FORMANT_PARAMETERS,
    FormantTuning, formant_bands, formant_response_db,
};

use super::modulation::*;
use super::support::*;
use super::views::{DEFAULT_VIEW_HEIGHT, PLOT_POINTS};
use super::*;

/// A two-axis vowel pad for the Formant X/Y pair.
///
/// The caller owns both values. Dragging sets them from the pointer position with the vertical
/// axis inverted so the top of the square is `y = 1` (the Helm vowel plane); the arrow keys move
/// the focused pad and Shift makes the step finer. Non-finite inputs start from the centre and
/// every written value is clamped to `0..=1`.
pub struct XyPad<'a> {
    label: &'a str,
    x: &'a mut f64,
    y: &'a mut f64,
    size: f32,
    enabled: bool,
    modulation: (Option<f64>, Option<f64>),
    modulation_menus: (Option<ModulationMenu<'a>>, Option<ModulationMenu<'a>>),
}

impl<'a> XyPad<'a> {
    /// A pad over the two caller-owned axes.
    pub fn new(label: &'a str, x: &'a mut f64, y: &'a mut f64) -> Self {
        Self {
            label,
            x,
            y,
            size: 112.0,
            enabled: true,
            modulation: (None, None),
            modulation_menus: (None, None),
        }
    }

    /// The square's side length in pixels.
    #[must_use]
    pub fn size(mut self, size: f32) -> Self {
        self.size = size.clamp(64.0, 240.0);
        self
    }

    /// Whether the pad accepts pointer and keyboard input.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Highlight the pad's X and Y axes as modulation destinations.
    #[must_use]
    pub fn modulation(mut self, x: Option<f64>, y: Option<f64>) -> Self {
        self.modulation = (x, y);
        self
    }

    /// Attach the per-axis modulation menus and badge.
    ///
    /// The right-click menu offers each axis's connect, disconnect and remove-all items, and a
    /// badge appears when either axis has a route. The pad's own drag still edits its X and Y
    /// values; the menu queues [`ModulationMenuAction`]s for the page to apply.
    #[must_use]
    pub fn modulation_menus(mut self, x: Option<ModulationMenu<'a>>, y: Option<ModulationMenu<'a>>) -> Self {
        self.modulation_menus = (x, y);
        self
    }

    /// Draw the pad and return whether either axis changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        if self.enabled {
            self.show_enabled(ui)
        } else {
            ui.add_enabled_ui(false, |ui| self.show_enabled(ui)).inner
        }
    }

    fn show_enabled(self, ui: &mut Ui) -> bool {
        let palette = theme::palette(ui.ctx());
        let available = ui.available_width();
        let side = if available.is_finite() {
            self.size.min(available.max(24.0))
        } else {
            self.size
        };
        let (outer, response) = ui.allocate_exact_size(Vec2::new(side, side + 30.0), Sense::click_and_drag());
        let cursor = if response.dragged() {
            CursorIcon::Grabbing
        } else {
            CursorIcon::Crosshair
        };
        let response = response.on_hover_cursor(cursor);
        let plot = Rect::from_min_size(outer.min, Vec2::new(side, side));
        let mut x = if self.x.is_finite() {
            self.x.clamp(0.0, 1.0)
        } else {
            0.5
        };
        let mut y = if self.y.is_finite() {
            self.y.clamp(0.0, 1.0)
        } else {
            0.5
        };
        let start_x = x;
        let start_y = y;
        if (response.dragged() || response.clicked())
            && let Some(pointer) = response.interact_pointer_pos()
        {
            x = f64::from(((pointer.x - plot.left()) / plot.width()).clamp(0.0, 1.0));
            y = f64::from((1.0 - (pointer.y - plot.top()) / plot.height()).clamp(0.0, 1.0));
        }
        if response.has_focus() {
            let step = if ui.input(|input| input.modifiers.shift) {
                0.002
            } else {
                0.01
            };
            let moved = ui.input(|input| {
                (
                    i32::from(input.key_pressed(egui::Key::ArrowRight))
                        - i32::from(input.key_pressed(egui::Key::ArrowLeft)),
                    i32::from(input.key_pressed(egui::Key::ArrowUp))
                        - i32::from(input.key_pressed(egui::Key::ArrowDown)),
                )
            });
            x = (x + f64::from(moved.0) * step).clamp(0.0, 1.0);
            y = (y + f64::from(moved.1) * step).clamp(0.0, 1.0);
        }
        if response.clicked() {
            response.request_focus();
        }
        let reset = xy_control_popup(
            &response,
            self.modulation_menus.0,
            self.modulation_menus.1,
            Some(0.5),
        );
        if reset {
            x = 0.5;
            y = 0.5;
        }
        let changed = (x - start_x).abs() > 1e-12 || (y - start_y).abs() > 1e-12;
        *self.x = x;
        *self.y = y;

        let painter = ui.painter().with_clip_rect(outer);
        painter.rect_filled(plot, theme::radius_small(), palette.surface_2);
        for depth in [self.modulation.0, self.modulation.1].into_iter().flatten() {
            ModulationHighlight::new(depth).paint_rect(ui, plot);
        }
        if let Some(menu) = [self.modulation_menus.0, self.modulation_menus.1]
            .into_iter()
            .flatten()
            .find(|menu| menu.routes > 0)
        {
            paint_modulation_badge(ui, outer, Some(menu));
        }
        painter.rect_stroke(
            plot,
            theme::radius_small(),
            Stroke::new(1.0, palette.border_2),
            egui::StrokeKind::Inside,
        );
        draw_grid(&painter, plot, palette.border, palette.border);
        draw_center_line(&painter, plot, palette.border_2);
        let point = pos2(
            plot.left() + plot.width() * x as f32,
            plot.bottom() - plot.height() * y as f32,
        );
        painter.line_segment(
            [pos2(point.x, plot.top()), pos2(point.x, plot.bottom())],
            Stroke::new(1.0, palette.accent.gamma_multiply(0.5)),
        );
        painter.line_segment(
            [pos2(plot.left(), point.y), pos2(plot.right(), point.y)],
            Stroke::new(1.0, palette.accent.gamma_multiply(0.5)),
        );
        painter.circle_filled(point, 5.0, palette.accent);
        painter.circle_stroke(point, 5.0, Stroke::new(1.0, palette.accent_2));
        let value_font = FontId::new(9.5, egui::FontFamily::Monospace);
        ui.painter().text(
            pos2(outer.right() - 2.0, outer.bottom() - 2.0),
            Align2::RIGHT_BOTTOM,
            format!("{x:.2}, {y:.2}"),
            value_font,
            palette.text_2,
        );
        ui.painter().text(
            pos2(outer.left() + 2.0, outer.bottom() - 2.0),
            Align2::LEFT_BOTTOM,
            self.label,
            FontId::proportional(9.5),
            palette.text_3,
        );
        response
            .widget_info(|| egui::WidgetInfo::slider(true, x, format!("{}: x {x:.2}, y {y:.2}", self.label)));
        response.on_hover_text(format!("{}: {x:.2}, {y:.2}", self.label));
        changed
    }
}

/// A four-band formant response drawn from the same equations the node renders.
///
/// The plot shows the complex parallel-band magnitude from 20 Hz to the sample rate's usable
/// top and marks each effective band centre after the X/Y morph and the per-band tuner.
pub struct FormantResponseView {
    x: f64,
    y: f64,
    tuning: FormantTuning,
    sample_rate: f64,
    height: f32,
}

impl FormantResponseView {
    /// A response view for an X/Y position and a per-band tuner.
    pub fn new(x: f64, y: f64, tuning: FormantTuning, sample_rate: f64) -> Self {
        Self {
            x,
            y,
            tuning,
            sample_rate,
            height: DEFAULT_VIEW_HEIGHT,
        }
    }

    /// The height of the plot.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.clamp(32.0, 320.0);
        self
    }

    /// Draw the response curve and four band markers.
    pub fn show(self, ui: &mut Ui) -> Response {
        let palette = theme::palette(ui.ctx());
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), self.height), Sense::hover());
        let painter = ui.painter().with_clip_rect(rect);
        draw_graph_panel(&painter, rect, &palette);
        let sample_rate = if self.sample_rate.is_finite() && self.sample_rate > 0.0 {
            self.sample_rate
        } else {
            48_000.0
        };
        let upper = (sample_rate * 0.45).clamp(100.0, 20_000.0);
        let lower = 20.0_f64.min(upper * 0.99);
        let log_span = (upper / lower).ln();
        let points: Vec<f64> = (0..PLOT_POINTS)
            .map(|index| {
                let t = index as f64 / (PLOT_POINTS - 1) as f64;
                let frequency = lower * (upper / lower).powf(t);
                let db = formant_response_db(self.x, self.y, &self.tuning, frequency, sample_rate);
                if db.is_finite() { db } else { -48.0 }
            })
            .collect();
        draw_response_points(&painter, rect, &points, palette.warn);
        let bands = formant_bands(self.x, self.y, &self.tuning);
        for band in bands {
            if !band.frequency_hz.is_finite() || log_span <= 0.0 {
                continue;
            }
            let clamped = band.frequency_hz.clamp(lower, upper);
            let x = rect.left() + rect.width() * ((clamped.ln() - lower.ln()) / log_span) as f32;
            painter.line_segment(
                [pos2(x, rect.top()), pos2(x, rect.bottom())],
                Stroke::new(1.0, palette.warn.gamma_multiply(0.55)),
            );
        }
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Formant response preview"));
        response
    }
}

/// The four-band formant tuner board.
///
/// Helm pairs the formant X/Y morph pad with a dedicated tuner board: one column per band with
/// tune, resonance and level. This widget is that board; the caller keeps [`XyPad`] and
/// [`FormantResponseView`] beside it. Every control stays descriptor-bound to the engine's
/// formant declarations. At the reference width the board is four columns; a narrow card uses
/// two before stacking to one. A slice shorter than [`FORMANT_BAND_COUNT`] draws only its bands,
/// and a non-finite value keeps each knob's own clamp policy.
pub struct FormantTuner<'a> {
    tune: &'a mut [f64],
    resonance: &'a mut [f64],
    level: &'a mut [f64],
}

impl<'a> FormantTuner<'a> {
    /// A tuner over the caller's four per-band control arrays.
    pub fn new(tune: &'a mut [f64], resonance: &'a mut [f64], level: &'a mut [f64]) -> Self {
        Self {
            tune,
            resonance,
            level,
        }
    }

    /// Draw the board and return whether any per-band value changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        let count = self
            .tune
            .len()
            .min(self.resonance.len())
            .min(self.level.len())
            .min(FORMANT_BAND_COUNT);
        if count == 0 {
            return false;
        }
        let palette = theme::palette(ui.ctx());
        let width = ui.available_width();
        let columns = if width >= 4.0 * 114.0 {
            4
        } else if width >= 2.0 * 114.0 {
            2
        } else {
            1
        };
        let Self {
            tune,
            resonance,
            level,
        } = self;
        let mut changed = false;
        ui.columns(columns, |column_uis| {
            for band in 0..count {
                let ui = &mut column_uis[band % columns];
                egui::Frame::new()
                    .fill(palette.surface_2)
                    .stroke(Stroke::new(1.0, palette.border))
                    .corner_radius(egui::CornerRadius::same(4))
                    .inner_margin(egui::Margin::symmetric(3, 3))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new(format!("BAND {}", band + 1))
                                .font(FontId::new(8.0, egui::FontFamily::Monospace))
                                .color(palette.text_4),
                        );
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            for (ids, value) in [
                                (FORMANT_BAND_TUNE, &mut *tune),
                                (FORMANT_BAND_RESONANCE, &mut *resonance),
                                (FORMANT_BAND_LEVEL, &mut *level),
                            ] {
                                if let Some(parameter) = FORMANT_PARAMETERS
                                    .iter()
                                    .find(|parameter| parameter.id == ids[band])
                                {
                                    let short = if ids == FORMANT_BAND_TUNE {
                                        "Tune"
                                    } else if ids == FORMANT_BAND_RESONANCE {
                                        "Res"
                                    } else {
                                        "Lvl"
                                    };
                                    changed |= Knob::from_descriptor(parameter, &mut value[band])
                                        .short_label(short)
                                        .small()
                                        .width(34.0)
                                        .show(ui);
                                }
                            }
                        });
                    });
            }
        });
        changed
    }
}
