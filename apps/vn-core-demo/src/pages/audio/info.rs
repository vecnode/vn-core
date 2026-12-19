//! The Synth Info panel: a read-only account of what the current patch and engine
//! state are doing.

use egui::Ui;

use crate::action::Action;
use crate::audio::{AudioTab, AudioUi, SynthSkin};
use crate::icons::Icon;
use crate::theme;
use crate::widgets::{self, ButtonKind};

use super::*;

/// Helm's Info panel: global audio, MIDI and presentation settings.
pub(crate) fn synth_info_panel(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>) {
    if !audio.info_open {
        return;
    }
    let labels = vn_ui::labels::Labels::ENGLISH;
    let shown = vn_ui::modal::show_with(
        ui.ctx(),
        "audio-info",
        "Info",
        vn_ui::modal::Size::fixed(540.0, 720.0),
        &labels,
        |ui| {
            let palette = theme::palette(ui.ctx());
            egui::ScrollArea::vertical()
                .max_height(680.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    micro_label(ui, "Settings", palette.text_3);
                    let animate = audio.animate_graphics;
                    if widgets::switch(ui, animate, "Animate Graphics") {
                        audio.animate_graphics = !animate;
                    }
                    caption(
                        ui,
                        "Animate the oscilloscope, envelopes, LFOs and modulation meters.",
                    );
                    let focus = audio.synth_focus_mode;
                    if widgets::switch(ui, focus, "Synth focus mode") {
                        audio.synth_focus_mode = !focus;
                    }
                    caption(
                        ui,
                        "Hide the shell rail and top bar for Helm-like full-window proportions. The \
                         instrument bar's eye button toggles the same mode.",
                    );
                    let neutral = audio.synth_skin == SynthSkin::Helm;
                    if widgets::switch(ui, neutral, "Helm neutral skin") {
                        audio.synth_skin = if neutral {
                            SynthSkin::VnCore
                        } else {
                            SynthSkin::Helm
                        };
                    }
                    caption(
                        ui,
                        &format!(
                            "Current skin: {}. The optional neutral grey Helm-style variant for this \
                             Audio page; vn-core remains the default.",
                            audio.synth_skin.label()
                        ),
                    );
                    ui.add_space(4.0);
                    let default = crate::look::BRAND.geometry.window_start;
                    let current = ui
                        .ctx()
                        .input(|input| input.viewport().inner_rect.map(|rect| rect.size()))
                        .unwrap_or_else(|| ui.ctx().content_rect().size());
                    let percent = if default[0] > 0.0 && default[1] > 0.0 {
                        (((current.x / default[0]) + (current.y / default[1])) * 50.0).round() as i32
                    } else {
                        100
                    };
                    ui.horizontal_wrapped(|ui| {
                        micro_label(ui, "Window size", palette.text_3);
                        caption(ui, &format!("{percent}% · {:.0} × {:.0}", current.x, current.y));
                        for option in [100, 125, 150, 200] {
                            if widgets::chip(ui, false, &format!("{option}%")).clicked() {
                                let size = egui::Vec2::new(
                                    default[0] * option as f32 / 100.0,
                                    default[1] * option as f32 / 100.0,
                                );
                                ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                            }
                        }
                    });
                    caption(ui, "Sets the window to a percentage of its default size.");
                    ui.add_space(6.0);
                    micro_label(ui, "Audio output", palette.text_3);
                    engine_device_row(ui, audio);
                    engine_rate_row(ui, audio);
                    ui.horizontal_wrapped(|ui| {
                        engine_action_buttons(ui, audio, actions);
                    });
                    ui.add_space(6.0);
                    micro_label(ui, "Signal test & WAV", palette.text_3);
                    ui.horizontal_wrapped(|ui| {
                        if widgets::button_with(ui, ButtonKind::Secondary, None, "Signal test bench", true)
                            .clicked()
                        {
                            audio.set_tab(AudioTab::Signal);
                            audio.info_open = false;
                        }
                        if widgets::button_with(ui, ButtonKind::Secondary, None, "Analysis", true).clicked() {
                            audio.set_tab(AudioTab::Analysis);
                            audio.info_open = false;
                        }
                    });
                    caption(
                        ui,
                        "The test bench runs two clean voices and a filter; use the same note and \
                         waveform in Helm to compare. Analysis shows the spectrum and the callback \
                         counters.",
                    );
                    ui.horizontal_wrapped(|ui| {
                        if widgets::button_with(ui, ButtonKind::Ghost, None, "Save 440 Hz test tone", true)
                            .clicked()
                        {
                            actions.push(Action::AudioRenderTestTone {
                                path: wav_export_path(audio, "vn-core-test-tone-440"),
                            });
                        }
                        if widgets::button_with(ui, ButtonKind::Ghost, None, "Save current patch", true)
                            .clicked()
                        {
                            let stem = format!("vn-core-{}", helm_safe_stem(&audio.patch_name));
                            match serde_json::to_string(&audio.synth_patch()) {
                                Ok(patch) => actions.push(Action::AudioRenderPatchWav {
                                    path: wav_export_path(audio, &stem),
                                    patch,
                                }),
                                Err(error) => {
                                    audio.patch_notice =
                                        Some(format!("the patch was not serialized: {error}"));
                                }
                            }
                        }
                    });
                    caption(
                        ui,
                        "Writes 48 kHz / 24-bit stereo WAVs to the downloads folder, or to the data \
                         folder when downloads is unavailable. Patch exports hold C4 for 1.5 s with \
                         a 2 s tail; the test tone is two seconds of 440 Hz with short edge fades.",
                    );
                    ui.add_space(6.0);
                    micro_label(ui, "Active MIDI inputs", palette.text_3);
                    midi_input_row(ui, audio, actions, "info-midi-port");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        micro_label(ui, "Updates", palette.text_3);
                        let _ = widgets::button_with(
                            ui,
                            ButtonKind::Ghost,
                            Some(Icon::Refresh),
                            "Check for Updates",
                            false,
                        );
                    });
                    caption(
                        ui,
                        "Update checks are not part of this build; vn-net stays separate.",
                    );
                    ui.add_space(4.0);
                    caption(ui, &format!("vn-core {}", env!("CARGO_PKG_VERSION")));
                    ui.add_space(4.0);
                    micro_label(ui, "MIDI / MPE", palette.text_3);
                    synth_midi_details(ui, audio);
                });
        },
    );
    if shown.closed {
        audio.info_open = false;
    }
}
