//! The master-tail effect cards: distortion, delay, reverb, formant and stutter.

use egui::{RichText, Ui};

use vn_audio::{
    DELAY_ENABLED, DELAY_FEEDBACK, DELAY_MIX, DELAY_PARAMETERS, DELAY_TIME_MS, DISTORTION_DRIVE,
    DISTORTION_ENABLED, DISTORTION_MIX, DISTORTION_PARAMETERS, DISTORTION_TYPE, FORMANT_ENABLED,
    FORMANT_PARAMETERS, FormantTuning, ModulationTarget, REVERB_DAMPING, REVERB_ENABLED, REVERB_FEEDBACK,
    REVERB_MIX, REVERB_PARAMETERS, STUTTER_ENABLED, STUTTER_PARAMETERS, STUTTER_RATE, STUTTER_RESAMPLE_RATE,
    STUTTER_SOFTNESS, TempoSync,
};

use crate::audio::{SignalStage, SynthUi};
use crate::theme;
use vn_ui::audio::{FormantResponseView, FormantTuner, ParameterSelector, XyPad};

use super::*;

pub(crate) fn synth_effects_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool, sample_rate: f64) {
    let wide = ui.available_width() >= 340.0;
    if wide {
        // Four small effect cards share a 2×2 grid; the taller Formant card spans the group
        // below them, which keeps the top band close to the height of the oscillator/filter
        // groups instead of stretching it with five stacked cards.
        ui.columns(2, |columns| {
            synth_distortion_card(&mut columns[0], synth, changed);
            columns[0].add_space(6.0);
            synth_delay_card(&mut columns[0], synth, changed);
            synth_reverb_card(&mut columns[1], synth, changed);
            columns[1].add_space(6.0);
            synth_stutter_card(&mut columns[1], synth, changed);
        });
        ui.add_space(6.0);
        synth_formant_card(ui, synth, changed, sample_rate);
    } else {
        synth_distortion_card(ui, synth, changed);
        ui.add_space(6.0);
        synth_delay_card(ui, synth, changed);
        ui.add_space(6.0);
        synth_reverb_card(ui, synth, changed);
        ui.add_space(6.0);
        synth_formant_card(ui, synth, changed, sample_rate);
        ui.add_space(6.0);
        synth_stutter_card(ui, synth, changed);
    }
}

pub(crate) fn synth_distortion_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_card_focus(ui, synth.focus_stage == SignalStage::Fx, |ui| {
        let effects = &mut synth.effects;
        let title = descriptor(DISTORTION_PARAMETERS, DISTORTION_ENABLED)
            .map_or("Distortion", |description| description.name);
        if card_header_info_power(
            ui,
            title,
            "sat · four shapes",
            "Helm's four shaper shapes; Drive and Mix are live targets. The node is bypassed while \
             its power button is off.",
            effects.distortion_enabled,
        ) {
            effects.distortion_enabled = !effects.distortion_enabled;
            *changed = true;
        }
        ui.horizontal_wrapped(|ui| {
            if let Some(description) = descriptor(DISTORTION_PARAMETERS, DISTORTION_TYPE) {
                *changed |= ParameterSelector::from_descriptor(
                    description,
                    &mut effects.distortion_type,
                    "synth-distortion-type",
                )
                .width(ui.available_width())
                .show(ui);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            *changed |= parameter_knob_narrow(
                ui,
                DISTORTION_PARAMETERS,
                DISTORTION_DRIVE,
                &mut effects.distortion_drive,
                modulation_target_for(DISTORTION_PARAMETERS, DISTORTION_DRIVE),
                42.0,
            );
            *changed |= parameter_knob_narrow(
                ui,
                DISTORTION_PARAMETERS,
                DISTORTION_MIX,
                &mut effects.distortion_mix,
                modulation_target_for(DISTORTION_PARAMETERS, DISTORTION_MIX),
                42.0,
            );
        });
    });
}

pub(crate) fn synth_delay_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_card_focus(ui, synth.focus_stage == SignalStage::Fx, |ui| {
        let effects = &mut synth.effects;
        let sync_options = tempo_sync_options();
        let divisions = division_options();
        let title =
            descriptor(DELAY_PARAMETERS, DELAY_ENABLED).map_or("Delay", |description| description.name);
        if card_header_info_power(
            ui,
            title,
            "feedback line",
            "One feedback line. Delay time switches between Seconds and a tempo division \
             (plain, dotted or triplet) converted from the shared BPM.",
            effects.delay_enabled,
        ) {
            effects.delay_enabled = !effects.delay_enabled;
            *changed = true;
        }
        ui.horizontal_wrapped(|ui| {
            *changed |= compact_dropdown(
                ui,
                "synth-delay-sync",
                &mut effects.delay_sync,
                &sync_options,
                ui.available_width(),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let sync = TempoSync::from_code(effects.delay_sync).unwrap_or(TempoSync::Seconds);
            if sync.is_synced() {
                *changed |= compact_dropdown(
                    ui,
                    "synth-delay-division",
                    &mut effects.delay_tempo,
                    &divisions,
                    64.0,
                );
            } else {
                *changed |= parameter_knob_narrow(
                    ui,
                    DELAY_PARAMETERS,
                    DELAY_TIME_MS,
                    &mut effects.delay_time_ms,
                    modulation_target_for(DELAY_PARAMETERS, DELAY_TIME_MS),
                    40.0,
                );
            }
            *changed |= parameter_knob_narrow(
                ui,
                DELAY_PARAMETERS,
                DELAY_FEEDBACK,
                &mut effects.delay_feedback,
                modulation_target_for(DELAY_PARAMETERS, DELAY_FEEDBACK),
                40.0,
            );
            *changed |= parameter_knob_narrow(
                ui,
                DELAY_PARAMETERS,
                DELAY_MIX,
                &mut effects.delay_mix,
                modulation_target_for(DELAY_PARAMETERS, DELAY_MIX),
                40.0,
            );
        });
    });
}

pub(crate) fn synth_reverb_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_card_focus(ui, synth.focus_stage == SignalStage::Fx, |ui| {
        let effects = &mut synth.effects;
        let title =
            descriptor(REVERB_PARAMETERS, REVERB_ENABLED).map_or("Reverb", |description| description.name);
        if card_header_info_power(
            ui,
            title,
            "damped comb / all-pass",
            "A damped comb/all-pass network. Damping, Feedback and Mix are live targets.",
            effects.reverb_enabled,
        ) {
            effects.reverb_enabled = !effects.reverb_enabled;
            *changed = true;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (id, value) in [
                (REVERB_DAMPING, &mut effects.reverb_damping),
                (REVERB_FEEDBACK, &mut effects.reverb_feedback),
                (REVERB_MIX, &mut effects.reverb_mix),
            ] {
                *changed |= parameter_knob_narrow(
                    ui,
                    REVERB_PARAMETERS,
                    id,
                    value,
                    modulation_target_for(REVERB_PARAMETERS, id),
                    40.0,
                );
            }
        });
    });
}

pub(crate) fn synth_formant_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool, sample_rate: f64) {
    synth_card_focus(ui, synth.focus_stage == SignalStage::Fx, |ui| {
        let effects = &mut synth.effects;
        let title =
            descriptor(FORMANT_PARAMETERS, FORMANT_ENABLED).map_or("Formant", |description| description.name);
        if card_header_info_power(
            ui,
            title,
            "vowel XY",
            "The pad morphs four vowel bands (A top-left, O top-right, I bottom-left, E \
             bottom-right); the tuner offsets each band's own tune, resonance and level. The \
             response is the same parallel-band equation the render path runs.",
            effects.formant_enabled,
        ) {
            effects.formant_enabled = !effects.formant_enabled;
            *changed = true;
        }
        let tuning = FormantTuning {
            tune_semitones: effects.formant_band_tune,
            resonance_percent: effects.formant_band_resonance,
            level_db: effects.formant_band_level,
        };
        ui.horizontal_top(|ui| {
            *changed |= XyPad::new("Vowel XY", &mut effects.formant_x, &mut effects.formant_y)
                .size(76.0)
                .modulation(
                    mod_depth(ui, ModulationTarget::FormantX),
                    mod_depth(ui, ModulationTarget::FormantY),
                )
                .modulation_menus(
                    modulation_menu_for(ui, ModulationTarget::FormantX),
                    modulation_menu_for(ui, ModulationTarget::FormantY),
                )
                .show(ui);
            FormantResponseView::new(effects.formant_x, effects.formant_y, tuning, sample_rate)
                .height(76.0)
                .show(ui);
        });
        ui.add_space(2.0);
        *changed |= FormantTuner::new(
            &mut effects.formant_band_tune,
            &mut effects.formant_band_resonance,
            &mut effects.formant_band_level,
        )
        .show(ui);
    });
}

pub(crate) fn synth_stutter_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_card_focus(ui, synth.focus_stage == SignalStage::Fx, |ui| {
        let effects = &mut synth.effects;
        let palette = theme::palette(ui.ctx());
        let sync_options = tempo_sync_options();
        let divisions = division_options();
        let title =
            descriptor(STUTTER_PARAMETERS, STUTTER_ENABLED).map_or("Stutter", |description| description.name);
        if card_header_info_power(
            ui,
            title,
            "capture · loop",
            "Captures at Resample and loops at Repeat rate; sync or free seconds for both. \
             Softness shapes the capture and loop edges.",
            effects.stutter_enabled,
        ) {
            effects.stutter_enabled = !effects.stutter_enabled;
            *changed = true;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(RichText::new("Repeat").size(6.5).color(palette.text_4));
            *changed |= compact_dropdown(
                ui,
                "synth-stutter-sync",
                &mut effects.stutter_sync,
                &sync_options,
                ui.available_width(),
            );
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(RichText::new("Resample").size(6.5).color(palette.text_4));
            *changed |= compact_dropdown(
                ui,
                "synth-stutter-resample-sync",
                &mut effects.stutter_resample_sync,
                &sync_options,
                ui.available_width(),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let sync = TempoSync::from_code(effects.stutter_sync).unwrap_or(TempoSync::Seconds);
            if sync.is_synced() {
                *changed |= compact_dropdown(
                    ui,
                    "synth-stutter-division",
                    &mut effects.stutter_tempo,
                    &divisions,
                    64.0,
                );
            } else {
                *changed |= parameter_knob_narrow(
                    ui,
                    STUTTER_PARAMETERS,
                    STUTTER_RATE,
                    &mut effects.stutter_rate,
                    modulation_target_for(STUTTER_PARAMETERS, STUTTER_RATE),
                    40.0,
                );
            }
            let resample_sync =
                TempoSync::from_code(effects.stutter_resample_sync).unwrap_or(TempoSync::Seconds);
            if resample_sync.is_synced() {
                *changed |= compact_dropdown(
                    ui,
                    "synth-stutter-resample-division",
                    &mut effects.stutter_resample_tempo,
                    &divisions,
                    64.0,
                );
            } else {
                *changed |= parameter_knob_narrow(
                    ui,
                    STUTTER_PARAMETERS,
                    STUTTER_RESAMPLE_RATE,
                    &mut effects.stutter_resample_rate,
                    modulation_target_for(STUTTER_PARAMETERS, STUTTER_RESAMPLE_RATE),
                    40.0,
                );
            }
            *changed |= parameter_knob_narrow(
                ui,
                STUTTER_PARAMETERS,
                STUTTER_SOFTNESS,
                &mut effects.stutter_softness,
                modulation_target_for(STUTTER_PARAMETERS, STUTTER_SOFTNESS),
                40.0,
            );
        });
    });
}
