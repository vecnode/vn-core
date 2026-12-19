//! Performance controls: the bottom row, portamento, voice dynamics, MIDI input details, the
//! keyboard and the extra keyboard-modulation sources.

use egui::{RichText, Ui};

use vn_audio::{ModulationReadback, OSC_PARAMETERS, OSC_PORTAMENTO_MS, VoiceMode};

use crate::action::Action;
use crate::audio::{AudioUi, SYNTH_VOICES, SynthUi};
use crate::icons::Icon;
use crate::theme;
use crate::widgets::{self, ButtonKind};
use vn_ui::audio::{KeyboardEvent, KeyboardView, Knob, ModSourceButton};

use super::*;

/// The footer's 1/6 Portamento module: the glide type and time, separate from the voice card.
pub(crate) fn synth_portamento_card(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
    synth_card(ui, |ui| {
        ui.set_width(ui.available_width());
        let palette = theme::palette(ui.ctx());
        card_header_info(
            ui,
            "Portamento",
            "glide",
            "Porta type gates the pitch glide (Off, Auto on a reused or legato voice, On for every \
             note); Portamento is the glide time in milliseconds. The step sequencer and LFO \
             timing are separate controls.",
        );
        ui.horizontal_wrapped(|ui| {
            micro_label(ui, "porta type", palette.text_4);
            *changed |= widgets::dropdown(
                ui,
                "synth-portamento-type",
                &mut audio.synth.portamento_type,
                &portamento_options(),
            );
        });
        ui.horizontal_wrapped(|ui| {
            *changed |= parameter_knob(
                ui,
                OSC_PARAMETERS,
                OSC_PORTAMENTO_MS,
                &mut audio.synth.osc.portamento_ms,
            );
        });
    });
}

pub(crate) fn synth_voice_dynamics_card(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
    synth_card(ui, |ui| {
        ui.set_width(ui.available_width());
        let header = "poly / mono / legato".to_owned();
        card_header_info(
            ui,
            "Voice · dynamics",
            &header,
            "Poly, mono and legato set the allocator's note policy; Polyphony limits how many \
             voices of the prepared thirty-two may be allocated. Vel track interpolates amplitude \
             from raw velocity (1) to full level (0). Velocity, aftertouch, mod wheel, pitch bend \
             and the raw pitch wheel reach the sounding voices through the voice signal; the \
             pitch wheel is a matrix source and the bend remains the performance gesture. The \
             Portamento module beside this card owns the glide type and time.",
        );
        let palette = theme::palette(ui.ctx());
        ui.horizontal_wrapped(|ui| {
            micro_label(ui, "policy", palette.text_4);
            let state = if audio.synth_active() {
                format!("{} / {} voices", audio.synth_active_voices(), SYNTH_VOICES)
            } else if audio.is_running() {
                "synth idle".to_owned()
            } else {
                "output closed".to_owned()
            };
            caption(ui, &state);
        });
        ui.add_space(2.0);
        let mut mode = audio.synth.mode;
        let options = [
            (VoiceMode::Poly, "Poly".to_owned()),
            (VoiceMode::Mono, "Mono".to_owned()),
            (VoiceMode::Legato, "Legato".to_owned()),
        ];
        if widgets::dropdown(ui, "synth-voice-mode", &mut mode, &options) {
            audio.set_synth_mode(mode);
        }
        ui.horizontal_wrapped(|ui| {
            let polyphony_before = audio.synth.polyphony;
            *changed |= Knob::new("Voices", &mut audio.synth.polyphony, 1.0, SYNTH_VOICES as f64)
                .decimals(0)
                .size(30.0)
                .show(ui);
            if (audio.synth.polyphony - polyphony_before).abs() > 1e-9 {
                audio.set_synth_polyphony(audio.synth.polyphony);
            }
            *changed |= Knob::new("Vel track", &mut audio.synth.velocity_track, -1.0, 1.0)
                .decimals(2)
                .size(30.0)
                .amber()
                .show(ui);
            *changed |= Knob::new("Velocity", &mut audio.synth.velocity, 0.0, 1.0)
                .decimals(2)
                .size(30.0)
                .show(ui);
            let aftertouch_before = audio.synth.aftertouch;
            *changed |= Knob::new("Aftertouch", &mut audio.synth.aftertouch, 0.0, 1.0)
                .decimals(2)
                .size(30.0)
                .show(ui);
            if (audio.synth.aftertouch - aftertouch_before).abs() > 1e-9 {
                audio.set_synth_aftertouch(audio.synth.aftertouch);
            }
            let timbre_before = audio.synth.timbre;
            *changed |= Knob::new("Timbre", &mut audio.synth.timbre, 0.0, 1.0)
                .decimals(2)
                .size(30.0)
                .show(ui);
            if (audio.synth.timbre - timbre_before).abs() > 1e-9 {
                audio.set_synth_timbre(audio.synth.timbre);
            }
            let mod_before = audio.synth.mod_wheel;
            *changed |= Knob::new("Mod wheel", &mut audio.synth.mod_wheel, 0.0, 1.0)
                .decimals(2)
                .size(30.0)
                .show(ui);
            if (audio.synth.mod_wheel - mod_before).abs() > 1e-9 {
                audio.set_synth_mod_wheel(audio.synth.mod_wheel);
            }
            let bend_before = audio.synth.pitch_bend;
            *changed |= Knob::new("Bend", &mut audio.synth.pitch_bend, -1.0, 1.0)
                .decimals(2)
                .size(30.0)
                .show(ui);
            if (audio.synth.pitch_bend - bend_before).abs() > 1e-9 {
                audio.set_synth_pitch_bend(audio.synth.pitch_bend);
            }
            let range_before = audio.synth.pitch_bend_range;
            *changed |= Knob::new("Bend range", &mut audio.synth.pitch_bend_range, 0.0, 48.0)
                .unit("st")
                .decimals(0)
                .size(30.0)
                .show(ui);
            if (audio.synth.pitch_bend_range - range_before).abs() > 1e-9 {
                audio.set_synth_pitch_bend(audio.synth.pitch_bend);
            }
        });
        ui.horizontal_wrapped(|ui| {
            let sustain = audio.synth.sustain;
            if widgets::switch(ui, sustain, "Sustain pedal") {
                audio.set_synth_sustain(!sustain);
            }
            if widgets::button_with(
                ui,
                ButtonKind::Ghost,
                Some(Icon::Stop),
                "Panic · all notes off",
                audio.is_running(),
            )
            .clicked()
            {
                audio.synth_all_off();
            }
        });
    });
}

/// The active MIDI input selector, shared by the keyboard card and the Info panel.
///
/// Several inputs may be active together. The chips are a multi-select; the worker keeps the
/// selected names as its reconnect list, so a hot-plugged device returns without a new click.
pub(crate) fn midi_input_row(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>, id: &str) {
    let palette = theme::palette(ui.ctx());
    ui.push_id(id, |ui| {
        ui.horizontal_wrapped(|ui| {
            micro_label(ui, "MIDI inputs", palette.text_4);
            if audio.midi_devices.is_empty() {
                caption(ui, "No MIDI inputs found.");
            } else {
                for name in audio.midi_devices.clone() {
                    let selected = audio.midi_selected.iter().any(|picked| picked == &name);
                    if widgets::chip(ui, selected, &name).clicked() {
                        if let Some(position) = audio.midi_selected.iter().position(|picked| picked == &name)
                        {
                            audio.midi_selected.remove(position);
                        } else {
                            audio.midi_selected.push(name);
                        }
                    }
                }
            }
            let connected = !audio.midi_connected.is_empty();
            if connected
                && widgets::button_with(ui, ButtonKind::Ghost, Some(Icon::Stop), "Disconnect", true).clicked()
            {
                actions.push(Action::AudioMidiStop);
            }
            if !audio.midi_selected.is_empty() {
                let label = if connected { "Apply" } else { "Connect" };
                if widgets::button_with(ui, ButtonKind::Ghost, None, label, true).clicked() {
                    actions.push(Action::AudioMidiStart {
                        ports: audio.midi_selected.clone(),
                    });
                }
            }
            if widgets::button_with(ui, ButtonKind::Ghost, Some(Icon::Refresh), "MIDI inputs", true).clicked()
            {
                actions.push(Action::AudioMidiRefresh);
            }
            if connected {
                caption(ui, &format!("Connected: {}.", audio.midi_connected.join(", ")));
            }
            let waiting: Vec<&str> = audio
                .midi_selected
                .iter()
                .filter(|name| !audio.midi_devices.iter().any(|device| device == *name))
                .map(String::as_str)
                .collect();
            if !waiting.is_empty() {
                caption(ui, &format!("Waiting for: {}.", waiting.join(", ")));
            }
            if let Some(target) = audio.midi_learn_target {
                caption(
                    ui,
                    &format!("MIDI learn armed for {}; move a controller.", target.label()),
                );
                if widgets::button(ui, "Cancel").clicked() {
                    audio.midi_learn_target = None;
                    audio.midi_notice = Some("MIDI learn cancelled.".to_owned());
                }
            }
            if !audio.midi_learn_bindings.is_empty() {
                caption(
                    ui,
                    &format!("{} learned MIDI assignment(s).", audio.midi_learn_bindings.len()),
                );
                if id == "info-midi-port" {
                    for binding in &audio.midi_learn_bindings {
                        caption(
                            ui,
                            &format!("CC {} → {}", binding.controller, binding.target.label()),
                        );
                    }
                }
            }
        });
    });
}

pub(crate) fn synth_keyboard_card(ui: &mut Ui, audio: &mut AudioUi) {
    synth_card(ui, |ui| {
        ui.set_width(ui.available_width());
        let palette = theme::palette(ui.ctx());
        let lowest = audio.synth.keyboard_lowest - audio.synth.keyboard_lowest % 12;
        let low_octave = i32::from(lowest) / 12 - 1;
        let range_meta = format!("4 octaves · C{low_octave}–B{}", low_octave + 3);
        let range_short = format!("C{low_octave}–B{}", low_octave + 3);
        card_header_info(
            ui,
            "Keyboard",
            &range_meta,
            "Keeps released notes sounding until Hold is cleared; the Voice · Dynamics sustain \
             pedal shares this latch. Click or drag the keys; notes are scheduled a block ahead \
             and the allocator steals released voices before held ones. The arrows shift the \
             four-octave range one octave at a time without changing the allocator or the held \
             notes. Aftertouch and bend are channel values sent to sounding voices and applied \
             to the next note-on. The parser accepts raw MIDI 1.0 bytes, running status, SysEx \
             skipping, RPN selection and data entry. Channel 1 applies bend, pressure, mod wheel \
             and timbre to every voice; without a configured zone channels 2–16 act as member \
             channels for the note each holds. RPN 6 configures the lower and upper member \
             counts, a configured zone owns only its declared members, and RPN 0 sets the global \
             bend range. The open port and the hex field use the same parser and router; the \
             port runs on the worker, not the audio callback.",
        );
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let lowest = audio.synth.keyboard_lowest - audio.synth.keyboard_lowest % 12;
            if widgets::icon_button(ui, Icon::ChevronLeft, "Shift keyboard down an octave", lowest > 0)
                .clicked()
                && lowest > 0
            {
                audio.synth.keyboard_lowest = lowest - 12;
            }
            ui.label(
                RichText::new(&range_short)
                    .font(egui::FontId::new(8.5, egui::FontFamily::Monospace))
                    .color(palette.text_2),
            );
            if widgets::icon_button(ui, Icon::ChevronRight, "Shift keyboard up an octave", lowest < 72)
                .clicked()
                && lowest < 72
            {
                audio.synth.keyboard_lowest = lowest + 12;
            }
            ui.add_space(4.0);
            let held = audio.synth.sustain;
            if widgets::switch(ui, held, "Hold") {
                audio.set_synth_sustain(!held);
            }
            if ui.available_width() >= 160.0 {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(4.0);
                    caption(ui, "Click or drag to play");
                });
            }
        });
        ui.add_space(2.0);
        let events = KeyboardView::new(&audio.synth.pressed)
            .lowest(audio.synth.keyboard_lowest)
            .octaves(4)
            .height(50.0)
            .velocity(audio.synth.velocity)
            .show(ui);
        for event in events {
            match event {
                KeyboardEvent::NoteOn { note, velocity } => audio.synth_note_on(note, velocity),
                KeyboardEvent::NoteOff { note } => audio.synth_note_off(note),
            }
        }
    });
}

/// The MIDI/MPE diagnostics that used to sit under the keyboard, kept in the Info panel so the
/// main board matches the Signal Deck and the controls remain reachable.
pub(crate) fn synth_midi_details(ui: &mut Ui, audio: &mut AudioUi) {
    let palette = theme::palette(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        micro_label(ui, "MPE zones", palette.text_4);
        caption(
            ui,
            &format!(
                "lower {} member(s), upper {} member(s); {} MIDI message(s) routed",
                audio.mpe_lower_members, audio.mpe_upper_members, audio.midi_messages
            ),
        );
    });
    ui.horizontal_wrapped(|ui| {
        micro_label(ui, "RPN bend range", palette.text_4);
        caption(
            ui,
            &format!(
                "{:.2} st; RPN 0 data entry and the RPN 6 MPE Configuration Message are both decoded.",
                audio.synth.pitch_bend_range
            ),
        );
    });
    ui.horizontal_wrapped(|ui| {
        micro_label(ui, "Hardware capture", palette.text_4);
        if audio.midi_connected.is_empty() {
            caption(ui, "no port connected; the hex field exercises the same parser.");
        } else {
            caption(
                ui,
                &format!(
                    "connected to {}; the ports run on the worker and share the parser.",
                    audio.midi_connected.join(", ")
                ),
            );
        }
    });
    ui.horizontal(|ui| {
        micro_label(ui, "MIDI / MPE hex", palette.text_4);
        ui.add(
            egui::TextEdit::singleline(&mut audio.midi_hex)
                .hint_text("90 3C 7F  E0 00 40")
                .desired_width(230.0),
        );
        if widgets::button(ui, "Inject").clicked() {
            let _ = audio.inject_midi_hex();
        }
        if let Some(notice) = &audio.midi_notice {
            caption(ui, notice);
        }
    });
}

pub(crate) const KEYBOARD_MOD_SOURCES: [&str; 6] = [
    "Aftertouch",
    "Mod wheel",
    "Note",
    "Pitch wheel",
    "Velocity",
    "Random",
];

pub(crate) fn mod_source_slot(label: &str) -> Option<usize> {
    MOD_SOURCES
        .iter()
        .find(|(name, _)| *name == label)
        .map(|(_, slot)| *slot)
}

pub(crate) fn keyboard_mod_button(
    ui: &mut Ui,
    label: &str,
    selected: Option<&str>,
    readback: Option<&ModulationReadback>,
) -> bool {
    let Some(slot) = mod_source_slot(label) else {
        return false;
    };
    let is_selected = selected == Some(label);
    let (main, detail) = mod_source_parts(label);
    let level = readback.map_or(0.0, |readback| readback.value(slot));
    ModSourceButton::new(main, detail, level)
        .selected(is_selected)
        .show(ui)
        .clicked()
}

/// Helm's Keyboard Mod card: the six performance sources on the main board, with the rest in
/// a secondary drawer so every engine source remains reachable.
pub(crate) fn synth_extra_modulation_card(ui: &mut Ui, synth: &mut SynthUi) {
    synth_card(ui, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(
            ui,
            "Keyboard mod",
            "six performance sources",
            "Click a source to highlight its matrix rows and every destination control it reaches; \
             the line under each button is the latest block-rate readback. While a source is \
             selected, drag a compatible control to set its route depth, right-click the control \
             to connect or disconnect it, or use the control's modulation badge. The Routes view \
             holds the destination manager and matrix; the remaining engine sources are in the \
             More sources drawer below.",
        );
        let readback = synth.modulation.clone();
        egui::Grid::new("synth-keyboard-mod-sources")
            .num_columns(2)
            .spacing(egui::Vec2::new(4.0, 4.0))
            .show(ui, |ui| {
                for row in KEYBOARD_MOD_SOURCES.chunks(2) {
                    for label in row {
                        let clicked =
                            keyboard_mod_button(ui, label, synth.selected_mod_source, readback.as_ref());
                        if clicked {
                            synth.selected_mod_source = if synth.selected_mod_source == Some(*label) {
                                None
                            } else {
                                Some(*label)
                            };
                        }
                    }
                    ui.end_row();
                }
            });
        ui.add_space(2.0);
        if widgets::chip(ui, synth.more_sources_open, "More sources").clicked() {
            synth.more_sources_open = !synth.more_sources_open;
        }
        if synth.more_sources_open {
            ui.add_space(4.0);
            ui.separator();
            let remaining: Vec<(&str, usize)> = MOD_SOURCES
                .iter()
                .copied()
                .filter(|(label, _)| !KEYBOARD_MOD_SOURCES.contains(label))
                .collect();
            egui::Grid::new("synth-more-mod-sources")
                .num_columns(3)
                .spacing(egui::Vec2::new(4.0, 4.0))
                .show(ui, |ui| {
                    for (index, (label, slot)) in remaining.into_iter().enumerate() {
                        let is_selected = synth.selected_mod_source == Some(label);
                        let (main, detail) = mod_source_parts(label);
                        let level = readback.as_ref().map_or(0.0, |readback| readback.value(slot));
                        if ModSourceButton::new(main, detail, level)
                            .selected(is_selected)
                            .show(ui)
                            .clicked()
                        {
                            synth.selected_mod_source = if is_selected { None } else { Some(label) };
                        }
                        if index % 3 == 2 {
                            ui.end_row();
                        }
                    }
                });
        }
    });
}
