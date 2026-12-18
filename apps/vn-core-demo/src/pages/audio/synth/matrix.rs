//! The modulation matrix: route candidates, source/target option lists, route depth
//! editing, queued menu actions and the matrix card itself.

use egui::{RichText, Ui};

use vn_audio::{
    MODULATION_PARAMETERS, ModulationRoute, ModulationSource, ModulationSourceKind, ModulationTarget,
    ModulationTargetKind, ParameterId, RouteFeatures, validate_voice_routes,
};

use crate::audio::{AudioUi, SYNTH_ROUTE_LIMIT, SYNTH_SHARED_LFOS, SynthRoute};
use crate::theme;
use crate::widgets::{self, ButtonKind};
use vn_ui::audio::{ModMatrixRow, ModMatrixView, ModulationMenuAction, ModulationSlider};

use super::*;

pub(crate) fn route_source_label(route: &SynthRoute) -> &str {
    route
        .source_enum()
        .map_or(route.source.as_str(), |source| source.label())
}

pub(crate) fn route_target_label(route: &SynthRoute) -> &str {
    route
        .target_enum()
        .map_or(route.target.as_str(), |target| target.label())
}

pub(crate) fn route_source_options_for_target(target: Option<ModulationTarget>) -> Vec<(String, String)> {
    let shared = target.is_some_and(|target| target.kind() == ModulationTargetKind::Shared);
    ModulationSource::ALL
        .iter()
        .filter(|source| !shared || source.kind() == ModulationSourceKind::Mono)
        .map(|source| (source.key().to_owned(), source.label().to_owned()))
        .collect()
}

pub(crate) fn route_target_options(source: Option<ModulationSource>) -> Vec<(String, String)> {
    let monophonic = source.is_none_or(|source| source.kind() == ModulationSourceKind::Mono);
    ModulationTarget::ALL
        .iter()
        .filter(|target| monophonic || target.kind() == ModulationTargetKind::Voice)
        .map(|target| (target.key().to_owned(), target.label().to_owned()))
        .collect()
}

pub(crate) fn route_depth_scale(route: &SynthRoute) -> Option<String> {
    let target = route.target_enum()?;
    let unit = if target.unit().is_empty() {
        "gain"
    } else {
        target.unit()
    };
    let full_scale = target.full_scale();
    let number = if (full_scale - full_scale.round()).abs() < 1e-9 {
        format!("{full_scale:.0}")
    } else if full_scale.abs() < 10.0 {
        format!("{full_scale:.2}")
    } else {
        format!("{full_scale:.1}")
    };
    Some(format!("±{number} {unit}"))
}

pub(crate) fn route_features() -> RouteFeatures {
    RouteFeatures {
        shared_lfos: SYNTH_SHARED_LFOS,
        filter_envelope: true,
        mod_envelope: true,
        poly_lfo: true,
        step_sequencer: true,
        effects: true,
    }
}

pub(crate) fn new_route_candidate(routes: &[SynthRoute]) -> Option<SynthRoute> {
    let mut existing = routes
        .iter()
        .map(SynthRoute::engine_route)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    let features = route_features();
    for source in ModulationSource::ALL {
        for target in ModulationTarget::ALL {
            existing.push(ModulationRoute {
                source,
                target,
                depth: 0.0,
            });
            let valid = validate_voice_routes(&existing, features).is_ok();
            existing.pop();
            if valid {
                return Some(SynthRoute::new(source, target, 0.0));
            }
        }
    }
    None
}

pub(crate) fn can_add_route(
    routes: &[SynthRoute],
    source: ModulationSource,
    target: ModulationTarget,
) -> bool {
    let Ok(existing) = routes
        .iter()
        .map(SynthRoute::engine_route)
        .collect::<Result<Vec<_>, _>>()
    else {
        return false;
    };
    let mut existing = existing;
    existing.push(ModulationRoute {
        source,
        target,
        depth: 0.0,
    });
    validate_voice_routes(&existing, route_features()).is_ok()
}

/// The depth a per-control connection starts at before the user drags it.
pub(crate) const MOD_CONNECT_DEPTH: f64 = 0.5;

pub(crate) fn modulation_source_label(label: &str) -> Option<ModulationSource> {
    ModulationSource::ALL
        .iter()
        .copied()
        .find(|source| source.label() == label)
}

/// Apply the modulation actions a per-control menu or modulation drag queued this frame.
///
/// The widget only names a source and target; this is where the page validates the route,
/// starts a connection at [`MOD_CONNECT_DEPTH`], adjusts an existing depth or removes a route.
/// A route-shape change rebuilds and installs the plan exactly as the matrix editor does, and
/// a depth-only change stays on the live parameter rail.
pub(crate) fn apply_modulation_menu_actions(ui: &Ui, audio: &mut AudioUi) -> bool {
    let actions = vn_ui::audio::take_modulation_menu_actions(ui.ctx());
    apply_modulation_actions(audio, actions)
}

/// Apply already-collected per-control modulation actions to the Synth routes.
pub(crate) fn apply_modulation_actions(audio: &mut AudioUi, actions: Vec<ModulationMenuAction>) -> bool {
    if actions.is_empty() {
        return false;
    }
    let mut routes = audio.synth.routes.clone();
    let mut structural = false;
    let mut depth_changed = false;
    let mut refusal = None;
    for action in actions {
        match action {
            ModulationMenuAction::Connect { target, source } => {
                let Some(source) = modulation_source_label(&source) else {
                    continue;
                };
                if routes
                    .iter()
                    .any(|route| route.source_enum() == Some(source) && route.target_enum() == Some(target))
                {
                    continue;
                }
                if routes.len() >= SYNTH_ROUTE_LIMIT || !can_add_route(&routes, source, target) {
                    refusal = Some(format!(
                        "cannot add a modulation route from {} to {}",
                        source.label(),
                        target.label()
                    ));
                    continue;
                }
                routes.push(SynthRoute::new(source, target, MOD_CONNECT_DEPTH));
                structural = true;
            }
            ModulationMenuAction::Disconnect { target, source } => {
                let Some(source) = modulation_source_label(&source) else {
                    continue;
                };
                let before = routes.len();
                routes.retain(|route| {
                    !(route.source_enum() == Some(source) && route.target_enum() == Some(target))
                });
                if routes.len() != before {
                    structural = true;
                }
            }
            ModulationMenuAction::DisconnectAll { target } => {
                let before = routes.len();
                routes.retain(|route| route.target_enum() != Some(target));
                if routes.len() != before {
                    structural = true;
                }
            }
            ModulationMenuAction::Adjust {
                target,
                source,
                delta,
            } => {
                let Some(source) = modulation_source_label(&source) else {
                    continue;
                };
                let delta = if delta.is_finite() { delta } else { 0.0 };
                if let Some(route) = routes
                    .iter_mut()
                    .find(|route| route.source_enum() == Some(source) && route.target_enum() == Some(target))
                {
                    let next = (route.depth + delta).clamp(-1.0, 1.0);
                    if (next - route.depth).abs() > 1e-12 {
                        route.depth = next;
                        depth_changed = true;
                    }
                } else if routes.len() < SYNTH_ROUTE_LIMIT && can_add_route(&routes, source, target) {
                    routes.push(SynthRoute::new(
                        source,
                        target,
                        (MOD_CONNECT_DEPTH + delta).clamp(-1.0, 1.0),
                    ));
                    structural = true;
                } else {
                    refusal = Some(format!(
                        "cannot add a modulation route from {} to {}",
                        source.label(),
                        target.label()
                    ));
                }
            }
            ModulationMenuAction::LearnMidi { target } => {
                audio.midi_learn_target = Some(target);
                audio.midi_notice = Some(format!(
                    "MIDI learn armed for {}; move a controller.",
                    target.label()
                ));
            }
        }
    }
    if let Some(refusal) = refusal {
        audio.synth_error = Some(refusal);
    }
    let sounding = audio.synth_active() && audio.synth.allocator.active_voices() > 0;
    if structural {
        match audio.apply_synth_routes(routes) {
            Ok(()) => {
                if sounding {
                    audio.patch_notice =
                        Some("Voice graph reloaded; sounding notes were released.".to_owned());
                }
                audio.synth_error = None;
                true
            }
            Err(error) => {
                audio.synth_error = Some(error);
                false
            }
        }
    } else if depth_changed {
        audio.synth.routes = routes;
        true
    } else {
        false
    }
}

/// The matrix row index for a route: voice routes and shared routes each have their own
/// parameter table, so a route's depth parameter is its position among routes of the same kind.
pub(crate) fn route_depth_row(routes: &[SynthRoute], index: usize) -> usize {
    let Some(route) = routes.get(index) else {
        return 0;
    };
    let kind = route
        .target_enum()
        .map_or(ModulationTargetKind::Voice, ModulationTarget::kind);
    routes[..index]
        .iter()
        .filter(|candidate| {
            candidate
                .target_enum()
                .map_or(ModulationTargetKind::Voice, ModulationTarget::kind)
                == kind
        })
        .count()
        .min(MODULATION_PARAMETERS.len().saturating_sub(1))
}

pub(crate) fn synth_matrix_card(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
    let mut structural: Option<Vec<SynthRoute>> = None;
    let mut depth_changed = false;
    synth_card(ui, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(
            ui,
            "Modulation matrix",
            "live depth · signed",
            "Selecting a source in Extra modulation turns this card into its modulation manager: \
             every destination that source reaches is listed with a signed depth strip, the add \
             menu offers the valid free destinations, and every destination control elsewhere on \
             the page paints a translucent highlight behind it. With no source selected the full \
             route editor lists source, target, depth and Overlay. Depth changes are live; a \
             changed source or target, an added row or a removed row prepares a new plan and \
             installs it at the next block boundary. The list is capped at 32 voice routes and 16 \
             shared routes, with one route per source/target pair. An envelope cannot be both a \
             route source and one of its own time targets, and a shared LFO that is a shared-matrix \
             source cannot also be a shared target. The row-one Amp gain route is the amplitude \
             law, so removing it silences the patch unless another route drives Amp gain. The \
             amplitude envelope is a route source at its control level, and it cannot drive its own \
             time targets.",
        );
        let synth = &mut audio.synth;
        let palette = theme::palette(ui.ctx());
        let selected = synth.selected_mod_source;
        ui.add_space(4.0);
        let current_routes = synth.routes.clone();
        {
            let rows: Vec<ModMatrixRow<'_>> = current_routes
                .iter()
                .map(|route| {
                    let source = route_source_label(route);
                    ModMatrixRow {
                        source,
                        destination: route_target_label(route),
                        depth: route.depth,
                        highlighted: selected.is_some_and(|name| name == source),
                    }
                })
                .collect();
            ModMatrixView::new(&rows).show(ui);
        }
        ui.add_space(4.0);
        let mut routes = current_routes;
        let mut routes_changed = false;
        let mut routes_edited = false;
        let mut remove = None;
        let mut remove_target: Option<String> = None;
        let mut overlay_target: Option<String> = None;
        let mut add_target: Option<(ModulationSource, ModulationTarget)> = None;
        let manager_source = selected.and_then(|label| {
            ModulationSource::ALL
                .iter()
                .copied()
                .find(|source| source.label() == label)
        });
        let depth_rows: Vec<usize> = (0..routes.len())
            .map(|index| route_depth_row(&routes, index))
            .collect();
        let show_editor = manager_source.is_some() || synth.routes_editor_open;
        if show_editor {
            egui::ScrollArea::vertical()
                .max_height(220.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if let Some(source) = manager_source {
                        ui.label(
                            RichText::new(format!("Modulation manager · {}", source.label()))
                                .size(9.5)
                                .color(palette.accent_2),
                        );
                        let mut shown = 0;
                        for index in 0..routes.len() {
                            if routes[index].source_enum() != Some(source) {
                                continue;
                            }
                            shown += 1;
                            let target_name = route_target_label(&routes[index]).to_owned();
                            let target_key = routes[index].target.clone();
                            let scale = route_depth_scale(&routes[index]);
                            let row = depth_rows[index];
                            ui.horizontal(|ui| {
                                micro_label(ui, &format!("{:02}", index + 1), palette.text_4);
                                ui.label(RichText::new(target_name).size(9.5).color(palette.warn));
                                if ui
                                    .selectable_label(
                                        synth.selected_mod_target.as_deref() == Some(target_key.as_str()),
                                        "Overlay",
                                    )
                                    .on_hover_text("Show every route to this destination")
                                    .clicked()
                                {
                                    overlay_target = Some(target_key.clone());
                                }
                            });
                            ui.horizontal(|ui| {
                                if let Some(description) =
                                    descriptor(MODULATION_PARAMETERS, ParameterId::new(row as u16))
                                    && ModulationSlider::from_descriptor(
                                        description,
                                        &mut routes[index].depth,
                                    )
                                    .label("Depth")
                                    .width(110.0)
                                    .show(ui)
                                {
                                    routes_edited = true;
                                }
                                if widgets::button_with(ui, ButtonKind::Ghost, None, "Remove", true).clicked()
                                {
                                    remove = Some(index);
                                }
                                if let Some(scale) = scale {
                                    caption(ui, &scale);
                                }
                            });
                        }
                        if shown == 0 {
                            caption(
                                ui,
                                "No destinations yet; add one below and its control will highlight.",
                            );
                        }
                        ui.add_space(2.0);
                        let cannot_add = routes.len() >= SYNTH_ROUTE_LIMIT;
                        ui.horizontal(|ui| {
                            widgets::menu_button(
                                ui,
                                RichText::new("Add destination").size(9.5).color(palette.text_2),
                                |ui| {
                                    let existing_targets: Vec<ModulationTarget> = routes
                                        .iter()
                                        .filter(|route| route.source_enum() == Some(source))
                                        .filter_map(SynthRoute::target_enum)
                                        .collect();
                                    let mut offered = false;
                                    for (key, label) in route_target_options(Some(source)) {
                                        let Some(target) = ModulationTarget::from_key(&key) else {
                                            continue;
                                        };
                                        if existing_targets.contains(&target)
                                            || cannot_add
                                            || !can_add_route(&routes, source, target)
                                        {
                                            continue;
                                        }
                                        offered = true;
                                        if ui.button(label).clicked() {
                                            add_target = Some((source, target));
                                            ui.close();
                                        }
                                    }
                                    if !offered {
                                        ui.label("No free destination for this source.");
                                    }
                                },
                            );
                            caption(ui, "Destination controls highlight with their route depth.");
                        });
                    } else {
                        for (index, route) in routes.iter_mut().enumerate() {
                            let source_options = route_source_options_for_target(route.target_enum());
                            let mut source = route.source.clone();
                            let mut target = route.target.clone();
                            ui.horizontal(|ui| {
                                micro_label(ui, &format!("{:02}", index + 1), palette.text_4);
                                let source_changed = compact_dropdown(
                                    ui,
                                    ("synth-route-source", index),
                                    &mut source,
                                    &source_options,
                                    104.0,
                                );
                                let target_options =
                                    route_target_options(ModulationSource::from_key(&source));
                                if source_changed {
                                    route.source = source;
                                    routes_changed = true;
                                }
                                if compact_dropdown(
                                    ui,
                                    ("synth-route-target", index),
                                    &mut target,
                                    &target_options,
                                    122.0,
                                ) {
                                    route.target = target;
                                    routes_changed = true;
                                }
                                if ui
                                    .selectable_label(
                                        synth.selected_mod_target.as_deref() == Some(route.target.as_str()),
                                        "Overlay",
                                    )
                                    .on_hover_text("Show every route to this destination")
                                    .clicked()
                                {
                                    overlay_target = Some(route.target.clone());
                                }
                            });
                            ui.horizontal(|ui| {
                                let row = depth_rows[index];
                                if let Some(description) =
                                    descriptor(MODULATION_PARAMETERS, ParameterId::new(row as u16))
                                    && ModulationSlider::from_descriptor(description, &mut route.depth)
                                        .label("Depth")
                                        .width(110.0)
                                        .show(ui)
                                {
                                    routes_edited = true;
                                }
                                if widgets::button_with(ui, ButtonKind::Ghost, None, "Remove", true).clicked()
                                {
                                    remove = Some(index);
                                }
                                let target_name = route_target_label(route).to_owned();
                                let target_key = route.target.clone();
                                compact_menu_button(ui, "…", |ui| {
                                    if ui.button(format!("Remove all routes to {target_name}")).clicked() {
                                        remove_target = Some(target_key.clone());
                                        ui.close();
                                    }
                                });
                                if let Some(scale) = route_depth_scale(route) {
                                    caption(ui, &scale);
                                }
                            });
                        }
                    }
                });
        } else {
            ui.horizontal(|ui| {
                if widgets::button(ui, "Edit routes").clicked() {
                    synth.routes_editor_open = true;
                }
                ui.add(
                    egui::Label::new(
                        RichText::new("Open to add, remove or change routes.")
                            .size(9.0)
                            .color(palette.text_3),
                    )
                    .truncate(),
                )
                .on_hover_text("Open the route editor to add, remove or change routes.");
            });
        }
        if let Some(target) = overlay_target {
            synth.selected_mod_target = Some(target);
        }
        if let Some((source, target)) = add_target
            && routes.len() < SYNTH_ROUTE_LIMIT
        {
            routes.push(SynthRoute::new(source, target, 0.0));
            routes_changed = true;
        }
        if let Some(index) = remove {
            routes.remove(index);
            routes_changed = true;
        }
        if let Some(target) = remove_target {
            routes.retain(|route| route.target != target);
            routes_changed = true;
        }
        ui.horizontal(|ui| {
            if manager_source.is_none() {
                if synth.routes_editor_open && widgets::button(ui, "Hide editor").clicked() {
                    synth.routes_editor_open = false;
                }
                let full = routes.len() >= SYNTH_ROUTE_LIMIT;
                if widgets::button(ui, "Add route").clicked()
                    && !full
                    && let Some(route) = new_route_candidate(&routes)
                {
                    routes.push(route);
                    routes_changed = true;
                }
            }
            caption(ui, &format!("{}/{} routes", routes.len(), SYNTH_ROUTE_LIMIT));
        });
        if routes_changed {
            structural = Some(routes);
        } else if routes_edited {
            synth.routes = routes;
            depth_changed = true;
        }
        if let Some(selected) = synth.selected_mod_source {
            caption(ui, &format!("Highlighted source: {selected}."));
        }
        ui.add_space(2.0);
    });
    if let Some(routes) = structural {
        let sounding = audio.synth_active() && audio.synth.allocator.active_voices() > 0;
        match audio.apply_synth_routes(routes) {
            Ok(()) => {
                if sounding {
                    audio.patch_notice =
                        Some("Voice graph reloaded; sounding notes were released.".to_owned());
                }
                *changed = true;
            }
            Err(error) => audio.synth_error = Some(error),
        }
    } else if depth_changed {
        *changed = true;
    }
}
