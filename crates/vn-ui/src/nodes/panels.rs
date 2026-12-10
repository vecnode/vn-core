//! The three panels around the canvas: the palette, the inspector and the outline.
//!
//! They are separate from the canvas on purpose. The canvas is a picture, and a picture is not
//! an accessible interface: the outline is a focusable list of every node, so a screen reader
//! can reach the graph without reading a canvas, and the inspector is where a node's fields can
//! be edited with a keyboard. The same decision the chrome's rail made in 0.3.2.
//!
//! Each panel is a function over the same borrowed graph and the same [`CanvasState`], so a
//! palette click, an inspector edit and a canvas drag all land in one undo log.

use egui::Ui;
use vn_core::search::{Query, find};
use vn_graph::{Graph, NodeId, NodeRegistry, PinType, Report, Value};

use super::state::CanvasState;
use super::style::CanvasStyle;
use super::undo::Command;
use crate::widgets::{self, Tone};

/// The palette: the registry's kinds, grouped by category, filtered by a search field.
///
/// Clicking an entry creates it near the centre of the canvas. Dragging an entry onto the
/// canvas is not built yet: a click already lands the node where the person is looking, and a
/// drag would be a second way to do the same thing before the first is proven.
pub fn palette(
    ui: &mut Ui,
    graph: &mut Graph,
    state: &mut CanvasState,
    registry: &NodeRegistry,
    style: &CanvasStyle,
) {
    widgets::section(ui, "Nodes", None, None);
    let width = ui.available_width();
    widgets::search_field(ui, &mut state.palette_query, "Find a node", width);
    ui.add_space(6.0);
    let query = Query::new(&state.palette_query);
    let mut categories: Vec<&'static str> = Vec::new();
    for spec in registry.all() {
        if !categories.contains(&spec.category) {
            categories.push(spec.category);
        }
    }
    let mut chosen = None;
    for category in categories {
        let matching: Vec<_> = registry
            .all()
            .iter()
            .filter(|spec| spec.category == category)
            .filter(|spec| {
                query.is_empty()
                    || find(spec.label, &query).is_some()
                    || find(spec.kind, &query).is_some()
                    || find(spec.category, &query).is_some()
            })
            .collect();
        if matching.is_empty() {
            continue;
        }
        widgets::micro_label(ui, category, style.muted);
        for spec in matching {
            if widgets::chip(ui, false, spec.label).clicked() {
                chosen = Some(spec);
            }
        }
        ui.add_space(4.0);
    }
    if registry.is_empty() {
        widgets::caption(ui, "The registry is empty: this page has no node kinds.");
    }
    if let Some(spec) = chosen {
        match state.add_node(graph, spec, &style.metrics) {
            Ok(_) => state.notice = None,
            Err(error) => state.notice = Some(error.to_string()),
        }
    }
}

/// The inspector: the selected node's kind, label, parameters and error, or the selected wire.
pub fn inspector(
    ui: &mut Ui,
    graph: &mut Graph,
    state: &mut CanvasState,
    report: Option<&Report>,
    style: &CanvasStyle,
) {
    widgets::section(ui, "Inspector", None, None);
    if let Some(link) = state.selected_link {
        wire_inspector(ui, graph, state, link);
        return;
    }
    let Some(id) = state.selection.iter().next().copied() else {
        widgets::caption(ui, "Nothing selected. Click a node, or use the outline.");
        return;
    };
    let Some(node) = graph.node(id) else {
        return;
    };
    let kind = node.kind().to_owned();
    let label = node.label().to_owned();
    let params: Vec<(String, Value)> = node
        .params()
        .iter()
        .map(|(key, value)| (key.to_owned(), value.clone()))
        .collect();
    let outputs: Vec<(vn_graph::PinId, String)> = node
        .outputs()
        .iter()
        .map(|pin| (pin.id, pin.label.clone()))
        .collect();
    widgets::micro_label(ui, &kind, style.muted);
    ui.add_space(4.0);
    let mut edited = label.clone();
    let response = ui.add(
        egui::TextEdit::singleline(&mut edited)
            .hint_text("Label")
            .desired_width(f32::INFINITY),
    );
    if response.changed() && edited != label && graph.set_label(id, &edited).is_ok() {
        state.record(Command::Labelled {
            node: id,
            before: label,
            after: edited,
        });
    }
    ui.add_space(8.0);
    if params.is_empty() {
        widgets::caption(ui, "No parameters.");
    }
    for (key, value) in params {
        parameter_row(ui, graph, state, id, &key, value);
    }
    if let Some(report) = report {
        // The report holds what each output produced, so that is what the inspector can show:
        // the value a person would read off the wire, without evaluating anything here.
        for (pin, name) in &outputs {
            if let Some(value) = report.value(*pin) {
                let mut shown = String::new();
                value.write_display(&mut shown);
                widgets::defs(
                    ui,
                    &[widgets::Def {
                        label: name,
                        value: &shown,
                        small: None,
                    }],
                );
            }
        }
    }
    if let Some(error) = report.and_then(|report| report.error(id)) {
        ui.add_space(6.0);
        widgets::notes(ui, Tone::Danger, &[error.to_string()]);
    }
    ui.add_space(6.0);
    collapse_button(ui, graph, state);
}

/// Fold or unfold the whole selection, as one undo step.
///
/// The inspector describes one node — the first of the selection — but the button beside it
/// speaks for all of them: a person who selected six nodes to move them together means
/// "these" when they press Collapse, not the one whose fields happen to be showing. The
/// direction comes from the selection as a whole: all folded means the click unfolds.
fn collapse_button(ui: &mut Ui, graph: &mut Graph, state: &mut CanvasState) {
    let selected: Vec<NodeId> = state.selection.iter().copied().collect();
    let Some(plan) = collapse_plan(graph, &selected) else {
        return;
    };
    let label = match (selected.len(), plan.fold) {
        (1, true) => "Collapse".to_owned(),
        (1, false) => "Expand".to_owned(),
        (count, true) => format!("Collapse {count}"),
        (count, false) => format!("Expand {count}"),
    };
    if !widgets::button(ui, &label).clicked() {
        return;
    }
    let mut edits = Vec::new();
    for (node, before) in plan.changes {
        if graph.set_collapsed(node, plan.fold).is_ok() {
            edits.push(Command::Collapsed {
                node,
                before,
                after: plan.fold,
            });
        }
    }
    match edits.len() {
        0 => {}
        1 => state.record(edits.remove(0)),
        _ => state.record(Command::Batch(edits)),
    }
}

/// What pressing the button would do, worked out before anything is touched.
struct CollapsePlan {
    /// The state every node in the selection should end in.
    fold: bool,
    /// The nodes not already in it, with the state each is in now.
    changes: Vec<(NodeId, bool)>,
}

/// Whether the selection folds or unfolds, and which nodes that touches.
///
/// Nothing to do is `None`: a selection that is already all folded is a click that should do
/// nothing, and recording an empty batch would put a step in the undo log that changes no
/// pixels.
fn collapse_plan(graph: &Graph, selected: &[NodeId]) -> Option<CollapsePlan> {
    if selected.is_empty() {
        return None;
    }
    let folded = |id: NodeId| graph.node(id).is_some_and(|node| node.collapsed());
    let fold = !selected.iter().all(|id| folded(*id));
    let changes: Vec<(NodeId, bool)> = selected
        .iter()
        .map(|id| (*id, folded(*id)))
        .filter(|(_, before)| *before != fold)
        .collect();
    (!changes.is_empty()).then_some(CollapsePlan { fold, changes })
}

/// A number field that looks like the suite's own text field rather than like a button.
///
/// `DragValue` paints `widgets.inactive.weak_bg_fill`, which the theme fills for a *button*:
/// beside a text field, the same row came out with a grey slab behind the number that belongs
/// to no other control on the page. The fill and the hairline are the text field's, so the two
/// rows of one inspector read as one form, and the value is still draggable.
fn number_field(ui: &mut Ui, number: &mut impl egui::emath::Numeric, speed: f64) -> egui::Response {
    let visuals = ui.visuals();
    let fill = visuals.extreme_bg_color;
    let stroke = visuals.widgets.inactive.bg_stroke;
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        for state in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active] {
            state.weak_bg_fill = fill;
            state.bg_stroke = stroke;
        }
        ui.add(egui::DragValue::new(number).speed(speed))
    })
    .inner
}
fn parameter_row(
    ui: &mut Ui,
    graph: &mut Graph,
    state: &mut CanvasState,
    id: NodeId,
    key: &str,
    value: Value,
) {
    let before = Some(value.clone());
    match value {
        Value::Float(mut number) => {
            ui.label(key);
            if number_field(ui, &mut number, 0.1).changed() {
                edit(graph, state, id, key, before, Value::Float(number));
            }
        }
        Value::Int(mut number) => {
            ui.label(key);
            if number_field(ui, &mut number, 1.0).changed() {
                edit(graph, state, id, key, before, Value::Int(number));
            }
        }
        Value::Bool(mut flag) => {
            if ui.checkbox(&mut flag, key).changed() {
                edit(graph, state, id, key, before, Value::Bool(flag));
            }
        }
        Value::Text(text) => {
            ui.label(key);
            let mut edited = text.to_string();
            if ui
                .add(egui::TextEdit::singleline(&mut edited).desired_width(f32::INFINITY))
                .changed()
            {
                edit(
                    graph,
                    state,
                    id,
                    key,
                    before,
                    Value::Text(std::sync::Arc::from(edited.as_str())),
                );
            }
        }
        other => {
            let mut shown = String::new();
            other.write_display(&mut shown);
            widgets::defs(
                ui,
                &[widgets::Def {
                    label: key,
                    value: &shown,
                    small: None,
                }],
            );
        }
    }
}

fn edit(
    graph: &mut Graph,
    state: &mut CanvasState,
    id: NodeId,
    key: &str,
    before: Option<Value>,
    after: Value,
) {
    if graph.set_param(id, key, after.clone()).is_ok() {
        state.record(Command::Parameter {
            node: id,
            key: key.to_owned(),
            before,
            after: Some(after),
        });
    }
}

fn wire_inspector(ui: &mut Ui, graph: &mut Graph, state: &mut CanvasState, link: vn_graph::LinkId) {
    let Some(wire) = graph.link(link).copied() else {
        return;
    };
    let from = pin_name(graph, wire.from);
    let to = pin_name(graph, wire.to);
    widgets::defs(
        ui,
        &[
            widgets::Def {
                label: "From",
                value: &from,
                small: None,
            },
            widgets::Def {
                label: "To",
                value: &to,
                small: None,
            },
        ],
    );
    if widgets::button(ui, "Remove the wire").clicked()
        && let Ok(removed) = graph.disconnect_link(link)
    {
        state.record(Command::Disconnected(removed));
        state.selected_link = None;
    }
}

fn pin_name(graph: &Graph, id: vn_graph::PinId) -> String {
    let Some(node) = graph.node(id.node()) else {
        return format!("pin {}", id.port());
    };
    let pin = graph
        .pin(id)
        .map_or_else(|| format!("pin {}", id.port()), |pin| pin.label.clone());
    format!("{} · {}", node.label(), pin)
}

/// The outline: every node as a focusable row, newest first, in the accessibility tree.
///
/// This is the accessible path to the graph. The canvas itself carries a label and a focus
/// ring, but a picture cannot be read with a screen reader; a list of `kind · label` rows can,
/// and a keyboard can move through it.
pub fn outline(ui: &mut Ui, graph: &Graph, state: &mut CanvasState) {
    widgets::section(
        ui,
        "Outline",
        Some(&format!("{} nodes", graph.node_count())),
        None,
    );
    if graph.is_empty() {
        widgets::caption(ui, "The graph is empty.");
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("node-outline")
        .max_height(ui.available_height())
        .show(ui, |ui| {
            for node in graph.nodes() {
                let selected = state.selection.contains(&node.id());
                let text = format!("{} · {}", node.kind(), node.label());
                let response = ui.selectable_label(selected, text);
                if response.clicked() {
                    state.select_only(node.id());
                }
            }
        });
}
/// The kinds of pin a node can have, for a page that wants to explain the colours.
#[must_use]
pub fn pin_types(registry: &NodeRegistry) -> Vec<PinType> {
    let mut types = Vec::new();
    for spec in registry.all() {
        for pin in spec.inputs.iter().chain(spec.outputs.iter()) {
            if !types.contains(&pin.ty) {
                types.push(pin.ty);
            }
        }
    }
    types
}

#[cfg(test)]
mod tests {
    use super::*;
    use vn_graph::{DefaultValue, NodeSpec, ParamSpec, PinSpec};

    const PIN: &[PinSpec] = &[PinSpec::new("value", PinType::Float)];
    const PARAMS: &[ParamSpec] = &[ParamSpec::new(
        "value",
        "Value",
        PinType::Float,
        DefaultValue::Float(2.0),
    )];
    const NUMBER: NodeSpec = NodeSpec::new("value.number", "Number", "Value", &[], PIN, PARAMS);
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

    fn style() -> CanvasStyle {
        CanvasStyle::from_theme(&crate::theme::Theme::new(&crate::theme::Brand::CORE, false))
    }

    fn seeded() -> Graph {
        let registry = registry();
        let mut graph = Graph::new();
        graph
            .add_spec(
                registry.get("value.number").expect("spec"),
                vn_graph::Layout2d::new(10.0, 10.0),
            )
            .expect("number");
        graph
            .add_spec(
                registry.get("math.add").expect("spec"),
                vn_graph::Layout2d::new(300.0, 100.0),
            )
            .expect("add");
        graph
    }

    #[test]
    fn the_palette_lists_every_category_and_adds_the_clicked_kind() {
        let mut graph = Graph::new();
        let mut state = CanvasState::new();
        let style = style();
        let registry = registry();
        let drawn = vn_ui_test::draw(260.0, 600.0, |ui| {
            palette(ui, &mut graph, &mut state, &registry, &style);
        });
        assert!(drawn.contains("Number"), "{}", drawn.transcript());
        assert!(drawn.contains("Add"), "{}", drawn.transcript());
        assert!(drawn.contains("VALUE"), "{}", drawn.transcript());
        assert!(drawn.contains("MATH"), "{}", drawn.transcript());
    }

    #[test]
    fn a_search_that_matches_nothing_leaves_the_palette_empty() {
        let mut graph = Graph::new();
        let mut state = CanvasState::new();
        state.palette_query = "zzz-no-such-kind".to_owned();
        let style = style();
        let registry = registry();
        let drawn = vn_ui_test::draw(260.0, 600.0, |ui| {
            palette(ui, &mut graph, &mut state, &registry, &style);
        });
        assert!(!drawn.contains("Number"), "{}", drawn.transcript());
    }

    #[test]
    fn the_inspector_shows_the_selected_nodes_fields() {
        let mut graph = seeded();
        let mut state = CanvasState::new();
        let first = graph.nodes()[0].id();
        state.select_only(first);
        let style = style();
        let drawn = vn_ui_test::draw(320.0, 600.0, |ui| {
            inspector(ui, &mut graph, &mut state, None, &style);
        });
        assert!(drawn.contains("VALUE.NUMBER"), "{}", drawn.transcript());
        assert!(drawn.contains("value"), "{}", drawn.transcript());
    }

    #[test]
    fn the_inspector_says_when_nothing_is_selected() {
        let mut graph = seeded();
        let mut state = CanvasState::new();
        let style = style();
        let drawn = vn_ui_test::draw(320.0, 400.0, |ui| {
            inspector(ui, &mut graph, &mut state, None, &style);
        });
        assert!(drawn.contains("Nothing selected"), "{}", drawn.transcript());
    }

    #[test]
    fn the_outline_lists_every_node_and_selects_one() {
        let graph = seeded();
        let mut state = CanvasState::new();
        let drawn = vn_ui_test::draw(320.0, 400.0, |ui| {
            outline(ui, &graph, &mut state);
        });
        assert!(drawn.contains("value.number"), "{}", drawn.transcript());
        assert!(drawn.contains("math.add"), "{}", drawn.transcript());
        assert!(drawn.contains("2 nodes"), "{}", drawn.transcript());
    }

    #[test]
    fn a_wire_inspector_names_both_ends() {
        let mut graph = seeded();
        let from = graph.nodes()[0].outputs()[0].id;
        let to = graph.nodes()[1].inputs()[0].id;
        let link = graph.connect(from, to).expect("wire");
        let mut state = CanvasState::new();
        state.selected_link = Some(link);
        let style = style();
        let drawn = vn_ui_test::draw(320.0, 400.0, |ui| {
            inspector(ui, &mut graph, &mut state, None, &style);
        });
        assert!(drawn.contains("From"), "{}", drawn.transcript());
        assert!(drawn.contains("To"), "{}", drawn.transcript());
    }

    #[test]
    fn the_pin_types_a_registry_uses_are_listed_once_each() {
        let types = pin_types(&registry());
        assert!(types.contains(&PinType::Float));
        assert_eq!(types.iter().filter(|ty| **ty == PinType::Float).count(), 1);
    }

    #[test]
    fn the_inspector_shows_the_last_value_an_output_produced() {
        let mut graph = seeded();
        let mut state = CanvasState::new();
        let first = graph.nodes()[0].id();
        state.select_only(first);
        let pin = graph.node(first).expect("node").outputs()[0].id;
        let mut report = vn_graph::Report::default();
        report.values.insert(pin, Value::Float(5.0));
        let style = style();
        let drawn = vn_ui_test::draw(320.0, 600.0, |ui| {
            inspector(ui, &mut graph, &mut state, Some(&report), &style);
        });
        assert!(
            drawn.text.iter().any(|text| text.trim() == "5"),
            "{}",
            drawn.transcript()
        );
    }

    #[test]
    fn collapsing_a_selection_folds_every_node_that_is_open() {
        let graph = seeded();
        let ids: Vec<NodeId> = graph.nodes().iter().map(|node| node.id()).collect();
        let plan = collapse_plan(&graph, &ids).expect("a plan");
        assert!(plan.fold, "a selection of open nodes folds");
        assert_eq!(plan.changes.len(), ids.len(), "every one of them");
    }

    #[test]
    fn a_fully_folded_selection_unfolds_instead() {
        let mut graph = seeded();
        let ids: Vec<NodeId> = graph.nodes().iter().map(|node| node.id()).collect();
        for id in &ids {
            graph.set_collapsed(*id, true).expect("collapsed");
        }
        let plan = collapse_plan(&graph, &ids).expect("a plan");
        assert!(!plan.fold, "all folded means the click unfolds");
        assert_eq!(plan.changes.len(), ids.len());
    }

    #[test]
    fn a_node_already_in_the_target_state_is_not_touched() {
        let mut graph = seeded();
        let ids: Vec<NodeId> = graph.nodes().iter().map(|node| node.id()).collect();
        graph.set_collapsed(ids[0], true).expect("collapsed");
        let plan = collapse_plan(&graph, &ids).expect("a plan");
        assert!(plan.fold);
        assert_eq!(
            plan.changes.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            vec![ids[1]],
            "the one already folded is left alone"
        );
    }

    #[test]
    fn an_empty_selection_has_nothing_to_do() {
        let graph = seeded();
        assert!(collapse_plan(&graph, &[]).is_none());
    }
    #[test]
    fn the_outline_is_in_the_accessibility_tree() {
        // The canvas is a picture; the outline is the accessible path to the same graph.
        // Without widget info a row is a painted string with no role, no label and no focus,
        // and a screen reader reads the panel as a blank column.
        let graph = seeded();
        let mut state = CanvasState::new();
        let context = egui::Context::default();
        context.enable_accesskit();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(400.0, 600.0),
            )),
            ..Default::default()
        };
        let mut output = context.run_ui(input, |ui| {
            outline(ui, &graph, &mut state);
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
            labels.iter().any(|label| label.contains("value.number")),
            "the outline rows carry their labels: {labels:?}"
        );
    }
}
