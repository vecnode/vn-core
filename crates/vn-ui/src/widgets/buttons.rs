//! Buttons and icon controls: the four button kinds, primary and enabled variants, the icon
//! button and toggle pair, separators and inline icon labels.

use crate::icons::{self, Icon};
use crate::theme::{self, Palette, TextRole, palette};
use egui::{Color32, RichText, Sense, Stroke, Ui, Vec2};

use super::*;

/// A secondary button, sized like the ones in the design.
///
/// The fill lives in the widget's *visuals* rather than in a `Button::fill`, which is
/// what gives it the same hover step as a rail row: surface, then the quieter surface,
/// then the quiet fill while pressed.
pub fn button(ui: &mut Ui, text: &str) -> egui::Response {
    button_enabled(ui, text, true)
}

/// A secondary button that may be disabled.
pub fn button_enabled(ui: &mut Ui, text: &str, enabled: bool) -> egui::Response {
    ui.scope(|ui| {
        button_style(ui, false);
        ui.add_enabled(
            enabled,
            egui::Button::new(
                RichText::new(text)
                    .size(theme::BODY_SMALL)
                    .color(palette(ui.ctx()).text_2),
            )
            .corner_radius(theme::radius())
            .min_size(Vec2::new(0.0, 28.0)),
        )
    })
    .inner
}

/// A primary button.
pub fn primary_button(ui: &mut Ui, text: &str) -> egui::Response {
    primary_button_enabled(ui, text, true)
}

/// A primary button that may be disabled.
pub fn primary_button_enabled(ui: &mut Ui, text: &str, enabled: bool) -> egui::Response {
    ui.scope(|ui| {
        button_style(ui, true);
        ui.add_enabled(
            enabled,
            egui::Button::new(
                RichText::new(text)
                    .size(theme::BODY_SMALL)
                    .strong()
                    .color(palette(ui.ctx()).accent_fg),
            )
            .corner_radius(theme::radius())
            .min_size(Vec2::new(0.0, 28.0)),
        )
    })
    .inner
}

/// How prominent a button is.
///
/// The suite drew four kinds in three places before this existed: a primary action, the
/// ordinary one, a low-emphasis one, and the one that destroys something. They are the same
/// four in every application, so they are one enum and one drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// The one thing to do on a surface.
    Primary,
    /// Everything else.
    Secondary,
    /// A low-emphasis action.
    Ghost,
    /// Something destructive.
    Danger,
}

/// A button with a kind and an optional icon.
///
/// The launcher, finance and ranger each grew this function separately; the kit now draws
/// it once, with the palette's own hover step and the suite's label face.
pub fn button_with(
    ui: &mut Ui,
    kind: ButtonKind,
    icon: Option<Icon>,
    text: &str,
    enabled: bool,
) -> egui::Response {
    button_with_width(ui, kind, icon, text, enabled, None)
}

/// The same button, stretched across the width available.
pub fn button_with_full(
    ui: &mut Ui,
    kind: ButtonKind,
    icon: Option<Icon>,
    text: &str,
    enabled: bool,
) -> egui::Response {
    let width = ui.available_width();
    button_with_width(ui, kind, icon, text, enabled, Some(width))
}

/// The one implementation behind [`button_with`] and [`button_with_full`].
pub(super) fn button_with_width(
    ui: &mut Ui,
    kind: ButtonKind,
    icon: Option<Icon>,
    text: &str,
    enabled: bool,
    width_override: Option<f32>,
) -> egui::Response {
    let theme = theme::theme(ui.ctx());
    let palette = theme.palette;
    let (base, hover, pressed, foreground, stroke) = match kind {
        ButtonKind::Primary => (
            palette.accent,
            palette.accent_2,
            palette.accent_2,
            palette.accent_fg,
            Stroke::NONE,
        ),
        ButtonKind::Secondary => (
            palette.surface_2,
            palette.surface_3,
            palette.surface_3,
            palette.text,
            Stroke::new(1.0, palette.border),
        ),
        ButtonKind::Ghost => (
            Color32::TRANSPARENT,
            palette.surface_3,
            palette.surface_3,
            palette.text_2,
            Stroke::NONE,
        ),
        ButtonKind::Danger => (
            palette.surface_2,
            Palette::tint(palette.danger, 46),
            Palette::tint(palette.danger, 74),
            palette.danger,
            Stroke::new(1.0, Palette::tint(palette.danger, 90)),
        ),
    };

    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), theme.strong(TextRole::Label), foreground);

    let icon_size = 15.0;
    let gap = if icon.is_some() { theme.spacing.sm } else { 0.0 };
    let width = galley.size().x + if icon.is_some() { icon_size + gap } else { 0.0 } + theme.spacing.md * 2.0;
    let size = egui::vec2(width_override.unwrap_or(width.max(64.0)), 32.0);

    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(size, sense);

    if ui.is_rect_visible(rect) {
        let hovered = enabled && response.hovered();
        let fill = if !enabled {
            base.gamma_multiply(0.5)
        } else if response.is_pointer_button_down_on() {
            pressed
        } else if hovered {
            hover
        } else {
            base
        };
        // The pointer has to change something a person can see without hunting for it: a
        // secondary button's hairline becomes a boundary, a ghost button's label brightens.
        let stroke = match (kind, hovered) {
            (ButtonKind::Secondary, true) => Stroke::new(1.0, palette.border_2),
            (ButtonKind::Primary, true) => Stroke::new(1.0, palette.accent_2),
            (ButtonKind::Danger, true) => Stroke::new(1.0, Palette::tint(palette.danger, 140)),
            _ => stroke,
        };
        let foreground = if !enabled {
            palette.text_3
        } else if hovered && kind == ButtonKind::Ghost {
            palette.text
        } else {
            foreground
        };

        let painter = ui.painter();
        painter.rect(
            rect,
            theme.radii.corner_medium(),
            fill,
            stroke,
            egui::StrokeKind::Inside,
        );

        let mut left = rect.left() + theme.spacing.md;
        if let Some(icon) = icon {
            let icon_rect = egui::Rect::from_min_size(
                egui::pos2(left, rect.center().y - icon_size / 2.0),
                egui::vec2(icon_size, icon_size),
            );
            icons::draw(painter, icon_rect, foreground, icon);
            left += icon_size + gap;
        }
        painter.galley(
            egui::pos2(left, rect.center().y - galley.size().y / 2.0),
            galley,
            foreground,
        );
    }

    // A painted button is still a button: without this the accessibility tree has the
    // label but no role, so a screen reader reads a word where a control should be and an
    // automation client cannot press it.
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, text));
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Put the button colours in this `Ui`'s widget visuals for the next add.
///
/// A `Button::fill` wins over every state, so a button with an explicit fill is the same
/// colour under the pointer as away from it. These are the three states egui asks for,
/// and they mirror the rail's own hover step.
pub(super) fn button_style(ui: &mut Ui, primary: bool) {
    let palette = palette(ui.ctx());
    let widgets = &mut ui.style_mut().visuals.widgets;
    if primary {
        widgets.inactive.weak_bg_fill = palette.accent;
        widgets.hovered.weak_bg_fill = palette.accent_2;
        widgets.active.weak_bg_fill = palette.accent_2;
        widgets.inactive.bg_stroke = Stroke::new(1.0, palette.accent);
        widgets.hovered.bg_stroke = Stroke::new(1.0, palette.accent_2);
        widgets.active.bg_stroke = Stroke::new(1.0, palette.accent_2);
    } else {
        widgets.inactive.weak_bg_fill = palette.surface;
        widgets.hovered.weak_bg_fill = palette.surface_2;
        widgets.active.weak_bg_fill = palette.surface_3;
        widgets.inactive.bg_stroke = Stroke::new(1.0, palette.border_2);
        widgets.hovered.bg_stroke = Stroke::new(1.0, palette.accent_border);
        widgets.active.bg_stroke = Stroke::new(1.0, palette.accent_border);
    }
}

/// A square button holding only an icon.
///
/// `tooltip` is the only label the button has, so it is not optional in spirit: an icon
/// with no word is a guess, and the tooltip is where the guess is answered. An empty
/// string draws no tooltip at all.
pub fn icon_button(ui: &mut Ui, icon: Icon, tooltip: &str, enabled: bool) -> egui::Response {
    icon_button_sized(ui, icon, tooltip, enabled, 32.0)
}

/// The same icon button at a chosen square size.
///
/// The instrument bar's top actions use the mockup's 27 px target instead of the default
/// 32 px one. The glyph stays proportional; the hit rectangle never drops below the 24 px
/// accessible minimum.
pub fn icon_button_sized(ui: &mut Ui, icon: Icon, tooltip: &str, enabled: bool, size: f32) -> egui::Response {
    let size = size.clamp(24.0, 64.0);
    let theme = theme::theme(ui.ctx());
    let palette = theme.palette;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), sense);

    if ui.is_rect_visible(rect) {
        if enabled && (response.hovered() || response.is_pointer_button_down_on()) {
            let fill = if response.is_pointer_button_down_on() {
                palette.surface_3
            } else {
                palette.surface_2
            };
            ui.painter().rect_filled(rect, theme.radii.corner_medium(), fill);
        }
        let colour = if !enabled {
            palette.text_3
        } else if response.hovered() {
            palette.text
        } else {
            palette.text_2
        };
        icons::draw(ui.painter(), rect.shrink(size * 0.25), colour, icon);
    }

    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tooltip));

    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

/// A square icon button that shows whether it is the chosen one.
///
/// [`icon_button`] cannot say "this is the current one": a hover and a selection would
/// look the same. The chosen one gets an accent tint behind it and accent ink on it,
/// which is how a person already reads the selected row in a rail.
pub fn icon_toggle(ui: &mut Ui, icon: Icon, selected: bool, tooltip: &str, enabled: bool) -> egui::Response {
    let theme = theme::theme(ui.ctx());
    let palette = theme.palette;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(32.0), sense);

    if ui.is_rect_visible(rect) {
        let fill = if selected {
            Palette::tint(palette.accent, if theme.dark { 46 } else { 30 })
        } else if enabled && response.is_pointer_button_down_on() {
            palette.surface_3
        } else if enabled && response.hovered() {
            palette.surface_2
        } else {
            Color32::TRANSPARENT
        };
        if fill != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, theme.radii.corner_medium(), fill);
        }

        let colour = if selected {
            palette.accent
        } else if !enabled {
            palette.text_3
        } else if response.hovered() {
            palette.text
        } else {
            palette.text_2
        };
        icons::draw(ui.painter(), rect.shrink(8.0), colour, icon);
    }

    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, tooltip));

    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

/// A selected icon action at the instrument bar's compact 27 px size.
///
/// The Signal Deck shows its light-theme action as a bordered accent tile while the dark-theme
/// action is plain; this is the selected-state counterpart to [`icon_button_sized`] for that
/// small target. The fill, border and ink follow the mockup's action tile rather than the
/// larger generic toggle.
pub fn icon_toggle_sized(
    ui: &mut Ui,
    icon: Icon,
    selected: bool,
    tooltip: &str,
    enabled: bool,
    size: f32,
) -> egui::Response {
    let size = size.clamp(24.0, 64.0);
    let theme = theme::theme(ui.ctx());
    let palette = theme.palette;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), sense);

    if ui.is_rect_visible(rect) {
        if selected {
            ui.painter()
                .rect_filled(rect, theme.radii.corner_medium(), palette.accent_bg);
            ui.painter().rect_stroke(
                rect,
                theme.radii.corner_medium(),
                Stroke::new(1.0, palette.accent_border),
                egui::StrokeKind::Inside,
            );
        } else if enabled && (response.is_pointer_button_down_on() || response.hovered()) {
            let fill = if response.is_pointer_button_down_on() {
                palette.surface_3
            } else {
                palette.surface_2
            };
            ui.painter().rect_filled(rect, theme.radii.corner_medium(), fill);
        }
        let colour = if selected {
            palette.accent_2
        } else if !enabled {
            palette.text_3
        } else if response.hovered() {
            palette.text
        } else {
            palette.text_2
        };
        icons::draw(ui.painter(), rect.shrink(size * 0.25), colour, icon);
    }

    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, tooltip));

    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

/// A hairline rule, with a gap above and below it.
pub fn separator(ui: &mut Ui) {
    let theme = theme::theme(ui.ctx());
    ui.add_space(theme.spacing.md);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::ZERO, theme.palette.border);
    ui.add_space(theme.spacing.md);
}

/// A label with an icon before it, on one line.
pub fn icon_label(ui: &mut Ui, icon: Icon, text: &str, tone: Tone) {
    let theme = theme::theme(ui.ctx());
    let (foreground, _, _) = colours(tone, &theme.palette);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
        icons::draw(ui.painter(), rect, foreground, icon);
        ui.add_space(theme.spacing.xs);
        ui.label(
            RichText::new(text)
                .size(theme.size(TextRole::Caption))
                .color(theme.palette.text_2),
        );
    });
}
