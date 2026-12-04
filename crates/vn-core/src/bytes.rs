//! Human sizes and percentages.
//!
//! The suite prints a number a person reads, never a raw byte count: a log file is
//! "12.4 MiB", a share of a disk is "63 %". One implementation keeps the window, the CLI
//! and the report saying the same thing about the same number.

/// A byte count in the unit a person reads.
///
/// Binary units (1024), because the number beside it comes from a file size or a disk
/// usage figure, and those are binary on every platform this suite ships on.
#[must_use]
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// A share, rounded to a whole percent.
///
/// A zero total is `0`, not a division by zero: an empty folder is complete, and a
/// progress bar with nothing to do should read as finished rather than as broken.
#[must_use]
pub fn percent(part: u64, total: u64) -> u8 {
    if total == 0 {
        return 0;
    }
    let share = (part as f64 / total as f64) * 100.0;
    share.clamp(0.0, 100.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_are_read_in_binary_units() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1023), "1023 B");
        assert_eq!(format_bytes(1024), "1.0 KiB");
        assert_eq!(format_bytes(1024 * 1024), "1.0 MiB");
        assert_eq!(format_bytes(3 * 1024 * 1024 * 1024), "3.0 GiB");
    }

    #[test]
    fn a_large_value_drops_the_decimal() {
        assert_eq!(format_bytes(512 * 1024 * 1024), "512 MiB");
    }

    #[test]
    fn percentages_are_whole_and_bounded() {
        assert_eq!(percent(1, 3), 33);
        assert_eq!(percent(2, 3), 67);
        assert_eq!(percent(9, 3), 100);
        assert_eq!(percent(0, 0), 0);
    }
}
