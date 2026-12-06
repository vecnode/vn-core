//! The gestures: what a drag, a click and a key do to the graph.
//!
//! [`show`] is the one entry point. It allocates the canvas, reads the pointer and keyboard,
//! mutates the graph through its own API, and paints the result. The canvas never stores the
//! graph — it borrows it for the call — so there is no second copy to fall out of step, which
//! is the one structural difference from the design this is written from.
//!
//! Every gesture that changes the graph records one [`Command`] when it finishes, not one per
//! frame: dragging twenty nodes records one move, and typing a number in the inspector is one
//! parameter edit, because `History::record` merges a repeat of the same parameter.
//!
//! The gesture rules that a test can call directly — drop a wire, finish a marquee, record a
//! drag — are separate functions rather than code buried in an `if`: a headless test cannot
//! produce a pointer, but it can call the rule a pointer would reach.

use egui::{CursorIcon, Key, PointerButton, Pos2, Rect, Response, Sense, Ui, Vec2, vec2};
use vn_graph::{Graph, GraphError, Layout2d, NodeId, NodeRegistry, PinId, PinKind, Report};

use super::layout::{self, Hit};
use super::paint;
use super::state::{CanvasState, Drag, GraphChange};
use super::style::{CanvasStyle, Metrics};
use super::undo::Command;

/// What one call to [`show`] did.
pub struct CanvasResponse {
    /// The response egui allocated for the canvas, for a tooltip or a context menu.
    pub response: Response,
    /// What changed in the graph this frame.
    pub change: GraphChange,
    /// The sentence about a refused edit, if one was refused this frame.
    pub notice: Option<String>,
}

/// Draw and edit a graph.
///
/// The application owns the graph, the plan and the report; this borrows the graph for the
/// call and returns what changed, so the caller knows whether to rebuild its plan and whether
/// to evaluate again.
pub fn show(
    ui: &mut Ui,
    graph: &mut Graph,
    state: &mut CanvasState,
    registry: &NodeRegistry,
    style: &CanvasStyle,
) -> CanvasResponse {
    show_with_report(ui, graph, state, registry, style, None)
}

/// [`show`], with the last evaluation's values drawn beside the output pins.
pub fn show_with_report(
    ui: &mut Ui,
    graph: &mut Graph,
    state: &mut CanvasState,
    registry: &NodeRegistry,
    style: &CanvasStyle,
    report: Option<&Report>,
) -> CanvasResponse {
    let size = canvas_size(ui);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    state.canvas = rect;
    state.note_focus(response.has_focus(), response.id);
    // A theme switch changes the ink a label is laid out with; the cache is keyed by colour
    // but the atlas those galleys point into is rebuilt, so drop them once and once more on
    // the frame after, when the atlas has settled.
    if state.adopt_palette(style.palette) {
        ui.ctx().request_repaint();
    }
    let mut change = GraphChange::NONE;

    // The canvas is one picture, so it says what it is: a screen reader announces the node and
    // link counts and points at the outline, which is the operable path.
    response.widget_info(|| {
        let nodes = graph.node_count();
        let links = graph.link_count();
        egui::WidgetInfo::labeled(
            egui::accesskit::Role::Canvas,
            true,
            format!(
                "Node graph, {nodes} {}, {links} {}; use the outline to navigate",
                if nodes == 1 { "node" } else { "nodes" },
                if links == 1 { "link" } else { "links" },
            ),
        )
    });

    let hover = ui
        .input(|input| input.pointer.hover_pos())
        .filter(|at| rect.contains(*at));
    if let Some(at) = hover
        && ui.input(|input| input.pointer.delta() != Vec2::ZERO)
    {
        // Hover is only recomputed when the pointer moved: a still frame does no hit testing.
        state.hover = Some(layout::hit_test(graph, state.transform, &style.metrics, at));
    }
    zoom(ui, &response, state, hover);
    begin(ui, graph, state, style, &response, &mut change);
    drag(ui, graph, state, style, hover, rect, &mut change);
    release(ui, graph, state, style, &response, rect, &mut change);
    click(ui, graph, state, style, &response, &mut change);
    keys(ui, graph, state, style, registry, &response, rect, &mut change);
    hover_cursor(ui, state, hover);

    paint::paint(ui, rect, graph, state, style, report, registry);
    CanvasResponse {
        response,
        change,
        notice: state.notice.clone(),
    }
}

fn canvas_size(ui: &Ui) -> Vec2 {
    canvas_size_from(ui.available_size())
}

fn canvas_size_from(available: Vec2) -> Vec2 {
    let width = if available.x.is_finite() {
        available.x
    } else {
        640.0
    };
    let height = if available.y.is_finite() {
        available.y
    } else {
        480.0
    };
    vec2(width.clamp(64.0, 8_192.0), height.clamp(64.0, 8_192.0))
}

fn zoom(ui: &Ui, response: &Response, state: &mut CanvasState, hover: Option<Pos2>) {
    let scroll = ui.input(|input| input.smooth_scroll_delta.y);
    if let Some(anchor) = hover
        && scroll.abs() > 0.5
    {
        let factor = (scroll * 0.0015).exp();
        state.transform = state.transform.zoomed_at(anchor, factor);
        // A wheel over the canvas is the canvas's: without this the panel around the canvas
        // would scroll while the graph zoomed.
        ui.ctx().input_mut(|input| input.smooth_scroll_delta = Vec2::ZERO);
    }
    if response.dragged_by(PointerButton::Middle) || response.dragged_by(PointerButton::Secondary) {
        state.transform = state.transform.panned(response.drag_delta());
    }
}

fn begin(
    ui: &Ui,
    graph: &mut Graph,
    state: &mut CanvasState,
    style: &CanvasStyle,
    response: &Response,
    change: &mut GraphChange,
) {
    if !response.drag_started_by(PointerButton::Primary) {
        return;
    }
    response.request_focus();
    // The drag starts once egui's movement threshold is crossed, and by then the pointer has
    // left the pin it was pressed on. The gesture belongs to the press, so hit test where the
    // button went down: a fast drag must still start a wire from the output it grabbed.
    let Some(at) = ui
        .input(|input| input.pointer.press_origin())
        .or_else(|| response.interact_pointer_pos())
    else {
        return;
    };
    let hit = layout::hit_test(graph, state.transform, &style.metrics, at);
    state.hover = Some(hit);
    let shift = ui.input(|input| input.modifiers.shift);
    match hit {
        Hit::Node(id) => {
            if !state.selection.contains(&id) {
                if shift {
                    state.toggle(id);
                } else {
                    state.select_only(id);
                }
                change.selection = true;
            }
            let nodes = state
                .selection
                .iter()
                .filter_map(|id| graph.node(*id).map(|node| (*id, node.layout())))
                .collect();
            state.drag = Some(Drag::Nodes {
                nodes,
                grab: state.transform.to_graph(at),
                moved: false,
            });
        }
        Hit::Pin(pin) => match pin.kind() {
            PinKind::Output => {
                state.drag = Some(Drag::Wire {
                    from: pin,
                    cursor: at,
                });
            }
            PinKind::Input => {
                // Lifting an existing wire off its input re-aims it, rather than growing a
                // second copy from the same output.
                if let Some(link) = graph.link_to_input(pin)
                    && let Ok(old) = graph.disconnect_link(link)
                {
                    state.record(Command::Disconnected(old));
                    change.topology = true;
                    state.drag = Some(Drag::Wire {
                        from: old.from,
                        cursor: at,
                    });
                }
            }
        },
        Hit::Wire(id) => {
            state.selected_link = Some(id);
            state.selection.clear();
            change.selection = true;
        }
        Hit::Background => {
            let still_selected = state.selection.is_empty() && state.selected_link.is_none();
            if !shift && !still_selected {
                state.clear_selection();
                change.selection = true;
            }
            state.drag = Some(Drag::Marquee {
                origin: at,
                current: at,
            });
        }
    }
}

fn drag(
    ui: &Ui,
    graph: &mut Graph,
    state: &mut CanvasState,
    style: &CanvasStyle,
    hover: Option<Pos2>,
    rect: Rect,
    change: &mut GraphChange,
) {
    if state.drag.is_none() {
        return;
    }
    let cursor = ui
        .input(|input| input.pointer.interact_pos())
        .or(hover)
        .unwrap_or(rect.center());
    // The transform and the metrics are `Copy`, so taking them first leaves the drag borrow
    // disjoint: the gesture is updated in place instead of cloned once per frame.
    let transform = state.transform;
    let metrics = style.metrics;
    let Some(gesture) = state.drag.as_mut() else {
        return;
    };
    match gesture {
        Drag::Nodes { nodes, grab, moved } => {
            let now = transform.to_graph(cursor);
            if move_nodes(graph, nodes, *grab, now, &metrics) {
                change.payload = true;
                *moved = true;
            }
        }
        Drag::Marquee { current, .. } => *current = cursor,
        Drag::Wire { cursor: at, .. } => *at = cursor,
    }
}

/// Move every dragged node by the pointer's displacement, snapped, and report whether any
/// position changed.
///
/// `nodes` holds each node's position when the drag began; the new position is that start plus
/// the pointer's travel, not the previous frame's position, so a drag cannot accumulate
/// rounding. A node that disappeared mid-drag is simply skipped.
fn move_nodes(
    graph: &mut Graph,
    nodes: &[(NodeId, Layout2d)],
    grab: Pos2,
    now: Pos2,
    metrics: &Metrics,
) -> bool {
    let (dx, dy) = (now.x - grab.x, now.y - grab.y);
    let mut changed = false;
    for (id, start) in nodes {
        let at = Layout2d::new(metrics.snapped(start.x + dx), metrics.snapped(start.y + dy));
        // A sub-step movement lands on the position the node already has; writing it anyway
        // would bump the payload revision every frame and make a live page re-evaluate.
        if graph.node(*id).is_some_and(|node| node.layout() == at) {
            continue;
        }
        if graph.set_layout(*id, at).is_ok() {
            changed = true;
        }
    }
    changed
}

fn release(
    ui: &Ui,
    graph: &mut Graph,
    state: &mut CanvasState,
    style: &CanvasStyle,
    response: &Response,
    rect: Rect,
    change: &mut GraphChange,
) {
    if !response.drag_stopped_by(PointerButton::Primary) {
        return;
    }
    let Some(drag) = state.drag.take() else {
        return;
    };
    let cursor = ui
        .input(|input| input.pointer.interact_pos())
        .unwrap_or(rect.center());
    match drag {
        Drag::Nodes { nodes, moved, .. } => {
            if moved {
                record_move(graph, state, &nodes);
            }
        }
        Drag::Marquee { origin, .. } => {
            let screen = Rect::from_two_pos(origin, cursor);
            if screen.width() < 3.0 && screen.height() < 3.0 {
                return;
            }
            let area = state.transform.visible_graph(screen);
            select_in(graph, state, area, &style.metrics);
            change.selection = true;
        }
        Drag::Wire { from, .. } => {
            match layout::hit_test(graph, state.transform, &style.metrics, cursor) {
                Hit::Pin(to) if to.kind() == PinKind::Input => match drop_wire(graph, state, from, to) {
                    Ok(()) => {
                        state.notice = None;
                        change.topology = true;
                    }
                    Err(error) => state.notice = Some(error.to_string()),
                },
                // Released inside the body: attach to the closest input the pointer is
                // plausibly over, and stay silent if none of them takes the wire.
                Hit::Node(node) => {
                    let transform = state.transform;
                    let metrics = style.metrics;
                    if drop_on_nearest(graph, state, from, node, cursor, transform, &metrics) {
                        state.notice = None;
                        change.topology = true;
                    }
                }
                _ => {}
            }
        }
    }
}

fn click(
    ui: &Ui,
    graph: &mut Graph,
    state: &mut CanvasState,
    style: &CanvasStyle,
    response: &Response,
    change: &mut GraphChange,
) {
    if !response.clicked() || state.drag.is_some() {
        return;
    }
    let Some(at) = response.interact_pointer_pos() else {
        return;
    };
    response.request_focus();
    let shift = ui.input(|input| input.modifiers.shift);
    match layout::hit_test(graph, state.transform, &style.metrics, at) {
        Hit::Node(id) => {
            if shift {
                state.toggle(id);
            } else {
                state.select_only(id);
            }
            change.selection = true;
        }
        Hit::Wire(id) => {
            state.selected_link = Some(id);
            state.selection.clear();
            change.selection = true;
        }
        Hit::Pin(_) | Hit::Background => {
            if !shift && !state.selection.is_empty() {
                state.clear_selection();
                change.selection = true;
            }
        }
    }
}

fn keys(
    ui: &Ui,
    graph: &mut Graph,
    state: &mut CanvasState,
    style: &CanvasStyle,
    registry: &NodeRegistry,
    response: &Response,
    rect: Rect,
    change: &mut GraphChange,
) {
    // A key belongs to the canvas when the canvas has the keyboard, or when the pointer is
    // over it and nothing else does. Without the second half, Delete would remove nodes while a
    // person typed in the inspector with the mouse left resting on the canvas.
    let active = response.has_focus()
        || (ui.rect_contains_pointer(rect) && ui.memory(|memory| memory.focused()).is_none());
    if !active {
        return;
    }
    let (delete, undo, redo, select_all, frame, escape, copy, paste, duplicate) = ui.input(|input| {
        let modifiers = input.modifiers;
        (
            input.key_pressed(Key::Delete) || input.key_pressed(Key::Backspace),
            modifiers.command && !modifiers.shift && input.key_pressed(Key::Z),
            modifiers.command && modifiers.shift && input.key_pressed(Key::Z),
            modifiers.command && input.key_pressed(Key::A),
            !modifiers.command && input.key_pressed(Key::F),
            input.key_pressed(Key::Escape),
            modifiers.command && input.key_pressed(Key::C),
            modifiers.command && input.key_pressed(Key::V),
            modifiers.command && input.key_pressed(Key::D),
        )
    });
    if copy {
        state.copy_selection(graph);
    }
    if paste && state.paste(graph, registry, &style.metrics) {
        change.topology = true;
        change.selection = true;
    }
    if duplicate && state.duplicate_selection(graph, registry, &style.metrics) {
        change.topology = true;
        change.selection = true;
    }
    if delete {
        delete_selection(graph, state, change);
    }
    if !state.external_undo && undo && state.undo(graph).is_ok() {
        prune_selection(graph, state);
        change.topology = true;
        change.payload = true;
    }
    if !state.external_undo && redo && state.redo(graph).is_ok() {
        prune_selection(graph, state);
        change.topology = true;
        change.payload = true;
    }
    if select_all {
        state.select_all(graph);
        change.selection = true;
    }
    if frame {
        state.frame_all(graph, rect, &style.metrics);
    }
    if escape {
        state.drag = None;
        if !state.selection.is_empty() || state.selected_link.is_some() {
            state.clear_selection();
            change.selection = true;
        }
    }
}

fn hover_cursor(ui: &Ui, state: &CanvasState, hover: Option<Pos2>) {
    if hover.is_none() {
        return;
    }
    let icon = match state.hover.unwrap_or(Hit::Background) {
        Hit::Node(_) | Hit::Wire(_) => CursorIcon::Grab,
        Hit::Pin(_) => CursorIcon::Crosshair,
        Hit::Background => return,
    };
    ui.ctx().set_cursor_icon(icon);
}

/// Connect `from` to `to` and record the wire as one command.
///
/// # Errors
///
/// Every [`GraphError`] `connect` can return, which the canvas shows as a notice.
fn drop_wire(graph: &mut Graph, state: &mut CanvasState, from: PinId, to: PinId) -> Result<(), GraphError> {
    let id = graph.connect(from, to)?;
    if let Some(link) = graph.link(id) {
        state.record(Command::Connected(*link));
    }
    Ok(())
}

/// Try the inputs near `cursor` in order and connect to the first one that takes it.
///
/// Used when a wire is released inside a node's body: the nearest compatible, free input
/// wins, and a release far from every pin does nothing rather than guessing.
fn drop_on_nearest(
    graph: &mut Graph,
    state: &mut CanvasState,
    from: PinId,
    node: NodeId,
    cursor: Pos2,
    transform: super::transform::Transform,
    metrics: &Metrics,
) -> bool {
    for to in layout::nearby_inputs(graph, transform, metrics, cursor, node) {
        if drop_wire(graph, state, from, to).is_ok() {
            return true;
        }
    }
    false
}

/// Record one move command for the nodes whose position actually changed.
fn record_move(graph: &Graph, state: &mut CanvasState, nodes: &[(NodeId, Layout2d)]) {
    let mut moved = Vec::new();
    for (id, before) in nodes {
        if let Some(node) = graph.node(*id)
            && node.layout() != *before
        {
            moved.push((*id, *before, node.layout()));
        }
    }
    if !moved.is_empty() {
        state.record(Command::Moved(moved));
    }
}

/// Select every node whose rectangle overlaps `area`, in graph space.
fn select_in(graph: &Graph, state: &mut CanvasState, area: Rect, metrics: &Metrics) {
    state.selection = graph
        .nodes()
        .iter()
        .filter(|node| layout::node_rect(node, metrics).intersects(area))
        .map(|node| node.id())
        .collect();
    state.selected_link = None;
}

/// Drop selected ids that the graph no longer holds.
///
/// An undo can put back or take away what was selected, and a selection that names a node the
/// graph does not have is an inspector that shows nothing and a Delete that does nothing.
fn prune_selection(graph: &Graph, state: &mut CanvasState) {
    state.selection.retain(|id| graph.node(*id).is_some());
    if state.selected_link.is_some_and(|link| graph.link(link).is_none()) {
        state.selected_link = None;
    }
}

fn delete_selection(graph: &mut Graph, state: &mut CanvasState, change: &mut GraphChange) {
    if let Some(link) = state.selected_link.take() {
        if let Ok(removed) = graph.disconnect_link(link) {
            state.record(Command::Disconnected(removed));
            change.topology = true;
        }
        return;
    }
    let ids: Vec<NodeId> = state.selection.iter().copied().collect();
    if ids.is_empty() {
        return;
    }
    let mut removed = Vec::new();
    for id in ids {
        if let Ok(taken) = graph.remove_node(id) {
            removed.push(taken);
        }
    }
    if !removed.is_empty() {
        state.record(Command::RemovedMany(removed));
        change.topology = true;
    }
    state.selection.clear();
    change.selection = true;
}

#[cfg(test)]
mod tests {
    use super::super::transform::Transform;
    use super::*;
    use vn_graph::{DefaultValue, NodeSpec, ParamSpec, PinSpec, PinType};

    const PIN: &[PinSpec] = &[PinSpec::new("value", PinType::Float)];
    const TWO: &[PinSpec] = &[
        PinSpec::new("a", PinType::Float),
        PinSpec::new("b", PinType::Float),
    ];
    const PARAMS: &[ParamSpec] = &[ParamSpec::new(
        "value",
        "Value",
        PinType::Float,
        DefaultValue::Float(2.0),
    )];
    const NUMBER: NodeSpec = NodeSpec::new("value.number", "Number", "Value", &[], PIN, PARAMS);
    const TEXT: NodeSpec = NodeSpec::new(
        "value.text",
        "Text",
        "Value",
        &[],
        &[PinSpec::new("value", PinType::Text)],
        &[],
    );
    const ADD: NodeSpec = NodeSpec::new("math.add", "Add", "Math", TWO, PIN, &[]);
    const SPECS: &[NodeSpec] = &[NUMBER, TEXT, ADD];

    fn registry() -> NodeRegistry {
        NodeRegistry::new(SPECS)
    }

    fn graph() -> Graph {
        let registry = registry();
        let mut graph = Graph::new();
        let number = graph
            .add_spec(
                registry.get("value.number").expect("spec"),
                Layout2d::new(40.0, 40.0),
            )
            .expect("number");
        let add = graph
            .add_spec(
                registry.get("math.add").expect("spec"),
                Layout2d::new(300.0, 100.0),
            )
            .expect("add");
        let from = graph.node(number).expect("number").outputs()[0].id;
        let to = graph.node(add).expect("add").inputs()[0].id;
        graph.connect(from, to).expect("wire");
        graph
    }

    fn style() -> CanvasStyle {
        CanvasStyle::from_theme(&crate::theme::Theme::new(&crate::theme::Brand::CORE, false))
    }

    #[test]
    fn the_canvas_draws_without_a_window_and_changes_nothing() {
        let mut graph = graph();
        let mut state = CanvasState::new();
        let style = style();
        let registry = registry();
        let drawn = vn_ui_test::draw(900.0, 600.0, |ui| {
            let response = show(ui, &mut graph, &mut state, &registry, &style);
            assert_eq!(response.change, GraphChange::NONE);
            assert_eq!(response.notice, None);
        });
        assert!(drawn.contains("Add"), "{}", drawn.transcript());
    }

    #[test]
    fn dropping_a_wire_on_an_input_connects_and_records_it() {
        let mut graph = graph();
        let mut state = CanvasState::new();
        let add = graph
            .add_node(
                "math.add",
                "Second",
                Layout2d::new(40.0, 300.0),
                &[PinType::Float],
                &[PinType::Float],
            )
            .expect("node");
        let from = graph.nodes()[0].outputs()[0].id;
        let to = graph.node(add).expect("node").inputs()[0].id;
        drop_wire(&mut graph, &mut state, from, to).expect("wire");
        assert_eq!(graph.link_count(), 2);
        assert_eq!(state.history.len(), 1);
        assert!(state.undo(&mut graph).expect("undo"));
        assert_eq!(graph.link_count(), 1);
    }

    #[test]
    fn a_wire_of_the_wrong_type_is_refused_with_a_sentence() {
        let mut graph = graph();
        let mut state = CanvasState::new();
        let text = graph
            .add_node("value.text", "Text", Layout2d::default(), &[], &[PinType::Text])
            .expect("text");
        let add = graph
            .add_node(
                "math.add",
                "Add",
                Layout2d::default(),
                &[PinType::Float],
                &[PinType::Float],
            )
            .expect("add");
        let from = graph.node(text).expect("text").outputs()[0].id;
        let to = graph.node(add).expect("add").inputs()[0].id;
        let error = drop_wire(&mut graph, &mut state, from, to).expect_err("refused");
        assert!(error.to_string().contains("does not fit"), "{error}");
        assert_eq!(state.history.len(), 0);
    }

    #[test]
    fn a_marquee_selects_only_the_nodes_it_covers() {
        let graph = graph();
        let mut state = CanvasState::new();
        let metrics = Metrics::SUITE;
        let first = layout::node_rect(&graph.nodes()[0], &metrics);
        select_in(&graph, &mut state, first.expand(4.0), &metrics);
        assert_eq!(state.selection.len(), 1);
        assert!(state.selection.contains(&graph.nodes()[0].id()));
        select_in(&graph, &mut state, Rect::EVERYTHING, &metrics);
        assert_eq!(state.selection.len(), 2);
    }

    #[test]
    fn a_drag_records_one_move_for_every_node_that_moved() {
        let mut graph = graph();
        let mut state = CanvasState::new();
        let a = graph.nodes()[0].id();
        let b = graph.nodes()[1].id();
        let before_a = graph.node(a).expect("a").layout();
        let before_b = graph.node(b).expect("b").layout();
        graph
            .set_layout(a, Layout2d::new(before_a.x + 40.0, before_a.y))
            .expect("move");
        record_move(&graph, &mut state, &[(a, before_a), (b, before_b)]);
        assert_eq!(state.history.len(), 1);
        assert!(state.undo(&mut graph).expect("undo"));
        assert_eq!(graph.node(a).expect("a").layout(), before_a);
    }

    #[test]
    fn deleting_a_selected_node_is_one_command() {
        let mut graph = graph();
        let mut state = CanvasState::new();
        let first = graph.nodes()[0].id();
        let second = graph.nodes()[1].id();
        state.selection.insert(first);
        state.selection.insert(second);
        let mut change = GraphChange::NONE;
        delete_selection(&mut graph, &mut state, &mut change);
        assert_eq!(graph.node_count(), 0);
        assert!(change.topology && change.selection);
        assert_eq!(state.history.len(), 1);
        assert!(state.history.undo(&mut graph).expect("undo"));
        assert_eq!(graph.node_count(), 2);
        assert_eq!(graph.link_count(), 1, "the wire came back too");
    }

    #[test]
    fn deleting_a_selected_wire_leaves_the_nodes_alone() {
        let mut graph = graph();
        let mut state = CanvasState::new();
        state.selected_link = Some(graph.links()[0].id);
        let mut change = GraphChange::NONE;
        delete_selection(&mut graph, &mut state, &mut change);
        assert_eq!(graph.link_count(), 0);
        assert_eq!(graph.node_count(), 2);
        assert!(state.history.undo(&mut graph).expect("undo"));
        assert_eq!(graph.link_count(), 1);
    }

    #[test]
    fn the_canvas_says_what_it_is_in_the_accessibility_tree() {
        let mut graph = graph();
        let mut state = CanvasState::new();
        let style = style();
        let registry = registry();
        let context = egui::Context::default();
        context.enable_accesskit();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0))),
            ..Default::default()
        };
        let mut output = context.run_ui(input, |ui| {
            let _ = show(ui, &mut graph, &mut state, &registry, &style);
        });
        output.textures_delta.clear();
        let update = output
            .platform_output
            .accesskit_update
            .expect("egui builds an accesskit tree when it is enabled");
        let labels: Vec<String> = update
            .nodes
            .iter()
            .filter_map(|(_, node)| node.label().map(str::to_owned))
            .collect();
        assert!(
            labels
                .iter()
                .any(|label| label.starts_with("Node graph, 2 nodes, 1 link;")),
            "the canvas announces itself and points at the outline: {labels:?}"
        );
    }

    #[test]
    fn a_selection_that_names_a_removed_node_is_pruned() {
        let mut graph = graph();
        let mut state = CanvasState::new();
        let id = graph.nodes()[0].id();
        state.select_only(id);
        graph.remove_node(id).expect("remove");
        prune_selection(&graph, &mut state);
        assert!(state.selection.is_empty());
    }

    #[test]
    fn a_drag_snaps_every_node_to_the_same_grid() {
        let mut graph = graph();
        let a = graph.nodes()[0].id();
        let b = graph.nodes()[1].id();
        let starts = vec![
            (a, graph.node(a).expect("a").layout()),
            (b, graph.node(b).expect("b").layout()),
        ];
        let moved = move_nodes(
            &mut graph,
            &starts,
            Pos2::ZERO,
            Pos2::new(19.0, 9.0),
            &Metrics::SUITE,
        );
        assert!(moved);
        for (id, start) in &starts {
            let now = graph.node(*id).expect("node").layout();
            assert_eq!(now.x % 8.0, 0.0, "on the grid: {now:?}");
            assert_eq!(now.y % 8.0, 0.0, "on the grid: {now:?}");
            assert!(
                (now.x - (start.x + 19.0)).abs() <= 4.0 && (now.y - (start.y + 9.0)).abs() <= 4.0,
                "within half a step of the pointer: {now:?}"
            );
        }
    }

    #[test]
    fn a_drag_that_moves_nowhere_reports_no_change() {
        let mut graph = graph();
        let a = graph.nodes()[0].id();
        let start = graph.node(a).expect("a").layout();
        let moved = move_nodes(&mut graph, &[(a, start)], Pos2::ZERO, Pos2::ZERO, &Metrics::SUITE);
        assert!(!moved);
        assert_eq!(graph.node(a).expect("a").layout(), start);
    }

    #[test]
    fn a_wire_released_in_a_node_attaches_to_the_nearest_input_that_takes_it() {
        let mut graph = graph();
        let registry = registry();
        let metrics = Metrics::SUITE;
        let number = graph.nodes()[0].id();
        let from = graph.node(number).expect("number").outputs()[0].id;
        let add = graph
            .add_spec(
                registry.get("math.add").expect("spec"),
                Layout2d::new(300.0, 320.0),
            )
            .expect("add");
        let inputs: Vec<PinId> = graph
            .node(add)
            .expect("add")
            .inputs()
            .iter()
            .map(|pin| pin.id)
            .collect();
        // The first input is already taken, so the nearest *usable* one is the second.
        graph.connect(from, inputs[0]).expect("occupied");
        let at = layout::pin_pos(graph.node(add).expect("add"), inputs[0], &metrics).expect("pin");
        let mut state = CanvasState::new();
        assert!(drop_on_nearest(
            &mut graph,
            &mut state,
            from,
            add,
            at,
            Transform::identity(),
            &metrics
        ));
        assert!(
            graph.input_source(inputs[1]).is_some(),
            "the occupied pin was skipped for the free one"
        );

        // A release far from every pin does not guess.
        let mut fresh = Graph::new();
        let number2 = fresh
            .add_spec(registry.get("value.number").expect("spec"), Layout2d::default())
            .expect("number");
        let from2 = fresh.node(number2).expect("number").outputs()[0].id;
        let add2 = fresh
            .add_spec(
                registry.get("math.add").expect("spec"),
                Layout2d::new(300.0, 480.0),
            )
            .expect("add");
        let rect = layout::node_rect(fresh.node(add2).expect("add"), &metrics);
        let far = Pos2::new(rect.right() - 8.0, rect.center().y);
        let mut state = CanvasState::new();
        assert!(!drop_on_nearest(
            &mut fresh,
            &mut state,
            from2,
            add2,
            far,
            Transform::identity(),
            &metrics
        ));
    }

    #[test]
    fn a_theme_change_repaints_the_labels_in_the_new_ink() {
        fn colours(shape: &egui::Shape, out: &mut Vec<(String, egui::Color32)>) {
            match shape {
                egui::Shape::Text(text) => {
                    let colour = text
                        .galley
                        .job
                        .sections
                        .first()
                        .map_or(text.fallback_color, |section| section.format.color);
                    out.push((text.galley.text().to_owned(), colour));
                }
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        colours(shape, out);
                    }
                }
                _ => {}
            }
        }

        let context = egui::Context::default();
        crate::theme::install(&context, crate::theme::Brand::CORE);
        crate::theme::apply(&context, true);
        let registry = registry();
        let mut graph = graph();
        let mut state = CanvasState::new();
        let dark = CanvasStyle::from_context(&context);
        let first = vn_ui_test::step(&context, 900.0, 600.0, |ui| {
            let _ = show(ui, &mut graph, &mut state, &registry, &dark);
        });
        assert!(first.contains("Add"), "{}", first.transcript());

        crate::theme::apply(&context, false);
        let light = CanvasStyle::from_context(&context);
        assert_ne!(light.text, dark.text);
        // The frame that changes the palette, then the frame after, when the atlas has
        // settled: the second is the one a person sees.
        let _ = vn_ui_test::step(&context, 900.0, 600.0, |ui| {
            let _ = show(ui, &mut graph, &mut state, &registry, &light);
        });
        let second = vn_ui_test::step(&context, 900.0, 600.0, |ui| {
            let _ = show(ui, &mut graph, &mut state, &registry, &light);
        });
        assert!(second.contains("Add"), "{}", second.transcript());
        let mut painted = Vec::new();
        for clipped in &second.output.as_ref().expect("output").shapes {
            colours(&clipped.shape, &mut painted);
        }
        let add = painted.iter().find(|(text, _)| text == "Add");
        assert_eq!(
            add.map(|(_, colour)| *colour),
            Some(light.text),
            "the label is repainted in the light ink: {painted:?}"
        );
    }

    #[test]
    fn copy_and_paste_duplicates_the_selection_as_one_undo() {
        let mut graph = graph();
        let registry = registry();
        let metrics = Metrics::SUITE;
        let mut state = CanvasState::new();
        state.select_all(&graph);
        assert!(state.copy_selection(&graph));
        assert!(state.paste(&mut graph, &registry, &metrics));
        assert_eq!(graph.node_count(), 4, "two nodes became four");
        assert_eq!(graph.link_count(), 2, "the internal wire was copied");
        assert_eq!(state.selection.len(), 2, "the pasted nodes are selected");

        assert!(state.undo(&mut graph).expect("undo"));
        assert_eq!(graph.node_count(), 2, "one undo removes the whole paste");
        assert_eq!(graph.link_count(), 1);
        assert_eq!(state.history.len(), 0);
    }

    #[test]
    fn duplicate_copies_the_selection_without_touching_the_clipboard() {
        let mut graph = graph();
        let registry = registry();
        let metrics = Metrics::SUITE;
        let mut state = CanvasState::new();
        let first = graph.nodes()[0].id();
        state.select_only(first);
        assert!(state.copy_selection(&graph));
        assert!(state.duplicate_selection(&mut graph, &registry, &metrics));
        assert_eq!(graph.node_count(), 3);
        assert!(state.undo(&mut graph).expect("undo"));
        assert_eq!(graph.node_count(), 2);

        // The clipboard still holds the first copy, so a paste adds it back.
        assert!(state.paste(&mut graph, &registry, &metrics));
        assert_eq!(graph.node_count(), 3);
    }

    #[test]
    fn the_canvas_measures_itself_to_a_usable_size() {
        assert_eq!(
            canvas_size_from(Vec2::new(f32::INFINITY, f32::NAN)),
            vec2(640.0, 480.0)
        );
        assert_eq!(canvas_size_from(vec2(1.0, 1.0)), vec2(64.0, 64.0));
        assert_eq!(canvas_size_from(vec2(900.0, 600.0)), vec2(900.0, 600.0));
    }
}
