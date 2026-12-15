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
use vn_ui::chart::{ChartStyle, SpectrumChart};

/// The bottom of the meter's scale; anything quieter reads as silence.
const METER_FLOOR_DB: f64 = -60.0;

/// The height of one tab, including its kicker and label.
const AUDIO_TAB_HEIGHT: f32 = 44.0;

/// The inner height of one summary card, so a row of them ends on one line.
const STAT_CARD_HEIGHT: f32 = 92.0;

/// The page header's chips: the live rate, channel layout, buffer and stream state.
pub(crate) fn header_chips(
    ui: &mut Ui,
    sample_rate: u32,
    buffer_frames: Option<u32>,
    open: bool,
    sounding: bool,
) {
    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        chip(ui, &format!("{sample_rate} Hz"), Tone::Na);
        chip(ui, "estéreo", Tone::Na);
        chip(
            ui,
            &buffer_frames.map_or_else(
                || "bloco do sistema".to_owned(),
                |frames| format!("{frames} frames"),
            ),
            Tone::Na,
        );
        let (label, tone) = if !open {
            ("saída fechada", Tone::Slate)
        } else if sounding {
            ("a soar", Tone::Ok)
        } else {
            ("em silêncio", Tone::Slate)
        };
        chip(ui, label, tone);
    });
}

/// The page's uppercase micro-label, one step below the kit's so the Audio cards read tighter.
fn micro_label(ui: &mut Ui, text: &str, colour: egui::Color32) {
    let font = egui::FontId::proportional(10.0);
    let mut job = egui::text::LayoutJob::single_section(
        text.to_uppercase(),
        egui::text::TextFormat {
            font_id: font,
            color: colour,
            extra_letter_spacing: 0.5,
            ..Default::default()
        },
    );
    job.wrap.max_width = f32::INFINITY;
    ui.label(job);
}

/// A caption one step below the kit's body-small, for the Audio page's dense cards.
fn caption(ui: &mut Ui, text: &str) {
    let palette = theme::palette(ui.ctx());
    ui.label(RichText::new(text).size(11.0).color(palette.text_3));
}

/// A small monospace caption, for codes and measurements.
fn mono_caption(ui: &mut Ui, text: &str, colour: egui::Color32) {
    ui.label(
        RichText::new(text)
            .font(egui::FontId::new(10.0, egui::FontFamily::Monospace))
            .color(colour),
    );
}

/// A section heading for the Audio page, a step below the kit's to keep both tabs compact.
fn audio_section(ui: &mut Ui, title: &str, hint: Option<&str>, lead: Option<&str>) {
    let palette = theme::palette(ui.ctx());
    let heading = RichText::new(title).size(15.0).strong().color(palette.text);
    match hint {
        None => {
            ui.label(heading);
        }
        Some(hint) => {
            ui.horizontal(|ui| {
                ui.label(heading);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(hint).size(10.0).color(palette.text_3)).truncate());
                });
            });
        }
    }
    ui.add_space(5.0);
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        egui::Stroke::new(1.0, palette.border),
    );
    if let Some(lead) = lead {
        ui.add_space(8.0);
        widgets::capped(ui, 760.0, |ui| {
            ui.label(RichText::new(lead).size(12.0).color(palette.text_2));
        });
    }
    ui.add_space(10.0);
}

/// A small bordered chip, like the mockup's metadata and honesty tags.
fn chip(ui: &mut Ui, text: &str, tone: Tone) {
    let palette = theme::palette(ui.ctx());
    let (foreground, background, border) = widgets::colours(tone, &palette);
    let fill = if background == egui::Color32::TRANSPARENT {
        palette.surface_2
    } else {
        background
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0, border))
        .corner_radius(theme::radius_small())
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .font(egui::FontId::new(9.5, egui::FontFamily::Monospace))
                    .color(foreground),
            );
        });
}

/// An inline dropdown with a fixed width, for the compact analysis controls.
fn compact_dropdown<T>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    selected: &mut T,
    options: &[(T, String)],
    width: f32,
) -> bool
where
    T: Clone + PartialEq,
{
    let mut changed = false;
    ui.allocate_ui_with_layout(
        egui::Vec2::new(width, 0.0),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_min_width(width);
            ui.set_max_width(width);
            changed = widgets::dropdown(ui, id, selected, options);
        },
    );
    changed
}

/// A bordered summary card with an uppercase label, a right-hand meta line and its body.
fn stat_card<R>(ui: &mut Ui, title: &str, meta: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let palette = theme::palette(ui.ctx());
    egui::Frame::new()
        .fill(palette.surface)
        .stroke(egui::Stroke::new(1.0, palette.border))
        .corner_radius(theme::radius())
        .inner_margin(egui::Margin::symmetric(16, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(STAT_CARD_HEIGHT);
            ui.set_max_height(STAT_CARD_HEIGHT);
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.horizontal(|ui| {
                micro_label(ui, title, palette.text_2);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    mono_caption(ui, meta, palette.text_4);
                });
            });
            add(ui)
        })
        .inner
}

/// The value line of a summary card.
fn stat_value(ui: &mut Ui, text: &str) {
    let palette = theme::palette(ui.ctx());
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .font(egui::FontId::new(15.0, egui::FontFamily::Monospace))
                .strong()
                .color(palette.text),
        )
        .truncate(),
    )
    .on_hover_text(text);
}

/// The quiet sentence under a summary value.
fn stat_support(ui: &mut Ui, text: &str) {
    let palette = theme::palette(ui.ctx());
    ui.label(RichText::new(text).size(11.0).color(palette.text_3));
}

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
/// the existing Ollama dock's tabs. The tab strip carries the mockup's two-line kickers and the
/// active tab merges into the panel below.
fn audio_tabs(ui: &mut Ui, audio: &mut AudioUi) {
    let palette = theme::palette(ui.ctx());
    let row = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let signal = audio_tab_button(
            ui,
            audio.tab == AudioTab::Signal,
            "01 · o que temos",
            "Sinal & mixer",
        );
        if signal.clicked() {
            audio.tab = AudioTab::Signal;
        }
        let analysis = audio_tab_button(ui, audio.tab == AudioTab::Analysis, "02 · essencial", "Análise");
        if analysis.clicked() {
            audio.tab = AudioTab::Analysis;
        }
        if audio.tab == AudioTab::Signal {
            signal.rect
        } else {
            analysis.rect
        }
    });
    let row_rect = row.response.rect;
    let active_rect = row.inner;
    let bottom = row_rect.bottom();
    ui.painter().hline(
        row_rect.x_range(),
        bottom - 0.5,
        egui::Stroke::new(1.0, palette.border),
    );
    // The active tab's bottom edge is open so the panel's surface continues from it, exactly as
    // the mockup's raised tab reads.
    let open = egui::Rect::from_min_max(
        egui::pos2(active_rect.left() + 1.0, bottom - 1.0),
        egui::pos2(active_rect.right() - 1.0, bottom),
    );
    ui.painter()
        .rect_filled(open, egui::CornerRadius::ZERO, palette.surface);
    ui.add_space(4.0);
}

fn audio_tab_button(ui: &mut Ui, selected: bool, kicker: &str, label: &str) -> egui::Response {
    let palette = theme::palette(ui.ctx());
    let kicker_colour = palette.text_4;
    let label_colour = if selected { palette.text } else { palette.text_3 };
    let kicker_font = egui::FontId::new(9.5, egui::FontFamily::Monospace);
    let label_font = egui::FontId::proportional(11.5);
    let kicker_galley = ui
        .painter()
        .layout_no_wrap(kicker.to_owned(), kicker_font.clone(), kicker_colour);
    let label_galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), label_font.clone(), label_colour);
    let content_width = kicker_galley.size().x.max(label_galley.size().x);
    let width = (content_width + 34.0).max(112.0);
    let (rect, response) =
        ui.allocate_exact_size(egui::Vec2::new(width, AUDIO_TAB_HEIGHT), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, label));
    if ui.is_rect_visible(rect) {
        let top = egui::CornerRadius {
            nw: 6,
            ne: 6,
            sw: 0,
            se: 0,
        };
        let label_colour = if selected {
            palette.text
        } else if response.hovered() {
            palette.text_2
        } else {
            label_colour
        };
        let label_galley = ui
            .painter()
            .layout_no_wrap(label.to_owned(), label_font, label_colour);
        if selected {
            ui.painter().rect_filled(rect, top, palette.surface);
            ui.painter().rect_stroke(
                rect,
                top,
                egui::Stroke::new(1.0, palette.border),
                egui::StrokeKind::Inside,
            );
            let accent = egui::Rect::from_min_max(
                egui::pos2(rect.left() + 1.0, rect.top() + 1.0),
                egui::pos2(rect.right() - 1.0, rect.top() + 3.0),
            );
            ui.painter()
                .rect_filled(accent, egui::CornerRadius::same(1), palette.accent);
        } else if response.hovered() {
            ui.painter().rect_filled(rect, top, palette.surface_2);
        }
        ui.painter().galley(
            egui::pos2(rect.left() + 16.0, rect.top() + 7.0),
            kicker_galley,
            kicker_colour,
        );
        ui.painter().galley(
            egui::pos2(rect.left() + 16.0, rect.top() + 22.0),
            label_galley,
            label_colour,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The existing Audio page, laid out as the mockup's first tab: four summary cards, the signal
/// lane, the voices beside the output level, and the filter, prepared graph and diagnostics
/// below the fold.
fn signal_tab(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>) {
    let sample_rate = audio
        .handle
        .as_ref()
        .map_or(audio.sample_rate, |handle| handle.info().sample_rate);
    audio_section(
        ui,
        "Motor de áudio",
        Some("vn-audio · vn-audio-io · vn-audio-session"),
        Some(
            "Duas vozes, envelope ADSR, canal, mixer, DC blocker e filtro. O topo mostra o \
             dispositivo, a taxa, o bloco e o estado do grafo; a saída fica no cartão de nível.",
        ),
    );

    signal_engine_cards(ui, audio);
    ui.add_space(10.0);
    engine_actions(ui, audio, actions);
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
    audio_section(
        ui,
        "Análise",
        Some("espectro · dispositivo · latência"),
        Some(
            "A segunda aba é curta de propósito. Reúne o espectro do sinal e as condições em que \
             está a ser tocado. O FFT acontece no controlo, a partir de um tap limitado da saída; \
             o motor não recebe FFT.",
        ),
    );

    spectrum_card(ui, audio);
    ui.add_space(10.0);
    analysis_engine_cards(ui, audio);
    ui.add_space(10.0);
    engine_actions(ui, audio, actions);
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
        "Espectro da saída do motor: a janela é Hann, o FFT acontece fora do callback e o tap é \
         limitado. A latência e a cauda continuam sendo as declaradas pelo grafo; a latência \
         medida do dispositivo pertence à fase de hardware.",
    );
}

fn card_header(ui: &mut Ui, title: &str, meta: &str) {
    let palette = theme::palette(ui.ctx());
    ui.horizontal(|ui| {
        micro_label(ui, title, palette.text_2);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            mono_caption(ui, meta, palette.text_4);
        });
    });
}

fn spectrum_card(ui: &mut Ui, audio: &mut AudioUi) {
    widgets::card(ui, |ui| {
        let previous_window = audio.spectrum_window_frames;
        let previous_smoothing = audio.spectrum_smoothing_percent;
        if audio.spectrum_channels() < 2 {
            audio.spectrum_channel = SpectrumChannel::Left;
        }
        let (state, tone) = if audio.spectrum_windows() > 0 {
            ("janela atual", Tone::Ok)
        } else if audio.is_running() {
            ("à espera", Tone::Slate)
        } else {
            ("sem saída", Tone::Slate)
        };
        card_header(ui, "Espectro", "SpectrumAnalyzer · vn-audio-analysis");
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
                        "desligada".to_owned()
                    } else {
                        format!("{percent}%")
                    },
                )
            })
            .collect();
        ui.horizontal_wrapped(|ui| {
            caption(ui, "canal");
            compact_dropdown(
                ui,
                "analysis-channel",
                &mut audio.spectrum_channel,
                &channel_options,
                72.0,
            );
            caption(ui, "janela");
            compact_dropdown(
                ui,
                "analysis-window",
                &mut audio.spectrum_window_frames,
                &window_options,
                100.0,
            );
            caption(ui, "suavização");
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
            let marker_label = peak.map(|peak| format!("pico {:.1} dBFS", peak.db));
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
                        "pico {:.1} Hz · {:.1} dBFS · {:.1} Hz/bin · {} bins · {} janelas",
                        peak.frequency_hz, peak.db, bin_hz, response.points, windows
                    ),
                );
            } else {
                caption(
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
            caption(ui, &message);
        }
        if audio.spectrum_dropped_frames() > 0 {
            caption(
                ui,
                &format!(
                    "{} frames ficaram fora do tap porque o anel estava cheio.",
                    audio.spectrum_dropped_frames()
                ),
            );
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            chip(ui, "FFT no controlo, fora do callback", Tone::Ok);
            chip(
                ui,
                &format!("janela {} f · Hann", audio.spectrum_window_frames),
                Tone::Na,
            );
            chip(ui, "L/R · suavização 0–90%", Tone::Na);
            chip(ui, "bins em dB", Tone::Na);
            chip(ui, "sem alocação no callback", Tone::Ok);
        });
    });
}

fn analysis_engine_cards(ui: &mut Ui, audio: &mut AudioUi) {
    card_grid(
        ui,
        audio,
        &[
            engine_device_card,
            engine_rate_card,
            engine_latency_card,
            drops_card,
        ],
    );
}

fn drops_card(ui: &mut Ui, audio: &mut AudioUi) {
    let dropped = audio.spectrum_dropped_frames();
    let (errors, events) = audio.handle.as_ref().map_or((0, 0), |handle| {
        let status = handle.status();
        (status.errors(), status.dropped_events())
    });
    let (state, tone) = if errors > 0 {
        (format!("{errors} erros"), Tone::Danger)
    } else if events > 0 {
        ("eventos perdidos".to_owned(), Tone::Warn)
    } else if dropped > 0 {
        ("tap com quedas".to_owned(), Tone::Warn)
    } else {
        ("limpo".to_owned(), Tone::Ok)
    };
    stat_card(ui, "Quedas", "tap", |ui| {
        ui.horizontal(|ui| {
            stat_value(ui, &format!("{dropped} frames"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                state_pill(ui, &state, tone);
            });
        });
        stat_support(
            ui,
            &format!("{events} eventos perdidos · {errors} erros · frames fora do tap"),
        );
    });
}

fn session_card(ui: &mut Ui, audio: &AudioUi, sample_rate: u32) {
    widgets::card(ui, |ui| {
        card_header(ui, "Sessão em uma linha", "sinal → motor → dispositivo");
        ui.add_space(8.0);
        let latency = audio
            .handle
            .as_ref()
            .map_or(audio.graph.latency_frames, |handle| {
                handle.status().latency_frames() as usize
            });
        let stages = [
            (
                "01 · sinal",
                "Sinal de teste",
                "2 vozes · ADSR".to_owned(),
                !audio.is_running(),
            ),
            (
                "02 · motor",
                "Grafo preparado",
                format!("{} nós · {latency} f", audio.graph.nodes.len()),
                false,
            ),
            (
                "03 · análise",
                "Tap SPSC",
                format!(
                    "{} f · janela {} f",
                    crate::audio::SPECTRUM_TAP_FRAMES,
                    audio.spectrum_window_frames
                ),
                false,
            ),
            (
                "04 · dispositivo",
                "Saída",
                if audio.is_running() {
                    format!("aberto · {sample_rate} Hz")
                } else {
                    format!("fechado · {sample_rate} Hz")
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
            "A demonstração toca o sinal de teste; não há arquivo nem reamostragem nesta sessão. \
             O adaptador de taxa e a sessão de arquivo existem no workspace e ainda não estão \
             ligados a esta página.",
        );
    });
}

fn stage_card(ui: &mut Ui, kicker: &str, name: &str, detail: &str, active: bool) {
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

fn analysis_detail_columns(ui: &mut Ui, audio: &AudioUi, sample_rate: u32) {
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

fn value_line(ui: &mut Ui, label: &str, value: &str) {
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

fn latency_clock_card(ui: &mut Ui, audio: &AudioUi, sample_rate: u32) {
    let (latency, tail) =
        audio
            .handle
            .as_ref()
            .map_or((audio.graph.latency_frames, audio.graph.tail), |handle| {
                let status = handle.status();
                (status.latency_frames() as usize, status.tail())
            });
    widgets::card(ui, |ui| {
        card_header(ui, "Latência & relógio", "declarado vs medido");
        ui.add_space(4.0);
        value_line(
            ui,
            "Grafo · declarado",
            &format!("{latency} f · {:.1} ms", frames_to_ms(latency, sample_rate)),
        );
        value_line(ui, "Cauda do grafo", &tail_text(tail, sample_rate));
        value_line(ui, "Taxa · adaptador", "não usado nesta sessão");
        value_line(ui, "Dispositivo · medido", "—");
        value_line(ui, "ClockRelation", "Unmeasured");
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            chip(ui, "medido só com loopback", Tone::Warn);
            chip(ui, "externo registrado", Tone::Na);
            chip(ui, "spread separado", Tone::Na);
        });
    });
}

fn spectrum_path_card(ui: &mut Ui) {
    widgets::card(ui, |ui| {
        card_header(ui, "Como o espectro entra", "implementado");
        ui.add_space(4.0);
        value_line(
            ui,
            "Tap",
            &format!("anel SPSC de {} frames", crate::audio::SPECTRUM_TAP_FRAMES),
        );
        value_line(ui, "FFT + janela", "no controlo, fora do callback");
        value_line(ui, "Buffers", "pré-alocados");
        value_line(ui, "Saída", "magnitude em dB por bin");
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            chip(ui, "implementado", Tone::Ok);
            chip(ui, "sem FFT em Engine::process", Tone::Ok);
            chip(ui, "trabalho limitado", Tone::Na);
        });
    });
}

fn claims_card(ui: &mut Ui, audio: &AudioUi) {
    widgets::card(ui, |ui| {
        card_header(ui, "O que esta aba pode afirmar", "regra de honestidade");
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if audio.is_running() {
                chip(ui, "formato negociado", Tone::Ok);
            } else {
                chip(ui, "formato ainda não negociado", Tone::Warn);
            }
            chip(ui, "contadores do callback", Tone::Ok);
            chip(ui, "latência declarada", Tone::Ok);
            chip(ui, "espectro calculado no controlo", Tone::Ok);
            chip(ui, "latência medida só com loopback", Tone::Warn);
            chip(ui, "«—» quando não há medição", Tone::Warn);
        });
    });
}

/// The two columns the mockup puts under the signal lane: the voices and their envelope on the
/// left, the output level on the right. The split stays readable while the level meter keeps
/// its own rhythm.
fn lower_columns(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool, sample_rate: u32) {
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

fn meter_card(ui: &mut Ui, audio: &mut AudioUi, sample_rate: u32) {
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
fn detail_columns(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool, actions: &mut Vec<Action>) {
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

type AudioCard = fn(&mut Ui, &mut AudioUi);

/// A row of cards that drops from four columns to two, then one, before the cards squeeze
/// their labels into each other. The mockup makes the same 4 → 2 move at its narrow width.
fn card_grid(ui: &mut Ui, audio: &mut AudioUi, cards: &[AudioCard]) {
    let width = ui.available_width();
    let columns = if width >= 1_060.0 {
        4
    } else if width >= 560.0 {
        2
    } else {
        1
    };
    let rows = cards.len().div_ceil(columns);
    for (index, row) in cards.chunks(columns).enumerate() {
        ui.columns(row.len(), |columns| {
            for (column, card) in columns.iter_mut().zip(row.iter()) {
                card(column, audio);
            }
        });
        if index + 1 < rows {
            ui.add_space(10.0);
        }
    }
}

fn signal_engine_cards(ui: &mut Ui, audio: &mut AudioUi) {
    card_grid(
        ui,
        audio,
        &[
            engine_device_card,
            engine_rate_card,
            engine_latency_card,
            engine_graph_card,
        ],
    );
}

fn engine_actions(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>) {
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
            if widgets::button_with(ui, start_kind, Some(Icon::Play), start_label, !audio.starting).clicked()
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
    ui.add_space(2.0);
    caption(
        ui,
        "Alterar dispositivo, taxa ou buffer aplica-se ao reiniciar. A saída abre \
         silenciosa; o callback nunca abre nem fecha o dispositivo.",
    );
}

fn engine_device_card(ui: &mut Ui, audio: &mut AudioUi) {
    let meta = if audio.handle.is_some() {
        "aberto"
    } else {
        "predefinição"
    };
    stat_card(ui, "Dispositivo", meta, |ui| {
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
        ui.add_space(2.0);
        let support = if audio.devices.is_empty() {
            "A lista ainda está vazia. «Atualizar» volta a perguntar ao sistema.".to_owned()
        } else if let Some(handle) = &audio.handle {
            let info = handle.info();
            format!("{} canais · {}", info.channels, info.sample_format)
        } else {
            "saída apenas · o sistema escolhe o formato".to_owned()
        };
        stat_support(ui, &support);
    });
}

fn engine_rate_card(ui: &mut Ui, audio: &mut AudioUi) {
    stat_card(ui, "Taxa e bloco", "exato", |ui| {
        let palette = theme::palette(ui.ctx());
        ui.columns(2, |columns| {
            micro_label(&mut columns[0], "taxa", palette.text_4);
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
            micro_label(&mut columns[1], "bloco", palette.text_4);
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
        ui.add_space(2.0);
        stat_support(ui, &format!("sem reamostragem · motor {MAX_BLOCK_FRAMES} f"));
    });
}

fn engine_latency_card(ui: &mut Ui, audio: &mut AudioUi) {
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
    stat_card(ui, "Latência declarada", "não medida", |ui| {
        stat_value(
            ui,
            &format!("{latency} f · {:.1} ms", frames_to_ms(latency, sample_rate)),
        );
        stat_support(
            ui,
            &format!("latência do grafo · cauda {}", tail_text(tail, sample_rate)),
        );
    });
}

fn engine_graph_card(ui: &mut Ui, audio: &mut AudioUi) {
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
    let rejected = audio
        .handle
        .as_ref()
        .map_or(0, |handle| handle.status().rejected_plans());
    stat_card(ui, "Grafo", "em uso", |ui| {
        ui.horizontal(|ui| {
            stat_value(ui, &format!("{} nós", audio.graph.nodes.len()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                state_pill(ui, state, tone);
            });
        });
        let support = if audio.prepared_changed() {
            "1 alteração preparada; o grafo atual continua a tocar".to_owned()
        } else if rejected > 0 {
            format!("{rejected} planos recusados")
        } else {
            "chaves estáveis · o grafo não trava o callback".to_owned()
        };
        stat_support(ui, &support);
    });
}

#[derive(Clone, Copy)]
struct FlowNode {
    key: Option<NodeKey>,
    name: &'static str,
    code: &'static str,
}

fn reference_flow(filter_key: NodeKey) -> [FlowNode; 10] {
    [
        FlowNode {
            key: Some(crate::audio::SIGNAL_A_KEY),
            name: "Sinal A",
            code: "voice.a",
        },
        FlowNode {
            key: Some(crate::audio::ENVELOPE_A_KEY),
            name: "Envelope A",
            code: "env.a",
        },
        FlowNode {
            key: Some(crate::audio::STRIP_A_KEY),
            name: "Canal A",
            code: "chan.a",
        },
        FlowNode {
            key: Some(crate::audio::SIGNAL_B_KEY),
            name: "Sinal B",
            code: "voice.b",
        },
        FlowNode {
            key: Some(crate::audio::ENVELOPE_B_KEY),
            name: "Envelope B",
            code: "env.b",
        },
        FlowNode {
            key: Some(crate::audio::STRIP_B_KEY),
            name: "Canal B",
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
            name: "Filtro",
            code: "filter",
        },
        FlowNode {
            key: None,
            name: "Saída",
            code: "out",
        },
    ]
}

fn signal_flow(ui: &mut Ui, audio: &AudioUi) {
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
    let hint = format!("{} nós · caminho mestre {latency} f", audio.graph.nodes.len());
    audio_section(ui, "Fluxo de sinal", Some(&hint), None);
    let nodes = reference_flow(audio.filter_key);
    flow_row(ui, "Voz A", &nodes[0..3], false, audio, sample_rate);
    ui.add_space(8.0);
    flow_row(ui, "Voz B", &nodes[3..6], false, audio, sample_rate);
    ui.add_space(8.0);
    flow_row(ui, "Mestre", &nodes[6..], true, audio, sample_rate);
}

fn flow_row(ui: &mut Ui, label: &str, nodes: &[FlowNode], master: bool, audio: &AudioUi, sample_rate: u32) {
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

fn flow_arrow(ui: &mut Ui) {
    let palette = theme::palette(ui.ctx());
    ui.label(
        RichText::new("→")
            .font(egui::FontId::new(theme::CAPTION, egui::FontFamily::Monospace))
            .color(palette.text_4),
    );
}

fn flow_node(ui: &mut Ui, node: &FlowNode, master: bool, width: f32, audio: &AudioUi, sample_rate: u32) {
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
                mono_caption(ui, &format!("{latency} · cauda {tail}"), palette.text_3);
            });
        });
    let rect = response.response.rect;
    if ui.is_rect_visible(rect) {
        let bar = egui::Rect::from_min_max(rect.min, egui::pos2(rect.left() + 2.0, rect.bottom()));
        ui.painter().rect_filled(bar, egui::CornerRadius::same(1), accent);
    }
}

fn mixer_card(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
    widgets::card(ui, |ui| {
        let palette = theme::palette(ui.ctx());
        ui.horizontal(|ui| {
            micro_label(ui, "vozes e envelope", palette.text_2);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                mono_caption(ui, "ADSR · tempo em ms", palette.text_4);
            });
        });
        ui.add_space(6.0);
        ui.columns(2, |columns| {
            let a = channel_controls(
                &mut columns[0],
                &mut audio.channel_a,
                "voz a",
                "voice.a",
                "audio-a-source",
            );
            let b = channel_controls(
                &mut columns[1],
                &mut audio.channel_b,
                "voz b",
                "voice.b",
                "audio-b-source",
            );
            *changed |= a || b;
        });
        ui.add_space(8.0);
        *changed |= master_row(ui, audio);
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            chip(ui, &envelope_summary("A", &audio.channel_a), Tone::Ok);
            chip(ui, &envelope_summary("B", &audio.channel_b), Tone::Na);
            chip(
                ui,
                &format!(
                    "filtro {} · DC {}",
                    choice_label(Filter::PARAMETERS, FILTER_TYPE, audio.filter_type),
                    if audio.dc_enabled { "ligado" } else { "desligado" }
                ),
                Tone::Na,
            );
        });
    });
}

fn envelope_summary(label: &str, channel: &ChannelUi) -> String {
    format!(
        "{label}: A {:.0} ms · D {:.0} ms · S {:.0}% · R {:.0} ms",
        channel.attack_ms, channel.decay_ms, channel.sustain_percent, channel.release_ms
    )
}

fn master_row(ui: &mut Ui, audio: &mut AudioUi) -> bool {
    let palette = theme::palette(ui.ctx());
    let mut changed = false;
    ui.horizontal(|ui| {
        micro_label(ui, "mestre", palette.text_4);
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
            caption(ui, state);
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
        micro_label(ui, name, palette.text_4);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(code)
                    .font(egui::FontId::new(10.0, egui::FontFamily::Monospace))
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
            caption(ui, note);
        }
    }
    ui.add_space(4.0);
    micro_label(ui, "envelope", palette.text_4);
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
            micro_label(ui, "filtro", palette.text_4);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                caption(ui, "barramento mestre");
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if parameter_switch(ui, DcBlocker::PARAMETERS, ENABLED, &mut audio.dc_enabled) {
                *changed = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                caption(ui, "remove o offset DC");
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
        caption(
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
            micro_label(ui, "grafo preparado", palette.text_4);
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
            caption(ui, &format!("Atual {nodes} nós"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                caption(ui, &format!("Preparado {nodes} nós"));
            });
        });
        ui.horizontal(|ui| {
            caption(
                ui,
                if changed {
                    "1 alteração"
                } else {
                    "sem alterações"
                },
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                caption(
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
            micro_label(ui, "transição", palette.text_4);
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
            caption(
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
        caption(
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
    micro_label(ui, description.name, palette.text_4);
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
            micro_label(ui, "diagnóstico", palette.text_4);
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
            caption(ui, "A abrir o dispositivo e a preparar o motor…");
        }
        ui.add_space(6.0);
        if widgets::button_with(ui, ButtonKind::Ghost, Some(Icon::Rows), "Abrir diagnóstico", true).clicked()
        {
            actions.push(Action::SetPage(Screen::Log));
        }
    });
}

fn info_row(ui: &mut Ui, label: &str, value: &str) {
    micro_label(ui, label, theme::palette(ui.ctx()).text_4);
    ui.label(
        RichText::new(value)
            .size(12.0)
            .color(theme::palette(ui.ctx()).text_2),
    );
    ui.end_row();
}

/// Draw the output meter and return whether its clip latch was cleared.
fn output_meter(
    ui: &mut Ui,
    reading: Option<MeterReading>,
    signal_on: bool,
    nodes: usize,
    rejected: u64,
    prepared_changed: bool,
) -> bool {
    let mut clear = false;
    widgets::card(ui, |ui| {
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
            micro_label(ui, "nível de saída", palette.text_2);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                state_pill(ui, state, tone);
            });
        });

        let row_width = ui.available_width();
        for (channel, current, channel_hold) in [("L", left, hold_left), ("R", right, hold_right)] {
            let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(row_width, 22.0), egui::Sense::hover());
            let painter = ui.painter();
            let row_font = egui::FontId::new(10.0, egui::FontFamily::Monospace);
            let bar_left = rect.left() + 26.0;
            let bar_right = (rect.right() - 78.0).max(bar_left + 16.0);
            let bar = egui::Rect::from_min_size(
                egui::pos2(bar_left, rect.top() + 3.0),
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
                format!("{} dBFS", format_db(current))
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

        let (scale_rect, _) = ui.allocate_exact_size(egui::Vec2::new(row_width, 18.0), egui::Sense::hover());
        let painter = ui.painter();
        let bar_left = scale_rect.left() + 26.0;
        let bar_right = (scale_rect.right() - 78.0).max(bar_left + 16.0);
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
                egui::FontId::new(10.0, egui::FontFamily::Monospace),
                palette.text_4,
            );
        }

        ui.add_space(2.0);
        let clip_text = if clipped == 1 {
            "1 amostra acima de 0 dBFS".to_owned()
        } else {
            format!("{clipped} amostras acima de 0 dBFS")
        };
        let note = if reading.is_some() {
            format!(
                "Pico retido {} dBFS · {clip_text} · o latch é da UI.",
                format_db(hold)
            )
        } else {
            "Sem saída aberta · a saída abre silenciosa.".to_owned()
        };
        ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(egui::Vec2::splat(6.0), egui::Sense::hover());
            ui.painter().circle_filled(dot.center(), 3.0, dot_colour);
            caption(ui, &note);
            if clip_latched
                && ui
                    .link(RichText::new("limpar").size(theme::MICRO).color(palette.accent))
                    .clicked()
            {
                clear = true;
            }
        });
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            chip(ui, &format!("{nodes} nós"), Tone::Na);
            chip(
                ui,
                &if rejected == 0 {
                    "0 recusados".to_owned()
                } else {
                    format!("{rejected} recusados")
                },
                if rejected == 0 { Tone::Ok } else { Tone::Warn },
            );
            chip(
                ui,
                if prepared_changed {
                    "alteração preparada"
                } else {
                    "plano atual estável"
                },
                if prepared_changed { Tone::Accent } else { Tone::Na },
            );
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
                ui.label(RichText::new(text).size(11.0).color(foreground));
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
            "VOZES E ENVELOPE",
            "VOZ A",
            "VOZ B",
            "FONTE",
            "Seno",
            "Fluxo de sinal",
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
            "ESPECTRO",
            "SpectrumAnalyzer · vn-audio-analysis",
            "canal",
            "janela",
            "suavização",
            "1024 f",
            "desligada",
            "sem saída",
            "SESSÃO EM UMA LINHA",
            "LATÊNCIA & RELÓGIO",
            "COMO O ESPECTRO ENTRA",
            "O QUE ESTA ABA PODE AFIRMAR",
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
    fn the_audio_page_fits_a_narrow_content_width() {
        let drawn = vn_ui_test::draw(1100.0, 2800.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            let _ = show(&mut window, ui, &world);
        });
        let rect = drawn
            .rect_of("Pico retido")
            .or_else(|| drawn.rect_of("Sem saída aberta"))
            .expect("the meter note is painted");
        assert!(
            rect.right() <= 1100.0,
            "the meter note runs past the page: {rect:?}"
        );
        let rect = drawn
            .rect_of("chaves estáveis · o grafo não trava o callback")
            .expect("the graph support is painted");
        assert!(
            rect.right() <= 1100.0,
            "the graph support runs past the page: {rect:?}"
        );
    }

    #[test]
    fn the_analysis_tab_fits_a_narrow_content_width() {
        let drawn = vn_ui_test::draw(1100.0, 3200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.tab = AudioTab::Analysis;
            let _ = show(&mut window, ui, &world);
        });
        for needle in [
            "Unmeasured",
            "não usado nesta sessão",
            "sem FFT em Engine::process",
        ] {
            let rect = drawn.rect_of(needle).expect("analysis text is painted");
            assert!(rect.right() <= 1100.0, "{needle:?} runs past the page: {rect:?}");
        }
    }

    #[test]
    fn the_audio_header_chips_show_the_live_rate_buffer_and_state() {
        let drawn = vn_ui_test::draw(700.0, 120.0, |ui| {
            header_chips(ui, 48_000, Some(64), true, true);
        });
        for expected in ["48000 Hz", "estéreo", "64 frames", "a soar"] {
            assert!(
                drawn.contains(expected),
                "missing {expected:?}: {}",
                drawn.transcript()
            );
        }
        let drawn = vn_ui_test::draw(700.0, 120.0, |ui| {
            header_chips(ui, 44_100, None, false, false);
        });
        for expected in ["44100 Hz", "bloco do sistema", "saída fechada"] {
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
