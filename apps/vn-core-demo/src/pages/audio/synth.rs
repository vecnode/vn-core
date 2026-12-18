//! The Synth tab's shell: the band, signal rail, modulation monitor, overlay, columns,
//! voice analysis and the bottom row. The individual instrument sections live in the
//! `synth/` submodules beside this file.

use egui::{RichText, Ui};

use vn_audio::{FILTER_TYPE, Filter, ModulationTarget, OscWaveform, VoicePhase};

use crate::action::Action;
use crate::audio::{AudioUi, SYNTH_VOICES, SignalStage, SynthRoute, SynthUi, SynthView};
use crate::icons::{self, Icon};
use crate::theme;
use crate::widgets::{self};
use vn_ui::audio::{
    ModSourceButton, ModulationOverlay, ModulationOverlayRow, WaveView, parameter_value_text,
};

use super::*;
mod effects;
mod envelopes;
mod filter;
mod matrix;
mod modulation;
mod oscillators;
mod performance;

pub(super) use effects::*;
pub(super) use envelopes::*;
pub(super) use filter::*;
pub(super) use matrix::*;
pub(super) use modulation::*;
pub(super) use oscillators::*;
pub(super) use performance::*;

/// The Helm-shaped surface over the polyphonic voice graph.
///
/// The oscillator, envelope, filter, LFO, matrix, effects, step-sequencer and arpeggiator
/// controls write real targets or scheduled notes on the active Synth graph. The keyboard either
/// feeds the fixed-capacity allocator directly or holds notes for the arpeggiator.
pub(crate) fn synth_tab(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>) {
    let sample_rate = audio
        .handle
        .as_ref()
        .map_or(audio.sample_rate, |handle| handle.info().sample_rate);
    let meter = audio.meter_reading();
    let mut changed = synth_instrument_bar(ui, audio, actions, meter);
    if let Some(error) = audio.synth_error.clone() {
        caption(ui, &format!("Synth graph: {error}"));
    }
    ui.add_space(4.0);
    synth_signal_rail(ui, audio);
    ui.add_space(4.0);
    // The instrument bar stays fixed like the mockup; only the instrument surface scrolls.
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .id_salt("audio-synth-body")
        .show(ui, |ui| {
            let width = ui.available_width();
            match audio.synth_view {
                SynthView::Board => {
                    // The actual Helm board starts with the three 2-column groups; the shell rail
                    // leaves a typical desktop window just over 1,050 px of content, so the older
                    // fallback should not engage until the Helm-shaped board genuinely no longer fits.
                    if width >= 1_050.0 {
                        // The Helm board: three 2-column groups on top, a 2x3 envelope band, then
                        // LFOs/step and the voice/keyboard strip.
                        synth_helm_top_band(ui, audio, sample_rate, &mut changed);
                        ui.add_space(8.0);
                        synth_helm_envelope_row(ui, &mut audio.synth, &mut changed);
                        ui.add_space(8.0);
                        synth_helm_lfo_row(ui, audio, &mut changed);
                    } else if width >= 760.0 {
                        ui.columns(2, |columns| {
                            synth_column_one(&mut columns[0], audio, &mut changed);
                            synth_column_two(&mut columns[1], audio, sample_rate, &mut changed);
                        });
                        ui.add_space(8.0);
                        ui.columns(2, |columns| {
                            synth_column_three(&mut columns[0], audio, &mut changed);
                            synth_column_four(&mut columns[1], audio, &mut changed);
                        });
                    } else {
                        synth_column_one(ui, audio, &mut changed);
                        ui.add_space(8.0);
                        synth_column_two(ui, audio, sample_rate, &mut changed);
                        ui.add_space(8.0);
                        synth_column_three(ui, audio, &mut changed);
                        ui.add_space(8.0);
                        synth_column_four(ui, audio, &mut changed);
                    }
                    ui.add_space(8.0);
                    synth_bottom_row(ui, audio, &mut changed);
                }
                SynthView::Routes => {
                    synth_matrix_card(ui, audio, &mut changed);
                    ui.add_space(8.0);
                    synth_overlay_card(ui, &audio.synth);
                    ui.add_space(8.0);
                    synth_all_sources_card(ui, &mut audio.synth);
                }
                SynthView::Voice => {
                    synth_voice_analysis_card(ui, &mut audio.synth);
                }
            }
        });
    if apply_modulation_menu_actions(ui, audio) {
        changed = true;
    }
    if changed {
        audio.push_parameters();
    }
}

pub(crate) fn synth_helm_top_band(ui: &mut Ui, audio: &mut AudioUi, sample_rate: u32, changed: &mut bool) {
    let sample_rate_f64 = f64::from(sample_rate);
    // The mockup's three bands are not equal: the effects side is a little wider than the
    // oscillator side, and the filter side is the narrowest. Using the same ratio keeps the
    // waveform cards on the left and the effect grid on the right in the same rhythm.
    let gap = 10.0;
    let available = ui.available_width();
    let usable = (available - gap * 2.0).max(0.0);
    let left_ratio = 1.04_f32;
    let middle_ratio = 0.97_f32;
    let right_ratio = 1.13_f32;
    let total_ratio = left_ratio + middle_ratio + right_ratio;
    let left = usable * left_ratio / total_ratio;
    let middle = usable * middle_ratio / total_ratio;
    let right = (usable * right_ratio / total_ratio).max(0.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.allocate_ui_with_layout(
            egui::Vec2::new(left, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(left);
                synth_oscillators_card(ui, &mut audio.synth, changed);
                ui.add_space(8.0);
                ui.columns(2, |cells| {
                    synth_sub_card(&mut cells[0], &mut audio.synth, changed);
                    synth_mixer_card(&mut cells[1], &mut audio.synth, changed);
                });
                ui.add_space(8.0);
                synth_feedback_card(ui, &mut audio.synth, changed);
            },
        );
        ui.allocate_ui_with_layout(
            egui::Vec2::new(middle, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(middle);
                synth_filter_card(ui, audio, sample_rate, changed);
                ui.add_space(8.0);
                synth_extra_modulation_card(ui, &mut audio.synth);
                ui.add_space(8.0);
                synth_modulation_monitor_card(ui, &audio.synth);
            },
        );
        ui.allocate_ui_with_layout(
            egui::Vec2::new(right, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(right);
                synth_effects_card(ui, &mut audio.synth, changed, sample_rate_f64);
            },
        );
    });
}

/// The Signal Deck rail: six focusable signal stages, the selected modulation source and the
/// Board / Routes / Voice views in one compact strip under the instrument bar.
pub(crate) fn synth_signal_rail(ui: &mut Ui, audio: &mut AudioUi) {
    let palette = theme::palette(ui.ctx());
    egui::Frame::new()
        .fill(palette.surface)
        .stroke(egui::Stroke::new(1.0, palette.border))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.x = 4.0;
            if ui.available_width() >= 980.0 {
                ui.horizontal(|ui| {
                    signal_rail_leading(ui, audio);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        for view in SynthView::ALL.iter().rev() {
                            if widgets::chip(ui, audio.synth_view == *view, view.label()).clicked() {
                                audio.synth_view = *view;
                            }
                        }
                        signal_mod_status(ui, &mut audio.synth);
                    });
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    signal_rail_leading(ui, audio);
                    signal_mod_status(ui, &mut audio.synth);
                    for view in SynthView::ALL {
                        if widgets::chip(ui, audio.synth_view == view, view.label()).clicked() {
                            audio.synth_view = view;
                        }
                    }
                });
            }
        });
}

pub(crate) fn signal_rail_leading(ui: &mut Ui, audio: &mut AudioUi) {
    let palette = theme::palette(ui.ctx());
    micro_label(ui, "Signal", palette.text_4);
    for (index, stage) in SignalStage::ALL.into_iter().enumerate() {
        if index > 0 {
            let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(10.0, 32.0), egui::Sense::hover());
            icons::draw(
                ui.painter(),
                egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(10.0)),
                palette.border_2,
                Icon::ChevronRight,
            );
        }
        let value = signal_stage_value(audio, stage);
        if signal_rail_node(ui, stage, &value, audio.synth.focus_stage == stage) {
            audio.synth.focus_stage = stage;
        }
    }
}

pub(crate) fn signal_rail_node(ui: &mut Ui, stage: SignalStage, value: &str, active: bool) -> bool {
    let palette = theme::palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::new(82.0, 32.0), egui::Sense::click());
    let hovered = response.hovered();
    if active || hovered {
        let fill = if active {
            palette.accent_bg
        } else {
            palette.surface_3
        };
        ui.painter().rect_filled(rect, egui::CornerRadius::same(3), fill);
    }
    if active {
        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::same(3),
            egui::Stroke::new(1.0, palette.accent_border),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter().text(
        egui::pos2(rect.left() + 6.0, rect.top() + 4.0),
        egui::Align2::LEFT_TOP,
        stage.label(),
        egui::FontId::new(7.0, egui::FontFamily::Monospace),
        if active { palette.accent_2 } else { palette.text_4 },
    );
    ui.painter().text(
        egui::pos2(rect.left() + 6.0, rect.top() + 15.0),
        egui::Align2::LEFT_TOP,
        value,
        egui::FontId::new(8.0, egui::FontFamily::Monospace),
        if active { palette.text } else { palette.text_3 },
    );
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let label = format!("{}: {value}", stage.label());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, label.clone()));
    response.clicked()
}

pub(crate) fn signal_mod_status(ui: &mut Ui, synth: &mut SynthUi) {
    let palette = theme::palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::new(84.0, 22.0), egui::Sense::click());
    let selected = synth.selected_mod_source;
    let colour = if selected.is_some() {
        palette.warn
    } else {
        palette.text_4
    };
    let label = selected.unwrap_or("No mod source");
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(3), palette.surface_3);
    }
    ui.painter()
        .circle_filled(egui::pos2(rect.left() + 4.0, rect.center().y), 2.2, colour);
    ui.painter().text(
        egui::pos2(rect.left() + 11.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::new(8.0, egui::FontFamily::Monospace),
        if selected.is_some() {
            palette.text_3
        } else {
            palette.text_4
        },
    );
    if response.clicked() {
        let labels: Vec<&'static str> = MOD_SOURCES.iter().map(|(label, _)| *label).collect();
        let next = selected
            .and_then(|current| labels.iter().position(|label| *label == current))
            .map_or(0, |index| (index + 1) % labels.len());
        if let Some(label) = labels.get(next) {
            synth.selected_mod_source = Some(label);
        }
    }
    let accessible = format!("Modulation source: {label}; click to cycle");
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, accessible.clone()));
}

pub(crate) fn signal_stage_value(audio: &mut AudioUi, stage: SignalStage) -> String {
    match stage {
        SignalStage::Osc => {
            let primary = OscWaveform::from_code(audio.synth.osc.waveform).unwrap_or(OscWaveform::Sine);
            let secondary = OscWaveform::from_code(audio.synth.osc.b_waveform).unwrap_or(OscWaveform::Sine);
            format!("{}/{}", short_osc_wave(primary), short_osc_wave(secondary))
        }
        SignalStage::Mix => "4 sources".to_owned(),
        SignalStage::Filter => {
            let label = descriptor(Filter::PARAMETERS, FILTER_TYPE)
                .map(|description| parameter_value_text(description, audio.filter_type))
                .unwrap_or_default();
            let short = if label.starts_with("Low-pass 24") {
                "LP24"
            } else if label.starts_with("High-pass 24") {
                "HP24"
            } else if label.starts_with("Band-pass 24") {
                "BP24"
            } else if label.starts_with("Low-pass") {
                "LP"
            } else if label.starts_with("High-pass") {
                "HP"
            } else if label.starts_with("Band-pass") {
                "BP"
            } else if label == "Low shelf" {
                "LS"
            } else if label == "Band shelf" {
                "BS"
            } else if label == "High shelf" {
                "HS"
            } else if label == "Notch" {
                "Notch"
            } else if label == "Off" {
                "Off"
            } else {
                "Filter"
            };
            if short == "Off" || !audio.filter_cutoff_hz.is_finite() {
                short.to_owned()
            } else if audio.filter_cutoff_hz >= 1000.0 {
                format!("{short} · {:.1} kHz", audio.filter_cutoff_hz / 1000.0)
            } else {
                format!("{short} · {:.0} Hz", audio.filter_cutoff_hz)
            }
        }
        SignalStage::Amp => "3 env".to_owned(),
        SignalStage::Fx => {
            let effects = &audio.synth.effects;
            let enabled = [
                effects.distortion_enabled,
                effects.delay_enabled,
                effects.reverb_enabled,
                effects.formant_enabled,
                effects.stutter_enabled,
            ]
            .into_iter()
            .filter(|on| *on)
            .count();
            format!("{enabled} / 5 on")
        }
        SignalStage::Out => {
            let peak = audio
                .meter_reading()
                .map_or(0.0, |meter| meter.left.max(meter.right));
            format!("{} dB", format_db(peak))
        }
    }
}

pub(crate) fn short_osc_wave(waveform: OscWaveform) -> &'static str {
    match waveform {
        OscWaveform::Sine => "Sin",
        OscWaveform::Triangle => "Tri",
        OscWaveform::Square => "Sqr",
        OscWaveform::Sawtooth => "Saw",
        OscWaveform::SawDown => "SwD",
        OscWaveform::Pulse => "Pls",
        OscWaveform::ThreeStep => "3St",
        OscWaveform::FourStep => "4St",
        OscWaveform::EightStep => "8St",
        OscWaveform::ThreePyramid => "3Py",
        OscWaveform::FivePyramid => "5Py",
        OscWaveform::NinePyramid => "9Py",
    }
}

pub(crate) fn osc_waveform_name(waveform: OscWaveform) -> &'static str {
    match waveform {
        OscWaveform::Sine => "Sine",
        OscWaveform::Triangle => "Triangle",
        OscWaveform::Square => "Square",
        OscWaveform::Sawtooth => "Sawtooth",
        OscWaveform::SawDown => "Saw down",
        OscWaveform::Pulse => "Pulse",
        OscWaveform::ThreeStep => "Three step",
        OscWaveform::FourStep => "Four step",
        OscWaveform::EightStep => "Eight step",
        OscWaveform::ThreePyramid => "Three pyramid",
        OscWaveform::FivePyramid => "Five pyramid",
        OscWaveform::NinePyramid => "Nine pyramid",
    }
}

/// One oscillator preview with the mockup's small `OSC n · waveform` tag inside the panel.
pub(crate) fn oscillator_wave_view(ui: &mut Ui, waveform: OscWaveform, pulse_width: f64, index: usize) {
    let palette = theme::palette(ui.ctx());
    let response = WaveView::from_oscillator(waveform, pulse_width)
        .height(52.0)
        .show(ui);
    let tag = format!("OSC {} · {}", index + 1, osc_waveform_name(waveform)).to_uppercase();
    let mut job = egui::text::LayoutJob::single_section(
        tag,
        egui::text::TextFormat {
            font_id: egui::FontId::new(6.5, egui::FontFamily::Monospace),
            color: palette.text_4,
            extra_letter_spacing: 0.3,
            ..Default::default()
        },
    );
    job.wrap.max_width = f32::INFINITY;
    let galley = ui.painter().layout_job(job);
    let clip = ui.painter().with_clip_rect(response.rect);
    clip.galley(
        response.rect.left_top() + egui::vec2(6.0, 4.0),
        galley,
        palette.text_4,
    );
}

/// The selected source's routes on the main board, under Keyboard mod.
///
/// This is the compact read-only companion to the Routes view: it keeps the selected source's
/// destinations and signed depths visible while patching without leaving the Helm board.
pub(crate) fn synth_modulation_monitor_card(ui: &mut Ui, synth: &SynthUi) {
    synth_card(ui, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(
            ui,
            "Modulation",
            "selected source routes",
            "The selected Keyboard Mod source's destinations and signed depth bars. Select a \
             source in Keyboard mod to change this card and the route badges on the controls; \
             the full matrix and every engine source stay in the Routes view.",
        );
        let palette = theme::palette(ui.ctx());
        let Some(selected) = synth.selected_mod_source else {
            caption(ui, "Select a source in Keyboard mod to see its routes here.");
            return;
        };
        let routes: Vec<&SynthRoute> = synth
            .routes
            .iter()
            .filter(|route| route_source_label(route) == selected)
            .collect();
        ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(egui::Vec2::splat(5.0), egui::Sense::hover());
            ui.painter().circle_filled(dot.center(), 2.4, palette.warn);
            ui.label(
                RichText::new(selected.to_uppercase())
                    .font(egui::FontId::new(8.5, egui::FontFamily::Monospace))
                    .color(palette.warn),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let count = routes.len();
                mono_caption(
                    ui,
                    &format!("{count} {}", if count == 1 { "route" } else { "routes" }),
                    palette.text_3,
                );
            });
        });
        ui.add_space(3.0);
        if routes.is_empty() {
            caption(ui, "No routes from this source yet.");
            return;
        }
        for route in routes.iter().take(4) {
            synth_modulation_monitor_row(ui, route_target_label(route), route.depth);
        }
        if routes.len() > 4 {
            caption(ui, &format!("{} more in Routes.", routes.len() - 4));
        }
    });
}

pub(crate) fn synth_modulation_monitor_row(ui: &mut Ui, label: &str, depth: f64) {
    let palette = theme::palette(ui.ctx());
    let total = ui.available_width();
    let bar_width = (total - 112.0 - 44.0 - 8.0).max(36.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.allocate_ui_with_layout(
            egui::Vec2::new(112.0, 14.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.add(egui::Label::new(RichText::new(label).size(9.0).color(palette.text_2)).truncate());
            },
        );
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(bar_width, 4.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(2), palette.surface_3);
        let clamped = if depth.is_finite() {
            depth.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let filled = rect.width() * clamped.abs() as f32;
        if filled > 0.0 {
            let fill = if clamped >= 0.0 {
                egui::Rect::from_min_size(rect.min, egui::Vec2::new(filled, rect.height()))
            } else {
                egui::Rect::from_min_max(egui::pos2(rect.right() - filled, rect.top()), rect.max)
            };
            ui.painter()
                .rect_filled(fill, egui::CornerRadius::same(2), palette.warn);
        }
        ui.label(
            RichText::new(format!("{clamped:+.2}"))
                .font(egui::FontId::new(8.0, egui::FontFamily::Monospace))
                .color(palette.warn),
        );
    });
}

/// The Routes view's destination overlay: every route that reaches the selected target.
pub(crate) fn synth_overlay_card(ui: &mut Ui, synth: &SynthUi) {
    let Some(target) = synth.selected_mod_target.clone() else {
        return;
    };
    let label = ModulationTarget::from_key(&target).map_or(target.as_str(), |target| target.label());
    let rows: Vec<ModulationOverlayRow<'_>> = synth
        .routes
        .iter()
        .filter(|route| route.target == target)
        .map(|route| ModulationOverlayRow {
            source: route_source_label(route),
            depth: route.depth,
        })
        .collect();
    synth_card(ui, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(
            ui,
            "Destination overlay",
            "routes to one target",
            "Every route that reaches the selected destination, with a signed bar per contributing \
             source. Select Overlay on a matrix row to change the destination.",
        );
        ModulationOverlay::new(label, &rows).show(ui);
    });
}

/// The secondary Routes view's full source drawer: every engine source remains reachable here.
pub(crate) fn synth_all_sources_card(ui: &mut Ui, synth: &mut SynthUi) {
    synth_card(ui, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(
            ui,
            "All modulation sources",
            "secondary drawer",
            "Every modulation source the engine declares, including the shared LFOs, envelopes, \
             step sequencer, gate, pitch-bend and MPE timbre that are not on the main board's \
             Keyboard mod card. Selecting one makes it the matrix manager's source and highlights \
             its destination controls.",
        );
        let selected = synth.selected_mod_source;
        let readback = synth.modulation.clone();
        egui::Grid::new("synth-all-mod-sources")
            .num_columns(3)
            .spacing(egui::Vec2::new(4.0, 4.0))
            .show(ui, |ui| {
                for (index, (label, slot)) in MOD_SOURCES.iter().enumerate() {
                    let is_selected = selected == Some(*label);
                    let (main, detail) = mod_source_parts(label);
                    let level = readback.as_ref().map_or(0.0, |readback| readback.value(*slot));
                    if ModSourceButton::new(main, detail, level)
                        .selected(is_selected)
                        .show(ui)
                        .clicked()
                    {
                        synth.selected_mod_source = if is_selected { None } else { Some(*label) };
                    }
                    if index % 3 == 2 {
                        ui.end_row();
                    }
                }
            });
    });
}

pub(crate) fn synth_helm_envelope_row(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    ui.columns(3, |columns| {
        synth_envelope_card(&mut columns[0], synth, changed);
        synth_filter_envelope_card(&mut columns[1], synth, changed);
        synth_mod_envelope_card(&mut columns[2], synth, changed);
    });
}

pub(crate) fn synth_helm_lfo_row(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
    ui.columns(4, |columns| {
        synth_lfo_card_single(&mut columns[0], &mut audio.synth, 0, changed);
        synth_lfo_card_single(&mut columns[1], &mut audio.synth, 1, changed);
        synth_lfo_card_single(&mut columns[2], &mut audio.synth, 2, changed);
        synth_step_card(&mut columns[3], &mut audio.synth, changed);
    });
}

pub(crate) fn synth_column_one(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
    synth_oscillators_card(ui, &mut audio.synth, changed);
    ui.add_space(8.0);
    synth_sub_mixer_card(ui, &mut audio.synth, changed);
    ui.add_space(8.0);
    synth_feedback_card(ui, &mut audio.synth, changed);
    ui.add_space(8.0);
    synth_envelope_card(ui, &mut audio.synth, changed);
}

pub(crate) fn synth_column_two(ui: &mut Ui, audio: &mut AudioUi, sample_rate: u32, changed: &mut bool) {
    synth_filter_card(ui, audio, sample_rate, changed);
    ui.add_space(8.0);
    synth_filter_envelope_card(ui, &mut audio.synth, changed);
    ui.add_space(8.0);
    synth_mod_envelope_card(ui, &mut audio.synth, changed);
}

pub(crate) fn synth_column_three(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
    synth_lfo_card_single(ui, &mut audio.synth, 0, changed);
    ui.add_space(8.0);
    synth_lfo_card_single(ui, &mut audio.synth, 1, changed);
    ui.add_space(8.0);
    synth_lfo_card_single(ui, &mut audio.synth, 2, changed);
    ui.add_space(8.0);
    synth_step_card(ui, &mut audio.synth, changed);
}

pub(crate) fn synth_column_four(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
    let sample_rate = f64::from(audio.sample_rate);
    synth_effects_card(ui, &mut audio.synth, changed, sample_rate);
    ui.add_space(8.0);
    synth_extra_modulation_card(ui, &mut audio.synth);
    ui.add_space(8.0);
    synth_modulation_monitor_card(ui, &audio.synth);
}

/// The Voice view: the per-voice trace and waveform readback, moved off the main board.
pub(crate) fn synth_voice_analysis_card(ui: &mut Ui, synth: &mut SynthUi) {
    synth_card(ui, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(
            ui,
            "Voice · analysis",
            "32 voices · recent window",
            "Select one of the 32 voices to draw its amplitude, filter and modulation envelope \
             histories, its poly-LFO history and its bounded waveform trace. The histories are \
             sampled once per UI frame from the lock-free readback; the waveform is the engine's \
             decimated per-voice ring, so it is a short recent window rather than a full note \
             capture.",
        );
        synth_voice_analysis_content(ui, synth);
    });
}

pub(crate) fn synth_voice_analysis_content(ui: &mut Ui, synth: &mut SynthUi) {
    let palette = theme::palette(ui.ctx());
    let options: Vec<(usize, String)> = (0..SYNTH_VOICES)
        .map(|index| {
            let state = synth.allocator.voice_state(index);
            let phase = match state.map(|state| state.phase) {
                Some(VoicePhase::Held) => "held",
                Some(VoicePhase::Released) => "release",
                _ => "idle",
            };
            let note = state.and_then(|state| state.note).map_or_else(
                || format!("{:02} · {phase}", index + 1),
                |note| format!("{:02} · note {note} · {phase}", index + 1),
            );
            (index, note)
        })
        .collect();
    let mut voice = synth.selected_voice;
    ui.horizontal(|ui| {
        micro_label(ui, "voice", palette.text_4);
        if compact_dropdown(ui, "synth-analysis-voice", &mut voice, &options, 190.0) {
            synth.select_voice(voice);
        }
        let state = synth.allocator.voice_state(synth.selected_voice);
        let state = match state.map(|state| state.phase) {
            Some(VoicePhase::Held) => "note held",
            Some(VoicePhase::Released) => "release tail",
            _ => "idle",
        };
        caption(ui, state);
        info_button(
            ui,
            "The envelope and poly-LFO traces sample the selected voice's lock-free readback once \
             per UI frame (block rate); the waveform trace is the engine's own decimated, bounded \
             per-voice ring, so it is a short recent window rather than a full note capture. The \
             amplitude slot is an analysis source, not a matrix row.",
        );
    });
    let traces = synth.voice_envelopes.traces();
    let labels = [
        ("Amplitude", palette.accent),
        ("Filter envelope", palette.warn),
        ("Modulation envelope", palette.tool),
    ];
    for (index, (label, colour)) in labels.iter().enumerate() {
        ui.label(RichText::new(*label).size(9.5).color(*colour));
        WaveView::from_samples(&traces[index]).height(30.0).show(ui);
    }
    ui.label(
        RichText::new("Voice waveform (every 8th sample)")
            .size(9.5)
            .color(palette.accent_2),
    );
    match synth
        .voice_trace
        .as_ref()
        .and_then(|trace| trace.latest(synth.selected_voice))
    {
        Some(samples) => {
            WaveView::from_samples(&samples).height(34.0).show(ui);
        }
        None => caption(
            ui,
            "Open the Synth output to read the bounded per-voice waveform trace.",
        ),
    }
    let lfo = synth.voice_lfo.trace();
    ui.label(RichText::new("Poly LFO").size(9.5).color(palette.tool));
    WaveView::from_samples(&lfo).height(30.0).show(ui);
}

pub(crate) fn synth_bottom_row(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
    const GAP: f32 = 8.0;
    let width = ui.available_width();
    if width < 1_050.0 {
        synth_voice_dynamics_card(ui, audio, changed);
        ui.add_space(10.0);
        synth_keyboard_card(ui, audio);
        ui.add_space(10.0);
        synth_portamento_card(ui, audio, changed);
        return;
    }
    // Helm's footer is 2/6 voice controls, 3/6 keyboard, then a separate 1/6 Portamento module;
    // the same six-column measure as the module board above keeps the grids aligned.
    let column = (width - GAP * 5.0) / 6.0;
    let voice_width = column * 2.0 + GAP;
    let keyboard_width = column * 3.0 + GAP * 2.0;
    let portamento_width = column;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        ui.allocate_ui_with_layout(
            egui::Vec2::new(voice_width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(voice_width);
                synth_voice_dynamics_card(ui, audio, changed);
            },
        );
        ui.allocate_ui_with_layout(
            egui::Vec2::new(keyboard_width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(keyboard_width);
                synth_keyboard_card(ui, audio);
            },
        );
        ui.allocate_ui_with_layout(
            egui::Vec2::new(portamento_width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(portamento_width);
                synth_portamento_card(ui, audio, changed);
            },
        );
    });
}
