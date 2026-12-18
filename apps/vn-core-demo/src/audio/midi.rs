//! MIDI and MPE handling: note events, channel expression, RPNs, the MIDI parser and the
//! MIDI-learn target mapping. The methods live on [`AudioUi`] and are kept out of `state` so
//! the byte protocol has one file of its own.

use vn_audio::{
    ARP_AFTERTOUCH, ARP_MOD_WHEEL, ARP_MODE, ARP_NOTE_OFF, ARP_NOTE_ON, ARP_NOTE_VELOCITY, ARP_PITCH_BEND,
    ARP_PITCH_WHEEL, ARP_POLYPHONY, ARP_TIMBRE, ATTACK, CURVE, CUTOFF, DECAY, DELAY, DELAY_FEEDBACK,
    DELAY_MIX, DELAY_PARAMETERS, DELAY_TIME_MS, DISTORTION_DRIVE, DISTORTION_MIX, DISTORTION_PARAMETERS,
    Envelope, FILTER_BLEND, FILTER_DRIVE, FILTER_ENV_DEPTH, FILTER_KEYTRACK, FORMANT_PARAMETERS, FORMANT_X,
    FORMANT_Y, Filter, HOLD, LFO_DEPTH, LFO_PARAMETERS, LFO_RATE, MASTER_GAIN_DB, MAX_VOICES, MidiMessage,
    Mixer, ModulationTarget, OSC_B_DETUNE, OSC_B_LEVEL, OSC_B_TRANSPOSE, OSC_B_TUNE, OSC_DETUNE,
    OSC_FEEDBACK, OSC_FEEDBACK_TRANSPOSE, OSC_FEEDBACK_TUNE, OSC_FM_AMOUNT, OSC_LEVEL, OSC_NOISE_LEVEL,
    OSC_PARAMETERS, OSC_PORTAMENTO_MS, OSC_PULSE_WIDTH, OSC_SATURATION, OSC_SUB_LEVEL, OSC_SUB_SHUFFLE,
    OSC_TRANSPOSE, OSC_TUNE, Q, RELEASE, REVERB_DAMPING, REVERB_FEEDBACK, REVERB_MIX, REVERB_PARAMETERS,
    RPN_MPE_CONFIGURATION, RPN_PITCH_BEND_SENSITIVITY, STUTTER_PARAMETERS, STUTTER_RATE,
    STUTTER_RESAMPLE_RATE, STUTTER_SOFTNESS, SUSTAIN, ScheduledEvent, VoiceMode, VoicePhase,
    tracked_velocity,
};

use super::model::*;
use super::render::*;
use super::state::*;

impl AudioUi {
    pub(crate) fn note_frame(&self) -> u64 {
        self.handle.as_ref().map_or(0, |handle| {
            handle.status().frames().saturating_add(NOTE_SCHEDULE_LEAD_FRAMES)
        })
    }

    /// Start a note on the Synth graph's allocator.
    ///
    /// The allocator chooses the voice, then the voice atlas turns that assignment into
    /// scheduled frequency and gate events. The events are queued a fixed lead ahead of the
    /// rendered frame so they are still in the future when the callback receives them. A note
    /// pressed while no stream is open updates the page and allocator state but sends nothing.
    pub fn synth_note_on(&mut self, note: u8, velocity: f64) {
        let note = note.min(127);
        if self.handle.is_some()
            && self.tab == AudioTab::Synth
            && self.active_graph != Some(ActiveGraph::Synth)
        {
            self.ensure_graph_for_tab();
        }
        self.synth.pressed[note as usize] = true;
        if self.synth.arp.enabled {
            self.synth.last_note = Some(note);
            if self.synth_active()
                && let (Some(handle), Some(layout)) = (self.handle.as_ref(), self.synth.layout.as_ref())
                && let Some(arp) = layout.arpeggiator()
            {
                let frame = self.note_frame();
                let velocity = if velocity.is_finite() {
                    velocity.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let _ = handle.send_event(ScheduledEvent::new(arp, ARP_NOTE_VELOCITY, frame, velocity));
                let _ = handle.send_event(ScheduledEvent::new(arp, ARP_NOTE_ON, frame, f64::from(note)));
            }
            return;
        }
        let frame = self.note_frame();
        let velocity = tracked_velocity(velocity, self.synth.velocity_track);
        let assignment = self.synth.allocator.note_on(note, velocity);
        self.synth.last_note = Some(assignment.note);
        if !self.synth_active() {
            return;
        }
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        let Some(layout) = self.synth.layout.as_ref() else {
            return;
        };
        let portamento = self.portamento_time(&assignment);
        if let Some(oscillator) = layout.voice(assignment.voice).map(|nodes| nodes.oscillator) {
            let _ = handle.send_event(ScheduledEvent::new(
                oscillator,
                OSC_PORTAMENTO_MS,
                frame,
                portamento,
            ));
        }
        for event in layout.note_on(assignment, frame).as_slice() {
            let _ = handle.send_event(*event);
        }
        if self.synth.aftertouch > 0.0 {
            for event in layout
                .aftertouch(assignment.voice, self.synth.aftertouch, frame)
                .as_slice()
            {
                let _ = handle.send_event(*event);
            }
        }
        if self.synth.pitch_bend != 0.0 {
            for event in layout
                .pitch_bend(
                    assignment.voice,
                    self.synth.pitch_bend * self.synth.pitch_bend_range,
                    frame,
                )
                .as_slice()
            {
                let _ = handle.send_event(*event);
            }
        }
        for event in layout
            .mod_wheel(assignment.voice, self.synth.mod_wheel, frame)
            .as_slice()
        {
            let _ = handle.send_event(*event);
        }
        for event in layout
            .timbre(assignment.voice, self.synth.timbre, frame)
            .as_slice()
        {
            let _ = handle.send_event(*event);
        }
        for event in layout
            .pitch_wheel(assignment.voice, self.synth.pitch_bend, frame)
            .as_slice()
        {
            let _ = handle.send_event(*event);
        }
        self.trigger_shared_retriggers(handle, layout, frame);
    }

    /// Set the channel aftertouch sent to every sounding Synth voice.
    ///
    /// The value is clamped to `0..=1` and also becomes the value applied to the next note-on.
    /// A non-finite value is ignored.
    pub fn set_synth_aftertouch(&mut self, value: f64) {
        if !value.is_finite() {
            return;
        }
        let value = value.clamp(0.0, 1.0);
        self.synth.aftertouch = value;
        self.send_arp_parameter(ARP_AFTERTOUCH, value);
        if !self.synth_active() {
            return;
        }
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        let Some(layout) = self.synth.layout.as_ref() else {
            return;
        };
        let frame = self.note_frame();
        for voice in 0..layout.voice_count() {
            let sounding = self
                .synth
                .allocator
                .voice_state(voice)
                .is_some_and(|state| state.phase != VoicePhase::Idle);
            if !sounding {
                continue;
            }
            for event in layout.aftertouch(voice, value, frame).as_slice() {
                let _ = handle.send_event(*event);
            }
        }
    }

    /// Set the channel pitch bend sent to every sounding Synth voice.
    ///
    /// The value is normalized to `-1..=1`; the selected bend range turns it into semitones.
    /// It also becomes the bend applied to the next note-on. A non-finite value is ignored.
    pub fn set_synth_pitch_bend(&mut self, value: f64) {
        if !value.is_finite() {
            return;
        }
        let value = value.clamp(-1.0, 1.0);
        self.synth.pitch_bend = value;
        self.send_arp_parameter(ARP_PITCH_BEND, value * self.synth.pitch_bend_range);
        self.send_arp_parameter(ARP_PITCH_WHEEL, value);
        if !self.synth_active() {
            return;
        }
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        let Some(layout) = self.synth.layout.as_ref() else {
            return;
        };
        let frame = self.note_frame();
        for voice in 0..layout.voice_count() {
            let sounding = self
                .synth
                .allocator
                .voice_state(voice)
                .is_some_and(|state| state.phase != VoicePhase::Idle);
            if !sounding {
                continue;
            }
            for event in layout
                .pitch_bend(voice, value * self.synth.pitch_bend_range, frame)
                .as_slice()
            {
                let _ = handle.send_event(*event);
            }
            for event in layout.pitch_wheel(voice, value, frame).as_slice() {
                let _ = handle.send_event(*event);
            }
        }
        for event in layout.shared_pitch_wheel(value, frame).as_slice() {
            let _ = handle.send_event(*event);
        }
    }

    /// Set the channel mod wheel sent to every sounding Synth voice.
    ///
    /// The value is clamped to `0..=1` and also becomes the value applied to the next note-on.
    /// A non-finite value is ignored.
    pub fn set_synth_mod_wheel(&mut self, value: f64) {
        if !value.is_finite() {
            return;
        }
        let value = value.clamp(0.0, 1.0);
        self.synth.mod_wheel = value;
        self.send_arp_parameter(ARP_MOD_WHEEL, value);
        if !self.synth_active() {
            return;
        }
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        let Some(layout) = self.synth.layout.as_ref() else {
            return;
        };
        let frame = self.note_frame();
        for voice in 0..layout.voice_count() {
            let sounding = self
                .synth
                .allocator
                .voice_state(voice)
                .is_some_and(|state| state.phase != VoicePhase::Idle);
            if !sounding {
                continue;
            }
            for event in layout.mod_wheel(voice, value, frame).as_slice() {
                let _ = handle.send_event(*event);
            }
        }
        for event in layout.shared_mod_wheel(value, frame).as_slice() {
            let _ = handle.send_event(*event);
        }
    }

    /// Set the channel-wide MPE timbre (CC 74) sent to every sounding Synth voice.
    ///
    /// The value is clamped to `0..=1` and also becomes the value applied to the next note-on.
    /// A non-finite value is ignored.
    pub fn set_synth_timbre(&mut self, value: f64) {
        if !value.is_finite() {
            return;
        }
        let value = value.clamp(0.0, 1.0);
        self.synth.timbre = value;
        self.send_arp_parameter(ARP_TIMBRE, value);
        if !self.synth_active() {
            return;
        }
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        let Some(layout) = self.synth.layout.as_ref() else {
            return;
        };
        let frame = self.note_frame();
        for voice in 0..layout.voice_count() {
            let sounding = self
                .synth
                .allocator
                .voice_state(voice)
                .is_some_and(|state| state.phase != VoicePhase::Idle);
            if !sounding {
                continue;
            }
            for event in layout.timbre(voice, value, frame).as_slice() {
                let _ = handle.send_event(*event);
            }
        }
    }

    /// Route one MIDI/MPE message through the Synth allocator.
    ///
    /// Channel 1 (zero-based channel 0) is the channel-wide expression path: pitch bend and
    /// channel pressure reach every sounding voice. Channels 2–16 are MPE member channels;
    /// their bend and pressure address the voice holding that channel's current note.
    pub fn synth_midi_message(&mut self, message: MidiMessage) {
        match message {
            MidiMessage::NoteOn {
                channel,
                note,
                velocity,
            } => {
                let channel = usize::from(channel.min(15));
                self.midi_channel_notes[channel] = Some(note);
                self.synth_note_on(note, velocity);
                if self.channel_is_member(channel) {
                    self.apply_channel_expression(channel);
                }
            }
            MidiMessage::NoteOff { channel, note } => {
                let channel = usize::from(channel.min(15));
                if self.midi_channel_notes[channel] == Some(note) {
                    self.midi_channel_notes[channel] = None;
                }
                self.synth_note_off(note);
            }
            MidiMessage::ChannelAftertouch { channel, pressure } => {
                let channel = usize::from(channel.min(15));
                self.midi_channel_pressure[channel] = pressure.clamp(0.0, 1.0);
                if channel == 0 || self.channel_is_master(channel) {
                    self.set_synth_aftertouch(pressure);
                } else if self.channel_is_member(channel) {
                    self.apply_channel_expression(channel);
                }
            }
            MidiMessage::PolyAftertouch {
                channel,
                note,
                pressure,
            } => {
                let _ = channel;
                self.send_aftertouch_to_note(note, pressure);
            }
            MidiMessage::PitchBend { channel, value } => {
                let channel = usize::from(channel.min(15));
                self.midi_channel_bend[channel] = value.clamp(-1.0, 1.0);
                if channel == 0 || self.channel_is_master(channel) {
                    self.set_synth_pitch_bend(value);
                } else if self.channel_is_member(channel) {
                    self.apply_channel_expression(channel);
                }
            }
            MidiMessage::ControlChange {
                channel,
                controller,
                value,
            } => {
                let channel = usize::from(channel.min(15));
                let normalized = f64::from(value) / 127.0;
                let learned = if let Some(target) = self.midi_learn_target.take() {
                    self.midi_learn_bindings
                        .retain(|binding| binding.controller != controller && binding.target != target);
                    self.midi_learn_bindings
                        .push(MidiLearnBinding { controller, target });
                    self.midi_notice = Some(format!("MIDI CC {controller} assigned to {}.", target.label()));
                    Some(target)
                } else {
                    self.midi_learn_bindings
                        .iter()
                        .find(|binding| binding.controller == controller)
                        .map(|binding| binding.target)
                };
                if let Some(target) = learned {
                    self.set_midi_target_value(target, normalized);
                    self.push_parameters();
                }
                match controller {
                    1 => {
                        let mod_wheel = f64::from(value) / 127.0;
                        self.midi_channel_mod_wheel[channel] = mod_wheel;
                        if channel == 0 || self.channel_is_master(channel) {
                            self.set_synth_mod_wheel(mod_wheel);
                        } else if self.channel_is_member(channel) {
                            self.apply_channel_expression(channel);
                        }
                    }
                    64 => self.set_synth_sustain(value >= 64),
                    74 => {
                        let timbre = f64::from(value) / 127.0;
                        self.midi_channel_timbre[channel] = timbre;
                        if channel == 0 || self.channel_is_master(channel) {
                            self.set_synth_timbre(timbre);
                        } else if self.channel_is_member(channel) {
                            self.apply_channel_expression(channel);
                        }
                    }
                    120 | 123 => self.synth_all_off(),
                    _ => {}
                }
            }
            MidiMessage::Rpn {
                channel,
                parameter,
                value,
            } => self.apply_rpn(channel, parameter, value),
        }
    }

    /// Whether `channel` is a member channel of a configured MPE zone.
    ///
    /// A configured zone owns its declared member channels; channels outside both zones are
    /// independent MIDI channels and their expression does not reach a voice. With no zone
    /// configured, the legacy channel-per-note mapping keeps channels 1–15 as members so an
    /// existing patch behaves as it did before MPE zone configuration.
    pub(crate) fn channel_is_member(&self, channel: usize) -> bool {
        if channel == 0 || channel >= 16 {
            return false;
        }
        if self.mpe_lower_members == 0 && self.mpe_upper_members == 0 {
            return true;
        }
        let lower = usize::from(self.mpe_lower_members);
        let upper = usize::from(self.mpe_upper_members);
        (1..=lower).contains(&channel) || (upper > 0 && (15 - upper..=14).contains(&channel))
    }

    /// Whether `channel` is a master channel: channel 1 always, channel 16 while its upper zone
    /// is configured.
    pub(crate) fn channel_is_master(&self, channel: usize) -> bool {
        channel == 15 && self.mpe_upper_members > 0
    }

    /// Apply a completed RPN data entry.
    ///
    /// RPN 0 is pitch-bend sensitivity (semitones in the data-entry MSB, cents in the LSB) and
    /// updates the global Synth bend range, clamped to the page's `0..=48` semitone range. RPN 6
    /// is the MPE Configuration Message: its data-entry MSB is the member-channel count, accepted
    /// on the lower master (channel 1) or upper master (channel 16). Other RPNs are reported and
    /// ignored.
    pub(crate) fn apply_rpn(&mut self, channel: u8, parameter: u16, value: u16) {
        let channel = usize::from(channel.min(15));
        match parameter {
            RPN_PITCH_BEND_SENSITIVITY => {
                let semitones = f64::from(value >> 7);
                let cents = f64::from(value & 0x7F) / 100.0;
                let range = (semitones + cents).clamp(0.0, 48.0);
                self.synth.pitch_bend_range = range;
                self.set_synth_pitch_bend(self.synth.pitch_bend);
                self.midi_notice = Some(format!(
                    "RPN bend range: {semitones:.0} st + {cents:.0} cents; the Synth range is {range:.2} st."
                ));
            }
            RPN_MPE_CONFIGURATION => {
                let members = (value >> 7).min(15) as u8;
                let lower = channel == 0;
                let upper = channel == 15;
                if !lower && !upper {
                    self.midi_notice = Some(format!(
                        "MPE configuration ignored on channel {}: use the lower master (1) or upper master (16).",
                        channel + 1
                    ));
                    return;
                }
                if lower {
                    let limit = if self.mpe_upper_members > 0 {
                        14_u8.saturating_sub(self.mpe_upper_members)
                    } else {
                        15
                    };
                    self.mpe_lower_members = members.min(limit);
                } else {
                    let limit = if self.mpe_lower_members > 0 {
                        14_u8.saturating_sub(self.mpe_lower_members)
                    } else {
                        14
                    };
                    self.mpe_upper_members = members.min(limit);
                }
                self.midi_notice = Some(format!(
                    "MPE zones: lower {} member(s), upper {} member(s).",
                    self.mpe_lower_members, self.mpe_upper_members
                ));
            }
            _ => {
                self.midi_notice = Some(format!(
                    "RPN {parameter}: value {value} is not applied by the Synth page."
                ));
            }
        }
    }

    pub(crate) fn apply_channel_expression(&mut self, channel: usize) {
        let Some(note) = self.midi_channel_notes.get(channel).copied().flatten() else {
            return;
        };
        let Some(voice) = self.synth_voice_for_note(note) else {
            return;
        };
        let Some(layout) = self.synth.layout.clone() else {
            return;
        };
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        let frame = self.note_frame();
        let bend = self.midi_channel_bend.get(channel).copied().unwrap_or(0.0);
        let pressure = self.midi_channel_pressure.get(channel).copied().unwrap_or(0.0);
        let mod_wheel = self.midi_channel_mod_wheel.get(channel).copied().unwrap_or(0.0);
        let timbre = self.midi_channel_timbre.get(channel).copied().unwrap_or(0.0);
        for event in layout
            .pitch_bend(voice, bend * self.synth.pitch_bend_range, frame)
            .as_slice()
        {
            let _ = handle.send_event(*event);
        }
        for event in layout.pitch_wheel(voice, bend, frame).as_slice() {
            let _ = handle.send_event(*event);
        }
        for event in layout.aftertouch(voice, pressure, frame).as_slice() {
            let _ = handle.send_event(*event);
        }
        for event in layout.mod_wheel(voice, mod_wheel, frame).as_slice() {
            let _ = handle.send_event(*event);
        }
        for event in layout.timbre(voice, timbre, frame).as_slice() {
            let _ = handle.send_event(*event);
        }
    }

    pub(crate) fn send_aftertouch_to_note(&mut self, note: u8, pressure: f64) {
        let Some(voice) = self.synth_voice_for_note(note) else {
            return;
        };
        let Some(layout) = self.synth.layout.clone() else {
            return;
        };
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        let frame = self.note_frame();
        for event in layout.aftertouch(voice, pressure, frame).as_slice() {
            let _ = handle.send_event(*event);
        }
    }

    pub(crate) fn synth_voice_for_note(&self, note: u8) -> Option<usize> {
        let layout = self.synth.layout.as_ref()?;
        (0..layout.voice_count()).find(|voice| {
            self.synth
                .allocator
                .voice_state(*voice)
                .and_then(|state| state.note)
                == Some(note)
        })
    }

    /// Replace the listed MIDI input ports.
    ///
    /// Selected names are kept when a device disappears: the worker's hot-plug reconciliation
    /// reopens it by name when it returns, so a refresh must not clear the user's choice.
    pub fn set_midi_devices(&mut self, devices: Vec<String>) {
        self.midi_devices = devices;
    }

    /// Record the worker's MIDI connection answer.
    pub fn set_midi_status(&mut self, connected: Vec<String>, error: Option<String>) {
        let was_connected = !self.midi_connected.is_empty();
        self.midi_connected = connected;
        if let Some(error) = error {
            self.midi_notice = Some(error);
        } else if !self.midi_connected.is_empty() {
            self.midi_notice = Some(format!("MIDI inputs: {}.", self.midi_connected.join(", ")));
        } else if was_connected {
            self.midi_notice = Some("MIDI inputs closed.".to_owned());
        }
    }

    /// Apply a normalized MIDI controller value to one of the page's modulation targets.
    ///
    /// The range and scale come from the same descriptor the control's knob uses, so a CC maps
    /// to the same span the mouse would. `AmpGain` is the one target without a numeric
    /// descriptor; it spans the velocity-track amount, `-1..=1`.
    pub(crate) fn set_midi_target_value(&mut self, target: ModulationTarget, normalized: f64) {
        use ModulationTarget as T;
        let n = if normalized.is_finite() {
            normalized.clamp(0.0, 1.0)
        } else {
            0.0
        };
        match target {
            T::AmpGain => self.synth.velocity_track = -1.0 + 2.0 * n,
            T::Cutoff => self.filter_cutoff_hz = midi_scaled(Filter::PARAMETERS, CUTOFF, n),
            T::AmpAttack => {
                self.synth.envelope.attack_ms = midi_scaled(Envelope::PARAMETERS, ATTACK, n);
            }
            T::AmpDecay => {
                self.synth.envelope.decay_ms = midi_scaled(Envelope::PARAMETERS, DECAY, n);
            }
            T::AmpSustain => {
                self.synth.envelope.sustain_percent = midi_scaled(Envelope::PARAMETERS, SUSTAIN, n);
            }
            T::AmpRelease => {
                self.synth.envelope.release_ms = midi_scaled(Envelope::PARAMETERS, RELEASE, n);
            }
            T::AmpDelay => {
                self.synth.envelope.delay_ms = midi_scaled(Envelope::PARAMETERS, DELAY, n);
            }
            T::AmpHold => {
                self.synth.envelope.hold_ms = midi_scaled(Envelope::PARAMETERS, HOLD, n);
            }
            T::AmpCurve => {
                self.synth.envelope.curve_percent = midi_scaled(Envelope::PARAMETERS, CURVE, n);
            }
            T::FilterAttack => {
                self.synth.filter_envelope.attack_ms = midi_scaled(Envelope::PARAMETERS, ATTACK, n);
            }
            T::FilterDecay => {
                self.synth.filter_envelope.decay_ms = midi_scaled(Envelope::PARAMETERS, DECAY, n);
            }
            T::FilterSustain => {
                self.synth.filter_envelope.sustain_percent = midi_scaled(Envelope::PARAMETERS, SUSTAIN, n);
            }
            T::FilterRelease => {
                self.synth.filter_envelope.release_ms = midi_scaled(Envelope::PARAMETERS, RELEASE, n);
            }
            T::FilterDelay => {
                self.synth.filter_envelope.delay_ms = midi_scaled(Envelope::PARAMETERS, DELAY, n);
            }
            T::FilterHold => {
                self.synth.filter_envelope.hold_ms = midi_scaled(Envelope::PARAMETERS, HOLD, n);
            }
            T::FilterCurve => {
                self.synth.filter_envelope.curve_percent = midi_scaled(Envelope::PARAMETERS, CURVE, n);
            }
            T::ModAttack => {
                self.synth.mod_envelope.attack_ms = midi_scaled(Envelope::PARAMETERS, ATTACK, n);
            }
            T::ModDecay => {
                self.synth.mod_envelope.decay_ms = midi_scaled(Envelope::PARAMETERS, DECAY, n);
            }
            T::ModSustain => {
                self.synth.mod_envelope.sustain_percent = midi_scaled(Envelope::PARAMETERS, SUSTAIN, n);
            }
            T::ModRelease => {
                self.synth.mod_envelope.release_ms = midi_scaled(Envelope::PARAMETERS, RELEASE, n);
            }
            T::ModDelay => {
                self.synth.mod_envelope.delay_ms = midi_scaled(Envelope::PARAMETERS, DELAY, n);
            }
            T::ModHold => {
                self.synth.mod_envelope.hold_ms = midi_scaled(Envelope::PARAMETERS, HOLD, n);
            }
            T::ModCurve => {
                self.synth.mod_envelope.curve_percent = midi_scaled(Envelope::PARAMETERS, CURVE, n);
            }
            T::Osc1Transpose => {
                self.synth.osc.a_transpose = midi_scaled(OSC_PARAMETERS, OSC_TRANSPOSE, n);
            }
            T::Osc1Tune => {
                self.synth.osc.a_tune = midi_scaled(OSC_PARAMETERS, OSC_TUNE, n);
            }
            T::Osc2Transpose => {
                self.synth.osc.b_transpose = midi_scaled(OSC_PARAMETERS, OSC_B_TRANSPOSE, n);
            }
            T::Osc2Tune => {
                self.synth.osc.b_tune = midi_scaled(OSC_PARAMETERS, OSC_B_TUNE, n);
            }
            T::OscFeedbackTranspose => {
                self.synth.osc.feedback_transpose = midi_scaled(OSC_PARAMETERS, OSC_FEEDBACK_TRANSPOSE, n);
            }
            T::OscFeedbackTune => {
                self.synth.osc.feedback_tune = midi_scaled(OSC_PARAMETERS, OSC_FEEDBACK_TUNE, n);
            }
            T::Osc1Level => {
                self.synth.osc.level = midi_scaled(OSC_PARAMETERS, OSC_LEVEL, n);
            }
            T::Osc2Level => {
                self.synth.osc.b_level = midi_scaled(OSC_PARAMETERS, OSC_B_LEVEL, n);
            }
            T::SubLevel => {
                self.synth.osc.sub_level = midi_scaled(OSC_PARAMETERS, OSC_SUB_LEVEL, n);
            }
            T::NoiseLevel => {
                self.synth.osc.noise_level = midi_scaled(OSC_PARAMETERS, OSC_NOISE_LEVEL, n);
            }
            T::CrossModulation => {
                self.synth.osc.fm_amount = midi_scaled(OSC_PARAMETERS, OSC_FM_AMOUNT, n);
            }
            T::OscFeedbackAmount => {
                self.synth.osc.feedback = midi_scaled(OSC_PARAMETERS, OSC_FEEDBACK, n);
            }
            T::Saturation => {
                self.synth.osc.saturation = midi_scaled(OSC_PARAMETERS, OSC_SATURATION, n);
            }
            T::PulseWidth => {
                self.synth.osc.pulse_width = midi_scaled(OSC_PARAMETERS, OSC_PULSE_WIDTH, n);
            }
            T::SubShuffle => {
                self.synth.osc.sub_shuffle = midi_scaled(OSC_PARAMETERS, OSC_SUB_SHUFFLE, n);
            }
            T::Osc1UnisonDetune => {
                self.synth.osc.detune = midi_scaled(OSC_PARAMETERS, OSC_DETUNE, n);
            }
            T::Osc2UnisonDetune => {
                self.synth.osc.b_detune = midi_scaled(OSC_PARAMETERS, OSC_B_DETUNE, n);
            }
            T::Resonance => self.filter_q = midi_scaled(Filter::PARAMETERS, Q, n),
            T::FilterBlend => {
                self.filter_blend = midi_scaled(Filter::PARAMETERS, FILTER_BLEND, n);
            }
            T::FilterDrive => {
                self.filter_drive = midi_scaled(Filter::PARAMETERS, FILTER_DRIVE, n);
            }
            T::Keytrack => {
                self.filter_keytrack = midi_scaled(Filter::PARAMETERS, FILTER_KEYTRACK, n);
            }
            T::FilterEnvDepth => {
                self.filter_env_depth = midi_scaled(Filter::PARAMETERS, FILTER_ENV_DEPTH, n);
            }
            T::PolyLfoFrequency => {
                self.synth.lfos[2].rate_hz = midi_scaled(LFO_PARAMETERS, LFO_RATE, n);
            }
            T::PolyLfoAmplitude => {
                self.synth.lfos[2].depth_percent = midi_scaled(LFO_PARAMETERS, LFO_DEPTH, n);
            }
            T::MonoLfo1Frequency => {
                self.synth.lfos[0].rate_hz = midi_scaled(LFO_PARAMETERS, LFO_RATE, n);
            }
            T::MonoLfo2Frequency => {
                self.synth.lfos[1].rate_hz = midi_scaled(LFO_PARAMETERS, LFO_RATE, n);
            }
            T::MonoLfo1Amplitude => {
                self.synth.lfos[0].depth_percent = midi_scaled(LFO_PARAMETERS, LFO_DEPTH, n);
            }
            T::MonoLfo2Amplitude => {
                self.synth.lfos[1].depth_percent = midi_scaled(LFO_PARAMETERS, LFO_DEPTH, n);
            }
            T::MasterGain => {
                self.master_gain_db = midi_scaled(Mixer::PARAMETERS, MASTER_GAIN_DB, n);
            }
            T::DistortionDrive => {
                self.synth.effects.distortion_drive = midi_scaled(DISTORTION_PARAMETERS, DISTORTION_DRIVE, n);
            }
            T::DistortionMix => {
                self.synth.effects.distortion_mix = midi_scaled(DISTORTION_PARAMETERS, DISTORTION_MIX, n);
            }
            T::DelayTime => {
                self.synth.effects.delay_time_ms = midi_scaled(DELAY_PARAMETERS, DELAY_TIME_MS, n);
            }
            T::DelayFeedback => {
                self.synth.effects.delay_feedback = midi_scaled(DELAY_PARAMETERS, DELAY_FEEDBACK, n);
            }
            T::DelayMix => {
                self.synth.effects.delay_mix = midi_scaled(DELAY_PARAMETERS, DELAY_MIX, n);
            }
            T::ReverbDamping => {
                self.synth.effects.reverb_damping = midi_scaled(REVERB_PARAMETERS, REVERB_DAMPING, n);
            }
            T::ReverbFeedback => {
                self.synth.effects.reverb_feedback = midi_scaled(REVERB_PARAMETERS, REVERB_FEEDBACK, n);
            }
            T::ReverbMix => {
                self.synth.effects.reverb_mix = midi_scaled(REVERB_PARAMETERS, REVERB_MIX, n);
            }
            T::FormantX => {
                self.synth.effects.formant_x = midi_scaled(FORMANT_PARAMETERS, FORMANT_X, n);
            }
            T::FormantY => {
                self.synth.effects.formant_y = midi_scaled(FORMANT_PARAMETERS, FORMANT_Y, n);
            }
            T::StutterRate => {
                self.synth.effects.stutter_rate = midi_scaled(STUTTER_PARAMETERS, STUTTER_RATE, n);
            }
            T::StutterResampleRate => {
                self.synth.effects.stutter_resample_rate =
                    midi_scaled(STUTTER_PARAMETERS, STUTTER_RESAMPLE_RATE, n);
            }
            T::StutterSoftness => {
                self.synth.effects.stutter_softness = midi_scaled(STUTTER_PARAMETERS, STUTTER_SOFTNESS, n);
            }
        }
    }

    /// Feed raw MIDI bytes into the parser and route every completed message.
    ///
    /// Returns how many complete messages were routed. The byte stream comes either from the
    /// open OS MIDI input or from the page's hexadecimal field.
    pub fn handle_midi_bytes(&mut self, bytes: &[u8]) -> usize {
        let mut messages = 0_usize;
        for byte in bytes {
            if let Some(message) = self.midi_parser.push(*byte) {
                self.synth_midi_message(message);
                messages += 1;
            }
        }
        self.midi_messages = self.midi_messages.saturating_add(messages as u64);
        messages
    }

    /// Parse the page's hexadecimal MIDI bytes and route every complete message.
    ///
    /// Returns the number of bytes fed to the parser, or `None` when the text is not a list of
    /// byte pairs or no bytes remain.
    pub fn inject_midi_hex(&mut self) -> Option<usize> {
        let bytes = match parse_midi_hex(&self.midi_hex) {
            Ok(bytes) if !bytes.is_empty() => bytes,
            Ok(_) => {
                self.midi_notice = Some("Enter hexadecimal MIDI bytes, for example 90 3C 7F.".to_owned());
                return None;
            }
            Err(error) => {
                self.midi_notice = Some(error);
                return None;
            }
        };
        let messages = self.handle_midi_bytes(&bytes);
        self.midi_notice = Some(format!("MIDI: {} byte(s), {messages} message(s).", bytes.len()));
        Some(bytes.len())
    }

    /// Release a note on the Synth graph's allocator.
    pub fn synth_note_off(&mut self, note: u8) {
        let note = note.min(127);
        self.synth.pressed[note as usize] = false;
        if self.synth.arp.enabled {
            if self.synth_active()
                && let (Some(handle), Some(layout)) = (self.handle.as_ref(), self.synth.layout.as_ref())
                && let Some(arp) = layout.arpeggiator()
            {
                let _ = handle.send_event(ScheduledEvent::new(
                    arp,
                    ARP_NOTE_OFF,
                    self.note_frame(),
                    f64::from(note),
                ));
            }
            return;
        }
        let Some(release) = self.synth.allocator.note_off(note) else {
            return;
        };
        if !self.synth_active() {
            return;
        }
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        let Some(layout) = self.synth.layout.as_ref() else {
            return;
        };
        let frame = self.note_frame();
        for event in layout.note_off(release, frame).as_slice() {
            let _ = handle.send_event(*event);
        }
    }

    /// Set the Synth graph's sustain pedal.
    ///
    /// Lifting the pedal releases every note that was held only by sustain and sends those
    /// voices their explicit gate-offs, matching the allocator's deferred-release rule.
    pub fn set_synth_sustain(&mut self, on: bool) {
        if self.synth.sustain == on {
            return;
        }
        self.synth.sustain = on;
        let count = self.synth.allocator.voice_count();
        let mut sustained = [false; MAX_VOICES];
        for (index, flag) in sustained.iter_mut().enumerate().take(count) {
            *flag = self
                .synth
                .allocator
                .voice_state(index)
                .is_some_and(|state| state.phase == VoicePhase::Held && state.sustained);
        }
        let released = self.synth.allocator.set_sustain(on);
        if on || released == 0 || !self.synth_active() {
            return;
        }
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        let Some(layout) = self.synth.layout.as_ref() else {
            return;
        };
        let frame = self.note_frame();
        for (voice, was_sustained) in sustained.iter().enumerate().take(count) {
            if *was_sustained {
                for event in layout.gate_off(voice, frame).as_slice() {
                    let _ = handle.send_event(*event);
                }
            }
        }
    }

    /// Change the Synth graph's allocation mode, releasing any sounding note first.
    pub fn set_synth_mode(&mut self, mode: VoiceMode) {
        if self.synth.mode == mode {
            return;
        }
        self.synth_all_off();
        self.synth.mode = mode;
        self.synth.allocator.set_mode(mode);
        self.send_arp_parameter(ARP_MODE, mode.code());
    }

    /// Change the active polyphony, releasing sounding notes first.
    ///
    /// The prepared graph keeps its capacity; only the allocator's active limit moves. The
    /// selected analysis voice is clamped to the new limit.
    pub fn set_synth_polyphony(&mut self, value: f64) {
        if !value.is_finite() {
            return;
        }
        let count = value.round().clamp(1.0, SYNTH_VOICES as f64) as usize;
        if count == self.synth.allocator.polyphony() {
            self.synth.polyphony = count as f64;
            return;
        }
        self.synth_all_off();
        self.synth.allocator.set_polyphony(count);
        self.synth.polyphony = count as f64;
        self.send_arp_parameter(ARP_POLYPHONY, count as f64);
        if self.synth.selected_voice >= count {
            self.synth.select_voice(count - 1);
        }
    }
}
