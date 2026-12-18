//! Page chrome and the small shared vocabulary for the Audio page.
//!
//! The dense labels, cards, chips, compact dropdowns, engine rows, page headers and the
//! state/meter formatting helpers live here so the feature modules do not each grow a
//! private copy. Every item is internal to this page; the public `vn-ui` kit stays the
//! shared design system and this file only holds the Audio page's tighter presentation.

use egui::{RichText, Ui};

use vn_audio::{
    MODULATION_SOURCE_AFTERTOUCH, MODULATION_SOURCE_AMPLITUDE_ENVELOPE, MODULATION_SOURCE_FILTER_ENVELOPE,
    MODULATION_SOURCE_GATE, MODULATION_SOURCE_KEY, MODULATION_SOURCE_LFO_1, MODULATION_SOURCE_LFO_2,
    MODULATION_SOURCE_MOD_WHEEL, MODULATION_SOURCE_MODULATION_ENVELOPE, MODULATION_SOURCE_PITCH_WHEEL,
    MODULATION_SOURCE_POLY_LFO, MODULATION_SOURCE_RANDOM, MODULATION_SOURCE_STEP_SEQUENCER,
    MODULATION_SOURCE_TIMBRE, MODULATION_SOURCE_VELOCITY,
};

use crate::action::{Action, Screen};
use crate::audio::AudioUi;
use crate::icons::Icon;
use crate::theme;
use crate::widgets::{self, ButtonKind, Tone};

use super::*;

/// The bottom of the meter's scale; anything quieter reads as silence.
pub(crate) const METER_FLOOR_DB: f64 = -60.0;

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

pub(crate) fn audio_status_chips(
    ui: &mut Ui,
    sample_rate: u32,
    buffer_frames: Option<u32>,
    open: bool,
    sounding: bool,
) {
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
pub(crate) fn micro_label(ui: &mut Ui, text: &str, colour: egui::Color32) {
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
pub(crate) fn caption(ui: &mut Ui, text: &str) {
    let palette = theme::palette(ui.ctx());
    ui.label(RichText::new(text).size(8.5).color(palette.text_3));
}

/// A small monospace caption, for codes and measurements.
pub(crate) fn mono_caption(ui: &mut Ui, text: &str, colour: egui::Color32) {
    ui.label(
        RichText::new(text)
            .font(egui::FontId::new(7.5, egui::FontFamily::Monospace))
            .color(colour),
    );
}

/// A section heading for the Audio page, a step below the kit's to keep both tabs compact.
pub(crate) fn audio_section(ui: &mut Ui, title: &str, hint: Option<&str>, lead: Option<&str>) {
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
pub(crate) fn synth_card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    synth_card_focus(ui, false, add)
}

/// A Synth card, optionally carrying the Signal Deck's accent focus ring.
pub(crate) fn synth_card_focus<R>(ui: &mut Ui, focused: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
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
pub(crate) fn chip(ui: &mut Ui, text: &str, tone: Tone) {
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
pub(crate) fn compact_dropdown<T>(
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
pub(crate) fn arp_switch(ui: &mut Ui, on: bool) -> bool {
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
pub(crate) fn compact_bar_dropdown<T>(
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
pub(crate) fn stat_value(ui: &mut Ui, text: &str) {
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
pub(crate) fn row_rule(ui: &mut Ui) {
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
pub(crate) fn engine_row(ui: &mut Ui, title: &str, meta: &str, support: &str, add: impl FnOnce(&mut Ui)) {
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
pub(crate) enum EngineRowsLast {
    Graph,
    Drops,
}

pub(crate) fn engine_rows(ui: &mut Ui, audio: &mut AudioUi, last: EngineRowsLast) {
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

/// The mod buttons and source meters: a display name and its readback slot.
pub(crate) const MOD_SOURCES: [(&str, usize); 15] = [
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
pub(crate) fn compact_menu_button<R>(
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

pub(crate) fn mod_source_parts(label: &str) -> (&str, &str) {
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

pub(crate) fn info_button(ui: &mut Ui, text: &str) -> egui::Response {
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
pub(crate) enum ModulePower {
    /// The module has no bypass; its power icon is always on and not clickable.
    AlwaysOn,
    /// The module's power can be toggled, and the flag is its current state.
    Toggle(bool),
}

pub(crate) fn card_header(ui: &mut Ui, title: &str, meta: &str) {
    let _ = module_header(ui, title, meta, "", ModulePower::AlwaysOn);
}

pub(crate) fn card_header_info(ui: &mut Ui, title: &str, meta: &str, info: &str) {
    let _ = module_header(ui, title, meta, info, ModulePower::AlwaysOn);
}

/// Draw a module header with Helm's top-left power mark and a centered uppercase title.
///
/// The meta line and the explanation are no longer painted into the title row: they live in
/// hover and accessible labels, while the title itself is the only painted header text. A
/// module with a bypass uses [`ModulePower::Toggle`] and returns whether the power control was
/// activated; an always-on module paints the same on mark without a click target.
pub(crate) fn module_header(ui: &mut Ui, title: &str, meta: &str, info: &str, power: ModulePower) -> bool {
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
pub(crate) fn card_header_info_power(ui: &mut Ui, title: &str, meta: &str, info: &str, on: bool) -> bool {
    module_header(ui, title, meta, info, ModulePower::Toggle(on))
}

pub(crate) fn buffer_label(frames: Option<u32>) -> String {
    frames.map_or_else(
        || "System default".to_owned(),
        |frames| format!("{frames} frames"),
    )
}

pub(crate) fn diagnostic_card(ui: &mut Ui, audio: &AudioUi, actions: &mut Vec<Action>) {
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

pub(crate) fn info_row(ui: &mut Ui, label: &str, value: &str) {
    micro_label(ui, label, theme::palette(ui.ctx()).text_4);
    ui.label(
        RichText::new(value)
            .size(12.0)
            .color(theme::palette(ui.ctx()).text_2),
    );
    ui.end_row();
}

pub(crate) fn state_pill(ui: &mut Ui, text: &str, tone: Tone) {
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
