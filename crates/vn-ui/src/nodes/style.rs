//! The canvas's measurements and colours, resolved from the kit's theme.
//!
//! Every colour the canvas draws comes from [`Palette`]; the module writes none of its own,
//! so the contrast tests that cover the palette cover the canvas's surfaces too. The
//! measurements are a value ([`Metrics`]) rather than constants scattered through the paint
//! code, because a page that wants a denser graph changes a number, not the module.

use egui::{Color32, FontId};

use crate::theme::{Palette, TextRole, Theme};

/// The fixed measurements a node is laid out from.
///
/// Every size is in screen pixels at `1.0` zoom; the transform scales them. Width is computed
/// from character counts rather than measured text, because a hit test must not lay out a
/// galley: a click that has to shape a label first is a click the frame budget cannot afford.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    /// The height of a node's header strip.
    pub header: f32,
    /// The vertical distance between two pins on one side.
    pub pin_pitch: f32,
    /// The height of one parameter row.
    pub line_height: f32,
    /// The inner padding of a node.
    pub padding: f32,
    /// The narrowest a node may be.
    pub min_width: f32,
    /// The widest a node may be.
    pub max_width: f32,
    /// The estimated width of one character at body size.
    pub char_width: f32,
    /// The radius of a pin's circle.
    pub pin_radius: f32,
    /// A node's corner radius.
    pub corner: f32,
    /// The width of an unselected wire.
    pub wire_width: f32,
    /// The width of a selected wire.
    pub wire_width_selected: f32,
    /// The distance a dragged node snaps to.
    pub snap: f32,
    /// The distance between grid dots.
    pub grid: f32,
    /// The margin [`super::transform::Transform::framing`] leaves around the graph.
    pub frame_margin: f32,
}

impl Default for Metrics {
    fn default() -> Self {
        Self::SUITE
    }
}

impl Metrics {
    /// The suite's canvas measurements.
    pub const SUITE: Self = Self {
        header: 26.0,
        pin_pitch: 18.0,
        line_height: 16.0,
        padding: 10.0,
        min_width: 132.0,
        max_width: 280.0,
        char_width: 6.6,
        pin_radius: 4.0,
        corner: 6.0,
        wire_width: 1.4,
        wire_width_selected: 2.6,
        snap: 8.0,
        grid: 24.0,
        frame_margin: 48.0,
    };

    /// A node's snapped position: the nearest multiple of [`Metrics::snap`].
    #[must_use]
    pub fn snapped(&self, value: f32) -> f32 {
        if !value.is_finite() {
            return 0.0;
        }
        (value / self.snap).round() * self.snap
    }
}

/// The colours, fonts and measurements the canvas draws with.
#[derive(Clone, Debug, PartialEq)]
pub struct CanvasStyle {
    /// The fixed measurements.
    pub metrics: Metrics,
    /// The palette the canvas reads every colour from.
    pub palette: Palette,
    /// The font a node's label and a pin's label use.
    pub font: FontId,
    /// The smaller font the kind, a value and a grid legend use.
    pub small: FontId,
    /// The page behind the graph.
    pub background: Color32,
    /// The grid's dots.
    pub grid: Color32,
    /// A node's fill.
    pub card: Color32,
    /// A node's outline and a wire's hairline.
    pub border: Color32,
    /// A node's header text.
    pub text: Color32,
    /// A pin label and a secondary line.
    pub muted: Color32,
    /// A selected node's outline and fill.
    pub selection: Color32,
    /// The marquee's fill.
    pub marquee: Color32,
    /// The pending wire's colour.
    pub pending: Color32,
    /// The colour of a value a node produced.
    pub value: Color32,
    /// The colour of a node that failed.
    pub error: Color32,
}

/// A colour `t` of the way from `a` to `b`.
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let channel = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(
        channel(a.r(), b.r()),
        channel(a.g(), b.g()),
        channel(a.b(), b.b()),
    )
}

impl CanvasStyle {
    /// The suite's canvas look for a theme.
    #[must_use]
    pub fn from_theme(theme: &Theme) -> Self {
        let palette = theme.palette;
        Self {
            metrics: Metrics::SUITE,
            palette,
            font: FontId::proportional(theme.size(TextRole::Caption)),
            small: FontId::proportional(theme.size(TextRole::Micro)),
            background: palette.bg,
            // A grid dot is a step away from the page, not a boundary: `border` is the hairline
            // token, and at one pixel in the light palette it sits too close to the page to see.
            // Mixing the page with the faintest text colour makes the dot the same distance from
            // the background in both modes, instead of two accidents that happen to differ.
            grid: mix(palette.bg, palette.text_4, 0.32),
            card: palette.surface,
            border: palette.border_2,
            text: palette.text,
            // One step darker than the caption grey: a pin label or a parameter row is a fact
            // about the node, not a hint, and it must read on the card in both modes.
            muted: palette.text_2,
            selection: palette.accent,
            marquee: palette.accent.gamma_multiply(0.18),
            pending: palette.accent_2,
            value: palette.ok,
            error: palette.danger,
        }
    }

    /// The style for the theme in force in `context`.
    #[must_use]
    pub fn from_context(context: &egui::Context) -> Self {
        Self::from_theme(&crate::theme::theme(context))
    }

    /// The colour a pin of `ty` is drawn with.
    ///
    /// The colour carries the type, so a `Text` wire and a `Float` wire are told apart
    /// without a legend. `Any` and `Bang` are deliberately quiet: they are the "no type yet"
    /// and "a trigger" cases, not a fourth and fifth category to learn.
    #[must_use]
    pub fn pin(&self, ty: vn_graph::PinType) -> Color32 {
        use vn_graph::PinType;
        match ty {
            PinType::Bool => self.palette.ok,
            PinType::Int | PinType::Float | PinType::Number => self.palette.accent,
            PinType::Text => self.palette.tool,
            PinType::List => self.palette.warn,
            PinType::Any | PinType::Bang => self.palette.text_3,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_canvas_reads_its_colours_from_the_palette() {
        let theme = Theme::new(&crate::theme::Brand::CORE, true);
        let style = CanvasStyle::from_theme(&theme);
        assert_eq!(style.background, theme.palette.bg);
        assert_eq!(style.card, theme.palette.surface);
        assert_eq!(style.selection, theme.palette.accent);
        assert_eq!(style.error, theme.palette.danger);
    }

    #[test]
    fn a_pin_colour_follows_its_type() {
        let theme = Theme::new(&crate::theme::Brand::CORE, false);
        let style = CanvasStyle::from_theme(&theme);
        assert_eq!(style.pin(vn_graph::PinType::Text), style.palette.tool);
        assert_eq!(style.pin(vn_graph::PinType::Bool), style.palette.ok);
        assert_eq!(style.pin(vn_graph::PinType::List), style.palette.warn);
        assert_eq!(
            style.pin(vn_graph::PinType::Any),
            style.palette.text_3,
            "Any is the quiet type"
        );
    }

    #[test]
    fn the_grid_reads_against_the_page_in_both_modes() {
        use vn_core::color::Rgb;
        let against =
            |a: Color32, b: Color32| Rgb::new(a.r(), a.g(), a.b()).contrast(Rgb::new(b.r(), b.g(), b.b()));
        for dark in [false, true] {
            let style = CanvasStyle::from_theme(&Theme::new(&crate::theme::Brand::CORE, dark));
            let ratio = against(style.grid, style.background);
            assert!(
                ratio >= 1.15,
                "a grid dot must be visible against the page, dark={dark}: {ratio}"
            );
            assert!(
                ratio <= 2.4,
                "and stay decoration, not a second drawing, dark={dark}: {ratio}"
            );
        }
    }

    #[test]
    fn a_dragged_position_snaps_to_the_grid() {
        let metrics = Metrics::SUITE;
        assert_eq!(metrics.snapped(3.0), 0.0);
        assert_eq!(metrics.snapped(5.0), 8.0);
        assert_eq!(metrics.snapped(-5.0), -8.0);
        assert_eq!(metrics.snapped(f32::NAN), 0.0);
    }

    #[test]
    fn node_text_clears_the_contrast_floor_in_both_modes() {
        use vn_core::color::Rgb;
        let contrast =
            |a: Color32, b: Color32| Rgb::new(a.r(), a.g(), a.b()).contrast(Rgb::new(b.r(), b.g(), b.b()));
        for dark in [false, true] {
            let style = CanvasStyle::from_theme(&Theme::new(&crate::theme::Brand::CORE, dark));
            assert!(
                contrast(style.text, style.card) >= 4.5,
                "a node's label on its card, dark={dark}"
            );
            assert!(
                contrast(style.muted, style.card) >= 4.5,
                "a pin label or a parameter row, dark={dark}"
            );
        }
    }

    #[test]
    fn a_node_label_is_dark_on_a_light_card() {
        // The rule behind the palette: in the light mode the node's own text is near-black,
        // never the pale grey that reads on a dark card.
        let style = CanvasStyle::from_theme(&Theme::new(&crate::theme::Brand::CORE, false));
        assert!(style.text.r() < 80 && style.text.g() < 80 && style.text.b() < 80);
        assert!(style.muted.r() < 120 && style.muted.g() < 120 && style.muted.b() < 120);
        assert_eq!(style.text, style.palette.text);
        assert_eq!(style.muted, style.palette.text_2);
    }
}
