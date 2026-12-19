//! Atomics the audio callback writes and the window reads.
//!
//! None of these is a lock. A reading can land between a callback's peak store and its frame
//! counter update; the values are diagnostics, not a transaction. A peak is the largest absolute
//! sample of the last callback, already sanitised so a non-finite engine output is reported as
//! zero rather than read back as a NaN meter. The left and right peaks are channels 0 and 1;
//! the global peak is the maximum across every channel.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

use vn_audio::Tail;

use crate::error::{StreamError, StreamFailure, StreamSource};

/// The host's most recent output-callback instants, in nanoseconds on that stream's clock.
///
/// The origin is the host's monotonic stream instant and is not guaranteed to be shared with an
/// input stream. Treat these as observations of one stream; the A3 clock rule forbids
/// subtracting one stream's instant from another's without a verified shared origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputTiming {
    /// When the output callback was invoked.
    pub callback_nanos: u64,
    /// When the host predicts the block will be played by the device.
    pub playback_nanos: u64,
}

/// The host's most recent input-callback instants, in nanoseconds on that stream's clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputTiming {
    /// When the input callback was invoked.
    pub callback_nanos: u64,
    /// When the host says the data was captured from the device.
    pub capture_nanos: u64,
}

/// Live counters for one output stream and its paired input stream, when present.
#[derive(Debug, Default)]
pub struct OutputStatus {
    peak: AtomicU64,
    peak_left: AtomicU64,
    peak_right: AtomicU64,
    clipped: AtomicU64,
    frames: AtomicU64,
    callbacks: AtomicU64,
    callback_gaps: AtomicU64,
    callback_max_gap_nanos: AtomicU64,
    errors: AtomicU64,
    dropped_events: AtomicU64,
    installed_plans: AtomicU64,
    rejected_plans: AtomicU64,
    latency_frames: AtomicU64,
    tail_frames: AtomicU64,
    tail_unbounded: AtomicBool,
    output_callback_nanos: AtomicU64,
    output_playback_nanos: AtomicU64,
    output_timing_valid: AtomicBool,
    input_frames: AtomicU64,
    input_callbacks: AtomicU64,
    input_overruns: AtomicU64,
    input_underruns: AtomicU64,
    input_errors: AtomicU64,
    input_callback_nanos: AtomicU64,
    input_capture_nanos: AtomicU64,
    input_timing_valid: AtomicBool,
    last_error_source: AtomicU8,
    last_error_kind: AtomicU8,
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

    /// Callbacks that arrived noticeably later than the previous block's duration.
    ///
    /// This is an observation of the host's callback instants, not a device underrun counter:
    /// hosts differ in how much slack they report and in whether a missed deadline produces a
    /// stream error at all. A rising count alongside audible dropouts is evidence that the
    /// callback is being starved; a zero count does not prove the device has never clicked.
    #[must_use]
    pub fn callback_gaps(&self) -> u64 {
        self.callback_gaps.load(Ordering::Relaxed)
    }

    /// The largest interval between two output callbacks, in nanoseconds.
    #[must_use]
    pub fn callback_max_gap_nanos(&self) -> u64 {
        self.callback_max_gap_nanos.load(Ordering::Relaxed)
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

    /// The most recent output callback's instants, or `None` before the first callback.
    ///
    /// The origin is the host's output stream clock. Do not subtract an input stream instant from
    /// it unless that host's shared origin has been verified; A3 keeps the two streams separate.
    #[must_use]
    pub fn output_timing(&self) -> Option<OutputTiming> {
        if !self.output_timing_valid.load(Ordering::Acquire) {
            return None;
        }
        Some(OutputTiming {
            callback_nanos: self.output_callback_nanos.load(Ordering::Relaxed),
            playback_nanos: self.output_playback_nanos.load(Ordering::Relaxed),
        })
    }

    /// The most recent input callback's instants, or `None` before the first callback.
    ///
    /// The origin is the host's input stream clock. Do not subtract an output stream instant from
    /// it unless that host's shared origin has been verified; A3 keeps the two streams separate.
    #[must_use]
    pub fn input_timing(&self) -> Option<InputTiming> {
        if !self.input_timing_valid.load(Ordering::Acquire) {
            return None;
        }
        Some(InputTiming {
            callback_nanos: self.input_callback_nanos.load(Ordering::Relaxed),
            capture_nanos: self.input_capture_nanos.load(Ordering::Relaxed),
        })
    }

    /// Frames the input stream delivered to the adapter, including frames later dropped on an
    /// overrun.
    #[must_use]
    pub fn input_frames(&self) -> u64 {
        self.input_frames.load(Ordering::Relaxed)
    }

    /// Input data callbacks the device has made.
    #[must_use]
    pub fn input_callbacks(&self) -> u64 {
        self.input_callbacks.load(Ordering::Relaxed)
    }

    /// Input frames dropped because the bounded ring was full when they arrived.
    #[must_use]
    pub fn input_overruns(&self) -> u64 {
        self.input_overruns.load(Ordering::Relaxed)
    }

    /// Input frames zero-filled because the ring was short when the output callback needed them.
    #[must_use]
    pub fn input_underruns(&self) -> u64 {
        self.input_underruns.load(Ordering::Relaxed)
    }

    /// Errors reported by the host for the input stream since it started.
    #[must_use]
    pub fn input_errors(&self) -> u64 {
        self.input_errors.load(Ordering::Relaxed)
    }

    /// The most recent classified stream error, or `None` before any stream error.
    #[must_use]
    pub fn last_error(&self) -> Option<StreamFailure> {
        let source = StreamSource::from_code(self.last_error_source.load(Ordering::Acquire))?;
        let kind = StreamError::from_code(self.last_error_kind.load(Ordering::Relaxed))?;
        Some(StreamFailure { source, kind })
    }

    /// The most recent stream error that suggests a control-side stop and rebuild.
    ///
    /// This is a decision aid, not an automatic action. The control side may drop its `Output`
    /// or `Duplex` (which stops the callback) and build a new engine and stream. The callback
    /// only records the error and never opens a device. A `DeviceChanged` observation is
    /// reported by [`last_error`](Self::last_error) but is not included here; the owner decides
    /// whether to follow a default-device change.
    #[must_use]
    pub fn recovery_needed(&self) -> Option<StreamFailure> {
        self.last_error()
            .filter(|failure| failure.kind.suggests_rebuild())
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

    pub(crate) fn record_callback_interval(&self, interval_nanos: u64, expected_nanos: u64) {
        if interval_nanos == 0 || expected_nanos == 0 {
            return;
        }
        self.callback_max_gap_nanos
            .fetch_max(interval_nanos, Ordering::Relaxed);
        let allowed = expected_nanos
            .saturating_mul(3)
            .saturating_div(2)
            .saturating_add(2_000_000);
        if interval_nanos > allowed {
            self.callback_gaps.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub(crate) fn record_error(&self) {
        self.errors.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn record_stream_error(&self, source: StreamSource, kind: StreamError) {
        self.last_error_kind.store(kind.code(), Ordering::Relaxed);
        self.last_error_source.store(source.code(), Ordering::Release);
        match source {
            StreamSource::Output => {
                self.errors.fetch_add(1, Ordering::Relaxed);
            }
            StreamSource::Input => {
                self.input_errors.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    pub(crate) fn store_output_timing(&self, callback_nanos: u64, playback_nanos: u64) {
        self.output_callback_nanos
            .store(callback_nanos, Ordering::Relaxed);
        self.output_playback_nanos
            .store(playback_nanos, Ordering::Relaxed);
        self.output_timing_valid.store(true, Ordering::Release);
    }

    pub(crate) fn store_input_timing(&self, callback_nanos: u64, capture_nanos: u64) {
        self.input_callback_nanos.store(callback_nanos, Ordering::Relaxed);
        self.input_capture_nanos.store(capture_nanos, Ordering::Relaxed);
        self.input_timing_valid.store(true, Ordering::Release);
    }

    pub(crate) fn record_input_frames(&self, frames: u64) {
        if frames > 0 {
            self.input_frames.fetch_add(frames, Ordering::Relaxed);
        }
    }

    pub(crate) fn record_input_callback(&self) {
        self.input_callbacks.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn record_input_overruns(&self, frames: u64) {
        if frames > 0 {
            self.input_overruns.fetch_add(frames, Ordering::Relaxed);
        }
    }

    pub(crate) fn record_input_underruns(&self, frames: u64) {
        if frames > 0 {
            self.input_underruns.fetch_add(frames, Ordering::Relaxed);
        }
    }

    pub(crate) fn record_input_error(&self) {
        self.input_errors.fetch_add(1, Ordering::Relaxed);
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

    #[test]
    fn stream_errors_are_classified_and_recovery_is_advice_only() {
        let status = OutputStatus::default();
        assert_eq!(status.last_error(), None);
        assert_eq!(status.recovery_needed(), None);

        status.record_stream_error(StreamSource::Output, StreamError::DeviceNotAvailable);
        assert_eq!(status.errors(), 1);
        assert_eq!(
            status.last_error(),
            Some(StreamFailure {
                source: StreamSource::Output,
                kind: StreamError::DeviceNotAvailable,
            })
        );
        assert_eq!(
            status.recovery_needed(),
            Some(StreamFailure {
                source: StreamSource::Output,
                kind: StreamError::DeviceNotAvailable,
            })
        );

        status.record_stream_error(StreamSource::Input, StreamError::Xrun);
        assert_eq!(status.input_errors(), 1);
        assert_eq!(
            status.last_error(),
            Some(StreamFailure {
                source: StreamSource::Input,
                kind: StreamError::Xrun,
            })
        );
        assert_eq!(status.recovery_needed(), None);

        status.record_stream_error(StreamSource::Output, StreamError::DeviceChanged);
        assert_eq!(status.errors(), 2);
        assert_eq!(
            status.last_error(),
            Some(StreamFailure {
                source: StreamSource::Output,
                kind: StreamError::DeviceChanged,
            })
        );
        assert_eq!(
            status.recovery_needed(),
            None,
            "a route change is reported but the owner decides whether to follow it"
        );
    }

    #[test]
    fn input_observations_are_stored_separately_from_output_observations() {
        let status = OutputStatus::default();
        assert_eq!(status.output_timing(), None);
        assert_eq!(status.input_timing(), None);

        status.store_output_timing(100, 150);
        status.store_input_timing(200, 250);
        status.record_input_frames(64);
        status.record_input_callback();
        status.record_input_overruns(3);
        status.record_input_underruns(4);
        status.record_input_error();

        assert_eq!(
            status.output_timing(),
            Some(OutputTiming {
                callback_nanos: 100,
                playback_nanos: 150,
            })
        );
        assert_eq!(
            status.input_timing(),
            Some(InputTiming {
                callback_nanos: 200,
                capture_nanos: 250,
            })
        );
        assert_eq!(status.input_frames(), 64);
        assert_eq!(status.input_callbacks(), 1);
        assert_eq!(status.input_overruns(), 3);
        assert_eq!(status.input_underruns(), 4);
        assert_eq!(status.input_errors(), 1);
    }

    #[test]
    fn a_late_callback_is_counted_and_the_largest_interval_is_kept() {
        let status = OutputStatus::default();
        status.record_callback_interval(10_000_000, 10_000_000);
        assert_eq!(status.callback_gaps(), 0);
        assert_eq!(status.callback_max_gap_nanos(), 10_000_000);

        status.record_callback_interval(20_000_000, 10_000_000);
        assert_eq!(status.callback_gaps(), 1);
        assert_eq!(status.callback_max_gap_nanos(), 20_000_000);

        status.record_callback_interval(15_000_000, 10_000_000);
        assert_eq!(
            status.callback_gaps(),
            1,
            "an interval inside the 1.5x + 2 ms allowance is ordinary jitter"
        );
    }
}
