//! Atomics the audio callback writes and the window reads.
//!
//! None of these is a lock. A reading can land between a callback's peak store and its frame
//! counter update; the values are diagnostics, not a transaction. A peak is the largest absolute
//! sample of the last callback, already sanitised so a non-finite engine output is reported as
//! zero rather than read back as a NaN meter. The left and right peaks are channels 0 and 1;
//! the global peak is the maximum across every channel.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use vn_audio::Tail;

/// Live counters for one output stream.
#[derive(Debug, Default)]
pub struct OutputStatus {
    peak: AtomicU64,
    peak_left: AtomicU64,
    peak_right: AtomicU64,
    clipped: AtomicU64,
    frames: AtomicU64,
    callbacks: AtomicU64,
    errors: AtomicU64,
    dropped_events: AtomicU64,
    installed_plans: AtomicU64,
    rejected_plans: AtomicU64,
    latency_frames: AtomicU64,
    tail_frames: AtomicU64,
    tail_unbounded: AtomicBool,
}

impl OutputStatus {
    /// The peak absolute sample of the most recent callback, in `0.0..`.
    ///
    /// This is the maximum across every channel. A stereo meter uses [`peak_left`](Self::peak_left)
    /// and [`peak_right`](Self::peak_right) instead.
    #[must_use]
    pub fn peak(&self) -> f64 {
        f64::from_bits(self.peak.load(Ordering::Relaxed))
    }

    /// The peak absolute sample of channel 0 in the most recent callback.
    #[must_use]
    pub fn peak_left(&self) -> f64 {
        f64::from_bits(self.peak_left.load(Ordering::Relaxed))
    }

    /// The peak absolute sample of channel 1 in the most recent callback.
    ///
    /// A mono stream reports zero here.
    #[must_use]
    pub fn peak_right(&self) -> f64 {
        f64::from_bits(self.peak_right.load(Ordering::Relaxed))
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

    /// Scheduled events the engine rejected (late, invalid or beyond its schedule capacity)
    /// plus events refused by the control-side queue.
    #[must_use]
    pub fn dropped_events(&self) -> u64 {
        self.dropped_events.load(Ordering::Relaxed)
    }

    /// Replacement plans the callback installed.
    #[must_use]
    pub fn installed_plans(&self) -> u64 {
        self.installed_plans.load(Ordering::Relaxed)
    }

    /// Replacement plans the callback refused because the engine could not install them.
    #[must_use]
    pub fn rejected_plans(&self) -> u64 {
        self.rejected_plans.load(Ordering::Relaxed)
    }

    /// The installed plan's compiled path latency, in frames.
    ///
    /// This is the engine's alignment latency, not the device's measured round-trip latency.
    #[must_use]
    pub fn latency_frames(&self) -> u64 {
        self.latency_frames.load(Ordering::Relaxed)
    }

    /// The installed plan's conservative ring-out after its sources stop.
    #[must_use]
    pub fn tail(&self) -> Tail {
        if self.tail_unbounded.load(Ordering::Relaxed) {
            Tail::Unbounded
        } else {
            Tail::Frames(self.tail_frames.load(Ordering::Relaxed))
        }
    }

    pub(crate) fn store_peaks(&self, peak: f64, left: f64, right: f64, clipped: u64) {
        let finite = |value: f64| {
            if value.is_finite() { value.abs() } else { 0.0 }
        };
        self.peak.store(finite(peak).to_bits(), Ordering::Relaxed);
        self.peak_left.store(finite(left).to_bits(), Ordering::Relaxed);
        self.peak_right.store(finite(right).to_bits(), Ordering::Relaxed);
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

    pub(crate) fn record_installed_plan(&self) {
        self.installed_plans.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn record_rejected_plan(&self) {
        self.rejected_plans.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn store_graph(&self, latency_frames: usize, tail: Tail) {
        self.latency_frames
            .store(latency_frames as u64, Ordering::Relaxed);
        match tail {
            Tail::Frames(frames) => {
                self.tail_frames.store(frames, Ordering::Relaxed);
                self.tail_unbounded.store(false, Ordering::Relaxed);
            }
            Tail::Unbounded => {
                self.tail_unbounded.store(true, Ordering::Relaxed);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_peak_is_finite_and_the_counters_accumulate() {
        let status = OutputStatus::default();
        status.store_peaks(0.25, 0.25, 0.125, 2);
        status.record_callback(128);
        status.record_callback(64);
        status.record_error();
        status.record_dropped_events(3);
        status.record_installed_plan();
        status.record_rejected_plan();
        status.store_graph(4, Tail::Frames(10));
        assert_eq!(status.installed_plans(), 1);
        assert_eq!(status.rejected_plans(), 1);
        assert_eq!(status.latency_frames(), 4);
        assert_eq!(status.tail(), Tail::Frames(10));
        status.store_graph(0, Tail::Unbounded);
        assert_eq!(status.tail(), Tail::Unbounded);
        assert_eq!(status.peak(), 0.25);
        assert_eq!(status.peak_left(), 0.25);
        assert_eq!(status.peak_right(), 0.125);
        assert_eq!(status.clipped(), 2);
        assert_eq!(status.frames(), 192);
        assert_eq!(status.callbacks(), 2);
        assert_eq!(status.errors(), 1);
        assert_eq!(status.dropped_events(), 3);
        status.store_peaks(f64::NAN, f64::NAN, f64::INFINITY, 0);
        assert_eq!(status.peak(), 0.0);
        assert_eq!(status.peak_left(), 0.0);
        assert_eq!(status.peak_right(), 0.0);
    }
}
