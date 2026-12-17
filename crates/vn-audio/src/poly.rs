//! Fixed-capacity polyphonic voice allocation and portamento.
//!
//! The allocator is the control-side half of polyphony: it decides which voice receives a
//! note, which voice releases it and which voice is stolen when every slot is busy. It owns no
//! audio state and no device; a caller turns an assignment into the `GATE` and `FREQUENCY`
//! parameter events for that voice's nodes.
//!
//! The table is allocated once in [`VoiceAllocator::new`]. Note on, note off, sustain, all-off
//! and reset allocate nothing, lock nothing and read no clock, so the same policy can run on a
//! control thread or, after preparation, close to the audio callback.
//!
//! [`Portamento`] is the matching frequency glide: a pure one-pole state a voice oscillator can
//! advance per sample when a note changes.

use core::fmt;

use crate::smooth;

/// The largest voice table the allocator accepts.
pub const MAX_VOICES: usize = 64;
/// The highest MIDI note number.
pub const MAX_NOTE: u8 = 127;
/// A note number that sounds as A4 at 440 Hz.
pub const A4_NOTE: u8 = 69;
/// The frequency of A4, in hertz.
pub const A4_HZ: f64 = 440.0;

/// How the allocator treats overlapping notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VoiceMode {
    /// Allocate voices from the table; hold as many notes as there are voices.
    #[default]
    Poly,
    /// Use voice zero and retrigger it on each new note.
    Mono,
    /// Allocate voices from the table like [`VoiceMode::Poly`], but a voice that is already
    /// sounding changes pitch without retriggering its envelopes or per-voice LFOs. This is
    /// Helm's Legato setting: with one voice of polyphony it is mono legato, and with more it
    /// is polyphonic steal-legato.
    Legato,
}

impl VoiceMode {
    /// Every mode, in parameter-code order.
    pub const ALL: [Self; 3] = [Self::Poly, Self::Mono, Self::Legato];

    /// The parameter code.
    #[must_use]
    pub const fn code(self) -> f64 {
        match self {
            Self::Poly => 0.0,
            Self::Mono => 1.0,
            Self::Legato => 2.0,
        }
    }

    /// Decode a parameter code; fractions round to the nearest mode.
    #[must_use]
    pub fn from_code(value: f64) -> Option<Self> {
        if !value.is_finite() {
            return None;
        }
        let index = value.round();
        if !(0.0..=2.0).contains(&index) {
            return None;
        }
        Self::ALL.get(index as usize).copied()
    }
}

/// How a new note reaches its pitch when portamento is configured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PortamentoType {
    /// Snap to the new pitch.
    #[default]
    Off,
    /// Glide only when the allocator reuses an active voice (or the mode is legato).
    Auto,
    /// Glide from the voice's previous pitch on every note.
    On,
}

impl PortamentoType {
    /// Every type, in Helm's order.
    pub const ALL: [Self; 3] = [Self::Off, Self::Auto, Self::On];

    /// The parameter code; fractions round to the nearest type.
    #[must_use]
    pub fn from_code(value: f64) -> Option<Self> {
        if !value.is_finite() {
            return None;
        }
        let index = value.round();
        if !(0.0..=2.0).contains(&index) {
            return None;
        }
        Self::ALL.get(index as usize).copied()
    }

    /// The parameter code.
    #[must_use]
    pub const fn code(self) -> f64 {
        match self {
            Self::Off => 0.0,
            Self::Auto => 1.0,
            Self::On => 2.0,
        }
    }

    /// The time in milliseconds to use for a note.
    ///
    /// `glide` is true when the allocator reused an active voice or the mode is legato. The
    /// requested time is clamped to the oscillator's `0..=2000` ms portamento range.
    #[must_use]
    pub fn time_ms(self, requested_ms: f64, glide: bool) -> f64 {
        let requested = if requested_ms.is_finite() {
            requested_ms.clamp(0.0, 2_000.0)
        } else {
            0.0
        };
        match self {
            Self::Off => 0.0,
            Self::Auto if !glide => 0.0,
            Self::Auto | Self::On => requested,
        }
    }
}

/// Scale a raw note velocity by a global velocity-track amount.
///
/// A track of `1` keeps the raw velocity, `0` removes velocity sensitivity (every note is full
/// level) and negative values reverse the curve. The result is clamped to `0..=1`; a
/// non-finite velocity is zero and a non-finite track is full tracking.
#[must_use]
pub fn tracked_velocity(velocity: f64, track: f64) -> f64 {
    let velocity = if velocity.is_finite() {
        velocity.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let track = if track.is_finite() {
        track.clamp(-1.0, 1.0)
    } else {
        1.0
    };
    (1.0 + track * (velocity - 1.0)).clamp(0.0, 1.0)
}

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
    /// Whether the note is held only because the sustain pedal is down.
    pub sustained: bool,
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
    /// Whether the voice was already sounding and the caller should retrigger its envelope.
    pub retrigger: bool,
    /// Whether this assignment reused a still-sounding voice in [`VoiceMode::Legato`].
    ///
    /// A legato assignment changes only the note (and velocity) on that voice: the caller
    /// sends no envelope gate-off and must not restart the per-voice LFO.
    pub legato: bool,
}

/// What [`VoiceAllocator::note_off`] released.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceRelease {
    /// The voice whose note was released.
    pub voice: usize,
    /// The note that was released.
    pub note: u8,
    /// Whether sustain held the note back; the caller should wait for the pedal release.
    pub deferred: bool,
}

/// A bounded table of voices and the notes they hold.
///
/// [`VoiceMode::Poly`] and [`VoiceMode::Legato`] prefer, in order: the voice already holding
/// this note (retrigger), a free voice, the oldest released voice, then the oldest held voice.
/// The last two steal the voice; `stolen` names the note that was cut short. In
/// [`VoiceMode::Legato`], reusing or stealing a still-held voice sets `retrigger` false and
/// `legato` true so only the pitch and velocity change; taking a free voice or a released one
/// still starts the envelopes. [`VoiceMode::Mono`] uses voice zero and retriggers it on every
/// new note. Velocity is clamped to `0..=1`, non-finite velocity becomes zero and note numbers
/// are clamped to `0..=127`.
///
/// The sustain pedal follows the MIDI meaning: a note-off while it is down is remembered on the
/// voice and the caller defers the gate-off; releasing the pedal releases those voices and
/// returns how many were released. `all_off` releases held notes regardless of the pedal.
#[derive(Debug, Clone)]
pub struct VoiceAllocator {
    voices: Vec<VoiceState>,
    polyphony: usize,
    next_age: u64,
    mode: VoiceMode,
    pedal: bool,
}

impl VoiceAllocator {
    /// A table with `voice_count` voices, clamped to `1..=MAX_VOICES`, in [`VoiceMode::Poly`].
    #[must_use]
    pub fn new(voice_count: usize) -> Self {
        let voices = vec![VoiceState::default(); voice_count.clamp(1, MAX_VOICES)];
        Self {
            polyphony: voices.len(),
            voices,
            next_age: 0,
            mode: VoiceMode::Poly,
            pedal: false,
        }
    }

    /// Set the allocation mode before use; an empty table keeps its capacity.
    #[must_use]
    pub fn with_mode(mut self, mode: VoiceMode) -> Self {
        self.mode = mode;
        self.reset();
        self
    }

    /// The current allocation mode.
    #[must_use]
    pub fn mode(&self) -> VoiceMode {
        self.mode
    }

    /// Change the allocation mode. A mode change clears the notes in the table.
    pub fn set_mode(&mut self, mode: VoiceMode) {
        if self.mode != mode {
            self.mode = mode;
            self.reset();
        }
    }

    /// Whether the sustain pedal is down.
    #[must_use]
    pub fn sustain(&self) -> bool {
        self.pedal
    }

    /// Set the sustain pedal and return how many held notes the release just freed.
    ///
    /// Turning the pedal off moves every voice that was held only by sustain to
    /// [`VoicePhase::Released`]. The caller can read `voice_state` for the released voices and
    /// send their gate-off events. Turning it on releases nothing immediately.
    pub fn set_sustain(&mut self, on: bool) -> usize {
        if self.pedal == on {
            return 0;
        }
        self.pedal = on;
        if on {
            return 0;
        }
        let mut released = 0;
        for voice in &mut self.voices {
            if voice.phase == VoicePhase::Held && voice.sustained {
                voice.phase = VoicePhase::Released;
                voice.sustained = false;
                released += 1;
            }
        }
        released
    }

    /// How many voices the table holds.
    #[must_use]
    pub fn voice_count(&self) -> usize {
        self.voices.len()
    }

    /// The active allocation limit, in `1..=voice_count`.
    #[must_use]
    pub fn polyphony(&self) -> usize {
        self.polyphony
    }

    /// Change how many of the table's voices may be allocated.
    ///
    /// This is a control-side operation and allocates nothing. Voices above the new limit are
    /// cleared immediately, so the caller should release their gates first (for example with
    /// [`Self::all_off`] and gate-off events) if they are sounding.
    pub fn set_polyphony(&mut self, count: usize) {
        let count = count.clamp(1, self.voices.len());
        if count == self.polyphony {
            return;
        }
        self.polyphony = count;
        for voice in &mut self.voices[count..] {
            *voice = VoiceState::default();
        }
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
    /// In poly and legato modes, the same note reuses its existing voice instead of consuming
    /// a second slot. When no voice is free, a released voice is stolen before a held one; the
    /// oldest of each class is chosen first. In legato mode a still-held voice whose note is
    /// replaced keeps its envelopes and per-voice LFO (`retrigger` false, `legato` true); a
    /// free or already-released voice still starts them. Mono retriggers voice zero on every
    /// new note.
    pub fn note_on(&mut self, note: u8, velocity: f64) -> VoiceAssignment {
        let note = note.min(MAX_NOTE);
        let velocity = if velocity.is_finite() {
            velocity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        match self.mode {
            VoiceMode::Poly | VoiceMode::Legato => self.poly_note_on(note, velocity),
            VoiceMode::Mono => self.mono_note_on(note, velocity),
        }
    }

    fn poly_note_on(&mut self, note: u8, velocity: f64) -> VoiceAssignment {
        let legato = self.mode == VoiceMode::Legato;
        if let Some(index) = self
            .voices
            .iter()
            .take(self.polyphony)
            .position(|voice| voice.phase != VoicePhase::Idle && voice.note == Some(note))
        {
            let held = self.voices[index].phase == VoicePhase::Held;
            let sustain = legato && held;
            return self.assign(index, note, velocity, None, !sustain, sustain);
        }
        if let Some(index) = self
            .voices
            .iter()
            .take(self.polyphony)
            .position(|voice| voice.phase == VoicePhase::Idle)
        {
            return self.assign(index, note, velocity, None, false, false);
        }
        if let Some(index) = self.oldest(VoicePhase::Released) {
            let stolen = self.voices[index].note;
            // The released voice's last trigger was a gate-off, so it restarts normally even
            // in legato mode.
            return self.assign(index, note, velocity, stolen, true, false);
        }
        let Some(index) = self.oldest(VoicePhase::Held) else {
            // The table is never empty: `new` clamps the count to at least one.
            return VoiceAssignment {
                voice: 0,
                note,
                velocity,
                stolen: None,
                retrigger: false,
                legato: false,
            };
        };
        let stolen = self.voices[index].note;
        self.assign(index, note, velocity, stolen, !legato, legato)
    }

    fn mono_note_on(&mut self, note: u8, velocity: f64) -> VoiceAssignment {
        let old = self.voices[0];
        let active = old.phase != VoicePhase::Idle;
        let retrigger = active;
        let stolen = if active && old.note != Some(note) {
            old.note
        } else {
            None
        };
        self.assign(0, note, velocity, stolen, retrigger, false)
    }

    /// Release the held voice for `note`, if one is sounding.
    ///
    /// A note that is not held (including one already released) returns `None`. If the sustain
    /// pedal is down the voice stays held, `deferred` is true and the caller should not close
    /// its gate yet; [`Self::set_sustain`] releases it when the pedal comes up.
    pub fn note_off(&mut self, note: u8) -> Option<VoiceRelease> {
        let note = note.min(MAX_NOTE);
        let index = if self.mode != VoiceMode::Mono {
            self.voices
                .iter()
                .take(self.polyphony)
                .position(|voice| voice.phase == VoicePhase::Held && voice.note == Some(note))?
        } else if self.voices[0].phase == VoicePhase::Held && self.voices[0].note == Some(note) {
            0
        } else {
            return None;
        };
        if self.pedal {
            self.voices[index].sustained = true;
            return Some(VoiceRelease {
                voice: index,
                note,
                deferred: true,
            });
        }
        self.voices[index].phase = VoicePhase::Released;
        self.voices[index].sustained = false;
        Some(VoiceRelease {
            voice: index,
            note,
            deferred: false,
        })
    }

    /// Release every held voice and return how many were released, regardless of the pedal.
    pub fn all_off(&mut self) -> usize {
        let mut released = 0;
        for voice in &mut self.voices {
            if voice.phase == VoicePhase::Held {
                voice.phase = VoicePhase::Released;
                voice.sustained = false;
                released += 1;
            }
        }
        released
    }

    /// Forget every note, velocity, age and the sustain pedal. The table keeps its capacity.
    pub fn reset(&mut self) {
        for voice in &mut self.voices {
            *voice = VoiceState::default();
        }
        self.next_age = 0;
        self.pedal = false;
    }

    fn assign(
        &mut self,
        index: usize,
        note: u8,
        velocity: f64,
        stolen: Option<u8>,
        retrigger: bool,
        legato: bool,
    ) -> VoiceAssignment {
        let age = self.next_age;
        self.next_age = self.next_age.wrapping_add(1);
        self.voices[index] = VoiceState {
            phase: VoicePhase::Held,
            note: Some(note),
            velocity,
            age,
            sustained: false,
        };
        VoiceAssignment {
            voice: index,
            note,
            velocity,
            stolen,
            retrigger,
            legato,
        }
    }

    fn oldest(&self, phase: VoicePhase) -> Option<usize> {
        self.voices
            .iter()
            .take(self.polyphony)
            .enumerate()
            .filter(|(_, voice)| voice.phase == phase)
            .min_by_key(|(_, voice)| voice.age)
            .map(|(index, _)| index)
    }
}

/// A pure one-pole frequency glide for portamento.
///
/// The state is one current frequency moving toward one target. A zero time constant (or an
/// invalid rate) snaps on the next [`advance`](Self::advance); otherwise the caller advances it
/// once per sample at the prepared rate. The type is `Copy`, allocates nothing and reads no
/// clock.
#[derive(Debug, Clone, Copy)]
pub struct Portamento {
    sample_rate: f64,
    seconds: f64,
    coefficient: f64,
    current: f64,
    target: f64,
}

impl Portamento {
    /// A glide at `initial` with `seconds` as the time constant and `sample_rate` in hertz.
    ///
    /// A non-finite or negative time becomes zero; a non-finite initial value becomes zero.
    #[must_use]
    pub fn new(sample_rate: f64, seconds: f64, initial: f64) -> Self {
        let current = if initial.is_finite() { initial } else { 0.0 };
        let mut portamento = Self {
            sample_rate,
            seconds: 0.0,
            coefficient: 1.0,
            current,
            target: current,
        };
        portamento.set_seconds(seconds);
        portamento
    }

    /// Set the prepared sample rate and recompute the glide coefficient.
    pub fn set_sample_rate(&mut self, sample_rate: f64) {
        self.sample_rate = if sample_rate.is_finite() && sample_rate > 0.0 {
            sample_rate
        } else {
            0.0
        };
        self.update();
    }

    /// Set the glide time constant in seconds; zero snaps to the next target.
    pub fn set_seconds(&mut self, seconds: f64) {
        self.seconds = if seconds.is_finite() && seconds > 0.0 {
            seconds
        } else {
            0.0
        };
        self.update();
    }

    /// The glide time constant in seconds.
    #[must_use]
    pub fn seconds(&self) -> f64 {
        self.seconds
    }

    /// Set the next target frequency. A non-finite target is ignored.
    pub fn set_target(&mut self, target: f64) {
        if target.is_finite() {
            self.target = target;
        }
    }

    /// The frequency the glide is moving toward.
    #[must_use]
    pub fn target(&self) -> f64 {
        self.target
    }

    /// The current frequency.
    #[must_use]
    pub fn current(&self) -> f64 {
        self.current
    }

    /// Clear the glide and start from `value` (a non-finite value becomes zero).
    pub fn reset(&mut self, value: f64) {
        let value = if value.is_finite() { value } else { 0.0 };
        self.current = value;
        self.target = value;
    }

    /// Advance one sample and return the new frequency.
    #[must_use]
    pub fn advance(&mut self) -> f64 {
        self.current += (self.target - self.current) * self.coefficient;
        self.current
    }

    fn update(&mut self) {
        self.coefficient = smooth::coefficient(self.seconds, self.sample_rate);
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
        assert!(!release.deferred);
        assert_eq!(allocator.released_voices(), 1);
        let next = allocator.note_on(67, 0.7);
        assert_eq!(next.voice, 0);
        assert_eq!(next.stolen, Some(60));
        assert!(
            next.retrigger,
            "a released but active voice restarts its envelope"
        );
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
        assert!(third.retrigger, "a stolen held voice restarts its envelope");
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
    fn the_sustain_pedal_defers_and_releases_held_notes() {
        let mut allocator = VoiceAllocator::new(2);
        let _ = allocator.note_on(60, 0.5);
        assert_eq!(allocator.set_sustain(true), 0);
        assert!(allocator.sustain());
        let release = allocator.note_off(60).expect("the note was held");
        assert!(release.deferred);
        assert_eq!(allocator.held_voices(), 1);
        let state = allocator.voice_state(0).unwrap();
        assert!(state.sustained);
        assert_eq!(state.phase, VoicePhase::Held);
        assert_eq!(allocator.set_sustain(false), 1);
        assert_eq!(allocator.held_voices(), 0);
        assert_eq!(allocator.released_voices(), 1);
        assert!(!allocator.sustain());
        assert_eq!(allocator.note_off(60), None);
    }

    #[test]
    fn mono_retriggers_one_voice_and_legato_does_not() {
        let mut mono = VoiceAllocator::new(4).with_mode(VoiceMode::Mono);
        let first = mono.note_on(60, 0.5);
        assert!(!first.retrigger);
        let second = mono.note_on(64, 0.5);
        assert_eq!(second.voice, 0);
        assert_eq!(second.stolen, Some(60));
        assert!(second.retrigger);
        assert_eq!(mono.held_voices(), 1);

        // With one voice of polyphony, legato is Helm's mono legato: the same voice changes
        // pitch and only the pitch changes.
        let mut legato = VoiceAllocator::new(4).with_mode(VoiceMode::Legato);
        legato.set_polyphony(1);
        let _ = legato.note_on(60, 0.5);
        let change = legato.note_on(64, 0.5);
        assert_eq!(change.voice, 0);
        assert_eq!(change.stolen, Some(60));
        assert!(!change.retrigger);
        assert!(change.legato);
        assert_eq!(legato.held_voices(), 1);
        assert!(legato.note_off(64).is_some());
        assert!(legato.note_off(60).is_none());
    }

    #[test]
    fn legato_in_polyphony_steals_a_held_voice_without_retriggering() {
        let mut allocator = VoiceAllocator::new(2).with_mode(VoiceMode::Legato);
        let first = allocator.note_on(60, 0.5);
        let second = allocator.note_on(64, 0.5);
        assert_eq!(first.voice, 0);
        assert_eq!(second.voice, 1);
        assert!(!second.legato, "a free voice still starts its envelopes");
        // All voices are held; the oldest is stolen and only its pitch changes.
        let third = allocator.note_on(67, 0.7);
        assert_eq!(third.voice, 0);
        assert_eq!(third.stolen, Some(60));
        assert!(!third.retrigger);
        assert!(third.legato);
        // A held same-note trigger is a legato remain as well.
        let same = allocator.note_on(67, 0.8);
        assert_eq!(same.voice, 0);
        assert!(!same.retrigger);
        assert!(same.legato);
        // A released voice was last triggered off, so it retriggers normally.
        let release = allocator.note_off(64).expect("the held note");
        assert_eq!(release.voice, 1);
        let reused = allocator.note_on(72, 0.5);
        assert_eq!(reused.voice, 1);
        assert!(reused.retrigger);
        assert!(!reused.legato);
        assert_eq!(allocator.held_voices(), 2);
    }

    #[test]
    fn changing_mode_clears_the_table() {
        let mut allocator = VoiceAllocator::new(3);
        let _ = allocator.note_on(60, 0.5);
        allocator.set_mode(VoiceMode::Mono);
        assert_eq!(allocator.mode(), VoiceMode::Mono);
        assert_eq!(allocator.active_voices(), 0);
        allocator.set_mode(VoiceMode::Mono);
        assert_eq!(allocator.active_voices(), 0);
    }

    #[test]
    fn note_numbers_map_to_equal_temperament_frequencies() {
        assert!((note_to_hz(69.0) - 440.0).abs() < 1e-9);
        assert!((note_to_hz(57.0) - 220.0).abs() < 1e-9);
        assert!((note_to_hz(60.0) - 261.625_565_3).abs() < 1e-6);
        assert_eq!(note_to_hz(f64::NAN), 0.0);
    }

    #[test]
    fn portamento_glides_toward_its_target() {
        let mut glide = Portamento::new(48_000.0, 0.01, 220.0);
        glide.set_target(440.0);
        let first = glide.advance();
        assert!(first > 220.0 && first < 440.0, "{first}");
        for _ in 0..20_000 {
            let value = glide.advance();
            if (value - 440.0).abs() < 0.01 {
                return;
            }
        }
        panic!("the glide did not approach its target");
    }

    #[test]
    fn portamento_snaps_when_the_time_is_zero() {
        let mut glide = Portamento::new(48_000.0, 0.0, 220.0);
        glide.set_target(880.0);
        assert_eq!(glide.advance(), 880.0);
    }

    #[test]
    fn portamento_ignores_invalid_targets_and_recovers_on_reset() {
        let mut glide = Portamento::new(48_000.0, 0.1, 440.0);
        glide.set_target(f64::NAN);
        assert_eq!(glide.target(), 440.0);
        glide.reset(f64::INFINITY);
        assert_eq!(glide.current(), 0.0);
        assert_eq!(glide.target(), 0.0);
    }

    #[test]
    fn portamento_type_gates_glide_and_keeps_its_time_in_range() {
        assert_eq!(PortamentoType::Off.time_ms(250.0, true), 0.0);
        assert_eq!(PortamentoType::Auto.time_ms(250.0, false), 0.0);
        assert_eq!(PortamentoType::Auto.time_ms(250.0, true), 250.0);
        assert_eq!(PortamentoType::On.time_ms(250.0, false), 250.0);
        assert_eq!(PortamentoType::On.time_ms(5_000.0, true), 2_000.0);
        assert_eq!(PortamentoType::from_code(2.0), Some(PortamentoType::On));
        assert_eq!(PortamentoType::from_code(9.0), None);
    }

    #[test]
    fn velocity_track_interpolates_between_full_level_and_raw_velocity() {
        assert_eq!(tracked_velocity(0.5, 1.0), 0.5);
        assert_eq!(tracked_velocity(0.5, 0.0), 1.0);
        assert_eq!(tracked_velocity(0.5, 0.5), 0.75);
        assert_eq!(tracked_velocity(0.0, 0.5), 0.5);
        assert_eq!(tracked_velocity(0.5, f64::NAN), 0.5);
        assert_eq!(tracked_velocity(f64::NAN, 1.0), 0.0);
    }

    #[test]
    fn the_polyphony_limit_is_honoured_without_resizing_the_table() {
        let mut allocator = VoiceAllocator::new(8);
        allocator.set_polyphony(2);
        assert_eq!(allocator.polyphony(), 2);
        assert_eq!(allocator.voice_count(), 8);
        let first = allocator.note_on(60, 0.8);
        let second = allocator.note_on(64, 0.8);
        let third = allocator.note_on(67, 0.8);
        assert_eq!(first.voice, 0);
        assert_eq!(second.voice, 1);
        assert_eq!(third.voice, 0);
        assert_eq!(third.stolen, Some(60));
        assert!(allocator.voice_state(2).unwrap().phase == VoicePhase::Idle);
        allocator.set_polyphony(4);
        assert_eq!(allocator.polyphony(), 4);
        assert_eq!(allocator.note_on(72, 0.7).voice, 2);
    }
}
