//! The playable keyboard: its note-event shape, key geometry, pointer/keyboard interaction and
//! drawing.

use crate::theme::{self};
use egui::{Align2, Color32, CursorIcon, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2};

/// One note event a [`KeyboardView`] emitted this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum KeyboardEvent {
    /// A key went down.
    NoteOn {
        /// The MIDI note number.
        note: u8,
        /// The keyboard's velocity, clamped to `0..=1`.
        velocity: f64,
    },
    /// A key came up.
    NoteOff {
        /// The MIDI note number.
        note: u8,
    },
}

/// A playable on-screen keyboard.
///
/// The view paints four octaves by default starting at C3 and returns the note events the
/// pointer produced this frame. It owns no note state: the caller applies the events to its
/// allocator and passes the notes that should stay highlighted. A press, a drag to another key
/// and a release produce a note-off before the next note-on, so a caller can apply the events
/// in order without tracking the pointer itself.
pub struct KeyboardView<'a> {
    held: &'a [bool],
    lowest: u8,
    octaves: usize,
    height: f32,
    velocity: f64,
}

pub(super) const WHITE_INDEX: [Option<usize>; 12] = [
    Some(0),
    None,
    Some(1),
    None,
    Some(2),
    Some(3),
    None,
    Some(4),
    None,
    Some(5),
    None,
    Some(6),
];

pub(super) const BLACK_ANCHOR: [Option<usize>; 12] = [
    None,
    Some(0),
    None,
    Some(1),
    None,
    None,
    Some(3),
    None,
    Some(4),
    None,
    Some(5),
    None,
];

impl<'a> KeyboardView<'a> {
    /// A keyboard highlighting notes from `held`; index `n` is MIDI note `n`.
    #[must_use]
    pub fn new(held: &'a [bool]) -> Self {
        Self {
            held,
            lowest: 48,
            octaves: 4,
            height: 64.0,
            velocity: 0.8,
        }
    }

    /// Start the keyboard at the C at or below `lowest`.
    #[must_use]
    pub fn lowest(mut self, lowest: u8) -> Self {
        self.lowest = lowest - (lowest % 12);
        self
    }

    /// How many octaves the keyboard spans; clamped to `1..=8` and to the MIDI range.
    #[must_use]
    pub fn octaves(mut self, octaves: usize) -> Self {
        self.octaves = octaves.clamp(1, 8);
        self
    }

    /// The keyboard's height in pixels.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.clamp(28.0, 240.0);
        self
    }

    /// The velocity reported for a new note, clamped to `0..=1`.
    #[must_use]
    pub fn velocity(mut self, velocity: f64) -> Self {
        self.velocity = if velocity.is_finite() {
            velocity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self
    }

    /// Draw the keyboard and return the events this frame produced.
    pub fn show(self, ui: &mut Ui) -> Vec<KeyboardEvent> {
        let palette = theme::palette(ui.ctx());
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), self.height),
            Sense::click_and_drag(),
        );
        let octaves = self.octaves.min((128 - self.lowest) as usize / 12).max(1);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Keyboard,
                true,
                format!(
                    "Keyboard: {octaves} octaves from C{}",
                    (self.lowest / 12) as i32 - 1
                ),
            )
        });
        let _ = response.on_hover_cursor(CursorIcon::PointingHand);
        let white_count = octaves * 7;
        let white_width = rect.width() / white_count as f32;
        let black_height = rect.height() * 0.62;
        let note_rect = |note_index: usize| -> Option<(Rect, bool)> {
            let octave = note_index / 12;
            let semitone = note_index % 12;
            if let Some(anchor) = BLACK_ANCHOR[semitone] {
                let centre = rect.left() + (octave * 7 + anchor + 1) as f32 * white_width;
                let width = white_width * 0.62;
                let key = Rect::from_min_size(
                    pos2(centre - width * 0.5, rect.top()),
                    Vec2::new(width, black_height),
                );
                Some((key, false))
            } else {
                let white = WHITE_INDEX[semitone]?;
                let x = rect.left() + (octave * 7 + white) as f32 * white_width;
                Some((
                    Rect::from_min_size(pos2(x, rect.top()), Vec2::new(white_width, rect.height())),
                    true,
                ))
            }
        };
        let note_count = octaves * 12;
        let held = |note_index: usize| -> bool {
            self.lowest as usize + note_index < 128
                && self
                    .held
                    .get(self.lowest as usize + note_index)
                    .copied()
                    .unwrap_or(false)
        };
        let painter = ui.painter().with_clip_rect(rect);
        for note_index in 0..note_count {
            if WHITE_INDEX[note_index % 12].is_none() {
                continue;
            }
            let Some((key, _)) = note_rect(note_index) else {
                continue;
            };
            let on = held(note_index);
            painter.rect_filled(
                key.shrink(0.5),
                egui::CornerRadius::same(2),
                if on {
                    palette.accent_2
                } else {
                    Color32::from_rgb(0xDA, 0xE3, 0xEF)
                },
            );
            painter.rect_stroke(
                key.shrink(0.5),
                egui::CornerRadius::same(2),
                Stroke::new(1.0, Color32::from_rgb(0x8F, 0xA0, 0xB6)),
                egui::StrokeKind::Inside,
            );
            let semitone = note_index % 12;
            if semitone == 0 {
                let midi = self.lowest as usize + note_index;
                let octave = (midi / 12) as i32 - 1;
                painter.text(
                    pos2(key.center().x, key.bottom() - 10.0),
                    Align2::CENTER_CENTER,
                    format!("C{octave}"),
                    FontId::new(8.5, egui::FontFamily::Monospace),
                    Color32::from_rgb(0x2B, 0x3A, 0x4D),
                );
            }
        }
        for note_index in 0..note_count {
            if BLACK_ANCHOR[note_index % 12].is_none() {
                continue;
            }
            let Some((key, _)) = note_rect(note_index) else {
                continue;
            };
            let on = held(note_index);
            painter.rect_filled(
                key,
                egui::CornerRadius::same(2),
                if on {
                    palette.accent
                } else {
                    Color32::from_rgb(0x1D, 0x29, 0x39)
                },
            );
        }

        let active_id =
            ui.make_persistent_id(("vn-audio-keyboard", self.lowest, octaves, rect.left() as i32));
        let mut active: Option<u8> = ui.ctx().data(|data| data.get_temp(active_id)).unwrap_or(None);
        let mut events = Vec::new();
        let hit = |position: Pos2| -> Option<u8> {
            if !rect.contains(position) {
                return None;
            }
            for note_index in 0..note_count {
                if BLACK_ANCHOR[note_index % 12].is_none() {
                    continue;
                }
                if let Some((key, _)) = note_rect(note_index)
                    && key.contains(position)
                {
                    return Some(self.lowest + note_index as u8);
                }
            }
            for note_index in 0..note_count {
                if WHITE_INDEX[note_index % 12].is_none() {
                    continue;
                }
                if let Some((key, _)) = note_rect(note_index)
                    && key.contains(position)
                {
                    return Some(self.lowest + note_index as u8);
                }
            }
            None
        };
        let down = ui.input(|input| input.pointer.primary_down());
        let next = if down {
            ui.input(|input| input.pointer.interact_pos()).and_then(hit)
        } else {
            None
        };
        if next != active {
            if let Some(previous) = active {
                events.push(KeyboardEvent::NoteOff { note: previous });
            }
            if let Some(note) = next {
                events.push(KeyboardEvent::NoteOn {
                    note,
                    velocity: self.velocity,
                });
            }
            active = next;
            ui.ctx().data_mut(|data| data.insert_temp(active_id, active));
        }
        // A release outside the widget still has to close the note the press opened.
        if !down && active.is_some() {
            if let Some(previous) = active {
                events.push(KeyboardEvent::NoteOff { note: previous });
            }
            active = None;
            ui.ctx().data_mut(|data| data.insert_temp(active_id, active));
        }
        events
    }
}
