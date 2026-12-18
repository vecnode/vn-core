//! Envelope controls: the amplitude, filter and modulation envelopes, the bar controls
//! around them and the shared envelope editor sizing.

use egui::Ui;

use vn_audio::{ATTACK, DECAY, RELEASE, SUSTAIN};

use crate::audio::{EnvelopeControls, SignalStage, SynthUi};
use vn_ui::audio::EnvelopeEditor;

use super::*;

pub(crate) fn synth_envelope_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    let focused = synth.focus_stage == SignalStage::Amp;
    synth_envelope_panel(
        ui,
        EnvelopeFamily::Amplitude,
        "Amplitude envelope",
        "ADSR",
        "Each voice has its own amplitude envelope; the allocator's gate events open and \
         release it. Drag the handles for attack, decay, sustain and release; delay, hold and \
         curve are live targets alongside the ADSR times. Velocity and the modulation envelope \
         can drive the amplitude-envelope time rows.",
        &mut synth.envelope,
        changed,
        focused,
    );
}

pub(crate) fn synth_filter_envelope_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_envelope_panel(
        ui,
        EnvelopeFamily::Filter,
        "Filter envelope",
        "ADSR",
        "A second gated envelope per voice feeds the filter's dedicated envelope input. It is \
         not in the route list by default; add a Filter env → Cutoff route, or set Env depth on \
         the filter card, to hear it in the cutoff.",
        &mut synth.filter_envelope,
        changed,
        false,
    );
}

/// The Helm-shaped-wide envelope module: a large graph at left and the A/D/S/R knobs in a 2x2
/// cluster at right. A narrow slot keeps the graph above the full knob row.
pub(crate) fn synth_envelope_panel(
    ui: &mut Ui,
    family: EnvelopeFamily,
    title: &str,
    meta: &str,
    info: &str,
    envelope: &mut EnvelopeControls,
    changed: &mut bool,
    focused: bool,
) {
    synth_card_focus(ui, focused, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(ui, title, meta, info);
        if ui.available_width() >= 300.0 {
            let graph_width = 132.0;
            let gap = 8.0;
            let controls_width = (ui.available_width() - graph_width - gap).max(120.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.allocate_ui_with_layout(
                    egui::Vec2::new(graph_width, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(graph_width);
                        *changed |= envelope_editor_sized(ui, envelope, 62.0);
                    },
                );
                ui.allocate_ui_with_layout(
                    egui::Vec2::new(controls_width, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(controls_width);
                        envelope_bar_controls(ui, family, envelope, changed);
                    },
                );
            });
        } else {
            *changed |= envelope_editor_sized(ui, envelope, 62.0);
            envelope_bar_controls(ui, family, envelope, changed);
        }
    });
}

pub(crate) fn envelope_bar_controls(
    ui: &mut Ui,
    family: EnvelopeFamily,
    envelope: &mut EnvelopeControls,
    changed: &mut bool,
) {
    let width = ui.available_width();
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        *changed |= parameter_envelope_bar(ui, family, ATTACK, &mut envelope.attack_ms, width);
        *changed |= parameter_envelope_bar(ui, family, DECAY, &mut envelope.decay_ms, width);
        *changed |= parameter_envelope_bar(ui, family, SUSTAIN, &mut envelope.sustain_percent, width);
        *changed |= parameter_envelope_bar(ui, family, RELEASE, &mut envelope.release_ms, width);
    });
    envelope_extra_menu(ui, family, envelope, changed);
}

pub(crate) fn envelope_editor_sized(ui: &mut Ui, envelope: &mut EnvelopeControls, height: f32) -> bool {
    let before = (
        envelope.attack_ms,
        envelope.decay_ms,
        envelope.sustain_percent,
        envelope.release_ms,
    );
    EnvelopeEditor::new(
        &mut envelope.attack_ms,
        &mut envelope.decay_ms,
        &mut envelope.sustain_percent,
        &mut envelope.release_ms,
    )
    .height(height)
    .show(ui);
    before
        != (
            envelope.attack_ms,
            envelope.decay_ms,
            envelope.sustain_percent,
            envelope.release_ms,
        )
}

pub(crate) fn synth_mod_envelope_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_envelope_panel(
        ui,
        EnvelopeFamily::Modulation,
        "Modulation envelope",
        "free source",
        "The third envelope is a free modulation source. Add Mod env → Cutoff or Mod env → Amp \
         decay routes in the matrix to use it.",
        &mut synth.mod_envelope,
        changed,
        false,
    );
}
