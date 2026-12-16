//! Fixed-capacity polyphonic voice allocation.
//!
//! The allocator is the control-side half of polyphony: it decides which voice receives a
//! note, which voice releases it and which voice is stolen when every slot is busy. It owns no
//! audio state and no device; a caller turns an assignment into the `GATE` and `FREQUENCY`
//! parameter events for that voice's nodes.
//!
//! The table is allocated once in [`VoiceAllocator::new`]. Note on, note off and all-off
//! allocate nothing, lock nothing and read no clock, so the same policy can run on a control
//! thread or, after preparation, close to the audio callback.

use core::fmt;

/// The largest voice table the allocator accepts.
pub const MAX_VOICES: usize = 64;
/// The highest MIDI note number.
pub const MAX_NOTE: u8 = 127;
/// A note number that sounds as A4 at 440 Hz.
pub const A4_NOTE: u8 = 69;
/// The frequency of A4, in hertz.
pub const A4_HZ: f64 = 440.0;

/// Where one voice is in its note lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VoicePhase {
    /// Never used, or cleared by [`VoiceAllocator::reset`].
    #[default]
    Idle,
    /// The note received a note-on and has not been released.
    Held,
    /// The note received a note-off; the envelope may still be ringing.
    Released,
}

/// One voice's current policy state.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct VoiceState {
    /// The lifecycle phase.
    pub phase: VoicePhase,
    /// The note the voice holds, when it is not idle.
    pub note: Option<u8>,
    /// The clamped note velocity, `0..=1`.
    pub velocity: f64,
    /// A monotonic entry counter; smaller means older.
    pub age: u64,
}

/// What [`VoiceAllocator::note_on`] decided, already clamped into the engine's units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceAssignment {
    /// The voice index in `0..voice_count`.
    pub voice: usize,
    /// The note the voice now holds.
    pub note: u8,
    /// The clamped velocity, `0..=1`.
    pub velocity: f64,
    /// The note a stolen voice held, when a different voice was cut short.
    pub stolen: Option<u8>,
    /// Whether the same voice was reused for the same note.
    pub retrigger: bool,
}

/// What [`VoiceAllocator::note_off`] released.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceRelease {
    /// The voice whose note was released.
    pub voice: usize,
    /// The note that was released.
    pub note: u8,
}

/// A bounded table of voices and the notes they hold.
///
/// Allocation prefers, in order: the voice already holding this note (retrigger), a free
/// voice, the oldest released voice, then the oldest held voice. The last two steal the voice;
/// `stolen` names the note that was cut short. Velocity is clamped to `0..=1`, non-finite
/// velocity becomes zero and note numbers are clamped to `0..=127`.
#[derive(Debug, Clone)]
pub struct VoiceAllocator {
    voices: Vec<VoiceState>,
    next_age: u64,
}

impl VoiceAllocator {
    /// A table with `voice_count` voices, clamped to `1..=MAX_VOICES`.
    #[must_use]
    pub fn new(voice_count: usize) -> Self {
        Self {
            voices: vec![VoiceState::default(); voice_count.clamp(1, MAX_VOICES)],
            next_age: 0,
        }
    }

    /// How many voices the table holds.
    #[must_use]
    pub fn voice_count(&self) -> usize {
        self.voices.len()
    }

    /// How many voices are currently held.
    #[must_use]
    pub fn held_voices(&self) -> usize {
        self.voices
            .iter()
            .filter(|voice| voice.phase == VoicePhase::Held)
            .count()
    }

    /// How many voices have been released but are still ringing.
    #[must_use]
    pub fn released_voices(&self) -> usize {
        self.voices
            .iter()
            .filter(|voice| voice.phase == VoicePhase::Released)
            .count()
    }

    /// How many voices are not idle: held plus released.
    #[must_use]
    pub fn active_voices(&self) -> usize {
        self.voices
            .iter()
            .filter(|voice| voice.phase != VoicePhase::Idle)
            .count()
    }

    /// One voice's policy state, or `None` for an index outside the table.
    #[must_use]
    pub fn voice_state(&self, index: usize) -> Option<VoiceState> {
        self.voices.get(index).copied()
    }

    /// Allocate a voice for `note` and `velocity`.
    ///
    /// The same note on the same allocator retriggers its existing voice instead of consuming
    /// a second slot. When no voice is free, a released voice is stolen before a held one; the
    /// oldest of each class is chosen first.
    pub fn note_on(&mut self, note: u8, velocity: f64) -> VoiceAssignment {
        let note = note.min(MAX_NOTE);
        let velocity = if velocity.is_finite() {
            velocity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if let Some(index) = self
            .voices
            .iter()
            .position(|voice| voice.phase != VoicePhase::Idle && voice.note == Some(note))
        {
            return self.assign(index, note, velocity, None, true);
        }
        if let Some(index) = self
            .voices
            .iter()
            .position(|voice| voice.phase == VoicePhase::Idle)
        {
            return self.assign(index, note, velocity, None, false);
        }
        if let Some(index) = self.oldest(VoicePhase::Released) {
            let stolen = self.voices[index].note;
            return self.assign(index, note, velocity, stolen, false);
        }
        let Some(index) = self.oldest(VoicePhase::Held) else {
            // The table is never empty: `new` clamps the count to at least one.
            return VoiceAssignment {
                voice: 0,
                note,
                velocity,
                stolen: None,
                retrigger: false,
            };
        };
        let stolen = self.voices[index].note;
        self.assign(index, note, velocity, stolen, false)
    }

    /// Release the held voice for `note`, if one is sounding.
    ///
    /// A note that is not held (including one already released) returns `None`.
    pub fn note_off(&mut self, note: u8) -> Option<VoiceRelease> {
        let note = note.min(MAX_NOTE);
        let index = self
            .voices
            .iter()
            .position(|voice| voice.phase == VoicePhase::Held && voice.note == Some(note))?;
        self.voices[index].phase = VoicePhase::Released;
        Some(VoiceRelease { voice: index, note })
    }

    /// Release every held voice and return how many were released.
    pub fn all_off(&mut self) -> usize {
        let mut released = 0;
        for voice in &mut self.voices {
            if voice.phase == VoicePhase::Held {
                voice.phase = VoicePhase::Released;
                released += 1;
            }
        }
        released
    }

    /// Forget every note, velocity and age. The table keeps its capacity.
    pub fn reset(&mut self) {
        for voice in &mut self.voices {
            *voice = VoiceState::default();
        }
        self.next_age = 0;
    }

    fn assign(
        &mut self,
        index: usize,
        note: u8,
        velocity: f64,
        stolen: Option<u8>,
        retrigger: bool,
    ) -> VoiceAssignment {
        let age = self.next_age;
        self.next_age = self.next_age.wrapping_add(1);
        self.voices[index] = VoiceState {
            phase: VoicePhase::Held,
            note: Some(note),
            velocity,
            age,
        };
        VoiceAssignment {
            voice: index,
            note,
            velocity,
            stolen,
            retrigger,
        }
    }

    fn oldest(&self, phase: VoicePhase) -> Option<usize> {
        self.voices
            .iter()
            .enumerate()
            .filter(|(_, voice)| voice.phase == phase)
            .min_by_key(|(_, voice)| voice.age)
            .map(|(index, _)| index)
    }
}

/// Convert a twelve-tone note number to hertz, with A4 (MIDI 69) at 440 Hz.
///
/// A non-finite note number returns zero rather than a non-finite frequency.
#[must_use]
pub fn note_to_hz(note: f64) -> f64 {
    if !note.is_finite() {
        return 0.0;
    }
    A4_HZ * 2.0_f64.powf((note - f64::from(A4_NOTE)) / 12.0)
}

impl fmt::Display for VoiceAssignment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "voice {} note {} velocity {:.3}",
            self.voice, self.note, self.velocity
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_free_voice_is_taken_first() {
        let mut allocator = VoiceAllocator::new(3);
        let first = allocator.note_on(60, 0.8);
        assert_eq!(first.voice, 0);
        assert_eq!(first.note, 60);
        assert_eq!(first.velocity, 0.8);
        assert!(!first.retrigger);
        assert_eq!(first.stolen, None);
        let second = allocator.note_on(64, 0.5);
        assert_eq!(second.voice, 1);
        assert_eq!(allocator.held_voices(), 2);
        assert_eq!(allocator.active_voices(), 2);
    }

    #[test]
    fn the_same_note_retriggers_its_own_voice() {
        let mut allocator = VoiceAllocator::new(2);
        let first = allocator.note_on(60, 0.4);
        let again = allocator.note_on(60, 0.9);
        assert_eq!(again.voice, first.voice);
        assert!(again.retrigger);
        assert_eq!(again.stolen, None);
        assert_eq!(allocator.held_voices(), 1);
        assert_eq!(allocator.voice_state(0).unwrap().velocity, 0.9);
    }

    #[test]
    fn a_released_note_is_reused_before_a_held_one_is_stolen() {
        let mut allocator = VoiceAllocator::new(2);
        let _ = allocator.note_on(60, 0.5);
        let _ = allocator.note_on(64, 0.5);
        let release = allocator.note_off(60).expect("the note was held");
        assert_eq!(release.voice, 0);
        assert_eq!(allocator.released_voices(), 1);
        let next = allocator.note_on(67, 0.7);
        assert_eq!(next.voice, 0);
        assert_eq!(next.stolen, Some(60));
        assert_eq!(allocator.held_voices(), 2);
        assert_eq!(allocator.released_voices(), 0);
    }

    #[test]
    fn the_oldest_held_voice_is_stolen_when_every_voice_is_held() {
        let mut allocator = VoiceAllocator::new(2);
        let first = allocator.note_on(60, 0.5);
        let second = allocator.note_on(64, 0.5);
        let third = allocator.note_on(67, 0.5);
        assert_eq!(third.voice, first.voice);
        assert_eq!(third.stolen, Some(60));
        assert_eq!(allocator.voice_state(second.voice).unwrap().note, Some(64));
        assert_eq!(allocator.held_voices(), 2);
    }

    #[test]
    fn all_off_releases_every_held_voice_without_allocating() {
        let mut allocator = VoiceAllocator::new(4);
        let _ = allocator.note_on(60, 0.5);
        let _ = allocator.note_on(64, 0.5);
        let _ = allocator.note_on(67, 0.5);
        assert_eq!(allocator.all_off(), 3);
        assert_eq!(allocator.held_voices(), 0);
        assert_eq!(allocator.released_voices(), 3);
        assert_eq!(allocator.all_off(), 0);
        assert_eq!(allocator.note_off(60), None);
    }

    #[test]
    fn reset_forgets_notes_and_ages() {
        let mut allocator = VoiceAllocator::new(2);
        let _ = allocator.note_on(60, 0.5);
        let _ = allocator.note_on(64, 0.5);
        allocator.reset();
        assert_eq!(allocator.active_voices(), 0);
        assert_eq!(allocator.voice_state(0).unwrap().phase, VoicePhase::Idle);
        let next = allocator.note_on(72, 0.3);
        assert_eq!(next.voice, 0);
        assert!(!next.retrigger);
    }

    #[test]
    fn velocity_and_note_are_clamped() {
        let mut allocator = VoiceAllocator::new(1);
        let assignment = allocator.note_on(200, 3.0);
        assert_eq!(assignment.note, MAX_NOTE);
        assert_eq!(assignment.velocity, 1.0);
        let assignment = allocator.note_on(60, f64::NAN);
        assert_eq!(assignment.velocity, 0.0);
        assert_eq!(assignment.note, 60);
    }

    #[test]
    fn note_numbers_map_to_equal_temperament_frequencies() {
        assert!((note_to_hz(69.0) - 440.0).abs() < 1e-9);
        assert!((note_to_hz(57.0) - 220.0).abs() < 1e-9);
        assert!((note_to_hz(60.0) - 261.625_565_3).abs() < 1e-6);
        assert_eq!(note_to_hz(f64::NAN), 0.0);
    }
}
