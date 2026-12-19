//! The Analysis tab: the spectrum, dropped-event row, session, stage cards, detail columns,
//! latency/clock readback, spectrum-path notes and the tab's honesty claims.

use egui::{RichText, Ui};

use crate::action::Action;
use crate::audio::{AudioUi, SPECTRUM_SMOOTHING, SPECTRUM_WINDOWS, SpectrumChannel};
use crate::theme;
use crate::widgets::{self, Tone};
use vn_ui::chart::{ChartStyle, SpectrumChart};

use super::*;

/// The compact analysis view: the live spectrum plus the device, timing and diagnostic facts
/// that matter while tuning. It is deliberately not a second console.
pub(crate) fn analysis_tab(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>) {
    let sample_rate = audio
        .handle
        .as_ref()
        .map_or(audio.sample_rate, |handle| handle.info().sample_rate);
    audio_section(
        ui,
        "Analysis",
        Some("spectrum · device · latency"),
        Some(
            "The second tab is short on purpose. It gathers the signal spectrum and the \
             conditions under which it is playing. The FFT happens on the control side, from a \
             bounded output tap; the engine never receives FFT work.",
        ),
    );

    spectrum_card(ui, audio);
    ui.add_space(10.0);
    engine_rows(ui, audio, EngineRowsLast::Drops);
    ui.add_space(14.0);
    session_card(ui, audio, sample_rate);
    ui.add_space(10.0);
    analysis_detail_columns(ui, audio, sample_rate);
    ui.add_space(10.0);
    claims_card(ui, audio);
    ui.add_space(10.0);
    diagnostic_card(ui, audio, actions);
    ui.add_space(12.0);
    widgets::footnote(
        ui,
        "Spectrum of the engine output: the window is Hann, the FFT happens outside the callback \
         and the tap is bounded. The latency and tail remain the ones declared by the graph; \
         measured device latency belongs to the hardware stage.",
    );
}

pub(crate) fn spectrum_card(ui: &mut Ui, audio: &mut AudioUi) {
    widgets::card(ui, |ui| {
        let previous_window = audio.spectrum_window_frames;
        let previous_smoothing = audio.spectrum_smoothing_percent;
        if audio.spectrum_channels() < 2 {
            audio.spectrum_channel = SpectrumChannel::Left;
        }
        let (state, tone) = if audio.spectrum_windows() > 0 {
            ("current window", Tone::Ok)
        } else if audio.is_running() {
            ("waiting", Tone::Slate)
        } else {
            ("no output", Tone::Slate)
        };
        card_header(ui, "Spectrum", "SpectrumAnalyzer · vn-audio-analysis");
        ui.add_space(4.0);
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
                        "off".to_owned()
                    } else {
                        format!("{percent}%")
                    },
                )
            })
            .collect();
        ui.horizontal_wrapped(|ui| {
            caption(ui, "channel");
            compact_dropdown(
                ui,
                "analysis-channel",
                &mut audio.spectrum_channel,
                &channel_options,
                72.0,
            );
            caption(ui, "window");
            compact_dropdown(
                ui,
                "analysis-window",
                &mut audio.spectrum_window_frames,
                &window_options,
                100.0,
            );
            caption(ui, "smoothing");
            compact_dropdown(
                ui,
                "analysis-smoothing",
                &mut audio.spectrum_smoothing_percent,
                &smoothing_options,
                128.0,
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                state_pill(ui, state, tone);
            });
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
            let mut style = ChartStyle::from_context(ui.ctx());
            style.font_size = 10.0;
            let mut chart = SpectrumChart::new(bins, bin_hz)
                .style(style)
                .height(230.0)
                .frequency_range(20.0, 20_000.0)
                .db_range(-120.0, 0.0);
            let marker_label = peak.map(|peak| format!("peak {:.1} dBFS", peak.db));
            if let Some(peak) = peak {
                chart = chart.marker(peak.frequency_hz, peak.db);
                if let Some(label) = &marker_label {
                    chart = chart.marker_label(label);
                }
            }
            let response = chart.show(ui);
            if let Some(peak) = peak {
                caption(
                    ui,
                    &format!(
                        "peak {:.1} Hz · {:.1} dBFS · {:.1} Hz/bin · {} bins · {} windows",
                        peak.frequency_hz, peak.db, bin_hz, response.points, windows
                    ),
                );
            } else {
                caption(
                    ui,
                    &format!("silence below -160 dBFS · {bin_hz:.1} Hz/bin · {windows} windows"),
                );
            }
        } else {
            let _ = SpectrumChart::new(&[], 0.0).height(230.0).show(ui);
            let message = if audio.is_running() {
                format!(
                    "Waiting for the first {}-frame window.",
                    audio.spectrum_window_frames
                )
            } else {
                "Open the output and play the signal to see the spectrum.".to_owned()
            };
            caption(ui, &message);
        }
        if audio.spectrum_dropped_frames() > 0 {
            caption(
                ui,
                &format!(
                    "{} frames were dropped from the tap because the ring was full.",
                    audio.spectrum_dropped_frames()
                ),
            );
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            chip(ui, "FFT on the control side, outside the callback", Tone::Ok);
            chip(
                ui,
                &format!("window {} f · Hann", audio.spectrum_window_frames),
                Tone::Na,
            );
            chip(ui, "L/R · smoothing 0–90%", Tone::Na);
            chip(ui, "bins in dB", Tone::Na);
            chip(ui, "no allocation in the callback", Tone::Ok);
        });
    });
}

pub(crate) fn drops_row(ui: &mut Ui, audio: &mut AudioUi) {
    let dropped = audio.spectrum_dropped_frames();
    let (errors, events) = audio.handle.as_ref().map_or((0, 0), |handle| {
        let status = handle.status();
        (status.errors(), status.dropped_events())
    });
    let (state, tone) = if errors > 0 {
        (format!("{errors} errors"), Tone::Danger)
    } else if events > 0 {
        ("lost events".to_owned(), Tone::Warn)
    } else if dropped > 0 {
        ("tap dropping".to_owned(), Tone::Warn)
    } else {
        ("clean".to_owned(), Tone::Ok)
    };
    let support = format!("{events} lost events · {errors} errors · frames outside the tap");
    engine_row(ui, "Drops", "tap", &support, |ui| {
        ui.horizontal(|ui| {
            stat_value(ui, &format!("{dropped} frames"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                state_pill(ui, &state, tone);
            });
        });
    });
}

pub(crate) fn session_card(ui: &mut Ui, audio: &AudioUi, sample_rate: u32) {
    widgets::card(ui, |ui| {
        card_header(ui, "Session in one line", "signal → engine → device");
        ui.add_space(8.0);
        let latency = audio
            .handle
            .as_ref()
            .map_or(audio.graph.latency_frames, |handle| {
                handle.status().latency_frames() as usize
            });
        let stages = [
            (
                "01 · signal",
                "Test signal",
                "2 voices · ADSR".to_owned(),
                !audio.is_running(),
            ),
            (
                "02 · engine",
                "Prepared graph",
                format!("{} nodes · {latency} f", audio.graph.nodes.len()),
                false,
            ),
            (
                "03 · analysis",
                "SPSC tap",
                format!(
                    "{} f · window {} f",
                    crate::audio::SPECTRUM_TAP_FRAMES,
                    audio.spectrum_window_frames
                ),
                false,
            ),
            (
                "04 · device",
                "Output",
                if audio.is_running() {
                    format!("open · {sample_rate} Hz")
                } else {
                    format!("closed · {sample_rate} Hz")
                },
                audio.is_running(),
            ),
        ];
        ui.columns(4, |columns| {
            for (index, (kicker, name, detail, active)) in stages.iter().enumerate() {
                stage_card(&mut columns[index], kicker, name, detail, *active);
            }
        });
        ui.add_space(6.0);
        caption(
            ui,
            "The demo plays the test signal; there is no file or resampling in this session. \
             The rate adapter and the file session exist in the workspace and are not wired to \
             this page yet.",
        );
    });
}

pub(crate) fn stage_card(ui: &mut Ui, kicker: &str, name: &str, detail: &str, active: bool) {
    let palette = theme::palette(ui.ctx());
    let response = egui::Frame::new()
        .fill(palette.surface_2)
        .stroke(egui::Stroke::new(
            1.0,
            if active {
                palette.accent_border
            } else {
                palette.border
            },
        ))
        .corner_radius(theme::radius_small())
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(66.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                mono_caption(ui, kicker, palette.text_4);
                ui.label(RichText::new(name).size(11.5).strong().color(palette.text));
                mono_caption(ui, detail, palette.text_3);
            });
        });
    if active {
        let rect = response.response.rect;
        let bar = egui::Rect::from_min_max(rect.min, egui::pos2(rect.right(), rect.top() + 2.0));
        ui.painter()
            .rect_filled(bar, egui::CornerRadius::same(1), palette.accent);
    }
}

pub(crate) fn analysis_detail_columns(ui: &mut Ui, audio: &AudioUi, sample_rate: u32) {
    let gap = 14.0;
    let width = ui.available_width();
    if width < 1_000.0 {
        latency_clock_card(ui, audio, sample_rate);
        ui.add_space(10.0);
        spectrum_path_card(ui);
        return;
    }
    let left = ((width - gap) * 0.5).max(0.0);
    let right = (width - gap - left).max(0.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            egui::Vec2::new(left, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(left);
                latency_clock_card(ui, audio, sample_rate);
            },
        );
        ui.add_space(gap);
        ui.allocate_ui_with_layout(
            egui::Vec2::new(right, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(right);
                spectrum_path_card(ui);
            },
        );
    });
}

pub(crate) fn value_line(ui: &mut Ui, label: &str, value: &str) {
    let palette = theme::palette(ui.ctx());
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(11.5).color(palette.text_3));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(value)
                    .font(egui::FontId::new(10.5, egui::FontFamily::Monospace))
                    .color(palette.text_2),
            );
        });
    });
    let (rule, _) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().hline(
        rule.x_range(),
        rule.center().y,
        egui::Stroke::new(1.0, palette.border),
    );
}

pub(crate) fn latency_clock_card(ui: &mut Ui, audio: &AudioUi, sample_rate: u32) {
    let (latency, tail) =
        audio
            .handle
            .as_ref()
            .map_or((audio.graph.latency_frames, audio.graph.tail), |handle| {
                let status = handle.status();
                (status.latency_frames() as usize, status.tail())
            });
    widgets::card(ui, |ui| {
        card_header(ui, "Latency & clock", "declared vs measured");
        ui.add_space(4.0);
        value_line(
            ui,
            "Graph · declared",
            &format!("{latency} f · {:.1} ms", frames_to_ms(latency, sample_rate)),
        );
        value_line(ui, "Graph tail", &tail_text(tail, sample_rate));
        value_line(ui, "Rate · adapter", "not used in this session");
        value_line(ui, "Device · measured", "—");
        value_line(ui, "ClockRelation", "Unmeasured");
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            chip(ui, "measured only with loopback", Tone::Warn);
            chip(ui, "external path recorded", Tone::Na);
            chip(ui, "spread kept separate", Tone::Na);
        });
    });
}

pub(crate) fn spectrum_path_card(ui: &mut Ui) {
    widgets::card(ui, |ui| {
        card_header(ui, "How the spectrum enters", "implemented");
        ui.add_space(4.0);
        value_line(
            ui,
            "Tap",
            &format!("SPSC ring of {} frames", crate::audio::SPECTRUM_TAP_FRAMES),
        );
        value_line(ui, "FFT + window", "control side, outside the callback");
        value_line(ui, "Buffers", "preallocated");
        value_line(ui, "Output", "magnitude in dB per bin");
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            chip(ui, "implemented", Tone::Ok);
            chip(ui, "no FFT in Engine::process", Tone::Ok);
            chip(ui, "bounded work", Tone::Na);
        });
    });
}

pub(crate) fn claims_card(ui: &mut Ui, audio: &AudioUi) {
    widgets::card(ui, |ui| {
        card_header(ui, "What this tab can claim", "honesty rule");
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if audio.is_running() {
                chip(ui, "format negotiated", Tone::Ok);
            } else {
                chip(ui, "format not negotiated yet", Tone::Warn);
            }
            chip(ui, "callback counters", Tone::Ok);
            chip(ui, "declared latency", Tone::Ok);
            chip(ui, "spectrum computed on the control side", Tone::Ok);
            chip(ui, "measured latency only with loopback", Tone::Warn);
            chip(ui, "“—” when there is no measurement", Tone::Warn);
        });
    });
}
