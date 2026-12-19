//! The Signal test bench: the tab itself, the lower columns, the meter card and the detail
//! columns. The engine rows/flow live in `signal/engine.rs`; the mixer, filter and prepared
//! graph live in `signal/mixer.rs`.

use egui::Ui;

use crate::action::Action;
use crate::audio::AudioUi;
use crate::widgets::{self};

use super::*;
mod engine;
mod mixer;

pub(super) use engine::*;
pub(super) use mixer::*;

/// The existing Audio page, laid out as the mockup's first tab: four summary cards, the signal
/// lane, the voices beside the output level, and the filter, prepared graph and diagnostics
/// below the fold.
pub(crate) fn signal_tab(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>) {
    let sample_rate = audio
        .handle
        .as_ref()
        .map_or(audio.sample_rate, |handle| handle.info().sample_rate);
    audio_section(
        ui,
        "Audio engine",
        Some("vn-audio · vn-audio-io · vn-audio-session"),
        Some(
            "Two voices, ADSR envelope, channel strip, mixer, DC blocker and filter. The top \
             shows the device, rate, block and graph state; the output lives in the level card.",
        ),
    );

    signal_engine_rows(ui, audio);
    ui.add_space(14.0);
    signal_flow(ui, audio);
    ui.add_space(12.0);

    let mut changed = false;
    lower_columns(ui, audio, &mut changed, sample_rate);
    ui.add_space(14.0);
    detail_columns(ui, audio, &mut changed, actions);
    if changed {
        audio.push_parameters();
    }
    ui.add_space(12.0);
    widgets::footnote(
        ui,
        "Output only, exact rate without resampling, no ASIO or exclusive mode and no dither in \
         integer PCM. The latency and tail shown are the ones the graph declares; measured device \
         latency belongs to the next stage.",
    );
}

/// The two columns the mockup puts under the signal lane: the voices and their envelope on the
/// left, the output level on the right. The split stays readable while the level meter keeps
/// its own rhythm.
pub(crate) fn lower_columns(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool, sample_rate: u32) {
    let gap = 14.0;
    let width = ui.available_width();
    if width < 1_180.0 {
        mixer_card(ui, audio, changed);
        ui.add_space(10.0);
        meter_card(ui, audio, sample_rate);
        return;
    }
    let left_width = ((width - gap) * 0.58).max(0.0);
    let right_width = (width - gap - left_width).max(0.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            egui::Vec2::new(left_width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(left_width);
                mixer_card(ui, audio, changed);
            },
        );
        ui.add_space(gap);
        ui.allocate_ui_with_layout(
            egui::Vec2::new(right_width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(right_width);
                meter_card(ui, audio, sample_rate);
            },
        );
    });
}

pub(crate) fn meter_card(ui: &mut Ui, audio: &mut AudioUi, sample_rate: u32) {
    let meter = audio.meter_reading();
    let signal_on = audio.signal_on;
    let rejected = audio
        .handle
        .as_ref()
        .map_or(0, |handle| handle.status().rejected_plans());
    let _ = sample_rate;
    if output_meter(
        ui,
        meter,
        signal_on,
        audio.graph.nodes.len(),
        rejected,
        audio.prepared_changed(),
    ) {
        audio.clear_clip();
    }
}

/// The filter, the prepared graph and diagnostics, below the voices and the level.
pub(crate) fn detail_columns(
    ui: &mut Ui,
    audio: &mut AudioUi,
    changed: &mut bool,
    actions: &mut Vec<Action>,
) {
    let gap = 14.0;
    let width = ui.available_width();
    if width < 1_100.0 {
        filter_card(ui, audio, changed);
        ui.add_space(10.0);
        prepared_graph_card(ui, audio);
        ui.add_space(10.0);
        diagnostic_card(ui, audio, actions);
        return;
    }
    let left_width = ((width - gap) * 0.44).max(0.0);
    let right_width = (width - gap - left_width).max(0.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            egui::Vec2::new(left_width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(left_width);
                filter_card(ui, audio, changed);
            },
        );
        ui.add_space(gap);
        ui.allocate_ui_with_layout(
            egui::Vec2::new(right_width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(right_width);
                prepared_graph_card(ui, audio);
                ui.add_space(10.0);
                diagnostic_card(ui, audio, actions);
            },
        );
    });
}
