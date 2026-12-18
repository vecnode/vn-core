//! Modulation-side widgets: destination highlights, the modulation menu and its popup actions,
//! modulation source buttons, the modulation meters and the routing overlay.

use crate::theme::{self};
use egui::{Align2, Color32, CursorIcon, FontId, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2, pos2};
use vn_audio::ModulationTarget;

use super::support::*;

/// The translucent highlight a modulation destination paints behind its control.
///
/// Helm paints a highlight over every control a selected source reaches. This primitive is the
/// vn-core equivalent: the caller passes the signed depth of the route that reaches the control
/// and the control paints the highlight before its own content. The depth is clamped to
/// `-1..=1` for the fill strength; a non-finite depth paints nothing. Positive routes use the
/// accent colour, negative routes the warning colour. It paints only: it never changes a value,
/// reads an engine or allocates an event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModulationHighlight {
    depth: f64,
}

impl ModulationHighlight {
    /// A highlight for a route that reaches the control with `depth`.
    #[must_use]
    pub fn new(depth: f64) -> Self {
        Self { depth }
    }

    /// Whether this highlight paints anything.
    #[must_use]
    pub fn is_visible(self) -> bool {
        self.depth.is_finite()
    }

    /// Paint the highlight over a rectangular control.
    pub fn paint_rect(self, ui: &Ui, rect: Rect) {
        if !self.is_visible() {
            return;
        }
        let palette = theme::palette(ui.ctx());
        let (fill, stroke) = highlight_colours(self.depth, &palette);
        let painter = ui.painter();
        painter.rect_filled(rect, egui::CornerRadius::same(4), fill);
        painter.rect_stroke(
            rect,
            egui::CornerRadius::same(4),
            Stroke::new(1.0, stroke),
            egui::StrokeKind::Inside,
        );
    }

    /// Paint the highlight behind a circular control such as a knob.
    pub fn paint_ellipse(self, ui: &Ui, center: Pos2, radius: f32) {
        if !self.is_visible() || radius <= 0.0 {
            return;
        }
        let palette = theme::palette(ui.ctx());
        let (fill, stroke) = highlight_colours(self.depth, &palette);
        ui.painter().circle_filled(center, radius, fill);
        ui.painter()
            .circle_stroke(center, radius, Stroke::new(1.0, stroke));
    }
}

pub(super) fn highlight_colours(depth: f64, palette: &theme::Palette) -> (Color32, Color32) {
    let depth = depth.clamp(-1.0, 1.0);
    let strength = depth.abs() as f32;
    let colour = if depth < 0.0 { palette.warn } else { palette.accent };
    let fill_alpha = (34.0 + 54.0 * strength).round() as u8;
    let stroke_alpha = (90.0 + 90.0 * strength).round() as u8;
    (
        Color32::from_rgba_unmultiplied(colour.r(), colour.g(), colour.b(), fill_alpha),
        Color32::from_rgba_unmultiplied(colour.r(), colour.g(), colour.b(), stroke_alpha),
    )
}

/// One action a control's modulation menu reported.
///
/// The kit never owns the route list. A menu item or a modulation drag queues one of these and
/// the page applies it to its routes after drawing, so the widget stays a pure view over the
/// caller's values and never prepares a graph or touches the engine.
#[derive(Debug, Clone, PartialEq)]
pub enum ModulationMenuAction {
    /// Connect the named source to the target.
    Connect {
        /// The destination control's engine target.
        target: ModulationTarget,
        /// The selected source's display label.
        source: String,
    },
    /// Remove the named source's route to the target.
    Disconnect {
        /// The destination control's engine target.
        target: ModulationTarget,
        /// The selected source's display label.
        source: String,
    },
    /// Remove every route that reaches the target.
    DisconnectAll {
        /// The destination control's engine target.
        target: ModulationTarget,
    },
    /// Add `delta` to the named source's route depth, creating the route when absent.
    Adjust {
        /// The destination control's engine target.
        target: ModulationTarget,
        /// The selected source's display label.
        source: String,
        /// The signed depth change in route units.
        delta: f64,
    },
    /// Arm MIDI learn for this control; the next controller change is assigned to it.
    LearnMidi {
        /// The control that waits for the next MIDI controller.
        target: ModulationTarget,
    },
}

/// The per-control modulation menu and badge for one modulatable control.
///
/// The caller supplies the selected source, whether it already reaches the control, how many
/// routes reach it and whether the pair may be connected. The widget paints a small badge when
/// any route reaches the control, offers connect/disconnect items in the right-click menu and
/// turns a drag into a depth adjustment while a compatible source is selected. It queues a
/// [`ModulationMenuAction`] instead of editing routes itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModulationMenu<'a> {
    pub(super) target: ModulationTarget,
    pub(super) source: Option<&'a str>,
    pub(super) connected: bool,
    pub(super) routes: usize,
    pub(super) compatible: bool,
}

impl<'a> ModulationMenu<'a> {
    /// Describe the menu for `target` with the currently selected source.
    ///
    /// `connected` is whether the selected source already reaches the target, `routes` is the
    /// number of routes from every source, and `compatible` says whether a new route from the
    /// selected source to this target would be accepted by the page.
    #[must_use]
    pub fn new(
        target: ModulationTarget,
        source: Option<&'a str>,
        connected: bool,
        routes: usize,
        compatible: bool,
    ) -> Self {
        Self {
            target,
            source,
            connected,
            routes,
            compatible,
        }
    }
}

pub(super) fn modulation_actions_id() -> egui::Id {
    egui::Id::unique("vn-ui-audio-modulation-actions")
}

pub(super) fn queue_modulation_action(ui: &Ui, action: ModulationMenuAction) {
    ui.ctx().data_mut(|data| {
        data.get_temp_mut_or_default::<Vec<ModulationMenuAction>>(modulation_actions_id())
            .push(action);
    });
}

/// Take the modulation actions the controls queued since the last call.
///
/// The page calls this once after drawing its controls and applies each action to its route
/// list. Widgets never allocate a route, prepare a graph or touch the engine.
#[must_use]
pub fn take_modulation_menu_actions(ctx: &egui::Context) -> Vec<ModulationMenuAction> {
    ctx.data_mut(|data| {
        data.remove_temp::<Vec<ModulationMenuAction>>(modulation_actions_id())
            .unwrap_or_default()
    })
}

pub(super) fn paint_modulation_badge(ui: &Ui, rect: Rect, menu: Option<ModulationMenu<'_>>) {
    let Some(menu) = menu else {
        return;
    };
    if menu.routes == 0 {
        return;
    }
    let palette = theme::palette(ui.ctx());
    let center = pos2(rect.right() - 5.0, rect.top() + 5.0);
    let fill = if menu.connected {
        palette.accent
    } else {
        palette.text_4
    };
    ui.painter().circle_filled(center, 3.0, fill);
    ui.painter()
        .circle_stroke(center, 3.0, Stroke::new(1.0, palette.surface));
}

pub(super) fn modulation_badge_note(menu: Option<ModulationMenu<'_>>, selected_depth: Option<f64>) -> String {
    let Some(menu) = menu else {
        return String::new();
    };
    if menu.routes == 0 || selected_depth.is_some() {
        return String::new();
    }
    format!(
        " ({} modulation {})",
        menu.routes,
        if menu.routes == 1 { "route" } else { "routes" }
    )
}

pub(super) fn modulation_menu_items(ui: &mut Ui, menu: ModulationMenu<'_>) {
    let target = menu.target.label();
    if let Some(source) = menu.source {
        if menu.connected {
            if ui.button(format!("Disconnect {source} from {target}")).clicked() {
                queue_modulation_action(
                    ui,
                    ModulationMenuAction::Disconnect {
                        target: menu.target,
                        source: source.to_owned(),
                    },
                );
                ui.close();
            }
        } else if menu.compatible {
            if ui.button(format!("Connect {source} to {target}")).clicked() {
                queue_modulation_action(
                    ui,
                    ModulationMenuAction::Connect {
                        target: menu.target,
                        source: source.to_owned(),
                    },
                );
                ui.close();
            }
        } else {
            ui.label(format!("{source} cannot modulate {target}."));
        }
    } else {
        ui.label("Select a modulation source first.");
    }
    if menu.routes > 0
        && ui
            .button(format!("Remove all modulation from {target}"))
            .clicked()
    {
        queue_modulation_action(ui, ModulationMenuAction::DisconnectAll { target: menu.target });
        ui.close();
    }
    ui.separator();
    if ui.button(format!("Learn MIDI Assignment for {target}")).clicked() {
        queue_modulation_action(ui, ModulationMenuAction::LearnMidi { target: menu.target });
        ui.close();
    }
}

/// A mockup-style modulation source button with its live level line.
///
/// The button is a compact grid cell: an uppercase main label, an optional small detail
/// (for example `MOD` over `WHEEL`) and a two-pixel level line whose width follows the latest
/// readback. The caller owns selection and the level; the widget never reads the engine.
pub struct ModSourceButton<'a> {
    label: &'a str,
    detail: &'a str,
    level: f64,
    selected: bool,
}

impl<'a> ModSourceButton<'a> {
    /// A source button with a main label, a secondary label and a `0..=1` level.
    #[must_use]
    pub fn new(label: &'a str, detail: &'a str, level: f64) -> Self {
        Self {
            label,
            detail,
            level,
            selected: false,
        }
    }

    /// Whether this source is the matrix highlight.
    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Draw the button and return its response.
    pub fn show(self, ui: &mut Ui) -> Response {
        let palette = theme::palette(ui.ctx());
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width().max(48.0), 28.0), Sense::click());
        let painter = ui.painter().with_clip_rect(rect);
        let fill = if self.selected {
            palette.accent_bg
        } else {
            palette.surface_3
        };
        let border = if self.selected {
            palette.accent_border
        } else {
            palette.border_2
        };
        painter.rect_filled(rect, egui::CornerRadius::same(2), fill);
        painter.rect_stroke(
            rect,
            egui::CornerRadius::same(2),
            Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
        let main_colour = if self.selected {
            palette.accent_2
        } else {
            palette.text_2
        };
        let detail_colour = if self.selected {
            palette.accent_2
        } else {
            palette.text_4
        };
        painter.text(
            pos2(rect.left() + 6.0, rect.top() + 3.0),
            Align2::LEFT_TOP,
            self.label,
            FontId::new(7.5, egui::FontFamily::Monospace),
            main_colour,
        );
        if !self.detail.is_empty() {
            painter.text(
                pos2(rect.left() + 6.0, rect.top() + 12.0),
                Align2::LEFT_TOP,
                self.detail,
                FontId::new(6.5, egui::FontFamily::Monospace),
                detail_colour,
            );
        }
        let level = if self.level.is_finite() {
            self.level.abs().clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let line = Rect::from_min_size(
            pos2(rect.left() + 6.0, rect.bottom() - 5.0),
            Vec2::new((rect.width() - 12.0).max(1.0), 2.0),
        );
        painter.rect_filled(line, egui::CornerRadius::same(1), palette.border);
        if level > 0.0 {
            painter.rect_filled(
                Rect::from_min_size(line.min, Vec2::new(line.width() * level, 2.0)),
                egui::CornerRadius::same(1),
                palette.accent,
            );
        }
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::Button,
                true,
                self.selected,
                format!("{} {}", self.label, self.detail),
            )
        });
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        response
    }
}

/// One live modulation-source reading.
#[derive(Clone, Copy, Debug)]
pub struct ModMeterRow<'a> {
    /// The source's display name.
    pub label: &'a str,
    /// The signed value in `-1..=1`.
    pub value: f64,
    /// Whether this is the selected source.
    pub highlighted: bool,
}

/// A compact set of signed modulation-source meters.
///
/// The caller supplies the latest values from a control-side readback; the view paints them and
/// never reads the engine itself. A non-finite value draws as zero.
pub struct ModMeterView<'a> {
    rows: &'a [ModMeterRow<'a>],
}

impl<'a> ModMeterView<'a> {
    /// A view of the source rows.
    #[must_use]
    pub fn new(rows: &'a [ModMeterRow<'a>]) -> Self {
        Self { rows }
    }

    /// Draw the meters.
    pub fn show(self, ui: &mut Ui) {
        let palette = theme::palette(ui.ctx());
        if self.rows.is_empty() {
            ui.label(
                egui::RichText::new("No live sources yet.")
                    .size(theme::CAPTION)
                    .color(palette.text_4),
            );
            return;
        }
        for row in self.rows {
            ui.horizontal(|ui| {
                let label_colour = if row.highlighted {
                    palette.accent
                } else {
                    palette.text_3
                };
                ui.allocate_ui_with_layout(
                    Vec2::new(68.0, 12.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_width(68.0);
                        ui.label(
                            egui::RichText::new(row.label)
                                .size(theme::CAPTION)
                                .color(label_colour),
                        );
                    },
                );
                let width = (ui.available_width() - 42.0).max(48.0);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 8.0), Sense::hover());
                draw_signed_depth(ui.painter(), rect, row.value, &palette);
                ui.label(
                    egui::RichText::new(format!("{:+.2}", finite_value(row.value)))
                        .font(FontId::new(theme::CAPTION, egui::FontFamily::Monospace))
                        .color(palette.text_4),
                );
            });
        }
    }
}

/// One source route contributing to a selected modulation destination.
#[derive(Debug, Clone, Copy)]
pub struct ModulationOverlayRow<'a> {
    /// The source's label.
    pub source: &'a str,
    /// The signed route depth, clamped to `-1..=1` when drawn.
    pub depth: f64,
}

/// The vn-core destination overlay: every route that reaches one destination.
///
/// Helm draws an overlay on the destination control; the vn-core page has no single widget per
/// engine target, so the selected destination's contributions are shown together. The view
/// borrows the rows and never mutates a route. Zero routes draws the empty state, one and many
/// draw a signed bar per source on a shared scale.
pub struct ModulationOverlay<'a> {
    destination: &'a str,
    rows: &'a [ModulationOverlayRow<'a>],
    height: f32,
}

impl<'a> ModulationOverlay<'a> {
    /// An overlay for one destination and its route rows.
    pub fn new(destination: &'a str, rows: &'a [ModulationOverlayRow<'a>]) -> Self {
        Self {
            destination,
            rows,
            height: 0.0,
        }
    }

    /// The height of the overlay block.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.clamp(20.0, 400.0);
        self
    }

    /// Draw the overlay.
    pub fn show(self, ui: &mut Ui) -> Response {
        let palette = theme::palette(ui.ctx());
        let row_height = 16.0;
        let height = if self.height > 0.0 {
            self.height
        } else {
            22.0 + row_height * self.rows.len().max(1) as f32
        };
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
        let painter = ui.painter().with_clip_rect(rect);
        draw_graph_panel(&painter, rect, &palette);
        painter.text(
            pos2(rect.left() + 6.0, rect.top() + 4.0),
            Align2::LEFT_TOP,
            format!("Destination overlay · {}", self.destination),
            FontId::proportional(10.0),
            palette.text_2,
        );
        if self.rows.is_empty() {
            painter.text(
                pos2(rect.left() + 6.0, rect.top() + 22.0),
                Align2::LEFT_TOP,
                "No routes reach this destination.",
                FontId::monospace(9.5),
                palette.text_4,
            );
        }
        let left = rect.left() + 6.0;
        let label_width = 86.0_f32.min(rect.width() * 0.34);
        let bar_left = left + label_width;
        let bar_right = rect.right() - 44.0;
        let center = (bar_left + bar_right) * 0.5;
        let half = ((bar_right - bar_left) * 0.5).max(1.0);
        for (index, row) in self.rows.iter().enumerate() {
            let y = rect.top() + 22.0 + index as f32 * row_height;
            if y + row_height > rect.bottom() {
                break;
            }
            painter.text(
                pos2(left, y + row_height * 0.5),
                Align2::LEFT_CENTER,
                row.source,
                FontId::monospace(9.5),
                palette.text_3,
            );
            painter.line_segment(
                [pos2(center, y + 2.0), pos2(center, y + row_height - 2.0)],
                Stroke::new(1.0, palette.border_2),
            );
            let depth = if row.depth.is_finite() {
                row.depth.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            let x = center + half * depth as f32;
            let (start, end, color) = if depth >= 0.0 {
                (center, x, palette.accent)
            } else {
                (x, center, palette.warn)
            };
            painter.rect_filled(
                Rect::from_min_max(pos2(start, y + 3.0), pos2(end, y + row_height - 3.0)),
                1.0,
                color,
            );
            painter.text(
                pos2(rect.right() - 4.0, y + row_height * 0.5),
                Align2::RIGHT_CENTER,
                format!("{depth:+.2}"),
                FontId::monospace(9.5),
                palette.text_2,
            );
        }
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Image,
                true,
                format!("Destination overlay for {}", self.destination),
            )
        });
        response
    }
}
