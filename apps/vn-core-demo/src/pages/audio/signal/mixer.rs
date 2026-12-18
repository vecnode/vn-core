//! The Signal bench's mixer surface: channel strips, the master row, envelope curve,
//! filter card and the prepared-graph card.

use egui::{RichText, Ui};

use vn_audio::{
    ATTACK, CUTOFF, ChannelStrip, DECAY, DcBlocker, ENABLED, Envelope, FILTER_FORM, FILTER_TYPE, FREQUENCY,
    Filter, GAIN_DB, MASTER_GAIN_DB, Mixer, PAN, Q, RELEASE, SUSTAIN, Signal, WAVEFORM, Waveform,
};

use crate::audio::{AudioUi, ChannelUi, FADE_MS, GraphTransition};
use crate::icons::Icon;
use crate::theme;
use crate::widgets::{self, ButtonKind, Tone};

use super::*;

pub(crate) fn mixer_card(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
    widgets::card(ui, |ui| {
        let palette = theme::palette(ui.ctx());
        ui.horizontal(|ui| {
            micro_label(ui, "voices & envelope", palette.text_2);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                mono_caption(ui, "ADSR · time in ms", palette.text_4);
            });
        });
        ui.add_space(6.0);
        ui.columns(2, |columns| {
            let a = channel_controls(
                &mut columns[0],
                &mut audio.channel_a,
                "voice a",
                "voice.a",
                "audio-a-source",
            );
            let b = channel_controls(
                &mut columns[1],
                &mut audio.channel_b,
                "voice b",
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
                    "filter {} · DC {}",
                    choice_label(Filter::PARAMETERS, FILTER_TYPE, audio.filter_type),
                    if audio.dc_enabled { "on" } else { "off" }
                ),
                Tone::Na,
            );
        });
    });
}

pub(crate) fn envelope_summary(label: &str, channel: &ChannelUi) -> String {
    format!(
        "{label}: A {:.0} ms · D {:.0} ms · S {:.0}% · R {:.0} ms",
        channel.attack_ms, channel.decay_ms, channel.sustain_percent, channel.release_ms
    )
}

pub(crate) fn master_row(ui: &mut Ui, audio: &mut AudioUi) -> bool {
    let palette = theme::palette(ui.ctx());
    let mut changed = false;
    ui.horizontal(|ui| {
        micro_label(ui, "master", palette.text_4);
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
                "sounding"
            } else if audio.is_running() {
                "silent"
            } else {
                "output closed"
            };
            caption(ui, state);
            ui.add_space(6.0);
            let (kind, icon, label) = if audio.signal_on {
                (ButtonKind::Secondary, Icon::Stop, "Stop signal")
            } else {
                (ButtonKind::Primary, Icon::Play, "Play signal")
            };
            if widgets::button_with(ui, kind, Some(icon), label, audio.is_running()).clicked() {
                let next = !audio.signal_on;
                audio.set_signal(next);
            }
        });
    });
    changed
}

pub(crate) fn channel_controls(
    ui: &mut Ui,
    channel: &mut ChannelUi,
    name: &str,
    code: &str,
    source_salt: &str,
) -> bool {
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
            "For noise, frequency is the filter cutoff."
        } else if waveform == Waveform::Impulse {
            "Frequency is the impulse rate."
        } else if !waveform.uses_frequency() {
            "Ignored for this source."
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

pub(crate) fn envelope_curve(ui: &mut Ui, channel: &ChannelUi) {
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

pub(crate) fn filter_card(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
    widgets::card(ui, |ui| {
        ui.set_min_height(240.0);
        let palette = theme::palette(ui.ctx());
        ui.horizontal(|ui| {
            micro_label(ui, "filter", palette.text_2);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                caption(ui, "master bus");
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if parameter_switch(ui, DcBlocker::PARAMETERS, ENABLED, &mut audio.dc_enabled) {
                *changed = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                caption(ui, "removes the DC offset");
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
            "On the master bus, after the sum. The form is prepared and swaps the filter node; \
             type, cutoff and Q stay live.",
        );
    });
}

pub(crate) fn prepared_graph_card(ui: &mut Ui, audio: &mut AudioUi) {
    widgets::card(ui, |ui| {
        let palette = theme::palette(ui.ctx());
        let changed = audio.prepared_changed();
        ui.horizontal(|ui| {
            micro_label(ui, "prepared graph", palette.text_2);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (label, tone) = if changed {
                    ("ready", Tone::Ok)
                } else {
                    ("up to date", Tone::Slate)
                };
                state_pill(ui, label, tone);
            });
        });
        ui.add_space(6.0);
        let nodes = audio.graph.nodes.len();
        ui.horizontal(|ui| {
            caption(ui, &format!("Current {nodes} nodes"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                caption(ui, &format!("Prepared {nodes} nodes"));
            });
        });
        ui.horizontal(|ui| {
            caption(ui, if changed { "1 change" } else { "no changes" });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                caption(
                    ui,
                    if changed {
                        "stable keys preserved"
                    } else {
                        "the graph is up to date"
                    },
                );
            });
        });
        ui.add_space(8.0);
        if changed {
            let from = choice_label(Filter::PARAMETERS, FILTER_FORM, audio.filter_form);
            let to = choice_label(Filter::PARAMETERS, FILTER_FORM, audio.prepared_filter_form);
            ui.label(
                RichText::new(format!("Filter: form {from} → {to}"))
                    .size(theme::BODY)
                    .color(palette.text_2),
            );
            let preserved = audio.prepared_preserved_nodes();
            let state_note = match audio.transition {
                GraphTransition::CutRetain => {
                    format!("{preserved} of {nodes} keep state across the cut")
                }
                GraphTransition::CutFresh => {
                    format!("{preserved} of {nodes} keep state; this cut starts fresh")
                }
                GraphTransition::Fade => {
                    format!("{preserved} of {nodes} keep state; this fade starts fresh")
                }
            };
            ui.label(
                RichText::new(state_note)
                    .size(theme::CAPTION)
                    .color(palette.text_3),
            );
            ui.add_space(6.0);
            micro_label(ui, "transition", palette.text_4);
            let options = vec![
                (GraphTransition::CutRetain, "Cut · keep state".to_owned()),
                (GraphTransition::CutFresh, "Cut · fresh state".to_owned()),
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
                    "Apply graph",
                    audio.handle.is_some(),
                )
                .clicked()
                {
                    let _ = audio.apply_prepared_graph();
                }
                if widgets::button_with(ui, ButtonKind::Secondary, None, "Discard", audio.handle.is_some())
                    .clicked()
                {
                    audio.prepared_filter_form = audio.filter_form;
                    audio.prepared_error = None;
                }
            });
        } else {
            caption(
                ui,
                "Change the filter form to prepare a new node. The current graph keeps playing \
                 until you apply.",
            );
        }
        if let Some(error) = &audio.prepared_error {
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!("Publication was refused: {error}"))
                    .size(theme::CAPTION)
                    .color(palette.warn),
            );
        }
        ui.add_space(6.0);
        caption(
            ui,
            "The current graph keeps playing during the transition; the old one is released on \
             the control thread.",
        );
    });
}
