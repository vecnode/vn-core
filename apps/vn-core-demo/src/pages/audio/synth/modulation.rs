//! The LFO and step-sequencer modulation sources, plus the option lists and labels they
//! share with the arpeggiator and portamento controls.

use egui::Ui;

use vn_audio::{
    ArpPattern, LFO_DEPTH, LFO_PARAMETERS, LFO_PHASE, LFO_RATE, LFO_WAVEFORM, LfoWaveform, ModulationTarget,
    NUM_STEPS as STEP_NUM_STEPS, PortamentoType, STEP_SEQUENCER_PARAMETERS, STEP_SMOOTHING_MS,
    SYNC_DIVISION_LABELS, StepPositionReadback, TempoSync, synced_hz,
};

use crate::audio::{LfoControls, SYNTH_SHARED_LFOS, SynthUi};
use crate::theme;
use vn_ui::audio::{Knob, LfoView, StepSequencerEditor};

use super::*;

pub(crate) fn synth_lfo_card_single(ui: &mut Ui, synth: &mut SynthUi, index: usize, changed: &mut bool) {
    let title = match index {
        0 => "Mono LFO 1",
        1 => "Mono LFO 2",
        _ => "Poly LFO",
    };
    let meta = if index + 1 == synth.lfos.len() {
        "per voice"
    } else {
        "shared"
    };
    let info = if index < SYNTH_SHARED_LFOS {
        "A shared mono LFO runs before the voices; it can run free or sync to the shared BPM and \
         choose Free, Retrigger or Sync to playhead. The depth control sets how much reaches its \
         routes."
    } else {
        "The polyphonic LFO restarts inside each voice on note-on; it can run free or sync to the \
         shared BPM. The depth control sets how much reaches its routes."
    };
    let tempo_bpm = synth.tempo_bpm;
    synth_card(ui, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(ui, title, meta, info);
        let sync_options = tempo_sync_options();
        let divisions = division_options();
        let retriggers = retrigger_options();
        let context = LfoCardContext {
            tempo_bpm,
            sync_options: &sync_options,
            divisions: &divisions,
            retriggers: &retriggers,
        };
        let Some(lfo) = synth.lfos.get_mut(index) else {
            return;
        };
        synth_lfo_controls(ui, index, lfo, &context, changed);
    });
}

pub(crate) struct LfoCardContext<'a> {
    tempo_bpm: f64,
    sync_options: &'a [(f64, String)],
    divisions: &'a [(f64, String)],
    retriggers: &'a [(f64, String)],
}

pub(crate) fn synth_lfo_controls(
    ui: &mut Ui,
    index: usize,
    lfo: &mut LfoControls,
    context: &LfoCardContext<'_>,
    changed: &mut bool,
) {
    let palette = theme::palette(ui.ctx());
    let (rate_target, depth_target) = match index {
        0 => (
            ModulationTarget::MonoLfo1Frequency,
            ModulationTarget::MonoLfo1Amplitude,
        ),
        1 => (
            ModulationTarget::MonoLfo2Frequency,
            ModulationTarget::MonoLfo2Amplitude,
        ),
        _ => (
            ModulationTarget::PolyLfoFrequency,
            ModulationTarget::PolyLfoAmplitude,
        ),
    };
    let waveform = LfoWaveform::from_code(lfo.waveform).unwrap_or(LfoWaveform::Sine);
    LfoView::new(waveform)
        .cycles(2)
        .depth_percent(lfo.depth_percent)
        .height(28.0)
        .show(ui);
    let selector_width = (ui.available_width() - 145.0).max(64.0);
    let sync = TempoSync::from_code(lfo.sync).unwrap_or(TempoSync::Seconds);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        *changed |= parameter_cycler_width(
            ui,
            LFO_PARAMETERS,
            LFO_WAVEFORM,
            &mut lfo.waveform,
            &format!("synth-lfo-wave-{index}"),
            selector_width,
        );
        if sync.is_synced() {
            *changed |= compact_dropdown(
                ui,
                format!("synth-lfo-division-{index}"),
                &mut lfo.tempo,
                context.divisions,
                48.0,
            );
        } else {
            *changed |= parameter_knob_narrow(
                ui,
                LFO_PARAMETERS,
                LFO_RATE,
                &mut lfo.rate_hz,
                Some(rate_target),
                35.0,
            );
        }
        *changed |= parameter_knob_narrow(
            ui,
            LFO_PARAMETERS,
            LFO_DEPTH,
            &mut lfo.depth_percent,
            Some(depth_target),
            35.0,
        );
        *changed |= parameter_knob_narrow(ui, LFO_PARAMETERS, LFO_PHASE, &mut lfo.phase_percent, None, 35.0);
        let menu = compact_menu_button(ui, "…", |ui| {
            ui.set_min_width(180.0);
            ui.horizontal(|ui| {
                micro_label(ui, "sync", palette.text_4);
                *changed |= compact_dropdown(
                    ui,
                    format!("synth-lfo-sync-{index}"),
                    &mut lfo.sync,
                    context.sync_options,
                    84.0,
                );
                let sync = TempoSync::from_code(lfo.sync).unwrap_or(TempoSync::Seconds);
                if sync.is_synced() {
                    *changed |= compact_dropdown(
                        ui,
                        format!("synth-lfo-menu-division-{index}"),
                        &mut lfo.tempo,
                        context.divisions,
                        64.0,
                    );
                }
            });
            if index < SYNTH_SHARED_LFOS {
                ui.horizontal(|ui| {
                    micro_label(ui, "trigger", palette.text_4);
                    *changed |= compact_dropdown(
                        ui,
                        format!("synth-lfo-retrigger-{index}"),
                        &mut lfo.retrigger,
                        context.retriggers,
                        108.0,
                    );
                });
            }
            let sync = TempoSync::from_code(lfo.sync).unwrap_or(TempoSync::Seconds);
            if sync.is_synced() {
                let hz = synced_hz(
                    context.tempo_bpm,
                    lfo.tempo.round().clamp(0.0, 11.0) as usize,
                    sync,
                );
                caption(ui, &format!("{hz:.2} Hz"));
            }
        });
        menu.response.on_hover_text("Sync, trigger and tempo division");
    });
}

pub(crate) fn synth_step_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_card(ui, |ui| {
        ui.set_width(ui.available_width());
        let palette = theme::palette(ui.ctx());
        let sync_options = tempo_sync_options();
        let divisions = division_options();
        let retriggers = retrigger_options();
        let sync = TempoSync::from_code(synth.step.sync).unwrap_or(TempoSync::Seconds);
        let steps = synth.step.num_steps.round().clamp(1.0, 32.0) as usize;
        let division = if sync.is_synced() {
            divisions
                .iter()
                .find(|(value, _)| (*value - synth.step.tempo.round()).abs() < 1e-9)
                .map_or_else(|| format!("{:.0}", synth.step.tempo), |(_, label)| label.clone())
        } else {
            "free".to_owned()
        };
        card_header_info(
            ui,
            "Step sequencer",
            &format!("{steps} steps · {division}"),
            "Click or drag the bars to edit a signed step. The smoothed sequence is a route \
             source; add a Step seq → Cutoff route to use it. Retrigger resets on a note; Sync to \
             playhead aligns the next reset to the shared tempo grid.",
        );
        let playhead = synth
            .step_position
            .as_ref()
            .and_then(StepPositionReadback::position)
            .unwrap_or(0);
        *changed |= StepSequencerEditor::new(&mut synth.step.pattern[..steps])
            .playhead(playhead)
            .height(28.0)
            .show(ui);
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            *changed |= parameter_knob_narrow(
                ui,
                STEP_SEQUENCER_PARAMETERS,
                STEP_NUM_STEPS,
                &mut synth.step.num_steps,
                None,
                44.0,
            );
            let sync = TempoSync::from_code(synth.step.sync).unwrap_or(TempoSync::Seconds);
            if sync.is_synced() {
                let division_label = divisions
                    .iter()
                    .find(|(value, _)| (*value - synth.step.tempo.round()).abs() < 1e-9)
                    .map_or_else(|| format!("{:.0}", synth.step.tempo), |(_, label)| label.clone());
                *changed |= Knob::new("Rate", &mut synth.step.tempo, 0.0, 11.0)
                    .decimals(0)
                    .small()
                    .width(44.0)
                    .display_value(&division_label)
                    .show(ui);
            } else {
                *changed |= Knob::new("Rate", &mut synth.step.free_hz, 0.5, 20.0)
                    .unit("Hz")
                    .decimals(2)
                    .logarithmic(true)
                    .small()
                    .width(44.0)
                    .show(ui);
            }
            *changed |= parameter_knob_narrow(
                ui,
                STEP_SEQUENCER_PARAMETERS,
                STEP_SMOOTHING_MS,
                &mut synth.step.smoothing_ms,
                None,
                44.0,
            );
            let menu = compact_menu_button(ui, "…", |ui| {
                ui.set_min_width(200.0);
                ui.horizontal(|ui| {
                    micro_label(ui, "sync", palette.text_4);
                    *changed |=
                        compact_dropdown(ui, "synth-step-sync", &mut synth.step.sync, &sync_options, 86.0);
                });
                ui.horizontal(|ui| {
                    micro_label(ui, "trigger", palette.text_4);
                    *changed |= compact_dropdown(
                        ui,
                        "synth-step-retrigger",
                        &mut synth.step.retrigger,
                        &retriggers,
                        108.0,
                    );
                });
                let sync = TempoSync::from_code(synth.step.sync).unwrap_or(TempoSync::Seconds);
                if sync.is_synced() {
                    caption(
                        ui,
                        &format!(
                            "Division {:.0} uses {:.0} BPM.",
                            synth.step.tempo, synth.tempo_bpm
                        ),
                    );
                }
            });
            menu.response.on_hover_text("Sync, rate and trigger");
        });
    });
}

pub(crate) fn arp_pattern_label(pattern: ArpPattern) -> &'static str {
    match pattern {
        ArpPattern::Up => "Up",
        ArpPattern::Down => "Down",
        ArpPattern::UpDown => "Up-down",
        ArpPattern::AsPlayed => "As played",
        ArpPattern::Random => "Random",
    }
}

pub(crate) fn tempo_sync_options() -> Vec<(f64, String)> {
    TempoSync::ALL
        .iter()
        .map(|sync| (sync.code(), sync.label().to_owned()))
        .collect()
}

pub(crate) fn division_options() -> Vec<(f64, String)> {
    SYNC_DIVISION_LABELS
        .iter()
        .enumerate()
        .map(|(index, label)| (index as f64, (*label).to_owned()))
        .collect()
}

pub(crate) fn retrigger_options() -> Vec<(f64, String)> {
    [
        (0.0, "Free".to_owned()),
        (1.0, "Retrigger".to_owned()),
        (2.0, "Sync to playhead".to_owned()),
    ]
    .to_vec()
}

pub(crate) fn portamento_label(code: f64) -> &'static str {
    match PortamentoType::from_code(code) {
        Some(PortamentoType::Off) => "Off",
        Some(PortamentoType::Auto) => "Auto",
        Some(PortamentoType::On) => "On",
        None => "Off",
    }
}

pub(crate) fn portamento_options() -> Vec<(f64, String)> {
    PortamentoType::ALL
        .iter()
        .map(|kind| (kind.code(), portamento_label(kind.code()).to_owned()))
        .collect()
}
