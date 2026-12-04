//! Jittered intervals, and noticing that the machine slept.
//!
//! A scheduled scan that every installation runs at exactly the same minute is a
//! thundering herd pointed at the same machine — and, for a suite that is local-only, a
//! neat way to make four applications do work at the same instant. The interval
//! therefore carries a bounded random spread and is deterministic from a seed, so a test
//! can state what it does.

/// A repeating interval with a bounded, seeded spread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Interval {
    base_seconds: u64,
    spread_percent: u8,
    seed: u64,
}

impl Interval {
    /// An interval of `base_seconds`, spread by `spread_percent`, deterministic in `seed`.
    ///
    /// `spread_percent` is clamped to 0..=50: an interval that can move by more than half
    /// its own length is not an interval.
    #[must_use]
    pub fn new(base_seconds: u64, spread_percent: u8, seed: u64) -> Self {
        Self {
            base_seconds,
            spread_percent: spread_percent.min(50),
            seed,
        }
    }

    /// The length of the next period, in seconds, for the given tick number.
    ///
    /// A small integer hash spreads consecutive ticks; the result stays within
    /// `base ± base * spread / 100`.
    #[must_use]
    pub fn period(&self, tick: u64) -> u64 {
        if self.spread_percent == 0 {
            return self.base_seconds;
        }
        let mixed = splitmix64(self.seed ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let span = u64::from(self.spread_percent) * 2;
        let offset = (mixed % (span + 1)) as i64 - i64::from(self.spread_percent);
        let delta = self.base_seconds.saturating_mul(offset.unsigned_abs()) / 100;
        if offset >= 0 {
            self.base_seconds.saturating_add(delta)
        } else {
            self.base_seconds.saturating_sub(delta)
        }
    }

    /// When the next run is due, given the last run and the current time in Unix seconds.
    #[must_use]
    pub fn due_at(&self, last_unix: i64, tick: u64) -> i64 {
        last_unix.saturating_add(self.period(tick) as i64)
    }
}

/// Whether a gap is long enough to be a sleep rather than a slow frame.
///
/// A desktop process that sees three missed beats in a row was almost certainly
/// suspended; the caller should treat it as "the interval may have passed while asleep"
/// rather than pretending the time did not happen.
#[must_use]
pub fn slept_through(last_seen_unix: i64, now_unix: i64, beat_seconds: u64) -> bool {
    let gap = now_unix.saturating_sub(last_seen_unix);
    gap > (beat_seconds as i64).saturating_mul(2)
}

/// SplitMix64, the small finaliser this module needs and does not deserve a crate for.
fn splitmix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = value;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spread_interval_stays_inside_its_bounds() {
        let interval = Interval::new(3_600, 10, 7);
        for tick in 0..500 {
            let period = interval.period(tick);
            assert!(
                (3_240..=3_960).contains(&period),
                "period {period} left the ±10 % band"
            );
        }
    }

    #[test]
    fn no_spread_is_exactly_the_base() {
        let interval = Interval::new(600, 0, 1);
        for tick in 0..50 {
            assert_eq!(interval.period(tick), 600);
        }
    }

    #[test]
    fn the_same_seed_and_tick_give_the_same_period() {
        let a = Interval::new(3_600, 10, 42);
        let b = Interval::new(3_600, 10, 42);
        assert_eq!(a.period(9), b.period(9));
    }

    #[test]
    fn a_long_gap_is_a_sleep() {
        assert!(!slept_through(1_000, 1_004, 2));
        assert!(slept_through(1_000, 1_100, 2));
    }
}
