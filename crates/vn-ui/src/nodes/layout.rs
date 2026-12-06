//! Where a node is, where its pins are, and what the pointer is over.
//!
//! The canvas owns no copy of the graph: every rectangle and pin position here is computed
//! from the node's own label, pin list and parameters, so a frame and a hit test cannot
//! disagree. Width comes from character counts rather than measured text ([`Metrics`]
//! explains why), and every function is pure, so the tests below need no egui context.
//!
//! A node's rectangle in graph space is `layout` plus [`node_size`]; the transform maps it to
//! the screen. A collapsed node is its header, with every wire ending at the header's edge.

use egui::{Pos2, Rect, Vec2, pos2, vec2};
use vn_graph::{Graph, Node, NodeId, PinId, PinKind};

use super::style::Metrics;
use super::transform::Transform;

/// How many points a wire is sampled at. A cubic at sixteen points is smooth at every zoom
/// the canvas allows, and one buffer of seventeen points is reused for every wire.
pub const WIRE_SAMPLES: usize = 16;

/// How close the pointer must be to a wire, in screen pixels, to select it.
pub const WIRE_GRAB: f32 = 5.0;

/// How close a released wire must be to an input, in screen pixels, to attach to it.
///
/// Deliberately small: releasing in the middle of a node's body must not guess an input
/// halfway across it. A person who means it drops within a thumb's width of the pin.
pub const DROP_RADIUS: f32 = 28.0;

/// The size of a node's box in graph space.
#[must_use]
pub fn node_size(node: &Node, metrics: &Metrics) -> Vec2 {
    let collapsed = node.collapsed();
    let rows = if collapsed {
        0
    } else {
        node.inputs().len().max(node.outputs().len())
    };
    let params = if collapsed { 0 } else { node.params().len() };
    let height = if collapsed {
        metrics.header
    } else {
        metrics.header
            + rows as f32 * metrics.pin_pitch
            + params as f32 * metrics.line_height
            + metrics.padding
    };
    let pin_chars = node
        .inputs()
        .iter()
        .chain(node.outputs())
        .map(|pin| pin.label.chars().count())
        .max()
        .unwrap_or(0);
    let label_chars = node.label().chars().count();
    let label_width = label_chars as f32 * metrics.char_width * 1.25 + metrics.padding * 2.0;
    // A collapsed node is its header, so its width is the header's: counting the pin labels
    // would leave a wide empty box around one short word.
    let width = if collapsed {
        label_width
    } else {
        let pin_width = pin_chars as f32 * metrics.char_width * 1.9 + metrics.padding * 3.0;
        label_width.max(pin_width)
    }
    .max(metrics.min_width)
    .min(metrics.max_width);
    vec2(width, height)
}

/// A node's rectangle in graph space.
#[must_use]
pub fn node_rect(node: &Node, metrics: &Metrics) -> Rect {
    let layout = node.layout();
    Rect::from_min_size(pos2(layout.x, layout.y), node_size(node, metrics))
}

/// Where a pin sits in graph space, if it belongs to `node` and exists.
///
/// A collapsed node keeps every wire at its header's edge: the pins still exist in the model,
/// they are simply not drawn along the body.
#[must_use]
pub fn pin_pos(node: &Node, pin: PinId, metrics: &Metrics) -> Option<Pos2> {
    if pin.node() != node.id() {
        return None;
    }
    let rect = node_rect(node, metrics);
    let y = if node.collapsed() {
        rect.top() + metrics.header * 0.5
    } else {
        let count = match pin.kind() {
            PinKind::Input => node.inputs().len(),
            PinKind::Output => node.outputs().len(),
        };
        if usize::from(pin.port()) >= count {
            return None;
        }
        rect.top() + metrics.header + f32::from(pin.port()) * metrics.pin_pitch + metrics.pin_pitch * 0.5
    };
    let x = match pin.kind() {
        PinKind::Input => rect.left(),
        PinKind::Output => rect.right(),
    };
    Some(pos2(x, y))
}

/// The inputs of `node` within [`DROP_RADIUS`] of `screen`, nearest first.
///
/// A wire released inside a node's body attaches to the closest input the pointer is
/// plausibly over; the caller tries them in order and stops at the first that connects.
/// A release far from every pin is a release in the body, not a guess.
#[must_use]
pub fn nearby_inputs(
    graph: &Graph,
    transform: Transform,
    metrics: &Metrics,
    screen: Pos2,
    node: NodeId,
) -> Vec<PinId> {
    let Some(node) = graph.node(node) else {
        return Vec::new();
    };
    let mut found: Vec<(f32, PinId)> = node
        .inputs()
        .iter()
        .filter_map(|pin| {
            let at = pin_pos(node, pin.id, metrics)?;
            let distance = transform.to_screen(at).distance(screen);
            (distance <= DROP_RADIUS).then_some((distance, pin.id))
        })
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, id)| id).collect()
}

/// The graph-space rectangle of every node, which "frame all" fits into the viewport.
#[must_use]
pub fn graph_bounds(graph: &Graph, metrics: &Metrics) -> Rect {
    let mut bounds: Option<Rect> = None;
    for node in graph.nodes() {
        let rect = node_rect(node, metrics);
        bounds = Some(match bounds {
            Some(current) => current.union(rect),
            None => rect,
        });
    }
    bounds.unwrap_or(Rect::from_min_size(Pos2::ZERO, Vec2::ZERO))
}

/// Sample the wire between two screen points into `out`.
///
/// A cubic whose control points stretch with the horizontal distance: two pins facing each
/// other get a short, tight curve, and two pins far apart get a long one that still leaves and
/// arrives horizontally, so the direction reads even at the far end of the graph.
pub fn wire_points(from: Pos2, to: Pos2, out: &mut Vec<Pos2>) {
    out.clear();
    let reach = ((to.x - from.x).abs() * 0.5).clamp(24.0, 160.0);
    let first = pos2(from.x + reach, from.y);
    let second = pos2(to.x - reach, to.y);
    for step in 0..=WIRE_SAMPLES {
        let t = step as f32 / WIRE_SAMPLES as f32;
        out.push(cubic_at(from, first, second, to, t));
    }
}

fn cubic_at(start: Pos2, first: Pos2, second: Pos2, end: Pos2, t: f32) -> Pos2 {
    let u = 1.0 - t;
    let weights = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    pos2(
        start.x * weights.0 + first.x * weights.1 + second.x * weights.2 + end.x * weights.3,
        start.y * weights.0 + first.y * weights.1 + second.y * weights.2 + end.y * weights.3,
    )
}

/// The distance from `point` to the nearest segment of a sampled wire.
#[must_use]
pub fn distance_to_wire(points: &[Pos2], point: Pos2) -> f32 {
    let mut nearest = f32::INFINITY;
    for pair in points.windows(2) {
        if let [first, second] = pair {
            nearest = nearest.min(distance_to_segment(point, *first, *second));
        }
    }
    nearest
}

fn distance_to_segment(point: Pos2, first: Pos2, second: Pos2) -> f32 {
    let segment = second - first;
    let length = segment.length_sq();
    if length <= f32::EPSILON {
        return point.distance(first);
    }
    let t = ((point - first).dot(segment) / length).clamp(0.0, 1.0);
    point.distance(first + segment * t)
}

/// What the pointer is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// Nothing: the canvas itself.
    Background,
    /// A node's body.
    Node(vn_graph::NodeId),
    /// A pin, which starts or ends a wire.
    Pin(PinId),
    /// A wire.
    Wire(vn_graph::LinkId),
}

impl Hit {
    /// Whether the pointer is over the empty canvas.
    #[must_use]
    pub const fn is_background(self) -> bool {
        matches!(self, Self::Background)
    }
}

/// What is under `screen`.
///
/// Pins come first because they sit on a node's edge and a click within a pin's radius is
/// meant to grab the pin, not the body; then node bodies, newest on top; then wires, so a
/// wire that passes over a node cannot steal a click meant for the node.
#[must_use]
pub fn hit_test(graph: &Graph, transform: Transform, metrics: &Metrics, screen: Pos2) -> Hit {
    // A pin is a small target on a node's edge; the grab radius is deliberately larger than
    // the dot so a wire can be started and dropped without pixel hunting.
    let radius = (metrics.pin_radius * transform.scale()).max(3.0) + 6.0;
    for node in graph.nodes().iter().rev() {
        let rect = transform.rect_to_screen(node_rect(node, metrics));
        if !rect.expand(radius + metrics.pin_pitch).contains(screen) {
            continue;
        }
        for pin in node.inputs().iter().chain(node.outputs()) {
            if let Some(graph) = pin_pos(node, pin.id, metrics)
                && transform.to_screen(graph).distance(screen) <= radius
            {
                return Hit::Pin(pin.id);
            }
        }
    }
    for node in graph.nodes().iter().rev() {
        if transform
            .rect_to_screen(node_rect(node, metrics))
            .contains(screen)
        {
            return Hit::Node(node.id());
        }
    }
    let mut points = Vec::new();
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
        wire_points(transform.to_screen(from), transform.to_screen(to), &mut points);
        if distance_to_wire(&points, screen) <= WIRE_GRAB {
            return Hit::Wire(link.id);
        }
    }
    Hit::Background
}

#[cfg(test)]
mod tests {
    use super::*;
    use vn_graph::{Layout2d, PinType};
    use vn_graph::{NodeId, NodeSpec, ParamSpec, PinKind, PinSpec};

    fn metrics() -> Metrics {
        Metrics::SUITE
    }

    fn node(graph: &Graph, id: NodeId) -> &Node {
        graph.node(id).expect("the node")
    }

    fn small_graph() -> Graph {
        let mut graph = Graph::new();
        let a = graph
            .add_node(
                "math.add",
                "Add",
                Layout2d::new(100.0, 100.0),
                &[PinType::Float, PinType::Float],
                &[PinType::Float],
            )
            .expect("a");
        let b = graph
            .add_node(
                "output.display",
                "Display",
                Layout2d::new(400.0, 120.0),
                &[PinType::Any],
                &[],
            )
            .expect("b");
        let from = node(&graph, a).outputs()[0].id;
        let to = node(&graph, b).inputs()[0].id;
        graph.connect(from, to).expect("wire");
        graph
    }

    #[test]
    fn a_node_grows_with_its_pins_and_parameters() {
        let mut graph = Graph::new();
        let one = graph
            .add_node(
                "k",
                "K",
                Layout2d::default(),
                &[PinType::Float],
                &[PinType::Float],
            )
            .expect("node");
        let short = node_size(node(&graph, one), &metrics());
        let mut wide = Graph::new();
        let two = wide
            .add_node(
                "k",
                "K",
                Layout2d::default(),
                &[PinType::Float, PinType::Float],
                &[PinType::Float],
            )
            .expect("node");
        let tall = node_size(node(&wide, two), &metrics());
        assert!(tall.y > short.y, "a second row is taller");
        assert!(short.x >= metrics().min_width);
    }

    #[test]
    fn a_long_label_is_capped_rather_than_unbounded() {
        let mut graph = Graph::new();
        let id = graph
            .add_node("k", &"x".repeat(200), Layout2d::default(), &[], &[])
            .expect("node");
        let size = node_size(node(&graph, id), &metrics());
        assert_eq!(size.x, metrics().max_width);
    }

    #[test]
    fn pins_sit_on_the_edges_and_step_by_the_pitch() {
        let graph = small_graph();
        let add = node(&graph, NodeId::new(1).expect("id"));
        let rect = node_rect(add, &metrics());
        let first = pin_pos(add, add.inputs()[0].id, &metrics()).expect("pin");
        let second = pin_pos(add, add.inputs()[1].id, &metrics()).expect("pin");
        assert_eq!(first.x, rect.left());
        assert!((second.y - first.y - metrics().pin_pitch).abs() < 0.001);
        let output = pin_pos(add, add.outputs()[0].id, &metrics()).expect("pin");
        assert_eq!(output.x, rect.right());
    }

    #[test]
    fn a_collapsed_node_puts_its_wires_at_the_header() {
        let mut graph = small_graph();
        let add = NodeId::new(1).expect("id");
        graph.set_collapsed(add, true).expect("collapse");
        let node = node(&graph, add);
        let rect = node_rect(node, &metrics());
        assert!((rect.height() - metrics().header).abs() < 0.001);
        let pin = pin_pos(node, node.inputs()[1].id, &metrics()).expect("pin");
        assert!((pin.y - (rect.top() + metrics().header * 0.5)).abs() < 0.001);
    }

    #[test]
    fn a_collapsed_node_is_only_as_wide_as_its_header() {
        const NONE: &[PinSpec] = &[];
        const PINS: &[PinSpec] = &[PinSpec::new("a-very-long-pin-name", PinType::Float)];
        const NO_PARAMS: &[ParamSpec] = &[];
        let spec = NodeSpec::new("test.wide", "K", "Test", NONE, PINS, NO_PARAMS);
        let mut graph = Graph::new();
        let id = graph.add_spec(&spec, Layout2d::default()).expect("node");
        let expanded = node_size(node(&graph, id), &metrics()).x;
        graph.set_collapsed(id, true).expect("collapse");
        let collapsed = node_size(node(&graph, id), &metrics()).x;
        assert!(
            collapsed < expanded,
            "a header is narrower than the body: {collapsed} vs {expanded}"
        );
    }

    #[test]
    fn the_inputs_near_a_release_point_come_nearest_first() {
        let graph = small_graph();
        let add = NodeId::new(1).expect("id");
        let node = node(&graph, add);
        let first = pin_pos(node, node.inputs()[0].id, &metrics()).expect("first");
        let second = pin_pos(node, node.inputs()[1].id, &metrics()).expect("second");
        let found = nearby_inputs(
            &graph,
            Transform::identity(),
            &metrics(),
            second + vec2(2.0, 0.0),
            add,
        );
        assert_eq!(found.first(), Some(&node.inputs()[1].id));
        assert!(found.contains(&node.inputs()[0].id), "both are in reach");
        let far = pos2(first.x - 200.0, first.y);
        assert!(
            nearby_inputs(&graph, Transform::identity(), &metrics(), far, add).is_empty(),
            "a release in the body is not a guess"
        );
    }

    #[test]
    fn a_pin_that_belongs_to_another_node_is_not_placed() {
        let graph = small_graph();
        let add = node(&graph, NodeId::new(1).expect("id"));
        let display = NodeId::new(2).expect("id");
        let other = vn_graph::PinId::new(display, PinKind::Output, 0);
        assert_eq!(pin_pos(add, other, &metrics()), None);
        let beyond = vn_graph::PinId::new(add.id(), PinKind::Input, 9);
        assert_eq!(pin_pos(add, beyond, &metrics()), None);
    }

    #[test]
    fn the_hit_test_finds_the_node_the_pin_and_the_wire() {
        let graph = small_graph();
        let transform = Transform::identity();
        let add = NodeId::new(1).expect("id");
        let rect = node_rect(node(&graph, add), &metrics());
        assert_eq!(
            hit_test(&graph, transform, &metrics(), rect.center()),
            Hit::Node(add)
        );
        let pin = pin_pos(node(&graph, add), node(&graph, add).inputs()[0].id, &metrics()).expect("pin");
        assert_eq!(
            hit_test(&graph, transform, &metrics(), pin),
            Hit::Pin(node(&graph, add).inputs()[0].id)
        );
        let link = graph.links()[0];
        let from = pin_pos(node(&graph, link.from.node()), link.from, &metrics()).expect("from");
        let to = pin_pos(node(&graph, link.to.node()), link.to, &metrics()).expect("to");
        let middle = from + (to - from) * 0.5;
        assert_eq!(
            hit_test(&graph, transform, &metrics(), middle),
            Hit::Wire(link.id)
        );
        assert_eq!(
            hit_test(&graph, transform, &metrics(), pos2(-500.0, -500.0)),
            Hit::Background
        );
    }

    #[test]
    fn the_hit_test_follows_the_transform() {
        let graph = small_graph();
        let add = NodeId::new(1).expect("id");
        let rect = node_rect(node(&graph, add), &metrics());
        let transform = Transform::new(1.5, vec2(-120.0, 40.0));
        let screen = transform.to_screen(rect.center());
        assert_eq!(hit_test(&graph, transform, &metrics(), screen), Hit::Node(add));
    }

    #[test]
    fn a_wire_is_samples_of_a_cubic_that_starts_and_ends_at_the_pins() {
        let mut points = Vec::new();
        wire_points(pos2(0.0, 0.0), pos2(200.0, 100.0), &mut points);
        assert_eq!(points.len(), WIRE_SAMPLES + 1);
        assert_eq!(points[0], pos2(0.0, 0.0));
        assert_eq!(points[WIRE_SAMPLES], pos2(200.0, 100.0));
        assert!(distance_to_wire(&points, pos2(100.0, 50.0)) < 8.0);
    }

    #[test]
    fn the_graph_bounds_cover_every_node() {
        let graph = small_graph();
        let bounds = graph_bounds(&graph, &metrics());
        for node in graph.nodes() {
            assert!(bounds.contains_rect(node_rect(node, &metrics())));
        }
    }

    #[test]
    fn an_empty_graph_has_empty_bounds() {
        let graph = Graph::new();
        assert_eq!(graph_bounds(&graph, &metrics()).width(), 0.0);
    }
}
