//! Synth timing and performance: arpeggiator/step/LFO timing, portamento, effect timing and
//! the pattern-advance helpers used by the control side.

use vn_audio::{
    ARP_ALL_OFF, ARP_ENABLED, ArpReadback, LFO_RESET, ParameterId, PortamentoType, STEP_RESET,
    ScheduledEvent, TempoSync, VoiceAssignment, VoiceAtlas, VoiceMode, step_timing, synced_hz, synced_ms,
};
use vn_audio_io::OutputHandle;

use super::model::*;
use super::render::*;
use super::state::*;

impl AudioUi {
    pub(crate) fn send_arp_parameter(&self, parameter: ParameterId, value: f64) {
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        let Some(arp) = self.synth.layout.as_ref().and_then(VoiceAtlas::arpeggiator) else {
            return;
        };
        let _ = handle.set_parameter(arp, parameter, value);
    }

    pub(crate) fn portamento_time(&self, assignment: &VoiceAssignment) -> f64 {
        let kind = PortamentoType::from_code(self.synth.portamento_type).unwrap_or_default();
        let glide = assignment.retrigger || self.synth.mode == VoiceMode::Legato;
        kind.time_ms(self.synth.osc.portamento_ms, glide)
    }

    pub(crate) fn lfo_effective_rate(&self, lfo: &LfoControls) -> f64 {
        let sync = TempoSync::from_code(lfo.sync).unwrap_or(TempoSync::Seconds);
        let rate = if sync.is_synced() {
            synced_hz(
                self.synth.tempo_bpm,
                lfo.tempo.round().clamp(0.0, 11.0) as usize,
                sync,
            )
        } else {
            lfo.rate_hz
        };
        if rate.is_finite() {
            rate.clamp(0.01, 20.0)
        } else {
            0.0
        }
    }

    pub(crate) fn step_effective_timing(&self) -> (f64, f64) {
        let sync = TempoSync::from_code(self.synth.step.sync).unwrap_or(TempoSync::Seconds);
        step_timing(
            self.synth.tempo_bpm,
            sync,
            self.synth.step.tempo.round().clamp(0.0, 11.0) as usize,
            self.synth.step.free_hz.clamp(0.5, 20.0),
        )
    }

    pub(crate) fn step_effective_hz(&self) -> f64 {
        let (bpm, steps) = self.step_effective_timing();
        if bpm > 0.0 && steps > 0.0 {
            bpm / 60.0 * steps
        } else {
            0.0
        }
    }

    pub(crate) fn arp_effective_hz(&self) -> f64 {
        let sync = TempoSync::from_code(self.synth.arp.sync).unwrap_or(TempoSync::Seconds);
        let rate = if sync.is_synced() {
            synced_hz(
                self.synth.tempo_bpm,
                self.synth.arp.tempo.round().clamp(0.0, 11.0) as usize,
                sync,
            )
        } else {
            self.synth.arp.free_hz.clamp(0.5, 20.0)
        };
        if rate.is_finite() && rate > 0.0 { rate } else { 0.0 }
    }

    #[cfg(test)]
    pub(crate) fn arp_step_frames(&self, sample_rate: f64) -> f64 {
        let rate = self.arp_effective_hz();
        if sample_rate > 0.0 && rate > 0.0 {
            sample_rate / rate
        } else {
            0.0
        }
    }

    pub(crate) fn delay_effective_ms(&self) -> f64 {
        let controls = &self.synth.effects;
        let sync = TempoSync::from_code(controls.delay_sync).unwrap_or(TempoSync::Seconds);
        let time = if sync.is_synced() {
            synced_ms(
                self.synth.tempo_bpm,
                controls.delay_tempo.round().clamp(0.0, 11.0) as usize,
                sync,
            )
        } else {
            controls.delay_time_ms
        };
        if time.is_finite() {
            time.clamp(1.0, 2_000.0)
        } else {
            1.0
        }
    }

    pub(crate) fn stutter_effective_hz(&self) -> f64 {
        let controls = &self.synth.effects;
        let sync = TempoSync::from_code(controls.stutter_sync).unwrap_or(TempoSync::Seconds);
        let rate = if sync.is_synced() {
            synced_hz(
                self.synth.tempo_bpm,
                controls.stutter_tempo.round().clamp(0.0, 11.0) as usize,
                sync,
            )
        } else {
            controls.stutter_rate
        };
        if rate.is_finite() {
            rate.clamp(1.0, 32.0)
        } else {
            1.0
        }
    }

    pub(crate) fn stutter_resample_effective_hz(&self) -> f64 {
        let controls = &self.synth.effects;
        let sync = TempoSync::from_code(controls.stutter_resample_sync).unwrap_or(TempoSync::Seconds);
        let rate = if sync.is_synced() {
            synced_hz(
                self.synth.tempo_bpm,
                controls.stutter_resample_tempo.round().clamp(0.0, 11.0) as usize,
                sync,
            )
        } else {
            controls.stutter_resample_rate
        };
        if rate.is_finite() {
            rate.clamp(0.25, 8.0)
        } else {
            0.25
        }
    }

    pub(crate) fn trigger_shared_retriggers(&self, handle: &OutputHandle, layout: &VoiceAtlas, frame: u64) {
        let sample_rate = f64::from(handle.info().sample_rate);
        for index in 0..SYNTH_SHARED_LFOS.min(layout.shared_lfo_count()) {
            let Some(key) = layout.shared_lfos().get(index).copied() else {
                continue;
            };
            let Some(lfo) = self.synth.lfos.get(index) else {
                continue;
            };
            let reset_frame = match lfo.retrigger.round() as i32 {
                1 => Some(frame),
                2 => Some(next_grid_frame(frame, sample_rate, self.lfo_effective_rate(lfo))),
                _ => None,
            };
            if let Some(reset_frame) = reset_frame {
                let _ = handle.send_event(ScheduledEvent::new(key, LFO_RESET, reset_frame, 1.0));
            }
        }
        if let Some(step) = layout.step_sequencer() {
            let reset_frame = match self.synth.step.retrigger.round() as i32 {
                1 => Some(frame),
                2 => Some(next_grid_frame(frame, sample_rate, self.step_effective_hz())),
                _ => None,
            };
            if let Some(reset_frame) = reset_frame {
                let _ = handle.send_event(ScheduledEvent::new(step, STEP_RESET, reset_frame, 1.0));
            }
        }
    }

    /// Turn the arpeggiator on or off.
    ///
    /// The keyboard hands its held notes to the arpeggiator while it is on. Toggling releases
    /// every sounding Synth note first, so a note cannot be orphaned between the two modes.
    pub fn set_synth_arp(&mut self, enabled: bool) {
        if self.synth.arp.enabled == enabled {
            return;
        }
        self.synth_all_off();
        self.synth.arp.enabled = enabled;
        self.send_arp_parameter(ARP_ENABLED, if enabled { 1.0 } else { 0.0 });
    }

    /// Refresh the page's readback of the audio-rate arpeggiator.
    ///
    /// The note clock is inside the prepared graph; the page only mirrors the latest
    /// arpeggiated note for its readout. A stalled page cannot move a step.
    pub fn advance_patterns(&mut self) {
        if self.synth.arp.enabled
            && let Some(note) = self.synth.arp_readback.as_ref().and_then(ArpReadback::note)
        {
            self.synth.last_note = Some(note);
        }
    }

    /// Release every Synth voice immediately and forget its notes.
    pub fn synth_all_off(&mut self) {
        if self.synth_active() {
            let frame = self.note_frame();
            if let (Some(handle), Some(layout)) = (self.handle.as_ref(), self.synth.layout.as_ref()) {
                for voice in 0..layout.voice_count() {
                    for event in layout.gate_off(voice, frame).as_slice() {
                        let _ = handle.send_event(*event);
                    }
                }
                if let Some(arp) = layout.arpeggiator() {
                    let _ = handle.send_event(ScheduledEvent::new(arp, ARP_ALL_OFF, frame, 1.0));
                }
            }
        }
        self.synth.allocator.reset();
        self.synth.pressed.fill(false);
        self.synth.sustain = false;
        self.synth.last_note = None;
        self.midi_channel_notes = [None; 16];
    }
}
