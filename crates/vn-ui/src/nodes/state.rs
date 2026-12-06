//! What the canvas remembers between frames, and the text cache a still frame reuses.
//!
//! The canvas owns no graph — the application does, and lends it to [`show`](super::show) for
//! the call. What lives here is the view's state: the transform, the selection, the gesture in
//! progress, the undo log and the galleys already laid out. It is deliberately not part of the
//! document: closing the window loses a pan, and that is correct.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use egui::{Color32, Context, FontId, Galley, Pos2, Rect, Vec2};
use vn_graph::{Graph, GraphError, Layout2d, LinkId, NodeId, PinId};

use super::layout::{self, Hit};
use super::style::Metrics;
use super::transform::Transform;
use super::undo::{Command, History};
use crate::theme::Palette;

/// The most galleys a canvas keeps before it starts the cache again.
///
/// A cache that only grows is a leak with a nicer name; a canvas that is panned across a
/// thousand labels would keep every one of them. Starting over costs one frame of layout and
/// bounds the memory at a number this module states.
pub const TEXT_CACHE: usize = 1_024;

/// What a frame changed in the graph.
///
/// The application watches this instead of comparing revisions itself: a topology change
/// means the plan is stale, a payload change means the values are, and a selection change
/// means the inspector should re-read what it shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GraphChange {
    /// A node or a link was added or removed, or a wire was made or broken.
    pub topology: bool,
    /// A label, a position, a parameter or a collapse state changed.
    pub payload: bool,
    /// What is selected changed.
    pub selection: bool,
}

impl GraphChange {
    /// Nothing changed.
    pub const NONE: Self = Self {
        topology: false,
        payload: false,
        selection: false,
    };

    /// Whether anything at all changed.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        !(self.topology || self.payload || self.selection)
    }

    /// Fold another change into this one.
    pub fn merge(&mut self, other: Self) {
        self.topology |= other.topology;
        self.payload |= other.payload;
        self.selection |= other.selection;
    }
}

/// The gesture in progress.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Drag {
    /// Nodes being dragged, each with the position it started from.
    Nodes {
        /// The node grabbed first, and the others moving with it.
        nodes: Vec<(NodeId, Layout2d)>,
        /// Where the pointer grabbed, in graph space.
        grab: Pos2,
        /// Whether the pointer has actually moved.
        moved: bool,
    },
    /// A rubber band selecting nodes.
    Marquee {
        /// Where the drag began, in screen space.
        origin: Pos2,
        /// Where the pointer is now, in screen space.
        current: Pos2,
    },
    /// A wire being pulled from an output pin.
    Wire {
        /// The output pin the wire leaves.
        from: PinId,
        /// Where the pointer is now, in screen space.
        cursor: Pos2,
    },
}

/// The galleys already laid out, and the buffers a paint pass reuses.
///
/// The point of the cache is [`Scratch::layouts`]: a second paint of an unchanged graph must
/// not grow it. A label is laid out once per `(text, size, colour)` and looked up after that.
/// The lookup borrows the label and allocates nothing — the text is the inner map's key, so a
/// `&str` finds it directly — which is what keeps a still frame free of per-label allocation.
#[derive(Default)]
pub struct Scratch {
    /// One buffer for a value's display form, reused for every value in a frame.
    pub(crate) text: String,
    cache: BTreeMap<TextStyle, BTreeMap<String, Arc<Galley>>>,
    entries: usize,
    layouts: usize,
}

impl Scratch {
    /// The galley for `text` in `font` and `colour`, laid out only the first time.
    pub fn galley(&mut self, context: &Context, text: &str, font: &FontId, colour: Color32) -> Arc<Galley> {
        let style = TextStyle {
            size: font.size.to_bits(),
            colour: u32::from_be_bytes(colour.to_array()),
        };
        if let Some(galley) = self.cache.get(&style).and_then(|galleys| galleys.get(text)) {
            return Arc::clone(galley);
        }
        let galley = context.fonts_mut(|fonts| fonts.layout_no_wrap(text.to_owned(), font.clone(), colour));
        self.layouts += 1;
        if self.entries >= TEXT_CACHE {
            self.cache.clear();
            self.entries = 0;
        }
        self.cache
            .entry(style)
            .or_default()
            .insert(text.to_owned(), Arc::clone(&galley));
        self.entries += 1;
        galley
    }

    /// How many galleys the cache holds.
    #[must_use]
    pub fn cached(&self) -> usize {
        self.entries
    }

    /// How many galleys have been laid out since the canvas was built.
    ///
    /// A test asserts this does not move on a still frame; a page can print it beside a frame
    /// time to show that the cache is doing its job.
    #[must_use]
    pub fn layouts(&self) -> usize {
        self.layouts
    }

    /// Forget every galley, as a theme change does.
    pub fn clear(&mut self) {
        self.cache.clear();
        self.entries = 0;
        self.layouts = 0;
    }
}

impl std::fmt::Debug for Scratch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Scratch")
            .field("cached", &self.entries)
            .field("layouts", &self.layouts)
            .finish()
    }
}

/// The part of a galley's identity that is not its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct TextStyle {
    size: u32,
    colour: u32,
}

/// Everything the canvas remembers between frames.
#[derive(Debug)]
pub struct CanvasState {
    /// Pan and zoom.
    pub transform: Transform,
    /// The selected nodes.
    pub selection: BTreeSet<NodeId>,
    /// The selected wire, if one is selected instead of nodes.
    pub selected_link: Option<LinkId>,
    /// What the pointer was over on the last frame.
    pub hover: Option<Hit>,
    /// The undo and redo log.
    pub history: History,
    /// A sentence about the last refused edit, for the page to show.
    pub notice: Option<String>,
    /// The palette's search text.
    pub palette_query: String,
    /// The canvas rectangle the last frame was drawn into.
    ///
    /// A panel that runs before the canvas — the palette — has no way to ask egui for a
    /// rectangle that does not exist yet, so the canvas records its own and a node created
    /// from the palette lands where the person is looking.
    pub canvas: Rect,
    /// The gesture in progress, if any.
    pub(crate) drag: Option<Drag>,
    /// The galleys and buffers a paint pass reuses.
    pub scratch: Scratch,
    /// The palette the last frame drew with.
    ///
    /// A galley is laid out into the font atlas with its colour baked in; when the palette
    /// changes the cached galleys are stale, so the canvas drops them once rather than
    /// drawing invisible text.
    last_palette: Option<Palette>,
    /// Whether the frame after a palette change still has to drop the galleys.
    ///
    /// The font atlas is rebuilt for the new theme at the next pass, after the frame that
    /// changed it has already laid text out against the old one; the first frame's galleys
    /// are therefore stale too, and are dropped on the frame that follows.
    theme_settling: bool,
}

impl Default for CanvasState {
    fn default() -> Self {
        Self::new()
    }
}

impl CanvasState {
    /// A canvas showing the whole graph at `1.0`, with nothing selected.
    #[must_use]
    pub fn new() -> Self {
        Self {
            transform: Transform::identity(),
            selection: BTreeSet::new(),
            selected_link: None,
            hover: None,
            history: History::default(),
            notice: None,
            palette_query: String::new(),
            canvas: Rect::NOTHING,
            drag: None,
            scratch: Scratch::default(),
            last_palette: None,
            theme_settling: false,
        }
    }

    /// Adopt the palette in force, dropping the laid-out labels when it changed.
    ///
    /// Returns whether the palette changed this frame. A still frame with the same palette
    /// keeps the cache; a theme switch pays the layout cost of one settled frame.
    pub(crate) fn adopt_palette(&mut self, palette: Palette) -> bool {
        if self.last_palette == Some(palette) {
            if self.theme_settling {
                self.theme_settling = false;
                self.scratch.clear();
            }
            return false;
        }
        self.last_palette = Some(palette);
        self.theme_settling = true;
        self.scratch.clear();
        true
    }

    /// Whether the pointer is dragging something.
    #[must_use]
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Select only `node`.
    pub fn select_only(&mut self, node: NodeId) {
        self.selection.clear();
        self.selection.insert(node);
        self.selected_link = None;
    }

    /// Add `node` to the selection, or remove it if it is already there.
    pub fn toggle(&mut self, node: NodeId) {
        if !self.selection.remove(&node) {
            self.selection.insert(node);
        }
        self.selected_link = None;
    }

    /// Select every node.
    pub fn select_all(&mut self, graph: &Graph) {
        self.selection = graph.nodes().iter().map(|node| node.id()).collect();
        self.selected_link = None;
    }

    /// Clear the selection.
    pub fn clear_selection(&mut self) {
        self.selection.clear();
        self.selected_link = None;
    }

    /// Record a command that has already been applied to the graph.
    pub fn record(&mut self, command: Command) {
        self.history.record(command);
    }

    /// Undo the newest command, reporting a refusal as a notice.
    ///
    /// # Errors
    ///
    /// The [`GraphError`] the inverse edit returns; the notice carries its sentence too.
    pub fn undo(&mut self, graph: &mut Graph) -> Result<bool, GraphError> {
        match self.history.undo(graph) {
            Ok(done) => {
                if done {
                    self.notice = None;
                }
                Ok(done)
            }
            Err(error) => {
                self.notice = Some(error.to_string());
                Err(error)
            }
        }
    }

    /// Redo the most recently undone command, reporting a refusal as a notice.
    ///
    /// # Errors
    ///
    /// The [`GraphError`] the edit returns.
    pub fn redo(&mut self, graph: &mut Graph) -> Result<bool, GraphError> {
        match self.history.redo(graph) {
            Ok(done) => {
                if done {
                    self.notice = None;
                }
                Ok(done)
            }
            Err(error) => {
                self.notice = Some(error.to_string());
                Err(error)
            }
        }
    }

    /// Frame every node inside `viewport`.
    pub fn frame_all(&mut self, graph: &Graph, viewport: Rect, metrics: &Metrics) {
        let bounds = layout::graph_bounds(graph, metrics);
        self.transform = Transform::framing(bounds, viewport, metrics.frame_margin);
    }

    /// Create a node of `spec` near the centre of the canvas, selected.
    ///
    /// The palette and the outline both create nodes; they share this so a node always lands
    /// where a person is looking rather than at the origin, which may be far off screen.
    ///
    /// # Errors
    ///
    /// The [`GraphError`] the insertion returns.
    pub fn add_node(
        &mut self,
        graph: &mut Graph,
        spec: &vn_graph::NodeSpec,
        metrics: &Metrics,
    ) -> Result<NodeId, GraphError> {
        let centre = self.transform.to_graph(self.canvas.center());
        let offset = (graph.node_count() as f32 * 12.0) % 96.0;
        let at = Layout2d::new(
            metrics.snapped(centre.x - 60.0 + offset),
            metrics.snapped(centre.y - 20.0 + offset),
        );
        let id = graph.add_spec(spec, at)?;
        self.select_only(id);
        Ok(id)
    }

    /// The screen rectangle the marquee currently covers, if one is being dragged.
    #[must_use]
    pub fn marquee(&self) -> Option<Rect> {
        match &self.drag {
            Some(Drag::Marquee { origin, current }) => Some(Rect::from_two_pos(*origin, *current)),
            _ => None,
        }
    }

    /// The wire being dragged, as (output pin position, pointer), if one is.
    #[must_use]
    pub fn pending_wire(&self) -> Option<(PinId, Pos2)> {
        match &self.drag {
            Some(Drag::Wire { from, cursor }) => Some((*from, *cursor)),
            _ => None,
        }
    }

    /// The pan offset a frame draws at, for a test that needs the transform after a gesture.
    #[must_use]
    pub fn pan_offset(&self) -> Vec2 {
        self.transform.offset()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    #[test]
    fn a_change_is_empty_until_something_is_set() {
        let mut change = GraphChange::NONE;
        assert!(change.is_empty());
        change.payload = true;
        assert!(!change.is_empty());
        let mut other = GraphChange::NONE;
        other.topology = true;
        change.merge(other);
        assert!(change.topology && change.payload);
    }

    #[test]
    fn selecting_toggles_one_node_at_a_time() {
        let a = NodeId::new(1).expect("id");
        let b = NodeId::new(2).expect("id");
        let mut state = CanvasState::new();
        state.select_only(a);
        assert!(state.selection.contains(&a));
        state.toggle(b);
        assert_eq!(state.selection.len(), 2);
        state.toggle(a);
        assert_eq!(state.selection.len(), 1);
        state.clear_selection();
        assert!(state.selection.is_empty());
    }

    #[test]
    fn selecting_a_node_clears_a_selected_wire() {
        let a = NodeId::new(1).expect("id");
        let mut state = CanvasState::new();
        state.selected_link = Some(LinkId::new(3).expect("id"));
        state.select_only(a);
        assert_eq!(state.selected_link, None);
    }

    #[test]
    fn framing_an_empty_graph_keeps_the_identity() {
        let graph = Graph::new();
        let mut state = CanvasState::new();
        let viewport = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        state.frame_all(&graph, viewport, &Metrics::SUITE);
        assert_eq!(state.transform, Transform::identity());
    }

    #[test]
    fn the_notice_is_cleared_by_a_successful_undo() {
        let mut graph = Graph::new();
        let mut state = CanvasState::new();
        let id = graph
            .add_node("k", "K", Layout2d::default(), &[], &[])
            .expect("node");
        state.record(Command::Added(graph.node(id).expect("node").clone()));
        state.notice = Some("stale".to_owned());
        assert!(state.undo(&mut graph).expect("undo"));
        assert_eq!(state.notice, None);
    }

    #[test]
    fn a_pending_wire_is_reported_while_it_is_dragged() {
        let mut state = CanvasState::new();
        let from = PinId::new(NodeId::new(1).expect("id"), vn_graph::PinKind::Output, 0);
        state.drag = Some(Drag::Wire {
            from,
            cursor: Pos2::new(10.0, 20.0),
        });
        assert_eq!(state.pending_wire(), Some((from, Pos2::new(10.0, 20.0))));
    }

    #[test]
    fn a_marquee_reports_the_rectangle_between_its_corners() {
        let mut state = CanvasState::new();
        state.drag = Some(Drag::Marquee {
            origin: Pos2::new(10.0, 40.0),
            current: Pos2::new(30.0, 10.0),
        });
        let rect = state.marquee().expect("marquee");
        assert_eq!(rect.min, Pos2::new(10.0, 10.0));
        assert_eq!(rect.max, Pos2::new(30.0, 40.0));
    }

    #[test]
    fn a_palette_change_forgets_the_cached_labels() {
        let context = egui::Context::default();
        crate::theme::install(&context, crate::theme::Brand::CORE);
        crate::theme::apply(&context, true);
        // A context has no fonts until it has run one pass.
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(64.0, 64.0))),
            ..Default::default()
        };
        let mut output = context.run_ui(input, |_| {});
        output.textures_delta.clear();
        let font = FontId::proportional(12.0);
        let mut state = CanvasState::new();
        state.scratch.galley(&context, "label", &font, Color32::WHITE);
        assert_eq!(state.scratch.layouts(), 1);

        let dark = crate::theme::Theme::new(&crate::theme::Brand::CORE, true).palette;
        let light = crate::theme::Theme::new(&crate::theme::Brand::CORE, false).palette;
        assert_ne!(dark, light);
        state.adopt_palette(dark);
        assert_eq!(state.scratch.layouts(), 0, "a new palette drops the galleys");

        state.scratch.galley(&context, "label", &font, Color32::WHITE);
        state.adopt_palette(dark);
        assert_eq!(
            state.scratch.layouts(),
            0,
            "the frame after a theme change drops them again"
        );

        state.scratch.galley(&context, "label", &font, Color32::WHITE);
        state.adopt_palette(dark);
        assert_eq!(state.scratch.layouts(), 1, "a settled palette keeps them");
        state.adopt_palette(light);
        assert_eq!(state.scratch.layouts(), 0);
    }
}
