//! A bounded MIDI 1.0 byte-stream parser.
//!
//! The parser is pure control-side code: it consumes bytes and returns the channel messages a
//! synthesizer routes, preserving the channel number so an MPE member channel can address one
//! voice. It does not open a device, decode a Standard MIDI File or apply MPE's zone policy.

/// One MIDI channel message, with its channel kept as `0..=15`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MidiMessage {
    /// A note started. Note-on with velocity zero is decoded as [`NoteOff`](Self::NoteOff).
    NoteOn {
        /// The MIDI channel.
        channel: u8,
        /// The MIDI note.
        note: u8,
        /// The velocity, `0..=1`.
        velocity: f64,
    },
    /// A note stopped.
    NoteOff {
        /// The MIDI channel.
        channel: u8,
        /// The MIDI note.
        note: u8,
    },
    /// Per-note (polyphonic) pressure.
    PolyAftertouch {
        /// The MIDI channel.
        channel: u8,
        /// The MIDI note.
        note: u8,
        /// The pressure, `0..=1`.
        pressure: f64,
    },
    /// Channel pressure.
    ChannelAftertouch {
        /// The MIDI channel.
        channel: u8,
        /// The pressure, `0..=1`.
        pressure: f64,
    },
    /// A controller change.
    ControlChange {
        /// The MIDI channel.
        channel: u8,
        /// The controller number.
        controller: u8,
        /// The raw controller value.
        value: u8,
    },
    /// The pitch wheel, normalized to `-1..=1`.
    PitchBend {
        /// The MIDI channel.
        channel: u8,
        /// The normalized bend; the centre value is `0`.
        value: f64,
    },
}

impl MidiMessage {
    /// The channel this message arrived on, `0..=15`.
    #[must_use]
    pub const fn channel(self) -> u8 {
        match self {
            Self::NoteOn { channel, .. }
            | Self::NoteOff { channel, .. }
            | Self::PolyAftertouch { channel, .. }
            | Self::ChannelAftertouch { channel, .. }
            | Self::ControlChange { channel, .. }
            | Self::PitchBend { channel, .. } => channel,
        }
    }
}

/// An incremental MIDI 1.0 parser with running status and SysEx skipping.
#[derive(Debug, Clone)]
pub struct MidiParser {
    status: u8,
    data: [u8; 2],
    used: usize,
    needed: usize,
    sysex: bool,
}

impl MidiParser {
    /// An empty parser.
    #[must_use]
    pub fn new() -> Self {
        Self {
            status: 0,
            data: [0; 2],
            used: 0,
            needed: 0,
            sysex: false,
        }
    }

    /// Forget running status, a partial message and any SysEx state.
    pub fn reset(&mut self) {
        self.status = 0;
        self.data = [0; 2];
        self.used = 0;
        self.needed = 0;
        self.sysex = false;
    }

    /// Feed one byte and return the message it completes, if any.
    pub fn push(&mut self, byte: u8) -> Option<MidiMessage> {
        if byte >= 0xF8 {
            // Real-time bytes may appear anywhere and do not disturb running status.
            return None;
        }
        if byte == 0xF0 {
            self.sysex = true;
            return None;
        }
        if self.sysex {
            if byte == 0xF7 {
                self.sysex = false;
            }
            return None;
        }
        if byte & 0x80 != 0 {
            if (0x80..=0xEF).contains(&byte) {
                self.status = byte;
                self.used = 0;
                self.needed = match byte & 0xF0 {
                    0xC0 | 0xD0 => 1,
                    _ => 2,
                };
            } else {
                self.status = 0;
                self.used = 0;
                self.needed = 0;
            }
            return None;
        }
        if self.status == 0 {
            return None;
        }
        if self.used < self.data.len() {
            self.data[self.used] = byte & 0x7F;
            self.used += 1;
        }
        if self.used < self.needed {
            return None;
        }
        let status = self.status;
        let data = self.data;
        self.used = 0;
        match status & 0xF0 {
            0x80 => Some(MidiMessage::NoteOff {
                channel: status & 0x0F,
                note: data[0],
            }),
            0x90 => {
                let channel = status & 0x0F;
                let note = data[0];
                if data[1] == 0 {
                    Some(MidiMessage::NoteOff { channel, note })
                } else {
                    Some(MidiMessage::NoteOn {
                        channel,
                        note,
                        velocity: f64::from(data[1]) / 127.0,
                    })
                }
            }
            0xA0 => Some(MidiMessage::PolyAftertouch {
                channel: status & 0x0F,
                note: data[0],
                pressure: f64::from(data[1]) / 127.0,
            }),
            0xB0 => Some(MidiMessage::ControlChange {
                channel: status & 0x0F,
                controller: data[0],
                value: data[1],
            }),
            0xD0 => Some(MidiMessage::ChannelAftertouch {
                channel: status & 0x0F,
                pressure: f64::from(data[0]) / 127.0,
            }),
            0xE0 => {
                let raw = i32::from(data[0]) | (i32::from(data[1]) << 7);
                Some(MidiMessage::PitchBend {
                    channel: status & 0x0F,
                    value: f64::from(raw - 8_192) / 8_192.0,
                })
            }
            _ => None,
        }
    }
}

impl Default for MidiParser {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn messages(bytes: &[u8]) -> Vec<MidiMessage> {
        let mut parser = MidiParser::new();
        bytes.iter().filter_map(|byte| parser.push(*byte)).collect()
    }

    #[test]
    fn notes_running_status_and_velocity_zero_are_decoded() {
        let parsed = messages(&[0x90, 60, 100, 64, 0, 0x80, 60, 0]);
        assert_eq!(
            parsed,
            [
                MidiMessage::NoteOn {
                    channel: 0,
                    note: 60,
                    velocity: 100.0 / 127.0
                },
                MidiMessage::NoteOff { channel: 0, note: 64 },
                MidiMessage::NoteOff { channel: 0, note: 60 },
            ]
        );
    }

    #[test]
    fn aftertouch_controllers_and_pitch_bend_keep_their_channel() {
        let parsed = messages(&[0xD2, 64, 0xA3, 60, 127, 0xB4, 74, 99, 0xE5, 0x00, 0x40]);
        assert_eq!(
            parsed,
            [
                MidiMessage::ChannelAftertouch {
                    channel: 2,
                    pressure: 64.0 / 127.0
                },
                MidiMessage::PolyAftertouch {
                    channel: 3,
                    note: 60,
                    pressure: 1.0
                },
                MidiMessage::ControlChange {
                    channel: 4,
                    controller: 74,
                    value: 99
                },
                MidiMessage::PitchBend {
                    channel: 5,
                    value: 0.0
                },
            ]
        );
    }

    #[test]
    fn pitch_bend_covers_the_full_wheel_range() {
        let minimum = messages(&[0xE0, 0, 0]);
        assert_eq!(
            minimum,
            [MidiMessage::PitchBend {
                channel: 0,
                value: -1.0
            }]
        );
        let maximum = messages(&[0xE0, 0x7F, 0x7F]);
        let MidiMessage::PitchBend { value, .. } = maximum[0] else {
            panic!("the parser returned the wrong message");
        };
        assert!(value > 0.99 && value < 1.0);
    }

    #[test]
    fn sysex_is_skipped_and_realtime_bytes_do_not_break_running_status() {
        let mut parser = MidiParser::new();
        assert_eq!(parser.push(0xF0), None);
        assert_eq!(parser.push(0x01), None);
        assert_eq!(parser.push(0xF7), None);
        assert_eq!(parser.push(0x90), None);
        assert_eq!(parser.push(60), None);
        assert_eq!(parser.push(0xF8), None);
        assert_eq!(
            parser.push(100),
            Some(MidiMessage::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100.0 / 127.0
            })
        );
        parser.reset();
        assert_eq!(parser.push(60), None);
    }
}
