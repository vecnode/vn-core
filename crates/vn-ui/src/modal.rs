//! The modal surface: a dimmed backdrop, a centred panel and a title row.
//!
//! egui's own [`egui::Modal`] already blocks the page behind, swallows a click on the
//! backdrop and consumes Escape. This module adds what the product needs on top of that —
//! the surface, the title row with its way out, and the body's spacing — so the log
//! window and the confirmation cannot drift apart, and a third one costs a call.

use egui::{Align, Context, Frame, Layout, Margin, RichText, Stroke, Ui};

use crate::labels::Labels;
use crate::theme;
use crate::widgets;

/// The widest a modal grows, whatever it asks for.
pub const MAX_WIDTH: f32 = 760.0;
/// The narrowest a modal is allowed to be squeezed to.
pub const MIN_WIDTH: f32 = 260.0;
/// The air a modal keeps from the window's edges.
pub const EDGE: f32 = 48.0;

/// A modal's requested size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    width: f32,
    height: Option<f32>,
    full: bool,
}

impl Size {
    /// A width that grows with the body.
    #[must_use]
    pub fn width(width: f32) -> Self {
        Self {
            width,
            height: None,
            full: false,
        }
    }

    /// A width and a minimum body height.
    #[must_use]
    pub fn fixed(width: f32, height: f32) -> Self {
        Self {
            width,
            height: Some(height),
            full: false,
        }
    }

    /// A window-sized modal: it takes the available width instead of the compact maximum.
    ///
    /// The body decides how tall it grows. A full-window browser uses this and sets its own
    /// minimum body height so the panel owns most of the window rather than floating in it.
    #[must_use]
    pub fn window() -> Self {
        Self {
            width: MAX_WIDTH,
            height: None,
            full: true,
        }
    }

    /// The same size inside a window that is only `available` wide.
    #[must_use]
    pub fn fitted(self, available: f32) -> Self {
        Self {
            width: if self.full {
                available.max(MIN_WIDTH)
            } else {
                self.width
                    .clamp(MIN_WIDTH, MAX_WIDTH)
                    .min(available.max(MIN_WIDTH))
            },
            height: self.height,
            full: self.full,
        }
    }

    /// The width this size draws at.
    #[must_use]
    pub fn drawing_width(self) -> f32 {
        self.width
    }

    /// The minimum body height, when one was asked for.
    #[must_use]
    pub fn minimum_height(self) -> Option<f32> {
        self.height
    }
}

/// What a modal produced: whether it asked to close, and the body's own value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown<R> {
    /// The modal was asked to close — its own button, a click on the backdrop, or Escape.
    pub closed: bool,
    /// What the body returned.
    pub inner: R,
}

/// Draw one modal with the application's own words.
///
/// `labels` supplies the close chip, so an English and a Portuguese window can share the
/// surface without either drawing the other's language.
pub fn show_with<R>(
    ctx: &Context,
    id: &str,
    title: &str,
    size: Size,
    labels: &Labels,
    add: impl FnOnce(&mut Ui) -> R,
) -> Shown<R> {
    let palette = theme::palette(ctx);
    let fitted = size.fitted(ctx.content_rect().width() - EDGE);
    let frame = egui::Frame::new()
        .fill(palette.surface)
        .stroke(egui::Stroke::new(1.0, palette.border))
        .corner_radius(theme::radius())
        .inner_margin(Margin::same(0));
    let response = egui::Modal::new(egui::Id::unique(("vn-modal", id)))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(fitted.drawing_width());
            if let Some(height) = fitted.minimum_height() {
                ui.set_min_height(height);
            }
            // The title bar is window chrome, not content: the page background is the
            // one colour that reads as a native title bar in both modes (near-black in
            // dark mode, light in light mode) without adding a palette token.
            let header = Frame::new()
                .fill(palette.bg)
                .inner_margin(Margin::symmetric(16, 5))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(title)
                                .size(theme::DIALOG_TITLE)
                                .strong()
                                .color(palette.text),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::chip_compact(ui, false, labels.close).clicked() {
                                ui.close();
                            }
                        });
                    });
                });
            ui.painter().hline(
                header.response.rect.x_range(),
                header.response.rect.max.y,
                Stroke::new(1.0, palette.border),
            );
            Frame::new()
                .inner_margin(Margin::symmetric(20, 12))
                .show(ui, |ui| add(ui))
                .inner
        });
    Shown {
        closed: response.should_close(),
        inner: response.inner,
    }
}

/// The old Portuguese close chip, kept so the deprecation changes no behaviour.
const LEGACY: Labels = Labels {
    close: "fechar",
    ..Labels::ENGLISH
};

/// Draw one modal with the shell's English words.
///
/// Kept for the pins at `v0.3.0`, whose only caller is a Portuguese application: it still
/// draws exactly what it drew before. New code calls [`show_with`] with its own labels.
#[deprecated(note = "call show_with with the application's labels")]
pub fn show<R>(ctx: &Context, id: &str, title: &str, size: Size, add: impl FnOnce(&mut Ui) -> R) -> Shown<R> {
    show_with(ctx, id, title, size, &LEGACY, add)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_width_is_clamped_to_what_a_modal_may_be() {
        assert_eq!(Size::width(10_000.0).fitted(2_000.0).drawing_width(), MAX_WIDTH);
        assert_eq!(Size::width(10.0).fitted(2_000.0).drawing_width(), MIN_WIDTH);
        assert_eq!(Size::width(480.0).fitted(2_000.0).drawing_width(), 480.0);
    }

    #[test]
    fn a_window_sized_modal_uses_the_window_width() {
        assert_eq!(Size::window().fitted(2_000.0).drawing_width(), 2_000.0);
        assert_eq!(Size::window().fitted(200.0).drawing_width(), MIN_WIDTH);
        assert_eq!(Size::width(480.0).fitted(2_000.0).drawing_width(), 480.0);
    }

    #[test]
    fn a_narrow_window_squeezes_a_modal_inside_it() {
        assert_eq!(Size::width(760.0).fitted(400.0).drawing_width(), 400.0);
        assert_eq!(
            Size::fixed(760.0, 460.0).fitted(400.0).minimum_height(),
            Some(460.0)
        );
        assert_eq!(Size::width(760.0).minimum_height(), None);
    }

    #[test]
    fn a_modal_draws_on_a_fresh_context() {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1_280.0, 800.0),
            )),
            ..Default::default()
        };
        let mut drawn = None;
        let mut output = ctx.run_pass(input, |ctx| {
            let shown = show_with(
                ctx,
                "teste",
                "Título",
                Size::width(480.0),
                &Labels::ENGLISH,
                |ui| {
                    ui.label("corpo");
                },
            );
            drawn = Some((shown.closed, shown.inner));
        });
        // There is no renderer in a test: the texture deltas must be dropped on purpose.
        output.textures_delta.clear();
        assert_eq!(drawn, Some((false, ())));
    }
}
