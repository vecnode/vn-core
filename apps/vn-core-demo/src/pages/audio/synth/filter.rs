//! The filter card: the response preview, filter type/form controls and the envelope
//! depth/response readback.

use egui::Ui;

use vn_audio::{
    CUTOFF, FILTER_BLEND, FILTER_DRIVE, FILTER_ENV_DEPTH, FILTER_FORM, FILTER_KEYTRACK, FILTER_SHELF_GAIN,
    FILTER_TYPE, Filter, Q,
};

use crate::audio::{AudioUi, SignalStage};
use crate::widgets::{self};
use vn_ui::audio::{FilterResponseView, ParameterSelector, parameter_value_text};

use super::*;

pub(crate) fn synth_filter_card(ui: &mut Ui, audio: &mut AudioUi, sample_rate: u32, changed: &mut bool) {
    synth_card_focus(ui, audio.synth.focus_stage == SignalStage::Filter, |ui| {
        ui.set_width(ui.available_width());
        let powered = audio.filter_type != 0.0;
        let filter_meta = match (
            descriptor(Filter::PARAMETERS, FILTER_TYPE),
            descriptor(Filter::PARAMETERS, FILTER_FORM),
        ) {
            (Some(filter_type), Some(filter_form)) => format!(
                "{} · {}",
                parameter_value_text(filter_type, audio.filter_type),
                parameter_value_text(filter_form, audio.filter_form)
            ),
            _ => "per voice".to_owned(),
        };
        let toggled = card_header_info_power(
            ui,
            "Filter",
            &filter_meta,
            "The Synth graph has a filter in every voice. Choose the response and whether it is \
             a 1-pole or biquad form, then set cutoff, Q, drive, keytrack, blend, shelf gain and \
             the DC blocker inline. The power button in the header turns the filter off and \
             restores the last response. Env depth is the dedicated filter envelope amount in \
             semitones. The prepared-node swap controls belong to the older Signal view, which is \
             not offered here for now.",
            powered,
        );
        if toggled && audio.toggle_filter_power() {
            *changed = true;
        }
        FilterResponseView::new(
            audio.filter_type,
            audio.filter_form,
            audio.filter_cutoff_hz,
            audio.filter_q,
            f64::from(sample_rate),
        )
        .blend(audio.filter_blend)
        .shelf_gain_db(audio.filter_shelf_gain)
        .height(68.0)
        .show(ui);
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (id, value) in [
                (CUTOFF, &mut audio.filter_cutoff_hz),
                (Q, &mut audio.filter_q),
                (FILTER_DRIVE, &mut audio.filter_drive),
                (FILTER_KEYTRACK, &mut audio.filter_keytrack),
                (FILTER_BLEND, &mut audio.filter_blend),
                (FILTER_ENV_DEPTH, &mut audio.filter_env_depth),
                (FILTER_SHELF_GAIN, &mut audio.filter_shelf_gain),
            ] {
                *changed |= parameter_knob_narrow(
                    ui,
                    Filter::PARAMETERS,
                    id,
                    value,
                    modulation_target_for(Filter::PARAMETERS, id),
                    44.0,
                );
            }
        });
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            if let Some(description) = descriptor(Filter::PARAMETERS, FILTER_TYPE)
                && ParameterSelector::from_descriptor(
                    description,
                    &mut audio.filter_type,
                    "synth-filter-type",
                )
                .width(100.0)
                .show(ui)
            {
                *changed = true;
                if audio.filter_type > 0.0 {
                    audio.filter_power_previous = audio.filter_type;
                }
            }
            if let Some(description) = descriptor(Filter::PARAMETERS, FILTER_FORM) {
                *changed |= ParameterSelector::from_descriptor(
                    description,
                    &mut audio.filter_form,
                    "synth-filter-form",
                )
                .width(86.0)
                .show(ui);
            }
            let dc = audio.dc_enabled;
            if widgets::switch(ui, dc, "DC blocker") {
                audio.dc_enabled = !dc;
                *changed = true;
            }
        });
    });
}
