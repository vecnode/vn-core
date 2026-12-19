//! Output metering: the stereo meter, peak/level helpers, frame/time formatting and the
//! dB conversion used by the Analysis and Signal surfaces.

use egui::{RichText, Ui};

use vn_audio::Tail;

use crate::audio::MeterReading;
use crate::theme;
use crate::widgets::{self, Tone};

use super::*;

/// Draw the output meter and return whether its clip latch was cleared.
pub(crate) fn output_meter(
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

pub(crate) fn meter_value(peak: f64) -> f64 {
    if peak > 0.0 && to_db(peak) >= METER_FLOOR_DB {
        peak
    } else {
        0.0
    }
}

pub(crate) fn level_fraction(peak: f64) -> f32 {
    if peak > 0.0 {
        (((to_db(peak) - METER_FLOOR_DB) / -METER_FLOOR_DB).clamp(0.0, 1.0)) as f32
    } else {
        0.0
    }
}

pub(crate) fn frames_to_ms(frames: usize, sample_rate: u32) -> f64 {
    if sample_rate == 0 {
        0.0
    } else {
        frames as f64 * 1_000.0 / f64::from(sample_rate)
    }
}

pub(crate) fn tail_text(tail: Tail, sample_rate: u32) -> String {
    match tail {
        Tail::Frames(0) => "0".to_owned(),
        Tail::Frames(frames) => {
            let frames = usize::try_from(frames).unwrap_or(usize::MAX);
            format!("{:.1} ms", frames_to_ms(frames, sample_rate))
        }
        Tail::Unbounded => "free".to_owned(),
    }
}

pub(crate) fn format_db(peak: f64) -> String {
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

pub(crate) fn to_db(peak: f64) -> f64 {
    if peak > 0.0 {
        20.0 * peak.log10()
    } else {
        f64::NEG_INFINITY
    }
}
