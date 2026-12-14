//! The Audio page: one live engine, one device, one honest meter.

use egui::{RichText, Ui};

use crate::action::Action;
use crate::audio::{BUFFER_FRAMES, SAMPLE_RATES};
use crate::theme;
use crate::widgets;
use crate::window::Window;
use crate::world::World;

/// Draw the Audio page and return the control changes the shell must carry out.
pub fn show(window: &mut Window, ui: &mut Ui, _world: &World) -> Vec<Action> {
    let mut actions = Vec::new();
    let audio = &mut window.audio;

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
            "Um grafo mínimo no motor puro: um seno estéreo entra num ganho e sai para o \
             dispositivo. O motor é preparado fora do callback; o callback só processa, \
             converte e publica contadores. Um evento de parâmetro muda o ganho ou a \
             frequência sem reconstruir o grafo.",
        ),
    );

    ui.add_space(4.0);
    ui.columns(2, |columns| {
        widgets::card(&mut columns[0], |ui| {
            widgets::micro_label(ui, "saída", theme::palette(ui.ctx()).text_4);
            let devices = audio.devices.clone();
            let selected = audio
                .device
                .clone()
                .unwrap_or_else(|| "Predefinição do sistema".to_owned());
            egui::ComboBox::from_id_salt("audio-device")
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut audio.device, None, "Predefinição do sistema");
                    for device in &devices {
                        let label = if device.is_default {
                            format!("{} (predefinição)", device.name)
                        } else {
                            device.name.clone()
                        };
                        ui.selectable_value(&mut audio.device, Some(device.name.clone()), label);
                    }
                });
            if devices.is_empty() {
                widgets::caption(
                    ui,
                    "A lista ainda está vazia. «Atualizar» volta a perguntar ao sistema.",
                );
            }

            ui.add_space(8.0);
            widgets::micro_label(ui, "taxa de amostragem", theme::palette(ui.ctx()).text_4);
            egui::ComboBox::from_id_salt("audio-rate")
                .selected_text(format!("{} Hz", audio.sample_rate))
                .show_ui(ui, |ui| {
                    for rate in SAMPLE_RATES {
                        ui.selectable_value(&mut audio.sample_rate, rate, format!("{rate} Hz"));
                    }
                });

            ui.add_space(8.0);
            widgets::micro_label(ui, "buffer do sistema", theme::palette(ui.ctx()).text_4);
            egui::ComboBox::from_id_salt("audio-buffer")
                .selected_text(buffer_label(audio.buffer_frames))
                .show_ui(ui, |ui| {
                    for frames in BUFFER_FRAMES {
                        ui.selectable_value(&mut audio.buffer_frames, frames, buffer_label(frames));
                    }
                });

            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if widgets::button_enabled(ui, "Atualizar", !audio.refreshing).clicked() {
                    audio.refreshing = true;
                    actions.push(Action::AudioRefreshDevices);
                }
                let start_label = if audio.starting {
                    "A iniciar…"
                } else if audio.is_running() {
                    "Reiniciar"
                } else {
                    "Iniciar"
                };
                if widgets::primary_button_enabled(ui, start_label, !audio.starting).clicked() {
                    audio.starting = true;
                    actions.push(Action::AudioStart {
                        device: audio.device.clone(),
                        sample_rate: audio.sample_rate,
                        buffer_frames: audio.buffer_frames,
                    });
                }
                if widgets::button_enabled(ui, "Parar", audio.is_active()).clicked() {
                    actions.push(Action::AudioStop);
                }
            });
            ui.add_space(4.0);
            widgets::caption(
                ui,
                "Alterar dispositivo, taxa ou buffer aplica-se ao reiniciar. O callback \
                 nunca abre nem fecha o dispositivo.",
            );
        });

        widgets::card(&mut columns[1], |ui| {
            widgets::micro_label(ui, "sinal", theme::palette(ui.ctx()).text_4);
            if ui
                .add(
                    egui::Slider::new(&mut audio.frequency, 55.0..=2_000.0)
                        .logarithmic(true)
                        .text("Frequência")
                        .suffix(" Hz")
                        .fixed_decimals(1),
                )
                .changed()
            {
                audio.push_frequency();
            }
            if ui
                .add(
                    egui::Slider::new(&mut audio.gain, 0.0..=0.5)
                        .text("Ganho (linear)")
                        .fixed_decimals(2),
                )
                .changed()
            {
                audio.push_gain();
            }
            ui.add_space(6.0);
            match &audio.handle {
                Some(handle) => {
                    let status = handle.status();
                    let peak = status.peak();
                    meter(ui, peak);
                    widgets::caption(
                        ui,
                        &format!(
                            "pico {:.1} dBFS · {} frames · {} callback(s)",
                            to_db(peak),
                            status.frames(),
                            status.callbacks()
                        ),
                    );
                }
                None => {
                    meter(ui, 0.0);
                    widgets::caption(ui, "sem stream: o medidor fica em repouso");
                }
            }
        });
    });

    ui.add_space(8.0);
    widgets::card(ui, |ui| {
        widgets::micro_label(ui, "estado", theme::palette(ui.ctx()).text_4);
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
                        info_row(ui, "erros do dispositivo", &status.errors().to_string());
                        info_row(ui, "eventos perdidos", &status.dropped_events().to_string());
                        info_row(ui, "amostras acima de 0 dBFS", &status.clipped().to_string());
                    });
                if status.errors() > 0 {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "O dispositivo relatou um erro. Para o stream e inicia de novo; \
                             esta camada não tenta recuperar dentro do callback.",
                        )
                        .size(theme::CAPTION)
                        .color(theme::palette(ui.ctx()).warn),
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

    actions
}

fn buffer_label(frames: Option<u32>) -> String {
    frames.map_or_else(
        || "Predefinição do sistema".to_owned(),
        |frames| format!("{frames} frames"),
    )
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

/// A simple horizontal meter on a dB scale from -60 dBFS to full scale.
fn meter(ui: &mut Ui, peak: f64) {
    let palette = theme::palette(ui.ctx());
    let width = ui.available_width().max(160.0);
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(width, 18.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, theme::radius_small(), palette.border_2);
    let fraction = if peak > 0.0 {
        (((to_db(peak) + 60.0) / 60.0).clamp(0.0, 1.0)) as f32
    } else {
        0.0
    };
    if fraction > 0.0 {
        let filled =
            egui::Rect::from_min_size(rect.min, egui::Vec2::new(rect.width() * fraction, rect.height()));
        let colour = if peak > 0.98 {
            palette.danger
        } else if peak > 0.7 {
            palette.warn
        } else {
            palette.accent
        };
        ui.painter().rect_filled(filled, theme::radius_small(), colour);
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
        let drawn = vn_ui_test::draw(1100.0, 900.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            let _ = show(&mut window, ui, &world);
        });
        assert!(drawn.contains("Motor de áudio"), "{}", drawn.transcript());
        assert!(drawn.contains("Parado"), "{}", drawn.transcript());
    }
}
