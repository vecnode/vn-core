//! Civil time, without a clock and without a time-zone database.
//!
//! The domain never reads the system clock: a caller passes the Unix seconds it obtained, or
//! the milliseconds it measured. What this module owns is the arithmetic between those
//! numbers and the three things an interface shows: an ISO-8601 instant, a date, and a
//! distance in words — "3 days ago", "in 2 weeks", "1h 30m".
//!
//! The last one has a rule the other two do not, and it is why [`Age`] is a type rather than a
//! `String`. A sentence is language: [`Age`] can print English for a log or a report, but a
//! window whose copy is Portuguese matches [`AgeUnit`] and writes its own sentence. Putting the
//! English in the core and localising later would mean parsing it back out.

use std::fmt;

/// Format Unix seconds as `YYYY-MM-DDTHH:MM:SSZ`.
#[must_use]
pub fn format_unix(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = of_day / 3_600;
    let minute = (of_day % 3_600) / 60;
    let second = of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Format Unix seconds as `YYYY-MM-DD`.
#[must_use]
pub fn date_unix(seconds: i64) -> String {
    let (year, month, day) = civil_from_days(seconds.div_euclid(86_400));
    format!("{year:04}-{month:02}-{day:02}")
}

/// The civil date for a count of days since 1970-01-01.
///
/// Howard Hinnant's `civil_from_days`, which is exact for every date this program can
/// meet and has no table to get wrong.
#[must_use]
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// The count of days since 1970-01-01 for a civil date.
#[must_use]
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let month = i64::from(month);
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The weekday, 0 = Monday.
#[must_use]
pub fn weekday(days: i64) -> u8 {
    ((days + 3).rem_euclid(7)) as u8
}

/// The size of a distance, with the unit a person would use for it.
///
/// This is the localisable half of [`Age`]: a window matches on it and writes the sentence in
/// its own language. [`fmt::Display`] gives the English one, for a log, a report or a
/// command-line tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgeUnit {
    /// Less than a second, in either direction.
    JustNow,
    /// A count of seconds, below one minute.
    Seconds(u64),
    /// A count of minutes, below one hour.
    Minutes(u64),
    /// A count of hours, below one day.
    Hours(u64),
    /// A count of days, below one week.
    Days(u64),
    /// A count of weeks, below one month.
    Weeks(u64),
    /// A count of thirty-day months, below one year.
    Months(u64),
    /// A count of 365-day years.
    Years(u64),
}

impl fmt::Display for AgeUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::JustNow => f.write_str("just now"),
            Self::Seconds(count) => write_count(f, count, "second"),
            Self::Minutes(count) => write_count(f, count, "minute"),
            Self::Hours(count) => write_count(f, count, "hour"),
            Self::Days(count) => write_count(f, count, "day"),
            Self::Weeks(count) => write_count(f, count, "week"),
            Self::Months(count) => write_count(f, count, "month"),
            Self::Years(count) => write_count(f, count, "year"),
        }
    }
}

/// How long ago something happened, or how long until it does.
///
/// A distance in one direction or the other: `Age::between(now, then)` with `then` in the past
/// reads "3 days ago", and with `then` in the future reads "in 3 days". The answer is a value,
/// not a clock reading — nothing here calls the system clock.
///
/// **A `then` of 0 is "never recorded".** A timestamp of zero is 1970 on the one hand and the
/// value a field holds when a collector never filled it on the other; every application in the
/// suite means the second, and a file whose file system reports no modification time reports
/// zero for the same reason. [`Age::unknown`] is that case, and it prints "unknown".
///
/// Months are thirty days and years are 365, because a distance in words does not need a
/// calendar and a calendar here would need a time-zone database. The boundaries match the two
/// implementations this replaced: a week appears at seven days, a month at thirty, a year at
/// 365 — which is why a 360-day age reads "12 months ago" rather than "0 years ago".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Age {
    /// Seconds from `then` to `now`; positive is the past. `None` is "never recorded".
    seconds: Option<i64>,
}

impl Age {
    /// The distance between two Unix timestamps.
    ///
    /// The argument order is `(now, then)` — the order the sentence is spoken in. One of the
    /// two copies this replaced took `(then, now)`, which is worth saying out loud because the
    /// two are indistinguishable to a compiler.
    #[must_use]
    pub fn between(now_unix: i64, then_unix: i64) -> Self {
        if then_unix == 0 {
            return Self { seconds: None };
        }
        Self {
            seconds: Some(now_unix.saturating_sub(then_unix)),
        }
    }

    /// A distance that was never recorded.
    #[must_use]
    pub fn unknown() -> Self {
        Self { seconds: None }
    }

    /// A distance from a raw count of seconds; positive is the past.
    #[must_use]
    pub fn from_seconds(seconds: i64) -> Self {
        Self {
            seconds: Some(seconds),
        }
    }

    /// Whether the value is the "never recorded" case.
    #[must_use]
    pub fn is_unknown(self) -> bool {
        self.seconds.is_none()
    }

    /// Whether the timestamp is in the future. `false` when it is unknown.
    #[must_use]
    pub fn is_future(self) -> bool {
        self.seconds.is_some_and(|seconds| seconds < 0)
    }

    /// The size and unit of the distance, for a caller that writes its own sentence.
    ///
    /// `None` for an unknown age, which is not a distance of zero and must not be drawn as
    /// "just now".
    #[must_use]
    pub fn unit(self) -> Option<AgeUnit> {
        let seconds = self.seconds?;
        let magnitude = seconds.unsigned_abs();
        Some(match magnitude {
            0 => AgeUnit::JustNow,
            1..=59 => AgeUnit::Seconds(magnitude),
            60..=3_599 => AgeUnit::Minutes(magnitude / 60),
            3_600..=86_399 => AgeUnit::Hours(magnitude / 3_600),
            _ => {
                let days = magnitude / 86_400;
                if days < 7 {
                    AgeUnit::Days(days)
                } else if days < 30 {
                    AgeUnit::Weeks(days / 7)
                } else if days < 365 {
                    AgeUnit::Months(days / 30)
                } else {
                    AgeUnit::Years(days / 365)
                }
            }
        })
    }
}

impl fmt::Display for Age {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(unit) = self.unit() else {
            return f.write_str("unknown");
        };
        if unit == AgeUnit::JustNow {
            return f.write_str("just now");
        }
        if self.is_future() {
            write!(f, "in {unit}")
        } else {
            write!(f, "{unit} ago")
        }
    }
}

/// A measured duration — how long something took, or has been running.
///
/// Milliseconds, because that is what a job, a scan and a download actually measure: a
/// duration in whole seconds turns a 340 ms scan into "0s". The smaller unit is padded, so a
/// value that ticks does not reflow the column beside it — `4m 09s` becomes `4m 10s` without
/// moving — though a leading count that gains a digit, `9h` to `10h`, is one character wider,
/// which no format can avoid:
///
/// - under a second: `340 ms`
/// - under a minute: `1.4 s`
/// - under an hour: `4m 05s`
/// - under a day: `1h 30m`
/// - longer: `2d 06h`
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Elapsed {
    /// Whole milliseconds.
    millis: u64,
}

impl Elapsed {
    /// A duration from milliseconds.
    #[must_use]
    pub const fn from_millis(millis: u64) -> Self {
        Self { millis }
    }

    /// A duration from seconds, saturating rather than overflowing.
    #[must_use]
    pub const fn from_seconds(seconds: u64) -> Self {
        Self {
            millis: seconds.saturating_mul(1_000),
        }
    }

    /// The whole milliseconds.
    #[must_use]
    pub const fn as_millis(self) -> u64 {
        self.millis
    }

    /// The whole seconds, truncated.
    #[must_use]
    pub const fn as_seconds(self) -> u64 {
        self.millis / 1_000
    }
}

impl fmt::Display for Elapsed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let millis = self.millis;
        if millis < 1_000 {
            return write!(f, "{millis} ms");
        }
        if millis < 60_000 {
            return write!(f, "{}.{} s", millis / 1_000, (millis % 1_000) / 100);
        }
        if millis < 3_600_000 {
            return write!(f, "{}m {:02}s", millis / 60_000, (millis % 60_000) / 1_000);
        }
        if millis < 86_400_000 {
            return write!(f, "{}h {:02}m", millis / 3_600_000, (millis % 3_600_000) / 60_000);
        }
        write!(
            f,
            "{}d {:02}h",
            millis / 86_400_000,
            (millis % 86_400_000) / 3_600_000
        )
    }
}

/// Write `1 day` or `3 days`, without allocating a `String` to do it.
fn write_count(f: &mut fmt::Formatter<'_>, count: u64, singular: &str) -> fmt::Result {
    if count == 1 {
        write!(f, "{count} {singular}")
    } else {
        write!(f, "{count} {singular}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_epoch_is_the_epoch() {
        assert_eq!(format_unix(0), "1970-01-01T00:00:00Z");
        assert_eq!(date_unix(0), "1970-01-01");
    }

    #[test]
    fn a_known_date_round_trips() {
        let days = days_from_civil(2026, 12, 3);
        assert_eq!(civil_from_days(days), (2026, 12, 3));
        assert_eq!(date_unix(days * 86_400), "2026-12-03");
    }

    #[test]
    fn a_leap_day_exists() {
        let days = days_from_civil(2024, 2, 29);
        assert_eq!(civil_from_days(days), (2024, 2, 29));
    }

    /// An age of `seconds` in the past, expressed through the public constructor.
    fn ago(seconds: i64) -> Age {
        Age::between(1_000_000_000 + seconds, 1_000_000_000)
    }

    #[test]
    fn an_age_reads_in_the_unit_a_person_would_use() {
        assert_eq!(ago(0).to_string(), "just now");
        assert_eq!(ago(1).to_string(), "1 second ago");
        assert_eq!(ago(5).to_string(), "5 seconds ago");
        assert_eq!(ago(60).to_string(), "1 minute ago");
        assert_eq!(ago(300).to_string(), "5 minutes ago");
        assert_eq!(ago(3_600).to_string(), "1 hour ago");
        assert_eq!(ago(7_200).to_string(), "2 hours ago");
        assert_eq!(ago(86_400).to_string(), "1 day ago");
        assert_eq!(ago(3 * 86_400).to_string(), "3 days ago");
        assert_eq!(ago(7 * 86_400).to_string(), "1 week ago");
        assert_eq!(ago(14 * 86_400).to_string(), "2 weeks ago");
        assert_eq!(ago(30 * 86_400).to_string(), "1 month ago");
        assert_eq!(ago(365 * 86_400).to_string(), "1 year ago");
        assert_eq!(ago(730 * 86_400).to_string(), "2 years ago");
    }

    #[test]
    fn a_year_is_not_reached_at_eleven_months() {
        // The defect in the copy this replaced: 360 days divided by 365 is zero years, so it
        // printed "0 years ago". A month boundary has to stay a month boundary.
        assert_eq!(ago(360 * 86_400).to_string(), "12 months ago");
        assert_eq!(ago(364 * 86_400).to_string(), "12 months ago");
        assert_eq!(ago(365 * 86_400).to_string(), "1 year ago");
    }

    #[test]
    fn a_future_timestamp_reads_forwards() {
        let in_two_hours = Age::between(1_000_000_000, 1_000_000_000 + 7_200);
        assert!(in_two_hours.is_future());
        assert!(!in_two_hours.is_unknown());
        assert_eq!(in_two_hours.to_string(), "in 2 hours");
        assert_eq!(
            Age::between(1_000_000_000, 1_000_000_000 + 5).to_string(),
            "in 5 seconds"
        );
    }

    #[test]
    fn a_timestamp_of_zero_is_unknown_rather_than_1970() {
        let unknown = Age::between(1_000_000_000, 0);
        assert!(unknown.is_unknown());
        assert!(!unknown.is_future());
        assert_eq!(unknown.unit(), None);
        assert_eq!(unknown.to_string(), "unknown");
        assert_eq!(Age::unknown().to_string(), "unknown");
    }

    #[test]
    fn the_unit_is_what_a_window_localises() {
        // The point of the type: a Portuguese window does not parse "3 days ago", it matches
        // the bucket and writes its own sentence.
        assert_eq!(ago(3 * 86_400).unit(), Some(AgeUnit::Days(3)));
        assert_eq!(ago(14 * 86_400).unit(), Some(AgeUnit::Weeks(2)));
        assert_eq!(ago(0).unit(), Some(AgeUnit::JustNow));
        assert_eq!(ago(300).unit(), Some(AgeUnit::Minutes(5)));
        assert_eq!(AgeUnit::Days(3).to_string(), "3 days");
        assert_eq!(AgeUnit::Days(1).to_string(), "1 day");
    }

    #[test]
    fn an_extreme_pair_does_not_overflow() {
        // `now - then` at the edges of i64 saturates; it must not wrap into a negative number
        // that reads "in 292 billion years".
        let age = Age::between(i64::MAX, 1);
        assert!(!age.is_future(), "{age}");
        assert!(matches!(age.unit(), Some(AgeUnit::Years(_))));
        let age = Age::between(i64::MIN, i64::MAX);
        assert!(age.is_future());
        assert!(matches!(age.unit(), Some(AgeUnit::Years(_))));
    }

    #[test]
    fn an_elapsed_reads_at_every_scale() {
        assert_eq!(Elapsed::from_millis(0).to_string(), "0 ms");
        assert_eq!(Elapsed::from_millis(999).to_string(), "999 ms");
        assert_eq!(Elapsed::from_millis(1_000).to_string(), "1.0 s");
        assert_eq!(Elapsed::from_millis(1_500).to_string(), "1.5 s");
        assert_eq!(Elapsed::from_millis(59_999).to_string(), "59.9 s");
        assert_eq!(Elapsed::from_millis(60_000).to_string(), "1m 00s");
        assert_eq!(Elapsed::from_millis(3_599_999).to_string(), "59m 59s");
        assert_eq!(Elapsed::from_millis(3_600_000).to_string(), "1h 00m");
        assert_eq!(Elapsed::from_millis(86_399_999).to_string(), "23h 59m");
        assert_eq!(Elapsed::from_millis(86_400_000).to_string(), "1d 00h");
        assert_eq!(
            Elapsed::from_millis(2 * 86_400_000 + 6 * 3_600_000).to_string(),
            "2d 06h"
        );
    }

    #[test]
    fn an_elapsed_keeps_its_width_while_the_smaller_unit_ticks() {
        // A table of running jobs must not reflow when 4m 09s becomes 4m 10s. A leading count
        // that gains a digit (9h to 10h) is one wider for everyone, so it is not asserted.
        let width = |millis| Elapsed::from_millis(millis).to_string().len();
        assert_eq!(width(4 * 60_000 + 9_000), width(4 * 60_000 + 10_000));
        assert_eq!(
            width(9 * 3_600_000 + 58 * 60_000),
            width(9 * 3_600_000 + 59 * 60_000)
        );
        assert_eq!(width(59_900), width(59_800));
    }

    #[test]
    fn elapsed_seconds_saturate_rather_than_overflow() {
        assert_eq!(Elapsed::from_seconds(u64::MAX).as_millis(), u64::MAX);
        assert_eq!(Elapsed::from_seconds(90).as_millis(), 90_000);
        assert_eq!(Elapsed::from_seconds(90).as_seconds(), 90);
        assert_eq!(Elapsed::from_millis(1_999).as_seconds(), 1);
    }
}
