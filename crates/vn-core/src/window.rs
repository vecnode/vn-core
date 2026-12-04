//! A bounded history of samples, and the two figures a readout draws from it.
//!
//! Every number a desktop window shows over time is "a value and how it got here": the CPU
//! share and its last sixty readings, a download and its recent rate, a scan and the findings
//! it raised. Each of those is a window over a series that must not grow — a program left open
//! for a week that keeps every sample is a memory leak with a nice name — and the figure
//! beside the series is almost always its average.
//!
//! This is **not** an operating-system window. [`Window`] is a window over time: a fixed
//! number of the most recent samples, oldest first.
//!
//! The three types here answer three different questions, and they compose:
//!
//! - [`Window`] keeps the last *N* samples and answers [`Window::mean`], [`Window::max`] and
//!   [`Window::min`] over them;
//! - [`Ema`] is one number that follows a series without storing it, for a value that is drawn
//!   every frame and does not want a buffer behind it;
//! - [`Rate`] turns a monotonically increasing counter — bytes downloaded, items scanned — and
//!   a caller-supplied timestamp into a per-second figure.
//!
//! All three are class P of the contract in `docs/UPSTREAM-CANDIDATES.md` §3: a sample arriving
//! may allocate only into the buffer the caller already sized, and the work per sample is
//! constant. A [`Window`] allocates once, in [`Window::new`], and never again.

use std::collections::VecDeque;

/// The most recent `capacity` samples, oldest first.
///
/// Constructed once with a capacity, it never grows: a push into a full window evicts the
/// oldest sample and hands it back, so a caller that needs to react to what fell out can. The
/// allocation happens in [`Window::new`]; a push is O(1) and allocates nothing.
///
/// The capacity is a value rather than a const generic so the type works for any sample, not
/// only the `Copy` ones: a window of parsed records is as reasonable as a window of
/// percentages.
#[derive(Debug, Clone)]
pub struct Window<T> {
    items: VecDeque<T>,
    capacity: usize,
}

impl<T> Window<T> {
    /// An empty window that will hold `capacity` samples.
    ///
    /// A capacity of zero is treated as one: a window that can hold nothing is not a window,
    /// and silently discarding every sample would be a worse answer than keeping the newest.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            items: VecDeque::with_capacity(capacity),
            capacity,
        }
    }

    /// Add a sample, returning the one it evicted when the window was full.
    pub fn push(&mut self, sample: T) -> Option<T> {
        let evicted = if self.items.len() >= self.capacity {
            self.items.pop_front()
        } else {
            None
        };
        self.items.push_back(sample);
        evicted
    }

    /// How many samples are held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether the window holds nothing yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Whether the window has reached its capacity.
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.items.len() >= self.capacity
    }

    /// How many samples the window holds at most.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// The samples, oldest first. Iterate in reverse for newest first.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &T> {
        self.items.iter()
    }

    /// The newest sample.
    #[must_use]
    pub fn last(&self) -> Option<&T> {
        self.items.back()
    }

    /// Drop every sample, keeping the capacity and the allocation.
    pub fn clear(&mut self) {
        self.items.clear();
    }
}

/// A sample a [`Window`] can average.
///
/// Implemented for the numeric types a readout uses. `usize` is deliberately absent: its range
/// depends on the target's pointer width, so the same program would average a different range
/// on a 32-bit and a 64-bit build. A caller with a `usize` passes it as a `u64`.
///
/// The conversion is `as f64`, which is exact to 2^53 and rounds above it. An average of
/// counters in the billions is a figure drawn with three digits, so the rounding is stated
/// rather than hidden behind a conversion that would pretend it cannot happen.
pub trait Sample: Copy {
    /// The sample as an `f64`.
    fn as_f64(self) -> f64;
}

impl Sample for u8 {
    fn as_f64(self) -> f64 {
        f64::from(self)
    }
}

impl Sample for u16 {
    fn as_f64(self) -> f64 {
        f64::from(self)
    }
}

impl Sample for u32 {
    fn as_f64(self) -> f64 {
        f64::from(self)
    }
}

impl Sample for u64 {
    fn as_f64(self) -> f64 {
        self as f64
    }
}

impl Sample for i8 {
    fn as_f64(self) -> f64 {
        f64::from(self)
    }
}

impl Sample for i16 {
    fn as_f64(self) -> f64 {
        f64::from(self)
    }
}

impl Sample for i32 {
    fn as_f64(self) -> f64 {
        f64::from(self)
    }
}

impl Sample for i64 {
    fn as_f64(self) -> f64 {
        self as f64
    }
}

impl Sample for f32 {
    fn as_f64(self) -> f64 {
        f64::from(self)
    }
}

impl Sample for f64 {
    fn as_f64(self) -> f64 {
        self
    }
}

impl<T: Sample> Window<T> {
    /// The average of the samples, or `None` when there are none.
    ///
    /// The sum is `f64`, so a window of `f32` readings does not accumulate the rounding error
    /// a `f32` sum would. See [`Sample`] for what that costs at the very top of the range.
    #[must_use]
    pub fn mean(&self) -> Option<f64> {
        if self.items.is_empty() {
            return None;
        }
        let sum: f64 = self.items.iter().map(|sample| sample.as_f64()).sum();
        Some(sum / self.items.len() as f64)
    }

    /// The largest sample, as `f64`; `None` when there are none.
    ///
    /// As `f64` rather than `T` because the useful samples include `f32`, which has no `Ord`:
    /// a NaN reading is skipped by `f64::max` rather than allowed to poison the answer.
    #[must_use]
    pub fn max(&self) -> Option<f64> {
        self.items.iter().map(|sample| sample.as_f64()).reduce(f64::max)
    }

    /// The smallest sample, as `f64`; `None` when there are none.
    #[must_use]
    pub fn min(&self) -> Option<f64> {
        self.items.iter().map(|sample| sample.as_f64()).reduce(f64::min)
    }
}

/// An exponential moving average: one number that follows a series.
///
/// `alpha` is how much of the new sample is taken: 1.0 passes it through and smooths nothing,
/// 0.2 takes a fifth and follows slowly. The first sample becomes the value — starting from
/// zero would make a readout spend its first seconds climbing out of a hole it invented.
///
/// A non-finite sample is ignored rather than folded in. One `NaN` reading from a counter that
/// divided by zero must not poison the rest of the series, which is exactly what
/// `current + alpha * (NaN - current)` would do.
#[derive(Debug, Clone, Copy)]
pub struct Ema {
    alpha: f32,
    value: Option<f32>,
}

impl Ema {
    /// A moving average that takes `alpha` of each sample.
    ///
    /// The value is clamped to `0.0..=1.0`; a non-finite `alpha` is treated as 1.0, which is
    /// "no smoothing" rather than "freeze forever".
    #[must_use]
    pub fn new(alpha: f32) -> Self {
        let alpha = if alpha.is_finite() {
            alpha.clamp(0.0, 1.0)
        } else {
            1.0
        };
        Self { alpha, value: None }
    }

    /// Fold a sample in and return the new average.
    pub fn update(&mut self, sample: f32) -> f32 {
        if !sample.is_finite() {
            return self.value.unwrap_or(0.0);
        }
        let next = match self.value {
            None => sample,
            Some(current) => current + self.alpha * (sample - current),
        };
        self.value = Some(next);
        next
    }

    /// The current average, or `None` before the first sample.
    #[must_use]
    pub fn value(&self) -> Option<f32> {
        self.value
    }

    /// The share of each sample this average takes.
    #[must_use]
    pub fn alpha(&self) -> f32 {
        self.alpha
    }

    /// Forget the value, keeping the coefficient.
    pub fn reset(&mut self) {
        self.value = None;
    }
}

impl Default for Ema {
    /// An average that follows half of each sample — a stated default rather than a guess.
    fn default() -> Self {
        Self::new(0.5)
    }
}

/// A per-second figure from a counter and a timestamp.
///
/// The caller owns the clock and the counter; this owns the division. `update` takes the
/// counter's current value (bytes downloaded, items scanned) and the milliseconds elapsed
/// since the caller started — a number it already has from its own `Instant`, which is why
/// this type never reads a clock of its own.
///
/// It answers the *instantaneous* rate between two samples. For a figure that does not jump
/// with every packet, feed the result to an [`Ema`], or keep a [`Window`] of them and take the
/// mean — the three are designed to be used together.
#[derive(Debug, Clone, Copy, Default)]
pub struct Rate {
    primed: bool,
    last_counter: u64,
    last_millis: i64,
    per_second: f64,
}

impl Rate {
    /// A rate that has not seen a sample yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Record a counter reading and return the rate since the previous one.
    ///
    /// The first call primes the window and returns `0.0`: one reading says nothing about a
    /// speed. A counter that goes backwards is a restarted transfer, and it re-bases rather
    /// than reporting a negative rate; a timestamp that does not advance cannot be divided by,
    /// so it also reports `0.0` and waits for the next sample.
    pub fn update(&mut self, counter: u64, elapsed_millis: i64) -> f64 {
        let primed = self.primed;
        let previous_counter = self.last_counter;
        let previous_millis = self.last_millis;

        self.primed = true;
        self.last_counter = counter;
        self.last_millis = elapsed_millis;

        if !primed || elapsed_millis <= previous_millis || counter < previous_counter {
            self.per_second = 0.0;
            return 0.0;
        }

        let delta_counter = (counter - previous_counter) as f64;
        let delta_millis = (elapsed_millis - previous_millis) as f64;
        self.per_second = delta_counter * 1_000.0 / delta_millis;
        self.per_second
    }

    /// The rate from the last two readings, or `0.0` before there are two.
    #[must_use]
    pub fn per_second(&self) -> f64 {
        self.per_second
    }

    /// Forget the readings, keeping nothing.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_keeps_the_newest_and_hands_back_the_oldest() {
        let mut window = Window::new(3);
        assert_eq!(window.push(1), None);
        assert_eq!(window.push(2), None);
        assert_eq!(window.push(3), None);
        assert_eq!(window.push(4), Some(1));
        let samples: Vec<i32> = window.iter().copied().collect();
        assert_eq!(samples, [2, 3, 4]);
        assert_eq!(window.last(), Some(&4));
        assert_eq!(window.len(), 3);
        assert!(window.is_full());
    }

    #[test]
    fn a_zero_capacity_still_holds_the_newest_sample() {
        let mut window = Window::new(0);
        assert_eq!(window.capacity(), 1);
        assert_eq!(window.push("first"), None);
        assert_eq!(window.push("second"), Some("first"));
        assert_eq!(window.len(), 1);
    }

    #[test]
    fn a_push_never_reallocates() {
        // The class-P proof: the buffer is sized once, in `new`, and 10 000 samples later the
        // allocation is the same one.
        let mut window = Window::new(60);
        let allocated = window.items.capacity();
        for sample in 0..10_000_u32 {
            window.push(sample);
        }
        assert_eq!(window.items.capacity(), allocated);
        assert_eq!(window.len(), 60);
    }

    #[test]
    fn an_empty_window_has_no_figures() {
        let window: Window<f32> = Window::new(8);
        assert!(window.is_empty());
        assert_eq!(window.mean(), None);
        assert_eq!(window.max(), None);
        assert_eq!(window.min(), None);
        assert_eq!(window.last(), None);
    }

    #[test]
    fn the_figures_are_the_mean_the_max_and_the_min() {
        let mut window = Window::new(4);
        for sample in [2.0_f32, 4.0, 6.0, 8.0] {
            window.push(sample);
        }
        assert_eq!(window.mean(), Some(5.0));
        assert_eq!(window.max(), Some(8.0));
        assert_eq!(window.min(), Some(2.0));
    }

    #[test]
    fn a_counter_window_reports_its_mean() {
        let mut window = Window::new(4);
        for sample in [1_000_u64, 2_000, 3_000, 4_000] {
            window.push(sample);
        }
        assert_eq!(window.mean(), Some(2_500.0));
        assert_eq!(window.max(), Some(4_000.0));
    }

    #[test]
    fn a_window_holds_a_value_that_is_not_copy() {
        // The timeline a scanner keeps is a window of records, not of numbers.
        let mut window = Window::new(2);
        window.push(String::from("first"));
        window.push(String::from("second"));
        assert_eq!(window.push(String::from("third")), Some("first".to_owned()));
        let newest: Vec<&str> = window.iter().rev().map(String::as_str).collect();
        assert_eq!(newest, ["third", "second"]);
    }

    #[test]
    fn a_window_is_cleared_without_losing_its_capacity() {
        let mut window = Window::new(3);
        for sample in 0..3 {
            window.push(sample);
        }
        window.clear();
        assert!(window.is_empty());
        assert!(!window.is_full());
        assert_eq!(window.capacity(), 3);
        assert_eq!(window.push(9), None);
    }

    #[test]
    fn an_average_that_takes_everything_passes_the_sample_through() {
        let mut ema = Ema::new(1.0);
        assert_eq!(ema.update(10.0), 10.0);
        assert_eq!(ema.update(20.0), 20.0);
    }

    #[test]
    fn an_average_that_takes_half_lands_in_the_middle() {
        let mut ema = Ema::new(0.5);
        assert_eq!(ema.update(10.0), 10.0);
        assert_eq!(ema.update(20.0), 15.0);
        assert_eq!(ema.update(15.0), 15.0);
        assert_eq!(ema.value(), Some(15.0));
        assert_eq!(ema.alpha(), 0.5);
    }

    #[test]
    fn an_average_that_takes_nothing_holds_the_first_sample() {
        let mut ema = Ema::new(0.0);
        assert_eq!(ema.update(10.0), 10.0);
        assert_eq!(ema.update(99.0), 10.0);
    }

    #[test]
    fn one_bad_sample_does_not_poison_the_series() {
        let mut ema = Ema::new(0.5);
        assert_eq!(ema.update(10.0), 10.0);
        assert_eq!(ema.update(f32::NAN), 10.0);
        assert_eq!(ema.update(f32::INFINITY), 10.0);
        assert_eq!(ema.update(20.0), 15.0);
    }

    #[test]
    fn a_coefficient_outside_the_range_is_clamped() {
        assert_eq!(Ema::new(2.0).alpha(), 1.0);
        assert_eq!(Ema::new(-1.0).alpha(), 0.0);
        assert_eq!(Ema::new(f32::NAN).alpha(), 1.0);
        assert_eq!(Ema::default().alpha(), 0.5);
    }

    #[test]
    fn a_reset_average_starts_from_the_next_sample() {
        let mut ema = Ema::new(0.5);
        ema.update(10.0);
        ema.reset();
        assert_eq!(ema.value(), None);
        assert_eq!(ema.update(40.0), 40.0);
    }

    #[test]
    fn a_rate_needs_two_readings() {
        let mut rate = Rate::new();
        assert_eq!(rate.update(0, 0), 0.0);
        assert_eq!(rate.update(1_000, 1_000), 1_000.0);
        assert_eq!(rate.per_second(), 1_000.0);
    }

    #[test]
    fn a_rate_is_per_second_not_per_millisecond() {
        let mut rate = Rate::new();
        rate.update(0, 0);
        // 500 bytes in 250 ms is 2 000 bytes a second.
        assert_eq!(rate.update(500, 250), 2_000.0);
    }

    #[test]
    fn a_restarted_counter_re_bases_instead_of_going_negative() {
        let mut rate = Rate::new();
        rate.update(0, 0);
        assert_eq!(rate.update(1_000, 1_000), 1_000.0);
        // The transfer restarted: the counter is lower than the last reading.
        assert_eq!(rate.update(10, 2_000), 0.0);
        assert_eq!(rate.per_second(), 0.0);
        // And it recovers on the next pair.
        assert_eq!(rate.update(510, 2_500), 1_000.0);
    }

    #[test]
    fn a_clock_that_does_not_advance_cannot_be_divided_by() {
        let mut rate = Rate::new();
        rate.update(0, 1_000);
        assert_eq!(rate.update(500, 1_000), 0.0);
        assert_eq!(rate.update(900, 500), 0.0);
        assert_eq!(rate.per_second(), 0.0);
    }

    #[test]
    fn a_reset_rate_forgets_its_readings() {
        let mut rate = Rate::new();
        rate.update(0, 0);
        rate.update(1_000, 1_000);
        rate.reset();
        assert_eq!(rate.per_second(), 0.0);
        assert_eq!(rate.update(5_000, 9_000), 0.0, "primed again");
        assert_eq!(rate.update(6_000, 10_000), 1_000.0);
    }

    #[test]
    fn the_three_compose_the_way_a_download_readout_needs() {
        // A rate that jumps every sample, smoothed by an average, with the recent values kept
        // for a sparkline: the shape the personal assistant's download page needs.
        let mut rate = Rate::new();
        let mut ema = Ema::new(0.5);
        let mut window: Window<f64> = Window::new(8);
        rate.update(0, 0);
        for step in 1..=4_u64 {
            let counter = step * 1_000;
            let millis = i64::try_from(step).unwrap_or(4) * 1_000;
            let per_second = rate.update(counter, millis);
            window.push(ema.update(per_second as f32) as f64);
        }
        assert_eq!(window.len(), 4);
        assert_eq!(window.last(), Some(&1_000.0_f64));
        assert_eq!(window.mean(), Some(1_000.0));
    }
}
