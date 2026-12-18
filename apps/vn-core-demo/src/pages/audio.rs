//! The Audio page: one live engine, one device, one honest meter.

use egui::{RichText, Ui};

use vn_audio::{
    ATTACK, ArpPattern, CURVE, CUTOFF, ChannelStrip, DECAY, DELAY, DELAY_ENABLED, DELAY_FEEDBACK, DELAY_MIX,
    DELAY_PARAMETERS, DELAY_TIME_MS, DISTORTION_DRIVE, DISTORTION_ENABLED, DISTORTION_MIX,
    DISTORTION_PARAMETERS, DISTORTION_TYPE, DcBlocker, ENABLED, Envelope, FILTER_BLEND, FILTER_DRIVE,
    FILTER_ENV_DEPTH, FILTER_FORM, FILTER_KEYTRACK, FILTER_SHELF_GAIN, FILTER_TYPE, FORMANT_ENABLED,
    FORMANT_PARAMETERS, FREQUENCY, Filter, FormantTuning, GAIN_DB, HOLD, LFO_DEPTH, LFO_PARAMETERS,
    LFO_PHASE, LFO_RATE, LFO_WAVEFORM, LfoWaveform, MASTER_GAIN_DB, MODULATION_PARAMETERS,
    MODULATION_SOURCE_AFTERTOUCH, MODULATION_SOURCE_AMPLITUDE_ENVELOPE, MODULATION_SOURCE_FILTER_ENVELOPE,
    MODULATION_SOURCE_GATE, MODULATION_SOURCE_KEY, MODULATION_SOURCE_LFO_1, MODULATION_SOURCE_LFO_2,
    MODULATION_SOURCE_MOD_WHEEL, MODULATION_SOURCE_MODULATION_ENVELOPE, MODULATION_SOURCE_PITCH_WHEEL,
    MODULATION_SOURCE_POLY_LFO, MODULATION_SOURCE_RANDOM, MODULATION_SOURCE_STEP_SEQUENCER,
    MODULATION_SOURCE_TIMBRE, MODULATION_SOURCE_VELOCITY, Mixer, ModulationReadback, ModulationRoute,
    ModulationSource, ModulationSourceKind, ModulationTarget, ModulationTargetKind,
    NUM_STEPS as STEP_NUM_STEPS, NodeKey, OSC_B_DETUNE, OSC_B_LEVEL, OSC_B_RATIO, OSC_B_SPREAD,
    OSC_B_TRANSPOSE, OSC_B_TUNE, OSC_B_UNISON, OSC_B_WAVEFORM, OSC_DETUNE, OSC_FEEDBACK,
    OSC_FEEDBACK_TRANSPOSE, OSC_FEEDBACK_TUNE, OSC_FM_AMOUNT, OSC_LEVEL, OSC_NOISE_LEVEL, OSC_PARAMETERS,
    OSC_PORTAMENTO_MS, OSC_PULSE_WIDTH, OSC_SATURATION, OSC_SPREAD, OSC_SUB_LEVEL, OSC_SUB_OCTAVE,
    OSC_SUB_SHUFFLE, OSC_SUB_WAVEFORM, OSC_TRANSPOSE, OSC_TUNE, OSC_UNISON, OSC_WAVEFORM, OscWaveform, PAN,
    PATTERN_BPM, ParameterDescriptor, ParameterId, ParameterKind, PortamentoType, Q, RELEASE, REVERB_DAMPING,
    REVERB_ENABLED, REVERB_FEEDBACK, REVERB_MIX, REVERB_PARAMETERS, RouteFeatures, STEP_SEQUENCER_PARAMETERS,
    STEP_SMOOTHING_MS, STUTTER_ENABLED, STUTTER_PARAMETERS, STUTTER_RATE, STUTTER_RESAMPLE_RATE,
    STUTTER_SOFTNESS, SUSTAIN, SYNC_DIVISION_LABELS, Signal, StepPositionReadback, Tail, TempoSync,
    VoiceMode, VoicePhase, WAVEFORM, Waveform, synced_hz, validate_voice_routes,
};

use crate::action::{Action, Screen};
use crate::audio::{
    AudioTab, AudioUi, BUFFER_FRAMES, ChannelUi, EnvelopeControls, FADE_MS, GraphTransition, HelmIo,
    HelmIoKind, LfoControls, MAX_BLOCK_FRAMES, MeterReading, PatchBank, PatchEntry, SAMPLE_RATES,
    SPECTRUM_SMOOTHING, SPECTRUM_WINDOWS, SYNTH_ROUTE_LIMIT, SYNTH_SHARED_LFOS, SYNTH_VOICES, SignalStage,
    SpectrumChannel, SynthRoute, SynthSkin, SynthUi, SynthView,
};
use crate::domain::settings::Theme;
use crate::icons::{self, Icon};
use crate::theme;
use crate::widgets::{self, ButtonKind, Tone};
use crate::window::Window;
use crate::world::World;
use vn_ui::audio::{
    EnvelopeEditor, FilterResponseView, FormantResponseView, FormantTuner, KeyboardEvent, KeyboardView, Knob,
    KnobTone, LevelBar, LfoView, ModMatrixRow, ModMatrixView, ModSourceButton, ModulationMenu,
    ModulationMenuAction, ModulationOverlay, ModulationOverlayRow, ModulationSlider, ParameterCycler,
    ParameterSelector, ParameterSlider, ParameterSwitch, ScopeView, StepSequencerEditor, TextSlider,
    WaveView, XyPad, parameter_value_text,
};
use vn_ui::chart::{ChartStyle, SpectrumChart};

/// The bottom of the meter's scale; anything quieter reads as silence.
const METER_FLOOR_DB: f64 = -60.0;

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
        audio_status_chips(ui, sample_rate, buffer_frames, open, sounding);
    });
}

fn audio_status_chips(ui: &mut Ui, sample_rate: u32, buffer_frames: Option<u32>, open: bool, sounding: bool) {
    chip(ui, &format!("{sample_rate} Hz"), Tone::Na);
    chip(ui, "stereo", Tone::Na);
    chip(
        ui,
        &buffer_frames.map_or_else(|| "system block".to_owned(), |frames| format!("{frames} frames")),
        Tone::Na,
    );
    let (label, tone) = if !open {
        ("output closed", Tone::Slate)
    } else if sounding {
        ("sounding", Tone::Ok)
    } else {
        ("silent", Tone::Slate)
    };
    chip(ui, label, tone);
}

/// The page's uppercase micro-label, one step below the kit's so the Audio cards read tighter.
fn micro_label(ui: &mut Ui, text: &str, colour: egui::Color32) {
    let font = egui::FontId::new(7.5, vn_ui::fonts::semibold());
    let mut job = egui::text::LayoutJob::single_section(
        text.to_uppercase(),
        egui::text::TextFormat {
            font_id: font,
            color: colour,
            extra_letter_spacing: 0.6,
            ..Default::default()
        },
    );
    job.wrap.max_width = f32::INFINITY;
    ui.label(job);
}

/// A caption one step below the kit's body-small, for the Audio page's dense cards.
fn caption(ui: &mut Ui, text: &str) {
    let palette = theme::palette(ui.ctx());
    ui.label(RichText::new(text).size(8.5).color(palette.text_3));
}

/// A small monospace caption, for codes and measurements.
fn mono_caption(ui: &mut Ui, text: &str, colour: egui::Color32) {
    ui.label(
        RichText::new(text)
            .font(egui::FontId::new(7.5, egui::FontFamily::Monospace))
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

/// A compact card for the Synth panel's dense Helm-band instrument surface.
///
/// A narrow card tightens its own padding before its controls wrap or stack, so the mockup's
/// shape is kept at the reference width and a narrow page degrades gracefully.
fn synth_card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    synth_card_focus(ui, false, add)
}

/// A Synth card, optionally carrying the Signal Deck's accent focus ring.
fn synth_card_focus<R>(ui: &mut Ui, focused: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    let palette = theme::palette(ui.ctx());
    let width = ui.available_width();
    // The mockup's cards keep a readable inset even when the Helm bands narrow; only an
    // extremely tight slot falls back to the smaller padding.
    let (pad, vertical) = if width.is_finite() && width < 220.0 {
        (4, 4)
    } else {
        (10, 4)
    };
    let border = if focused {
        palette.accent_border
    } else {
        palette.border
    };
    egui::Frame::new()
        .fill(palette.surface)
        .stroke(egui::Stroke::new(1.0, border))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(pad, vertical))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // The mockup's cards stack their control rows tightly; the default egui gap leaves
            // the Synth surface much taller than the reference composition.
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
            add(ui)
        })
        .inner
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
    let width = width.min(ui.available_width().max(40.0));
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

/// The ARP power switch at the mockup's compact 20 x 11 track and 7 px uppercase state.
fn arp_switch(ui: &mut Ui, on: bool) -> bool {
    let palette = theme::palette(ui.ctx());
    let label = if on { "ON" } else { "OFF" };
    let colour = if on { palette.accent_2 } else { palette.text_3 };
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        egui::FontId::new(7.0, vn_ui::fonts::semibold()),
        colour,
    );
    let track = egui::Vec2::new(20.0, 11.0);
    let width = track.x + 4.0 + galley.size().x;
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::new(width, 16.0), egui::Sense::click());
    let track_rect =
        egui::Rect::from_center_size(egui::pos2(rect.left() + track.x / 2.0, rect.center().y), track);
    let fill = if on { palette.accent_bg } else { palette.surface_3 };
    ui.painter().rect_filled(track_rect, 6.0, fill);
    ui.painter().rect_stroke(
        track_rect,
        6.0,
        egui::Stroke::new(
            1.0,
            if on {
                palette.accent_border
            } else {
                palette.border_2
            },
        ),
        egui::StrokeKind::Inside,
    );
    let knob = if on {
        track_rect.right() - 6.0
    } else {
        track_rect.left() + 5.0
    };
    ui.painter().circle_filled(
        egui::pos2(knob, track_rect.center().y),
        3.5,
        if on { palette.accent } else { palette.text_3 },
    );
    ui.painter().galley(
        egui::pos2(track_rect.right() + 4.0, rect.center().y - galley.size().y / 2.0),
        galley,
        colour,
    );
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, label));
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.clicked()
}

/// The instrument bar's tighter dropdown: the same menu, with the padding and chevron of the
/// mockup's compact select so the whole ARP strip keeps its one-line widths.
fn compact_bar_dropdown<T>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    selected: &mut T,
    options: &[(T, String)],
    width: f32,
) -> bool
where
    T: Clone + PartialEq,
{
    let width = width.min(ui.available_width().max(40.0));
    let mut changed = false;
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = egui::Vec2::new(4.0, 0.0);
        ui.spacing_mut().icon_width = 9.0;
        ui.spacing_mut().item_spacing.x = 3.0;
        ui.spacing_mut().interact_size.y = 20.0;
        ui.allocate_ui_with_layout(
            egui::Vec2::new(width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_min_width(width);
                ui.set_max_width(width);
                changed = widgets::dropdown_compact(ui, id, selected, options);
            },
        );
    });
    changed
}

/// The value line of a summary row.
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

/// A hairline between two summary rows.
fn row_rule(ui: &mut Ui) {
    let palette = theme::palette(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        egui::Stroke::new(1.0, palette.border),
    );
}

/// One readable summary row: the name, its meta and support on the left, the control or value
/// on the right. Rows replace the earlier four large cards so the facts read top to bottom.
fn engine_row(ui: &mut Ui, title: &str, meta: &str, support: &str, add: impl FnOnce(&mut Ui)) {
    let palette = theme::palette(ui.ctx());
    let total = ui.available_width();
    let right_width = (total * 0.4).clamp(170.0, 330.0);
    let left_width = (total - right_width - 18.0).max(120.0);
    ui.add_space(4.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let left = ui.allocate_ui_with_layout(
            egui::Vec2::new(left_width, 0.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_width(left_width);
                micro_label(ui, title, palette.text_2);
                ui.add_space(4.0);
                mono_caption(ui, meta, palette.text_4);
            },
        );
        left.response.on_hover_text(support);
        ui.add_space(18.0);
        ui.allocate_ui_with_layout(
            egui::Vec2::new(right_width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(right_width);
                add(ui);
            },
        );
    });
    ui.add_space(4.0);
}

/// Which fourth summary row the engine section ends with: the live graph on the signal tab,
/// or the tap's drops on the analysis tab.
#[derive(Clone, Copy)]
enum EngineRowsLast {
    Graph,
    Drops,
}

fn engine_rows(ui: &mut Ui, audio: &mut AudioUi, last: EngineRowsLast) {
    let palette = theme::palette(ui.ctx());
    egui::Frame::new()
        .fill(palette.surface)
        .stroke(egui::Stroke::new(1.0, palette.border))
        .corner_radius(theme::radius())
        .inner_margin(egui::Margin::symmetric(14, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            engine_device_row(ui, audio);
            row_rule(ui);
            engine_rate_row(ui, audio);
            row_rule(ui);
            engine_latency_row(ui, audio);
            row_rule(ui);
            match last {
                EngineRowsLast::Graph => engine_graph_row(ui, audio),
                EngineRowsLast::Drops => drops_row(ui, audio),
            }
        });
}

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

/// The Helm-shaped surface over the polyphonic voice graph.
///
/// The oscillator, envelope, filter, LFO, matrix, effects, step-sequencer and arpeggiator
/// controls write real targets or scheduled notes on the active Synth graph. The keyboard either
/// feeds the fixed-capacity allocator directly or holds notes for the arpeggiator.
fn synth_tab(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>) {
    let sample_rate = audio
        .handle
        .as_ref()
        .map_or(audio.sample_rate, |handle| handle.info().sample_rate);
    let meter = audio.meter_reading();
    let mut changed = synth_instrument_bar(ui, audio, actions, meter);
    if let Some(error) = audio.synth_error.clone() {
        caption(ui, &format!("Synth graph: {error}"));
    }
    ui.add_space(4.0);
    synth_signal_rail(ui, audio);
    ui.add_space(4.0);
    // The instrument bar stays fixed like the mockup; only the instrument surface scrolls.
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .id_salt("audio-synth-body")
        .show(ui, |ui| {
            let width = ui.available_width();
            match audio.synth_view {
                SynthView::Board => {
                    // The actual Helm board starts with the three 2-column groups; the shell rail
                    // leaves a typical desktop window just over 1,050 px of content, so the older
                    // fallback should not engage until the Helm-shaped board genuinely no longer fits.
                    if width >= 1_050.0 {
                        // The Helm board: three 2-column groups on top, a 2x3 envelope band, then
                        // LFOs/step and the voice/keyboard strip.
                        synth_helm_top_band(ui, audio, sample_rate, &mut changed);
                        ui.add_space(8.0);
                        synth_helm_envelope_row(ui, &mut audio.synth, &mut changed);
                        ui.add_space(8.0);
                        synth_helm_lfo_row(ui, audio, &mut changed);
                    } else if width >= 760.0 {
                        ui.columns(2, |columns| {
                            synth_column_one(&mut columns[0], audio, &mut changed);
                            synth_column_two(&mut columns[1], audio, sample_rate, &mut changed);
                        });
                        ui.add_space(8.0);
                        ui.columns(2, |columns| {
                            synth_column_three(&mut columns[0], audio, &mut changed);
                            synth_column_four(&mut columns[1], audio, &mut changed);
                        });
                    } else {
                        synth_column_one(ui, audio, &mut changed);
                        ui.add_space(8.0);
                        synth_column_two(ui, audio, sample_rate, &mut changed);
                        ui.add_space(8.0);
                        synth_column_three(ui, audio, &mut changed);
                        ui.add_space(8.0);
                        synth_column_four(ui, audio, &mut changed);
                    }
                    ui.add_space(8.0);
                    synth_bottom_row(ui, audio, &mut changed);
                }
                SynthView::Routes => {
                    synth_matrix_card(ui, audio, &mut changed);
                    ui.add_space(8.0);
                    synth_overlay_card(ui, &audio.synth);
                    ui.add_space(8.0);
                    synth_all_sources_card(ui, &mut audio.synth);
                }
                SynthView::Voice => {
                    synth_voice_analysis_card(ui, &mut audio.synth);
                }
            }
        });
    if apply_modulation_menu_actions(ui, audio) {
        changed = true;
    }
    if changed {
        audio.push_parameters();
    }
}

fn synth_helm_top_band(ui: &mut Ui, audio: &mut AudioUi, sample_rate: u32, changed: &mut bool) {
    let sample_rate_f64 = f64::from(sample_rate);
    // The mockup's three bands are not equal: the effects side is a little wider than the
    // oscillator side, and the filter side is the narrowest. Using the same ratio keeps the
    // waveform cards on the left and the effect grid on the right in the same rhythm.
    let gap = 10.0;
    let available = ui.available_width();
    let usable = (available - gap * 2.0).max(0.0);
    let left_ratio = 1.04_f32;
    let middle_ratio = 0.97_f32;
    let right_ratio = 1.13_f32;
    let total_ratio = left_ratio + middle_ratio + right_ratio;
    let left = usable * left_ratio / total_ratio;
    let middle = usable * middle_ratio / total_ratio;
    let right = (usable * right_ratio / total_ratio).max(0.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.allocate_ui_with_layout(
            egui::Vec2::new(left, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(left);
                synth_oscillators_card(ui, &mut audio.synth, changed);
                ui.add_space(8.0);
                ui.columns(2, |cells| {
                    synth_sub_card(&mut cells[0], &mut audio.synth, changed);
                    synth_mixer_card(&mut cells[1], &mut audio.synth, changed);
                });
                ui.add_space(8.0);
                synth_feedback_card(ui, &mut audio.synth, changed);
            },
        );
        ui.allocate_ui_with_layout(
            egui::Vec2::new(middle, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(middle);
                synth_filter_card(ui, audio, sample_rate, changed);
                ui.add_space(8.0);
                synth_extra_modulation_card(ui, &mut audio.synth);
                ui.add_space(8.0);
                synth_modulation_monitor_card(ui, &audio.synth);
            },
        );
        ui.allocate_ui_with_layout(
            egui::Vec2::new(right, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(right);
                synth_effects_card(ui, &mut audio.synth, changed, sample_rate_f64);
            },
        );
    });
}

/// The Signal Deck rail: six focusable signal stages, the selected modulation source and the
/// Board / Routes / Voice views in one compact strip under the instrument bar.
fn synth_signal_rail(ui: &mut Ui, audio: &mut AudioUi) {
    let palette = theme::palette(ui.ctx());
    egui::Frame::new()
        .fill(palette.surface)
        .stroke(egui::Stroke::new(1.0, palette.border))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.x = 4.0;
            if ui.available_width() >= 980.0 {
                ui.horizontal(|ui| {
                    signal_rail_leading(ui, audio);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        for view in SynthView::ALL.iter().rev() {
                            if widgets::chip(ui, audio.synth_view == *view, view.label()).clicked() {
                                audio.synth_view = *view;
                            }
                        }
                        signal_mod_status(ui, &mut audio.synth);
                    });
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    signal_rail_leading(ui, audio);
                    signal_mod_status(ui, &mut audio.synth);
                    for view in SynthView::ALL {
                        if widgets::chip(ui, audio.synth_view == view, view.label()).clicked() {
                            audio.synth_view = view;
                        }
                    }
                });
            }
        });
}

fn signal_rail_leading(ui: &mut Ui, audio: &mut AudioUi) {
    let palette = theme::palette(ui.ctx());
    micro_label(ui, "Signal", palette.text_4);
    for (index, stage) in SignalStage::ALL.into_iter().enumerate() {
        if index > 0 {
            let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(10.0, 32.0), egui::Sense::hover());
            icons::draw(
                ui.painter(),
                egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(10.0)),
                palette.border_2,
                Icon::ChevronRight,
            );
        }
        let value = signal_stage_value(audio, stage);
        if signal_rail_node(ui, stage, &value, audio.synth.focus_stage == stage) {
            audio.synth.focus_stage = stage;
        }
    }
}

fn signal_rail_node(ui: &mut Ui, stage: SignalStage, value: &str, active: bool) -> bool {
    let palette = theme::palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::new(82.0, 32.0), egui::Sense::click());
    let hovered = response.hovered();
    if active || hovered {
        let fill = if active {
            palette.accent_bg
        } else {
            palette.surface_3
        };
        ui.painter().rect_filled(rect, egui::CornerRadius::same(3), fill);
    }
    if active {
        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::same(3),
            egui::Stroke::new(1.0, palette.accent_border),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter().text(
        egui::pos2(rect.left() + 6.0, rect.top() + 4.0),
        egui::Align2::LEFT_TOP,
        stage.label(),
        egui::FontId::new(7.0, egui::FontFamily::Monospace),
        if active { palette.accent_2 } else { palette.text_4 },
    );
    ui.painter().text(
        egui::pos2(rect.left() + 6.0, rect.top() + 15.0),
        egui::Align2::LEFT_TOP,
        value,
        egui::FontId::new(8.0, egui::FontFamily::Monospace),
        if active { palette.text } else { palette.text_3 },
    );
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let label = format!("{}: {value}", stage.label());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, label.clone()));
    response.clicked()
}

fn signal_mod_status(ui: &mut Ui, synth: &mut SynthUi) {
    let palette = theme::palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::new(84.0, 22.0), egui::Sense::click());
    let selected = synth.selected_mod_source;
    let colour = if selected.is_some() {
        palette.warn
    } else {
        palette.text_4
    };
    let label = selected.unwrap_or("No mod source");
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(3), palette.surface_3);
    }
    ui.painter()
        .circle_filled(egui::pos2(rect.left() + 4.0, rect.center().y), 2.2, colour);
    ui.painter().text(
        egui::pos2(rect.left() + 11.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::new(8.0, egui::FontFamily::Monospace),
        if selected.is_some() {
            palette.text_3
        } else {
            palette.text_4
        },
    );
    if response.clicked() {
        let labels: Vec<&'static str> = MOD_SOURCES.iter().map(|(label, _)| *label).collect();
        let next = selected
            .and_then(|current| labels.iter().position(|label| *label == current))
            .map_or(0, |index| (index + 1) % labels.len());
        if let Some(label) = labels.get(next) {
            synth.selected_mod_source = Some(label);
        }
    }
    let accessible = format!("Modulation source: {label}; click to cycle");
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, accessible.clone()));
}

fn signal_stage_value(audio: &mut AudioUi, stage: SignalStage) -> String {
    match stage {
        SignalStage::Osc => {
            let primary = OscWaveform::from_code(audio.synth.osc.waveform).unwrap_or(OscWaveform::Sine);
            let secondary = OscWaveform::from_code(audio.synth.osc.b_waveform).unwrap_or(OscWaveform::Sine);
            format!("{}/{}", short_osc_wave(primary), short_osc_wave(secondary))
        }
        SignalStage::Mix => "4 sources".to_owned(),
        SignalStage::Filter => {
            let label = descriptor(Filter::PARAMETERS, FILTER_TYPE)
                .map(|description| parameter_value_text(description, audio.filter_type))
                .unwrap_or_default();
            let short = if label.starts_with("Low-pass 24") {
                "LP24"
            } else if label.starts_with("High-pass 24") {
                "HP24"
            } else if label.starts_with("Band-pass 24") {
                "BP24"
            } else if label.starts_with("Low-pass") {
                "LP"
            } else if label.starts_with("High-pass") {
                "HP"
            } else if label.starts_with("Band-pass") {
                "BP"
            } else if label == "Low shelf" {
                "LS"
            } else if label == "Band shelf" {
                "BS"
            } else if label == "High shelf" {
                "HS"
            } else if label == "Notch" {
                "Notch"
            } else if label == "Off" {
                "Off"
            } else {
                "Filter"
            };
            if short == "Off" || !audio.filter_cutoff_hz.is_finite() {
                short.to_owned()
            } else if audio.filter_cutoff_hz >= 1000.0 {
                format!("{short} · {:.1} kHz", audio.filter_cutoff_hz / 1000.0)
            } else {
                format!("{short} · {:.0} Hz", audio.filter_cutoff_hz)
            }
        }
        SignalStage::Amp => "3 env".to_owned(),
        SignalStage::Fx => {
            let effects = &audio.synth.effects;
            let enabled = [
                effects.distortion_enabled,
                effects.delay_enabled,
                effects.reverb_enabled,
                effects.formant_enabled,
                effects.stutter_enabled,
            ]
            .into_iter()
            .filter(|on| *on)
            .count();
            format!("{enabled} / 5 on")
        }
        SignalStage::Out => {
            let peak = audio
                .meter_reading()
                .map_or(0.0, |meter| meter.left.max(meter.right));
            format!("{} dB", format_db(peak))
        }
    }
}

fn short_osc_wave(waveform: OscWaveform) -> &'static str {
    match waveform {
        OscWaveform::Sine => "Sin",
        OscWaveform::Triangle => "Tri",
        OscWaveform::Square => "Sqr",
        OscWaveform::Sawtooth => "Saw",
        OscWaveform::SawDown => "SwD",
        OscWaveform::Pulse => "Pls",
        OscWaveform::ThreeStep => "3St",
        OscWaveform::FourStep => "4St",
        OscWaveform::EightStep => "8St",
        OscWaveform::ThreePyramid => "3Py",
        OscWaveform::FivePyramid => "5Py",
        OscWaveform::NinePyramid => "9Py",
    }
}

fn osc_waveform_name(waveform: OscWaveform) -> &'static str {
    match waveform {
        OscWaveform::Sine => "Sine",
        OscWaveform::Triangle => "Triangle",
        OscWaveform::Square => "Square",
        OscWaveform::Sawtooth => "Sawtooth",
        OscWaveform::SawDown => "Saw down",
        OscWaveform::Pulse => "Pulse",
        OscWaveform::ThreeStep => "Three step",
        OscWaveform::FourStep => "Four step",
        OscWaveform::EightStep => "Eight step",
        OscWaveform::ThreePyramid => "Three pyramid",
        OscWaveform::FivePyramid => "Five pyramid",
        OscWaveform::NinePyramid => "Nine pyramid",
    }
}

/// One oscillator preview with the mockup's small `OSC n · waveform` tag inside the panel.
fn oscillator_wave_view(ui: &mut Ui, waveform: OscWaveform, pulse_width: f64, index: usize) {
    let palette = theme::palette(ui.ctx());
    let response = WaveView::from_oscillator(waveform, pulse_width)
        .height(52.0)
        .show(ui);
    let tag = format!("OSC {} · {}", index + 1, osc_waveform_name(waveform)).to_uppercase();
    let mut job = egui::text::LayoutJob::single_section(
        tag,
        egui::text::TextFormat {
            font_id: egui::FontId::new(6.5, egui::FontFamily::Monospace),
            color: palette.text_4,
            extra_letter_spacing: 0.3,
            ..Default::default()
        },
    );
    job.wrap.max_width = f32::INFINITY;
    let galley = ui.painter().layout_job(job);
    let clip = ui.painter().with_clip_rect(response.rect);
    clip.galley(
        response.rect.left_top() + egui::vec2(6.0, 4.0),
        galley,
        palette.text_4,
    );
}

/// The selected source's routes on the main board, under Keyboard mod.
///
/// This is the compact read-only companion to the Routes view: it keeps the selected source's
/// destinations and signed depths visible while patching without leaving the Helm board.
fn synth_modulation_monitor_card(ui: &mut Ui, synth: &SynthUi) {
    synth_card(ui, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(
            ui,
            "Modulation",
            "selected source routes",
            "The selected Keyboard Mod source's destinations and signed depth bars. Select a \
             source in Keyboard mod to change this card and the route badges on the controls; \
             the full matrix and every engine source stay in the Routes view.",
        );
        let palette = theme::palette(ui.ctx());
        let Some(selected) = synth.selected_mod_source else {
            caption(ui, "Select a source in Keyboard mod to see its routes here.");
            return;
        };
        let routes: Vec<&SynthRoute> = synth
            .routes
            .iter()
            .filter(|route| route_source_label(route) == selected)
            .collect();
        ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(egui::Vec2::splat(5.0), egui::Sense::hover());
            ui.painter().circle_filled(dot.center(), 2.4, palette.warn);
            ui.label(
                RichText::new(selected.to_uppercase())
                    .font(egui::FontId::new(8.5, egui::FontFamily::Monospace))
                    .color(palette.warn),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let count = routes.len();
                mono_caption(
                    ui,
                    &format!("{count} {}", if count == 1 { "route" } else { "routes" }),
                    palette.text_3,
                );
            });
        });
        ui.add_space(3.0);
        if routes.is_empty() {
            caption(ui, "No routes from this source yet.");
            return;
        }
        for route in routes.iter().take(4) {
            synth_modulation_monitor_row(ui, route_target_label(route), route.depth);
        }
        if routes.len() > 4 {
            caption(ui, &format!("{} more in Routes.", routes.len() - 4));
        }
    });
}

fn synth_modulation_monitor_row(ui: &mut Ui, label: &str, depth: f64) {
    let palette = theme::palette(ui.ctx());
    let total = ui.available_width();
    let bar_width = (total - 112.0 - 44.0 - 8.0).max(36.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.allocate_ui_with_layout(
            egui::Vec2::new(112.0, 14.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.add(egui::Label::new(RichText::new(label).size(9.0).color(palette.text_2)).truncate());
            },
        );
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(bar_width, 4.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(2), palette.surface_3);
        let clamped = if depth.is_finite() {
            depth.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let filled = rect.width() * clamped.abs() as f32;
        if filled > 0.0 {
            let fill = if clamped >= 0.0 {
                egui::Rect::from_min_size(rect.min, egui::Vec2::new(filled, rect.height()))
            } else {
                egui::Rect::from_min_max(egui::pos2(rect.right() - filled, rect.top()), rect.max)
            };
            ui.painter()
                .rect_filled(fill, egui::CornerRadius::same(2), palette.warn);
        }
        ui.label(
            RichText::new(format!("{clamped:+.2}"))
                .font(egui::FontId::new(8.0, egui::FontFamily::Monospace))
                .color(palette.warn),
        );
    });
}

/// The Routes view's destination overlay: every route that reaches the selected target.
fn synth_overlay_card(ui: &mut Ui, synth: &SynthUi) {
    let Some(target) = synth.selected_mod_target.clone() else {
        return;
    };
    let label = ModulationTarget::from_key(&target).map_or(target.as_str(), |target| target.label());
    let rows: Vec<ModulationOverlayRow<'_>> = synth
        .routes
        .iter()
        .filter(|route| route.target == target)
        .map(|route| ModulationOverlayRow {
            source: route_source_label(route),
            depth: route.depth,
        })
        .collect();
    synth_card(ui, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(
            ui,
            "Destination overlay",
            "routes to one target",
            "Every route that reaches the selected destination, with a signed bar per contributing \
             source. Select Overlay on a matrix row to change the destination.",
        );
        ModulationOverlay::new(label, &rows).show(ui);
    });
}

/// The secondary Routes view's full source drawer: every engine source remains reachable here.
fn synth_all_sources_card(ui: &mut Ui, synth: &mut SynthUi) {
    synth_card(ui, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(
            ui,
            "All modulation sources",
            "secondary drawer",
            "Every modulation source the engine declares, including the shared LFOs, envelopes, \
             step sequencer, gate, pitch-bend and MPE timbre that are not on the main board's \
             Keyboard mod card. Selecting one makes it the matrix manager's source and highlights \
             its destination controls.",
        );
        let selected = synth.selected_mod_source;
        let readback = synth.modulation.clone();
        egui::Grid::new("synth-all-mod-sources")
            .num_columns(3)
            .spacing(egui::Vec2::new(4.0, 4.0))
            .show(ui, |ui| {
                for (index, (label, slot)) in MOD_SOURCES.iter().enumerate() {
                    let is_selected = selected == Some(*label);
                    let (main, detail) = mod_source_parts(label);
                    let level = readback.as_ref().map_or(0.0, |readback| readback.value(*slot));
                    if ModSourceButton::new(main, detail, level)
                        .selected(is_selected)
                        .show(ui)
                        .clicked()
                    {
                        synth.selected_mod_source = if is_selected { None } else { Some(*label) };
                    }
                    if index % 3 == 2 {
                        ui.end_row();
                    }
                }
            });
    });
}

fn synth_helm_envelope_row(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    ui.columns(3, |columns| {
        synth_envelope_card(&mut columns[0], synth, changed);
        synth_filter_envelope_card(&mut columns[1], synth, changed);
        synth_mod_envelope_card(&mut columns[2], synth, changed);
    });
}

fn synth_helm_lfo_row(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
    ui.columns(4, |columns| {
        synth_lfo_card_single(&mut columns[0], &mut audio.synth, 0, changed);
        synth_lfo_card_single(&mut columns[1], &mut audio.synth, 1, changed);
        synth_lfo_card_single(&mut columns[2], &mut audio.synth, 2, changed);
        synth_step_card(&mut columns[3], &mut audio.synth, changed);
    });
}

fn synth_column_one(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
    synth_oscillators_card(ui, &mut audio.synth, changed);
    ui.add_space(8.0);
    synth_sub_mixer_card(ui, &mut audio.synth, changed);
    ui.add_space(8.0);
    synth_feedback_card(ui, &mut audio.synth, changed);
    ui.add_space(8.0);
    synth_envelope_card(ui, &mut audio.synth, changed);
}

fn synth_column_two(ui: &mut Ui, audio: &mut AudioUi, sample_rate: u32, changed: &mut bool) {
    synth_filter_card(ui, audio, sample_rate, changed);
    ui.add_space(8.0);
    synth_filter_envelope_card(ui, &mut audio.synth, changed);
    ui.add_space(8.0);
    synth_mod_envelope_card(ui, &mut audio.synth, changed);
}

fn synth_column_three(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
    synth_lfo_card_single(ui, &mut audio.synth, 0, changed);
    ui.add_space(8.0);
    synth_lfo_card_single(ui, &mut audio.synth, 1, changed);
    ui.add_space(8.0);
    synth_lfo_card_single(ui, &mut audio.synth, 2, changed);
    ui.add_space(8.0);
    synth_step_card(ui, &mut audio.synth, changed);
}

fn synth_column_four(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
    let sample_rate = f64::from(audio.sample_rate);
    synth_effects_card(ui, &mut audio.synth, changed, sample_rate);
    ui.add_space(8.0);
    synth_extra_modulation_card(ui, &mut audio.synth);
    ui.add_space(8.0);
    synth_modulation_monitor_card(ui, &audio.synth);
}

/// The Voice view: the per-voice trace and waveform readback, moved off the main board.
fn synth_voice_analysis_card(ui: &mut Ui, synth: &mut SynthUi) {
    synth_card(ui, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(
            ui,
            "Voice · analysis",
            "32 voices · recent window",
            "Select one of the 32 voices to draw its amplitude, filter and modulation envelope \
             histories, its poly-LFO history and its bounded waveform trace. The histories are \
             sampled once per UI frame from the lock-free readback; the waveform is the engine's \
             decimated per-voice ring, so it is a short recent window rather than a full note \
             capture.",
        );
        synth_voice_analysis_content(ui, synth);
    });
}

fn synth_instrument_bar(
    ui: &mut Ui,
    audio: &mut AudioUi,
    actions: &mut Vec<Action>,
    meter: Option<MeterReading>,
) -> bool {
    let mut changed = false;
    let palette = theme::palette(ui.ctx());
    let outer_width = ui.available_width();
    egui::Frame::new()
        .fill(palette.surface)
        .stroke(egui::Stroke::new(1.0, palette.border))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let width = ui.available_width();
            let gap = INSTRUMENT_BAR_GAP;
            if outer_width >= INSTRUMENT_BAR_ONE_ROW_WIDTH {
                // The mockup's command bar: brand, patch, monitor, device, master, arp and the
                // two actions on one band. The patch takes the slack first, up to the mockup's
                // width, and the monitor is the element that grows after that.
                let base =
                    INSTRUMENT_BAR_FIXED_WIDTH + INSTRUMENT_PATCH_MIN_WIDTH + INSTRUMENT_OUTPUT_MIN_WIDTH;
                let slack = (width - base).max(0.0);
                let patch_width = (INSTRUMENT_PATCH_MIN_WIDTH + slack * 0.4).min(INSTRUMENT_PATCH_MAX_WIDTH);
                let output_width = width - (INSTRUMENT_BAR_FIXED_WIDTH + patch_width);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    synth_brand_block(ui, INSTRUMENT_BRAND_WIDTH);
                    synth_patch_block(ui, audio, actions, patch_width);
                    synth_output_block(ui, audio, meter, output_width.max(INSTRUMENT_OUTPUT_MIN_WIDTH));
                    synth_transport_block(ui, audio, actions, INSTRUMENT_DEVICE_WIDTH);
                    synth_master_block(ui, audio, &mut changed, INSTRUMENT_MASTER_WIDTH);
                    synth_arp_strip(ui, audio, &mut changed, INSTRUMENT_ARP_WIDTH);
                    synth_bar_actions(ui, audio, actions, INSTRUMENT_ACTIONS_WIDTH);
                });
            } else if outer_width >= INSTRUMENT_BAR_TWO_ROW_WIDTH {
                // Below the one-band width the package keeps its two most important pairs
                // intact: brand + patch on the first row, monitor + device + master + arp on
                // the second. The device no longer floats up alone beside a sparse first row.
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    let patch_width = width - (INSTRUMENT_BRAND_WIDTH + INSTRUMENT_ACTIONS_WIDTH + 2.0 * gap);
                    synth_brand_block(ui, INSTRUMENT_BRAND_WIDTH);
                    synth_patch_block(ui, audio, actions, patch_width.max(220.0));
                    synth_bar_actions(ui, audio, actions, INSTRUMENT_ACTIONS_WIDTH);
                });
                ui.add_space(4.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    let fixed =
                        INSTRUMENT_DEVICE_WIDTH + INSTRUMENT_MASTER_WIDTH + INSTRUMENT_ARP_WIDTH + 3.0 * gap;
                    synth_output_block(ui, audio, meter, (width - fixed).max(200.0));
                    synth_transport_block(ui, audio, actions, INSTRUMENT_DEVICE_WIDTH);
                    synth_master_block(ui, audio, &mut changed, INSTRUMENT_MASTER_WIDTH);
                    synth_arp_strip(ui, audio, &mut changed, INSTRUMENT_ARP_WIDTH);
                });
            } else {
                synth_brand_block(ui, INSTRUMENT_BRAND_WIDTH);
                ui.add_space(4.0);
                synth_patch_block(ui, audio, actions, width);
                ui.add_space(4.0);
                synth_output_block(ui, audio, meter, width);
                ui.add_space(4.0);
                synth_transport_block(ui, audio, actions, INSTRUMENT_DEVICE_WIDTH);
                ui.add_space(4.0);
                synth_master_block(ui, audio, &mut changed, INSTRUMENT_MASTER_WIDTH);
                ui.add_space(4.0);
                synth_arp_strip(ui, audio, &mut changed, INSTRUMENT_ARP_WIDTH);
                ui.add_space(4.0);
                synth_bar_actions(ui, audio, actions, INSTRUMENT_ACTIONS_WIDTH);
            }
        });
    if let Some(notice) = &audio.patch_notice {
        caption(ui, notice);
    }
    synth_patch_browser(ui, audio, actions);
    synth_helm_io(ui, audio, actions);
    synth_info_panel(ui, audio, actions);
    changed
}

/// The brand block in the instrument bar, with the mockup's divider on its right.
///
/// The tile and the two text lines are centred as one unit, so the kicker sits beside the
/// tile rather than under it when the bar is narrow.
fn synth_brand_block(ui: &mut Ui, width: f32) {
    let palette = theme::palette(ui.ctx());
    let response = ui.allocate_ui_with_layout(
        egui::Vec2::new(width, INSTRUMENT_BLOCK_HEIGHT),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(width);
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                crate::brand::tile_inline(ui, 26.0, &crate::look::BRAND.mark);
                // An explicit row height keeps the two lines centred beside the tile: inside
                // the fixed-height bar a bare `vertical` claims the row's full height and
                // pins its labels to the top.
                let text_width = (width - 26.0 - 6.0 - 4.0).max(40.0);
                ui.allocate_ui_with_layout(
                    egui::Vec2::new(text_width, 28.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(text_width);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(RichText::new("vn-core").size(12.0).strong().color(palette.text));
                        ui.label(RichText::new("Audio · Synth").size(8.5).color(palette.text_3));
                    },
                );
            });
        },
    );
    ui.painter().vline(
        response.response.rect.right() - 0.5,
        response.response.rect.y_range(),
        egui::Stroke::new(1.0, palette.border),
    );
}

/// The instrument bar's Info and theme actions, as in the Signal Deck command bar.
fn synth_bar_actions(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>, width: f32) {
    let dark = theme::is_dark(ui.ctx());
    ui.allocate_ui_with_layout(
        egui::Vec2::new(width, INSTRUMENT_BLOCK_HEIGHT),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = 2.0;
            if widgets::icon_button_sized(ui, Icon::Info, "Info", true, 27.0).clicked() {
                audio.info_open = true;
            }
            let (theme_icon, theme_tooltip, next_theme) = if dark {
                (Icon::Sun, "Switch to light theme", Theme::Light)
            } else {
                (Icon::Moon, "Switch to dark theme", Theme::Dark)
            };
            if widgets::icon_toggle_sized(ui, theme_icon, !dark, theme_tooltip, true, 27.0).clicked() {
                actions.push(Action::SetTheme(next_theme));
            }
        },
    );
}

/// The instrument bar's fixed height for the modules that share its row.
///
/// The bar's frame adds 8 px above and below, so the whole command bar matches the mockup's
/// 76 px band at its smallest.
const INSTRUMENT_BLOCK_HEIGHT: f32 = 60.0;

/// The content width at which the whole instrument bar returns to one band.
///
/// This is the page content width, including the bar frame's two 10 px horizontal margins.
/// Below it the bar folds to two rows; below 760 px it stacks.
const INSTRUMENT_BAR_MARGIN_X: f32 = 10.0;
const INSTRUMENT_BAR_TWO_ROW_WIDTH: f32 = 760.0;
const INSTRUMENT_BAR_GAP: f32 = 10.0;
const INSTRUMENT_BRAND_WIDTH: f32 = 92.0;
const INSTRUMENT_PATCH_MIN_WIDTH: f32 = 244.0;
const INSTRUMENT_PATCH_MAX_WIDTH: f32 = 310.0;
const INSTRUMENT_OUTPUT_MIN_WIDTH: f32 = 180.0;
const INSTRUMENT_DEVICE_WIDTH: f32 = 92.0;
const INSTRUMENT_MASTER_WIDTH: f32 = 110.0;
const INSTRUMENT_ARP_WIDTH: f32 = 216.0;
const INSTRUMENT_ACTIONS_WIDTH: f32 = 58.0;
/// Everything on the bar except the patch and the monitor, including the six gaps.
const INSTRUMENT_BAR_FIXED_WIDTH: f32 = INSTRUMENT_BRAND_WIDTH
    + INSTRUMENT_DEVICE_WIDTH
    + INSTRUMENT_MASTER_WIDTH
    + INSTRUMENT_ARP_WIDTH
    + INSTRUMENT_ACTIONS_WIDTH
    + INSTRUMENT_BAR_GAP * 6.0;
/// The smallest content width that still holds the one-band bar.
const INSTRUMENT_BAR_ONE_ROW_WIDTH: f32 = INSTRUMENT_BAR_FIXED_WIDTH
    + INSTRUMENT_PATCH_MIN_WIDTH
    + INSTRUMENT_OUTPUT_MIN_WIDTH
    + 2.0 * INSTRUMENT_BAR_MARGIN_X;

fn patch_initials(name: &str) -> String {
    let mut initials = String::new();
    for word in name.split_whitespace() {
        if let Some(character) = word.chars().next() {
            initials.extend(character.to_uppercase());
            if initials.chars().count() == 2 {
                break;
            }
        }
    }
    if initials.chars().count() < 2 {
        initials = name
            .chars()
            .filter(|character| character.is_alphanumeric())
            .take(2)
            .flat_map(char::to_uppercase)
            .collect();
    }
    if initials.is_empty() {
        "IN".to_owned()
    } else {
        initials
    }
}

fn patch_mark(ui: &mut Ui, initials: &str) {
    let palette = theme::palette(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(40.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, egui::CornerRadius::same(6), palette.surface_2);
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(6),
        egui::Stroke::new(1.0, palette.border_2),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        initials,
        egui::FontId::new(11.0, egui::FontFamily::Monospace),
        palette.text_2,
    );
}

/// A compact ghost button in the command bar's 7.5 px uppercase language.
fn deck_button(ui: &mut Ui, label: &str, width: f32) -> bool {
    let palette = theme::palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::new(width, 22.0), egui::Sense::click());
    let hovered = response.hovered();
    let foreground = if hovered { palette.accent_2 } else { palette.text_2 };
    let fill = if hovered {
        palette.accent_bg
    } else {
        egui::Color32::TRANSPARENT
    };
    let stroke = if hovered {
        palette.accent_border
    } else {
        palette.border_2
    };
    let galley = ui.painter().layout_no_wrap(
        label.to_uppercase(),
        egui::FontId::new(7.5, vn_ui::fonts::semibold()),
        foreground,
    );
    ui.painter().rect(
        rect,
        egui::CornerRadius::same(4),
        fill,
        egui::Stroke::new(1.0, stroke),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        egui::pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        foreground,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// A compact chevron button for the patch name row.
fn deck_arrow(ui: &mut Ui, icon: Icon, tooltip: &str, enabled: bool) -> egui::Response {
    let palette = theme::palette(ui.ctx());
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(20.0), sense);
    if ui.is_rect_visible(rect) {
        if enabled && (response.hovered() || response.is_pointer_button_down_on()) {
            ui.painter()
                .rect_filled(rect, egui::CornerRadius::same(4), palette.surface_2);
        }
        let colour = if !enabled {
            palette.text_4
        } else if response.hovered() {
            palette.text
        } else {
            palette.text_3
        };
        icons::draw(ui.painter(), rect.shrink(3.0), colour, icon);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tooltip));
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    response.on_hover_text(tooltip)
}

fn patch_meta(audio: &AudioUi) -> String {
    let count = if audio.patch_entries.is_empty() {
        audio.patch_names.len()
    } else {
        audio.patch_entries.len()
    };
    let Some(entry) = audio
        .patch_entries
        .iter()
        .find(|entry| entry.name.trim() == audio.patch_name.trim())
    else {
        return if count == 0 {
            "vn-core bank · no patches yet".to_owned()
        } else {
            format!("vn-core bank · {count} patches")
        };
    };
    let (source, noun, patch_count) = match (entry.factory, entry.user) {
        (true, false) => (
            "factory",
            "original patches",
            audio.patch_entries.iter().filter(|entry| entry.factory).count(),
        ),
        (true, true) => ("factory + user", "patches", count),
        (false, true) => (
            "user",
            "patches",
            audio.patch_entries.iter().filter(|entry| entry.user).count(),
        ),
        (false, false) => ("bank", "patches", count),
    };
    let folder = patch_folder(
        entry,
        if entry.user {
            PatchBank::User
        } else {
            PatchBank::Factory
        },
    );
    format!("vn-core {source} · {folder} · {patch_count} {noun}")
}

/// The patch viewer in the instrument bar: mark, name, bank meta and the patch actions.
fn synth_patch_block(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>, width: f32) {
    let palette = theme::palette(ui.ctx());
    let previous = patch_neighbor_name(&audio.patch_entries, &audio.patch_name, false);
    let next = patch_neighbor_name(&audio.patch_entries, &audio.patch_name, true);
    let meta = patch_meta(audio);
    let initials = patch_initials(&audio.patch_name);
    let action_width = 52.0;
    let mark_width = 40.0;
    let arrow_width = 20.0;
    let gap = 6.0;
    let copy_width = (width - action_width - mark_width - gap * 2.0).max(90.0);
    ui.allocate_ui_with_layout(
        egui::Vec2::new(width, INSTRUMENT_BLOCK_HEIGHT),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = gap;
            patch_mark(ui, &initials);
            ui.allocate_ui_with_layout(
                egui::Vec2::new(copy_width, INSTRUMENT_BLOCK_HEIGHT),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(copy_width);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    // The copy row holds a name and one meta line; these ten pixels centre it
                    // against the 60 px band so the name sits near the monitor's header.
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        if deck_arrow(ui, Icon::ChevronLeft, "Previous patch", previous.is_some()).clicked()
                            && let Some(name) = &previous
                        {
                            actions.push(Action::AudioPatchLoad { name: name.clone() });
                        }
                        let name_width = (copy_width - arrow_width * 2.0).max(48.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut audio.patch_name)
                                .frame(egui::Frame::NONE)
                                .hint_text("patch name")
                                .desired_width(name_width)
                                .font(egui::FontId::new(14.0, vn_ui::fonts::semibold())),
                        );
                        if deck_arrow(ui, Icon::ChevronRight, "Next patch", next.is_some()).clicked()
                            && let Some(name) = &next
                        {
                            actions.push(Action::AudioPatchLoad { name: name.clone() });
                        }
                    });
                    mono_caption(ui, &meta, palette.text_3);
                },
            );
            ui.allocate_ui_with_layout(
                egui::Vec2::new(action_width, 0.0),
                egui::Layout::top_down(egui::Align::Center),
                |ui| {
                    ui.set_width(action_width);
                    ui.spacing_mut().item_spacing.y = 4.0;
                    if deck_button(ui, "Browse", action_width) {
                        audio.patch_browser_open = true;
                    }
                    if deck_button(ui, "Save", action_width) {
                        actions.push(Action::AudioPatchSave {
                            name: audio.patch_name.clone(),
                        });
                    }
                },
            );
        },
    );
}

/// The patch before or after the current name in the browser's catalogue.
///
/// Arrows wrap at both ends; a name the catalogue does not hold (an edited or unsaved name)
/// lands on the first patch going forward and the last patch going back.
fn patch_neighbor_name(entries: &[PatchEntry], current: &str, forward: bool) -> Option<String> {
    if entries.is_empty() {
        return None;
    }
    let current_index = entries.iter().position(|entry| entry.name == current);
    let index = match (current_index, forward) {
        (Some(index), true) => (index + 1) % entries.len(),
        (Some(index), false) => (index + entries.len() - 1) % entries.len(),
        (None, true) => 0,
        (None, false) => entries.len() - 1,
    };
    entries.get(index).map(|entry| entry.name.clone())
}

/// The output monitor: a nested card with the scope, the two channel peaks and live state.
///
/// The bar's monitor follows the mockup rather than the wider page charts: the scope is bare
/// (the card is the surface) and each channel has its own bar and true peak reading.
fn synth_output_block(ui: &mut Ui, audio: &AudioUi, meter: Option<MeterReading>, width: f32) {
    let palette = theme::palette(ui.ctx());
    let open = audio.is_running();
    let (left, right) = meter.map_or((0.0, 0.0), |reading| (reading.left, reading.right));
    ui.allocate_ui_with_layout(
        egui::Vec2::new(width, INSTRUMENT_BLOCK_HEIGHT),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_width(width);
            egui::Frame::new()
                .fill(palette.surface_2)
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_width((width - 20.0).max(80.0));
                    ui.set_height(INSTRUMENT_BLOCK_HEIGHT - 12.0);
                    ui.spacing_mut().item_spacing = egui::Vec2::new(6.0, 4.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        micro_label(ui, "Output", palette.text_4);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let (dot, state) = if open {
                                (palette.ok, "LIVE")
                            } else {
                                (palette.text_4, "OFFLINE")
                            };
                            ui.label(
                                RichText::new(state)
                                    .size(7.5)
                                    .family(vn_ui::fonts::semibold())
                                    .color(dot),
                            );
                            let (dot_rect, _) =
                                ui.allocate_exact_size(egui::Vec2::splat(7.0), egui::Sense::hover());
                            ui.painter().circle_filled(dot_rect.center(), 2.5, dot);
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let meters_width = 86.0;
                        let scope_width = (ui.available_width() - meters_width - 8.0).max(60.0);
                        ui.allocate_ui_with_layout(
                            egui::Vec2::new(scope_width, 34.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(scope_width);
                                ScopeView::new(audio.scope_samples()).bare().height(34.0).show(ui);
                            },
                        );
                        ui.allocate_ui_with_layout(
                            egui::Vec2::new(meters_width, 34.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(meters_width);
                                ui.spacing_mut().item_spacing.y = 4.0;
                                synth_meter_row(ui, "L", left, &palette);
                                synth_meter_row(ui, "R", right, &palette);
                            },
                        );
                    });
                });
        },
    );
}

/// One channel of the instrument bar's meter: label, bar and the true peak.
fn synth_meter_row(ui: &mut Ui, label: &str, peak: f64, palette: &theme::Palette) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), 10.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.text(
        egui::pos2(rect.left(), rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::new(7.5, egui::FontFamily::Monospace),
        palette.text_3,
    );
    let db = format_db(peak);
    let db_galley = painter.layout_no_wrap(
        db,
        egui::FontId::new(7.5, egui::FontFamily::Monospace),
        palette.text_2,
    );
    painter.galley(
        egui::pos2(
            rect.right() - db_galley.size().x,
            rect.center().y - db_galley.size().y / 2.0,
        ),
        db_galley.clone(),
        palette.text_2,
    );
    let bar_left = rect.left() + 10.0;
    let bar_right = (rect.right() - db_galley.size().x - 6.0).max(bar_left + 8.0);
    let bar = egui::Rect::from_min_max(
        egui::pos2(bar_left, rect.center().y - 2.0),
        egui::pos2(bar_right, rect.center().y + 2.0),
    );
    painter.rect_filled(bar, egui::CornerRadius::same(2), palette.border);
    // The bar uses a square-root visual scale so quiet-but-audible material is visible at
    // this size; the number beside it is the true peak in dBFS.
    let fraction = if peak.is_finite() && peak > 0.0 {
        peak.clamp(0.0, 1.0).sqrt() as f32
    } else {
        0.0
    };
    if fraction > 0.0 {
        painter.rect_filled(
            egui::Rect::from_min_size(bar.min, egui::Vec2::new(bar.width() * fraction, bar.height())),
            egui::CornerRadius::same(2),
            palette.accent,
        );
    }
}

/// The device transport as a compact status popover: rate, block, state and its actions.
fn synth_transport_block(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>, width: f32) {
    let palette = theme::palette(ui.ctx());
    let sample_rate = audio
        .handle
        .as_ref()
        .map_or(audio.sample_rate, |handle| handle.info().sample_rate);
    let open = audio.is_running();
    let sounding = audio.signal_on;
    let rate = if sample_rate >= 1_000 && sample_rate.is_multiple_of(1_000) {
        format!("{} kHz", sample_rate / 1_000)
    } else {
        format!("{sample_rate} Hz")
    };
    let state = if open { "open" } else { "closed" };
    let value = format!("{rate} · {state}");
    let status = if open { palette.ok } else { palette.text_4 };
    let (rect, response) = ui.allocate_exact_size(
        egui::Vec2::new(width, INSTRUMENT_BLOCK_HEIGHT),
        egui::Sense::click(),
    );
    if ui.is_rect_visible(rect) {
        if response.hovered() || response.is_pointer_button_down_on() {
            ui.painter()
                .rect_filled(rect.shrink(2.0), egui::CornerRadius::same(5), palette.surface_2);
        }
        let left = rect.left() + 6.0;
        let painter = ui.painter();
        painter.text(
            egui::pos2(left, rect.center().y - 8.0),
            egui::Align2::LEFT_CENTER,
            "DEVICE",
            egui::FontId::new(7.5, vn_ui::fonts::semibold()),
            palette.text_4,
        );
        painter.circle_filled(egui::pos2(left + 2.5, rect.center().y + 8.0), 2.5, status);
        painter.text(
            egui::pos2(left + 10.0, rect.center().y + 8.0),
            egui::Align2::LEFT_CENTER,
            &value,
            egui::FontId::new(8.5, egui::FontFamily::Monospace),
            palette.text_2,
        );
    }
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Audio device: {value}"))
    });
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Audio output: rate, buffer and device actions");
    egui::Popup::menu(&response)
        .frame(
            egui::Frame::new()
                .fill(palette.surface)
                .stroke(egui::Stroke::new(1.0, palette.border))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(10, 8)),
        )
        .show(|ui| {
            ui.set_min_width(250.0);
            audio_status_chips(ui, sample_rate, audio.buffer_frames, open, sounding);
            ui.separator();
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
                ui.close();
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
                ui.close();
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
            if widgets::button_with(ui, start_kind, Some(Icon::Play), start_label, !audio.starting).clicked()
            {
                audio.starting = true;
                actions.push(Action::AudioStart {
                    device: audio.device.clone(),
                    sample_rate: audio.sample_rate,
                    buffer_frames: audio.buffer_frames,
                });
                ui.close();
            }
        });
}

/// Volume and BPM: the two global controls the Helm instrument bar keeps beside the patch.
fn synth_master_block(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool, width: f32) {
    let palette = theme::palette(ui.ctx());
    let response = ui.allocate_ui_with_layout(
        egui::Vec2::new(width, INSTRUMENT_BLOCK_HEIGHT),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = 8.0;
            // The mockup's master strip has 8 px of air inside its two rules and a wider gap
            // between the dials; at 2 px the two label/value pairs sat almost edge to edge.
            ui.add_space(8.0);
            if let Some(description) = descriptor(Mixer::PARAMETERS, MASTER_GAIN_DB) {
                let volume = Knob::from_descriptor(description, &mut audio.master_gain_db)
                    .label("Volume")
                    .small()
                    .width(42.0);
                *changed |= attach_modulation_menu(volume, ui, Some(ModulationTarget::MasterGain)).show(ui);
            }
            if let Some(description) = descriptor(STEP_SEQUENCER_PARAMETERS, PATTERN_BPM) {
                // The mockup calls the control BPM and prints the tempo alone; the descriptor's
                // unit is also BPM, so keeping it would read "120.00 BPM" under a "BPM" label.
                *changed |= Knob::from_descriptor(description, &mut audio.synth.tempo_bpm)
                    .label("BPM")
                    .unit("")
                    .small()
                    .width(42.0)
                    .show(ui);
            }
        },
    );
    let rect = response.response.rect;
    let stroke = egui::Stroke::new(1.0, palette.border);
    ui.painter().vline(rect.left() + 0.5, rect.y_range(), stroke);
    ui.painter().vline(rect.right() - 0.5, rect.y_range(), stroke);
}

/// The Helm ARP strip: power, pattern, rate, trigger, gate and octaves in the top bar.
fn synth_arp_strip(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool, width: f32) {
    let palette = theme::palette(ui.ctx());
    let pattern_options: Vec<(f64, String)> = ArpPattern::ALL
        .iter()
        .map(|pattern| (pattern.code(), arp_pattern_label(*pattern).to_owned()))
        .collect();
    let sync_options = tempo_sync_options();
    let divisions = division_options();
    let retriggers = retrigger_options();
    ui.allocate_ui_with_layout(
        egui::Vec2::new(width, INSTRUMENT_BLOCK_HEIGHT),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_width(width);
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.y = 5.0;
            let enabled = audio.synth.arp.enabled;
            let mut toggle = false;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                micro_label(ui, "ARP", palette.text_4);
                if arp_switch(ui, enabled) {
                    toggle = true;
                }
                if compact_bar_dropdown(
                    ui,
                    "synth-arp-pattern",
                    &mut audio.synth.arp.pattern,
                    &pattern_options,
                    44.0,
                ) {
                    *changed = true;
                }
                let sync = TempoSync::from_code(audio.synth.arp.sync).unwrap_or(TempoSync::Seconds);
                compact_bar_dropdown(
                    ui,
                    "synth-arp-sync",
                    &mut audio.synth.arp.sync,
                    &sync_options,
                    56.0,
                );
                if sync.is_synced() {
                    compact_bar_dropdown(
                        ui,
                        "synth-arp-division",
                        &mut audio.synth.arp.tempo,
                        &divisions,
                        44.0,
                    );
                }
            });
            if toggle {
                audio.set_synth_arp(!audio.synth.arp.enabled);
                *changed = true;
            }
            let sync = TempoSync::from_code(audio.synth.arp.sync).unwrap_or(TempoSync::Seconds);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if !sync.is_synced() {
                    *changed |= InlineValue::new("Free", &mut audio.synth.arp.free_hz, 0.5, 20.0)
                        .unit("Hz")
                        .decimals(2)
                        .logarithmic(true)
                        .width(56.0)
                        .show(ui);
                }
                *changed |= InlineValue::new("Gate", &mut audio.synth.arp.gate_percent, 0.0, 100.0)
                    .unit("%")
                    .width(44.0)
                    .show(ui);
                *changed |= InlineValue::new("Oct", &mut audio.synth.arp.octaves, 1.0, 4.0)
                    .width(24.0)
                    .show(ui);
                compact_bar_dropdown(
                    ui,
                    "synth-arp-retrigger",
                    &mut audio.synth.arp.retrigger,
                    &retriggers,
                    68.0,
                );
            });
        },
    );
}

/// A compact numeric readout for the instrument bar: `Gate 50%`, `Oct 1`, `Free 5.00 Hz`.
///
/// The mockup's ARP strip prints these as text rather than as dials, but the strip still has
/// to change the engine. A horizontal drag or the arrow keys changes the value; the painted
/// text and the accessible slider name carry the same words as the mockup.
struct InlineValue<'a> {
    label: &'a str,
    value: &'a mut f64,
    min: f64,
    max: f64,
    unit: &'a str,
    decimals: usize,
    logarithmic: bool,
    width: f32,
}

impl<'a> InlineValue<'a> {
    fn new(label: &'a str, value: &'a mut f64, min: f64, max: f64) -> Self {
        Self {
            label,
            value,
            min,
            max,
            unit: "",
            decimals: 0,
            logarithmic: false,
            width: 48.0,
        }
    }

    fn unit(mut self, unit: &'a str) -> Self {
        self.unit = unit;
        self
    }

    fn decimals(mut self, decimals: usize) -> Self {
        self.decimals = decimals;
        self
    }

    fn logarithmic(mut self, logarithmic: bool) -> Self {
        self.logarithmic = logarithmic;
        self
    }

    fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    fn show(self, ui: &mut Ui) -> bool {
        let palette = theme::palette(ui.ctx());
        let (rect, response) =
            ui.allocate_exact_size(egui::Vec2::new(self.width, 18.0), egui::Sense::click_and_drag());
        let start = *self.value;
        let mut value = if start.is_finite() {
            start.clamp(self.min, self.max)
        } else {
            self.min
        };
        let mut fraction = inline_fraction(value, self.min, self.max, self.logarithmic);
        let mut changed = false;
        if response.dragged() {
            let delta = f64::from(response.drag_delta().x) / 140.0;
            if delta != 0.0 {
                fraction = (fraction + delta).clamp(0.0, 1.0);
                changed = true;
            }
        }
        if response.has_focus() {
            let step = 0.01;
            let up = ui.input(|input| {
                input.key_pressed(egui::Key::ArrowUp) || input.key_pressed(egui::Key::ArrowRight)
            });
            let down = ui.input(|input| {
                input.key_pressed(egui::Key::ArrowDown) || input.key_pressed(egui::Key::ArrowLeft)
            });
            if up {
                fraction = (fraction + step).clamp(0.0, 1.0);
                changed = true;
            }
            if down {
                fraction = (fraction - step).clamp(0.0, 1.0);
                changed = true;
            }
        }
        if changed {
            value = inline_from_fraction(fraction, self.min, self.max, self.logarithmic);
            *self.value = value;
        }
        let text = inline_value_text(value, self.unit, self.decimals);
        let colour = if response.hovered() || response.dragged() {
            palette.text_2
        } else {
            palette.text_3
        };
        ui.painter().text(
            egui::pos2(rect.left() + 1.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            format!("{} {text}", self.label),
            egui::FontId::new(7.0, egui::FontFamily::Monospace),
            colour,
        );
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if response.clicked() {
            response.request_focus();
        }
        let description = format!("{}: {text}", self.label);
        response.widget_info(|| egui::WidgetInfo::slider(true, value, description.clone()));
        response
            .on_hover_text(format!("{description} — drag horizontally or use the arrow keys"))
            .changed()
            || changed
    }
}

fn inline_value_text(value: f64, unit: &str, decimals: usize) -> String {
    let number = format!("{value:.decimals$}");
    if unit.is_empty() {
        number
    } else if unit == "%" {
        format!("{number}%")
    } else {
        format!("{number} {unit}")
    }
}

fn inline_fraction(value: f64, min: f64, max: f64, logarithmic: bool) -> f64 {
    let fraction = if logarithmic && min > 0.0 && max > 0.0 {
        (value / min).ln() / (max / min).ln()
    } else if max > min {
        (value - min) / (max - min)
    } else {
        0.0
    };
    fraction.clamp(0.0, 1.0)
}

fn inline_from_fraction(fraction: f64, min: f64, max: f64, logarithmic: bool) -> f64 {
    let fraction = fraction.clamp(0.0, 1.0);
    if logarithmic && min > 0.0 && max > 0.0 {
        min * (max / min).powf(fraction)
    } else {
        min + (max - min) * fraction
    }
}

const FACTORY_FOLDERS: &[&str] = &["Pads", "Leads", "Bass", "Keys", "Rhythmic"];

/// The Helm-like folder this factory patch belongs to, when it is one of the shipped names.
fn factory_patch_folder(name: &str) -> Option<&'static str> {
    match name {
        "Glass Horizon" | "Glass Choir" | "Tape String" | "PWM Drift" | "Formant Ghost" | "Deep Pad" => {
            Some("Pads")
        }
        "Neon Reed" | "Copper Flute" | "Shimmer Lead" | "Hard Sync" | "Soft Horn" | "Air Synth" => {
            Some("Leads")
        }
        "Rubber Bass" | "Submerge" | "Drop Bass" => Some("Bass"),
        "Bellwether" | "Pluck Circuit" | "Velocity Keys" | "Arcade Stairs" => Some("Keys"),
        "Stutter Machine" | "Random Walk" | "Sequencer Pulse" | "Night Arp" | "Metal Scrape" => {
            Some("Rhythmic")
        }
        _ => None,
    }
}

/// The catalogue the browser draws: the host's bank entries, or a name-only fallback for tests.
fn patch_catalogue(audio: &AudioUi) -> Vec<PatchEntry> {
    if !audio.patch_entries.is_empty() {
        let mut entries = audio.patch_entries.clone();
        entries.sort_by(|left, right| left.name.cmp(&right.name));
        return entries;
    }
    audio
        .patch_names
        .iter()
        .map(|name| PatchEntry {
            name: name.clone(),
            factory: true,
            user: true,
            folder: String::new(),
        })
        .collect()
}

fn patch_in_bank(entry: &PatchEntry, bank: PatchBank) -> bool {
    match bank {
        PatchBank::Factory => entry.factory,
        PatchBank::User => entry.user,
    }
}

fn patch_folder(entry: &PatchEntry, bank: PatchBank) -> &str {
    match bank {
        PatchBank::Factory => factory_patch_folder(&entry.name).unwrap_or("Other"),
        PatchBank::User => {
            if entry.folder.trim().is_empty() {
                "Saved"
            } else {
                entry.folder.as_str()
            }
        }
    }
}

fn bank_folders(catalogue: &[PatchEntry], bank: PatchBank) -> Vec<(String, usize)> {
    match bank {
        PatchBank::Factory => {
            let mut folders: Vec<(String, usize)> = FACTORY_FOLDERS
                .iter()
                .map(|folder| {
                    let count = catalogue
                        .iter()
                        .filter(|entry| entry.factory && factory_patch_folder(&entry.name) == Some(*folder))
                        .count();
                    ((*folder).to_owned(), count)
                })
                .filter(|(_, count)| *count > 0)
                .collect();
            let other = catalogue
                .iter()
                .filter(|entry| entry.factory && factory_patch_folder(&entry.name).is_none())
                .count();
            if other > 0 {
                folders.push(("Other".to_owned(), other));
            }
            folders
        }
        PatchBank::User => {
            let mut folders: Vec<(String, usize)> = Vec::new();
            for entry in catalogue.iter().filter(|entry| entry.user) {
                let folder = patch_folder(entry, bank).to_owned();
                if let Some((_, count)) = folders.iter_mut().find(|(name, _)| name == &folder) {
                    *count += 1;
                } else {
                    folders.push((folder, 1));
                }
            }
            folders.sort_by(|left, right| left.0.cmp(&right.0));
            folders
        }
    }
}

fn synth_patch_browser(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>) {
    if !audio.patch_browser_open {
        return;
    }
    let labels = vn_ui::labels::Labels::ENGLISH;
    let shown = vn_ui::modal::show_with(
        ui.ctx(),
        "audio-patch-browser",
        "Patch browser",
        vn_ui::modal::Size::window(),
        &labels,
        |ui| {
            ui.set_min_height((ui.ctx().content_rect().height() - 2.0 * vn_ui::modal::EDGE).max(300.0));
            let catalogue = patch_catalogue(audio);
            if catalogue.is_empty() {
                caption(ui, "No patches in the bank; name this one and press Save.");
                return;
            }
            let palette = theme::palette(ui.ctx());
            let width = ui.available_width();
            let init_width = 76.0;
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut audio.patch_search)
                        .hint_text("search patches")
                        .desired_width((width - init_width - 8.0).max(120.0)),
                );
                // Init is the default patch rather than a bank entry, so its reset lives with
                // the patch-level actions in the browser instead of taking a third row in the
                // command bar's patch block.
                if widgets::button(ui, "Init patch").clicked() {
                    audio.patch_notice = Some(match audio.load_init_patch() {
                        Ok(()) => "Loaded Init.".to_owned(),
                        Err(error) => error,
                    });
                    audio.patch_browser_open = false;
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                micro_label(ui, "Helm exchange", palette.text_4);
                if widgets::button(ui, "Import .helm").clicked() {
                    open_helm_io(audio, HelmIoKind::ImportPatch);
                }
                if widgets::button(ui, "Export .helm").clicked() {
                    open_helm_io(audio, HelmIoKind::ExportPatch);
                }
                if widgets::button(ui, "Import .helmbank").clicked() {
                    open_helm_io(audio, HelmIoKind::ImportBank);
                }
                if widgets::button(ui, "Export .helmbank").clicked() {
                    open_helm_io(audio, HelmIoKind::ExportBank);
                }
            });
            ui.add_space(4.0);
            let needle = audio.patch_search.trim().to_lowercase();
            ui.columns(4, |columns| {
                // 1. Banks.
                columns[0].set_width(columns[0].available_width());
                micro_label(&mut columns[0], "Banks", palette.text_4);
                for bank in [PatchBank::Factory, PatchBank::User] {
                    let count = catalogue
                        .iter()
                        .filter(|entry| patch_in_bank(entry, bank))
                        .count();
                    let selected = audio.patch_bank == bank;
                    if widgets::chip(&mut columns[0], selected, &format!("{} ({count})", bank.label()))
                        .clicked()
                        && audio.patch_bank != bank
                    {
                        audio.patch_bank = bank;
                        audio.patch_folders.clear();
                    }
                }

                // 2. Folders in the selected bank; any number may be selected.
                columns[1].set_width(columns[1].available_width());
                micro_label(&mut columns[1], "Folders", palette.text_4);
                if widgets::chip(&mut columns[1], audio.patch_folders.is_empty(), "All").clicked() {
                    audio.patch_folders.clear();
                }
                for (folder, count) in bank_folders(&catalogue, audio.patch_bank) {
                    let selected = audio.patch_folders.iter().any(|name| name == &folder);
                    if widgets::chip(&mut columns[1], selected, &format!("{folder} ({count})")).clicked() {
                        if let Some(position) = audio.patch_folders.iter().position(|name| name == &folder) {
                            audio.patch_folders.remove(position);
                        } else {
                            audio.patch_folders.push(folder);
                        }
                    }
                }

                // 3. Patches matching the bank, folders and search.
                columns[2].set_width(columns[2].available_width());
                micro_label(&mut columns[2], "Patches", palette.text_4);
                let matches: Vec<&PatchEntry> = catalogue
                    .iter()
                    .filter(|entry| patch_in_bank(entry, audio.patch_bank))
                    .filter(|entry| {
                        audio.patch_folders.is_empty()
                            || audio
                                .patch_folders
                                .iter()
                                .any(|folder| folder.as_str() == patch_folder(entry, audio.patch_bank))
                    })
                    .filter(|entry| needle.is_empty() || entry.name.to_lowercase().contains(&needle))
                    .collect();
                if matches.is_empty() {
                    caption(&mut columns[2], "No patches match that search.");
                }
                egui::ScrollArea::vertical()
                    .id_salt("patch-browser-list")
                    .max_height((columns[2].available_height() - 10.0).max(120.0))
                    .show(&mut columns[2], |ui| {
                        for entry in matches {
                            let selected = audio.patch_name.trim() == entry.name;
                            ui.horizontal_wrapped(|ui| {
                                if widgets::chip(ui, selected, &entry.name).clicked() {
                                    actions.push(Action::AudioPatchLoad {
                                        name: entry.name.clone(),
                                    });
                                }
                                if widgets::button_with(ui, ButtonKind::Ghost, None, "Delete", true).clicked()
                                {
                                    actions.push(Action::AudioPatchDelete {
                                        name: entry.name.clone(),
                                    });
                                }
                            });
                        }
                    });

                // 4. Info for the currently loaded patch.
                columns[3].set_width(columns[3].available_width());
                micro_label(&mut columns[3], "Patch info", palette.text_4);
                if let Some(entry) = catalogue
                    .iter()
                    .find(|entry| entry.name.trim() == audio.patch_name.trim())
                {
                    caption(&mut columns[3], &entry.name);
                    caption(
                        &mut columns[3],
                        match (entry.factory, entry.user) {
                            (true, true) => "Factory + user copy",
                            (true, false) => "Factory bank (read-only)",
                            (false, true) => "User bank",
                            (false, false) => "Unlisted",
                        },
                    );
                    caption(
                        &mut columns[3],
                        &format!("Folder: {}", patch_folder(entry, audio.patch_bank)),
                    );
                    let field_width = (columns[3].available_width() - 8.0).max(90.0);
                    columns[3].label(RichText::new("Save folder").size(9.0).color(palette.text_3));
                    columns[3].add(
                        egui::TextEdit::singleline(&mut audio.patch_folder)
                            .hint_text("Saved")
                            .desired_width(field_width)
                            .font(egui::FontId::proportional(11.0)),
                    );
                    columns[3].label(RichText::new("Author").size(9.0).color(palette.text_3));
                    columns[3].add(
                        egui::TextEdit::singleline(&mut audio.patch_author)
                            .hint_text("not stored")
                            .desired_width(field_width)
                            .font(egui::FontId::proportional(11.0)),
                    );
                    columns[3].label(RichText::new("License").size(9.0).color(palette.text_3));
                    columns[3].add(
                        egui::TextEdit::singleline(&mut audio.patch_license)
                            .hint_text("not stored")
                            .desired_width(field_width)
                            .font(egui::FontId::proportional(11.0)),
                    );
                } else {
                    caption(
                        &mut columns[3],
                        "Load or save a patch to see its bank and folder.",
                    );
                }
            });
        },
    );
    if shown.closed {
        audio.patch_browser_open = false;
    }
}

fn helm_safe_stem(name: &str) -> String {
    let mut stem = String::new();
    for character in name.trim().chars() {
        if character.is_alphanumeric() || matches!(character, ' ' | '-' | '_') {
            stem.push(character);
        } else {
            stem.push('_');
        }
    }
    let stem = stem.trim();
    if stem.is_empty() {
        "patch".to_owned()
    } else {
        stem.to_owned()
    }
}

fn helm_default_path(audio: &AudioUi, kind: HelmIoKind) -> String {
    let file = match kind {
        HelmIoKind::ImportPatch => "patch.helm".to_owned(),
        HelmIoKind::ExportPatch => format!("{}.helm", helm_safe_stem(&audio.patch_name)),
        HelmIoKind::ImportBank | HelmIoKind::ExportBank => "user.helmbank".to_owned(),
    };
    let dir = audio.helm_io_dir.trim();
    if dir.is_empty() {
        file
    } else {
        std::path::Path::new(dir).join(file).display().to_string()
    }
}

/// The WAV destination beside the Helm exchange files: downloads, or the data folder.
fn wav_export_path(audio: &AudioUi, stem: &str) -> String {
    let file = format!("{stem}.wav");
    let dir = audio.helm_io_dir.trim();
    if dir.is_empty() {
        file
    } else {
        std::path::Path::new(dir).join(file).display().to_string()
    }
}

fn open_helm_io(audio: &mut AudioUi, kind: HelmIoKind) {
    let path = helm_default_path(audio, kind);
    audio.helm_io = Some(HelmIo { kind, path });
    audio.patch_browser_open = false;
}

fn synth_helm_io(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>) {
    let Some(io) = audio.helm_io.clone() else {
        return;
    };
    let (title, description, action_label) = match io.kind {
        HelmIoKind::ImportPatch => (
            "Import Helm patch",
            "Load a .helm document into the Synth controls. Save the patch to keep it in the user bank.",
            "Import",
        ),
        HelmIoKind::ExportPatch => (
            "Export Helm patch",
            "Write the current Synth patch as a .helm document.",
            "Export",
        ),
        HelmIoKind::ImportBank => (
            "Import Helm bank",
            "Merge every .helm document in a .helmbank ZIP into the user bank, preserving its folder paths.",
            "Import",
        ),
        HelmIoKind::ExportBank => (
            "Export Helm bank",
            "Write the user bank as a .helmbank ZIP, preserving its folder hierarchy.",
            "Export",
        ),
    };
    let labels = vn_ui::labels::Labels::ENGLISH;
    let mut path = io.path.clone();
    let mut submit = false;
    let mut cancel = false;
    let mut error: Option<&'static str> = None;
    let shown = vn_ui::modal::show_with(
        ui.ctx(),
        "audio-helm-io",
        title,
        vn_ui::modal::Size::fixed(560.0, 210.0),
        &labels,
        |ui| {
            caption(ui, description);
            ui.add_space(4.0);
            ui.add(
                egui::TextEdit::singleline(&mut path)
                    .hint_text("file path")
                    .desired_width(ui.available_width())
                    .font(egui::FontId::proportional(12.0)),
            );
            caption(ui, "Relative paths resolve under your home folder.");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, action_label).clicked() {
                    if path.trim().is_empty() {
                        error = Some("Enter a file path.");
                    } else {
                        submit = true;
                    }
                }
                if widgets::button(ui, "Cancel").clicked() {
                    cancel = true;
                }
            });
            if let Some(message) = error {
                caption(ui, message);
            }
        },
    );
    if let Some(state) = audio.helm_io.as_mut() {
        state.path = path.clone();
    }
    if shown.closed || cancel {
        audio.helm_io = None;
        return;
    }
    if submit {
        let path = path.trim().to_owned();
        actions.push(match io.kind {
            HelmIoKind::ImportPatch => Action::AudioHelmPatchImport { path },
            HelmIoKind::ExportPatch => Action::AudioHelmPatchExport { path },
            HelmIoKind::ImportBank => Action::AudioHelmBankImport { path },
            HelmIoKind::ExportBank => Action::AudioHelmBankExport { path },
        });
        audio.helm_io = None;
    }
}

/// Helm's Info panel: global audio, MIDI and presentation settings.
fn synth_info_panel(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>) {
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

fn synth_oscillators_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_card_focus(ui, synth.focus_stage == SignalStage::Osc, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(
            ui,
            "Oscillators",
            "2 osc · unison · cross mod",
            "Cross mod phase-modulates both directions; sync, pulse width and saturation are \
             shared by both oscillators. Levels and the sub/noise mix live in Sub · Mixer; \
             feedback has its own card.",
        );
        let width = ui.available_width();
        let primary = OscWaveform::from_code(synth.osc.waveform).unwrap_or(OscWaveform::Sine);
        let secondary = OscWaveform::from_code(synth.osc.b_waveform).unwrap_or(OscWaveform::Sine);
        let pulse_width = synth.osc.pulse_width;
        let gap = 6.0;
        if width >= 260.0 {
            let mod_width = 42.0_f32;
            let wave_width = ((width - mod_width - gap * 2.0) / 2.0).max(40.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.allocate_ui_with_layout(
                    egui::Vec2::new(wave_width, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(wave_width);
                        oscillator_wave_view(ui, primary, pulse_width, 0);
                    },
                );
                ui.allocate_ui_with_layout(
                    egui::Vec2::new(mod_width, 0.0),
                    egui::Layout::top_down(egui::Align::Center),
                    |ui| {
                        ui.set_width(mod_width);
                        *changed |= parameter_knob_width(
                            ui,
                            OSC_PARAMETERS,
                            OSC_FM_AMOUNT,
                            &mut synth.osc.fm_amount,
                            42.0,
                        );
                    },
                );
                ui.allocate_ui_with_layout(
                    egui::Vec2::new(wave_width, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(wave_width);
                        oscillator_wave_view(ui, secondary, pulse_width, 1);
                    },
                );
            });
        } else {
            oscillator_wave_view(ui, primary, pulse_width, 0);
            ui.horizontal(|ui| {
                *changed |=
                    parameter_knob_width(ui, OSC_PARAMETERS, OSC_FM_AMOUNT, &mut synth.osc.fm_amount, 70.0);
            });
            oscillator_wave_view(ui, secondary, pulse_width, 1);
        }
        ui.add_space(2.0);
        let column_width = ((width - 6.0) / 2.0).max(90.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.allocate_ui_with_layout(
                egui::Vec2::new(column_width, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(column_width);
                    ui.spacing_mut().item_spacing.x = 0.0;
                    synth_oscillator_column(ui, synth, changed, false);
                },
            );
            ui.allocate_ui_with_layout(
                egui::Vec2::new(column_width, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(column_width);
                    ui.spacing_mut().item_spacing.x = 0.0;
                    synth_oscillator_column(ui, synth, changed, true);
                },
            );
        });
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            *changed |= parameter_knob(ui, OSC_PARAMETERS, OSC_SPREAD, &mut synth.osc.spread);
            *changed |= parameter_knob(ui, OSC_PARAMETERS, OSC_B_SPREAD, &mut synth.osc.b_spread);
            let sync = synth.osc.sync;
            if widgets::switch(ui, sync, "Sync") {
                synth.osc.sync = !sync;
                *changed = true;
            }
            let menu = compact_menu_button(ui, "…", |ui| {
                ui.set_min_width(180.0);
                *changed |= parameter_knob(ui, OSC_PARAMETERS, OSC_PULSE_WIDTH, &mut synth.osc.pulse_width);
                *changed |= parameter_knob(ui, OSC_PARAMETERS, OSC_SATURATION, &mut synth.osc.saturation);
                *changed |= parameter_knob(ui, OSC_PARAMETERS, OSC_B_RATIO, &mut synth.osc.b_ratio);
            });
            menu.response
                .on_hover_text("Pulse width, saturation and OSC 2 ratio");
        });
    });
}

fn synth_oscillator_column(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool, second: bool) {
    let selector_width = (ui.available_width() - 80.0).max(80.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        *changed |= parameter_cycler_width(
            ui,
            OSC_PARAMETERS,
            if second { OSC_B_WAVEFORM } else { OSC_WAVEFORM },
            if second {
                &mut synth.osc.b_waveform
            } else {
                &mut synth.osc.waveform
            },
            if second { "synth-b-wave" } else { "synth-osc-wave" },
            selector_width,
        );
        let harmonize = if second {
            synth.osc.b_harmonize
        } else {
            synth.osc.a_harmonize
        };
        if widgets::switch(ui, harmonize, "Harmonize") {
            if second {
                synth.osc.b_harmonize = !harmonize;
            } else {
                synth.osc.a_harmonize = !harmonize;
            }
            *changed = true;
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if second {
            for (id, value) in [
                (OSC_B_TRANSPOSE, &mut synth.osc.b_transpose),
                (OSC_B_TUNE, &mut synth.osc.b_tune),
                (OSC_B_UNISON, &mut synth.osc.b_unison),
                (OSC_B_DETUNE, &mut synth.osc.b_detune),
            ] {
                *changed |= parameter_knob_narrow(
                    ui,
                    OSC_PARAMETERS,
                    id,
                    value,
                    modulation_target_for(OSC_PARAMETERS, id),
                    41.0,
                );
            }
        } else {
            for (id, value) in [
                (OSC_TRANSPOSE, &mut synth.osc.a_transpose),
                (OSC_TUNE, &mut synth.osc.a_tune),
                (OSC_UNISON, &mut synth.osc.unison),
                (OSC_DETUNE, &mut synth.osc.detune),
            ] {
                *changed |= parameter_knob_narrow(
                    ui,
                    OSC_PARAMETERS,
                    id,
                    value,
                    modulation_target_for(OSC_PARAMETERS, id),
                    41.0,
                );
            }
        }
    });
}

fn synth_sub_mixer_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_card_focus(ui, synth.focus_stage == SignalStage::Mix, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(
            ui,
            "Sub · Mixer",
            "sub oscillator",
            "Sub waveform, octave and shuffle shape the sub oscillator; the four mixer levels \
             are the oscillator stack's OSC 1, OSC 2, SUB and NOISE levels.",
        );
        let width = ui.available_width();
        if width < 250.0 {
            synth_sub_controls(ui, synth, changed);
            ui.add_space(4.0);
            synth_mixer_bars(ui, synth, changed);
        } else {
            let gap = 8.0;
            let left = (width - gap) * 1.1 / 2.0;
            let right = width - gap - left;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.allocate_ui_with_layout(
                    egui::Vec2::new(left, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(left);
                        synth_sub_controls(ui, synth, changed);
                    },
                );
                ui.allocate_ui_with_layout(
                    egui::Vec2::new(right, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(right);
                        synth_mixer_bars(ui, synth, changed);
                    },
                );
            });
        }
    });
}

fn synth_sub_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_card_focus(ui, synth.focus_stage == SignalStage::Mix, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(
            ui,
            "Sub",
            "sub oscillator",
            "Sub waveform, octave and shuffle shape the sub oscillator beneath the two main \
             oscillators.",
        );
        synth_sub_controls(ui, synth, changed);
    });
}

fn synth_mixer_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_card_focus(ui, synth.focus_stage == SignalStage::Mix, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(
            ui,
            "Mixer",
            "oscillator levels",
            "The four mixer levels are the oscillator stack's OSC 1, OSC 2, SUB and NOISE \
             levels.",
        );
        synth_mixer_bars(ui, synth, changed);
    });
}

fn synth_sub_controls(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    let palette = theme::palette(ui.ctx());
    ui.horizontal(|ui| {
        micro_label(ui, "SUB", palette.text_3);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            *changed |= parameter_cycler_width(
                ui,
                OSC_PARAMETERS,
                OSC_SUB_WAVEFORM,
                &mut synth.osc.sub_waveform,
                "synth-sub-wave",
                120.0,
            );
        });
    });
    ui.horizontal_wrapped(|ui| {
        *changed |= parameter_choice(
            ui,
            OSC_PARAMETERS,
            OSC_SUB_OCTAVE,
            &mut synth.osc.sub_octave,
            "synth-sub-octave",
        );
        *changed |= parameter_knob(ui, OSC_PARAMETERS, OSC_SUB_SHUFFLE, &mut synth.osc.sub_shuffle);
    });
}

fn synth_mixer_bars(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    let width = ui.available_width();
    let width = if width.is_finite() { width } else { 138.0 };
    let gap = if width >= 140.0 { 6.0 } else { 2.0 };
    let bar_width = ((width - 3.0 * gap) / 4.0).clamp(24.0, 30.0);
    // The four 30 px bars are 138 px with their gaps. Tighten the gaps, then the bars toward
    // the 24 px hit target, and only then let the wrapped row stack them.
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        *changed |= parameter_level_bar(
            ui,
            OSC_PARAMETERS,
            OSC_LEVEL,
            &mut synth.osc.level,
            "OSC1",
            bar_width,
        );
        *changed |= parameter_level_bar(
            ui,
            OSC_PARAMETERS,
            OSC_B_LEVEL,
            &mut synth.osc.b_level,
            "OSC2",
            bar_width,
        );
        *changed |= parameter_level_bar(
            ui,
            OSC_PARAMETERS,
            OSC_SUB_LEVEL,
            &mut synth.osc.sub_level,
            "SUB",
            bar_width,
        );
        *changed |= parameter_level_bar(
            ui,
            OSC_PARAMETERS,
            OSC_NOISE_LEVEL,
            &mut synth.osc.noise_level,
            "NOISE",
            bar_width,
        );
    });
}

fn synth_feedback_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_card_focus(ui, synth.focus_stage == SignalStage::Mix, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(
            ui,
            "Feedback",
            "oscillator feedback",
            "Feedback is the Helm-style one-period loop; transpose and tune move the loop's \
             delay pitch around the played note.",
        );
        ui.horizontal_wrapped(|ui| {
            *changed |= parameter_knob(ui, OSC_PARAMETERS, OSC_FEEDBACK, &mut synth.osc.feedback);
            *changed |= parameter_knob(
                ui,
                OSC_PARAMETERS,
                OSC_FEEDBACK_TRANSPOSE,
                &mut synth.osc.feedback_transpose,
            );
            *changed |= parameter_knob(
                ui,
                OSC_PARAMETERS,
                OSC_FEEDBACK_TUNE,
                &mut synth.osc.feedback_tune,
            );
        });
    });
}

fn synth_envelope_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    let focused = synth.focus_stage == SignalStage::Amp;
    synth_envelope_panel(
        ui,
        EnvelopeFamily::Amplitude,
        "Amplitude envelope",
        "ADSR",
        "Each voice has its own amplitude envelope; the allocator's gate events open and \
         release it. Drag the handles for attack, decay, sustain and release; delay, hold and \
         curve are live targets alongside the ADSR times. Velocity and the modulation envelope \
         can drive the amplitude-envelope time rows.",
        &mut synth.envelope,
        changed,
        focused,
    );
}

fn synth_filter_envelope_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_envelope_panel(
        ui,
        EnvelopeFamily::Filter,
        "Filter envelope",
        "ADSR",
        "A second gated envelope per voice feeds the filter's dedicated envelope input. It is \
         not in the route list by default; add a Filter env → Cutoff route, or set Env depth on \
         the filter card, to hear it in the cutoff.",
        &mut synth.filter_envelope,
        changed,
        false,
    );
}

/// The Helm-shaped-wide envelope module: a large graph at left and the A/D/S/R knobs in a 2x2
/// cluster at right. A narrow slot keeps the graph above the full knob row.
fn synth_envelope_panel(
    ui: &mut Ui,
    family: EnvelopeFamily,
    title: &str,
    meta: &str,
    info: &str,
    envelope: &mut EnvelopeControls,
    changed: &mut bool,
    focused: bool,
) {
    synth_card_focus(ui, focused, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(ui, title, meta, info);
        if ui.available_width() >= 300.0 {
            let graph_width = 132.0;
            let gap = 8.0;
            let controls_width = (ui.available_width() - graph_width - gap).max(120.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.allocate_ui_with_layout(
                    egui::Vec2::new(graph_width, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(graph_width);
                        *changed |= envelope_editor_sized(ui, envelope, 62.0);
                    },
                );
                ui.allocate_ui_with_layout(
                    egui::Vec2::new(controls_width, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(controls_width);
                        envelope_bar_controls(ui, family, envelope, changed);
                    },
                );
            });
        } else {
            *changed |= envelope_editor_sized(ui, envelope, 62.0);
            envelope_bar_controls(ui, family, envelope, changed);
        }
    });
}

fn envelope_bar_controls(
    ui: &mut Ui,
    family: EnvelopeFamily,
    envelope: &mut EnvelopeControls,
    changed: &mut bool,
) {
    let width = ui.available_width();
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        *changed |= parameter_envelope_bar(ui, family, ATTACK, &mut envelope.attack_ms, width);
        *changed |= parameter_envelope_bar(ui, family, DECAY, &mut envelope.decay_ms, width);
        *changed |= parameter_envelope_bar(ui, family, SUSTAIN, &mut envelope.sustain_percent, width);
        *changed |= parameter_envelope_bar(ui, family, RELEASE, &mut envelope.release_ms, width);
    });
    envelope_extra_menu(ui, family, envelope, changed);
}

fn envelope_editor_sized(ui: &mut Ui, envelope: &mut EnvelopeControls, height: f32) -> bool {
    let before = (
        envelope.attack_ms,
        envelope.decay_ms,
        envelope.sustain_percent,
        envelope.release_ms,
    );
    EnvelopeEditor::new(
        &mut envelope.attack_ms,
        &mut envelope.decay_ms,
        &mut envelope.sustain_percent,
        &mut envelope.release_ms,
    )
    .height(height)
    .show(ui);
    before
        != (
            envelope.attack_ms,
            envelope.decay_ms,
            envelope.sustain_percent,
            envelope.release_ms,
        )
}

fn synth_mod_envelope_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_envelope_panel(
        ui,
        EnvelopeFamily::Modulation,
        "Modulation envelope",
        "free source",
        "The third envelope is a free modulation source. Add Mod env → Cutoff or Mod env → Amp \
         decay routes in the matrix to use it.",
        &mut synth.mod_envelope,
        changed,
        false,
    );
}

fn synth_filter_card(ui: &mut Ui, audio: &mut AudioUi, sample_rate: u32, changed: &mut bool) {
    synth_card_focus(ui, audio.synth.focus_stage == SignalStage::Filter, |ui| {
        ui.set_width(ui.available_width());
        let powered = audio.filter_type != 0.0;
        let filter_meta = match (
            descriptor(Filter::PARAMETERS, FILTER_TYPE),
            descriptor(Filter::PARAMETERS, FILTER_FORM),
        ) {
            (Some(filter_type), Some(filter_form)) => format!(
                "{} · {}",
                parameter_value_text(filter_type, audio.filter_type),
                parameter_value_text(filter_form, audio.filter_form)
            ),
            _ => "per voice".to_owned(),
        };
        let toggled = card_header_info_power(
            ui,
            "Filter",
            &filter_meta,
            "The Synth graph has a filter in every voice. Choose the response and whether it is \
             a 1-pole or biquad form, then set cutoff, Q, drive, keytrack, blend, shelf gain and \
             the DC blocker inline. The power button in the header turns the filter off and \
             restores the last response. Env depth is the dedicated filter envelope amount in \
             semitones. The prepared-node swap controls belong to the older Signal view, which is \
             not offered here for now.",
            powered,
        );
        if toggled && audio.toggle_filter_power() {
            *changed = true;
        }
        FilterResponseView::new(
            audio.filter_type,
            audio.filter_form,
            audio.filter_cutoff_hz,
            audio.filter_q,
            f64::from(sample_rate),
        )
        .blend(audio.filter_blend)
        .shelf_gain_db(audio.filter_shelf_gain)
        .height(68.0)
        .show(ui);
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (id, value) in [
                (CUTOFF, &mut audio.filter_cutoff_hz),
                (Q, &mut audio.filter_q),
                (FILTER_DRIVE, &mut audio.filter_drive),
                (FILTER_KEYTRACK, &mut audio.filter_keytrack),
                (FILTER_BLEND, &mut audio.filter_blend),
                (FILTER_ENV_DEPTH, &mut audio.filter_env_depth),
                (FILTER_SHELF_GAIN, &mut audio.filter_shelf_gain),
            ] {
                *changed |= parameter_knob_narrow(
                    ui,
                    Filter::PARAMETERS,
                    id,
                    value,
                    modulation_target_for(Filter::PARAMETERS, id),
                    44.0,
                );
            }
        });
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            if let Some(description) = descriptor(Filter::PARAMETERS, FILTER_TYPE)
                && ParameterSelector::from_descriptor(
                    description,
                    &mut audio.filter_type,
                    "synth-filter-type",
                )
                .width(100.0)
                .show(ui)
            {
                *changed = true;
                if audio.filter_type > 0.0 {
                    audio.filter_power_previous = audio.filter_type;
                }
            }
            if let Some(description) = descriptor(Filter::PARAMETERS, FILTER_FORM) {
                *changed |= ParameterSelector::from_descriptor(
                    description,
                    &mut audio.filter_form,
                    "synth-filter-form",
                )
                .width(86.0)
                .show(ui);
            }
            let dc = audio.dc_enabled;
            if widgets::switch(ui, dc, "DC blocker") {
                audio.dc_enabled = !dc;
                *changed = true;
            }
        });
    });
}

fn synth_lfo_card_single(ui: &mut Ui, synth: &mut SynthUi, index: usize, changed: &mut bool) {
    let title = match index {
        0 => "Mono LFO 1",
        1 => "Mono LFO 2",
        _ => "Poly LFO",
    };
    let meta = if index + 1 == synth.lfos.len() {
        "per voice"
    } else {
        "shared"
    };
    let info = if index < SYNTH_SHARED_LFOS {
        "A shared mono LFO runs before the voices; it can run free or sync to the shared BPM and \
         choose Free, Retrigger or Sync to playhead. The depth control sets how much reaches its \
         routes."
    } else {
        "The polyphonic LFO restarts inside each voice on note-on; it can run free or sync to the \
         shared BPM. The depth control sets how much reaches its routes."
    };
    let tempo_bpm = synth.tempo_bpm;
    synth_card(ui, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(ui, title, meta, info);
        let sync_options = tempo_sync_options();
        let divisions = division_options();
        let retriggers = retrigger_options();
        let context = LfoCardContext {
            tempo_bpm,
            sync_options: &sync_options,
            divisions: &divisions,
            retriggers: &retriggers,
        };
        let Some(lfo) = synth.lfos.get_mut(index) else {
            return;
        };
        synth_lfo_controls(ui, index, lfo, &context, changed);
    });
}

struct LfoCardContext<'a> {
    tempo_bpm: f64,
    sync_options: &'a [(f64, String)],
    divisions: &'a [(f64, String)],
    retriggers: &'a [(f64, String)],
}

fn synth_lfo_controls(
    ui: &mut Ui,
    index: usize,
    lfo: &mut LfoControls,
    context: &LfoCardContext<'_>,
    changed: &mut bool,
) {
    let palette = theme::palette(ui.ctx());
    let (rate_target, depth_target) = match index {
        0 => (
            ModulationTarget::MonoLfo1Frequency,
            ModulationTarget::MonoLfo1Amplitude,
        ),
        1 => (
            ModulationTarget::MonoLfo2Frequency,
            ModulationTarget::MonoLfo2Amplitude,
        ),
        _ => (
            ModulationTarget::PolyLfoFrequency,
            ModulationTarget::PolyLfoAmplitude,
        ),
    };
    let waveform = LfoWaveform::from_code(lfo.waveform).unwrap_or(LfoWaveform::Sine);
    LfoView::new(waveform)
        .cycles(2)
        .depth_percent(lfo.depth_percent)
        .height(28.0)
        .show(ui);
    let selector_width = (ui.available_width() - 145.0).max(64.0);
    let sync = TempoSync::from_code(lfo.sync).unwrap_or(TempoSync::Seconds);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        *changed |= parameter_cycler_width(
            ui,
            LFO_PARAMETERS,
            LFO_WAVEFORM,
            &mut lfo.waveform,
            &format!("synth-lfo-wave-{index}"),
            selector_width,
        );
        if sync.is_synced() {
            *changed |= compact_dropdown(
                ui,
                format!("synth-lfo-division-{index}"),
                &mut lfo.tempo,
                context.divisions,
                48.0,
            );
        } else {
            *changed |= parameter_knob_narrow(
                ui,
                LFO_PARAMETERS,
                LFO_RATE,
                &mut lfo.rate_hz,
                Some(rate_target),
                35.0,
            );
        }
        *changed |= parameter_knob_narrow(
            ui,
            LFO_PARAMETERS,
            LFO_DEPTH,
            &mut lfo.depth_percent,
            Some(depth_target),
            35.0,
        );
        *changed |= parameter_knob_narrow(ui, LFO_PARAMETERS, LFO_PHASE, &mut lfo.phase_percent, None, 35.0);
        let menu = compact_menu_button(ui, "…", |ui| {
            ui.set_min_width(180.0);
            ui.horizontal(|ui| {
                micro_label(ui, "sync", palette.text_4);
                *changed |= compact_dropdown(
                    ui,
                    format!("synth-lfo-sync-{index}"),
                    &mut lfo.sync,
                    context.sync_options,
                    84.0,
                );
                let sync = TempoSync::from_code(lfo.sync).unwrap_or(TempoSync::Seconds);
                if sync.is_synced() {
                    *changed |= compact_dropdown(
                        ui,
                        format!("synth-lfo-menu-division-{index}"),
                        &mut lfo.tempo,
                        context.divisions,
                        64.0,
                    );
                }
            });
            if index < SYNTH_SHARED_LFOS {
                ui.horizontal(|ui| {
                    micro_label(ui, "trigger", palette.text_4);
                    *changed |= compact_dropdown(
                        ui,
                        format!("synth-lfo-retrigger-{index}"),
                        &mut lfo.retrigger,
                        context.retriggers,
                        108.0,
                    );
                });
            }
            let sync = TempoSync::from_code(lfo.sync).unwrap_or(TempoSync::Seconds);
            if sync.is_synced() {
                let hz = synced_hz(
                    context.tempo_bpm,
                    lfo.tempo.round().clamp(0.0, 11.0) as usize,
                    sync,
                );
                caption(ui, &format!("{hz:.2} Hz"));
            }
        });
        menu.response.on_hover_text("Sync, trigger and tempo division");
    });
}

fn synth_step_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_card(ui, |ui| {
        ui.set_width(ui.available_width());
        let palette = theme::palette(ui.ctx());
        let sync_options = tempo_sync_options();
        let divisions = division_options();
        let retriggers = retrigger_options();
        let sync = TempoSync::from_code(synth.step.sync).unwrap_or(TempoSync::Seconds);
        let steps = synth.step.num_steps.round().clamp(1.0, 32.0) as usize;
        let division = if sync.is_synced() {
            divisions
                .iter()
                .find(|(value, _)| (*value - synth.step.tempo.round()).abs() < 1e-9)
                .map_or_else(|| format!("{:.0}", synth.step.tempo), |(_, label)| label.clone())
        } else {
            "free".to_owned()
        };
        card_header_info(
            ui,
            "Step sequencer",
            &format!("{steps} steps · {division}"),
            "Click or drag the bars to edit a signed step. The smoothed sequence is a route \
             source; add a Step seq → Cutoff route to use it. Retrigger resets on a note; Sync to \
             playhead aligns the next reset to the shared tempo grid.",
        );
        let playhead = synth
            .step_position
            .as_ref()
            .and_then(StepPositionReadback::position)
            .unwrap_or(0);
        *changed |= StepSequencerEditor::new(&mut synth.step.pattern[..steps])
            .playhead(playhead)
            .height(28.0)
            .show(ui);
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            *changed |= parameter_knob_narrow(
                ui,
                STEP_SEQUENCER_PARAMETERS,
                STEP_NUM_STEPS,
                &mut synth.step.num_steps,
                None,
                44.0,
            );
            let sync = TempoSync::from_code(synth.step.sync).unwrap_or(TempoSync::Seconds);
            if sync.is_synced() {
                let division_label = divisions
                    .iter()
                    .find(|(value, _)| (*value - synth.step.tempo.round()).abs() < 1e-9)
                    .map_or_else(|| format!("{:.0}", synth.step.tempo), |(_, label)| label.clone());
                *changed |= Knob::new("Rate", &mut synth.step.tempo, 0.0, 11.0)
                    .decimals(0)
                    .small()
                    .width(44.0)
                    .display_value(&division_label)
                    .show(ui);
            } else {
                *changed |= Knob::new("Rate", &mut synth.step.free_hz, 0.5, 20.0)
                    .unit("Hz")
                    .decimals(2)
                    .logarithmic(true)
                    .small()
                    .width(44.0)
                    .show(ui);
            }
            *changed |= parameter_knob_narrow(
                ui,
                STEP_SEQUENCER_PARAMETERS,
                STEP_SMOOTHING_MS,
                &mut synth.step.smoothing_ms,
                None,
                44.0,
            );
            let menu = compact_menu_button(ui, "…", |ui| {
                ui.set_min_width(200.0);
                ui.horizontal(|ui| {
                    micro_label(ui, "sync", palette.text_4);
                    *changed |=
                        compact_dropdown(ui, "synth-step-sync", &mut synth.step.sync, &sync_options, 86.0);
                });
                ui.horizontal(|ui| {
                    micro_label(ui, "trigger", palette.text_4);
                    *changed |= compact_dropdown(
                        ui,
                        "synth-step-retrigger",
                        &mut synth.step.retrigger,
                        &retriggers,
                        108.0,
                    );
                });
                let sync = TempoSync::from_code(synth.step.sync).unwrap_or(TempoSync::Seconds);
                if sync.is_synced() {
                    caption(
                        ui,
                        &format!(
                            "Division {:.0} uses {:.0} BPM.",
                            synth.step.tempo, synth.tempo_bpm
                        ),
                    );
                }
            });
            menu.response.on_hover_text("Sync, rate and trigger");
        });
    });
}

fn arp_pattern_label(pattern: ArpPattern) -> &'static str {
    match pattern {
        ArpPattern::Up => "Up",
        ArpPattern::Down => "Down",
        ArpPattern::UpDown => "Up-down",
        ArpPattern::AsPlayed => "As played",
        ArpPattern::Random => "Random",
    }
}

fn tempo_sync_options() -> Vec<(f64, String)> {
    TempoSync::ALL
        .iter()
        .map(|sync| (sync.code(), sync.label().to_owned()))
        .collect()
}

fn division_options() -> Vec<(f64, String)> {
    SYNC_DIVISION_LABELS
        .iter()
        .enumerate()
        .map(|(index, label)| (index as f64, (*label).to_owned()))
        .collect()
}

fn retrigger_options() -> Vec<(f64, String)> {
    [
        (0.0, "Free".to_owned()),
        (1.0, "Retrigger".to_owned()),
        (2.0, "Sync to playhead".to_owned()),
    ]
    .to_vec()
}

fn portamento_label(code: f64) -> &'static str {
    match PortamentoType::from_code(code) {
        Some(PortamentoType::Off) => "Off",
        Some(PortamentoType::Auto) => "Auto",
        Some(PortamentoType::On) => "On",
        None => "Off",
    }
}

fn portamento_options() -> Vec<(f64, String)> {
    PortamentoType::ALL
        .iter()
        .map(|kind| (kind.code(), portamento_label(kind.code()).to_owned()))
        .collect()
}

/// The mod buttons and source meters: a display name and its readback slot.
const MOD_SOURCES: [(&str, usize); 15] = [
    ("Mod wheel", MODULATION_SOURCE_MOD_WHEEL),
    ("Pitch wheel", MODULATION_SOURCE_PITCH_WHEEL),
    ("Random", MODULATION_SOURCE_RANDOM),
    ("Aftertouch", MODULATION_SOURCE_AFTERTOUCH),
    ("Note", MODULATION_SOURCE_KEY),
    ("Velocity", MODULATION_SOURCE_VELOCITY),
    ("Gate", MODULATION_SOURCE_GATE),
    ("LFO 1", MODULATION_SOURCE_LFO_1),
    ("LFO 2", MODULATION_SOURCE_LFO_2),
    ("Poly LFO", MODULATION_SOURCE_POLY_LFO),
    ("Filter env", MODULATION_SOURCE_FILTER_ENVELOPE),
    ("Mod env", MODULATION_SOURCE_MODULATION_ENVELOPE),
    ("Amp env", MODULATION_SOURCE_AMPLITUDE_ENVELOPE),
    ("Step seq", MODULATION_SOURCE_STEP_SEQUENCER),
    ("Timbre", MODULATION_SOURCE_TIMBRE),
];

/// A compact, themed `…` menu trigger for dense card rows.
///
/// The button padding and minimum height follow the glyph instead of egui's default frame, and
/// the menu surface/hover colours come from the suite palette.
fn compact_menu_button<R>(
    ui: &mut Ui,
    label: &str,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<Option<R>> {
    let palette = theme::palette(ui.ctx());
    let text = RichText::new(label).size(9.0).color(palette.text_3);
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = egui::Vec2::new(1.0, 0.0);
        ui.spacing_mut().interact_size.y = 18.0;
        widgets::menu_button_sized(ui, text, egui::Vec2::new(24.0, 18.0), add_contents)
    })
    .inner
}

fn mod_source_parts(label: &str) -> (&str, &str) {
    match label {
        "LFO 1" => ("LFO", "1"),
        "LFO 2" => ("LFO", "2"),
        "Poly LFO" => ("POLY", "LFO"),
        "Filter env" => ("FILTER", "ENV"),
        "Mod env" => ("MOD", "ENV"),
        "Amp env" => ("AMP", "ENV"),
        "Aftertouch" => ("AFTER", "TOUCH"),
        "Pitch wheel" => ("PITCH", "WHEEL"),
        "Mod wheel" => ("MOD", "WHEEL"),
        "Step seq" => ("STEP", "SEQ"),
        _ => (label, ""),
    }
}

fn route_source_label(route: &SynthRoute) -> &str {
    route
        .source_enum()
        .map_or(route.source.as_str(), |source| source.label())
}

fn route_target_label(route: &SynthRoute) -> &str {
    route
        .target_enum()
        .map_or(route.target.as_str(), |target| target.label())
}

fn route_source_options_for_target(target: Option<ModulationTarget>) -> Vec<(String, String)> {
    let shared = target.is_some_and(|target| target.kind() == ModulationTargetKind::Shared);
    ModulationSource::ALL
        .iter()
        .filter(|source| !shared || source.kind() == ModulationSourceKind::Mono)
        .map(|source| (source.key().to_owned(), source.label().to_owned()))
        .collect()
}

fn route_target_options(source: Option<ModulationSource>) -> Vec<(String, String)> {
    let monophonic = source.is_none_or(|source| source.kind() == ModulationSourceKind::Mono);
    ModulationTarget::ALL
        .iter()
        .filter(|target| monophonic || target.kind() == ModulationTargetKind::Voice)
        .map(|target| (target.key().to_owned(), target.label().to_owned()))
        .collect()
}

fn route_depth_scale(route: &SynthRoute) -> Option<String> {
    let target = route.target_enum()?;
    let unit = if target.unit().is_empty() {
        "gain"
    } else {
        target.unit()
    };
    let full_scale = target.full_scale();
    let number = if (full_scale - full_scale.round()).abs() < 1e-9 {
        format!("{full_scale:.0}")
    } else if full_scale.abs() < 10.0 {
        format!("{full_scale:.2}")
    } else {
        format!("{full_scale:.1}")
    };
    Some(format!("±{number} {unit}"))
}

fn route_features() -> RouteFeatures {
    RouteFeatures {
        shared_lfos: SYNTH_SHARED_LFOS,
        filter_envelope: true,
        mod_envelope: true,
        poly_lfo: true,
        step_sequencer: true,
        effects: true,
    }
}

fn new_route_candidate(routes: &[SynthRoute]) -> Option<SynthRoute> {
    let mut existing = routes
        .iter()
        .map(SynthRoute::engine_route)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    let features = route_features();
    for source in ModulationSource::ALL {
        for target in ModulationTarget::ALL {
            existing.push(ModulationRoute {
                source,
                target,
                depth: 0.0,
            });
            let valid = validate_voice_routes(&existing, features).is_ok();
            existing.pop();
            if valid {
                return Some(SynthRoute::new(source, target, 0.0));
            }
        }
    }
    None
}

fn can_add_route(routes: &[SynthRoute], source: ModulationSource, target: ModulationTarget) -> bool {
    let Ok(existing) = routes
        .iter()
        .map(SynthRoute::engine_route)
        .collect::<Result<Vec<_>, _>>()
    else {
        return false;
    };
    let mut existing = existing;
    existing.push(ModulationRoute {
        source,
        target,
        depth: 0.0,
    });
    validate_voice_routes(&existing, route_features()).is_ok()
}

/// The depth a per-control connection starts at before the user drags it.
const MOD_CONNECT_DEPTH: f64 = 0.5;

fn modulation_source_label(label: &str) -> Option<ModulationSource> {
    ModulationSource::ALL
        .iter()
        .copied()
        .find(|source| source.label() == label)
}

/// Apply the modulation actions a per-control menu or modulation drag queued this frame.
///
/// The widget only names a source and target; this is where the page validates the route,
/// starts a connection at [`MOD_CONNECT_DEPTH`], adjusts an existing depth or removes a route.
/// A route-shape change rebuilds and installs the plan exactly as the matrix editor does, and
/// a depth-only change stays on the live parameter rail.
fn apply_modulation_menu_actions(ui: &Ui, audio: &mut AudioUi) -> bool {
    let actions = vn_ui::audio::take_modulation_menu_actions(ui.ctx());
    apply_modulation_actions(audio, actions)
}

/// Apply already-collected per-control modulation actions to the Synth routes.
fn apply_modulation_actions(audio: &mut AudioUi, actions: Vec<ModulationMenuAction>) -> bool {
    if actions.is_empty() {
        return false;
    }
    let mut routes = audio.synth.routes.clone();
    let mut structural = false;
    let mut depth_changed = false;
    let mut refusal = None;
    for action in actions {
        match action {
            ModulationMenuAction::Connect { target, source } => {
                let Some(source) = modulation_source_label(&source) else {
                    continue;
                };
                if routes
                    .iter()
                    .any(|route| route.source_enum() == Some(source) && route.target_enum() == Some(target))
                {
                    continue;
                }
                if routes.len() >= SYNTH_ROUTE_LIMIT || !can_add_route(&routes, source, target) {
                    refusal = Some(format!(
                        "cannot add a modulation route from {} to {}",
                        source.label(),
                        target.label()
                    ));
                    continue;
                }
                routes.push(SynthRoute::new(source, target, MOD_CONNECT_DEPTH));
                structural = true;
            }
            ModulationMenuAction::Disconnect { target, source } => {
                let Some(source) = modulation_source_label(&source) else {
                    continue;
                };
                let before = routes.len();
                routes.retain(|route| {
                    !(route.source_enum() == Some(source) && route.target_enum() == Some(target))
                });
                if routes.len() != before {
                    structural = true;
                }
            }
            ModulationMenuAction::DisconnectAll { target } => {
                let before = routes.len();
                routes.retain(|route| route.target_enum() != Some(target));
                if routes.len() != before {
                    structural = true;
                }
            }
            ModulationMenuAction::Adjust {
                target,
                source,
                delta,
            } => {
                let Some(source) = modulation_source_label(&source) else {
                    continue;
                };
                let delta = if delta.is_finite() { delta } else { 0.0 };
                if let Some(route) = routes
                    .iter_mut()
                    .find(|route| route.source_enum() == Some(source) && route.target_enum() == Some(target))
                {
                    let next = (route.depth + delta).clamp(-1.0, 1.0);
                    if (next - route.depth).abs() > 1e-12 {
                        route.depth = next;
                        depth_changed = true;
                    }
                } else if routes.len() < SYNTH_ROUTE_LIMIT && can_add_route(&routes, source, target) {
                    routes.push(SynthRoute::new(
                        source,
                        target,
                        (MOD_CONNECT_DEPTH + delta).clamp(-1.0, 1.0),
                    ));
                    structural = true;
                } else {
                    refusal = Some(format!(
                        "cannot add a modulation route from {} to {}",
                        source.label(),
                        target.label()
                    ));
                }
            }
            ModulationMenuAction::LearnMidi { target } => {
                audio.midi_learn_target = Some(target);
                audio.midi_notice = Some(format!(
                    "MIDI learn armed for {}; move a controller.",
                    target.label()
                ));
            }
        }
    }
    if let Some(refusal) = refusal {
        audio.synth_error = Some(refusal);
    }
    let sounding = audio.synth_active() && audio.synth.allocator.active_voices() > 0;
    if structural {
        match audio.apply_synth_routes(routes) {
            Ok(()) => {
                if sounding {
                    audio.patch_notice =
                        Some("Voice graph reloaded; sounding notes were released.".to_owned());
                }
                audio.synth_error = None;
                true
            }
            Err(error) => {
                audio.synth_error = Some(error);
                false
            }
        }
    } else if depth_changed {
        audio.synth.routes = routes;
        true
    } else {
        false
    }
}

/// The matrix row index for a route: voice routes and shared routes each have their own
/// parameter table, so a route's depth parameter is its position among routes of the same kind.
fn route_depth_row(routes: &[SynthRoute], index: usize) -> usize {
    let Some(route) = routes.get(index) else {
        return 0;
    };
    let kind = route
        .target_enum()
        .map_or(ModulationTargetKind::Voice, ModulationTarget::kind);
    routes[..index]
        .iter()
        .filter(|candidate| {
            candidate
                .target_enum()
                .map_or(ModulationTargetKind::Voice, ModulationTarget::kind)
                == kind
        })
        .count()
        .min(MODULATION_PARAMETERS.len().saturating_sub(1))
}

fn synth_matrix_card(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
    let mut structural: Option<Vec<SynthRoute>> = None;
    let mut depth_changed = false;
    synth_card(ui, |ui| {
        ui.set_width(ui.available_width());
        card_header_info(
            ui,
            "Modulation matrix",
            "live depth · signed",
            "Selecting a source in Extra modulation turns this card into its modulation manager: \
             every destination that source reaches is listed with a signed depth strip, the add \
             menu offers the valid free destinations, and every destination control elsewhere on \
             the page paints a translucent highlight behind it. With no source selected the full \
             route editor lists source, target, depth and Overlay. Depth changes are live; a \
             changed source or target, an added row or a removed row prepares a new plan and \
             installs it at the next block boundary. The list is capped at 32 voice routes and 16 \
             shared routes, with one route per source/target pair. An envelope cannot be both a \
             route source and one of its own time targets, and a shared LFO that is a shared-matrix \
             source cannot also be a shared target. The row-one Amp gain route is the amplitude \
             law, so removing it silences the patch unless another route drives Amp gain. The \
             amplitude envelope is a route source at its control level, and it cannot drive its own \
             time targets.",
        );
        let synth = &mut audio.synth;
        let palette = theme::palette(ui.ctx());
        let selected = synth.selected_mod_source;
        ui.add_space(4.0);
        let current_routes = synth.routes.clone();
        {
            let rows: Vec<ModMatrixRow<'_>> = current_routes
                .iter()
                .map(|route| {
                    let source = route_source_label(route);
                    ModMatrixRow {
                        source,
                        destination: route_target_label(route),
                        depth: route.depth,
                        highlighted: selected.is_some_and(|name| name == source),
                    }
                })
                .collect();
            ModMatrixView::new(&rows).show(ui);
        }
        ui.add_space(4.0);
        let mut routes = current_routes;
        let mut routes_changed = false;
        let mut routes_edited = false;
        let mut remove = None;
        let mut remove_target: Option<String> = None;
        let mut overlay_target: Option<String> = None;
        let mut add_target: Option<(ModulationSource, ModulationTarget)> = None;
        let manager_source = selected.and_then(|label| {
            ModulationSource::ALL
                .iter()
                .copied()
                .find(|source| source.label() == label)
        });
        let depth_rows: Vec<usize> = (0..routes.len())
            .map(|index| route_depth_row(&routes, index))
            .collect();
        let show_editor = manager_source.is_some() || synth.routes_editor_open;
        if show_editor {
            egui::ScrollArea::vertical()
                .max_height(220.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if let Some(source) = manager_source {
                        ui.label(
                            RichText::new(format!("Modulation manager · {}", source.label()))
                                .size(9.5)
                                .color(palette.accent_2),
                        );
                        let mut shown = 0;
                        for index in 0..routes.len() {
                            if routes[index].source_enum() != Some(source) {
                                continue;
                            }
                            shown += 1;
                            let target_name = route_target_label(&routes[index]).to_owned();
                            let target_key = routes[index].target.clone();
                            let scale = route_depth_scale(&routes[index]);
                            let row = depth_rows[index];
                            ui.horizontal(|ui| {
                                micro_label(ui, &format!("{:02}", index + 1), palette.text_4);
                                ui.label(RichText::new(target_name).size(9.5).color(palette.warn));
                                if ui
                                    .selectable_label(
                                        synth.selected_mod_target.as_deref() == Some(target_key.as_str()),
                                        "Overlay",
                                    )
                                    .on_hover_text("Show every route to this destination")
                                    .clicked()
                                {
                                    overlay_target = Some(target_key.clone());
                                }
                            });
                            ui.horizontal(|ui| {
                                if let Some(description) =
                                    descriptor(MODULATION_PARAMETERS, ParameterId::new(row as u16))
                                    && ModulationSlider::from_descriptor(
                                        description,
                                        &mut routes[index].depth,
                                    )
                                    .label("Depth")
                                    .width(110.0)
                                    .show(ui)
                                {
                                    routes_edited = true;
                                }
                                if widgets::button_with(ui, ButtonKind::Ghost, None, "Remove", true).clicked()
                                {
                                    remove = Some(index);
                                }
                                if let Some(scale) = scale {
                                    caption(ui, &scale);
                                }
                            });
                        }
                        if shown == 0 {
                            caption(
                                ui,
                                "No destinations yet; add one below and its control will highlight.",
                            );
                        }
                        ui.add_space(2.0);
                        let cannot_add = routes.len() >= SYNTH_ROUTE_LIMIT;
                        ui.horizontal(|ui| {
                            widgets::menu_button(
                                ui,
                                RichText::new("Add destination").size(9.5).color(palette.text_2),
                                |ui| {
                                    let existing_targets: Vec<ModulationTarget> = routes
                                        .iter()
                                        .filter(|route| route.source_enum() == Some(source))
                                        .filter_map(SynthRoute::target_enum)
                                        .collect();
                                    let mut offered = false;
                                    for (key, label) in route_target_options(Some(source)) {
                                        let Some(target) = ModulationTarget::from_key(&key) else {
                                            continue;
                                        };
                                        if existing_targets.contains(&target)
                                            || cannot_add
                                            || !can_add_route(&routes, source, target)
                                        {
                                            continue;
                                        }
                                        offered = true;
                                        if ui.button(label).clicked() {
                                            add_target = Some((source, target));
                                            ui.close();
                                        }
                                    }
                                    if !offered {
                                        ui.label("No free destination for this source.");
                                    }
                                },
                            );
                            caption(ui, "Destination controls highlight with their route depth.");
                        });
                    } else {
                        for (index, route) in routes.iter_mut().enumerate() {
                            let source_options = route_source_options_for_target(route.target_enum());
                            let mut source = route.source.clone();
                            let mut target = route.target.clone();
                            ui.horizontal(|ui| {
                                micro_label(ui, &format!("{:02}", index + 1), palette.text_4);
                                let source_changed = compact_dropdown(
                                    ui,
                                    ("synth-route-source", index),
                                    &mut source,
                                    &source_options,
                                    104.0,
                                );
                                let target_options =
                                    route_target_options(ModulationSource::from_key(&source));
                                if source_changed {
                                    route.source = source;
                                    routes_changed = true;
                                }
                                if compact_dropdown(
                                    ui,
                                    ("synth-route-target", index),
                                    &mut target,
                                    &target_options,
                                    122.0,
                                ) {
                                    route.target = target;
                                    routes_changed = true;
                                }
                                if ui
                                    .selectable_label(
                                        synth.selected_mod_target.as_deref() == Some(route.target.as_str()),
                                        "Overlay",
                                    )
                                    .on_hover_text("Show every route to this destination")
                                    .clicked()
                                {
                                    overlay_target = Some(route.target.clone());
                                }
                            });
                            ui.horizontal(|ui| {
                                let row = depth_rows[index];
                                if let Some(description) =
                                    descriptor(MODULATION_PARAMETERS, ParameterId::new(row as u16))
                                    && ModulationSlider::from_descriptor(description, &mut route.depth)
                                        .label("Depth")
                                        .width(110.0)
                                        .show(ui)
                                {
                                    routes_edited = true;
                                }
                                if widgets::button_with(ui, ButtonKind::Ghost, None, "Remove", true).clicked()
                                {
                                    remove = Some(index);
                                }
                                let target_name = route_target_label(route).to_owned();
                                let target_key = route.target.clone();
                                compact_menu_button(ui, "…", |ui| {
                                    if ui.button(format!("Remove all routes to {target_name}")).clicked() {
                                        remove_target = Some(target_key.clone());
                                        ui.close();
                                    }
                                });
                                if let Some(scale) = route_depth_scale(route) {
                                    caption(ui, &scale);
                                }
                            });
                        }
                    }
                });
        } else {
            ui.horizontal(|ui| {
                if widgets::button(ui, "Edit routes").clicked() {
                    synth.routes_editor_open = true;
                }
                ui.add(
                    egui::Label::new(
                        RichText::new("Open to add, remove or change routes.")
                            .size(9.0)
                            .color(palette.text_3),
                    )
                    .truncate(),
                )
                .on_hover_text("Open the route editor to add, remove or change routes.");
            });
        }
        if let Some(target) = overlay_target {
            synth.selected_mod_target = Some(target);
        }
        if let Some((source, target)) = add_target
            && routes.len() < SYNTH_ROUTE_LIMIT
        {
            routes.push(SynthRoute::new(source, target, 0.0));
            routes_changed = true;
        }
        if let Some(index) = remove {
            routes.remove(index);
            routes_changed = true;
        }
        if let Some(target) = remove_target {
            routes.retain(|route| route.target != target);
            routes_changed = true;
        }
        ui.horizontal(|ui| {
            if manager_source.is_none() {
                if synth.routes_editor_open && widgets::button(ui, "Hide editor").clicked() {
                    synth.routes_editor_open = false;
                }
                let full = routes.len() >= SYNTH_ROUTE_LIMIT;
                if widgets::button(ui, "Add route").clicked()
                    && !full
                    && let Some(route) = new_route_candidate(&routes)
                {
                    routes.push(route);
                    routes_changed = true;
                }
            }
            caption(ui, &format!("{}/{} routes", routes.len(), SYNTH_ROUTE_LIMIT));
        });
        if routes_changed {
            structural = Some(routes);
        } else if routes_edited {
            synth.routes = routes;
            depth_changed = true;
        }
        if let Some(selected) = synth.selected_mod_source {
            caption(ui, &format!("Highlighted source: {selected}."));
        }
        ui.add_space(2.0);
    });
    if let Some(routes) = structural {
        let sounding = audio.synth_active() && audio.synth.allocator.active_voices() > 0;
        match audio.apply_synth_routes(routes) {
            Ok(()) => {
                if sounding {
                    audio.patch_notice =
                        Some("Voice graph reloaded; sounding notes were released.".to_owned());
                }
                *changed = true;
            }
            Err(error) => audio.synth_error = Some(error),
        }
    } else if depth_changed {
        *changed = true;
    }
}

fn synth_voice_analysis_content(ui: &mut Ui, synth: &mut SynthUi) {
    let palette = theme::palette(ui.ctx());
    let options: Vec<(usize, String)> = (0..SYNTH_VOICES)
        .map(|index| {
            let state = synth.allocator.voice_state(index);
            let phase = match state.map(|state| state.phase) {
                Some(VoicePhase::Held) => "held",
                Some(VoicePhase::Released) => "release",
                _ => "idle",
            };
            let note = state.and_then(|state| state.note).map_or_else(
                || format!("{:02} · {phase}", index + 1),
                |note| format!("{:02} · note {note} · {phase}", index + 1),
            );
            (index, note)
        })
        .collect();
    let mut voice = synth.selected_voice;
    ui.horizontal(|ui| {
        micro_label(ui, "voice", palette.text_4);
        if compact_dropdown(ui, "synth-analysis-voice", &mut voice, &options, 190.0) {
            synth.select_voice(voice);
        }
        let state = synth.allocator.voice_state(synth.selected_voice);
        let state = match state.map(|state| state.phase) {
            Some(VoicePhase::Held) => "note held",
            Some(VoicePhase::Released) => "release tail",
            _ => "idle",
        };
        caption(ui, state);
        info_button(
            ui,
            "The envelope and poly-LFO traces sample the selected voice's lock-free readback once \
             per UI frame (block rate); the waveform trace is the engine's own decimated, bounded \
             per-voice ring, so it is a short recent window rather than a full note capture. The \
             amplitude slot is an analysis source, not a matrix row.",
        );
    });
    let traces = synth.voice_envelopes.traces();
    let labels = [
        ("Amplitude", palette.accent),
        ("Filter envelope", palette.warn),
        ("Modulation envelope", palette.tool),
    ];
    for (index, (label, colour)) in labels.iter().enumerate() {
        ui.label(RichText::new(*label).size(9.5).color(*colour));
        WaveView::from_samples(&traces[index]).height(30.0).show(ui);
    }
    ui.label(
        RichText::new("Voice waveform (every 8th sample)")
            .size(9.5)
            .color(palette.accent_2),
    );
    match synth
        .voice_trace
        .as_ref()
        .and_then(|trace| trace.latest(synth.selected_voice))
    {
        Some(samples) => {
            WaveView::from_samples(&samples).height(34.0).show(ui);
        }
        None => caption(
            ui,
            "Open the Synth output to read the bounded per-voice waveform trace.",
        ),
    }
    let lfo = synth.voice_lfo.trace();
    ui.label(RichText::new("Poly LFO").size(9.5).color(palette.tool));
    WaveView::from_samples(&lfo).height(30.0).show(ui);
}

fn synth_bottom_row(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
    const GAP: f32 = 8.0;
    let width = ui.available_width();
    if width < 1_050.0 {
        synth_voice_dynamics_card(ui, audio, changed);
        ui.add_space(10.0);
        synth_keyboard_card(ui, audio);
        ui.add_space(10.0);
        synth_portamento_card(ui, audio, changed);
        return;
    }
    // Helm's footer is 2/6 voice controls, 3/6 keyboard, then a separate 1/6 Portamento module;
    // the same six-column measure as the module board above keeps the grids aligned.
    let column = (width - GAP * 5.0) / 6.0;
    let voice_width = column * 2.0 + GAP;
    let keyboard_width = column * 3.0 + GAP * 2.0;
    let portamento_width = column;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        ui.allocate_ui_with_layout(
            egui::Vec2::new(voice_width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(voice_width);
                synth_voice_dynamics_card(ui, audio, changed);
            },
        );
        ui.allocate_ui_with_layout(
            egui::Vec2::new(keyboard_width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(keyboard_width);
                synth_keyboard_card(ui, audio);
            },
        );
        ui.allocate_ui_with_layout(
            egui::Vec2::new(portamento_width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(portamento_width);
                synth_portamento_card(ui, audio, changed);
            },
        );
    });
}

/// The footer's 1/6 Portamento module: the glide type and time, separate from the voice card.
fn synth_portamento_card(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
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

fn synth_voice_dynamics_card(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool) {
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
fn midi_input_row(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>, id: &str) {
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

fn synth_keyboard_card(ui: &mut Ui, audio: &mut AudioUi) {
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
fn synth_midi_details(ui: &mut Ui, audio: &mut AudioUi) {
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

const KEYBOARD_MOD_SOURCES: [&str; 6] = [
    "Aftertouch",
    "Mod wheel",
    "Note",
    "Pitch wheel",
    "Velocity",
    "Random",
];

fn mod_source_slot(label: &str) -> Option<usize> {
    MOD_SOURCES
        .iter()
        .find(|(name, _)| *name == label)
        .map(|(_, slot)| *slot)
}

fn keyboard_mod_button(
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
fn synth_extra_modulation_card(ui: &mut Ui, synth: &mut SynthUi) {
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

fn synth_effects_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool, sample_rate: f64) {
    let wide = ui.available_width() >= 340.0;
    if wide {
        // Four small effect cards share a 2×2 grid; the taller Formant card spans the group
        // below them, which keeps the top band close to the height of the oscillator/filter
        // groups instead of stretching it with five stacked cards.
        ui.columns(2, |columns| {
            synth_distortion_card(&mut columns[0], synth, changed);
            columns[0].add_space(6.0);
            synth_delay_card(&mut columns[0], synth, changed);
            synth_reverb_card(&mut columns[1], synth, changed);
            columns[1].add_space(6.0);
            synth_stutter_card(&mut columns[1], synth, changed);
        });
        ui.add_space(6.0);
        synth_formant_card(ui, synth, changed, sample_rate);
    } else {
        synth_distortion_card(ui, synth, changed);
        ui.add_space(6.0);
        synth_delay_card(ui, synth, changed);
        ui.add_space(6.0);
        synth_reverb_card(ui, synth, changed);
        ui.add_space(6.0);
        synth_formant_card(ui, synth, changed, sample_rate);
        ui.add_space(6.0);
        synth_stutter_card(ui, synth, changed);
    }
}

fn synth_distortion_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_card_focus(ui, synth.focus_stage == SignalStage::Fx, |ui| {
        let effects = &mut synth.effects;
        let title = descriptor(DISTORTION_PARAMETERS, DISTORTION_ENABLED)
            .map_or("Distortion", |description| description.name);
        if card_header_info_power(
            ui,
            title,
            "sat · four shapes",
            "Helm's four shaper shapes; Drive and Mix are live targets. The node is bypassed while \
             its power button is off.",
            effects.distortion_enabled,
        ) {
            effects.distortion_enabled = !effects.distortion_enabled;
            *changed = true;
        }
        ui.horizontal_wrapped(|ui| {
            if let Some(description) = descriptor(DISTORTION_PARAMETERS, DISTORTION_TYPE) {
                *changed |= ParameterSelector::from_descriptor(
                    description,
                    &mut effects.distortion_type,
                    "synth-distortion-type",
                )
                .width(ui.available_width())
                .show(ui);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            *changed |= parameter_knob_narrow(
                ui,
                DISTORTION_PARAMETERS,
                DISTORTION_DRIVE,
                &mut effects.distortion_drive,
                modulation_target_for(DISTORTION_PARAMETERS, DISTORTION_DRIVE),
                42.0,
            );
            *changed |= parameter_knob_narrow(
                ui,
                DISTORTION_PARAMETERS,
                DISTORTION_MIX,
                &mut effects.distortion_mix,
                modulation_target_for(DISTORTION_PARAMETERS, DISTORTION_MIX),
                42.0,
            );
        });
    });
}

fn synth_delay_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_card_focus(ui, synth.focus_stage == SignalStage::Fx, |ui| {
        let effects = &mut synth.effects;
        let sync_options = tempo_sync_options();
        let divisions = division_options();
        let title =
            descriptor(DELAY_PARAMETERS, DELAY_ENABLED).map_or("Delay", |description| description.name);
        if card_header_info_power(
            ui,
            title,
            "feedback line",
            "One feedback line. Delay time switches between Seconds and a tempo division \
             (plain, dotted or triplet) converted from the shared BPM.",
            effects.delay_enabled,
        ) {
            effects.delay_enabled = !effects.delay_enabled;
            *changed = true;
        }
        ui.horizontal_wrapped(|ui| {
            *changed |= compact_dropdown(
                ui,
                "synth-delay-sync",
                &mut effects.delay_sync,
                &sync_options,
                ui.available_width(),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let sync = TempoSync::from_code(effects.delay_sync).unwrap_or(TempoSync::Seconds);
            if sync.is_synced() {
                *changed |= compact_dropdown(
                    ui,
                    "synth-delay-division",
                    &mut effects.delay_tempo,
                    &divisions,
                    64.0,
                );
            } else {
                *changed |= parameter_knob_narrow(
                    ui,
                    DELAY_PARAMETERS,
                    DELAY_TIME_MS,
                    &mut effects.delay_time_ms,
                    modulation_target_for(DELAY_PARAMETERS, DELAY_TIME_MS),
                    40.0,
                );
            }
            *changed |= parameter_knob_narrow(
                ui,
                DELAY_PARAMETERS,
                DELAY_FEEDBACK,
                &mut effects.delay_feedback,
                modulation_target_for(DELAY_PARAMETERS, DELAY_FEEDBACK),
                40.0,
            );
            *changed |= parameter_knob_narrow(
                ui,
                DELAY_PARAMETERS,
                DELAY_MIX,
                &mut effects.delay_mix,
                modulation_target_for(DELAY_PARAMETERS, DELAY_MIX),
                40.0,
            );
        });
    });
}

fn synth_reverb_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_card_focus(ui, synth.focus_stage == SignalStage::Fx, |ui| {
        let effects = &mut synth.effects;
        let title =
            descriptor(REVERB_PARAMETERS, REVERB_ENABLED).map_or("Reverb", |description| description.name);
        if card_header_info_power(
            ui,
            title,
            "damped comb / all-pass",
            "A damped comb/all-pass network. Damping, Feedback and Mix are live targets.",
            effects.reverb_enabled,
        ) {
            effects.reverb_enabled = !effects.reverb_enabled;
            *changed = true;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (id, value) in [
                (REVERB_DAMPING, &mut effects.reverb_damping),
                (REVERB_FEEDBACK, &mut effects.reverb_feedback),
                (REVERB_MIX, &mut effects.reverb_mix),
            ] {
                *changed |= parameter_knob_narrow(
                    ui,
                    REVERB_PARAMETERS,
                    id,
                    value,
                    modulation_target_for(REVERB_PARAMETERS, id),
                    40.0,
                );
            }
        });
    });
}

fn synth_formant_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool, sample_rate: f64) {
    synth_card_focus(ui, synth.focus_stage == SignalStage::Fx, |ui| {
        let effects = &mut synth.effects;
        let title =
            descriptor(FORMANT_PARAMETERS, FORMANT_ENABLED).map_or("Formant", |description| description.name);
        if card_header_info_power(
            ui,
            title,
            "vowel XY",
            "The pad morphs four vowel bands (A top-left, O top-right, I bottom-left, E \
             bottom-right); the tuner offsets each band's own tune, resonance and level. The \
             response is the same parallel-band equation the render path runs.",
            effects.formant_enabled,
        ) {
            effects.formant_enabled = !effects.formant_enabled;
            *changed = true;
        }
        let tuning = FormantTuning {
            tune_semitones: effects.formant_band_tune,
            resonance_percent: effects.formant_band_resonance,
            level_db: effects.formant_band_level,
        };
        ui.horizontal_top(|ui| {
            *changed |= XyPad::new("Vowel XY", &mut effects.formant_x, &mut effects.formant_y)
                .size(76.0)
                .modulation(
                    mod_depth(ui, ModulationTarget::FormantX),
                    mod_depth(ui, ModulationTarget::FormantY),
                )
                .modulation_menus(
                    modulation_menu_for(ui, ModulationTarget::FormantX),
                    modulation_menu_for(ui, ModulationTarget::FormantY),
                )
                .show(ui);
            FormantResponseView::new(effects.formant_x, effects.formant_y, tuning, sample_rate)
                .height(76.0)
                .show(ui);
        });
        ui.add_space(2.0);
        *changed |= FormantTuner::new(
            &mut effects.formant_band_tune,
            &mut effects.formant_band_resonance,
            &mut effects.formant_band_level,
        )
        .show(ui);
    });
}

fn synth_stutter_card(ui: &mut Ui, synth: &mut SynthUi, changed: &mut bool) {
    synth_card_focus(ui, synth.focus_stage == SignalStage::Fx, |ui| {
        let effects = &mut synth.effects;
        let palette = theme::palette(ui.ctx());
        let sync_options = tempo_sync_options();
        let divisions = division_options();
        let title =
            descriptor(STUTTER_PARAMETERS, STUTTER_ENABLED).map_or("Stutter", |description| description.name);
        if card_header_info_power(
            ui,
            title,
            "capture · loop",
            "Captures at Resample and loops at Repeat rate; sync or free seconds for both. \
             Softness shapes the capture and loop edges.",
            effects.stutter_enabled,
        ) {
            effects.stutter_enabled = !effects.stutter_enabled;
            *changed = true;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(RichText::new("Repeat").size(6.5).color(palette.text_4));
            *changed |= compact_dropdown(
                ui,
                "synth-stutter-sync",
                &mut effects.stutter_sync,
                &sync_options,
                ui.available_width(),
            );
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(RichText::new("Resample").size(6.5).color(palette.text_4));
            *changed |= compact_dropdown(
                ui,
                "synth-stutter-resample-sync",
                &mut effects.stutter_resample_sync,
                &sync_options,
                ui.available_width(),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let sync = TempoSync::from_code(effects.stutter_sync).unwrap_or(TempoSync::Seconds);
            if sync.is_synced() {
                *changed |= compact_dropdown(
                    ui,
                    "synth-stutter-division",
                    &mut effects.stutter_tempo,
                    &divisions,
                    64.0,
                );
            } else {
                *changed |= parameter_knob_narrow(
                    ui,
                    STUTTER_PARAMETERS,
                    STUTTER_RATE,
                    &mut effects.stutter_rate,
                    modulation_target_for(STUTTER_PARAMETERS, STUTTER_RATE),
                    40.0,
                );
            }
            let resample_sync =
                TempoSync::from_code(effects.stutter_resample_sync).unwrap_or(TempoSync::Seconds);
            if resample_sync.is_synced() {
                *changed |= compact_dropdown(
                    ui,
                    "synth-stutter-resample-division",
                    &mut effects.stutter_resample_tempo,
                    &divisions,
                    64.0,
                );
            } else {
                *changed |= parameter_knob_narrow(
                    ui,
                    STUTTER_PARAMETERS,
                    STUTTER_RESAMPLE_RATE,
                    &mut effects.stutter_resample_rate,
                    modulation_target_for(STUTTER_PARAMETERS, STUTTER_RESAMPLE_RATE),
                    40.0,
                );
            }
            *changed |= parameter_knob_narrow(
                ui,
                STUTTER_PARAMETERS,
                STUTTER_SOFTNESS,
                &mut effects.stutter_softness,
                modulation_target_for(STUTTER_PARAMETERS, STUTTER_SOFTNESS),
                40.0,
            );
        });
    });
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
        "Audio engine",
        Some("vn-audio · vn-audio-io · vn-audio-session"),
        Some(
            "Two voices, ADSR envelope, channel strip, mixer, DC blocker and filter. The top \
             shows the device, rate, block and graph state; the output lives in the level card.",
        ),
    );

    signal_engine_rows(ui, audio);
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
        "Output only, exact rate without resampling, no ASIO or exclusive mode and no dither in \
         integer PCM. The latency and tail shown are the ones the graph declares; measured device \
         latency belongs to the next stage.",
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

fn info_button(ui: &mut Ui, text: &str) -> egui::Response {
    let palette = theme::palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(18.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::Help);
    ui.painter()
        .circle_stroke(rect.center(), 7.0, egui::Stroke::new(1.0, palette.text_4));
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "i",
        egui::FontId::new(9.5, egui::FontFamily::Monospace),
        palette.text_4,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Info: {text}")));
    response.on_hover_text(text)
}

/// Whether a module header's power control is a fixed on indicator or a clickable toggle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModulePower {
    /// The module has no bypass; its power icon is always on and not clickable.
    AlwaysOn,
    /// The module's power can be toggled, and the flag is its current state.
    Toggle(bool),
}

fn card_header(ui: &mut Ui, title: &str, meta: &str) {
    let _ = module_header(ui, title, meta, "", ModulePower::AlwaysOn);
}

fn card_header_info(ui: &mut Ui, title: &str, meta: &str, info: &str) {
    let _ = module_header(ui, title, meta, info, ModulePower::AlwaysOn);
}

/// Draw a module header with Helm's top-left power mark and a centered uppercase title.
///
/// The meta line and the explanation are no longer painted into the title row: they live in
/// hover and accessible labels, while the title itself is the only painted header text. A
/// module with a bypass uses [`ModulePower::Toggle`] and returns whether the power control was
/// activated; an always-on module paints the same on mark without a click target.
fn module_header(ui: &mut Ui, title: &str, meta: &str, info: &str, power: ModulePower) -> bool {
    let palette = theme::palette(ui.ctx());
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(width, 28.0), egui::Sense::hover());

    let title_response = ui.interact(
        egui::Rect::from_min_max(
            egui::pos2(rect.left() + 20.0, rect.top()),
            egui::pos2(rect.right() - 20.0, rect.bottom()),
        ),
        ui.make_persistent_id(("module-title", title)),
        egui::Sense::hover(),
    );
    let mut toggled = false;
    let interactive = matches!(power, ModulePower::Toggle(_));
    let on = match power {
        ModulePower::AlwaysOn => true,
        ModulePower::Toggle(on) => on,
    };
    let power_id = ui.make_persistent_id(("module-power", title));
    let power_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 8.5, rect.center().y),
        egui::Vec2::splat(17.0),
    );
    let power_response = ui.interact(
        power_rect,
        power_id,
        if interactive {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    if interactive {
        let activated = power_response.clicked()
            || (power_response.has_focus()
                && ui.input(|input| {
                    input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Space)
                }));
        toggled = activated;
    }
    let (fill, border, colour) = if on {
        (palette.accent_bg, palette.accent_border, palette.accent)
    } else {
        (palette.surface_3, palette.border_2, palette.text_4)
    };
    let painter = ui.painter().with_clip_rect(power_rect);
    painter.rect_filled(power_rect, egui::CornerRadius::same(4), fill);
    painter.rect_stroke(
        power_rect,
        egui::CornerRadius::same(4),
        egui::Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    let center = power_rect.center();
    let start = -std::f32::consts::FRAC_PI_2 + 0.65;
    let end = start + std::f32::consts::TAU - 1.3;
    let points: Vec<egui::Pos2> = (0..=16)
        .map(|step| {
            let angle = start + (end - start) * (step as f32 / 16.0);
            egui::pos2(center.x + 5.0 * angle.cos(), center.y + 5.0 * angle.sin())
        })
        .collect();
    painter.add(egui::Shape::line(points, egui::Stroke::new(1.3, colour)));
    painter.line_segment(
        [
            egui::pos2(center.x, center.y - 6.0),
            egui::pos2(center.x, center.y - 1.0),
        ],
        egui::Stroke::new(1.3, colour),
    );
    let state = if interactive {
        if on { "on" } else { "off" }
    } else {
        "always on"
    };
    power_response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, interactive, format!("{title} power: {state}"))
    });
    if interactive {
        let _ = power_response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{title} power: {state}"));
    }

    let mut title_job = egui::text::LayoutJob::single_section(
        title.to_uppercase(),
        egui::text::TextFormat {
            font_id: egui::FontId::new(9.5, vn_ui::fonts::semibold()),
            color: palette.text_2,
            extra_letter_spacing: 1.0,
            ..Default::default()
        },
    );
    title_job.wrap.max_width = f32::INFINITY;
    let title_galley = ui.painter().layout_job(title_job);
    let title_pos = rect.center() - title_galley.size() * 0.5;
    ui.painter().galley(title_pos, title_galley, palette.text_2);
    let label = if meta.is_empty() {
        title.to_owned()
    } else {
        format!("{title} · {meta}")
    };
    title_response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, label.clone()));
    let _ = title_response.on_hover_text(label);

    let info_text = if info.is_empty() { meta } else { info };
    if !info_text.is_empty() {
        let info_rect = egui::Rect::from_center_size(
            egui::pos2(rect.right() - 14.0, rect.center().y),
            egui::Vec2::splat(18.0),
        );
        let info_response = ui.interact(
            info_rect,
            ui.make_persistent_id(("module-info", title)),
            egui::Sense::click(),
        );
        let info_response = info_response.on_hover_cursor(egui::CursorIcon::Help);
        ui.painter()
            .circle_stroke(info_rect.center(), 7.0, egui::Stroke::new(1.0, palette.text_4));
        ui.painter().text(
            info_rect.center(),
            egui::Align2::CENTER_CENTER,
            "i",
            egui::FontId::new(7.0, vn_ui::fonts::semibold()),
            palette.text_4,
        );
        info_response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Info: {info_text}"))
        });
        let _ = info_response.on_hover_text(info_text);
    }

    ui.painter().hline(
        rect.x_range(),
        rect.bottom(),
        egui::Stroke::new(1.0, palette.border),
    );
    toggled
}

/// A card header with a clickable power control for a module that has a bypass.
fn card_header_info_power(ui: &mut Ui, title: &str, meta: &str, info: &str, on: bool) -> bool {
    module_header(ui, title, meta, info, ModulePower::Toggle(on))
}

fn spectrum_card(ui: &mut Ui, audio: &mut AudioUi) {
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

fn drops_row(ui: &mut Ui, audio: &mut AudioUi) {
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

fn session_card(ui: &mut Ui, audio: &AudioUi, sample_rate: u32) {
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

fn spectrum_path_card(ui: &mut Ui) {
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

fn claims_card(ui: &mut Ui, audio: &AudioUi) {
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

fn signal_engine_rows(ui: &mut Ui, audio: &mut AudioUi) {
    engine_rows(ui, audio, EngineRowsLast::Graph);
}

fn engine_action_buttons(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>) {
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

fn engine_device_row(ui: &mut Ui, audio: &mut AudioUi) {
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

fn engine_rate_row(ui: &mut Ui, audio: &mut AudioUi) {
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

fn engine_latency_row(ui: &mut Ui, audio: &mut AudioUi) {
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

fn engine_graph_row(ui: &mut Ui, audio: &mut AudioUi) {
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
struct FlowNode {
    key: Option<NodeKey>,
    name: &'static str,
    code: &'static str,
}

fn reference_flow(filter_key: NodeKey) -> [FlowNode; 10] {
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
    let hint = format!("{} nodes · master path {latency} f", audio.graph.nodes.len());
    audio_section(ui, "Signal flow", Some(&hint), None);
    let nodes = reference_flow(audio.filter_key);
    flow_row(ui, "Voice A", &nodes[0..3], false, audio, sample_rate);
    ui.add_space(8.0);
    flow_row(ui, "Voice B", &nodes[3..6], false, audio, sample_rate);
    ui.add_space(8.0);
    flow_row(ui, "Master", &nodes[6..], true, audio, sample_rate);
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
                mono_caption(ui, &format!("{latency} · tail {tail}"), palette.text_3);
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

fn prepared_graph_card(ui: &mut Ui, audio: &mut AudioUi) {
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

fn choice_label(parameters: &'static [ParameterDescriptor], id: ParameterId, value: f64) -> String {
    let Some(description) = descriptor(parameters, id) else {
        return format!("{value}");
    };
    vn_ui::audio::parameter_value_text(description, value)
}

fn descriptor(
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
) -> Option<&'static ParameterDescriptor> {
    parameters.iter().find(|parameter| parameter.id == id)
}

/// The frame-scoped modulation view of the Synth page.
///
/// The page publishes this once per Synth frame: the selected source's route depths (used for
/// the highlight), the number of routes from every source (used for the control badge), and
/// which targets the selected source could still connect to (used for the per-control menu and
/// modulation drag). It is a projection over the route list; it never changes a value or adds
/// engine state. A source selection is a two-state UI toggle, matching the Extra modulation
/// buttons. Other Audio tabs publish the default, which carries no active Synth modulation
/// context, so their controls do not show the menu.
const MOD_DEPTHS_KEY: &str = "vn-core-synth-modulation-depths";

#[derive(Clone, Default)]
struct ModDepths {
    active: bool,
    selected: Option<&'static str>,
    selected_routes: Vec<(ModulationTarget, f64)>,
    route_counts: Vec<(ModulationTarget, usize)>,
    connectable: Vec<ModulationTarget>,
}

impl ModDepths {
    fn from_synth(synth: &SynthUi) -> Self {
        let selected = synth.selected_mod_source;
        let selected_routes = synth
            .routes
            .iter()
            .filter_map(|route| {
                let source = route.source_enum()?;
                if Some(source.label()) != selected {
                    return None;
                }
                Some((route.target_enum()?, route.depth))
            })
            .collect();
        let route_counts = ModulationTarget::ALL
            .iter()
            .filter_map(|target| {
                let count = synth
                    .routes
                    .iter()
                    .filter(|route| route.target_enum() == Some(*target))
                    .count();
                (count > 0).then_some((*target, count))
            })
            .collect();
        let connectable = match (
            selected,
            ModulationSource::ALL
                .iter()
                .copied()
                .find(|source| Some(source.label()) == selected),
        ) {
            (Some(_), Some(source)) => ModulationTarget::ALL
                .iter()
                .copied()
                .filter(|target| {
                    synth.routes.iter().any(|route| {
                        route.source_enum() == Some(source) && route.target_enum() == Some(*target)
                    }) || (synth.routes.len() < SYNTH_ROUTE_LIMIT
                        && can_add_route(&synth.routes, source, *target))
                })
                .collect(),
            _ => Vec::new(),
        };
        Self {
            active: true,
            selected,
            selected_routes,
            route_counts,
            connectable,
        }
    }

    fn depth(&self, target: ModulationTarget) -> Option<f64> {
        self.selected_routes
            .iter()
            .find(|(candidate, _)| *candidate == target)
            .map(|(_, depth)| *depth)
    }

    fn route_count(&self, target: ModulationTarget) -> usize {
        self.route_counts
            .iter()
            .find(|(candidate, _)| *candidate == target)
            .map_or(0, |(_, count)| *count)
    }

    fn connectable(&self, target: ModulationTarget) -> bool {
        self.connectable.contains(&target)
    }
}

fn publish_mod_depths(ui: &Ui, depths: &ModDepths) {
    ui.ctx()
        .data_mut(|data| data.insert_temp(egui::Id::unique(MOD_DEPTHS_KEY), depths.clone()));
}

fn mod_depth(ui: &Ui, target: ModulationTarget) -> Option<f64> {
    ui.ctx().data(|data| {
        data.get_temp::<ModDepths>(egui::Id::unique(MOD_DEPTHS_KEY))
            .and_then(|depths| depths.depth(target))
    })
}

fn modulation_menu_for(ui: &Ui, target: ModulationTarget) -> Option<ModulationMenu<'static>> {
    let depths = ui
        .ctx()
        .data(|data| data.get_temp::<ModDepths>(egui::Id::unique(MOD_DEPTHS_KEY)))?;
    if !depths.active {
        return None;
    }
    Some(ModulationMenu::new(
        target,
        depths.selected,
        depths.depth(target).is_some(),
        depths.route_count(target),
        depths.connectable(target),
    ))
}

fn attach_modulation_menu<'a>(knob: Knob<'a>, ui: &Ui, target: Option<ModulationTarget>) -> Knob<'a> {
    match target {
        Some(target) => match modulation_menu_for(ui, target) {
            Some(menu) => knob.modulation(mod_depth(ui, target)).modulation_menu(menu),
            None => knob.modulation(mod_depth(ui, target)),
        },
        None => knob,
    }
}

/// The engine target a descriptor-bound control edits, when it has one.
///
/// Envelope and LFO descriptors are shared by their three and two-and-one instances, so those
/// controls pass their explicit target; the slice-and-id mapping here covers every unambiguous
/// control. A control without a target returns `None` and is never highlighted.
fn modulation_target_for(
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
) -> Option<ModulationTarget> {
    use ModulationTarget as T;
    if parameters == OSC_PARAMETERS {
        return match id {
            OSC_TRANSPOSE => Some(T::Osc1Transpose),
            OSC_TUNE => Some(T::Osc1Tune),
            OSC_DETUNE => Some(T::Osc1UnisonDetune),
            OSC_FM_AMOUNT => Some(T::CrossModulation),
            OSC_FEEDBACK => Some(T::OscFeedbackAmount),
            OSC_SATURATION => Some(T::Saturation),
            OSC_PULSE_WIDTH => Some(T::PulseWidth),
            OSC_LEVEL => Some(T::Osc1Level),
            OSC_B_LEVEL => Some(T::Osc2Level),
            OSC_SUB_LEVEL => Some(T::SubLevel),
            OSC_NOISE_LEVEL => Some(T::NoiseLevel),
            OSC_SUB_SHUFFLE => Some(T::SubShuffle),
            OSC_B_TRANSPOSE => Some(T::Osc2Transpose),
            OSC_B_TUNE => Some(T::Osc2Tune),
            OSC_B_DETUNE => Some(T::Osc2UnisonDetune),
            OSC_FEEDBACK_TRANSPOSE => Some(T::OscFeedbackTranspose),
            OSC_FEEDBACK_TUNE => Some(T::OscFeedbackTune),
            _ => None,
        };
    }
    if parameters == Filter::PARAMETERS {
        return match id {
            CUTOFF => Some(T::Cutoff),
            Q => Some(T::Resonance),
            FILTER_BLEND => Some(T::FilterBlend),
            FILTER_DRIVE => Some(T::FilterDrive),
            FILTER_KEYTRACK => Some(T::Keytrack),
            FILTER_ENV_DEPTH => Some(T::FilterEnvDepth),
            _ => None,
        };
    }
    if (parameters == Mixer::PARAMETERS) && id == MASTER_GAIN_DB {
        return Some(T::MasterGain);
    }
    if parameters == DISTORTION_PARAMETERS {
        return match id {
            DISTORTION_DRIVE => Some(T::DistortionDrive),
            DISTORTION_MIX => Some(T::DistortionMix),
            _ => None,
        };
    }
    if parameters == DELAY_PARAMETERS {
        return match id {
            DELAY_TIME_MS => Some(T::DelayTime),
            DELAY_FEEDBACK => Some(T::DelayFeedback),
            DELAY_MIX => Some(T::DelayMix),
            _ => None,
        };
    }
    if parameters == REVERB_PARAMETERS {
        return match id {
            REVERB_DAMPING => Some(T::ReverbDamping),
            REVERB_FEEDBACK => Some(T::ReverbFeedback),
            REVERB_MIX => Some(T::ReverbMix),
            _ => None,
        };
    }
    if parameters == STUTTER_PARAMETERS {
        return match id {
            STUTTER_RATE => Some(T::StutterRate),
            STUTTER_RESAMPLE_RATE => Some(T::StutterResampleRate),
            STUTTER_SOFTNESS => Some(T::StutterSoftness),
            _ => None,
        };
    }
    None
}

/// The short painted label for a control whose descriptor name is too long for a dense card.
///
/// The descriptor still supplies the full name for the tooltip and accessible label, so this is
/// a layout projection only. The mockup's feedback and second-oscillator cards say "Amount",
/// "Transpose", "Tune", and so on; the engine names keep the module prefix.
fn knob_short_label(parameters: &'static [ParameterDescriptor], id: ParameterId) -> Option<&'static str> {
    if parameters == OSC_PARAMETERS {
        return match id {
            OSC_FEEDBACK => Some("Amount"),
            OSC_FEEDBACK_TRANSPOSE | OSC_B_TRANSPOSE => Some("Transpose"),
            OSC_FEEDBACK_TUNE | OSC_B_TUNE => Some("Tune"),
            OSC_B_UNISON => Some("Unison"),
            OSC_B_RATIO => Some("Ratio"),
            OSC_B_DETUNE => Some("Detune"),
            OSC_B_SPREAD => Some("Spread 2"),
            OSC_UNISON => Some("Unison"),
            OSC_DETUNE => Some("Detune"),
            OSC_SPREAD => Some("Spread 1"),
            OSC_SUB_SHUFFLE => Some("Shuffle"),
            _ => None,
        };
    }
    if parameters == Filter::PARAMETERS {
        return match id {
            Q => Some("Resonance"),
            FILTER_DRIVE => Some("Drive"),
            FILTER_ENV_DEPTH => Some("Env depth"),
            _ => None,
        };
    }
    if parameters == LFO_PARAMETERS && id == LFO_RATE {
        return Some("Rate");
    }
    if parameters == STUTTER_PARAMETERS {
        return match id {
            STUTTER_RATE => Some("Repeat"),
            STUTTER_RESAMPLE_RATE => Some("Resample"),
            STUTTER_SOFTNESS => Some("Softness"),
            _ => None,
        };
    }
    None
}

#[derive(Clone, Copy)]
enum EnvelopeFamily {
    Amplitude,
    Filter,
    Modulation,
}

fn envelope_target(family: EnvelopeFamily, id: ParameterId) -> Option<ModulationTarget> {
    use ModulationTarget as T;
    match (family, id) {
        (EnvelopeFamily::Amplitude, ATTACK) => Some(T::AmpAttack),
        (EnvelopeFamily::Amplitude, DECAY) => Some(T::AmpDecay),
        (EnvelopeFamily::Amplitude, SUSTAIN) => Some(T::AmpSustain),
        (EnvelopeFamily::Amplitude, RELEASE) => Some(T::AmpRelease),
        (EnvelopeFamily::Amplitude, DELAY) => Some(T::AmpDelay),
        (EnvelopeFamily::Amplitude, HOLD) => Some(T::AmpHold),
        (EnvelopeFamily::Amplitude, CURVE) => Some(T::AmpCurve),
        (EnvelopeFamily::Filter, ATTACK) => Some(T::FilterAttack),
        (EnvelopeFamily::Filter, DECAY) => Some(T::FilterDecay),
        (EnvelopeFamily::Filter, SUSTAIN) => Some(T::FilterSustain),
        (EnvelopeFamily::Filter, RELEASE) => Some(T::FilterRelease),
        (EnvelopeFamily::Filter, DELAY) => Some(T::FilterDelay),
        (EnvelopeFamily::Filter, HOLD) => Some(T::FilterHold),
        (EnvelopeFamily::Filter, CURVE) => Some(T::FilterCurve),
        (EnvelopeFamily::Modulation, ATTACK) => Some(T::ModAttack),
        (EnvelopeFamily::Modulation, DECAY) => Some(T::ModDecay),
        (EnvelopeFamily::Modulation, SUSTAIN) => Some(T::ModSustain),
        (EnvelopeFamily::Modulation, RELEASE) => Some(T::ModRelease),
        (EnvelopeFamily::Modulation, DELAY) => Some(T::ModDelay),
        (EnvelopeFamily::Modulation, HOLD) => Some(T::ModHold),
        (EnvelopeFamily::Modulation, CURVE) => Some(T::ModCurve),
        _ => None,
    }
}

fn parameter_cycler_width(
    ui: &mut Ui,
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
    value: &mut f64,
    salt: &str,
    width: f32,
) -> bool {
    let Some(description) = descriptor(parameters, id) else {
        return false;
    };
    ParameterCycler::from_descriptor(description, value, salt)
        .width(width)
        .show(ui)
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
    if ui.available_width() < 220.0 {
        micro_label(ui, description.name, palette.text_4);
        ParameterSelector::from_descriptor(description, value, salt)
            .width(ui.available_width())
            .show(ui)
    } else {
        ui.horizontal(|ui| {
            micro_label(ui, description.name, palette.text_4);
            ParameterSelector::from_descriptor(description, value, salt).show(ui)
        })
        .inner
    }
}

fn knob_tone(parameters: &'static [ParameterDescriptor], id: ParameterId) -> KnobTone {
    let amplitude = (parameters == OSC_PARAMETERS) && (id == OSC_FM_AMOUNT || id == OSC_FEEDBACK);
    let expression = (parameters == Filter::PARAMETERS) && (id == Q || id == FILTER_ENV_DEPTH);
    if amplitude || expression || parameters == LFO_PARAMETERS {
        KnobTone::Amber
    } else {
        KnobTone::Accent
    }
}

fn parameter_knob(
    ui: &mut Ui,
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
    value: &mut f64,
) -> bool {
    parameter_knob_with_target(ui, parameters, id, value, modulation_target_for(parameters, id))
}

fn parameter_knob_with_target(
    ui: &mut Ui,
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
    value: &mut f64,
    target: Option<ModulationTarget>,
) -> bool {
    let Some(description) = descriptor(parameters, id) else {
        return false;
    };
    if description.kind != ParameterKind::Number {
        return false;
    }
    let mut knob = Knob::from_descriptor(description, value).tone(knob_tone(parameters, id));
    if let Some(label) = knob_short_label(parameters, id) {
        knob = knob.short_label(label);
    }
    knob = attach_modulation_menu(knob, ui, target);
    knob.show(ui)
}

fn parameter_envelope_knob(ui: &mut Ui, family: EnvelopeFamily, id: ParameterId, value: &mut f64) -> bool {
    let Some(description) = descriptor(Envelope::PARAMETERS, id) else {
        return false;
    };
    if description.kind != ParameterKind::Number {
        return false;
    }
    let mut knob = Knob::from_descriptor(description, value).width(52.0);
    knob = attach_modulation_menu(knob, ui, envelope_target(family, id));
    knob.show(ui)
}

fn parameter_envelope_bar(
    ui: &mut Ui,
    family: EnvelopeFamily,
    id: ParameterId,
    value: &mut f64,
    width: f32,
) -> bool {
    let Some(description) = descriptor(Envelope::PARAMETERS, id) else {
        return false;
    };
    if description.kind != ParameterKind::Number {
        return false;
    }
    let mut slider = TextSlider::from_descriptor(description, value)
        .width(width)
        .compact();
    if let Some(target) = envelope_target(family, id) {
        slider = slider.modulation(mod_depth(ui, target));
        if let Some(menu) = modulation_menu_for(ui, target) {
            slider = slider.modulation_menu(menu);
        }
    }
    slider.show(ui)
}

fn envelope_extra_menu(
    ui: &mut Ui,
    family: EnvelopeFamily,
    envelope: &mut EnvelopeControls,
    changed: &mut bool,
) {
    let menu = compact_menu_button(ui, "…", |ui| {
        ui.set_min_width(180.0);
        *changed |= parameter_envelope_knob(ui, family, DELAY, &mut envelope.delay_ms);
        *changed |= parameter_envelope_knob(ui, family, HOLD, &mut envelope.hold_ms);
        *changed |= parameter_envelope_knob(ui, family, CURVE, &mut envelope.curve_percent);
    });
    menu.response.on_hover_text("Delay, hold and curve");
}

fn parameter_knob_width(
    ui: &mut Ui,
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
    value: &mut f64,
    width: f32,
) -> bool {
    let Some(description) = descriptor(parameters, id) else {
        return false;
    };
    if description.kind != ParameterKind::Number {
        return false;
    }
    let mut knob = Knob::from_descriptor(description, value)
        .width(width)
        .tone(knob_tone(parameters, id));
    if let Some(label) = knob_short_label(parameters, id) {
        knob = knob.short_label(label);
    }
    knob = attach_modulation_menu(knob, ui, modulation_target_for(parameters, id));
    knob.show(ui)
}

fn parameter_knob_narrow(
    ui: &mut Ui,
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
    value: &mut f64,
    target: Option<ModulationTarget>,
    width: f32,
) -> bool {
    let Some(description) = descriptor(parameters, id) else {
        return false;
    };
    if description.kind != ParameterKind::Number {
        return false;
    }
    let mut knob = Knob::from_descriptor(description, value)
        .small()
        .width(width)
        .tone(knob_tone(parameters, id));
    if let Some(label) = knob_short_label(parameters, id) {
        knob = knob.short_label(label);
    }
    knob = attach_modulation_menu(knob, ui, target);
    knob.show(ui)
}

fn parameter_level_bar(
    ui: &mut Ui,
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
    value: &mut f64,
    label: &str,
    width: f32,
) -> bool {
    let Some(description) = descriptor(parameters, id) else {
        return false;
    };
    if description.kind != ParameterKind::Number {
        return false;
    }
    let mut bar = LevelBar::from_descriptor(description, value)
        .label(label)
        .width(width);
    if let Some(target) = modulation_target_for(parameters, id) {
        bar = bar.modulation(mod_depth(ui, target));
        if let Some(menu) = modulation_menu_for(ui, target) {
            bar = bar.modulation_menu(menu);
        }
    }
    bar.show(ui)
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
    ParameterSlider::from_descriptor(description, value).show(ui)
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
    ParameterSwitch::from_descriptor(description, on).show(ui)
}

fn buffer_label(frames: Option<u32>) -> String {
    frames.map_or_else(
        || "System default".to_owned(),
        |frames| format!("{frames} frames"),
    )
}

fn diagnostic_card(ui: &mut Ui, audio: &AudioUi, actions: &mut Vec<Action>) {
    widgets::card(ui, |ui| {
        let palette = theme::palette(ui.ctx());
        let (errors, dropped, clipped, installed, rejected, late_callbacks, max_gap_nanos) =
            audio.handle.as_ref().map_or((0, 0, 0, 0, 0, 0, 0), |handle| {
                let status = handle.status();
                (
                    status.errors(),
                    status.dropped_events(),
                    status.clipped(),
                    status.installed_plans(),
                    status.rejected_plans(),
                    status.callback_gaps(),
                    status.callback_max_gap_nanos(),
                )
            });
        ui.horizontal(|ui| {
            micro_label(ui, "diagnostics", palette.text_2);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (label, tone) = if errors > 0 {
                    (format!("{errors} errors"), Tone::Danger)
                } else {
                    ("0 errors".to_owned(), Tone::Ok)
                };
                state_pill(ui, &label, tone);
            });
        });
        ui.add_space(6.0);
        egui::Grid::new("audio-diagnostics")
            .num_columns(2)
            .spacing([18.0, 4.0])
            .show(ui, |ui| {
                info_row(ui, "device errors", &errors.to_string());
                info_row(ui, "dropped events", &dropped.to_string());
                info_row(ui, "late callbacks", &late_callbacks.to_string());
                info_row(
                    ui,
                    "largest callback gap",
                    &format!("{:.1} ms", max_gap_nanos as f64 / 1_000_000.0),
                );
                info_row(ui, "samples above 0 dBFS", &clipped.to_string());
                info_row(
                    ui,
                    "graphs installed · rejected",
                    &format!("{installed} · {rejected}"),
                );
            });
        if errors > 0 {
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "The device reported an error. Close the output and open it again; this \
                     layer does not try to recover inside the callback.",
                )
                .size(theme::CAPTION)
                .color(palette.warn),
            );
        }
        if audio.starting {
            ui.add_space(4.0);
            caption(ui, "Opening the device and preparing the engine…");
        }
        ui.add_space(6.0);
        if widgets::button_with(ui, ButtonKind::Ghost, Some(Icon::Rows), "Open diagnostics", true).clicked() {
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
            ("closed", Tone::Slate)
        } else if clip_latched {
            ("clip", Tone::Danger)
        } else if signal_on {
            ("sounding", Tone::Ok)
        } else {
            ("silent", Tone::Slate)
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
            micro_label(ui, "output level", palette.text_2);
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
            "1 sample above 0 dBFS".to_owned()
        } else {
            format!("{clipped} samples above 0 dBFS")
        };
        let note = if reading.is_some() {
            format!(
                "Peak held {} dBFS · {clip_text} · the latch is UI-side.",
                format_db(hold)
            )
        } else {
            "No output open · the output opens silent.".to_owned()
        };
        ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(egui::Vec2::splat(6.0), egui::Sense::hover());
            ui.painter().circle_filled(dot.center(), 3.0, dot_colour);
            caption(ui, &note);
            if clip_latched
                && ui
                    .link(RichText::new("clear").size(theme::MICRO).color(palette.accent))
                    .clicked()
            {
                clear = true;
            }
        });
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            chip(ui, &format!("{nodes} nodes"), Tone::Na);
            chip(
                ui,
                &if rejected == 0 {
                    "0 rejected".to_owned()
                } else {
                    format!("{rejected} rejected")
                },
                if rejected == 0 { Tone::Ok } else { Tone::Warn },
            );
            chip(
                ui,
                if prepared_changed {
                    "change prepared"
                } else {
                    "current plan stable"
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
        Tail::Unbounded => "free".to_owned(),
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
        let mut audio = AudioUi::default();
        audio.patch_name = "Changed".to_owned();
        audio.filter_cutoff_hz = 12_345.0;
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
        let mut audio = AudioUi::default();
        audio.midi_selected = vec!["Keys".to_owned()];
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
        let mut audio = AudioUi::default();
        audio.patch_name = "Glass/Horizon".to_owned();
        audio.helm_io_dir = "downloads".to_owned();
        audio.patch_browser_open = true;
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
