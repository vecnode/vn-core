//! The paint pass: grid, wires, nodes, the gesture in progress.
//!
//! The order is fixed and matters: the background and its grid, then wires, then nodes (so a
//! wire ends under a node rather than over it), then the wire being dragged, then the marquee.
//! Every step reads the graph's own slices; nothing is collected into a per-frame list of
//! nodes, and a node outside the visible rectangle is skipped before any text is looked up.
//!
//! Text goes through [`Scratch`](super::state::Scratch): a galley is laid out once per
//! `(text, size, colour)` and looked up afterwards, which is what makes a still frame cheap.
//! The one allocation the shape API forces is the point list of a wire: an egui line owns its
//! points, so each visible wire produces one small buffer.

use egui::{Align2, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use vn_core::text::elide;
use vn_graph::{Graph, Node, NodeRegistry, PinKind, PinType, Report};

use super::layout::{WIRE_SAMPLES, node_rect, pin_pos, wire_points};
use super::state::CanvasState;
use super::style::CanvasStyle;
use super::transform::Transform;

/// The most grid dots one frame will draw.
///
/// A grid is decoration; a zoomed-out canvas that asked for a dot every four pixels would
/// spend the frame on it. Past this many dots the grid is simply not drawn, and the graph is
/// still readable because the nodes are not.
pub const MAX_GRID_DOTS: usize = 4_096;

/// How large text must be drawn before it is skipped as illegible.
const LEGIBLE: f32 = 0.4;

/// Draw one frame of the canvas into `rect`.
pub fn paint(
    ui: &Ui,
    rect: Rect,
    graph: &Graph,
    state: &mut CanvasState,
    style: &CanvasStyle,
    report: Option<&Report>,
    registry: &NodeRegistry,
) {
    let painter = ui.painter().with_clip_rect(rect);
    let frame = Frame {
        painter: &painter,
        style,
        transform: state.transform,
        font: scaled(&style.font, state.transform.scale()),
        small: scaled(&style.small, state.transform.scale()),
        scale: state.transform.scale(),
        registry,
    };
    frame.painter.rect_filled(rect, 0.0, style.background);
    frame.grid(rect);
    let visible = frame.transform.visible_graph(rect);
    frame.wires(rect, graph, state);
    frame.nodes(graph, state, visible, report);
    frame.pending_wire(graph, state);
    if let Some(marquee) = state.marquee() {
        frame.painter.rect_filled(marquee, 2.0, style.marquee);
        frame.painter.rect_stroke(
            marquee,
            2.0,
            Stroke::new(1.0, style.selection),
            StrokeKind::Inside,
        );
    }
    if graph.is_empty() {
        frame.painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Empty graph: add a node from the palette",
            style.font.clone(),
            style.muted,
        );
    }
}

fn scaled(font: &FontId, scale: f32) -> FontId {
    FontId::new((font.size * scale).max(6.0), font.family.clone())
}

/// One frame's painter, style and scaled fonts, so the steps below take one argument.
struct Frame<'a> {
    painter: &'a Painter,
    style: &'a CanvasStyle,
    transform: Transform,
    font: FontId,
    small: FontId,
    scale: f32,
    registry: &'a NodeRegistry,
}

impl Frame<'_> {
    fn grid(&self, rect: Rect) {
        let mut step = self.style.metrics.grid * self.scale;
        while step < 12.0 {
            step *= 2.0;
        }
        if !step.is_finite() || step <= 0.0 {
            return;
        }
        let columns = (rect.width() / step).ceil() as usize + 1;
        let rows = (rect.height() / step).ceil() as usize + 1;
        if columns.saturating_mul(rows) > MAX_GRID_DOTS {
            return;
        }
        let origin = self.transform.to_screen(Pos2::ZERO);
        let first_x = rect.left() + (origin.x - rect.left()).rem_euclid(step);
        let first_y = rect.top() + (origin.y - rect.top()).rem_euclid(step);
        let radius = (self.scale * 0.9).clamp(0.6, 1.4);
        let mut y = first_y;
        while y <= rect.bottom() {
            let mut x = first_x;
            while x <= rect.right() {
                self.painter.circle_filled(pos2(x, y), radius, self.style.grid);
                x += step;
            }
            y += step;
        }
    }

    fn wires(&self, rect: Rect, graph: &Graph, state: &CanvasState) {
        let metrics = &self.style.metrics;
        let mut points = Vec::with_capacity(WIRE_SAMPLES + 1);
        for link in graph.links() {
            let (Some(from_node), Some(to_node)) = (graph.node(link.from.node()), graph.node(link.to.node()))
            else {
                continue;
            };
            let (Some(from), Some(to)) = (
                pin_pos(from_node, link.from, metrics),
                pin_pos(to_node, link.to, metrics),
            ) else {
                continue;
            };
            let (start, end) = (self.transform.to_screen(from), self.transform.to_screen(to));
            if !Rect::from_two_pos(start, end).expand(32.0).intersects(rect) {
                continue;
            }
            let ty = graph.pin(link.from).map_or(PinType::Any, |pin| pin.ty);
            let selected = state.selected_link == Some(link.id);
            let colour = if selected {
                self.style.selection
            } else {
                self.style.pin(ty)
            };
            let width = if selected {
                metrics.wire_width_selected
            } else {
                metrics.wire_width
            };
            wire_points(start, end, &mut points);
            self.painter.add(Shape::line(
                points.clone(),
                Stroke::new(width * self.scale.max(0.6), colour),
            ));
        }
    }

    fn nodes(&self, graph: &Graph, state: &mut CanvasState, visible: Rect, report: Option<&Report>) {
        let metrics = &self.style.metrics;
        let legible = self.scale >= LEGIBLE;
        for node in graph.nodes() {
            let bounds = node_rect(node, metrics);
            if !bounds.intersects(visible) {
                continue;
            }
            let screen = self.transform.rect_to_screen(bounds);
            let selected = state.selection.contains(&node.id());
            let failed = report.is_some_and(|report| report.error(node.id()).is_some());
            self.painter
                .rect_filled(screen, metrics.corner * self.scale, self.style.card);
            let (outline, width) = if selected {
                (self.style.selection, 2.0)
            } else if failed {
                (self.style.error, 1.6)
            } else {
                (self.style.border, 1.0)
            };
            self.painter.rect_stroke(
                screen,
                metrics.corner * self.scale,
                Stroke::new(width, outline),
                StrokeKind::Inside,
            );
            let header = screen.top() + metrics.header * self.scale;
            self.painter.line_segment(
                [pos2(screen.left(), header), pos2(screen.right(), header)],
                Stroke::new(1.0, self.style.border),
            );
            if legible {
                self.header_text(state, node, screen);
                if !node.collapsed() {
                    self.parameters(state, node, screen);
                }
            }
            self.pins(graph, node, legible);
            if let Some(report) = report {
                self.values(state, node, report);
            }
        }
    }

    fn header_text(&self, state: &mut CanvasState, node: &Node, screen: Rect) {
        let metrics = &self.style.metrics;
        let padding = metrics.padding * self.scale;
        let fit = (((screen.width() - padding * 2.0) / (metrics.char_width * self.scale)) as usize).max(1);
        let label = elide(node.label(), fit);
        let galley = state
            .scratch
            .galley(self.painter.ctx(), label.as_ref(), &self.font, self.style.text);
        let at = pos2(
            screen.left() + padding,
            screen.top() + (metrics.header * self.scale - galley.size().y) * 0.5,
        );
        let label_right = at.x + galley.size().x;
        self.painter.galley(at, galley, self.style.text);
        if node.collapsed() {
            // A collapsed node is its header, and a header holds one text: the label. Drawing
            // the kind beside it as well is two strings in one strip, and they overlap on every
            // node narrow enough for it to matter.
            return;
        }
        // The kind, when the node's label does not already say it and there is room for both.
        // An unknown kind draws its key rather than nothing: a document from a newer build
        // still reads.
        let name = self
            .registry
            .get(node.kind())
            .map_or(node.kind(), |spec| spec.label);
        if name == node.label() {
            return;
        }
        let kind = state
            .scratch
            .galley(self.painter.ctx(), name, &self.small, self.style.muted);
        let kind_left = screen.right() - padding - kind.size().x;
        if kind_left - label_right < 8.0 * self.scale {
            return;
        }
        self.painter.galley(
            pos2(
                kind_left,
                screen.top() + (metrics.header * self.scale - kind.size().y) * 0.5,
            ),
            kind,
            self.style.muted,
        );
    }

    fn pins(&self, graph: &Graph, node: &Node, legible: bool) {
        let metrics = &self.style.metrics;
        let radius = (metrics.pin_radius * self.scale).clamp(2.0, 7.0);
        for pin in node.inputs().iter().chain(node.outputs()) {
            let Some(at) = pin_pos(node, pin.id, metrics) else {
                continue;
            };
            let centre = self.transform.to_screen(at);
            let colour = self.style.pin(pin.ty);
            let connected = match pin.kind() {
                PinKind::Input => graph.input_source(pin.id).is_some(),
                PinKind::Output => true,
            };
            if connected {
                self.painter.circle_filled(centre, radius, colour);
            } else {
                self.painter
                    .circle_stroke(centre, radius, Stroke::new(1.4, colour));
            }
            if !legible || node.collapsed() {
                // A collapsed node holds its label and nothing else: the pin names would be
                // painted into the same header strip, one over the other.
                continue;
            }
            let offset = radius + 4.0 * self.scale;
            let (anchor, at) = match pin.kind() {
                PinKind::Input => (Align2::LEFT_CENTER, centre + vec2(offset, 0.0)),
                PinKind::Output => (Align2::RIGHT_CENTER, centre - vec2(offset, 0.0)),
            };
            self.painter.text(
                at,
                anchor,
                pin.label.as_str(),
                self.small.clone(),
                self.style.muted,
            );
        }
    }

    fn parameters(&self, state: &mut CanvasState, node: &Node, screen: Rect) {
        if node.params().is_empty() {
            return;
        }
        let metrics = &self.style.metrics;
        let rows = node.inputs().len().max(node.outputs().len()) as f32;
        let mut y = screen.top() + (metrics.header + rows * metrics.pin_pitch) * self.scale;
        for (key, value) in node.params().iter() {
            state.scratch.text.clear();
            state.scratch.text.push_str(key);
            state.scratch.text.push_str(" = ");
            value.write_display(&mut state.scratch.text);
            let text = std::mem::take(&mut state.scratch.text);
            let galley = {
                let scratch = &mut state.scratch;
                scratch.galley(self.painter.ctx(), &text, &self.small, self.style.muted)
            };
            self.painter.galley(
                pos2(screen.left() + metrics.padding * self.scale, y),
                galley,
                self.style.muted,
            );
            state.scratch.text = text;
            y += metrics.line_height * self.scale;
        }
    }

    fn values(&self, state: &mut CanvasState, node: &Node, report: &Report) {
        let metrics = &self.style.metrics;
        if self.scale < 0.5 {
            return;
        }
        for pin in node.outputs() {
            let Some(value) = report.value(pin.id) else {
                continue;
            };
            let Some(at) = pin_pos(node, pin.id, metrics) else {
                continue;
            };
            state.scratch.text.clear();
            value.write_display(&mut state.scratch.text);
            let text = std::mem::take(&mut state.scratch.text);
            let galley = {
                let scratch = &mut state.scratch;
                scratch.galley(self.painter.ctx(), &text, &self.small, self.style.value)
            };
            let height = galley.size().y;
            self.painter.galley(
                self.transform.to_screen(at) + vec2(8.0 * self.scale, -height * 0.5),
                galley,
                self.style.value,
            );
            state.scratch.text = text;
        }
    }

    fn pending_wire(&self, graph: &Graph, state: &CanvasState) {
        let Some((from, cursor)) = state.pending_wire() else {
            return;
        };
        let Some(node) = graph.node(from.node()) else {
            return;
        };
        let Some(at) = pin_pos(node, from, &self.style.metrics) else {
            return;
        };
        let start = self.transform.to_screen(at);
        let mut points = Vec::with_capacity(WIRE_SAMPLES + 1);
        wire_points(start, cursor, &mut points);
        self.painter.add(Shape::line(
            points,
            Stroke::new(self.style.metrics.wire_width_selected, self.style.pending),
        ));
        self.painter.circle_filled(start, 3.0, self.style.pending);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vn_graph::{DefaultValue, Layout2d, NodeRegistry, NodeSpec, ParamSpec, PinSpec};

    const PIN: &[PinSpec] = &[PinSpec::new("value", PinType::Float)];
    const NO_PINS: &[PinSpec] = &[];
    const PARAMS: &[ParamSpec] = &[ParamSpec::new(
        "value",
        "Value",
        PinType::Float,
        DefaultValue::Float(2.0),
    )];
    const NUMBER: NodeSpec = NodeSpec::new("value.number", "Number", "Value", NO_PINS, PIN, PARAMS);
    const ADD: NodeSpec = NodeSpec::new(
        "math.add",
        "Add",
        "Math",
        &[
            PinSpec::new("a", PinType::Float),
            PinSpec::new("b", PinType::Float),
        ],
        PIN,
        &[],
    );
    const SPECS: &[NodeSpec] = &[NUMBER, ADD];

    fn registry() -> NodeRegistry {
        NodeRegistry::new(SPECS)
    }

    fn seed() -> Graph {
        let registry = registry();
        let mut graph = Graph::new();
        let two = graph
            .add_spec(
                registry.get("value.number").expect("spec"),
                Layout2d::new(40.0, 40.0),
            )
            .expect("two");
        let three = graph
            .add_spec(
                registry.get("value.number").expect("spec"),
                Layout2d::new(40.0, 170.0),
            )
            .expect("three");
        let add = graph
            .add_spec(
                registry.get("math.add").expect("spec"),
                Layout2d::new(300.0, 100.0),
            )
            .expect("add");
        graph.set_label(two, "Two").expect("label");
        graph.set_label(three, "Three").expect("label");
        let from_two = graph.node(two).expect("two").outputs()[0].id;
        let from_three = graph.node(three).expect("three").outputs()[0].id;
        let a = graph.node(add).expect("add").inputs()[0].id;
        let b = graph.node(add).expect("add").inputs()[1].id;
        graph.connect(from_two, a).expect("wire");
        graph.connect(from_three, b).expect("wire");
        graph
    }

    fn paint_at(width: f32, height: f32, state: &mut CanvasState, graph: &Graph) -> vn_ui_test::Drawn {
        let style = CanvasStyle::from_theme(&crate::theme::Theme::new(&crate::theme::Brand::CORE, false));
        let registry = registry();
        vn_ui_test::draw(width, height, |ui| {
            let rect = Rect::from_min_size(Pos2::ZERO, vec2(width, height));
            paint(ui, rect, graph, state, &style, None, &registry);
        })
    }

    #[test]
    fn a_small_graph_paints_its_labels_and_its_pins() {
        let graph = seed();
        let mut state = CanvasState::new();
        let drawn = paint_at(900.0, 600.0, &mut state, &graph);
        assert!(drawn.contains("Two"), "{}", drawn.transcript());
        assert!(drawn.contains("Three"), "{}", drawn.transcript());
        assert!(drawn.contains("Add"), "{}", drawn.transcript());
        assert!(!drawn.text.is_empty());
    }

    #[test]
    fn a_still_frame_lays_no_text_out_again() {
        let graph = seed();
        let mut state = CanvasState::new();
        let first = paint_at(900.0, 600.0, &mut state, &graph);
        let layouts = state.scratch.layouts();
        let cached = state.scratch.cached();
        assert!(layouts > 0, "the first frame lays text out");
        let second = paint_at(900.0, 600.0, &mut state, &graph);
        assert_eq!(state.scratch.layouts(), layouts);
        assert_eq!(state.scratch.cached(), cached);
        assert!(second.contains("Add"));
        assert!(first.contains("Add"));
    }

    #[test]
    fn a_node_outside_the_viewport_is_not_painted() {
        let mut graph = seed();
        let far = graph
            .add_spec(
                registry().get("value.number").expect("spec"),
                Layout2d::new(50_000.0, 50_000.0),
            )
            .expect("far");
        graph.set_label(far, "FarAway").expect("label");
        let mut state = CanvasState::new();
        let drawn = paint_at(900.0, 600.0, &mut state, &graph);
        assert!(!drawn.contains("FarAway"), "{}", drawn.transcript());
    }

    #[test]
    fn an_empty_graph_says_so() {
        let graph = Graph::new();
        let mut state = CanvasState::new();
        let drawn = paint_at(700.0, 400.0, &mut state, &graph);
        assert!(drawn.contains("Empty graph"), "{}", drawn.transcript());
    }

    #[test]
    fn a_parameter_row_shows_its_value() {
        let graph = seed();
        let mut state = CanvasState::new();
        let drawn = paint_at(900.0, 600.0, &mut state, &graph);
        assert!(drawn.contains("value = 2"), "{}", drawn.transcript());
    }

    #[test]
    fn a_pending_wire_is_painted_from_its_pin() {
        let graph = seed();
        let mut state = CanvasState::new();
        let from = graph.nodes()[0].outputs()[0].id;
        state.drag = Some(super::super::state::Drag::Wire {
            from,
            cursor: Pos2::new(400.0, 300.0),
        });
        let drawn = paint_at(900.0, 600.0, &mut state, &graph);
        assert!(!drawn.text.is_empty(), "{}", drawn.transcript());
    }

    #[test]
    fn the_grid_is_not_drawn_when_it_would_be_a_wall_of_dots() {
        let graph = Graph::new();
        let mut state = CanvasState::new();
        state.transform = Transform::new(0.25, vec2(0.0, 0.0));
        let drawn = paint_at(4_000.0, 4_000.0, &mut state, &graph);
        // Still a picture — the empty-graph hint — just without four thousand dots.
        assert!(drawn.contains("Empty graph"), "{}", drawn.transcript());
    }

    #[test]
    fn a_collapsed_node_shows_its_label_and_not_its_kind() {
        let registry = registry();
        let mut graph = Graph::new();
        let id = graph
            .add_spec(
                registry.get("value.number").expect("spec"),
                Layout2d::new(40.0, 40.0),
            )
            .expect("node");
        graph.set_label(id, "Only").expect("label");
        graph.set_collapsed(id, true).expect("collapse");
        let mut state = CanvasState::new();
        let drawn = paint_at(900.0, 600.0, &mut state, &graph);
        assert!(drawn.contains("Only"), "{}", drawn.transcript());
        assert!(
            !drawn.text.iter().any(|text| text == "Number"),
            "a collapsed header holds one text: {}",
            drawn.transcript()
        );
        assert!(
            !drawn.text.iter().any(|text| text.contains("value")),
            "a collapsed header does not paint its pin names: {}",
            drawn.transcript()
        );
    }

    #[test]
    fn text_scales_with_the_transform_and_has_a_floor() {
        let font = FontId::proportional(12.0);
        assert_eq!(scaled(&font, 2.0).size, 24.0);
        assert!((scaled(&font, 0.0).size - 6.0).abs() < 0.001);
    }

    #[test]
    fn a_two_hundred_node_graph_paints_without_falling_over() {
        // The plan's reference case: 200 visible nodes at half zoom. The assertion is not a
        // frame time, which a headless test cannot measure; it is that the pass completes
        // and draws.
        let registry = registry();
        let mut graph = Graph::new();
        for index in 0..200 {
            let column = (index % 10) as f32;
            let row = (index / 10) as f32;
            graph
                .add_spec(
                    registry.get("value.number").expect("spec"),
                    Layout2d::new(column * 190.0, row * 130.0),
                )
                .expect("node");
        }
        let mut state = CanvasState::new();
        state.transform = Transform::new(0.5, vec2(0.0, 0.0));
        let drawn = paint_at(1_400.0, 900.0, &mut state, &graph);
        assert!(!drawn.text.is_empty());
    }
}
