//! Atomics the audio callback writes and the window reads.
//!
//! None of these is a lock. A reading can land between a callback's peak store and its frame
//! counter update; the values are diagnostics, not a transaction. The peak is the largest
//! absolute sample of the last callback, already sanitised so a non-finite engine output is
//! reported as zero rather than read back as a NaN meter.

use std::sync::atomic::{AtomicU64, Ordering};

/// Live counters for one output stream.
#[derive(Debug, Default)]
pub struct OutputStatus {
    peak: AtomicU64,
    clipped: AtomicU64,
    frames: AtomicU64,
    callbacks: AtomicU64,
    errors: AtomicU64,
    dropped_events: AtomicU64,
}

impl OutputStatus {
    /// The peak absolute sample of the most recent callback, in `0.0..`.
    #[must_use]
    pub fn peak(&self) -> f64 {
        f64::from_bits(self.peak.load(Ordering::Relaxed))
    }

    /// Samples above full scale seen since the stream started. Floating-point output is not
    /// clipped by this layer; this count says the device will have to.
    #[must_use]
    pub fn clipped(&self) -> u64 {
        self.clipped.load(Ordering::Relaxed)
    }

    /// Frames the callback has rendered.
    #[must_use]
    pub fn frames(&self) -> u64 {
        self.frames.load(Ordering::Relaxed)
    }

    /// Data callbacks the device has made.
    #[must_use]
    pub fn callbacks(&self) -> u64 {
        self.callbacks.load(Ordering::Relaxed)
    }

    /// Stream errors reported by the host since the stream started.
    #[must_use]
    pub fn errors(&self) -> u64 {
        self.errors.load(Ordering::Relaxed)
    }

    /// Parameter events dropped because the callback's event buffer was full or an event
    /// addressed a frame past the end of its callback.
    #[must_use]
    pub fn dropped_events(&self) -> u64 {
        self.dropped_events.load(Ordering::Relaxed)
    }

    pub(crate) fn store_peak(&self, peak: f64, clipped: u64) {
        let peak = if peak.is_finite() { peak.abs() } else { 0.0 };
        self.peak.store(peak.to_bits(), Ordering::Relaxed);
        if clipped > 0 {
            self.clipped.fetch_add(clipped, Ordering::Relaxed);
        }
    }

    pub(crate) fn record_callback(&self, frames: u64) {
        self.callbacks.fetch_add(1, Ordering::Relaxed);
        self.frames.fetch_add(frames, Ordering::Relaxed);
    }

    pub(crate) fn record_error(&self) {
        self.errors.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn record_dropped_events(&self, events: u64) {
        if events > 0 {
            self.dropped_events.fetch_add(events, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_peak_is_finite_and_the_counters_accumulate() {
        let status = OutputStatus::default();
        status.store_peak(0.25, 2);
        status.record_callback(128);
        status.record_callback(64);
        status.record_error();
        status.record_dropped_events(3);
        assert_eq!(status.peak(), 0.25);
        assert_eq!(status.clipped(), 2);
        assert_eq!(status.frames(), 192);
        assert_eq!(status.callbacks(), 2);
        assert_eq!(status.errors(), 1);
        assert_eq!(status.dropped_events(), 3);
        status.store_peak(f64::NAN, 0);
        assert_eq!(status.peak(), 0.0);
    }
}
