//! Pan and zoom, and the arithmetic that maps graph space to the screen.
//!
//! The canvas holds a *transform*, not a camera: a node's position in graph space never
//! changes because a person scrolled, so a saved document and a drawn frame agree. Zoom is
//! clamped to [`Transform::MIN_SCALE`]..[`Transform::MAX_SCALE`] and a non-finite scale or
//! offset is replaced by the identity — a canvas that trusted a `NaN` would draw nothing and
//! a hit test would find nothing, which looks like a freeze rather than a bug.

use egui::{Pos2, Rect, Vec2, pos2};

/// How the graph's coordinates map onto the screen: `screen = graph * scale + offset`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    scale: f32,
    offset: Vec2,
}

impl Default for Transform {
    fn default() -> Self {
        Self::identity()
    }
}

impl Transform {
    /// The smallest zoom a person can reach.
    pub const MIN_SCALE: f32 = 0.25;

    /// The largest zoom a person can reach.
    pub const MAX_SCALE: f32 = 2.0;

    /// Graph space and screen space agree.
    #[must_use]
    pub const fn identity() -> Self {
        Self {
            scale: 1.0,
            offset: Vec2::ZERO,
        }
    }

    /// A transform with `scale` and `offset`, sanitised.
    #[must_use]
    pub fn new(scale: f32, offset: Vec2) -> Self {
        Self { scale, offset }.sanitised()
    }

    /// The same transform with anything unusable replaced by a safe value.
    ///
    /// A scale that is not finite becomes `1.0` and is then clamped; an offset with a
    /// non-finite component becomes zero. The clamp runs after the finite check so an
    /// infinite scale cannot slip through as `MIN_SCALE`.
    #[must_use]
    pub fn sanitised(self) -> Self {
        let scale = if self.scale.is_finite() {
            self.scale.clamp(Self::MIN_SCALE, Self::MAX_SCALE)
        } else {
            1.0
        };
        let offset = if self.offset.x.is_finite() && self.offset.y.is_finite() {
            self.offset
        } else {
            Vec2::ZERO
        };
        Self { scale, offset }
    }

    /// The zoom factor.
    #[must_use]
    pub const fn scale(self) -> f32 {
        self.scale
    }

    /// The screen position of graph space's origin.
    #[must_use]
    pub const fn offset(self) -> Vec2 {
        self.offset
    }

    /// Where a graph-space point is drawn.
    #[must_use]
    pub fn to_screen(self, graph: Pos2) -> Pos2 {
        pos2(
            graph.x * self.scale + self.offset.x,
            graph.y * self.scale + self.offset.y,
        )
    }

    /// Which graph-space point a screen position shows.
    #[must_use]
    pub fn to_graph(self, screen: Pos2) -> Pos2 {
        pos2(
            (screen.x - self.offset.x) / self.scale,
            (screen.y - self.offset.y) / self.scale,
        )
    }

    /// The transform moved by a screen-space drag.
    #[must_use]
    pub fn panned(self, delta: Vec2) -> Self {
        Self {
            scale: self.scale,
            offset: self.offset + delta,
        }
        .sanitised()
    }

    /// The transform zoomed by `factor` while keeping `anchor` under the pointer.
    #[must_use]
    pub fn zoomed_at(self, anchor: Pos2, factor: f32) -> Self {
        if !factor.is_finite() || factor <= 0.0 {
            return self;
        }
        let graph = self.to_graph(anchor);
        let scale = (self.scale * factor).clamp(Self::MIN_SCALE, Self::MAX_SCALE);
        Self {
            scale,
            offset: Vec2::new(anchor.x - graph.x * scale, anchor.y - graph.y * scale),
        }
        .sanitised()
    }

    /// Where a graph-space rectangle is drawn.
    #[must_use]
    pub fn rect_to_screen(self, rect: Rect) -> Rect {
        Rect::from_min_max(self.to_screen(rect.min), self.to_screen(rect.max))
    }

    /// The graph-space rectangle a screen rectangle shows.
    #[must_use]
    pub fn visible_graph(self, screen: Rect) -> Rect {
        Rect::from_min_max(self.to_graph(screen.min), self.to_graph(screen.max))
    }

    /// The transform that frames `bounds` inside `viewport` with `margin` screen pixels.
    ///
    /// An empty or non-finite set of bounds frames the origin at `1.0`, which is the state a
    /// person starts from rather than a division by zero.
    #[must_use]
    pub fn framing(bounds: Rect, viewport: Rect, margin: f32) -> Self {
        if !bounds.is_finite() || bounds.width() <= 0.0 || bounds.height() <= 0.0 {
            return Self::identity();
        }
        let margin = margin.max(0.0);
        let available = Vec2::new(
            (viewport.width() - margin * 2.0).max(1.0),
            (viewport.height() - margin * 2.0).max(1.0),
        );
        let scale = (available.x / bounds.width())
            .min(available.y / bounds.height())
            .clamp(Self::MIN_SCALE, Self::MAX_SCALE);
        let centre = bounds.center().to_vec2() * scale;
        let offset = viewport.center().to_vec2() - centre;
        Self { scale, offset }.sanitised()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    fn close(a: Pos2, b: Pos2) -> bool {
        (a.x - b.x).abs() < 0.001 && (a.y - b.y).abs() < 0.001
    }

    #[test]
    fn a_point_round_trips_between_the_spaces() {
        let transform = Transform::new(1.75, vec2(31.0, -12.0));
        let graph = pos2(140.0, 260.0);
        let screen = transform.to_screen(graph);
        assert!(close(transform.to_graph(screen), graph));
    }

    #[test]
    fn zoom_keeps_the_anchor_under_the_pointer() {
        let transform = Transform::new(0.5, vec2(20.0, 10.0));
        let anchor = pos2(300.0, 220.0);
        let graph_before = transform.to_graph(anchor);
        let zoomed = transform.zoomed_at(anchor, 1.6);
        assert!(close(zoomed.to_graph(anchor), graph_before));
        assert!(zoomed.scale() > transform.scale());
    }

    #[test]
    fn zoom_is_clamped_at_both_ends() {
        let transform = Transform::identity();
        assert_eq!(
            transform.zoomed_at(pos2(0.0, 0.0), 100.0).scale(),
            Transform::MAX_SCALE
        );
        assert_eq!(
            transform.zoomed_at(pos2(0.0, 0.0), 0.001).scale(),
            Transform::MIN_SCALE
        );
    }

    #[test]
    fn a_non_finite_transform_is_the_identity() {
        let broken = Transform::new(f32::NAN, vec2(f32::INFINITY, 1.0));
        assert_eq!(broken, Transform::identity());
        assert_eq!(Transform::new(f32::NAN, Vec2::ZERO).scale(), 1.0);
        assert_eq!(Transform::new(f32::INFINITY, Vec2::ZERO).scale(), 1.0);
    }

    #[test]
    fn a_non_finite_zoom_factor_is_ignored() {
        let transform = Transform::new(1.5, vec2(3.0, 4.0));
        assert_eq!(transform.zoomed_at(pos2(1.0, 2.0), f32::NAN), transform);
        assert_eq!(transform.zoomed_at(pos2(1.0, 2.0), 0.0), transform);
        assert_eq!(transform.zoomed_at(pos2(1.0, 2.0), -2.0), transform);
    }

    #[test]
    fn framing_centres_the_bounds_in_the_viewport() {
        let viewport = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let bounds = Rect::from_min_size(pos2(100.0, 50.0), vec2(400.0, 300.0));
        let transform = Transform::framing(bounds, viewport, 20.0);
        let drawn = transform.rect_to_screen(bounds);
        assert!(drawn.width() <= 800.0 && drawn.height() <= 600.0);
        assert!(close(drawn.center(), viewport.center()));
    }

    #[test]
    fn framing_empty_bounds_is_the_identity() {
        let viewport = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let empty = Rect::from_min_size(pos2(10.0, 10.0), Vec2::ZERO);
        assert_eq!(Transform::framing(empty, viewport, 20.0), Transform::identity());
    }

    #[test]
    fn the_visible_rectangle_is_the_inverse_of_the_screen_one() {
        let transform = Transform::new(0.75, vec2(-40.0, 25.0));
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(640.0, 480.0));
        let graph = transform.visible_graph(screen);
        let back = transform.rect_to_screen(graph);
        assert!(close(back.min, screen.min));
        assert!(close(back.max, screen.max));
    }
}
