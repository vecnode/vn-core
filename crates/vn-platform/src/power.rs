//! Battery state, read from the operating system without `unsafe`.
//!
//! The probes are the safe ones each system offers:
//!
//! - **Linux** reads `/sys/class/power_supply/*`: `type`, `capacity` and `status`;
//! - **macOS** asks `pmset -g batt`;
//! - **Windows** asks the CIM provider through PowerShell with a literal, non-interpolated
//!   command, because Windows 11 removed `wmic`. A machine where that is unavailable
//!   reports no battery rather than guessing.
//!
//! A probe can start a process, so the answer is cached for a short period: a status line
//! refreshes it on its own timer, and a window never pays for it per frame. A desktop with
//! no battery answers `None`, which is not an error.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The battery's state, as far as the operating system distinguishes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatteryState {
    /// Plugged in and gaining charge.
    Charging,
    /// Running on the battery.
    Discharging,
    /// Plugged in and full.
    Full,
    /// Present, with a state the probe could not classify.
    Unknown,
}

/// One reading of the battery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    /// The charge percentage, when the system reports one.
    pub percent: Option<u8>,
    /// What the battery is doing.
    pub state: BatteryState,
}

/// How long one probe's answer is reused.
const CACHE_FOR: Duration = Duration::from_secs(30);

static CACHE: Mutex<Option<(Instant, Option<Battery>)>> = Mutex::new(None);

/// The battery, from the cache when it is fresh.
#[must_use]
pub fn battery() -> Option<Battery> {
    if let Ok(cache) = CACHE.lock()
        && let Some((at, value)) = &*cache
        && at.elapsed() < CACHE_FOR
    {
        return *value;
    }
    refresh()
}

/// Probe now and replace the cached answer.
pub fn refresh() -> Option<Battery> {
    let value = probe();
    if let Ok(mut cache) = CACHE.lock() {
        *cache = Some((Instant::now(), value));
    }
    value
}

fn probe() -> Option<Battery> {
    #[cfg(target_os = "linux")]
    {
        linux_battery()
    }
    #[cfg(target_os = "macos")]
    {
        macos_battery()
    }
    #[cfg(target_os = "windows")]
    {
        windows_battery()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

/// The first battery under `/sys/class/power_supply`.
#[cfg(target_os = "linux")]
fn linux_battery() -> Option<Battery> {
    let mut entries: Vec<std::path::PathBuf> = std::fs::read_dir("/sys/class/power_supply")
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    entries.sort();
    for entry in entries {
        let Ok(kind) = std::fs::read_to_string(entry.join("type")) else {
            continue;
        };
        if kind.trim() != "Battery" {
            continue;
        }
        let capacity = std::fs::read_to_string(entry.join("capacity")).ok();
        let status = std::fs::read_to_string(entry.join("status")).ok();
        if let Some(battery) = from_sysfs(capacity.as_deref().unwrap_or(""), status.as_deref().unwrap_or(""))
        {
            return Some(battery);
        }
    }
    None
}

/// The first battery in `pmset -g batt`.
#[cfg(target_os = "macos")]
fn macos_battery() -> Option<Battery> {
    use crate::runner::capture_with;

    let captured = capture_with(
        "pmset",
        &["-g".to_owned(), "batt".to_owned()],
        Duration::from_secs(5),
        64 * 1024,
    )
    .ok()?;
    parse_pmset(&String::from_utf8_lossy(&captured.stdout))
}

/// The first battery the CIM provider reports.
#[cfg(target_os = "windows")]
fn windows_battery() -> Option<Battery> {
    use crate::runner::capture_with;

    // A literal command: nothing is interpolated into it, and the result is parsed as data.
    const SCRIPT: &str = "Get-CimInstance Win32_Battery | Select-Object EstimatedChargeRemaining,BatteryStatus | ConvertTo-Csv -NoTypeInformation";
    let captured = capture_with(
        "powershell",
        &[
            "-NoProfile".to_owned(),
            "-NonInteractive".to_owned(),
            "-Command".to_owned(),
            SCRIPT.to_owned(),
        ],
        Duration::from_secs(10),
        64 * 1024,
    )
    .ok()?;
    parse_cim_csv(&String::from_utf8_lossy(&captured.stdout))
}

/// `/sys/class/power_supply/BAT0/capacity` and `/status`.
#[cfg(any(test, target_os = "linux"))]
fn from_sysfs(capacity: &str, status: &str) -> Option<Battery> {
    let percent = capacity
        .trim()
        .parse::<u8>()
        .ok()
        .filter(|percent| *percent <= 100);
    let state = state_from_text(status);
    if percent.is_none() && state == BatteryState::Unknown {
        return None;
    }
    Some(Battery { percent, state })
}

/// `pmset`'s line: `-InternalBattery-0 … 85%; discharging; 4:12 remaining`.
#[cfg(any(test, target_os = "macos"))]
fn parse_pmset(text: &str) -> Option<Battery> {
    let percent = percentage(text);
    let state = state_from_text(text);
    if percent.is_none() && state == BatteryState::Unknown {
        return None;
    }
    Some(Battery { percent, state })
}

/// `ConvertTo-Csv`'s line: `"85","2"` under a header.
#[cfg(any(test, target_os = "windows"))]
fn parse_cim_csv(text: &str) -> Option<Battery> {
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let _header = lines.next()?;
    let line = lines.next()?;
    let fields: Vec<&str> = line
        .split(',')
        .map(|field| field.trim().trim_matches('"'))
        .collect();
    let percent = fields
        .first()
        .and_then(|field| field.parse::<u8>().ok())
        .filter(|percent| *percent <= 100);
    let status: Option<u16> = fields.get(1).and_then(|field| field.parse().ok());
    let state = match status {
        Some(6..=9) => BatteryState::Charging,
        Some(3) => BatteryState::Full,
        Some(1 | 4 | 5) => BatteryState::Discharging,
        _ => BatteryState::Unknown,
    };
    if percent.is_none() && state == BatteryState::Unknown {
        return None;
    }
    Some(Battery { percent, state })
}

#[cfg(any(test, target_os = "macos"))]
fn percentage(text: &str) -> Option<u8> {
    let end = text.find('%')?;
    let start = text[..end]
        .rfind(|character: char| !character.is_ascii_digit())
        .map_or(0, |index| index + 1);
    text[start..end].parse().ok().filter(|percent| *percent <= 100)
}

#[cfg(any(test, target_os = "linux", target_os = "macos"))]
fn state_from_text(text: &str) -> BatteryState {
    let lower = text.to_ascii_lowercase();
    if lower.contains("discharging") {
        BatteryState::Discharging
    } else if lower.contains("not charging")
        || lower.contains("charged")
        || lower.contains("full")
        || lower.contains("finish")
    {
        BatteryState::Full
    } else if lower.contains("charging") {
        BatteryState::Charging
    } else {
        BatteryState::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_linux_battery_is_its_capacity_and_status() {
        assert_eq!(
            from_sysfs("85\n", "Discharging\n"),
            Some(Battery {
                percent: Some(85),
                state: BatteryState::Discharging
            })
        );
        assert_eq!(
            from_sysfs("100", "Full"),
            Some(Battery {
                percent: Some(100),
                state: BatteryState::Full
            })
        );
        assert_eq!(from_sysfs("", ""), None);
    }

    #[test]
    fn a_macos_line_is_read() {
        let text = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1) 85%; discharging; 4:12 remaining present: true\n";
        assert_eq!(
            parse_pmset(text),
            Some(Battery {
                percent: Some(85),
                state: BatteryState::Discharging
            })
        );
        let charging = "Now drawing from 'AC Power'\n -InternalBattery-0 42%; charging; 1:20 remaining\n";
        assert_eq!(
            parse_pmset(charging),
            Some(Battery {
                percent: Some(42),
                state: BatteryState::Charging
            })
        );
        assert_eq!(parse_pmset("no battery here"), None);
    }

    #[test]
    fn a_windows_csv_line_is_read() {
        let text = "\"EstimatedChargeRemaining\",\"BatteryStatus\"\r\n\"85\",\"2\"\r\n";
        assert_eq!(
            parse_cim_csv(text),
            Some(Battery {
                percent: Some(85),
                state: BatteryState::Unknown
            })
        );
        let charging = "\"EstimatedChargeRemaining\",\"BatteryStatus\"\r\n\"42\",\"6\"\r\n";
        assert_eq!(
            parse_cim_csv(charging),
            Some(Battery {
                percent: Some(42),
                state: BatteryState::Charging
            })
        );
        assert_eq!(parse_cim_csv(""), None);
    }

    #[test]
    fn a_desktop_answer_is_none_not_an_error() {
        // The reading is allowed to be None; it must not panic on a machine without one.
        let _ = battery();
        let _ = refresh();
    }
}
