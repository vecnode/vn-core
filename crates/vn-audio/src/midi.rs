//! A bounded MIDI 1.0 byte-stream parser.
//!
//! The parser is pure control-side code: it consumes bytes and returns the channel messages a
//! synthesizer routes, preserving the channel number so an MPE member channel can address one
//! voice. It does not open a device, decode a Standard MIDI File or apply MPE's zone policy;
//! it decodes the RPN register selection (CC 101/100) and data entry (CC 6/38) into a typed
//! [`MidiMessage::Rpn`] so the caller can apply a bend range or an MPE Configuration Message.

/// The Registered Parameter Number for pitch-bend sensitivity.
pub const RPN_PITCH_BEND_SENSITIVITY: u16 = 0;
/// The Registered Parameter Number for the MPE Configuration Message.
pub const RPN_MPE_CONFIGURATION: u16 = 6;
/// The RPN null selection (CC 101 = 127, CC 100 = 127).
pub const RPN_NULL: u16 = 0x3FFF;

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
    /// A completed Registered Parameter Number data entry.
    ///
    /// The parser emits one of these instead of a raw [`ControlChange`](Self::ControlChange) for
    /// CC 6 (data entry MSB) and CC 38 (data entry LSB) while an RPN other than
    /// [`RPN_NULL`] is selected. `parameter` is the 14-bit RPN number and `value` is the
    /// assembled 14-bit data entry (MSB in the high seven bits, LSB in the low seven bits).
    /// The RPN selection bytes themselves still arrive as `ControlChange` messages.
    Rpn {
        /// The MIDI channel.
        channel: u8,
        /// The 14-bit Registered Parameter Number, e.g. [`RPN_PITCH_BEND_SENSITIVITY`].
        parameter: u16,
        /// The 14-bit data entry value.
        value: u16,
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
            | Self::PitchBend { channel, .. }
            | Self::Rpn { channel, .. } => channel,
        }
    }
}

/// The per-channel Registered Parameter Number selection and data entry registers.
#[derive(Debug, Clone, Copy)]
struct RpnRegister {
    parameter: u16,
    data_msb: u8,
    data_lsb: u8,
    selected: bool,
}

impl RpnRegister {
    const EMPTY: Self = Self {
        parameter: RPN_NULL,
        data_msb: 0,
        data_lsb: 0,
        selected: false,
    };

    fn clear(&mut self) {
        *self = Self::EMPTY;
    }
}

/// An incremental MIDI 1.0 parser with running status, SysEx skipping and RPN decoding.
#[derive(Debug, Clone)]
pub struct MidiParser {
    status: u8,
    data: [u8; 2],
    used: usize,
    needed: usize,
    sysex: bool,
    rpn: [RpnRegister; 16],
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
            rpn: [RpnRegister::EMPTY; 16],
        }
    }

    /// Forget running status, a partial message, any SysEx state and every RPN register.
    pub fn reset(&mut self) {
        self.status = 0;
        self.data = [0; 2];
        self.used = 0;
        self.needed = 0;
        self.sysex = false;
        for register in &mut self.rpn {
            register.clear();
        }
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
            0xB0 => {
                let channel = status & 0x0F;
                let register = &mut self.rpn[usize::from(channel)];
                match data[0] {
                    101 => {
                        register.parameter = (register.parameter & 0x007F) | (u16::from(data[1]) << 7);
                        register.selected = register.parameter != RPN_NULL;
                    }
                    100 => {
                        register.parameter = (register.parameter & 0x3F80) | u16::from(data[1]);
                        register.selected = register.parameter != RPN_NULL;
                    }
                    98 | 99 => {
                        // An NRPN selection replaces the RPN selection address space.
                        register.selected = false;
                    }
                    6 if register.selected => {
                        register.data_msb = data[1];
                        register.data_lsb = 0;
                        return Some(MidiMessage::Rpn {
                            channel,
                            parameter: register.parameter,
                            value: u16::from(register.data_msb) << 7,
                        });
                    }
                    38 if register.selected => {
                        register.data_lsb = data[1];
                        return Some(MidiMessage::Rpn {
                            channel,
                            parameter: register.parameter,
                            value: (u16::from(register.data_msb) << 7) | u16::from(register.data_lsb),
                        });
                    }
                    _ => {}
                }
                Some(MidiMessage::ControlChange {
                    channel,
                    controller: data[0],
                    value: data[1],
                })
            }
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
    fn rpn_bend_range_and_mpe_configuration_decode_after_selection() {
        let parsed = messages(&[
            0xB0, 101, 0, 0xB0, 100, 0, 0xB0, 6, 7, 0xB0, 38, 100, 0xB1, 101, 0, 0xB1, 100, 6, 0xB1, 6, 15,
        ]);
        assert_eq!(
            parsed,
            [
                MidiMessage::ControlChange {
                    channel: 0,
                    controller: 101,
                    value: 0
                },
                MidiMessage::ControlChange {
                    channel: 0,
                    controller: 100,
                    value: 0
                },
                MidiMessage::Rpn {
                    channel: 0,
                    parameter: RPN_PITCH_BEND_SENSITIVITY,
                    value: 7 << 7
                },
                MidiMessage::Rpn {
                    channel: 0,
                    parameter: RPN_PITCH_BEND_SENSITIVITY,
                    value: (7 << 7) | 100
                },
                MidiMessage::ControlChange {
                    channel: 1,
                    controller: 101,
                    value: 0
                },
                MidiMessage::ControlChange {
                    channel: 1,
                    controller: 100,
                    value: 6
                },
                MidiMessage::Rpn {
                    channel: 1,
                    parameter: RPN_MPE_CONFIGURATION,
                    value: 15 << 7
                },
            ]
        );
    }

    #[test]
    fn rpn_null_and_nrpn_selection_do_not_emit_data_entry() {
        let parsed = messages(&[
            0xB0, 101, 0, 0xB0, 100, 0, 0xB0, 101, 127, 0xB0, 100, 127, 0xB0, 6, 7,
        ]);
        assert!(matches!(
            parsed.last(),
            Some(MidiMessage::ControlChange {
                controller: 6,
                value: 7,
                ..
            })
        ));
        assert!(
            !parsed
                .iter()
                .any(|message| matches!(message, MidiMessage::Rpn { .. }))
        );

        let parsed = messages(&[0xB2, 101, 0, 0xB2, 100, 0, 0xB2, 99, 1, 0xB2, 6, 9]);
        assert!(
            !parsed
                .iter()
                .any(|message| matches!(message, MidiMessage::Rpn { .. }))
        );
        assert!(matches!(
            parsed.last(),
            Some(MidiMessage::ControlChange {
                controller: 6,
                value: 9,
                ..
            })
        ));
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
