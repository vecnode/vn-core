//! Control-side readback for live modulation sources.
//!
//! The audio callback writes the latest block value of a small fixed set of sources into atomic
//! slots. Readers take no lock and the writers never allocate, so a meter can be refreshed by
//! the control side without turning the render path into UI work. The readback is optional: a
//! graph built without it writes nothing.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// The voice signal's velocity source.
pub const MODULATION_SOURCE_VELOCITY: usize = 0;
/// The voice signal's key source, normalised by 127.
pub const MODULATION_SOURCE_KEY: usize = 1;
/// The voice signal's aftertouch source.
pub const MODULATION_SOURCE_AFTERTOUCH: usize = 2;
/// The voice signal's gate source.
pub const MODULATION_SOURCE_GATE: usize = 3;
/// The first shared LFO.
pub const MODULATION_SOURCE_LFO_1: usize = 4;
/// The second shared LFO.
pub const MODULATION_SOURCE_LFO_2: usize = 5;
/// The third shared LFO.
pub const MODULATION_SOURCE_LFO_3: usize = 6;
/// The per-voice LFO.
pub const MODULATION_SOURCE_POLY_LFO: usize = 7;
/// The filter envelope.
pub const MODULATION_SOURCE_FILTER_ENVELOPE: usize = 8;
/// The modulation envelope.
pub const MODULATION_SOURCE_MODULATION_ENVELOPE: usize = 9;
/// The shared step sequencer's smoothed value.
pub const MODULATION_SOURCE_STEP_SEQUENCER: usize = 10;
/// The per-voice amplitude envelope's current control level, `0..=1`.
///
/// This is both a matrix source and the value the per-voice envelope view reads through the
/// same lock-free table. It is the shaped envelope level before the audio multiplication.
pub const MODULATION_SOURCE_AMPLITUDE_ENVELOPE: usize = 11;
/// The raw pitch wheel, normalized to `-1..=1`.
///
/// This is the matrix source, distinct from the performance pitch bend that is scaled by the
/// bend range before reaching the oscillator.
pub const MODULATION_SOURCE_PITCH_WHEEL: usize = 12;
/// The mod wheel, normalized to `0..=1`.
pub const MODULATION_SOURCE_MOD_WHEEL: usize = 13;
/// The per-voice signed random source, retriggered on each voice gate-on.
pub const MODULATION_SOURCE_RANDOM: usize = 14;
/// The per-voice MPE timbre (CC 74) value, `0..=1`.
///
/// On an MPE member channel this is the note's timbre expression; on the channel-wide path it
/// is the master channel's CC 74 value. It is a separate source from aftertouch.
pub const MODULATION_SOURCE_TIMBRE: usize = 15;
/// How many source slots one voice carries.
pub const MODULATION_SOURCE_COUNT: usize = 16;

/// A lock-free, allocation-free readback of the latest modulation source values.
///
/// Values are stored per voice and per source. [`value`](Self::value) answers the meter view:
/// for each source it chooses the voice with the largest absolute value and returns its signed
/// value. [`voice_value`](Self::voice_value) exposes one voice for a per-voice view. An
/// out-of-range source or voice reads as zero; non-finite writes are stored as zero.
#[derive(Debug, Clone)]
pub struct ModulationReadback {
    values: Arc<[AtomicU64]>,
    voices: usize,
}

impl ModulationReadback {
    /// Allocate the fixed slot table for `voices` voices.
    ///
    /// This is a control-side allocation and runs when the graph is built, never in
    /// [`Processor::process`](crate::Processor::process).
    #[must_use]
    pub fn new(voices: usize) -> Self {
        let voices = voices.max(1);
        let values: Vec<AtomicU64> = (0..voices * MODULATION_SOURCE_COUNT)
            .map(|_| AtomicU64::new(0))
            .collect();
        Self {
            values: values.into(),
            voices,
        }
    }

    /// How many voices the table holds.
    #[must_use]
    pub fn voice_count(&self) -> usize {
        self.voices
    }

    /// One voice's latest value for one source.
    #[must_use]
    pub fn voice_value(&self, voice: usize, source: usize) -> Option<f64> {
        if voice >= self.voices || source >= MODULATION_SOURCE_COUNT {
            return None;
        }
        let bits = self
            .values
            .get(voice * MODULATION_SOURCE_COUNT + source)?
            .load(Ordering::Relaxed);
        let value = f64::from_bits(bits);
        value.is_finite().then_some(value)
    }

    /// The meter view of one source: the signed value of the voice with the largest magnitude.
    ///
    /// A source no voice writes yet reads as zero.
    #[must_use]
    pub fn value(&self, source: usize) -> f64 {
        let mut chosen: f64 = 0.0;
        for voice in 0..self.voices {
            let value = self.voice_value(voice, source).unwrap_or(0.0);
            if value.abs() > chosen.abs() {
                chosen = value;
            }
        }
        chosen
    }

    /// Clear every slot. Intended for a control-side graph switch.
    pub fn clear(&self) {
        for slot in self.values.iter() {
            slot.store(0, Ordering::Relaxed);
        }
    }

    pub(crate) fn write(&self, voice: usize, source: usize, value: f64) {
        if voice >= self.voices || source >= MODULATION_SOURCE_COUNT {
            return;
        }
        let value = if value.is_finite() { value } else { 0.0 };
        if let Some(slot) = self.values.get(voice * MODULATION_SOURCE_COUNT + source) {
            slot.store(value.to_bits(), Ordering::Relaxed);
        }
    }

    pub(crate) fn tap(&self, voice: usize, source: usize) -> Option<ModulationTap> {
        if voice >= self.voices || source >= MODULATION_SOURCE_COUNT {
            return None;
        }
        Some(ModulationTap {
            readback: self.clone(),
            voice,
            source,
        })
    }
}

/// A node's write handle into a [`ModulationReadback`].
#[derive(Debug, Clone)]
pub(crate) struct ModulationTap {
    readback: ModulationReadback,
    voice: usize,
    source: usize,
}

impl ModulationTap {
    pub(crate) fn write(&self, value: f64) {
        self.readback.write(self.voice, self.source, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_meter_view_keeps_the_signed_value_of_the_largest_voice() {
        let readback = ModulationReadback::new(3);
        readback.write(0, MODULATION_SOURCE_AFTERTOUCH, 0.25);
        readback.write(1, MODULATION_SOURCE_AFTERTOUCH, -0.75);
        readback.write(2, MODULATION_SOURCE_AFTERTOUCH, 0.5);
        assert_eq!(readback.voice_value(1, MODULATION_SOURCE_AFTERTOUCH), Some(-0.75));
        assert_eq!(readback.value(MODULATION_SOURCE_AFTERTOUCH), -0.75);
        assert_eq!(readback.value(MODULATION_SOURCE_VELOCITY), 0.0);
        assert_eq!(readback.voice_value(9, MODULATION_SOURCE_GATE), None);
        assert_eq!(readback.value(99), 0.0);
    }

    #[test]
    fn invalid_values_and_slots_read_back_safely() {
        let readback = ModulationReadback::new(1);
        readback.write(0, MODULATION_SOURCE_LFO_1, f64::NAN);
        assert_eq!(readback.value(MODULATION_SOURCE_LFO_1), 0.0);
        readback.write(9, MODULATION_SOURCE_LFO_1, 0.5);
        readback.write(0, 99, 0.5);
        assert_eq!(readback.value(MODULATION_SOURCE_LFO_1), 0.0);
        readback.write(0, MODULATION_SOURCE_LFO_1, -0.3);
        assert_eq!(readback.value(MODULATION_SOURCE_LFO_1), -0.3);
        readback.clear();
        assert_eq!(readback.value(MODULATION_SOURCE_LFO_1), 0.0);
    }
}
