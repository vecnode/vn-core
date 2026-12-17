//! A bounded, lock-free per-voice waveform trace.
//!
//! The audio callback publishes every [`VOICE_TRACE_DECIMATION`]th sample of one voice into a
//! fixed ring of atomic slots. Readers copy the last [`VOICE_TRACE_CAPACITY`] samples without
//! taking a lock, so a UI frame can draw a per-voice waveform while the render path performs
//! only bounded atomic stores. The trace is a control-side aid, not a calibrated capture: a
//! reader may see a sample from the previous pass while the writer wraps, and the ring keeps
//! no history longer than its capacity.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// How many samples one voice's trace keeps.
pub const VOICE_TRACE_CAPACITY: usize = 128;
/// How many samples the render path processes between two published trace samples.
pub const VOICE_TRACE_DECIMATION: usize = 8;

/// A lock-free readback holding one decimated waveform trace per voice.
///
/// The table is allocated when the graph is built, never in a processor's render path.
/// [`latest`](Self::latest) returns the last samples oldest-first, zero-padded at the front
/// while fewer than [`VOICE_TRACE_CAPACITY`] points have been published. An out-of-range
/// voice returns `None`; non-finite samples are published as zero.
#[derive(Debug, Clone)]
pub struct VoiceTraceReadback {
    samples: Arc<[AtomicU64]>,
    published: Arc<[AtomicU64]>,
    voices: usize,
}

impl VoiceTraceReadback {
    /// Allocate the fixed trace table for `voices` voices (at least one).
    #[must_use]
    pub fn new(voices: usize) -> Self {
        let voices = voices.max(1);
        let samples: Vec<AtomicU64> = (0..voices * VOICE_TRACE_CAPACITY)
            .map(|_| AtomicU64::new(0))
            .collect();
        let published: Vec<AtomicU64> = (0..voices).map(|_| AtomicU64::new(0)).collect();
        Self {
            samples: samples.into(),
            published: published.into(),
            voices,
        }
    }

    /// How many voices the table holds.
    #[must_use]
    pub fn voice_count(&self) -> usize {
        self.voices
    }

    /// The most recent samples of one voice, oldest first, zero-padded at the front.
    ///
    /// The read is lock-free: the writer may advance while the reader copies, so a wrapping
    /// ring can mix the newest and previous samples at the seam. The copy is bounded and the
    /// result is always finite.
    #[must_use]
    pub fn latest(&self, voice: usize) -> Option<[f64; VOICE_TRACE_CAPACITY]> {
        if voice >= self.voices {
            return None;
        }
        let total = self
            .published
            .get(voice)?
            .load(Ordering::Acquire)
            .min(usize::MAX as u64) as usize;
        let available = total.min(VOICE_TRACE_CAPACITY);
        let start = total.saturating_sub(available);
        let mut trace = [0.0; VOICE_TRACE_CAPACITY];
        let base = voice * VOICE_TRACE_CAPACITY;
        for offset in 0..available {
            let logical = start + offset;
            let slot = logical % VOICE_TRACE_CAPACITY;
            let bits = self
                .samples
                .get(base + slot)
                .map_or(0, |sample| sample.load(Ordering::Relaxed));
            let value = f64::from_bits(bits);
            trace[VOICE_TRACE_CAPACITY - available + offset] = if value.is_finite() { value } else { 0.0 };
        }
        Some(trace)
    }

    /// Forget every sample. Intended for a control-side graph switch.
    pub fn clear(&self) {
        for sample in self.samples.iter() {
            sample.store(0, Ordering::Relaxed);
        }
        for published in self.published.iter() {
            published.store(0, Ordering::Relaxed);
        }
    }

    /// The single-writer tap for one voice, or `None` for an out-of-range voice.
    pub(crate) fn tap(&self, voice: usize) -> Option<VoiceTraceTap> {
        if voice >= self.voices {
            return None;
        }
        let published = self
            .published
            .get(voice)
            .map_or(0, |counter| counter.load(Ordering::Relaxed));
        Some(VoiceTraceTap {
            readback: self.clone(),
            voice,
            position: published as usize % VOICE_TRACE_CAPACITY,
            elapsed: 0,
        })
    }
}

/// A processor's write handle into a [`VoiceTraceReadback`].
///
/// The handle keeps its own decimation counter and ring position, so [`push`](Self::push) is
/// a branch and (on every decimation-th sample) one atomic store and one release increment.
#[derive(Debug)]
pub(crate) struct VoiceTraceTap {
    readback: VoiceTraceReadback,
    voice: usize,
    position: usize,
    elapsed: usize,
}

impl VoiceTraceTap {
    pub(crate) fn push(&mut self, sample: f64) {
        self.elapsed += 1;
        if self.elapsed < VOICE_TRACE_DECIMATION {
            return;
        }
        self.elapsed = 0;
        let base = self.voice * VOICE_TRACE_CAPACITY;
        let value = if sample.is_finite() { sample } else { 0.0 };
        if let Some(slot) = self.readback.samples.get(base + self.position) {
            slot.store(value.to_bits(), Ordering::Relaxed);
        }
        self.position += 1;
        if self.position >= VOICE_TRACE_CAPACITY {
            self.position = 0;
        }
        if let Some(counter) = self.readback.published.get(self.voice) {
            counter.fetch_add(1, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_capacity_samples_survive_in_order() {
        let readback = VoiceTraceReadback::new(2);
        let mut tap = readback.tap(1).expect("the second voice");
        for index in 0..(VOICE_TRACE_CAPACITY * VOICE_TRACE_DECIMATION + 3) {
            tap.push(index as f64);
        }
        let trace = readback.latest(1).expect("the trace");
        let points = (VOICE_TRACE_CAPACITY * VOICE_TRACE_DECIMATION + 3) / VOICE_TRACE_DECIMATION;
        let first = (points - VOICE_TRACE_CAPACITY) * VOICE_TRACE_DECIMATION + VOICE_TRACE_DECIMATION - 1;
        assert_eq!(trace[0], first as f64);
        assert_eq!(
            trace[VOICE_TRACE_CAPACITY - 1],
            ((points - 1) * VOICE_TRACE_DECIMATION + VOICE_TRACE_DECIMATION - 1) as f64
        );
        assert!(
            readback
                .latest(0)
                .expect("voice zero")
                .iter()
                .all(|sample| *sample == 0.0)
        );
        assert!(readback.latest(9).is_none());
    }

    #[test]
    fn a_short_trace_is_zero_padded_and_non_finite_samples_are_zero() {
        let readback = VoiceTraceReadback::new(1);
        let mut tap = readback.tap(0).expect("the first voice");
        tap.push(f64::NAN);
        for _ in 0..VOICE_TRACE_DECIMATION {
            tap.push(0.5);
        }
        let trace = readback.latest(0).expect("the trace");
        assert_eq!(trace[VOICE_TRACE_CAPACITY - 2], 0.0);
        assert_eq!(trace[VOICE_TRACE_CAPACITY - 1], 0.5);
        assert!(
            trace[..VOICE_TRACE_CAPACITY - 2]
                .iter()
                .all(|sample| *sample == 0.0)
        );
        readback.clear();
        assert!(
            readback
                .latest(0)
                .expect("the trace")
                .iter()
                .all(|sample| *sample == 0.0)
        );
    }

    #[test]
    fn a_tap_started_after_a_clear_continues_the_published_sequence() {
        let readback = VoiceTraceReadback::new(1);
        let mut first = readback.tap(0).expect("the first voice");
        for _ in 0..VOICE_TRACE_DECIMATION {
            first.push(1.0);
        }
        readback.clear();
        let mut second = readback.tap(0).expect("the first voice");
        for _ in 0..VOICE_TRACE_DECIMATION {
            second.push(2.0);
        }
        let trace = readback.latest(0).expect("the trace");
        assert_eq!(trace[VOICE_TRACE_CAPACITY - 1], 2.0);
        assert!(
            trace[..VOICE_TRACE_CAPACITY - 1]
                .iter()
                .all(|sample| *sample == 0.0)
        );
    }
}
