//! Signal-bench engine controls: engine rows, action buttons, device/rate/latency/graph
//! rows and the reference signal-flow diagram.

use egui::{RichText, Ui};

use vn_audio::NodeKey;

use crate::action::Action;
use crate::audio::{AudioUi, BUFFER_FRAMES, MAX_BLOCK_FRAMES, SAMPLE_RATES};
use crate::icons::Icon;
use crate::theme;
use crate::widgets::{self, ButtonKind, Tone};

use super::*;

pub(crate) fn signal_engine_rows(ui: &mut Ui, audio: &mut AudioUi) {
    engine_rows(ui, audio, EngineRowsLast::Graph);
}

pub(crate) fn engine_action_buttons(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>) {
    if widgets::button_with(
        ui,
        ButtonKind::Ghost,
        Some(Icon::Refresh),
        "Refresh",
        !audio.refreshing,
    )
    .clicked()
    {
        audio.refreshing = true;
        actions.push(Action::AudioRefreshDevices);
    }
    if widgets::button_with(
        ui,
        ButtonKind::Secondary,
        Some(Icon::Stop),
        "Close output",
        audio.is_active(),
    )
    .clicked()
    {
        actions.push(Action::AudioStop);
    }
    let start_label = if audio.starting {
        "Opening…"
    } else if audio.is_running() {
        "Restart output"
    } else {
        "Open output"
    };
    let start_kind = if audio.is_running() {
        ButtonKind::Secondary
    } else {
        ButtonKind::Primary
    };
    if widgets::button_with(ui, start_kind, Some(Icon::Play), start_label, !audio.starting).clicked() {
        audio.starting = true;
        actions.push(Action::AudioStart {
            device: audio.device.clone(),
            sample_rate: audio.sample_rate,
            buffer_frames: audio.buffer_frames,
        });
    }
}

pub(crate) fn engine_device_row(ui: &mut Ui, audio: &mut AudioUi) {
    let meta = if audio.handle.is_some() { "open" } else { "default" };
    let support = if audio.devices.is_empty() {
        "The list is still empty. Refresh asks the system again.".to_owned()
    } else if let Some(handle) = &audio.handle {
        let info = handle.info();
        format!("{} channels · {}", info.channels, info.sample_format)
    } else {
        "output only · the system chooses the format".to_owned()
    };
    engine_row(ui, "Device", meta, &support, |ui| {
        let device_options: Vec<(Option<String>, String)> =
            std::iter::once((None, "System default".to_owned()))
                .chain(audio.devices.iter().map(|device| {
                    let label = if device.is_default {
                        format!("{} (default)", device.name)
                    } else {
                        device.name.clone()
                    };
                    (Some(device.name.clone()), label)
                }))
                .collect();
        widgets::dropdown(ui, "audio-device", &mut audio.device, &device_options);
    });
}

pub(crate) fn engine_rate_row(ui: &mut Ui, audio: &mut AudioUi) {
    let support = format!("no implicit resampling · engine {MAX_BLOCK_FRAMES} f");
    engine_row(ui, "Rate & block", "exact", &support, |ui| {
        let width = ((ui.available_width() - 8.0) / 2.0).max(80.0);
        let rate_options: Vec<(u32, String)> = SAMPLE_RATES
            .iter()
            .map(|rate| (*rate, format!("{rate} Hz")))
            .collect();
        let buffer_options: Vec<(Option<u32>, String)> = BUFFER_FRAMES
            .iter()
            .map(|frames| (*frames, buffer_label(*frames)))
            .collect();
        ui.horizontal(|ui| {
            compact_dropdown(ui, "audio-rate", &mut audio.sample_rate, &rate_options, width);
            compact_dropdown(
                ui,
                "audio-buffer",
                &mut audio.buffer_frames,
                &buffer_options,
                width,
            );
        });
    });
}

pub(crate) fn engine_latency_row(ui: &mut Ui, audio: &mut AudioUi) {
    let sample_rate = audio
        .handle
        .as_ref()
        .map_or(audio.sample_rate, |handle| handle.info().sample_rate);
    let (latency, tail) =
        audio
            .handle
            .as_ref()
            .map_or((audio.graph.latency_frames, audio.graph.tail), |handle| {
                let status = handle.status();
                (status.latency_frames() as usize, status.tail())
            });
    let support = format!("graph latency · tail {}", tail_text(tail, sample_rate));
    engine_row(ui, "Declared latency", "not measured", &support, |ui| {
        stat_value(
            ui,
            &format!("{latency} f · {:.1} ms", frames_to_ms(latency, sample_rate)),
        );
    });
}

pub(crate) fn engine_graph_row(ui: &mut Ui, audio: &mut AudioUi) {
    let (state, tone) = if audio.handle.is_some() {
        if audio.prepared_changed() {
            ("prepared", Tone::Accent)
        } else if audio
            .handle
            .as_ref()
            .is_some_and(|handle| handle.status().rejected_plans() > 0)
        {
            ("attention", Tone::Warn)
        } else {
            ("stable", Tone::Ok)
        }
    } else {
        ("ready", Tone::Slate)
    };
    let rejected = audio
        .handle
        .as_ref()
        .map_or(0, |handle| handle.status().rejected_plans());
    let support = if audio.prepared_changed() {
        "1 change prepared; the current graph keeps playing".to_owned()
    } else if rejected > 0 {
        format!("{rejected} plans rejected")
    } else {
        "stable keys · the graph never blocks the callback".to_owned()
    };
    engine_row(ui, "Graph", "in use", &support, |ui| {
        ui.horizontal(|ui| {
            stat_value(ui, &format!("{} nodes", audio.graph.nodes.len()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                state_pill(ui, state, tone);
            });
        });
    });
}

#[derive(Clone, Copy)]
pub(crate) struct FlowNode {
    key: Option<NodeKey>,
    name: &'static str,
    code: &'static str,
}

pub(crate) fn reference_flow(filter_key: NodeKey) -> [FlowNode; 10] {
    [
        FlowNode {
            key: Some(crate::audio::SIGNAL_A_KEY),
            name: "Signal A",
            code: "voice.a",
        },
        FlowNode {
            key: Some(crate::audio::ENVELOPE_A_KEY),
            name: "Envelope A",
            code: "env.a",
        },
        FlowNode {
            key: Some(crate::audio::STRIP_A_KEY),
            name: "Channel A",
            code: "chan.a",
        },
        FlowNode {
            key: Some(crate::audio::SIGNAL_B_KEY),
            name: "Signal B",
            code: "voice.b",
        },
        FlowNode {
            key: Some(crate::audio::ENVELOPE_B_KEY),
            name: "Envelope B",
            code: "env.b",
        },
        FlowNode {
            key: Some(crate::audio::STRIP_B_KEY),
            name: "Channel B",
            code: "chan.b",
        },
        FlowNode {
            key: Some(crate::audio::MIXER_KEY),
            name: "Mixer",
            code: "mixer",
        },
        FlowNode {
            key: Some(crate::audio::DC_KEY),
            name: "DC blocker",
            code: "dc",
        },
        FlowNode {
            key: Some(filter_key),
            name: "Filter",
            code: "filter",
        },
        FlowNode {
            key: None,
            name: "Output",
            code: "out",
        },
    ]
}

pub(crate) fn signal_flow(ui: &mut Ui, audio: &AudioUi) {
    let sample_rate = audio
        .handle
        .as_ref()
        .map_or(audio.sample_rate, |handle| handle.info().sample_rate);
    let latency = audio
        .handle
        .as_ref()
        .map_or(audio.graph.latency_frames, |handle| {
            handle.status().latency_frames() as usize
        });
    let hint = format!("{} nodes · master path {latency} f", audio.graph.nodes.len());
    audio_section(ui, "Signal flow", Some(&hint), None);
    let nodes = reference_flow(audio.filter_key);
    flow_row(ui, "Voice A", &nodes[0..3], false, audio, sample_rate);
    ui.add_space(8.0);
    flow_row(ui, "Voice B", &nodes[3..6], false, audio, sample_rate);
    ui.add_space(8.0);
    flow_row(ui, "Master", &nodes[6..], true, audio, sample_rate);
}

pub(crate) fn flow_row(
    ui: &mut Ui,
    label: &str,
    nodes: &[FlowNode],
    master: bool,
    audio: &AudioUi,
    sample_rate: u32,
) {
    let palette = theme::palette(ui.ctx());
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            egui::Vec2::new(82.0, 74.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(82.0);
                ui.set_max_width(82.0);
                mono_caption(ui, &label.to_uppercase(), palette.text_4);
            },
        );
        ui.add_space(6.0);
        let available = ui.available_width();
        let gap = 22.0;
        let count = nodes.len().max(1) as f32;
        let node_width = ((available - gap * (count - 1.0)) / count).max(96.0);
        for (index, node) in nodes.iter().enumerate() {
            if index > 0 {
                flow_arrow(ui);
            }
            flow_node(ui, node, master, node_width, audio, sample_rate);
        }
    });
}

pub(crate) fn flow_arrow(ui: &mut Ui) {
    let palette = theme::palette(ui.ctx());
    ui.label(
        RichText::new("→")
            .font(egui::FontId::new(theme::CAPTION, egui::FontFamily::Monospace))
            .color(palette.text_4),
    );
}

pub(crate) fn flow_node(
    ui: &mut Ui,
    node: &FlowNode,
    master: bool,
    width: f32,
    audio: &AudioUi,
    sample_rate: u32,
) {
    let palette = theme::palette(ui.ctx());
    let timing = node.key.and_then(|key| audio.graph.node(key));
    let latency = timing.map_or_else(|| "—".to_owned(), |timing| format!("{} f", timing.latency_frames));
    let tail = timing.map_or_else(|| "—".to_owned(), |timing| tail_text(timing.tail, sample_rate));
    let accent = if master { palette.ok } else { palette.accent };
    let response = egui::Frame::new()
        .fill(palette.surface_2)
        .stroke(egui::Stroke::new(1.0, palette.border))
        .corner_radius(theme::radius_small())
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width((width - 20.0).max(80.0));
                ui.spacing_mut().item_spacing.y = 3.0;
                mono_caption(ui, &format!("{} · NodeKey", node.code), palette.text_4);
                ui.label(RichText::new(node.name).size(11.5).strong().color(palette.text));
                mono_caption(ui, &format!("{latency} · tail {tail}"), palette.text_3);
            });
        });
    let rect = response.response.rect;
    if ui.is_rect_visible(rect) {
        let bar = egui::Rect::from_min_max(rect.min, egui::pos2(rect.left() + 2.0, rect.bottom()));
        ui.painter().rect_filled(bar, egui::CornerRadius::same(1), accent);
    }
}
