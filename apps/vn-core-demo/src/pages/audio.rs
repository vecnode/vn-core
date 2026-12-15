//! The Audio page: one live engine, one device, one honest meter.

use egui::{RichText, Ui};

use vn_audio::{
    ATTACK, CUTOFF, ChannelStrip, DECAY, DcBlocker, ENABLED, Envelope, FILTER_FORM, FILTER_TYPE, FREQUENCY,
    Filter, GAIN_DB, MASTER_GAIN_DB, Mixer, NodeKey, PAN, ParameterDescriptor, ParameterFormat, ParameterId,
    ParameterKind, ParameterScale, Q, RELEASE, SUSTAIN, Signal, Tail, WAVEFORM, Waveform,
};

use crate::action::{Action, Screen};
use crate::audio::{
    AudioTab, AudioUi, BUFFER_FRAMES, ChannelUi, FADE_MS, GraphTransition, MAX_BLOCK_FRAMES, MeterReading,
    SAMPLE_RATES, SPECTRUM_SMOOTHING, SPECTRUM_WINDOWS, SpectrumChannel,
};
use crate::icons::Icon;
use crate::theme;
use crate::widgets::{self, ButtonKind, Tone};
use crate::window::Window;
use crate::world::World;
use vn_ui::chart::SpectrumChart;

/// The bottom of the meter's scale; anything quieter reads as silence.
const METER_FLOOR_DB: f64 = -60.0;

/// Draw the Audio page and return the control changes the shell must carry out.
pub fn show(window: &mut Window, ui: &mut Ui, _world: &World) -> Vec<Action> {
    let mut actions = Vec::new();
    {
        let audio = &mut window.audio;
        audio.reclaim_retired();
        audio.pump_spectrum();
        if !audio.devices_requested {
            audio.devices_requested = true;
            audio.refreshing = true;
            actions.push(Action::AudioRefreshDevices);
        }
    }

    audio_tabs(ui, &mut window.audio);
    match window.audio.tab {
        AudioTab::Signal => signal_tab(ui, &mut window.audio, &mut actions),
        AudioTab::Analysis => analysis_tab(ui, &mut window.audio, &mut actions),
    }
    actions
}

/// The two views of the Audio page. The tab semantics are exposed to accessibility exactly like
/// the existing Ollama dock's tabs.
fn audio_tabs(ui: &mut Ui, audio: &mut AudioUi) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if audio_tab_button(ui, audio.tab == AudioTab::Signal, "Sinal & mixer").clicked() {
            audio.tab = AudioTab::Signal;
        }
        if audio_tab_button(ui, audio.tab == AudioTab::Analysis, "Análise").clicked() {
            audio.tab = AudioTab::Analysis;
        }
    });
    ui.add_space(2.0);
}

fn audio_tab_button(ui: &mut Ui, selected: bool, label: &str) -> egui::Response {
    let palette = theme::palette(ui.ctx());
    let colour = if selected { palette.text } else { palette.text_3 };
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        egui::FontId::proportional(theme::BODY_SMALL),
        colour,
    );
    let width = galley.size().x + 38.0;
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::new(width, 38.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, label));
    if ui.is_rect_visible(rect) {
        if selected {
            ui.painter()
                .rect_filled(rect, egui::CornerRadius::same(4), palette.surface);
        } else if response.hovered() {
            ui.painter()
                .rect_filled(rect, egui::CornerRadius::same(4), palette.surface_2);
        }
        ui.painter().galley(
            egui::pos2(rect.left() + 19.0, rect.center().y - galley.size().y / 2.0),
            galley,
            colour,
        );
        if selected {
            let underline = egui::Rect::from_min_max(
                egui::pos2(rect.left() + 12.0, rect.bottom() - 2.0),
                egui::pos2(rect.right() - 12.0, rect.bottom()),
            );
            ui.painter()
                .rect_filled(underline, egui::CornerRadius::same(1), palette.accent);
        }
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The existing Audio page: signal chain, mixer, filter, graph and meter.
fn signal_tab(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>) {
    let sample_rate = audio
        .handle
        .as_ref()
        .map_or(audio.sample_rate, |handle| handle.info().sample_rate);
    let hint = format!("{sample_rate} Hz · estéreo · bloco {MAX_BLOCK_FRAMES}");
    widgets::section(
        ui,
        "Motor de áudio",
        Some(&hint),
        Some(
            "Dois canais, um barramento mestre e um grafo que se prepara antes de trocar. \
             O motor é preparado fora do callback; o callback só processa, converte e publica \
             contadores.",
        ),
    );

    engine_strip(ui, audio, actions);
    ui.add_space(10.0);
    signal_flow(ui, audio);
    ui.add_space(10.0);

    let mut changed = false;
    lower_columns(ui, audio, &mut changed, actions);
    if changed {
        audio.push_parameters();
    }
    ui.add_space(12.0);
    widgets::footnote(
        ui,
        "Saída apenas, taxa exata sem reamostragem, sem ASIO nem modo exclusivo e sem dither em \
         PCM inteiro. A latência e a cauda mostradas são as que o grafo declara; a latência \
         medida do dispositivo pertence à fase seguinte.",
    );
}

/// The compact analysis view: the live spectrum plus the device, timing and diagnostic facts
/// that matter while tuning. It is deliberately not a second console.
fn analysis_tab(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>) {
    let sample_rate = audio
        .handle
        .as_ref()
        .map_or(audio.sample_rate, |handle| handle.info().sample_rate);
    let hint = format!("{sample_rate} Hz · espectro · dispositivo");
    widgets::section(
        ui,
        "Análise",
        Some(&hint),
        Some(
            "O espectro é calculado no controle a partir de um tap limitado da saída do motor. \
             O callback só copia frames; nenhum FFT, plano ou scratch de análise entra no motor. \
             A aba também mostra o dispositivo, o bloco, a latência declarada e o diagnóstico.",
        ),
    );

    widgets::card(ui, |ui| {
        let palette = theme::palette(ui.ctx());
        let previous_window = audio.spectrum_window_frames;
        let previous_smoothing = audio.spectrum_smoothing_percent;
        if audio.spectrum_channels() < 2 {
            audio.spectrum_channel = SpectrumChannel::Left;
        }
        let channel_label = match audio.spectrum_channel {
            SpectrumChannel::Left => "L",
            SpectrumChannel::Right => "R",
        };
        ui.horizontal(|ui| {
            widgets::micro_label(ui, &format!("espectro · canal {channel_label}"), palette.text_4);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (label, tone) = if audio.spectrum_windows() > 0 {
                    ("janela atual", Tone::Ok)
                } else if audio.is_running() {
                    ("à espera", Tone::Slate)
                } else {
                    ("sem saída", Tone::Slate)
                };
                state_pill(ui, label, tone);
            });
        });
        let channel_options = [
            (SpectrumChannel::Left, "L".to_owned()),
            (SpectrumChannel::Right, "R".to_owned()),
        ];
        let window_options: Vec<(usize, String)> = SPECTRUM_WINDOWS
            .iter()
            .map(|frames| (*frames, format!("{frames} f")))
            .collect();
        let smoothing_options: Vec<(usize, String)> = SPECTRUM_SMOOTHING
            .iter()
            .map(|percent| {
                (
                    *percent,
                    if *percent == 0 {
                        "desligada".to_owned()
                    } else {
                        format!("{percent}%")
                    },
                )
            })
            .collect();
        ui.horizontal_wrapped(|ui| {
            widgets::caption(ui, "canal");
            widgets::dropdown(
                ui,
                "analysis-channel",
                &mut audio.spectrum_channel,
                &channel_options,
            );
            widgets::caption(ui, "janela");
            widgets::dropdown(
                ui,
                "analysis-window",
                &mut audio.spectrum_window_frames,
                &window_options,
            );
            widgets::caption(ui, "suavização");
            widgets::dropdown(
                ui,
                "analysis-smoothing",
                &mut audio.spectrum_smoothing_percent,
                &smoothing_options,
            );
        });
        if previous_window != audio.spectrum_window_frames
            || previous_smoothing != audio.spectrum_smoothing_percent
        {
            audio.rebuild_spectrum();
        }
        ui.add_space(6.0);
        let windows = audio.spectrum_windows();
        let bins = audio.spectrum_bins();
        let bin_hz = audio.spectrum_bin_hz();
        let peak = audio.spectrum_peak();
        if windows > 0
            && let (Some(bins), Some(bin_hz)) = (bins, bin_hz)
        {
            let mut chart = SpectrumChart::new(bins, bin_hz)
                .height(230.0)
                .frequency_range(20.0, 20_000.0)
                .db_range(-120.0, 0.0);
            if let Some(peak) = peak {
                chart = chart.marker(peak.frequency_hz, peak.db);
            }
            let response = chart.show(ui);
            if let Some(peak) = peak {
                widgets::caption(
                    ui,
                    &format!(
                        "pico {:.1} Hz · {:.1} dBFS · {:.1} Hz/bin · {} bins · {} janelas",
                        peak.frequency_hz, peak.db, bin_hz, response.points, windows
                    ),
                );
            } else {
                widgets::caption(
                    ui,
                    &format!("silêncio abaixo de -160 dBFS · {bin_hz:.1} Hz/bin · {windows} janelas"),
                );
            }
        } else {
            let _ = SpectrumChart::new(&[], 0.0).height(230.0).show(ui);
            let message = if audio.is_running() {
                format!(
                    "A aguardar a primeira janela de {} frames.",
                    audio.spectrum_window_frames
                )
            } else {
                "Abre a saída e toca sinal para ver o espectro.".to_owned()
            };
            widgets::caption(ui, &message);
        }
        if audio.spectrum_dropped_frames() > 0 {
            widgets::caption(
                ui,
                &format!(
                    "{} frames ficaram fora do tap porque o anel estava cheio.",
                    audio.spectrum_dropped_frames()
                ),
            );
        }
    });
    ui.add_space(10.0);
    engine_strip(ui, audio, actions);
    ui.add_space(10.0);
    diagnostic_card(ui, audio, actions);
    ui.add_space(12.0);
    widgets::footnote(
        ui,
        "Espectro da saída do motor: a janela é Hann, o FFT acontece fora do callback e o tap é \
         limitado. A latência e a cauda continuam sendo as declaradas pelo grafo; a latência \
         medida do dispositivo pertence à fase de hardware.",
    );
}

/// The lower half: the mixer and filter on the left, the prepared graph and status on the
/// right. The split keeps the two-channel controls readable while the right cards stay narrow.
fn lower_columns(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool, actions: &mut Vec<Action>) {
    let gap = 14.0;
    let width = ui.available_width();
    let sample_rate = audio
        .handle
        .as_ref()
        .map_or(audio.sample_rate, |handle| handle.info().sample_rate);
    if width < 1_180.0 {
        left_column(ui, audio, changed);
        ui.add_space(10.0);
        right_column(ui, audio, actions, sample_rate);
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
                left_column(ui, audio, changed);
            },
        );
        ui.add_space(gap);
        ui.allocate_ui_with_layout(
            egui::Vec2::new(right_width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(right_width);
                right_column(ui, audio, actions, sample_rate);
            },
        );
    });
}

fn left_column(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
    mixer_card(ui, audio, changed);
    ui.add_space(10.0);
    filter_card(ui, audio, changed);
}

fn right_column(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>, sample_rate: u32) {
    prepared_graph_card(ui, audio);
    ui.add_space(10.0);
    let meter = audio.meter_reading();
    let signal_on = audio.signal_on;
    if output_meter(ui, meter, signal_on, sample_rate) {
        audio.clear_clip();
    }
    ui.add_space(10.0);
    diagnostic_card(ui, audio, actions);
}

fn engine_strip(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>) {
    widgets::card(ui, |ui| {
        ui.columns(4, |columns| {
            engine_device(&mut columns[0], audio);
            engine_rate(&mut columns[1], audio);
            engine_timing(&mut columns[2], audio);
            engine_graph(&mut columns[3], audio);
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button_with(
                    ui,
                    ButtonKind::Ghost,
                    Some(Icon::Refresh),
                    "Atualizar",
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
                    "Fechar saída",
                    audio.is_active(),
                )
                .clicked()
                {
                    actions.push(Action::AudioStop);
                }
                let start_label = if audio.starting {
                    "A abrir…"
                } else if audio.is_running() {
                    "Reiniciar saída"
                } else {
                    "Abrir saída"
                };
                let start_kind = if audio.is_running() {
                    ButtonKind::Secondary
                } else {
                    ButtonKind::Primary
                };
                if widgets::button_with(ui, start_kind, Some(Icon::Play), start_label, !audio.starting)
                    .clicked()
                {
                    audio.starting = true;
                    actions.push(Action::AudioStart {
                        device: audio.device.clone(),
                        sample_rate: audio.sample_rate,
                        buffer_frames: audio.buffer_frames,
                    });
                }
            });
        });
        ui.add_space(4.0);
        widgets::caption(
            ui,
            "Alterar dispositivo, taxa ou buffer aplica-se ao reiniciar. A saída abre \
             silenciosa; o callback nunca abre nem fecha o dispositivo.",
        );
    });
}

fn engine_device(ui: &mut Ui, audio: &mut AudioUi) {
    let palette = theme::palette(ui.ctx());
    widgets::micro_label(ui, "dispositivo", palette.text_4);
    let device_options: Vec<(Option<String>, String)> =
        std::iter::once((None, "Predefinição do sistema".to_owned()))
            .chain(audio.devices.iter().map(|device| {
                let label = if device.is_default {
                    format!("{} (predefinição)", device.name)
                } else {
                    device.name.clone()
                };
                (Some(device.name.clone()), label)
            }))
            .collect();
    widgets::dropdown(ui, "audio-device", &mut audio.device, &device_options);
    if audio.devices.is_empty() {
        widgets::caption(
            ui,
            "A lista ainda está vazia. «Atualizar» volta a perguntar ao sistema.",
        );
    } else if let Some(handle) = &audio.handle {
        let info = handle.info();
        widgets::caption(ui, &format!("{} canais · {}", info.channels, info.sample_format));
    } else {
        widgets::caption(ui, "saída apenas · o sistema escolhe o formato");
    }
}

fn engine_rate(ui: &mut Ui, audio: &mut AudioUi) {
    let palette = theme::palette(ui.ctx());
    widgets::micro_label(ui, "taxa e bloco", palette.text_4);
    ui.columns(2, |columns| {
        widgets::micro_label(&mut columns[0], "taxa", palette.text_4);
        let rate_options: Vec<(u32, String)> = SAMPLE_RATES
            .iter()
            .map(|rate| (*rate, format!("{rate} Hz")))
            .collect();
        widgets::dropdown(
            &mut columns[0],
            "audio-rate",
            &mut audio.sample_rate,
            &rate_options,
        );
        widgets::micro_label(&mut columns[1], "bloco", palette.text_4);
        let buffer_options: Vec<(Option<u32>, String)> = BUFFER_FRAMES
            .iter()
            .map(|frames| (*frames, buffer_label(*frames)))
            .collect();
        widgets::dropdown(
            &mut columns[1],
            "audio-buffer",
            &mut audio.buffer_frames,
            &buffer_options,
        );
    });
    widgets::caption(
        ui,
        &format!("buffer do sistema · motor {MAX_BLOCK_FRAMES} frames"),
    );
}

fn engine_timing(ui: &mut Ui, audio: &AudioUi) {
    let palette = theme::palette(ui.ctx());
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
    widgets::micro_label(ui, "latência e cauda", palette.text_4);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("{latency} f"))
                .font(egui::FontId::proportional(26.0))
                .strong()
                .color(palette.text),
        );
        ui.label(
            RichText::new(format!("{:.1} ms", frames_to_ms(latency, sample_rate)))
                .size(theme::CAPTION)
                .color(palette.text_3),
        );
    });
    widgets::caption(
        ui,
        &format!("latência do motor · cauda {}", tail_text(tail, sample_rate)),
    );
}

fn engine_graph(ui: &mut Ui, audio: &AudioUi) {
    let palette = theme::palette(ui.ctx());
    widgets::micro_label(ui, "grafo", palette.text_4);
    let (state, tone) = if audio.handle.is_some() {
        if audio.prepared_changed() {
            ("preparado", Tone::Accent)
        } else if audio
            .handle
            .as_ref()
            .is_some_and(|handle| handle.status().rejected_plans() > 0)
        {
            ("atenção", Tone::Warn)
        } else {
            ("estável", Tone::Ok)
        }
    } else {
        ("pronto", Tone::Slate)
    };
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("{} nós", audio.graph.nodes.len()))
                .font(egui::FontId::proportional(22.0))
                .strong()
                .color(palette.text),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            state_pill(ui, state, tone);
        });
    });
    let change = if audio.prepared_changed() {
        "1 alteração preparada"
    } else {
        "chaves estáveis"
    };
    widgets::caption(ui, &format!("{change} · o grafo não trava o callback"));
}

#[derive(Clone, Copy)]
struct FlowNode {
    key: Option<NodeKey>,
    name: &'static str,
    code: &'static str,
    source: bool,
}

fn reference_flow(filter_key: NodeKey) -> [FlowNode; 10] {
    [
        FlowNode {
            key: Some(crate::audio::SIGNAL_A_KEY),
            name: "Sinal A",
            code: "a.sinal",
            source: true,
        },
        FlowNode {
            key: Some(crate::audio::ENVELOPE_A_KEY),
            name: "Envelope A",
            code: "a.env",
            source: false,
        },
        FlowNode {
            key: Some(crate::audio::STRIP_A_KEY),
            name: "Canal A",
            code: "a.canal",
            source: false,
        },
        FlowNode {
            key: Some(crate::audio::SIGNAL_B_KEY),
            name: "Sinal B",
            code: "b.sinal",
            source: true,
        },
        FlowNode {
            key: Some(crate::audio::ENVELOPE_B_KEY),
            name: "Envelope B",
            code: "b.env",
            source: false,
        },
        FlowNode {
            key: Some(crate::audio::STRIP_B_KEY),
            name: "Canal B",
            code: "b.canal",
            source: false,
        },
        FlowNode {
            key: Some(crate::audio::MIXER_KEY),
            name: "Mixer",
            code: "mestre.mix",
            source: false,
        },
        FlowNode {
            key: Some(crate::audio::DC_KEY),
            name: "Bloqueador DC",
            code: "mestre.dc",
            source: false,
        },
        FlowNode {
            key: Some(filter_key),
            name: "Filtro",
            code: "mestre.filtro",
            source: false,
        },
        FlowNode {
            key: None,
            name: "Saída",
            code: "saida",
            source: false,
        },
    ]
}

fn signal_flow(ui: &mut Ui, audio: &AudioUi) {
    let palette = theme::palette(ui.ctx());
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
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            widgets::micro_label(ui, "fluxo de sinal", palette.text_4);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::caption(
                    ui,
                    &format!("{} nós · caminho mestre {latency} f", audio.graph.nodes.len()),
                );
            });
        });
        ui.add_space(8.0);
        let nodes = reference_flow(audio.filter_key);
        ui.columns(2, |columns| {
            flow_voice(&mut columns[0], "voz a", &nodes[0..3], audio, sample_rate);
            flow_voice(&mut columns[1], "voz b", &nodes[3..6], audio, sample_rate);
        });
        ui.add_space(10.0);
        widgets::micro_label(ui, "barramento mestre", palette.text_4);
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for (index, node) in nodes[6..].iter().enumerate() {
                if index > 0 {
                    flow_arrow(ui);
                }
                flow_node(ui, node, audio, sample_rate);
            }
        });
    });
}

fn flow_voice(ui: &mut Ui, name: &str, nodes: &[FlowNode], audio: &AudioUi, sample_rate: u32) {
    let palette = theme::palette(ui.ctx());
    widgets::micro_label(ui, name, palette.text_4);
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        for (index, node) in nodes.iter().enumerate() {
            if index > 0 {
                flow_arrow(ui);
            }
            flow_node(ui, node, audio, sample_rate);
        }
    });
}

fn flow_arrow(ui: &mut Ui) {
    let palette = theme::palette(ui.ctx());
    ui.label(
        RichText::new("→")
            .font(egui::FontId::new(theme::CAPTION, egui::FontFamily::Monospace))
            .color(palette.text_4),
    );
}

fn flow_node(ui: &mut Ui, node: &FlowNode, audio: &AudioUi, sample_rate: u32) {
    let palette = theme::palette(ui.ctx());
    let timing = node.key.and_then(|key| audio.graph.node(key));
    let latency = timing.map_or_else(|| "—".to_owned(), |timing| format!("{} f", timing.latency_frames));
    let tail = if node.source || node.key.is_none() {
        "—".to_owned()
    } else {
        timing.map_or_else(|| "—".to_owned(), |timing| tail_text(timing.tail, sample_rate))
    };
    egui::Frame::new()
        .fill(palette.surface_2)
        .stroke(egui::Stroke::new(1.0, palette.border))
        .corner_radius(theme::radius_small())
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(124.0);
                ui.label(
                    RichText::new(node.name)
                        .size(theme::CAPTION)
                        .color(palette.text_2),
                );
                ui.label(
                    RichText::new(node.code)
                        .font(egui::FontId::new(theme::MICRO, egui::FontFamily::Monospace))
                        .color(palette.text_4),
                );
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(latency)
                            .font(egui::FontId::new(theme::MICRO, egui::FontFamily::Monospace))
                            .color(palette.text_3),
                    );
                    ui.label(
                        RichText::new(format!("cauda {tail}"))
                            .font(egui::FontId::new(theme::MICRO, egui::FontFamily::Monospace))
                            .color(palette.text_4),
                    );
                });
            });
        });
}

fn mixer_card(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
    widgets::card(ui, |ui| {
        let palette = theme::palette(ui.ctx());
        ui.horizontal(|ui| {
            widgets::micro_label(ui, "misturador", palette.text_4);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::caption(ui, "canais A + B → soma");
            });
        });
        ui.add_space(6.0);
        ui.columns(2, |columns| {
            let a = channel_controls(
                &mut columns[0],
                &mut audio.channel_a,
                "canal a",
                "voz.a",
                "audio-a-source",
            );
            let b = channel_controls(
                &mut columns[1],
                &mut audio.channel_b,
                "canal b",
                "voz.b",
                "audio-b-source",
            );
            *changed |= a || b;
        });
        ui.add_space(8.0);
        *changed |= master_row(ui, audio);
    });
}

fn master_row(ui: &mut Ui, audio: &mut AudioUi) -> bool {
    let palette = theme::palette(ui.ctx());
    let mut changed = false;
    ui.horizontal(|ui| {
        widgets::micro_label(ui, "mestre", palette.text_4);
        ui.add_space(8.0);
        let right_width = 240.0;
        let slider_width = (ui.available_width() - right_width - 8.0).max(160.0);
        ui.allocate_ui_with_layout(
            egui::Vec2::new(slider_width, 56.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                if parameter_slider(ui, Mixer::PARAMETERS, MASTER_GAIN_DB, &mut audio.master_gain_db) {
                    changed = true;
                }
            },
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let state = if audio.signal_on {
                "a soar"
            } else if audio.is_running() {
                "em silêncio"
            } else {
                "saída fechada"
            };
            widgets::caption(ui, state);
            ui.add_space(6.0);
            let (kind, icon, label) = if audio.signal_on {
                (ButtonKind::Secondary, Icon::Stop, "Parar sinal")
            } else {
                (ButtonKind::Primary, Icon::Play, "Tocar sinal")
            };
            if widgets::button_with(ui, kind, Some(icon), label, audio.is_running()).clicked() {
                let next = !audio.signal_on;
                audio.set_signal(next);
            }
        });
    });
    changed
}

fn channel_controls(ui: &mut Ui, channel: &mut ChannelUi, name: &str, code: &str, source_salt: &str) -> bool {
    let palette = theme::palette(ui.ctx());
    let mut changed = false;
    ui.horizontal(|ui| {
        widgets::micro_label(ui, name, palette.text_4);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(code)
                    .font(egui::FontId::new(theme::MICRO, egui::FontFamily::Monospace))
                    .color(palette.text_4),
            );
        });
    });
    ui.add_space(2.0);
    changed |= parameter_choice(
        ui,
        Signal::PARAMETERS,
        WAVEFORM,
        &mut channel.waveform,
        source_salt,
    );
    ui.add_space(4.0);
    changed |= parameter_slider(ui, Signal::PARAMETERS, FREQUENCY, &mut channel.frequency);
    if let Some(waveform) = Waveform::from_code(channel.waveform) {
        let note = if waveform.is_noise() {
            "No ruído, a frequência é o corte do filtro."
        } else if waveform == Waveform::Impulse {
            "A frequência é a taxa de impulsos."
        } else if !waveform.uses_frequency() {
            "Ignorada nesta fonte."
        } else {
            ""
        };
        if !note.is_empty() {
            widgets::caption(ui, note);
        }
    }
    ui.add_space(4.0);
    widgets::micro_label(ui, "envelope", palette.text_4);
    envelope_curve(ui, channel);
    ui.columns(2, |columns| {
        changed |= parameter_slider(
            &mut columns[0],
            Envelope::PARAMETERS,
            ATTACK,
            &mut channel.attack_ms,
        );
        changed |= parameter_slider(
            &mut columns[1],
            Envelope::PARAMETERS,
            DECAY,
            &mut channel.decay_ms,
        );
    });
    ui.columns(2, |columns| {
        changed |= parameter_slider(
            &mut columns[0],
            Envelope::PARAMETERS,
            SUSTAIN,
            &mut channel.sustain_percent,
        );
        changed |= parameter_slider(
            &mut columns[1],
            Envelope::PARAMETERS,
            RELEASE,
            &mut channel.release_ms,
        );
    });
    ui.add_space(4.0);
    changed |= parameter_slider(ui, ChannelStrip::PARAMETERS, GAIN_DB, &mut channel.gain_db);
    changed |= parameter_slider(ui, ChannelStrip::PARAMETERS, PAN, &mut channel.pan_percent);
    changed
}

fn envelope_curve(ui: &mut Ui, channel: &ChannelUi) {
    let palette = theme::palette(ui.ctx());
    let width = ui.available_width().max(160.0);
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(width, 40.0), egui::Sense::hover());
    let painter = ui.painter();
    let attack = channel.attack_ms.max(0.0);
    let decay = channel.decay_ms.max(0.0);
    let release = channel.release_ms.max(0.0);
    let moving = attack + decay + release;
    let total = moving + moving.max(1.0) * 0.35;
    if total <= 0.0 {
        return;
    }
    let sustain = (channel.sustain_percent / 100.0).clamp(0.0, 1.0) as f32;
    let top = rect.top() + 4.0;
    let bottom = rect.bottom() - 4.0;
    let height = (bottom - top).max(1.0);
    let x = |fraction: f32| rect.left() + rect.width() * fraction;
    let attack_x = (attack / total) as f32;
    let decay_x = attack_x + (decay / total) as f32;
    let sustain_x = decay_x + (moving.max(1.0) * 0.35 / total) as f32;
    let points = vec![
        egui::pos2(x(0.0), bottom),
        egui::pos2(x(attack_x), top),
        egui::pos2(x(decay_x), bottom - height * sustain),
        egui::pos2(x(sustain_x), bottom - height * sustain),
        egui::pos2(x(1.0), bottom),
    ];
    painter.add(egui::Shape::line(points, egui::Stroke::new(1.5, palette.accent)));
}

fn filter_card(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
    widgets::card(ui, |ui| {
        ui.set_min_height(240.0);
        let palette = theme::palette(ui.ctx());
        ui.horizontal(|ui| {
            widgets::micro_label(ui, "filtro", palette.text_4);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::caption(ui, "barramento mestre");
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if parameter_switch(ui, DcBlocker::PARAMETERS, ENABLED, &mut audio.dc_enabled) {
                *changed = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::caption(ui, "remove o offset DC");
            });
        });
        ui.add_space(6.0);
        ui.columns(2, |columns| {
            *changed |= parameter_choice(
                &mut columns[0],
                Filter::PARAMETERS,
                FILTER_TYPE,
                &mut audio.filter_type,
                "audio-filter-type",
            );
            let _ = parameter_choice(
                &mut columns[1],
                Filter::PARAMETERS,
                FILTER_FORM,
                &mut audio.prepared_filter_form,
                "audio-filter-form",
            );
        });
        ui.add_space(4.0);
        *changed |= parameter_slider(ui, Filter::PARAMETERS, CUTOFF, &mut audio.filter_cutoff_hz);
        *changed |= parameter_slider(ui, Filter::PARAMETERS, Q, &mut audio.filter_q);
        widgets::caption(
            ui,
            "No barramento mestre, depois da soma. A forma é preparada e troca o nó do filtro; \
             tipo, corte e Q continuam vivos.",
        );
    });
}

fn prepared_graph_card(ui: &mut Ui, audio: &mut AudioUi) {
    widgets::card(ui, |ui| {
        let palette = theme::palette(ui.ctx());
        let changed = audio.prepared_changed();
        ui.horizontal(|ui| {
            widgets::micro_label(ui, "grafo preparado", palette.text_4);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (label, tone) = if changed {
                    ("pronto", Tone::Ok)
                } else {
                    ("em dia", Tone::Slate)
                };
                state_pill(ui, label, tone);
            });
        });
        ui.add_space(6.0);
        let nodes = audio.graph.nodes.len();
        ui.horizontal(|ui| {
            widgets::caption(ui, &format!("Atual {nodes} nós"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::caption(ui, &format!("Preparado {nodes} nós"));
            });
        });
        ui.horizontal(|ui| {
            widgets::caption(
                ui,
                if changed {
                    "1 alteração"
                } else {
                    "sem alterações"
                },
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::caption(
                    ui,
                    if changed {
                        "chaves estáveis preservadas"
                    } else {
                        "o grafo está em dia"
                    },
                );
            });
        });
        ui.add_space(8.0);
        if changed {
            let from = choice_label(Filter::PARAMETERS, FILTER_FORM, audio.filter_form);
            let to = choice_label(Filter::PARAMETERS, FILTER_FORM, audio.prepared_filter_form);
            ui.label(
                RichText::new(format!("Filtro: forma {from} → {to}"))
                    .size(theme::BODY)
                    .color(palette.text_2),
            );
            let preserved = audio.prepared_preserved_nodes();
            let state_note = match audio.transition {
                GraphTransition::CutRetain => {
                    format!("{preserved} de {nodes} preservam o estado no corte")
                }
                GraphTransition::CutFresh => {
                    format!("{preserved} de {nodes} preservam; este corte começa do estado preparado")
                }
                GraphTransition::Fade => {
                    format!("{preserved} de {nodes} preservam; o fade começa do estado preparado")
                }
            };
            ui.label(
                RichText::new(state_note)
                    .size(theme::CAPTION)
                    .color(palette.text_3),
            );
            ui.add_space(6.0);
            widgets::micro_label(ui, "transição", palette.text_4);
            let options = vec![
                (GraphTransition::CutRetain, "Corte · manter estado".to_owned()),
                (GraphTransition::CutFresh, "Corte · estado novo".to_owned()),
                (GraphTransition::Fade, format!("Fade · {:.0} ms", FADE_MS)),
            ];
            let mut transition = audio.transition;
            if widgets::dropdown(ui, "audio-transition", &mut transition, &options) {
                audio.transition = transition;
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if widgets::button_with(
                    ui,
                    ButtonKind::Primary,
                    None,
                    "Aplicar grafo",
                    audio.handle.is_some(),
                )
                .clicked()
                {
                    let _ = audio.apply_prepared_graph();
                }
                if widgets::button_with(
                    ui,
                    ButtonKind::Secondary,
                    None,
                    "Descartar",
                    audio.handle.is_some(),
                )
                .clicked()
                {
                    audio.prepared_filter_form = audio.filter_form;
                    audio.prepared_error = None;
                }
            });
        } else {
            widgets::caption(
                ui,
                "Muda a forma do filtro para preparar um nó novo. O grafo atual continua a tocar \
                 até aplicares.",
            );
        }
        if let Some(error) = &audio.prepared_error {
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!("A publicação foi recusada: {error}"))
                    .size(theme::CAPTION)
                    .color(palette.warn),
            );
        }
        ui.add_space(6.0);
        widgets::caption(
            ui,
            "O grafo atual continua a tocar durante a transição; o antigo é libertado no fio \
             de controlo.",
        );
    });
}

fn choice_label(parameters: &'static [ParameterDescriptor], id: ParameterId, value: f64) -> String {
    let Some(description) = descriptor(parameters, id) else {
        return format!("{value}");
    };
    description
        .choices
        .iter()
        .find(|choice| (choice.value - value).abs() < 1e-9)
        .map_or_else(|| format!("{value}"), |choice| choice.label.to_owned())
}

fn descriptor(
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
) -> Option<&'static ParameterDescriptor> {
    parameters.iter().find(|parameter| parameter.id == id)
}

fn parameter_choice(
    ui: &mut Ui,
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
    value: &mut f64,
    salt: &str,
) -> bool {
    let Some(description) = descriptor(parameters, id) else {
        return false;
    };
    if description.kind != ParameterKind::Choice || description.choices.is_empty() {
        return false;
    }
    let palette = theme::palette(ui.ctx());
    widgets::micro_label(ui, description.name, palette.text_4);
    let options: Vec<(f64, String)> = description
        .choices
        .iter()
        .map(|choice| (choice.value, choice.label.to_owned()))
        .collect();
    widgets::dropdown(ui, salt, value, &options)
}

fn parameter_slider(
    ui: &mut Ui,
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
    value: &mut f64,
) -> bool {
    let Some(description) = descriptor(parameters, id) else {
        return false;
    };
    if description.kind != ParameterKind::Number {
        return false;
    }
    if description.format == ParameterFormat::Pan {
        return pan_slider(ui, description, value);
    }
    let suffix = if description.unit.is_empty() {
        String::new()
    } else {
        format!(" {}", description.unit)
    };
    let decimals = usize::from(description.precision);
    match description.scale {
        ParameterScale::Linear => widgets::slider_f64(
            ui,
            description.name,
            value,
            description.min,
            description.max,
            &suffix,
            decimals,
        ),
        ParameterScale::Logarithmic => widgets::slider_log_f64(
            ui,
            description.name,
            value,
            description.min,
            description.max,
            &suffix,
            decimals,
        ),
    }
}

fn parameter_switch(
    ui: &mut Ui,
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
    on: &mut bool,
) -> bool {
    let Some(description) = descriptor(parameters, id) else {
        return false;
    };
    if description.kind != ParameterKind::Switch {
        return false;
    }
    let clicked = widgets::switch(ui, *on, description.name);
    if clicked {
        *on = !*on;
    }
    clicked
}

fn pan_slider(ui: &mut Ui, description: &ParameterDescriptor, value: &mut f64) -> bool {
    let palette = theme::palette(ui.ctx());
    let mut changed = false;
    if !value.is_finite() {
        *value = description.default;
    }
    let min = description.min;
    let max = description.max;
    let span = max - min;
    if !span.is_finite() || span <= 0.0 {
        return false;
    }
    let width = ui.available_width().max(120.0);
    let (rect, response) =
        ui.allocate_exact_size(egui::Vec2::new(width, 52.0), egui::Sense::click_and_drag());
    ui.painter().text(
        egui::pos2(rect.left(), rect.top() + 1.0),
        egui::Align2::LEFT_TOP,
        description.name,
        egui::FontId::proportional(theme::BODY_SMALL),
        palette.text_2,
    );
    let value_text = pan_text(*value);
    let value_galley = ui.painter().layout_no_wrap(
        value_text.clone(),
        egui::FontId::new(theme::CAPTION, egui::FontFamily::Monospace),
        palette.accent,
    );
    let badge_width = value_galley.size().x + 18.0;
    let badge = egui::Rect::from_min_size(
        egui::pos2(rect.right() - badge_width, rect.top() - 1.0),
        egui::Vec2::new(badge_width, 21.0),
    );
    ui.painter()
        .rect_filled(badge, theme::radius_small(), palette.accent_bg);
    ui.painter().galley(
        egui::pos2(
            badge.center().x - value_galley.size().x / 2.0,
            badge.center().y - value_galley.size().y / 2.0,
        ),
        value_galley,
        palette.accent,
    );

    let track_y = rect.top() + 33.0;
    let track = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 2.0, track_y - 3.0),
        egui::pos2(rect.right() - 2.0, track_y + 3.0),
    );
    let fraction = (((*value).clamp(min, max) - min) / span).clamp(0.0, 1.0) as f32;
    let center_x = track.left() + track.width() * 0.5;
    let knob_x = track.left() + track.width() * fraction;
    ui.painter().rect_filled(track, 3.0, palette.surface_3);
    if (knob_x - center_x).abs() > 0.5 {
        let left = center_x.min(knob_x);
        let right = center_x.max(knob_x);
        ui.painter().rect_filled(
            egui::Rect::from_min_max(egui::pos2(left, track.top()), egui::pos2(right, track.bottom())),
            3.0,
            palette.accent,
        );
    }
    ui.painter().line_segment(
        [
            egui::pos2(center_x, track.top() - 4.0),
            egui::pos2(center_x, track.bottom() + 4.0),
        ],
        egui::Stroke::new(1.0, palette.text_3),
    );
    let hot = response.hovered() || response.dragged();
    let radius = if hot { 9.0 } else { 7.5 };
    ui.painter()
        .circle_filled(egui::pos2(knob_x, track_y), radius, egui::Color32::WHITE);
    ui.painter().circle_stroke(
        egui::pos2(knob_x, track_y),
        radius,
        egui::Stroke::new(2.0, palette.accent),
    );
    ui.painter().text(
        egui::pos2(track.left(), rect.bottom() - 1.0),
        egui::Align2::LEFT_BOTTOM,
        "L",
        egui::FontId::proportional(theme::MICRO),
        palette.text_4,
    );
    ui.painter().text(
        egui::pos2(track.right(), rect.bottom() - 1.0),
        egui::Align2::RIGHT_BOTTOM,
        "R",
        egui::FontId::proportional(theme::MICRO),
        palette.text_4,
    );

    let step = 10_f64.powi(-i32::from(description.precision));
    if (response.clicked() || response.dragged())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let fraction = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0);
        let raw = min + f64::from(fraction) * span;
        let next = ((raw / step).round() * step).clamp(min, max);
        if (next - *value).abs() > 1e-12 {
            *value = next;
            changed = true;
        }
    }
    if response.clicked() {
        response.request_focus();
    }
    if response.has_focus() {
        let mut delta = 0.0_f64;
        ui.input(|input| {
            if input.key_pressed(egui::Key::ArrowLeft) || input.key_pressed(egui::Key::ArrowDown) {
                delta -= step;
            }
            if input.key_pressed(egui::Key::ArrowRight) || input.key_pressed(egui::Key::ArrowUp) {
                delta += step;
            }
            if input.key_pressed(egui::Key::PageDown) {
                delta -= step * 10.0;
            }
            if input.key_pressed(egui::Key::PageUp) {
                delta += step * 10.0;
            }
            if input.key_pressed(egui::Key::Home) {
                delta = min - *value;
            }
            if input.key_pressed(egui::Key::End) {
                delta = max - *value;
            }
        });
        if delta != 0.0 {
            let next = (*value + delta).clamp(min, max);
            if (next - *value).abs() > 1e-12 {
                *value = next;
                changed = true;
            }
        }
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            theme::radius_small(),
            egui::Stroke::new(1.0, palette.accent),
            egui::StrokeKind::Inside,
        );
    }
    response.widget_info(|| {
        egui::WidgetInfo::slider(true, *value, format!("{}: {}", description.name, value_text))
    });
    if hot || response.has_focus() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    changed
}

fn pan_text(value: f64) -> String {
    let rounded = value.round() as i64;
    if rounded.abs() < 1 {
        "C".to_owned()
    } else if rounded < 0 {
        format!("L {}", -rounded)
    } else {
        format!("R {rounded}")
    }
}

fn buffer_label(frames: Option<u32>) -> String {
    frames.map_or_else(
        || "Predefinição do sistema".to_owned(),
        |frames| format!("{frames} frames"),
    )
}

fn diagnostic_card(ui: &mut Ui, audio: &AudioUi, actions: &mut Vec<Action>) {
    widgets::card(ui, |ui| {
        let palette = theme::palette(ui.ctx());
        let (errors, dropped, clipped, installed, rejected) =
            audio.handle.as_ref().map_or((0, 0, 0, 0, 0), |handle| {
                let status = handle.status();
                (
                    status.errors(),
                    status.dropped_events(),
                    status.clipped(),
                    status.installed_plans(),
                    status.rejected_plans(),
                )
            });
        ui.horizontal(|ui| {
            widgets::micro_label(ui, "diagnóstico", palette.text_4);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (label, tone) = if errors > 0 {
                    (format!("{errors} erros"), Tone::Danger)
                } else {
                    ("0 erros".to_owned(), Tone::Ok)
                };
                state_pill(ui, &label, tone);
            });
        });
        ui.add_space(6.0);
        egui::Grid::new("audio-diagnostics")
            .num_columns(2)
            .spacing([18.0, 4.0])
            .show(ui, |ui| {
                info_row(ui, "erros do dispositivo", &errors.to_string());
                info_row(ui, "eventos perdidos", &dropped.to_string());
                info_row(ui, "amostras acima de 0 dBFS", &clipped.to_string());
                info_row(
                    ui,
                    "grafos instalados · recusados",
                    &format!("{installed} · {rejected}"),
                );
            });
        if errors > 0 {
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "O dispositivo relatou um erro. Fecha a saída e abre de novo; esta camada \
                     não tenta recuperar dentro do callback.",
                )
                .size(theme::CAPTION)
                .color(palette.warn),
            );
        }
        if audio.starting {
            ui.add_space(4.0);
            widgets::caption(ui, "A abrir o dispositivo e a preparar o motor…");
        }
        ui.add_space(6.0);
        if widgets::button_with(ui, ButtonKind::Ghost, Some(Icon::Rows), "Abrir diagnóstico", true).clicked()
        {
            actions.push(Action::SetPage(Screen::Log));
        }
    });
}

fn info_row(ui: &mut Ui, label: &str, value: &str) {
    widgets::micro_label(ui, label, theme::palette(ui.ctx()).text_4);
    ui.label(
        RichText::new(value)
            .size(theme::BODY)
            .color(theme::palette(ui.ctx()).text_2),
    );
    ui.end_row();
}

/// Draw the output meter and return whether its clip latch was cleared.
fn output_meter(ui: &mut Ui, reading: Option<MeterReading>, signal_on: bool, sample_rate: u32) -> bool {
    let mut clear = false;
    widgets::card(ui, |ui| {
        ui.set_min_height(240.0);
        ui.spacing_mut().item_spacing.y = 6.0;
        let palette = theme::palette(ui.ctx());
        let (left, right, hold_left, hold_right, clipped, clip_latched) =
            reading.map_or((0.0, 0.0, 0.0, 0.0, 0, false), |reading| {
                (
                    meter_value(reading.left),
                    meter_value(reading.right),
                    meter_value(reading.hold_left),
                    meter_value(reading.hold_right),
                    reading.clipped,
                    reading.clip_latched,
                )
            });
        let peak = left.max(right);
        let hold = hold_left.max(hold_right);
        let warm = peak > 0.0 && to_db(peak) > -6.0;
        let (state, tone) = if reading.is_none() {
            ("fechado", Tone::Slate)
        } else if clip_latched {
            ("clip", Tone::Danger)
        } else if signal_on {
            ("a soar", Tone::Ok)
        } else {
            ("em silêncio", Tone::Slate)
        };
        let level_colour = if clip_latched {
            palette.danger
        } else if warm {
            palette.warn
        } else {
            palette.accent
        };
        let dot_colour = if reading.is_none() {
            palette.border_2
        } else if clip_latched {
            palette.danger
        } else if warm {
            palette.warn
        } else {
            palette.border_2
        };

        ui.horizontal(|ui| {
            widgets::micro_label(ui, "nível de saída", palette.text_4);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                state_pill(ui, state, tone);
            });
        });

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let peak_text = if peak > 0.0 {
                format_db(peak)
            } else {
                "−∞".to_owned()
            };
            let peak_colour = if reading.is_some() && peak > 0.0 {
                palette.text
            } else {
                palette.text_4
            };
            ui.label(
                RichText::new(peak_text)
                    .font(egui::FontId::proportional(32.0))
                    .strong()
                    .color(peak_colour),
            );
            ui.label(
                RichText::new("dBFS")
                    .font(egui::FontId::new(theme::MICRO, egui::FontFamily::Monospace))
                    .color(palette.text_3),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if reading.is_some() && hold > 0.0 {
                    ui.allocate_ui_with_layout(
                        egui::Vec2::new(ui.available_width(), 0.0),
                        egui::Layout::top_down(egui::Align::Max),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            widgets::micro_label(ui, "pico retido", palette.text_4);
                            ui.label(
                                RichText::new(format!("{} dBFS", format_db(hold)))
                                    .font(egui::FontId::new(theme::MICRO, egui::FontFamily::Monospace))
                                    .color(palette.text_2),
                            );
                        },
                    );
                }
            });
        });

        let row_width = ui.available_width();
        for (channel, current, channel_hold) in [("L", left, hold_left), ("R", right, hold_right)] {
            let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(row_width, 20.0), egui::Sense::hover());
            let painter = ui.painter();
            let row_font = egui::FontId::new(theme::MICRO, egui::FontFamily::Monospace);
            let bar_left = rect.left() + 26.0;
            let bar_right = (rect.right() - 66.0).max(bar_left + 16.0);
            let bar = egui::Rect::from_min_size(
                egui::pos2(bar_left, rect.top() + 2.0),
                egui::Vec2::new(bar_right - bar_left, 14.0),
            );
            painter.text(
                egui::pos2(rect.left(), rect.center().y),
                egui::Align2::LEFT_CENTER,
                channel,
                row_font.clone(),
                palette.text_4,
            );
            painter.rect_filled(bar, 3.0, palette.surface_3);
            let inner = bar.shrink(1.0);
            let fraction = level_fraction(current);
            if fraction > 0.0 {
                let filled = egui::Rect::from_min_size(
                    inner.min,
                    egui::Vec2::new(inner.width() * fraction, inner.height()),
                );
                painter.rect_filled(filled, 2.0, level_colour);
            }
            painter.rect_stroke(
                bar,
                3.0,
                egui::Stroke::new(1.0, palette.border_2),
                egui::StrokeKind::Inside,
            );
            let hold_fraction = level_fraction(channel_hold);
            if channel_hold > 0.0 && hold_fraction > 0.0 {
                let x = inner.left() + inner.width() * hold_fraction;
                painter.line_segment(
                    [egui::pos2(x, bar.top() - 2.0), egui::pos2(x, bar.bottom() + 2.0)],
                    egui::Stroke::new(2.0, palette.text_2),
                );
            }
            let value_text = if current > 0.0 {
                format_db(current)
            } else {
                "—".to_owned()
            };
            let value_colour = if current <= 0.0 {
                palette.text_4
            } else if clip_latched {
                palette.danger
            } else if to_db(current) > -6.0 {
                palette.warn
            } else {
                palette.text_2
            };
            painter.text(
                egui::pos2(rect.right(), rect.center().y),
                egui::Align2::RIGHT_CENTER,
                value_text,
                row_font,
                value_colour,
            );
        }

        let (scale_rect, _) = ui.allocate_exact_size(egui::Vec2::new(row_width, 20.0), egui::Sense::hover());
        let painter = ui.painter();
        let bar_left = scale_rect.left() + 26.0;
        let bar_right = (scale_rect.right() - 66.0).max(bar_left + 16.0);
        let bar_width = bar_right - bar_left;
        for (db, label) in [
            (-60.0, "−60"),
            (-48.0, "−48"),
            (-36.0, "−36"),
            (-24.0, "−24"),
            (-12.0, "−12"),
            (-6.0, "−6"),
            (0.0, "0"),
        ] {
            let x = bar_left + bar_width * ((db + 60.0) / 60.0) as f32;
            let alignment = if db <= -60.0 {
                egui::Align2::LEFT_TOP
            } else if db >= 0.0 {
                egui::Align2::RIGHT_TOP
            } else {
                egui::Align2::CENTER_TOP
            };
            painter.line_segment(
                [
                    egui::pos2(x, scale_rect.top()),
                    egui::pos2(x, scale_rect.top() + 3.0),
                ],
                egui::Stroke::new(1.0, palette.border_2),
            );
            painter.text(
                egui::pos2(x, scale_rect.top() + 5.0),
                alignment,
                label,
                egui::FontId::new(theme::MICRO, egui::FontFamily::Monospace),
                palette.text_4,
            );
        }

        let (separator, _) =
            ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), 1.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(separator, egui::CornerRadius::ZERO, palette.border);

        ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(egui::Vec2::splat(6.0), egui::Sense::hover());
            ui.painter().circle_filled(dot.center(), 3.0, dot_colour);
            let clip_text = if clipped == 1 {
                "1 amostra acima de 0 dBFS".to_owned()
            } else {
                format!("{clipped} amostras acima de 0 dBFS")
            };
            ui.label(RichText::new(clip_text).size(theme::MICRO).color(palette.text_3));
            if clip_latched
                && ui
                    .link(RichText::new("limpar").size(theme::MICRO).color(palette.accent))
                    .clicked()
            {
                clear = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("estéreo · {sample_rate} Hz"))
                        .size(theme::MICRO)
                        .color(palette.text_3),
                );
            });
        });
    });
    clear
}

fn state_pill(ui: &mut Ui, text: &str, tone: Tone) {
    let palette = theme::palette(ui.ctx());
    let (foreground, background, border) = widgets::colours(tone, &palette);
    egui::Frame::new()
        .fill(background)
        .stroke(egui::Stroke::new(1.0, border))
        .corner_radius(theme::radius_small())
        .inner_margin(egui::Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (dot, _) = ui.allocate_exact_size(egui::Vec2::splat(6.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.0, foreground);
                ui.label(RichText::new(text).size(theme::CAPTION).color(foreground));
            });
        });
}

fn meter_value(peak: f64) -> f64 {
    if peak > 0.0 && to_db(peak) >= METER_FLOOR_DB {
        peak
    } else {
        0.0
    }
}

fn level_fraction(peak: f64) -> f32 {
    if peak > 0.0 {
        (((to_db(peak) - METER_FLOOR_DB) / -METER_FLOOR_DB).clamp(0.0, 1.0)) as f32
    } else {
        0.0
    }
}

fn frames_to_ms(frames: usize, sample_rate: u32) -> f64 {
    if sample_rate == 0 {
        0.0
    } else {
        frames as f64 * 1_000.0 / f64::from(sample_rate)
    }
}

fn tail_text(tail: Tail, sample_rate: u32) -> String {
    match tail {
        Tail::Frames(0) => "0".to_owned(),
        Tail::Frames(frames) => {
            let frames = usize::try_from(frames).unwrap_or(usize::MAX);
            format!("{:.1} ms", frames_to_ms(frames, sample_rate))
        }
        Tail::Unbounded => "livre".to_owned(),
    }
}

fn format_db(peak: f64) -> String {
    if peak <= 0.0 || to_db(peak) < METER_FLOOR_DB {
        return "−∞".to_owned();
    }
    let rounded = (to_db(peak) * 10.0).round() / 10.0;
    if rounded < 0.0 {
        format!("−{:.1}", -rounded)
    } else if rounded == 0.0 {
        "0.0".to_owned()
    } else {
        format!("{rounded:.1}")
    }
}

fn to_db(peak: f64) -> f64 {
    if peak > 0.0 {
        20.0 * peak.log10()
    } else {
        f64::NEG_INFINITY
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_audio_page_draws_without_a_device() {
        let drawn = vn_ui_test::draw(1400.0, 2300.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            let _ = show(&mut window, ui, &world);
        });
        for expected in [
            "Motor de áudio",
            "Tocar sinal",
            "MISTURADOR",
            "CANAL A",
            "FONTE",
            "Seno",
            "FLUXO DE SINAL",
            "GRAFO PREPARADO",
            "NÍVEL DE SAÍDA",
            "fechado",
            "DIAGNÓSTICO",
            "Abrir diagnóstico",
        ] {
            assert!(
                drawn.contains(expected),
                "missing {expected:?}: {}",
                drawn.transcript()
            );
        }
    }

    #[test]
    fn the_audio_page_has_two_tabs_and_an_analysis_view() {
        let drawn = vn_ui_test::draw(1400.0, 1800.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.tab = AudioTab::Analysis;
            let _ = show(&mut window, ui, &world);
        });
        for expected in [
            "Sinal & mixer",
            "Análise",
            "ESPECTRO · CANAL L",
            "canal",
            "janela",
            "suavização",
            "1024 f",
            "desligada",
            "sem saída",
            "Abre a saída e toca sinal para ver o espectro.",
        ] {
            assert!(
                drawn.contains(expected),
                "missing {expected:?}: {}",
                drawn.transcript()
            );
        }
        assert!(
            !drawn.contains("Tocar sinal"),
            "the analysis tab must not duplicate the signal controls"
        );
    }

    #[test]
    fn the_analysis_controls_show_the_selected_window_and_smoothing() {
        let drawn = vn_ui_test::draw(1400.0, 1800.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.tab = AudioTab::Analysis;
            window.audio.spectrum_window_frames = 2_048;
            window.audio.spectrum_smoothing_percent = 75;
            let _ = show(&mut window, ui, &world);
        });
        assert!(drawn.contains("2048 f"), "{}", drawn.transcript());
        assert!(drawn.contains("75%"), "{}", drawn.transcript());
    }

    #[test]
    fn a_prepared_filter_change_offers_the_transition_and_apply_controls() {
        let drawn = vn_ui_test::draw(1400.0, 2400.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.prepared_filter_form = 0.0;
            let _ = show(&mut window, ui, &world);
        });
        for expected in [
            "Filtro: forma",
            "0 de 9 preservam; o fade começa do estado preparado",
            "Fade · 20 ms",
            "Aplicar grafo",
            "Descartar",
            "pronto",
        ] {
            assert!(
                drawn.contains(expected),
                "missing {expected:?}: {}",
                drawn.transcript()
            );
        }
    }

    #[test]
    fn the_meter_scale_runs_from_silence_to_full_scale() {
        assert_eq!(format_db(0.0), "−∞");
        assert_eq!(format_db(0.0005), "−∞");
        assert_eq!(format_db(0.08), "−21.9");
        assert_eq!(format_db(1.0), "0.0");
        assert_eq!(level_fraction(0.0), 0.0);
        assert_eq!(level_fraction(0.001), 0.0);
        assert!((level_fraction(1.0) - 1.0).abs() < f32::EPSILON);
        assert!((level_fraction(0.5) - 0.9).abs() < 0.01);
    }
}
