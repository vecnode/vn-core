//! Oscillator and mixer controls: both oscillator banks, the sub oscillator, the
//! oscillator mixer, the feedback loop and their waveform previews.

use egui::Ui;

use vn_audio::{
    OSC_B_DETUNE, OSC_B_LEVEL, OSC_B_RATIO, OSC_B_SPREAD, OSC_B_TRANSPOSE, OSC_B_TUNE, OSC_B_UNISON,
    OSC_B_WAVEFORM, OSC_DETUNE, OSC_FEEDBACK, OSC_FEEDBACK_TRANSPOSE, OSC_FEEDBACK_TUNE, OSC_FM_AMOUNT,
    OSC_LEVEL, OSC_NOISE_LEVEL, OSC_PARAMETERS, OSC_PULSE_WIDTH, OSC_SATURATION, OSC_SPREAD, OSC_SUB_LEVEL,
    OSC_SUB_OCTAVE, OSC_SUB_SHUFFLE, OSC_SUB_WAVEFORM, OSC_TRANSPOSE, OSC_TUNE, OSC_UNISON, OSC_WAVEFORM,
    OscWaveform,
};

use crate::audio::{SignalStage, SynthUi};
use crate::theme;
use crate::widgets::{self};

use super::*;

pub(crate) fn synth_oscillators_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_card_focus(ui, synth.focus_stage == SignalStage::Osc, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(
            ui,
            "Oscillators",
            "2 osc · unison · cross mod",
            "Cross mod phase-modulates both directions; sync, pulse width and saturation are \
             shared by both oscillators. Levels and the sub/noise mix live in Sub · Mixer; \
             feedback has its own card.",
        );
        let width = ui.available_width();
        let primary = OscWaveform::from_code(synth.osc.waveform).unwrap_or(OscWaveform::Sine);
        let secondary = OscWaveform::from_code(synth.osc.b_waveform).unwrap_or(OscWaveform::Sine);
        let pulse_width = synth.osc.pulse_width;
        let gap = 6.0;
        if width >= 260.0 {
            let mod_width = 42.0_f32;
            let wave_width = ((width - mod_width - gap * 2.0) / 2.0).max(40.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.allocate_ui_with_layout(
                    egui::Vec2::new(wave_width, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(wave_width);
                        oscillator_wave_view(ui, primary, pulse_width, 0);
                    },
                );
                ui.allocate_ui_with_layout(
                    egui::Vec2::new(mod_width, 0.0),
                    egui::Layout::top_down(egui::Align::Center),
                    |ui| {
                        ui.set_width(mod_width);
                        *changed |= parameter_knob_width(
                            ui,
                            OSC_PARAMETERS,
                            OSC_FM_AMOUNT,
                            &mut synth.osc.fm_amount,
                            42.0,
                        );
                    },
                );
                ui.allocate_ui_with_layout(
                    egui::Vec2::new(wave_width, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(wave_width);
                        oscillator_wave_view(ui, secondary, pulse_width, 1);
                    },
                );
            });
        } else {
            oscillator_wave_view(ui, primary, pulse_width, 0);
            ui.horizontal(|ui| {
                *changed |=
                    parameter_knob_width(ui, OSC_PARAMETERS, OSC_FM_AMOUNT, &mut synth.osc.fm_amount, 70.0);
            });
            oscillator_wave_view(ui, secondary, pulse_width, 1);
        }
        ui.add_space(2.0);
        let column_width = ((width - 6.0) / 2.0).max(90.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.allocate_ui_with_layout(
                egui::Vec2::new(column_width, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(column_width);
                    ui.spacing_mut().item_spacing.x = 0.0;
                    synth_oscillator_column(ui, synth, changed, false);
                },
            );
            ui.allocate_ui_with_layout(
                egui::Vec2::new(column_width, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(column_width);
                    ui.spacing_mut().item_spacing.x = 0.0;
                    synth_oscillator_column(ui, synth, changed, true);
                },
            );
        });
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            *changed |= parameter_knob(ui, OSC_PARAMETERS, OSC_SPREAD, &mut synth.osc.spread);
            *changed |= parameter_knob(ui, OSC_PARAMETERS, OSC_B_SPREAD, &mut synth.osc.b_spread);
            let sync = synth.osc.sync;
            if widgets::switch(ui, sync, "Sync") {
                synth.osc.sync = !sync;
                *changed = true;
            }
            let menu = compact_menu_button(ui, "…", |ui| {
                ui.set_min_width(180.0);
                *changed |= parameter_knob(ui, OSC_PARAMETERS, OSC_PULSE_WIDTH, &mut synth.osc.pulse_width);
                *changed |= parameter_knob(ui, OSC_PARAMETERS, OSC_SATURATION, &mut synth.osc.saturation);
                *changed |= parameter_knob(ui, OSC_PARAMETERS, OSC_B_RATIO, &mut synth.osc.b_ratio);
            });
            menu.response
                .on_hover_text("Pulse width, saturation and OSC 2 ratio");
        });
    });
}

pub(crate) fn synth_oscillator_column(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool, second: bool) {
    let selector_width = (ui.available_width() - 80.0).max(80.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        *changed |= parameter_cycler_width(
            ui,
            OSC_PARAMETERS,
            if second { OSC_B_WAVEFORM } else { OSC_WAVEFORM },
            if second {
                &mut synth.osc.b_waveform
            } else {
                &mut synth.osc.waveform
            },
            if second { "synth-b-wave" } else { "synth-osc-wave" },
            selector_width,
        );
        let harmonize = if second {
            synth.osc.b_harmonize
        } else {
            synth.osc.a_harmonize
        };
        if widgets::switch(ui, harmonize, "Harmonize") {
            if second {
                synth.osc.b_harmonize = !harmonize;
            } else {
                synth.osc.a_harmonize = !harmonize;
            }
            *changed = true;
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if second {
            for (id, value) in [
                (OSC_B_TRANSPOSE, &mut synth.osc.b_transpose),
                (OSC_B_TUNE, &mut synth.osc.b_tune),
                (OSC_B_UNISON, &mut synth.osc.b_unison),
                (OSC_B_DETUNE, &mut synth.osc.b_detune),
            ] {
                *changed |= parameter_knob_narrow(
                    ui,
                    OSC_PARAMETERS,
                    id,
                    value,
                    modulation_target_for(OSC_PARAMETERS, id),
                    41.0,
                );
            }
        } else {
            for (id, value) in [
                (OSC_TRANSPOSE, &mut synth.osc.a_transpose),
                (OSC_TUNE, &mut synth.osc.a_tune),
                (OSC_UNISON, &mut synth.osc.unison),
                (OSC_DETUNE, &mut synth.osc.detune),
            ] {
                *changed |= parameter_knob_narrow(
                    ui,
                    OSC_PARAMETERS,
                    id,
                    value,
                    modulation_target_for(OSC_PARAMETERS, id),
                    41.0,
                );
            }
        }
    });
}

pub(crate) fn synth_sub_mixer_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_card_focus(ui, synth.focus_stage == SignalStage::Mix, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(
            ui,
            "Sub · Mixer",
            "sub oscillator",
            "Sub waveform, octave and shuffle shape the sub oscillator; the four mixer levels \
             are the oscillator stack's OSC 1, OSC 2, SUB and NOISE levels.",
        );
        let width = ui.available_width();
        if width < 250.0 {
            synth_sub_controls(ui, synth, changed);
            ui.add_space(4.0);
            synth_mixer_bars(ui, synth, changed);
        } else {
            let gap = 8.0;
            let left = (width - gap) * 1.1 / 2.0;
            let right = width - gap - left;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.allocate_ui_with_layout(
                    egui::Vec2::new(left, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(left);
                        synth_sub_controls(ui, synth, changed);
                    },
                );
                ui.allocate_ui_with_layout(
                    egui::Vec2::new(right, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(right);
                        synth_mixer_bars(ui, synth, changed);
                    },
                );
            });
        }
    });
}

pub(crate) fn synth_sub_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_card_focus(ui, synth.focus_stage == SignalStage::Mix, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(
            ui,
            "Sub",
            "sub oscillator",
            "Sub waveform, octave and shuffle shape the sub oscillator beneath the two main \
             oscillators.",
        );
        synth_sub_controls(ui, synth, changed);
    });
}

pub(crate) fn synth_mixer_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_card_focus(ui, synth.focus_stage == SignalStage::Mix, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(
            ui,
            "Mixer",
            "oscillator levels",
            "The four mixer levels are the oscillator stack's OSC 1, OSC 2, SUB and NOISE \
             levels.",
        );
        synth_mixer_bars(ui, synth, changed);
    });
}

pub(crate) fn synth_sub_controls(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    let palette = theme::palette(ui.ctx());
    ui.horizontal(|ui| {
        micro_label(ui, "SUB", palette.text_3);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            *changed |= parameter_cycler_width(
                ui,
                OSC_PARAMETERS,
                OSC_SUB_WAVEFORM,
                &mut synth.osc.sub_waveform,
                "synth-sub-wave",
                120.0,
            );
        });
    });
    ui.horizontal_wrapped(|ui| {
        *changed |= parameter_choice(
            ui,
            OSC_PARAMETERS,
            OSC_SUB_OCTAVE,
            &mut synth.osc.sub_octave,
            "synth-sub-octave",
        );
        *changed |= parameter_knob(ui, OSC_PARAMETERS, OSC_SUB_SHUFFLE, &mut synth.osc.sub_shuffle);
    });
}

pub(crate) fn synth_mixer_bars(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    let width = ui.available_width();
    let width = if width.is_finite() { width } else { 138.0 };
    let gap = if width >= 140.0 { 6.0 } else { 2.0 };
    let bar_width = ((width - 3.0 * gap) / 4.0).clamp(24.0, 30.0);
    // The four 30 px bars are 138 px with their gaps. Tighten the gaps, then the bars toward
    // the 24 px hit target, and only then let the wrapped row stack them.
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        *changed |= parameter_level_bar(
            ui,
            OSC_PARAMETERS,
            OSC_LEVEL,
            &mut synth.osc.level,
            "OSC1",
            bar_width,
        );
        *changed |= parameter_level_bar(
            ui,
            OSC_PARAMETERS,
            OSC_B_LEVEL,
            &mut synth.osc.b_level,
            "OSC2",
            bar_width,
        );
        *changed |= parameter_level_bar(
            ui,
            OSC_PARAMETERS,
            OSC_SUB_LEVEL,
            &mut synth.osc.sub_level,
            "SUB",
            bar_width,
        );
        *changed |= parameter_level_bar(
            ui,
            OSC_PARAMETERS,
            OSC_NOISE_LEVEL,
            &mut synth.osc.noise_level,
            "NOISE",
            bar_width,
        );
    });
}

pub(crate) fn synth_feedback_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_card_focus(ui, synth.focus_stage == SignalStage::Mix, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(
            ui,
            "Feedback",
            "oscillator feedback",
            "Feedback is the Helm-style one-period loop; transpose and tune move the loop's \
             delay pitch around the played note.",
        );
        ui.horizontal_wrapped(|ui| {
            *changed |= parameter_knob(ui, OSC_PARAMETERS, OSC_FEEDBACK, &mut synth.osc.feedback);
            *changed |= parameter_knob(
                ui,
                OSC_PARAMETERS,
                OSC_FEEDBACK_TRANSPOSE,
                &mut synth.osc.feedback_transpose,
            );
            *changed |= parameter_knob(
                ui,
                OSC_PARAMETERS,
                OSC_FEEDBACK_TUNE,
                &mut synth.osc.feedback_tune,
            );
        });
    });
}
