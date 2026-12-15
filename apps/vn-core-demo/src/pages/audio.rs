//! The Audio page: one live engine, one device, one honest meter.

use egui::{RichText, Ui};

use vn_audio::{
    ATTACK, CUTOFF, ChannelStrip, DECAY, DcBlocker, ENABLED, Envelope, FILTER_FORM, FILTER_TYPE, FREQUENCY,
    Filter, GAIN_DB, MASTER_GAIN_DB, Mixer, PAN, ParameterDescriptor, ParameterFormat, ParameterId,
    ParameterKind, ParameterScale, Q, RELEASE, SUSTAIN, Signal, WAVEFORM, Waveform,
};

use crate::action::Action;
use crate::audio::{AudioUi, BUFFER_FRAMES, ChannelUi, MeterReading, SAMPLE_RATES};
use crate::icons::Icon;
use crate::theme;
use crate::widgets::{self, ButtonKind, Tone};
use crate::window::Window;
use crate::world::World;

/// The bottom of the meter's scale; anything quieter reads as silence.
const METER_FLOOR_DB: f64 = -60.0;

/// Draw the Audio page and return the control changes the shell must carry out.
pub fn show(window: &mut Window, ui: &mut Ui, _world: &World) -> Vec<Action> {
    let mut actions = Vec::new();
    let audio = &mut window.audio;
    audio.reclaim_retired();

    if !audio.devices_requested {
        audio.devices_requested = true;
        audio.refreshing = true;
        actions.push(Action::AudioRefreshDevices);
    }

    widgets::section(
        ui,
        "Motor de áudio",
        Some("vn-audio · cpal"),
        Some(
            "Dois canais de fonte, cada um com envelope, ganho e pan, entram num mixer; um \
             bloqueador DC e um filtro de um polo ou biquad ficam no barramento mestre. O motor \
             é preparado fora do callback; o callback só processa, converte e publica \
             contadores. Um evento de parâmetro muda o grafo sem o reconstruir.",
        ),
    );

    ui.add_space(4.0);
    ui.columns(2, |columns| {
        device_card(&mut columns[0], audio, &mut actions);
        status_card(&mut columns[1], audio);
    });

    ui.add_space(8.0);
    let mut changed = false;
    mixer_card(ui, audio, &mut changed);

    ui.add_space(8.0);
    let meter = audio.meter_reading();
    let signal_on = audio.signal_on;
    let sample_rate = audio
        .handle
        .as_ref()
        .map_or(audio.sample_rate, |handle| handle.info().sample_rate);
    let mut clear_clip = false;
    ui.columns(2, |columns| {
        filter_card(&mut columns[0], audio, &mut changed);
        clear_clip = output_meter(&mut columns[1], meter, signal_on, sample_rate);
    });
    if clear_clip {
        audio.clear_clip();
    }
    if changed {
        audio.push_parameters();
    }

    actions
}

fn device_card(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>) {
    widgets::card(ui, |ui| {
        let palette = theme::palette(ui.ctx());
        widgets::micro_label(ui, "saída", palette.text_4);
        ui.add_space(4.0);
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
        }

        ui.add_space(8.0);
        ui.columns(2, |columns| {
            widgets::micro_label(&mut columns[0], "taxa de amostragem", palette.text_4);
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
            widgets::micro_label(&mut columns[1], "buffer do sistema", palette.text_4);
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

        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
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
        });
        ui.add_space(4.0);
        widgets::caption(
            ui,
            "Alterar dispositivo, taxa ou buffer aplica-se ao reiniciar. A saída abre \
             silenciosa; o callback nunca abre nem fecha o dispositivo.",
        );
    });
}

fn mixer_card(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
    widgets::card(ui, |ui| {
        let palette = theme::palette(ui.ctx());
        ui.horizontal(|ui| {
            widgets::micro_label(ui, "mixer", palette.text_4);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::caption(ui, "canais A + B → soma");
            });
        });
        ui.add_space(6.0);
        ui.columns(2, |columns| {
            let a = channel_controls(&mut columns[0], &mut audio.channel_a, "canal a", "audio-a-source");
            let b = channel_controls(&mut columns[1], &mut audio.channel_b, "canal b", "audio-b-source");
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

fn channel_controls(ui: &mut Ui, channel: &mut ChannelUi, name: &str, source_salt: &str) -> bool {
    let palette = theme::palette(ui.ctx());
    let mut changed = false;
    widgets::micro_label(ui, name, palette.text_4);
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
            *changed |= parameter_choice(
                &mut columns[1],
                Filter::PARAMETERS,
                FILTER_FORM,
                &mut audio.filter_form,
                "audio-filter-form",
            );
        });
        ui.add_space(4.0);
        *changed |= parameter_slider(ui, Filter::PARAMETERS, CUTOFF, &mut audio.filter_cutoff_hz);
        *changed |= parameter_slider(ui, Filter::PARAMETERS, Q, &mut audio.filter_q);
        widgets::caption(
            ui,
            "No barramento mestre, depois da soma. Q só se aplica ao biquad.",
        );
    });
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

fn status_card(ui: &mut Ui, audio: &AudioUi) {
    widgets::card(ui, |ui| {
        let palette = theme::palette(ui.ctx());
        widgets::micro_label(ui, "estado", palette.text_4);
        if audio.starting {
            widgets::caption(ui, "A abrir o dispositivo e a preparar o motor…");
        }
        match &audio.handle {
            Some(handle) => {
                let info = handle.info();
                let status = handle.status();
                egui::Grid::new("audio-info")
                    .num_columns(2)
                    .spacing([18.0, 4.0])
                    .show(ui, |ui| {
                        info_row(ui, "dispositivo", &info.device);
                        info_row(
                            ui,
                            "formato",
                            &format!(
                                "{} canais · {} Hz · {}",
                                info.channels, info.sample_rate, info.sample_format
                            ),
                        );
                        info_row(
                            ui,
                            "buffer",
                            &info.buffer_frames.map_or_else(
                                || "predefinição do sistema".to_owned(),
                                |frames| format!("{frames} frames"),
                            ),
                        );
                        info_row(
                            ui,
                            "sinal",
                            if audio.signal_on { "a soar" } else { "em silêncio" },
                        );
                        info_row(ui, "erros do dispositivo", &status.errors().to_string());
                        info_row(ui, "eventos perdidos", &status.dropped_events().to_string());
                        info_row(ui, "amostras acima de 0 dBFS", &status.clipped().to_string());
                    });
                if status.errors() > 0 {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "O dispositivo relatou um erro. Fecha a saída e abre de novo; \
                             esta camada não tenta recuperar dentro do callback.",
                        )
                        .size(theme::CAPTION)
                        .color(palette.warn),
                    );
                }
            }
            None if !audio.starting => {
                widgets::caption(
                    ui,
                    "Parado. O motor puro está pronto; um stream é aberto só quando pedires.",
                );
            }
            None => {}
        }
        ui.add_space(4.0);
        widgets::caption(
            ui,
            "Primeira fatia: saída apenas, taxa exata sem reamostragem, sem ASIO nem modo \
             exclusivo, sem dither em PCM inteiro, sem ficheiros nem MIDI. O registo completo \
             dos limites está em docs/AUDIO.md.",
        );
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
        let drawn = vn_ui_test::draw(1100.0, 2000.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            let _ = show(&mut window, ui, &world);
        });
        assert!(drawn.contains("Motor de áudio"), "{}", drawn.transcript());
        assert!(drawn.contains("Tocar sinal"), "{}", drawn.transcript());
        assert!(drawn.contains("MIXER"), "{}", drawn.transcript());
        assert!(drawn.contains("CANAL A"), "{}", drawn.transcript());
        assert!(drawn.contains("FONTE"), "{}", drawn.transcript());
        assert!(drawn.contains("Seno"), "{}", drawn.transcript());
        assert!(drawn.contains("NÍVEL DE SAÍDA"), "{}", drawn.transcript());
        assert!(drawn.contains("fechado"), "{}", drawn.transcript());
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
