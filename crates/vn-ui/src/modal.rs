//! The modal surface: a dimmed backdrop, a floating panel and a title bar.
//!
//! egui's own [`egui::Modal`] already blocks the page behind, swallows a click on the
//! backdrop and consumes Escape. This module adds what the product needs on top of that —
//! the surface, the title row with its way out, the body's spacing — so the log window and
//! the confirmation cannot drift apart, and a third one costs a call.
//!
//! The panel opens centred and can then be moved by dragging its title bar and resized from
//! its lower-right corner. Its position and chosen size are remembered per id in egui's
//! temporary memory, so a dialog stays where the person put it while the application runs.
//! The body sits in a vertical scroll area, so long content never makes the panel taller
//! than the window.

use egui::{
    Align, Area, Context, CursorIcon, Frame, Id, Layout, Margin, Pos2, Rect, RichText, ScrollArea, Sense,
    Stroke, Ui, UiKind, Vec2, pos2, vec2,
};

use crate::labels::Labels;
use crate::theme;
use crate::widgets;

/// The widest a modal opens at, whatever it asks for. A person can still resize it wider.
pub const MAX_WIDTH: f32 = 760.0;
/// The narrowest a modal is allowed to be squeezed to.
pub const MIN_WIDTH: f32 = 260.0;
/// The shortest a modal is allowed to be squeezed to.
pub const MIN_HEIGHT: f32 = 160.0;
/// The air a modal keeps from the window's edges.
pub const EDGE: f32 = 48.0;

/// The corner grip that resizes a modal.
const GRIP: f32 = 16.0;

/// The modal frame's 1 px stroke on each side, which the content width and height do not
/// include but the panel on screen does.
const FRAME_STROKE: f32 = 2.0;

/// The position and size a person chose for one modal, remembered in egui's temporary
/// memory so closing and reopening a dialog does not put it back in the middle.
#[derive(Debug, Clone, Copy, Default)]
struct Placement {
    pos: Option<Pos2>,
    size: Option<Vec2>,
}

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

    /// A width and a height: the panel opens at that size and the body scrolls when its
    /// content is taller.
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
    /// The body decides how tall it grows until the panel reaches the window's edge; then
    /// the body scrolls. A full-window browser uses this and sets its own minimum body
    /// height so the panel owns most of the window rather than floating in it.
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

    /// The height this size asks for, when one was asked for.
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
    let screen = ctx.content_rect();
    let fitted = size.fitted(screen.width() - EDGE - FRAME_STROKE);
    let max_width = (screen.width() - EDGE - FRAME_STROKE).max(MIN_WIDTH);
    let max_height = (screen.height() - EDGE - FRAME_STROKE).max(MIN_HEIGHT);
    let area_id = Id::unique(("vn-modal", id));
    let state_id = area_id.with("placement");
    let placement = ctx.data_mut(|data| *data.get_temp_mut_or_default::<Placement>(state_id));
    let width = placement
        .size
        .map_or(fitted.drawing_width(), |size| size.x.clamp(MIN_WIDTH, max_width));
    let height = placement
        .size
        .map(|size| size.y)
        .or_else(|| fitted.minimum_height())
        .map(|height| height.clamp(MIN_HEIGHT, max_height));
    let frame = egui::Frame::new()
        .fill(palette.surface)
        .stroke(egui::Stroke::new(1.0, palette.border))
        .corner_radius(theme::radius())
        .inner_margin(Margin::same(0));
    let mut area = Area::new(area_id)
        .kind(UiKind::Modal)
        .sense(Sense::hover())
        .order(egui::Order::Foreground)
        .interactable(true)
        .movable(false)
        .constrain(true);
    // The panel opens centred once; afterwards its remembered position wins, which is
    // what lets the title-bar drag survive the next frame.
    area = match placement.pos {
        Some(pos) => area.fixed_pos(pos),
        None => area.anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO),
    };
    let mut moved = Vec2::ZERO;
    let mut resized = None;
    let response = egui::Modal::new(area_id).area(area).frame(frame).show(ctx, |ui| {
        ui.set_width(width);
        if let Some(height) = height {
            ui.set_min_height(height);
            ui.set_max_height(height);
        } else {
            ui.set_max_height(max_height);
        }
        // The title bar is window chrome, not content: the page background is the
        // one colour that reads as a native title bar in both modes (near-black in
        // dark mode, light in light mode) without adding a palette token.
        let mut close_rect = None;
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
                        let close = widgets::chip_compact(ui, false, labels.close);
                        close_rect = Some(close.rect);
                        if close.clicked() {
                            ui.close();
                        }
                    });
                });
            });
        // Drag the panel by its title bar, everywhere except the close chip.
        let header_rect = header.response.rect;
        let drag_rect = close_rect.map_or(header_rect, |close| {
            Rect::from_min_max(
                header_rect.min,
                pos2((close.left() - 4.0).max(header_rect.min.x), header_rect.max.y),
            )
        });
        let drag = ui.interact(drag_rect, area_id.with("drag"), Sense::drag());
        if drag.dragged() {
            moved = drag.drag_delta();
        }
        let _ = drag.on_hover_cursor(CursorIcon::Grab);
        ui.painter().hline(
            header.response.rect.x_range(),
            header.response.rect.max.y,
            Stroke::new(1.0, palette.border),
        );
        let body = Frame::new()
            .inner_margin(Margin::symmetric(20, 12))
            .show(ui, |ui| {
                let fill = height.is_some();
                let scroll = ScrollArea::vertical()
                    .id_salt(area_id.with("scroll"))
                    .auto_shrink([false, !fill])
                    .max_height(ui.available_height().max(0.0));
                scroll
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        add(ui)
                    })
                    .inner
            })
            .inner;
        // Resize from the lower-right corner. The grip is painted over the body's
        // corner and claims the pointer after the content has been laid out, so a
        // click inside the body still reaches the content underneath.
        let panel = ui.min_rect();
        let grip_rect = Rect::from_min_size(panel.max - vec2(GRIP, GRIP), vec2(GRIP, GRIP));
        let grip = ui.interact(grip_rect, area_id.with("resize"), Sense::drag());
        if grip.dragged() {
            let base = placement.size.unwrap_or_else(|| panel.size());
            let next = base + grip.drag_delta();
            resized = Some(vec2(
                next.x.clamp(MIN_WIDTH, max_width),
                next.y.clamp(MIN_HEIGHT, max_height),
            ));
        }
        let _ = grip.on_hover_cursor(CursorIcon::ResizeSouthEast);
        let stroke = Stroke::new(1.0, palette.text_4);
        for step in [4.0, 8.0, 12.0] {
            ui.painter().line_segment(
                [
                    pos2(grip_rect.max.x - step, grip_rect.max.y - 2.0),
                    pos2(grip_rect.max.x - 2.0, grip_rect.max.y - step),
                ],
                stroke,
            );
        }
        body
    });
    let rect = response.response.rect;
    let mut next = placement;
    if next.pos.is_none() {
        let centre = ctx.content_rect().center();
        next.pos = Some(centre - rect.size() / 2.0);
    } else {
        next.pos = Some(rect.min);
    }
    if moved != Vec2::ZERO {
        let pos = next.pos.unwrap_or(rect.min);
        next.pos = Some(pos + moved);
    }
    if let Some(size) = resized {
        next.size = Some(size);
    }
    // Keep the whole panel inside the window after a drag, resize or window shrink.
    if let Some(pos) = next.pos {
        let kept = resized.unwrap_or(rect.size());
        let screen = ctx.content_rect();
        next.pos = Some(pos2(
            pos.x
                .clamp(screen.min.x, (screen.max.x - kept.x).max(screen.min.x)),
            pos.y
                .clamp(screen.min.y, (screen.max.y - kept.y).max(screen.min.y)),
        ));
    }
    ctx.data_mut(|data| data.insert_temp(state_id, next));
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

    #[test]
    fn a_tall_body_stays_inside_the_window() {
        let ctx = egui::Context::default();
        let area_id = Id::unique(("vn-modal", "tall-test"));
        for _ in 0..vn_ui_test::SETTLED {
            let _ = vn_ui_test::step(&ctx, 900.0, 600.0, |ui| {
                show_with(
                    ui.ctx(),
                    "tall-test",
                    "Tall",
                    Size::width(420.0),
                    &Labels::ENGLISH,
                    |ui| {
                        for line in 0..200 {
                            ui.label(format!("line {line}"));
                        }
                    },
                );
            });
        }
        let rect = ctx.memory(|memory| memory.area_rect(area_id)).expect("the modal");
        assert!(
            rect.height() <= 600.0 - EDGE + 1.0,
            "a tall body must not grow the panel past the window: {:?}",
            rect
        );
    }

    #[test]
    fn the_title_bar_moves_the_modal_and_the_screen_edge_keeps_it_visible() {
        let ctx = egui::Context::default();
        let area_id = Id::unique(("vn-modal", "drag-test"));
        let draw = |ui: &mut Ui| {
            show_with(
                ui.ctx(),
                "drag-test",
                "Move me",
                Size::width(420.0),
                &Labels::ENGLISH,
                |ui| {
                    ui.label("body");
                },
            );
        };
        for _ in 0..vn_ui_test::SETTLED {
            let _ = vn_ui_test::step(&ctx, 1_000.0, 700.0, draw);
        }
        let before = ctx.memory(|memory| memory.area_rect(area_id)).expect("the modal");
        let grab = pos2(before.center().x, before.min.y + 12.0);
        let moved = grab + vec2(-180.0, -90.0);
        let _ = vn_ui_test::step_events(
            &ctx,
            1_000.0,
            700.0,
            vec![
                egui::Event::PointerMoved(grab),
                egui::Event::PointerButton {
                    pos: grab,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            draw,
        );
        let _ = vn_ui_test::step_events(&ctx, 1_000.0, 700.0, vec![egui::Event::PointerMoved(moved)], draw);
        let _ = vn_ui_test::step_events(
            &ctx,
            1_000.0,
            700.0,
            vec![egui::Event::PointerButton {
                pos: moved,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            draw,
        );
        let after = ctx.memory(|memory| memory.area_rect(area_id)).expect("the modal");
        assert!(
            after.min.x < before.min.x - 100.0,
            "the modal should follow the title-bar drag"
        );
        assert!(
            after.min.y < before.min.y - 50.0,
            "the modal should follow the title-bar drag"
        );
    }

    #[test]
    fn the_corner_grip_resizes_the_modal() {
        let ctx = egui::Context::default();
        let area_id = Id::unique(("vn-modal", "resize-test"));
        let draw = |ui: &mut Ui| {
            show_with(
                ui.ctx(),
                "resize-test",
                "Resize me",
                Size::width(420.0),
                &Labels::ENGLISH,
                |ui| {
                    ui.label("body");
                },
            );
        };
        for _ in 0..vn_ui_test::SETTLED {
            let _ = vn_ui_test::step(&ctx, 1_000.0, 700.0, draw);
        }
        let before = ctx.memory(|memory| memory.area_rect(area_id)).expect("the modal");
        let corner = before.max - vec2(4.0, 4.0);
        let grown = corner + vec2(120.0, 90.0);
        let _ = vn_ui_test::step_events(
            &ctx,
            1_000.0,
            700.0,
            vec![
                egui::Event::PointerMoved(corner),
                egui::Event::PointerButton {
                    pos: corner,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            draw,
        );
        let _ = vn_ui_test::step_events(&ctx, 1_000.0, 700.0, vec![egui::Event::PointerMoved(grown)], draw);
        let _ = vn_ui_test::step_events(
            &ctx,
            1_000.0,
            700.0,
            vec![egui::Event::PointerButton {
                pos: grown,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            draw,
        );
        let after = ctx.memory(|memory| memory.area_rect(area_id)).expect("the modal");
        assert!(
            after.width() > before.width() + 60.0,
            "the corner grip should widen the modal"
        );
        assert!(
            after.height() > before.height() + 40.0,
            "the corner grip should heighten the modal"
        );
    }
}
