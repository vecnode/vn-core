//! Draw an egui interface without a window, and look at what it painted.
//!
//! Three applications grew their own version of this harness, each between 280 and 1,280
//! lines, each discovering the same two things:
//!
//! - a page needs more than one pass before it is laid out (fonts arrive on the second,
//!   sizes settle on the third), so a test that draws once asserts against a half-drawn
//!   page;
//! - the useful assertion is not "it did not panic" but *what text was painted where*, so
//!   the harness walks the produced shapes and returns the strings and their rectangles.
//!
//! There is no GPU, no display and no event loop here: an [`egui::Context`] runs one frame
//! with `RawInput` and hands back the shapes. That is what lets a CI runner on any
//! platform check that every page of a desktop application draws.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use egui::{Context, Event, FullOutput, Modifiers, RawInput, Rect, Shape, Ui};

/// The number of passes a page needs before its layout is settled.
pub const SETTLED: usize = 4;

/// One drawn frame, reduced to what a test can assert about.
#[derive(Default)]
pub struct Drawn {
    /// Every string painted, in paint order.
    pub text: Vec<String>,
    /// The rectangle of every painted string, in the same order.
    pub text_rects: Vec<Rect>,
    /// The clip rectangle each string was painted under, in the same order.
    ///
    /// A row scrolled out of a rail is still *painted* — egui emits it with a clip that
    /// excludes it — so "this string is in `text`" is not the same claim as "a person sees
    /// it". The clip is what tells the two apart, and a test that cares uses [`Drawn::visible`].
    pub text_clips: Vec<Rect>,
    /// The role and label of every accessible node that has a label.
    pub accessible: Vec<(egui::Role, String)>,
    /// The selected state of each accessible node, parallel to [`Drawn::accessible`].
    pub accessible_selected: Vec<bool>,
    /// How many meshes were painted.
    pub meshes: usize,
    /// The full output, for a test that needs more than the summary.
    pub output: Option<FullOutput>,
}

impl Drawn {
    /// Whether any painted string contains `needle`.
    #[must_use]
    pub fn contains(&self, needle: &str) -> bool {
        self.text.iter().any(|text| text.contains(needle))
    }

    /// Whether a painted string could be seen: its rectangle is inside its clip.
    #[must_use]
    pub fn is_visible(&self, index: usize) -> bool {
        let Some(rect) = self.text_rects.get(index) else {
            return false;
        };
        match self.text_clips.get(index) {
            Some(clip) => clip.intersects(*rect) && clip.intersect(*rect).height() > 1.0,
            None => true,
        }
    }

    /// The strings a person would actually see, in paint order.
    #[must_use]
    pub fn visible(&self) -> Vec<&str> {
        self.text
            .iter()
            .enumerate()
            .filter(|(index, _)| self.is_visible(*index))
            .map(|(_, text)| text.as_str())
            .collect()
    }

    /// Every painted string, one per line, for a failing assertion's message.
    #[must_use]
    pub fn transcript(&self) -> String {
        self.text.join("\n")
    }

    /// The rectangle of the first painted string containing `needle`.
    #[must_use]
    pub fn rect_of(&self, needle: &str) -> Option<Rect> {
        self.text
            .iter()
            .position(|text| text.contains(needle))
            .and_then(|index| self.text_rects.get(index).copied())
    }
}

/// Run a drawing function for [`SETTLED`] passes at a fixed size.
///
/// The context is fresh, so the first pass installs fonts and the last one is what a
/// person would see.
#[must_use]
pub fn draw(width: f32, height: f32, view: impl FnMut(&mut Ui)) -> Drawn {
    draw_scaled(width, height, 1.0, view)
}

/// Run a drawing function at a physical scale, one pass per [`SETTLED`] step.
///
/// `pixels_per_point` is the scale a real display would report: `1.0` is 100%, `1.25` is 125%
/// and `1.5` is 150%. The viewport rectangle is in logical points, so the same layout is
/// exercised at each scale; the harness's point-to-pixel conversion is what changes. This is
/// the repeatable DPI guard behind a real-window capture, not a replacement for one.
#[must_use]
pub fn draw_scaled(width: f32, height: f32, pixels_per_point: f32, mut view: impl FnMut(&mut Ui)) -> Drawn {
    let context = Context::default();
    context.enable_accesskit();
    context.set_pixels_per_point(pixels_per_point.max(0.5));
    let mut drawn = Drawn::default();
    for _ in 0..SETTLED {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height))),
            focused: true,
            ..Default::default()
        };
        let mut output = context.run_ui(input, |ui| view(ui));
        let mut next = summarise(&output);
        // Nothing uploads these textures, so the deltas must be discarded explicitly:
        // epaint's own `Drop` asserts that a delta was handled, and a headless test has
        // no renderer to handle it.
        output.textures_delta.clear();
        next.output = Some(output);
        drawn = next;
    }
    drawn
}

/// Run one pass against a context the caller owns, so state persists between calls.
#[must_use]
pub fn step(context: &Context, width: f32, height: f32, mut view: impl FnMut(&mut Ui)) -> Drawn {
    step_events(context, width, height, Vec::new(), &mut view)
}

/// Run one pass against a context the caller owns with input events.
///
/// The caller passes the pointer, keyboard and modifier events for this frame. The viewport
/// is the fixed `width` by `height` rectangle used by [`step`]; the context keeps focus,
/// drag capture and other interaction state between calls. This is the headless path for
/// testing gestures such as a drag, a double click and a right-click menu.
#[must_use]
pub fn step_events(
    context: &Context,
    width: f32,
    height: f32,
    events: Vec<Event>,
    view: impl FnMut(&mut Ui),
) -> Drawn {
    step_events_with_modifiers(context, width, height, Modifiers::NONE, events, view)
}

/// Run one pass with input events and a held modifier state.
///
/// The modifier state is sent as an [`Event::ModifiersChanged`] ahead of the caller's events,
/// which is what a widget reads through `ui.input(|input| input.modifiers)` while a drag is in
/// progress. A caller testing a Shift-fine gesture sends the moved pointer event in the same
/// frame as `SHIFT`.
#[must_use]
pub fn step_events_with_modifiers(
    context: &Context,
    width: f32,
    height: f32,
    modifiers: Modifiers,
    events: Vec<Event>,
    mut view: impl FnMut(&mut Ui),
) -> Drawn {
    let mut events = events;
    events.insert(0, Event::ModifiersChanged(modifiers));
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height))),
        focused: true,
        events,
        ..Default::default()
    };
    context.enable_accesskit();
    let mut output = context.run_ui(input, |ui| view(ui));
    let mut drawn = summarise(&output);
    output.textures_delta.clear();
    drawn.output = Some(output);
    drawn
}

/// Reduce a frame to its painted text and shape counts.
#[must_use]
pub fn summarise(output: &FullOutput) -> Drawn {
    let mut drawn = Drawn::default();
    for clipped in &output.shapes {
        collect(&clipped.shape, clipped.clip_rect, &mut drawn);
    }
    if let Some(update) = &output.platform_output.accesskit_update {
        for (_, node) in &update.nodes {
            if let Some(label) = node.label() {
                drawn.accessible.push((node.role(), label.to_owned()));
                let toggled = matches!(node.toggled(), Some(egui::accesskit::Toggled::True));
                drawn
                    .accessible_selected
                    .push(node.is_selected().unwrap_or(false) || toggled);
            }
        }
    }
    drawn
}

fn collect(shape: &Shape, clip: Rect, drawn: &mut Drawn) {
    match shape {
        Shape::Text(text) => {
            drawn.text.push(text.galley.text().to_owned());
            drawn.text_rects.push(text.visual_bounding_rect());
            drawn.text_clips.push(clip);
        }
        Shape::Mesh(_) => drawn.meshes += 1,
        Shape::Vec(shapes) => {
            for shape in shapes {
                collect(shape, clip, drawn);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_is_painted_and_found() {
        let drawn = draw(400.0, 200.0, |ui| {
            ui.heading("Overview");
            ui.label("one window");
        });
        assert!(drawn.contains("Overview"));
        assert!(drawn.contains("one window"));
        assert!(drawn.transcript().contains("Overview"));
    }

    #[test]
    fn a_layout_that_needs_settling_is_settled() {
        let drawn = draw(400.0, 200.0, |ui| {
            ui.horizontal(|ui| {
                ui.label("left");
                ui.label("right");
            });
        });
        let left = drawn.rect_of("left").expect("left painted");
        let right = drawn.rect_of("right").expect("right painted");
        assert!(left.right() <= right.left(), "left must precede right");
    }

    #[test]
    fn the_same_context_can_be_stepped() {
        let context = Context::default();
        let first = step(&context, 300.0, 100.0, |ui| {
            ui.label("first");
        });
        assert!(first.contains("first"));
        let second = step(&context, 300.0, 100.0, |ui| {
            ui.label("second");
        });
        assert!(second.contains("second"));
    }

    #[test]
    fn accessible_labels_are_captured() {
        let drawn = draw(300.0, 80.0, |ui| {
            let _ = ui.button("press");
        });
        assert!(
            drawn
                .accessible
                .iter()
                .any(|(role, label)| *role == egui::Role::Button && label.contains("press")),
            "the button's accessible label was captured"
        );
    }

    #[test]
    fn input_events_reach_the_view() {
        let context = Context::default();
        let rect = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(160.0, 60.0));
        let position = rect.center();
        let mut clicked = false;
        let mut frame = |events: Vec<Event>| {
            let context = &context;
            let mut view = |ui: &mut Ui| {
                let response = ui.put(rect, egui::Button::new("press"));
                if response.clicked() {
                    clicked = true;
                }
            };
            step_events(context, 160.0, 60.0, events, &mut view)
        };
        let _ = frame(Vec::new());
        let _ = frame(vec![Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(vec![Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert!(
            clicked,
            "the button saw the pointer click through the event input"
        );
    }
}
