//! The Helm-band instrument bar and its blocks: brand, patch header, output, device
//! transport, master, arpeggiator and the inline value editor.

use egui::{RichText, Ui};

use vn_audio::{
    ArpPattern, MASTER_GAIN_DB, Mixer, ModulationTarget, PATTERN_BPM, STEP_SEQUENCER_PARAMETERS, TempoSync,
};

use crate::action::Action;
use crate::audio::{AudioUi, MeterReading};
use crate::domain::settings::Theme;
use crate::icons::Icon;
use crate::theme;
use crate::widgets::{self, ButtonKind};
use vn_ui::audio::{Knob, ScopeView};

use super::*;

pub(crate) fn synth_instrument_bar(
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
pub(crate) fn synth_brand_block(ui: &mut Ui, width: f32) {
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
pub(crate) fn synth_bar_actions(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>, width: f32) {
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
pub(crate) const INSTRUMENT_BLOCK_HEIGHT: f32 = 60.0;

/// The content width at which the whole instrument bar returns to one band.
///
/// This is the page content width, including the bar frame's two 10 px horizontal margins.
/// Below it the bar folds to two rows; below 760 px it stacks.
pub(crate) const INSTRUMENT_BAR_MARGIN_X: f32 = 10.0;

pub(crate) const INSTRUMENT_BAR_TWO_ROW_WIDTH: f32 = 760.0;

pub(crate) const INSTRUMENT_BAR_GAP: f32 = 10.0;

pub(crate) const INSTRUMENT_BRAND_WIDTH: f32 = 92.0;

pub(crate) const INSTRUMENT_PATCH_MIN_WIDTH: f32 = 244.0;

pub(crate) const INSTRUMENT_PATCH_MAX_WIDTH: f32 = 310.0;

pub(crate) const INSTRUMENT_OUTPUT_MIN_WIDTH: f32 = 180.0;

pub(crate) const INSTRUMENT_DEVICE_WIDTH: f32 = 92.0;

pub(crate) const INSTRUMENT_MASTER_WIDTH: f32 = 110.0;

pub(crate) const INSTRUMENT_ARP_WIDTH: f32 = 216.0;

pub(crate) const INSTRUMENT_ACTIONS_WIDTH: f32 = 58.0;

/// Everything on the bar except the patch and the monitor, including the six gaps.
pub(crate) const INSTRUMENT_BAR_FIXED_WIDTH: f32 = INSTRUMENT_BRAND_WIDTH
    + INSTRUMENT_DEVICE_WIDTH
    + INSTRUMENT_MASTER_WIDTH
    + INSTRUMENT_ARP_WIDTH
    + INSTRUMENT_ACTIONS_WIDTH
    + INSTRUMENT_BAR_GAP * 6.0;

/// The smallest content width that still holds the one-band bar.
pub(crate) const INSTRUMENT_BAR_ONE_ROW_WIDTH: f32 = INSTRUMENT_BAR_FIXED_WIDTH
    + INSTRUMENT_PATCH_MIN_WIDTH
    + INSTRUMENT_OUTPUT_MIN_WIDTH
    + 2.0 * INSTRUMENT_BAR_MARGIN_X;

/// The output monitor: a nested card with the scope, the two channel peaks and live state.
///
/// The bar's monitor follows the mockup rather than the wider page charts: the scope is bare
/// (the card is the surface) and each channel has its own bar and true peak reading.
pub(crate) fn synth_output_block(ui: &mut Ui, audio: &AudioUi, meter: Option<MeterReading>, width: f32) {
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
pub(crate) fn synth_meter_row(ui: &mut Ui, label: &str, peak: f64, palette: &theme::Palette) {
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
pub(crate) fn synth_transport_block(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>, width: f32) {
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
pub(crate) fn synth_master_block(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool, width: f32) {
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
pub(crate) fn synth_arp_strip(ui: &mut Ui, audio: &mut AudioUi, changed: &mut bool, width: f32) {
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
pub(crate) struct InlineValue<'a> {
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

pub(crate) fn inline_value_text(value: f64, unit: &str, decimals: usize) -> String {
    let number = format!("{value:.decimals$}");
    if unit.is_empty() {
        number
    } else if unit == "%" {
        format!("{number}%")
    } else {
        format!("{number} {unit}")
    }
}

pub(crate) fn inline_fraction(value: f64, min: f64, max: f64, logarithmic: bool) -> f64 {
    let fraction = if logarithmic && min > 0.0 && max > 0.0 {
        (value / min).ln() / (max / min).ln()
    } else if max > min {
        (value - min) / (max - min)
    } else {
        0.0
    };
    fraction.clamp(0.0, 1.0)
}

pub(crate) fn inline_from_fraction(fraction: f64, min: f64, max: f64, logarithmic: bool) -> f64 {
    let fraction = fraction.clamp(0.0, 1.0);
    if logarithmic && min > 0.0 && max > 0.0 {
        min * (max / min).powf(fraction)
    } else {
        min + (max - min) * fraction
    }
}
