//! The Audio page: one live engine, one device, one honest meter.
//!
//! The page is split into feature modules: the shared page chrome, the instrument bar, the
//! patch browser and Helm exchange, the Synth sections, the Signal test bench, the Analysis
//! tab, the parameter adapters and the output meter. This file owns the top-level `show` entry
//! point, tab dispatch and the two page-shell helpers; the public names stay available at
//! `pages::audio` through the private glob imports below.

use egui::Ui;

use crate::action::Action;
use crate::audio::{AudioTab, AudioUi, SynthSkin};
use crate::theme;
use crate::window::Window;
use crate::world::World;

mod analysis;
mod info;
mod instrument_bar;
mod meter;
mod parameters;
mod patch;
mod shared;
mod signal;
mod synth;

use analysis::*;
use info::*;
use instrument_bar::*;
use meter::*;
use parameters::*;
use patch::*;
use shared::*;
use signal::*;
use synth::*;

pub(crate) use shared::header_chips;

/// Draw the Audio page and return the control changes the shell must carry out.
pub fn show(window: &mut Window, ui: &mut Ui, world: &World) -> Vec<Action> {
    let mut actions = Vec::new();
    // The Signal Deck uses its own deeper canvas behind the cards; the suite chrome keeps its
    // own panel fill outside this rectangle.
    let canvas = if theme::is_dark(ui.ctx()) {
        egui::Color32::from_rgb(0x07, 0x0E, 0x19)
    } else {
        egui::Color32::from_rgb(0xE9, 0xEE, 0xF6)
    };
    ui.painter()
        .rect_filled(ui.max_rect(), egui::CornerRadius::ZERO, canvas);
    window.audio.helm_io_dir = if world.paths.downloads.trim().is_empty() {
        world.paths.data.clone()
    } else {
        world.paths.downloads.clone()
    };
    let base_theme = theme::theme(ui.ctx());
    let helm_skin = window.audio.synth_skin == SynthSkin::Helm;
    if helm_skin {
        theme::apply_theme(ui.ctx(), &helm_neutral_theme(&base_theme));
    }
    {
        let audio = &mut window.audio;
        audio.reclaim_retired();
        audio.pump_spectrum();
        audio.advance_patterns();
        if audio.animate_graphics {
            audio.pump_synth_analysis();
        }
        if !audio.devices_requested {
            audio.devices_requested = true;
            audio.refreshing = true;
            actions.push(Action::AudioRefreshDevices);
        }
        if !audio.midi_devices_requested {
            audio.midi_devices_requested = true;
            actions.push(Action::AudioMidiRefresh);
        }
        if !audio.auto_open_attempted {
            audio.auto_open_attempted = true;
            if !audio.is_active() {
                audio.starting = true;
                actions.push(Action::AudioStart {
                    device: audio.device.clone(),
                    sample_rate: audio.sample_rate,
                    buffer_frames: audio.buffer_frames,
                });
            }
        }
    }

    if window.audio.tab != AudioTab::Synth {
        audio_compact_bar(ui, &mut window.audio, &mut actions);
        ui.add_space(4.0);
    }
    // Only the Synth tab has modulation destinations; clear the frame data on the older tabs
    // so a stale selected source cannot highlight controls there.
    let mod_depths = if window.audio.tab == AudioTab::Synth {
        ModDepths::from_synth(&window.audio.synth)
    } else {
        ModDepths::default()
    };
    publish_mod_depths(ui, &mod_depths);
    match window.audio.tab {
        AudioTab::Synth => synth_tab(ui, &mut window.audio, &mut actions),
        AudioTab::Signal => {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .id_salt("audio-signal-body")
                .show(ui, |ui| {
                    signal_tab(ui, &mut window.audio, &mut actions);
                });
        }
        AudioTab::Analysis => {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .id_salt("audio-analysis-body")
                .show(ui, |ui| {
                    analysis_tab(ui, &mut window.audio, &mut actions);
                });
        }
    }
    if helm_skin {
        theme::apply_theme(ui.ctx(), &base_theme);
    }
    actions
}

/// The optional neutral grey Helm-style palette, applied only while the Audio page draws.
fn helm_neutral_theme(base: &theme::Theme) -> theme::Theme {
    let mut palette = base.palette;
    if base.dark {
        palette.bg = egui::Color32::from_rgb(0x1e, 0x1f, 0x20);
        palette.surface = egui::Color32::from_rgb(0x2b, 0x2c, 0x2d);
        palette.surface_2 = egui::Color32::from_rgb(0x33, 0x34, 0x35);
        palette.surface_3 = egui::Color32::from_rgb(0x3b, 0x3c, 0x3d);
        palette.border = egui::Color32::from_rgb(0x45, 0x46, 0x47);
        palette.border_2 = egui::Color32::from_rgb(0x5c, 0x5d, 0x5e);
        palette.text = egui::Color32::from_rgb(0xe6, 0xe7, 0xe8);
        palette.text_2 = egui::Color32::from_rgb(0xc4, 0xc5, 0xc6);
        palette.text_3 = egui::Color32::from_rgb(0x9c, 0x9d, 0x9e);
        palette.text_4 = egui::Color32::from_rgb(0x84, 0x85, 0x86);
        palette.accent = egui::Color32::from_rgb(0x98, 0x99, 0x9a);
        palette.accent_2 = egui::Color32::from_rgb(0xb6, 0xb7, 0xb8);
        palette.accent_bg = egui::Color32::from_rgb(0x3a, 0x3b, 0x3c);
        palette.accent_border = egui::Color32::from_rgb(0x6a, 0x6b, 0x6c);
        palette.scroll = egui::Color32::from_rgb(0x4a, 0x4b, 0x4c);
        palette.scroll_hover = egui::Color32::from_rgb(0x64, 0x65, 0x66);
    } else {
        palette.bg = egui::Color32::from_rgb(0xee, 0xee, 0xed);
        palette.surface = egui::Color32::from_rgb(0xfa, 0xfa, 0xf9);
        palette.surface_2 = egui::Color32::from_rgb(0xf1, 0xf1, 0xf0);
        palette.surface_3 = egui::Color32::from_rgb(0xe5, 0xe5, 0xe4);
        palette.border = egui::Color32::from_rgb(0xd2, 0xd2, 0xd1);
        palette.border_2 = egui::Color32::from_rgb(0xb2, 0xb2, 0xb1);
        palette.text = egui::Color32::from_rgb(0x1c, 0x1d, 0x1e);
        palette.text_2 = egui::Color32::from_rgb(0x3c, 0x3d, 0x3e);
        palette.text_3 = egui::Color32::from_rgb(0x5a, 0x5b, 0x5c);
        palette.text_4 = egui::Color32::from_rgb(0x6a, 0x6b, 0x6c);
        palette.accent = egui::Color32::from_rgb(0x50, 0x51, 0x52);
        palette.accent_2 = egui::Color32::from_rgb(0x36, 0x37, 0x38);
        palette.accent_bg = egui::Color32::from_rgb(0xdd, 0xdd, 0xdc);
        palette.accent_border = egui::Color32::from_rgb(0x9c, 0x9d, 0x9e);
        palette.scroll = egui::Color32::from_rgb(0xc5, 0xc6, 0xc6);
        palette.scroll_hover = egui::Color32::from_rgb(0xa8, 0xa9, 0xa9);
    }
    theme::Theme { palette, ..*base }
}

/// The Audio surface's compact top bar: the live rate/state chips on the left and the device
/// actions on the right. The instrument is the page, so there is no separate page heading or
/// one-tab strip above it; the rail names the screen.
fn audio_compact_bar(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>) {
    let palette = theme::palette(ui.ctx());
    let sample_rate = audio
        .handle
        .as_ref()
        .map_or(audio.sample_rate, |handle| handle.info().sample_rate);
    let buffer_frames = audio.buffer_frames;
    let open = audio.is_running();
    let sounding = audio.signal_on;
    egui::Frame::new()
        .fill(palette.surface)
        .stroke(egui::Stroke::new(1.0, palette.border))
        .corner_radius(theme::radius_small())
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let width = ui.available_width();
            if width.is_finite() && width >= 820.0 {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if deck_button(ui, "← Synth", 60.0) {
                        audio.set_tab(AudioTab::Synth);
                    }
                    audio_status_chips(ui, sample_rate, buffer_frames, open, sounding);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        engine_action_buttons(ui, audio, actions);
                    });
                });
            } else {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if deck_button(ui, "← Synth", 60.0) {
                        audio.set_tab(AudioTab::Synth);
                    }
                    audio_status_chips(ui, sample_rate, buffer_frames, open, sounding);
                });
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        engine_action_buttons(ui, audio, actions);
                    });
                });
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    use vn_audio::{ModulationSource, ModulationSourceKind, ModulationTarget, ModulationTargetKind};

    use crate::action::Action;
    use crate::audio::{
        AudioTab, AudioUi, HelmIo, HelmIoKind, PatchBank, PatchEntry, SignalStage, SynthRoute, SynthSkin,
        SynthUi, SynthView,
    };

    use crate::theme;

    use crate::window::Window;
    use crate::world::World;
    use vn_ui::audio::ModulationMenuAction;

    #[test]
    fn the_audio_page_draws_without_a_device() {
        let drawn = vn_ui_test::draw(1400.0, 2300.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.tab = AudioTab::Signal;
            let _ = show(&mut window, ui, &world);
        });
        for expected in [
            "Audio engine",
            "Play signal",
            "VOICES & ENVELOPE",
            "VOICE A",
            "VOICE B",
            "SOURCE",
            "Sine",
            "Signal flow",
            "PREPARED GRAPH",
            "OUTPUT LEVEL",
            "closed",
            "DIAGNOSTICS",
            "Open diagnostics",
        ] {
            assert!(
                drawn.contains(expected),
                "missing {expected:?}: {}",
                drawn.transcript()
            );
        }
    }

    #[test]
    fn the_synth_tab_draws_the_helm_shaped_surface() {
        let drawn = vn_ui_test::draw(1400.0, 3900.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.synth.routes_editor_open = true;
            let _ = show(&mut window, ui, &world);
        });
        for expected in [
            "Synth",
            "vn-core bank",
            "BROWSE",
            "VOLUME",
            "BPM",
            "VOICES",
            "ARP",
            "Board",
            "Routes",
            "Voice",
            "OSCILLATOR",
            "SUB",
            "MIXER",
            "FEEDBACK",
            "AMPLITUDE ENVELOPE",
            "FILTER ENVELOPE",
            "MODULATION ENVELOPE",
            "FILTER",
            "OUTPUT",
            "DISTORTION",
            "DELAY",
            "REVERB",
            "FORMANT",
            "STUTTER",
            "KEYBOARD MOD",
            "MONO LFO 1",
            "MONO LFO 2",
            "POLY LFO",
            "KEYBOARD",
            "STEP SEQUENCER",
            "VOICE · DYNAMICS",
            "PORTAMENTO",
            "BEND RANGE",
            "VEL TRACK",
            "Retrigger",
            "MOD WHEEL",
            "1/16",
            "48 kHz · closed",
            "CUTOFF",
            "VELOCITY",
            "ENV DEPTH",
            "Biquad",
            "Sustain",
            "Hold",
            "TRANSPOSE",
            "Harmonize",
            "CROSS MOD",
            "NOISE",
            "AMOUNT",
            "AFTERTOUCH",
            "TIMBRE",
        ] {
            assert!(
                drawn.contains(expected),
                "missing {expected:?}: {}",
                drawn.transcript()
            );
        }
        assert!(
            !drawn.contains("Audio engine"),
            "the Synth tab should not be the Signal tab: {}",
            drawn.transcript()
        );
    }

    #[test]
    fn the_audio_page_presents_the_synth_surface_without_a_tab_strip() {
        let drawn = vn_ui_test::draw(1400.0, 4200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            let _ = show(&mut window, ui, &world);
        });
        assert!(drawn.contains("Synth"));
        for hidden in [
            "01 · instrument",
            "02 · what we have",
            "03 · essentials",
            "Signal & mixer",
        ] {
            assert!(
                !drawn.contains(hidden),
                "{hidden:?} should not be offered by the Audio page: {}",
                drawn.transcript()
            );
        }
    }

    #[test]
    fn the_synth_grid_follows_the_helm_module_bands() {
        let drawn = vn_ui_test::draw(1400.0, 4200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            let _ = show(&mut window, ui, &world);
        });
        let oscillator = drawn.rect_of("OSCILLATOR").expect("oscillator card");
        let filter = drawn
            .text
            .iter()
            .zip(&drawn.text_rects)
            .filter_map(|(text, rect)| (text.as_str() == "FILTER").then_some(*rect))
            .find(|rect| rect.top() >= oscillator.top() - 4.0)
            .expect("filter card");
        let top = [
            oscillator,
            filter,
            drawn.rect_of("DISTORTION").expect("effects card"),
        ];
        for pair in top.windows(2) {
            assert!(
                pair[0].left() < pair[1].left(),
                "the top Helm groups are not left to right: {top:?}"
            );
        }
        for group in &top[1..] {
            assert!(
                (group.top() - top[0].top()).abs() < 8.0,
                "the three Helm groups do not share the top band: {top:?}"
            );
        }
        let sub = drawn.rect_of("SUB").expect("sub card");
        let mixer = drawn.rect_of("MIXER").expect("mixer card");
        assert!(sub.top() > top[0].top(), "Sub sits below Oscillators");
        assert!(
            (sub.top() - mixer.top()).abs() < 8.0,
            "Sub and Mixer share a row: {sub:?} {mixer:?}"
        );
        assert!(sub.left() < mixer.left(), "Sub sits left of Mixer");
        let feedback = drawn.rect_of("FEEDBACK").expect("feedback card");
        assert!(
            feedback.top() > sub.top(),
            "Feedback sits below Sub/Mixer in the left group"
        );
        let keyboard_mod = drawn.rect_of("KEYBOARD MOD").expect("keyboard mod card");
        assert!(
            keyboard_mod.top() > top[1].top(),
            "Keyboard Mod sits under Filter in the middle group"
        );
        assert!(
            !drawn.contains("MODULATION MATRIX"),
            "the matrix is a Routes view, not a board card"
        );

        let envelopes = [
            drawn.rect_of("AMPLITUDE ENVELOPE").expect("amplitude envelope"),
            drawn.rect_of("FILTER ENVELOPE").expect("filter envelope"),
            drawn.rect_of("MODULATION ENVELOPE").expect("modulation envelope"),
        ];
        for pair in envelopes.windows(2) {
            assert!(
                pair[0].left() < pair[1].left(),
                "the envelope band is not left to right: {envelopes:?}"
            );
        }
        for envelope in &envelopes {
            assert!(
                (envelope.top() - envelopes[0].top()).abs() < 8.0,
                "the three envelopes do not share a band: {envelopes:?}"
            );
        }

        let lfos = [
            drawn.rect_of("MONO LFO 1").expect("mono lfo 1 card"),
            drawn.rect_of("MONO LFO 2").expect("mono lfo 2 card"),
            drawn.rect_of("POLY LFO").expect("poly lfo card"),
            drawn.rect_of("STEP SEQUENCER").expect("step card"),
        ];
        for pair in lfos.windows(2) {
            assert!(
                pair[0].left() < pair[1].left(),
                "the Helm LFO/step band is not left to right: {lfos:?}"
            );
        }
        for row in &lfos {
            assert!(
                (row.top() - lfos[0].top()).abs() < 8.0,
                "the LFO cards and step do not share a band: {lfos:?}"
            );
        }

        let voice = drawn.rect_of("VOICE · DYNAMICS").expect("voice card");
        let keyboard = drawn
            .text
            .iter()
            .zip(&drawn.text_rects)
            .find(|(text, _)| text.as_str() == "KEYBOARD")
            .map(|(_, rect)| *rect)
            .expect("keyboard card");
        let portamento = drawn.rect_of("PORTAMENTO").expect("portamento card");
        assert!(voice.left() < keyboard.left() && keyboard.left() < portamento.left());
        for card in [keyboard, portamento] {
            assert!(
                (voice.top() - card.top()).abs() < 8.0,
                "the footer cards share a band: {voice:?} {card:?}"
            );
        }
    }

    #[test]
    fn the_synth_patch_browser_lists_the_bank_when_opened() {
        let drawn = vn_ui_test::draw(1400.0, 2400.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.patch_names = vec!["Glass Horizon".to_owned(), "Init".to_owned()];
            window.audio.patch_name = "Init".to_owned();
            window.audio.patch_browser_open = true;
            let _ = show(&mut window, ui, &world);
        });
        for expected in ["Patch browser", "Glass Horizon", "Init"] {
            assert!(
                drawn.contains(expected),
                "missing patch browser text {expected:?}: {}",
                drawn.transcript()
            );
        }
    }

    #[test]
    fn the_synth_patch_browser_filters_and_offers_delete() {
        let drawn = vn_ui_test::draw(1400.0, 2400.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.patch_names = vec!["Glass Horizon".to_owned(), "Warm Pad".to_owned()];
            window.audio.patch_name = "Other".to_owned();
            window.audio.patch_search = "glass".to_owned();
            window.audio.patch_browser_open = true;
            let _ = show(&mut window, ui, &world);
        });
        assert!(drawn.contains("Glass Horizon"), "the match is listed");
        assert!(
            !drawn.contains("Warm Pad"),
            "the non-matching patch is hidden: {}",
            drawn.transcript()
        );
        assert!(drawn.contains("Delete"), "the match offers delete");
    }

    #[test]
    fn each_effect_is_its_own_card_with_inline_controls_and_power() {
        let drawn = vn_ui_test::draw(1400.0, 5200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            let _ = show(&mut window, ui, &world);
        });
        for title in ["DISTORTION", "DELAY", "REVERB", "FORMANT", "STUTTER"] {
            assert!(
                drawn.contains(title),
                "missing effect card title {title:?}: {}",
                drawn.transcript()
            );
        }
        for label in [
            "Distortion power: off",
            "Delay power: off",
            "Reverb power: off",
            "Formant power: off",
            "Stutter power: off",
        ] {
            assert!(
                drawn
                    .accessible
                    .iter()
                    .any(|(role, text)| *role == egui::Role::Button && text == label),
                "missing effect power toggle {label:?}: {:?}",
                drawn.accessible
            );
        }
        for inline in ["Time:", "Repeat rate:", "Resample:"] {
            assert!(
                drawn
                    .accessible
                    .iter()
                    .any(|(_, label)| label.starts_with(inline)),
                "missing always-visible control {inline:?}: {:?}",
                drawn.accessible
            );
        }
        assert!(drawn.contains("Vowel XY"), "the formant pad is always visible");
    }

    #[test]
    fn the_formant_inspector_shows_the_xy_pad_four_band_tuner_and_response() {
        let drawn = vn_ui_test::draw(1400.0, 5200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            let _ = show(&mut window, ui, &world);
        });
        assert!(drawn.contains("Vowel XY"));
        for band in 1..=4 {
            for control in ["tune", "resonance", "level"] {
                let expected = format!("Band {band} {control}");
                assert!(
                    drawn
                        .accessible
                        .iter()
                        .any(|(role, label)| { *role == egui::Role::Slider && label.starts_with(&expected) }),
                    "missing accessible formant control {expected:?}: {:?}",
                    drawn.accessible
                );
            }
        }
        assert!(
            drawn
                .accessible
                .iter()
                .any(|(role, label)| *role == egui::Role::Slider && label.starts_with("Vowel XY")),
            "the XY pad is an accessible control: {:?}",
            drawn.accessible
        );
    }

    #[test]
    fn the_destination_overlay_shows_every_route_to_the_selected_target() {
        let drawn = vn_ui_test::draw(1400.0, 4200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.synth.selected_mod_target = Some("cutoff".to_owned());
            window.audio.synth_view = SynthView::Routes;
            let _ = show(&mut window, ui, &world);
        });
        assert!(
            drawn.contains("Destination overlay · Cutoff"),
            "the overlay names the destination: {}",
            drawn.transcript()
        );
        assert!(
            drawn.contains("Step seq"),
            "the overlay lists the contributing source: {}",
            drawn.transcript()
        );
    }

    #[test]
    fn the_synth_tab_fits_a_narrow_content_width() {
        let drawn = vn_ui_test::draw(1100.0, 5200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            let _ = show(&mut window, ui, &world);
        });
        for expected in [
            "vn-core bank",
            "OSCILLATOR",
            "FILTER",
            "MONO LFO 1",
            "STEP SEQUENCER",
            "KEYBOARD",
            "KEYBOARD MOD",
            "ARP",
            "48 kHz · closed",
        ] {
            assert!(
                drawn.contains(expected),
                "missing {expected:?} at the narrow width"
            );
        }
        for (text, rect) in drawn.text.iter().zip(&drawn.text_rects) {
            if text.trim().is_empty() || !rect.right().is_finite() {
                continue;
            }
            let nearby: Vec<&str> = drawn
                .text
                .iter()
                .zip(&drawn.text_rects)
                .filter(|(_, other)| (other.center().y - rect.center().y).abs() < 18.0)
                .map(|(label, _)| label.as_str())
                .collect();
            assert!(
                rect.right() <= 1100.5,
                "{text:?} runs past the narrow page: {rect:?}, nearby {nearby:?}"
            );
        }
    }

    #[test]
    fn the_synth_tab_keeps_its_geometry_at_a_tight_width() {
        let drawn = vn_ui_test::draw(900.0, 5800.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            let _ = show(&mut window, ui, &world);
        });
        for expected in [
            "vn-core bank",
            "OSCILLATOR",
            "FILTER",
            "MONO LFO 1",
            "STEP SEQUENCER",
            "KEYBOARD",
            "KEYBOARD MOD",
            "ARP",
            "48 kHz · closed",
        ] {
            assert!(
                drawn.contains(expected),
                "missing {expected:?} at the tight width"
            );
        }
        for (text, rect) in drawn.text.iter().zip(&drawn.text_rects) {
            if text.trim().is_empty() || !rect.right().is_finite() {
                continue;
            }
            assert!(
                rect.right() <= 900.5,
                "{text:?} runs past the tight page: {rect:?}"
            );
        }
    }

    #[test]
    fn selecting_a_source_manages_its_routes_and_highlights_destination_controls() {
        let board = vn_ui_test::draw(1400.0, 4200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.synth.selected_mod_source = Some("Step seq");
            let _ = show(&mut window, ui, &world);
        });
        assert!(
            board.accessible.iter().any(|(role, label)| {
                *role == egui::Role::Slider
                    && label.starts_with("Cutoff")
                    && label.contains("modulated +0.50")
            }),
            "the destination control carries its route depth: {:?}",
            board.accessible
        );
        let routes = vn_ui_test::draw(1400.0, 4200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.synth.selected_mod_source = Some("Step seq");
            window.audio.synth_view = SynthView::Routes;
            let _ = show(&mut window, ui, &world);
        });
        assert!(
            routes.contains("Modulation manager · Step seq"),
            "the matrix card becomes the source's manager: {}",
            routes.transcript()
        );
        assert!(
            routes.contains("Add destination"),
            "the manager offers the valid free destinations: {}",
            routes.transcript()
        );
        assert!(
            routes.contains("Depth"),
            "the manager shows the dedicated depth strip: {}",
            routes.transcript()
        );
    }

    #[test]
    fn the_synth_tab_stacks_at_a_small_width() {
        let drawn = vn_ui_test::draw(700.0, 7600.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            let _ = show(&mut window, ui, &world);
        });
        for expected in [
            "vn-core bank",
            "OSCILLATOR",
            "FILTER",
            "MONO LFO 1",
            "STEP SEQUENCER",
            "KEYBOARD",
            "KEYBOARD MOD",
            "ARP",
            "48 kHz · closed",
        ] {
            assert!(
                drawn.contains(expected),
                "missing {expected:?} at the small width"
            );
        }
        for (text, rect) in drawn.text.iter().zip(&drawn.text_rects) {
            if text.trim().is_empty() || !rect.right().is_finite() {
                continue;
            }
            let nearby: Vec<&str> = drawn
                .text
                .iter()
                .zip(&drawn.text_rects)
                .filter(|(_, other)| (other.center().y - rect.center().y).abs() < 18.0)
                .map(|(label, _)| label.as_str())
                .collect();
            assert!(
                rect.right() <= 700.5,
                "{text:?} runs past the small page: {rect:?}, nearby {nearby:?}"
            );
        }
    }

    #[test]
    fn the_synth_page_holds_its_layout_at_100_125_150_and_200_percent_scale() {
        for scale in [1.0_f32, 1.25, 1.5, 2.0] {
            let drawn = vn_ui_test::draw_scaled(1360.0, 4200.0, scale, |ui| {
                let world = World::default();
                let mut window = Window::new(ui.ctx(), &world);
                let _ = show(&mut window, ui, &world);
            });
            for expected in [
                "vn-core bank",
                "OSCILLATOR",
                "FILTER",
                "MONO LFO 1",
                "KEYBOARD",
                "KEYBOARD MOD",
            ] {
                assert!(
                    drawn.contains(expected),
                    "missing {expected:?} at {:.0}% scale",
                    scale * 100.0
                );
            }
        }
    }

    #[test]
    fn the_synth_page_exposes_its_primary_controls_to_accessibility() {
        let drawn = vn_ui_test::draw(1400.0, 4200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            let _ = show(&mut window, ui, &world);
        });
        for expected in ["Volume", "BPM", "Voices", "Cutoff", "Sustain", "Hold"] {
            assert!(
                drawn.accessible.iter().any(|(_, label)| label.contains(expected)),
                "missing accessible control containing {expected:?}: {:?}",
                drawn.accessible
            );
        }
    }

    #[test]
    fn clicking_a_piano_key_sends_the_note_to_the_synth_allocator() {
        let ctx = egui::Context::default();
        let world = World::default();
        let mut window = Window::new(&ctx, &world);
        let first = vn_ui_test::step_events(&ctx, 1400.0, 4200.0, Vec::new(), |ui| {
            let _ = show(&mut window, ui, &world);
        });
        let key = first
            .text
            .iter()
            .zip(&first.text_rects)
            .filter(|(text, _)| text.as_str() == "C3")
            .map(|(_, rect)| rect.center())
            .next_back()
            .expect("the C3 key label");
        assert!(!window.audio.synth.pressed[48]);
        let _ = vn_ui_test::step_events(
            &ctx,
            1400.0,
            4200.0,
            vec![
                egui::Event::PointerMoved(key),
                egui::Event::PointerButton {
                    pos: key,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            |ui| {
                let _ = show(&mut window, ui, &world);
            },
        );
        assert!(
            window.audio.synth.pressed[48],
            "clicking the C3 key should hold the synth note"
        );
        assert_eq!(
            window.audio.synth.allocator.held_voices(),
            1,
            "the synth allocator should take the clicked key"
        );
        let _ = vn_ui_test::step_events(
            &ctx,
            1400.0,
            4200.0,
            vec![egui::Event::PointerButton {
                pos: key,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            |ui| {
                let _ = show(&mut window, ui, &world);
            },
        );
        assert!(!window.audio.synth.pressed[48]);
        assert_eq!(
            window.audio.synth.allocator.held_voices(),
            0,
            "releasing the key should release the allocator voice"
        );
    }

    #[test]
    fn the_synth_page_renders_in_light_theme() {
        let drawn = vn_ui_test::draw(1400.0, 4200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            theme::apply(ui.ctx(), false);
            let _ = show(&mut window, ui, &world);
        });
        for expected in [
            "OSCILLATOR",
            "SUB",
            "MIXER",
            "FILTER",
            "AMPLITUDE ENVELOPE",
            "MONO LFO 1",
            "STEP SEQUENCER",
            "KEYBOARD",
        ] {
            assert!(
                drawn.contains(expected),
                "missing {expected:?} in the light theme: {}",
                drawn.transcript()
            );
        }
        let theme_action = drawn
            .accessible
            .iter()
            .position(|(_, label)| label == "Switch to dark theme")
            .expect("the light-theme action is exposed");
        assert!(
            drawn.accessible_selected[theme_action],
            "the theme action is selected in the light theme"
        );
    }

    #[test]
    fn the_audio_page_asks_for_one_initial_output_open() {
        let context = egui::Context::default();
        let world = World::default();
        let mut window = Window::new(&context, &world);
        let mut actions = Vec::new();
        for _ in 0..vn_ui_test::SETTLED {
            let _ = vn_ui_test::step(&context, 1400.0, 4200.0, |ui| {
                actions.extend(show(&mut window, ui, &world));
            });
        }
        let starts = actions
            .iter()
            .filter(|action| matches!(action, Action::AudioStart { .. }))
            .count();
        assert_eq!(
            starts, 1,
            "the page should request exactly one initial output open: {actions:?}"
        );
        assert!(window.audio.auto_open_attempted);
    }

    #[test]
    fn the_synth_panels_tuck_their_explanations_into_info_buttons() {
        let drawn = vn_ui_test::draw(1360.0, 4200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            let _ = show(&mut window, ui, &world);
        });
        let info: Vec<&str> = drawn
            .accessible
            .iter()
            .filter(|(_, label)| label.starts_with("Info: "))
            .map(|(_, label)| label.as_str())
            .collect();
        assert!(
            info.len() >= 12,
            "expected an info button per panel, found {}: {info:?}",
            info.len()
        );
        assert!(
            info.iter()
                .any(|label| label.contains("Helm's four shaper shapes")),
            "the effects explanation is exposed: {info:?}"
        );
        assert!(
            !drawn.contains("Cross mod phase-modulates both directions"),
            "the explanation should not occupy the panel body: {}",
            drawn.transcript()
        );
    }

    #[test]
    fn the_analysis_view_renders_its_controls_when_selected_programmatically() {
        let drawn = vn_ui_test::draw(1400.0, 1800.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.tab = AudioTab::Analysis;
            let _ = show(&mut window, ui, &world);
        });
        for expected in [
            "SPECTRUM",
            "channel",
            "window",
            "smoothing",
            "1024 f",
            "off",
            "no output",
            "SESSION IN ONE LINE",
            "LATENCY & CLOCK",
            "HOW THE SPECTRUM ENTERS",
            "WHAT THIS TAB CAN CLAIM",
            "Open the output and play the signal to see the spectrum.",
        ] {
            assert!(
                drawn.contains(expected),
                "missing {expected:?}: {}",
                drawn.transcript()
            );
        }
        assert!(
            drawn
                .accessible
                .iter()
                .any(|(_, label)| label.contains("SpectrumAnalyzer · vn-audio-analysis")),
            "the analyzer metadata is exposed in the accessible label: {:?}",
            drawn.accessible
        );
        assert!(
            !drawn.contains("Play signal"),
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
            window.audio.tab = AudioTab::Signal;
            window.audio.prepared_filter_form = 0.0;
            let _ = show(&mut window, ui, &world);
        });
        for expected in [
            "Filter: form",
            "0 of 9 keep state; this fade starts fresh",
            "Fade · 20 ms",
            "Apply graph",
            "Discard",
            "ready",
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
            window.audio.tab = AudioTab::Signal;
            let _ = show(&mut window, ui, &world);
        });
        let rect = drawn
            .rect_of("Peak held")
            .or_else(|| drawn.rect_of("No output open"))
            .expect("the meter note is painted");
        assert!(
            rect.right() <= 1100.0,
            "the meter note runs past the page: {rect:?}"
        );
        let rect = drawn.rect_of("Refresh").expect("the refresh button is painted");
        assert!(
            rect.right() <= 1100.0,
            "the action row runs past the page: {rect:?}"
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
            "not used in this session",
            "no FFT in Engine::process",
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
        for expected in ["48000 Hz", "stereo", "64 frames", "sounding"] {
            assert!(
                drawn.contains(expected),
                "missing {expected:?}: {}",
                drawn.transcript()
            );
        }
        let drawn = vn_ui_test::draw(700.0, 120.0, |ui| {
            header_chips(ui, 44_100, None, false, false);
        });
        for expected in ["44100 Hz", "system block", "output closed"] {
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

    #[test]
    fn the_route_editor_offers_the_engine_catalogue_and_a_free_candidate() {
        let sources = route_source_options_for_target(None);
        assert_eq!(sources.len(), ModulationSource::ALL.len());
        assert!(
            sources
                .iter()
                .any(|(key, label)| key == "pitch_bend" && label == "Pitch bend")
        );
        assert!(sources.iter().any(|(key, _)| key == "pitch_wheel"));
        assert!(
            sources
                .iter()
                .any(|(key, label)| key == "amp_envelope" && label == "Amp env")
        );
        let targets = route_target_options(None);
        assert_eq!(targets.len(), ModulationTarget::ALL.len());
        assert!(
            targets
                .iter()
                .any(|(key, label)| key == "amp_gain" && label == "Amp gain")
        );
        assert!(
            targets
                .iter()
                .any(|(key, label)| key == "filter_attack" && label == "Filter attack")
        );
        assert!(
            targets
                .iter()
                .any(|(key, label)| key == "osc_1_transpose" && label == "Osc 1 transpose")
        );
        assert!(
            targets
                .iter()
                .any(|(key, label)| key == "resonance" && label == "Resonance")
        );
        assert!(
            targets
                .iter()
                .any(|(key, label)| key == "poly_lfo_frequency" && label == "Poly LFO rate")
        );
        assert!(
            targets
                .iter()
                .any(|(key, label)| key == "mono_lfo_1_frequency" && label == "LFO 1 rate")
        );
        assert!(
            targets
                .iter()
                .any(|(key, label)| key == "master_gain" && label == "Master gain")
        );
        assert!(
            targets
                .iter()
                .any(|(key, label)| key == "distortion_drive" && label == "Distortion drive")
        );
        assert_eq!(
            route_depth_scale(&SynthRoute::new(
                ModulationSource::Velocity,
                ModulationTarget::Osc1Transpose,
                0.0
            ))
            .as_deref(),
            Some("±48 semitones")
        );
        assert_eq!(
            route_depth_scale(&SynthRoute::new(
                ModulationSource::Velocity,
                ModulationTarget::FilterBlend,
                0.0
            ))
            .as_deref(),
            Some("±1 blend")
        );
        assert_eq!(
            route_depth_scale(&SynthRoute::new(
                ModulationSource::Velocity,
                ModulationTarget::PolyLfoAmplitude,
                0.0
            ))
            .as_deref(),
            Some("±100 %")
        );
        let poly_targets = route_target_options(Some(ModulationSource::Velocity));
        assert_eq!(poly_targets.len(), ModulationTarget::voice_target_count());
        assert!(poly_targets.iter().all(|(key, _)| {
            ModulationTarget::from_key(key).is_some_and(|target| target.kind() == ModulationTargetKind::Voice)
        }));
        assert!(!poly_targets.iter().any(|(key, _)| key == "master_gain"));
        assert!(
            route_depth_scale(&SynthRoute::new(
                ModulationSource::ModWheel,
                ModulationTarget::MasterGain,
                0.0
            ))
            .as_deref()
            .is_some_and(|scale| scale.contains("24 dB"))
        );
        let shared_sources = route_source_options_for_target(Some(ModulationTarget::MasterGain));
        assert_eq!(shared_sources.len(), 5);
        assert!(shared_sources.iter().all(|(key, _)| {
            ModulationSource::from_key(key).is_some_and(|source| source.kind() == ModulationSourceKind::Mono)
        }));
        assert!(
            route_depth_scale(&SynthRoute::new(
                ModulationSource::ModWheel,
                ModulationTarget::ReverbFeedback,
                0.0
            ))
            .as_deref()
            .is_some_and(|scale| scale.contains("0.19"))
        );

        let routes = SynthUi::default().routes;
        let candidate = new_route_candidate(&routes).expect("a free source/target pair");
        assert!(
            !routes
                .iter()
                .any(|route| route.source == candidate.source && route.target == candidate.target)
        );
        assert_eq!(candidate.depth, 0.0);
        assert!(candidate.source_enum().is_some());
        assert!(candidate.target_enum().is_some());
    }

    #[test]
    fn the_waveform_selectors_are_accessible_click_cyclers() {
        let drawn = vn_ui_test::draw(1400.0, 3900.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            let _ = show(&mut window, ui, &world);
        });
        let waveforms = drawn
            .accessible
            .iter()
            .filter(|(role, label)| {
                *role == egui::Role::ComboBox && label.to_lowercase().contains("waveform:")
            })
            .count();
        assert!(
            waveforms >= 3,
            "the oscillator, sub and LFO waveform selectors are click cyclers: {:?}",
            drawn.accessible
        );
    }

    #[test]
    fn the_filter_power_button_bypasses_and_restores_the_response() {
        let context = egui::Context::default();
        let world = World::default();
        let mut window = Window::new(&context, &world);
        let original = window.audio.filter_type;
        assert!(original > 0.0, "the default filter is on");
        assert!(window.audio.toggle_filter_power());
        assert_eq!(
            window.audio.filter_type, 0.0,
            "the engine's off response bypasses it"
        );
        let drawn = vn_ui_test::step(&context, 1400.0, 3900.0, |ui| {
            let _ = show(&mut window, ui, &world);
        });
        assert!(
            drawn
                .accessible
                .iter()
                .any(|(role, label)| *role == egui::Role::Button && label == "Filter power: off"),
            "the header power button exposes its off state: {:?}",
            drawn.accessible
        );
        assert!(window.audio.toggle_filter_power());
        assert_eq!(
            window.audio.filter_type, original,
            "power restores the last response"
        );
    }

    #[test]
    fn per_control_modulation_actions_connect_adjust_and_disconnect_routes() {
        let context = egui::Context::default();
        let world = World::default();
        let mut window = Window::new(&context, &world);
        let target = ModulationTarget::Cutoff;
        let source_label = "LFO 1".to_owned();
        let changed = apply_modulation_actions(
            &mut window.audio,
            vec![
                ModulationMenuAction::Connect {
                    target,
                    source: source_label.clone(),
                },
                ModulationMenuAction::Adjust {
                    target,
                    source: source_label.clone(),
                    delta: 0.25,
                },
            ],
        );
        assert!(changed);
        let route = window
            .audio
            .synth
            .routes
            .iter()
            .find(|route| {
                route.source_enum() == Some(ModulationSource::MonoLfo1) && route.target_enum() == Some(target)
            })
            .expect("the per-control connection created a route");
        assert!(
            (route.depth - (MOD_CONNECT_DEPTH + 0.25)).abs() < 1e-9,
            "the drag adjustment moved the new route: {}",
            route.depth
        );
        let changed = apply_modulation_actions(
            &mut window.audio,
            vec![ModulationMenuAction::Disconnect {
                target,
                source: source_label.clone(),
            }],
        );
        assert!(changed);
        assert!(
            !window.audio.synth.routes.iter().any(|route| {
                route.source_enum() == Some(ModulationSource::MonoLfo1) && route.target_enum() == Some(target)
            }),
            "the disconnect removed the selected source's route"
        );
    }

    #[test]
    fn the_synth_info_panel_shows_the_helm_settings() {
        let drawn = vn_ui_test::draw(1400.0, 3900.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.info_open = true;
            let _ = show(&mut window, ui, &world);
        });
        for expected in [
            "Animate Graphics",
            "Synth focus mode",
            "Helm neutral skin",
            "WINDOW SIZE",
            "AUDIO OUTPUT",
            "ACTIVE MIDI INPUTS",
            "Check for Updates",
            "vn-core",
        ] {
            assert!(
                drawn.contains(expected),
                "missing Info-panel text {expected:?}: {}",
                drawn.transcript()
            );
        }
    }

    #[test]
    fn the_patch_browser_shows_banks_folders_and_patch_info() {
        let factory = vn_ui_test::draw(1400.0, 2400.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.patch_entries = vec![
                PatchEntry {
                    name: "Glass Horizon".to_owned(),
                    factory: true,
                    user: false,
                    folder: String::new(),
                },
                PatchEntry {
                    name: "Init".to_owned(),
                    factory: false,
                    user: true,
                    folder: String::new(),
                },
            ];
            window.audio.patch_name = "Glass Horizon".to_owned();
            window.audio.patch_browser_open = true;
            let _ = show(&mut window, ui, &world);
        });
        for expected in [
            "BANKS",
            "FOLDERS",
            "PATCHES",
            "PATCH INFO",
            "Factory (1)",
            "User (1)",
            "Pads (1)",
            "Glass Horizon",
            "Folder: Pads",
            "Author",
            "License",
            "not stored",
            "HELM EXCHANGE",
            "Import .helm",
            "Export .helm",
            "Import .helmbank",
            "Export .helmbank",
        ] {
            assert!(
                factory.contains(expected),
                "missing patch-browser text {expected:?}: {}",
                factory.transcript()
            );
        }
        let user = vn_ui_test::draw(1400.0, 2400.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.patch_entries = vec![
                PatchEntry {
                    name: "Glass Horizon".to_owned(),
                    factory: true,
                    user: false,
                    folder: String::new(),
                },
                PatchEntry {
                    name: "Init".to_owned(),
                    factory: false,
                    user: true,
                    folder: String::new(),
                },
            ];
            window.audio.patch_bank = PatchBank::User;
            window.audio.patch_name = "Init".to_owned();
            window.audio.patch_browser_open = true;
            let _ = show(&mut window, ui, &world);
        });
        for expected in ["Saved (1)", "Init", "Folder: Saved", "User bank"] {
            assert!(
                user.contains(expected),
                "missing user-bank text {expected:?}: {}",
                user.transcript()
            );
        }
    }

    #[test]
    fn every_module_header_has_an_on_mark_and_bypassable_ones_toggle() {
        let drawn = vn_ui_test::draw(1400.0, 5600.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            let _ = show(&mut window, ui, &world);
        });
        for label in [
            "Oscillators power: always on",
            "Sub power: always on",
            "Mixer power: always on",
            "Feedback power: always on",
            "Filter power: on",
            "Amplitude envelope power: always on",
            "Filter envelope power: always on",
            "Modulation envelope power: always on",
            "Mono LFO 1 power: always on",
            "Mono LFO 2 power: always on",
            "Poly LFO power: always on",
            "Step sequencer power: always on",
            "Keyboard mod power: always on",
            "Voice · dynamics power: always on",
            "Keyboard power: always on",
            "Portamento power: always on",
            "Distortion power: off",
            "Delay power: off",
            "Reverb power: off",
            "Formant power: off",
            "Stutter power: off",
        ] {
            assert!(
                drawn
                    .accessible
                    .iter()
                    .any(|(role, text)| { *role == egui::Role::Button && text == label }),
                "missing module power mark {label:?}: {:?}",
                drawn.accessible
            );
        }
    }

    #[test]
    fn the_secondary_views_hold_the_matrix_and_voice_panels() {
        let routes = vn_ui_test::draw(1400.0, 4200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.synth_view = SynthView::Routes;
            let _ = show(&mut window, ui, &world);
        });
        assert!(routes.contains("MODULATION MATRIX"), "{}", routes.transcript());
        assert!(
            routes.contains("ALL MODULATION SOURCES"),
            "{}",
            routes.transcript()
        );
        assert!(
            !routes.contains("OSCILLATORS"),
            "the board modules are not in the Routes view: {}",
            routes.transcript()
        );
        let voice = vn_ui_test::draw(1400.0, 4200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.synth_view = SynthView::Voice;
            let _ = show(&mut window, ui, &world);
        });
        assert!(voice.contains("VOICE · ANALYSIS"), "{}", voice.transcript());
        assert!(
            voice.contains("Voice waveform (every 8th sample)"),
            "{}",
            voice.transcript()
        );
    }

    #[test]
    fn keyboard_mod_keeps_six_sources_and_the_rest_in_a_drawer() {
        let board = vn_ui_test::draw(1400.0, 5200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            let _ = show(&mut window, ui, &world);
        });
        for label in [
            "AFTER TOUCH",
            "MOD WHEEL",
            "Note",
            "PITCH WHEEL",
            "Velocity",
            "Random",
        ] {
            assert!(
                board
                    .accessible
                    .iter()
                    .any(|(role, text)| *role == egui::Role::Button && text.trim() == label),
                "missing Keyboard Mod source {label:?}: {:?}",
                board.accessible
            );
        }
        assert!(
            !board.accessible.iter().any(|(_, text)| text.trim() == "STEP SEQ"),
            "the remaining sources stay behind the More sources drawer"
        );
        let drawer = vn_ui_test::draw(1400.0, 5200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.synth.more_sources_open = true;
            let _ = show(&mut window, ui, &world);
        });
        for label in [
            "Gate",
            "LFO 1",
            "LFO 2",
            "POLY LFO",
            "FILTER ENV",
            "MOD ENV",
            "AMP ENV",
            "STEP SEQ",
            "Timbre",
        ] {
            assert!(
                drawer
                    .accessible
                    .iter()
                    .any(|(role, text)| *role == egui::Role::Button && text.trim() == label),
                "missing drawer source {label:?}: {:?}",
                drawer.accessible
            );
        }
    }

    #[test]
    fn the_instrument_bar_keeps_patch_and_output_on_one_band() {
        let drawn = vn_ui_test::draw(1400.0, 5200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            let _ = show(&mut window, ui, &world);
        });
        let patch = drawn.rect_of("Init").expect("patch name");
        let output = drawn.rect_of("OUTPUT").expect("output label");
        assert!(patch.left() < output.left(), "the patch is left of the output");
        assert!(
            (patch.top() - output.top()).abs() < 8.0,
            "the output block shares the patch block's top: {patch:?} {output:?}"
        );
        assert!(drawn.contains("48 kHz · closed"));
    }

    #[test]
    fn the_instrument_bar_holds_one_band_at_the_shell_narrow_content_width() {
        // The 1440 px window with the rail visible leaves about 1,100 px of content; the
        // command bar must stay on one band there instead of folding under the brand.
        let drawn = vn_ui_test::draw(1100.0, 5200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            let _ = show(&mut window, ui, &world);
        });
        let patch = drawn.rect_of("Init").expect("patch name");
        let output = drawn.rect_of("OUTPUT").expect("output label");
        let brand = drawn.rect_of("Audio · Synth").expect("brand kicker");
        assert!(
            brand.left() < patch.left() && patch.left() < output.left(),
            "the brand, patch and monitor share the command band: {brand:?} {patch:?} {output:?}"
        );
        assert!(
            (patch.top() - output.top()).abs() < 8.0,
            "the monitor stays beside the patch on one band: {patch:?} {output:?}"
        );
        for expected in [
            "Audio · Synth",
            "Up",
            "Tempo",
            "1/16",
            "Gate 50%",
            "Oct 1",
            "Retrigger",
            "OFFLINE",
            "48 kHz · closed",
        ] {
            assert!(
                drawn.contains(expected),
                "missing {expected:?} in the narrow command bar: {}",
                drawn.transcript()
            );
        }
        for expected in ["Gate: 50%", "Oct: 1"] {
            assert!(
                drawn
                    .accessible
                    .iter()
                    .any(|(role, label)| { *role == egui::Role::Slider && label == expected }),
                "the ARP readout is an accessible slider {expected:?}: {:?}",
                drawn.accessible
            );
        }
    }

    #[test]
    fn the_optional_helm_skin_is_scoped_to_the_audio_page() {
        let context = egui::Context::default();
        let world = World::default();
        let mut window = Window::new(&context, &world);
        let base = theme::theme(&context);
        window.audio.synth_skin = SynthSkin::Helm;
        let drawn = vn_ui_test::step(&context, 1400.0, 4200.0, |ui| {
            let _ = show(&mut window, ui, &world);
        });
        assert!(drawn.contains("OSCILLATOR"), "{}", drawn.transcript());
        assert_eq!(
            theme::theme(&context).palette,
            base.palette,
            "the Helm skin must be restored before the shell draws its own chrome"
        );
    }

    #[test]
    #[ignore = "manual draw-loop measurement; run with --ignored --nocapture"]
    fn measure_the_synth_draw_loop() {
        use std::time::Instant;
        let context = egui::Context::default();
        let world = World::default();
        let mut window = Window::new(&context, &world);
        for (width, height) in [(1360.0_f32, 4_600.0_f32), (700.0, 7_600.0)] {
            for _ in 0..5 {
                let _ = vn_ui_test::step(&context, width, height, |ui| {
                    let _ = show(&mut window, ui, &world);
                });
            }
            let frames = 50_u32;
            let start = Instant::now();
            for _ in 0..frames {
                let _ = vn_ui_test::step(&context, width, height, |ui| {
                    let _ = show(&mut window, ui, &world);
                });
            }
            let milliseconds = start.elapsed().as_secs_f64() * 1_000.0 / f64::from(frames);
            println!("synth draw loop at {width:.0} x {height:.0}: {milliseconds:.3} ms/frame");
        }
    }

    #[test]
    fn the_signal_rail_and_modulation_monitor_follow_the_selected_source() {
        let drawn = vn_ui_test::draw(1400.0, 4200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.synth.selected_mod_source = Some("Step seq");
            window.audio.synth.focus_stage = SignalStage::Osc;
            let _ = show(&mut window, ui, &world);
        });
        for expected in [
            "SIGNAL", "OSC", "MIX", "FILTER", "AMP", "FX", "OUT", "STEP SEQ", "Cutoff", "+0.50",
        ] {
            assert!(
                drawn.contains(expected),
                "missing {expected:?} on the Signal Deck rail or modulation monitor: {}",
                drawn.transcript()
            );
        }
        assert!(
            drawn
                .accessible
                .iter()
                .any(|(role, label)| *role == egui::Role::Button && label.starts_with("OSC:")),
            "the OSC rail node should expose its stage and value to accessibility: {:?}",
            drawn.accessible
        );
        assert!(
            drawn
                .accessible
                .iter()
                .any(|(_, label)| label.contains("Modulation source: Step seq")),
            "the rail's modulation source should be named for accessibility: {:?}",
            drawn.accessible
        );
    }

    #[test]
    fn the_keyboard_octave_shift_moves_the_four_octave_range() {
        let drawn = vn_ui_test::draw(1400.0, 4200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.synth.keyboard_lowest = 60;
            let _ = show(&mut window, ui, &world);
        });
        for expected in [
            "C4–B7",
            "Shift keyboard down an octave",
            "Shift keyboard up an octave",
        ] {
            assert!(
                drawn.contains(expected) || drawn.accessible.iter().any(|(_, label)| label == expected),
                "missing {expected:?} for the shifted keyboard: {}",
                drawn.transcript()
            );
        }
    }

    #[test]
    fn patch_navigation_wraps_and_handles_an_unsaved_name() {
        let entries = vec![
            PatchEntry {
                name: "Glass Horizon".to_owned(),
                factory: true,
                user: false,
                folder: String::new(),
            },
            PatchEntry {
                name: "Neon Reed".to_owned(),
                factory: true,
                user: false,
                folder: String::new(),
            },
            PatchEntry {
                name: "Saved Lead".to_owned(),
                factory: false,
                user: true,
                folder: String::new(),
            },
        ];
        assert_eq!(
            patch_neighbor_name(&entries, "Glass Horizon", false).as_deref(),
            Some("Saved Lead")
        );
        assert_eq!(
            patch_neighbor_name(&entries, "Glass Horizon", true).as_deref(),
            Some("Neon Reed")
        );
        assert_eq!(
            patch_neighbor_name(&entries, "Neon Reed", true).as_deref(),
            Some("Saved Lead")
        );
        assert_eq!(
            patch_neighbor_name(&entries, "Saved Lead", true).as_deref(),
            Some("Glass Horizon")
        );
        assert_eq!(
            patch_neighbor_name(&entries, "unsaved", true).as_deref(),
            Some("Glass Horizon")
        );
        assert_eq!(
            patch_neighbor_name(&entries, "unsaved", false).as_deref(),
            Some("Saved Lead")
        );
        assert_eq!(patch_neighbor_name(&[], "Init", true), None);
    }

    #[test]
    fn the_init_shortcut_resets_the_patch_controls_and_name() {
        let mut audio = AudioUi {
            patch_name: "Changed".to_owned(),
            filter_cutoff_hz: 12_345.0,
            ..AudioUi::default()
        };
        audio.load_init_patch().expect("the Init patch applies");
        assert_eq!(audio.patch_name, "Init");
        assert_ne!(audio.filter_cutoff_hz, 12_345.0);
        assert_eq!(
            audio.filter_cutoff_hz,
            crate::audio::SynthPatch::default().filter_cutoff_hz
        );
    }

    #[test]
    fn the_patch_bar_offers_previous_next_and_browse_owns_init_and_export() {
        let bar = vn_ui_test::draw(1400.0, 4200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.set_patch_entries(vec![PatchEntry {
                name: "Glass Horizon".to_owned(),
                factory: true,
                user: false,
                folder: String::new(),
            }]);
            window.audio.patch_name = "Glass Horizon".to_owned();
            let _ = show(&mut window, ui, &world);
        });
        for expected in ["Previous patch", "Next patch"] {
            assert!(
                bar.accessible.iter().any(|(_, label)| label == expected),
                "missing {expected:?} in the patch bar: {:?}",
                bar.accessible
            );
        }
        assert!(
            !bar.accessible.iter().any(|(_, label)| label == "Export"),
            "Export moved into the browser with the other Helm patch actions: {:?}",
            bar.accessible
        );
        let browser = vn_ui_test::draw(1400.0, 4200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.set_patch_entries(vec![PatchEntry {
                name: "Glass Horizon".to_owned(),
                factory: true,
                user: false,
                folder: String::new(),
            }]);
            window.audio.patch_name = "Glass Horizon".to_owned();
            window.audio.patch_browser_open = true;
            let _ = show(&mut window, ui, &world);
        });
        for expected in ["Init patch", "Export .helm"] {
            assert!(
                browser.accessible.iter().any(|(_, label)| label == expected),
                "missing {expected:?} in the patch browser: {:?}",
                browser.accessible
            );
        }
    }

    #[test]
    fn the_synth_page_keeps_the_shell_navigation_by_default() {
        let world = World::default();
        let window = Window::new(&egui::Context::default(), &world);
        assert!(
            !window.audio.synth_focus_mode,
            "focus mode must be opt-in so the shell rail keeps the other pages reachable"
        );
    }

    #[test]
    fn the_midi_row_shows_several_selected_inputs_and_a_missing_one() {
        let drawn = vn_ui_test::draw(1400.0, 4200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.info_open = true;
            window.audio.midi_devices = vec!["Keys".to_owned(), "Pads".to_owned()];
            window.audio.midi_selected = vec!["Keys".to_owned(), "Pads".to_owned(), "Unplugged".to_owned()];
            window.audio.midi_connected = vec!["Keys".to_owned()];
            let _ = show(&mut window, ui, &world);
        });
        for expected in [
            "MIDI inputs",
            "Keys",
            "Pads",
            "Connected: Keys.",
            "Waiting for: Unplugged.",
            "Apply",
            "Disconnect",
        ] {
            assert!(
                drawn.contains(expected) || drawn.accessible.iter().any(|(_, label)| label == expected),
                "missing {expected:?} in the multi-input MIDI row: {}",
                drawn.transcript()
            );
        }
    }

    #[test]
    fn a_missing_midi_device_keeps_its_selection_for_hot_plug() {
        let mut audio = AudioUi {
            midi_selected: vec!["Keys".to_owned()],
            ..AudioUi::default()
        };
        audio.set_midi_devices(Vec::new());
        assert_eq!(audio.midi_selected, vec!["Keys".to_owned()]);
        audio.set_midi_status(vec!["Keys".to_owned()], None);
        assert_eq!(audio.midi_connected, vec!["Keys".to_owned()]);
        assert!(
            audio
                .midi_notice
                .as_deref()
                .is_some_and(|notice| notice.contains("Keys")),
            "the connection notice should name the open input"
        );
    }

    #[test]
    fn a_learn_midi_menu_action_arms_the_control_for_the_next_controller() {
        let mut audio = AudioUi::default();
        let changed = apply_modulation_actions(
            &mut audio,
            vec![ModulationMenuAction::LearnMidi {
                target: ModulationTarget::Cutoff,
            }],
        );
        assert!(!changed, "arming learn does not change the route list");
        assert_eq!(audio.midi_learn_target, Some(ModulationTarget::Cutoff));
        assert!(
            audio
                .midi_notice
                .as_deref()
                .is_some_and(|notice| notice.contains("Cutoff")),
            "the notice should name the armed control"
        );
    }

    #[test]
    fn the_unified_bar_exposes_info_focus_and_theme_controls() {
        let drawn = vn_ui_test::draw(1400.0, 4200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.synth_focus_mode = true;
            let _ = show(&mut window, ui, &world);
        });
        for expected in ["Info", "Switch to dark theme"] {
            assert!(
                drawn.accessible.iter().any(|(_, label)| label == expected),
                "missing {expected:?} in the instrument bar actions: {:?}",
                drawn.accessible
            );
        }
    }

    #[test]
    fn the_helm_exchange_opens_a_file_modal_and_closes_the_browser() {
        let mut audio = AudioUi {
            patch_name: "Glass/Horizon".to_owned(),
            helm_io_dir: "downloads".to_owned(),
            patch_browser_open: true,
            ..AudioUi::default()
        };
        open_helm_io(&mut audio, HelmIoKind::ExportPatch);
        assert!(!audio.patch_browser_open);
        let expected = std::path::Path::new("downloads")
            .join("Glass_Horizon.helm")
            .display()
            .to_string();
        assert_eq!(
            audio.helm_io,
            Some(HelmIo {
                kind: HelmIoKind::ExportPatch,
                path: expected,
            })
        );
        open_helm_io(&mut audio, HelmIoKind::ExportBank);
        assert_eq!(
            audio.helm_io.as_ref().map(|io| io.kind),
            Some(HelmIoKind::ExportBank)
        );
        assert!(
            audio
                .helm_io
                .as_ref()
                .is_some_and(|io| io.path.ends_with("user.helmbank"))
        );
    }

    #[test]
    fn the_helm_file_modal_shows_the_path_field_and_the_import_actions() {
        let drawn = vn_ui_test::draw(1400.0, 1600.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.helm_io = Some(HelmIo {
                kind: HelmIoKind::ImportPatch,
                path: "sample.helm".to_owned(),
            });
            let _ = show(&mut window, ui, &world);
        });
        for expected in [
            "Import Helm patch",
            "Load a .helm document into the Synth controls.",
            "Relative paths resolve under your home folder.",
            "Import",
            "Cancel",
        ] {
            assert!(
                drawn.contains(expected),
                "missing {expected:?} in the Helm file modal: {}",
                drawn.transcript()
            );
        }
    }

    #[test]
    fn the_info_panel_opens_the_signal_bench_and_offers_wav_exports() {
        let drawn = vn_ui_test::draw(1400.0, 4200.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.info_open = true;
            let _ = show(&mut window, ui, &world);
        });
        for expected in [
            "SIGNAL TEST & WAV",
            "Signal test bench",
            "Analysis",
            "Save 440 Hz test tone",
            "Save current patch",
        ] {
            assert!(
                drawn.contains(expected)
                    || drawn.accessible.iter().any(|(_, label)| label.contains(expected)),
                "missing {expected:?} in the Info panel: {}",
                drawn.transcript()
            );
        }
    }

    #[test]
    fn the_test_bench_has_a_way_back_to_the_synth_surface() {
        let drawn = vn_ui_test::draw(1400.0, 1600.0, |ui| {
            let world = World::default();
            let mut window = Window::new(ui.ctx(), &world);
            window.audio.set_tab(AudioTab::Signal);
            let _ = show(&mut window, ui, &world);
        });
        assert!(
            drawn
                .accessible
                .iter()
                .any(|(role, label)| { *role == egui::Role::Button && label.contains("Synth") }),
            "the test bench has no route back to Synth: {:?}",
            drawn.accessible
        );
    }
}
