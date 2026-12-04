//! The machine, read once.
//!
//! The applications in the suite each asked the operating system the same six questions —
//! which system, how many cores, how much memory, how much is in use, how long it has been
//! up, what it is called — and each answered them with a different call at a different
//! moment, so two pages of the same window could disagree. [`snapshot`] reads them once and
//! returns one value; a caller that needs a fresh answer asks again deliberately.
//!
//! This crate is separate from `vn-platform` on purpose: `sysinfo` is not small, and an
//! application that only needs a folder and a lock should not compile it. It is also the
//! only place in the foundation that reads facts about the host rather than the user's
//! files, which keeps that review in one place.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use std::sync::OnceLock;

/// One reading of the machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    /// The operating system's name, as the platform reports it.
    pub os: String,
    /// Its version, when it reports one.
    pub os_version: Option<String>,
    /// The processor architecture, for example `x86_64` or `aarch64`.
    pub arch: String,
    /// The machine's name on the network, when it has one.
    pub hostname: Option<String>,
    /// How many logical processors the system sees.
    pub cpus: usize,
    /// Total physical memory, in bytes.
    pub memory_total: u64,
    /// Memory in use when the snapshot was taken, in bytes.
    pub memory_used: u64,
    /// Seconds since the machine booted.
    pub uptime_seconds: u64,
}

impl Facts {
    /// The memory in use as a share of the total, rounded.
    #[must_use]
    pub fn memory_percent(&self) -> u8 {
        vn_core::bytes::percent(self.memory_used, self.memory_total)
    }

    /// The total memory, formatted for a person.
    #[must_use]
    pub fn memory_total_human(&self) -> String {
        vn_core::bytes::format_bytes(self.memory_total)
    }

    /// The memory in use, formatted for a person.
    #[must_use]
    pub fn memory_used_human(&self) -> String {
        vn_core::bytes::format_bytes(self.memory_used)
    }

    /// The uptime as `Xd Yh Zm`, for a status line.
    #[must_use]
    pub fn uptime_human(&self) -> String {
        let seconds = self.uptime_seconds;
        let days = seconds / 86_400;
        let hours = (seconds % 86_400) / 3_600;
        let minutes = (seconds % 3_600) / 60;
        if days > 0 {
            format!("{days}d {hours}h {minutes}m")
        } else if hours > 0 {
            format!("{hours}h {minutes}m")
        } else {
            format!("{minutes}m")
        }
    }
}

/// Read the machine once.
///
/// This is the call that costs: it enumerates processors and memory. A window should call
/// it on a worker, or once at startup, and pass the value down.
#[must_use]
pub fn snapshot() -> Facts {
    let mut system = sysinfo::System::new_all();
    system.refresh_all();
    Facts {
        os: sysinfo::System::name().unwrap_or_else(|| std::env::consts::OS.to_owned()),
        os_version: sysinfo::System::os_version(),
        arch: sysinfo::System::cpu_arch(),
        hostname: sysinfo::System::host_name(),
        cpus: system.cpus().len(),
        memory_total: system.total_memory(),
        memory_used: system.used_memory(),
        uptime_seconds: sysinfo::System::uptime(),
    }
}

/// A snapshot taken once, for the places that only need "which machine is this".
///
/// The value is cached for the life of the process; a caller that needs current memory
/// numbers must call [`snapshot`] instead.
#[must_use]
pub fn cached() -> &'static Facts {
    static FACTS: OnceLock<Facts> = OnceLock::new();
    FACTS.get_or_init(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snapshot_names_the_machine_it_runs_on() {
        let facts = snapshot();
        assert!(!facts.os.is_empty());
        assert!(!facts.arch.is_empty());
        assert!(facts.cpus >= 1);
        assert!(facts.memory_total > 0);
    }

    #[test]
    fn the_memory_share_is_bounded() {
        let facts = snapshot();
        assert!(facts.memory_percent() <= 100);
    }

    #[test]
    fn uptime_reads_as_days_hours_minutes() {
        let facts = Facts {
            os: String::new(),
            os_version: None,
            arch: String::new(),
            hostname: None,
            cpus: 1,
            memory_total: 0,
            memory_used: 0,
            uptime_seconds: 2 * 86_400 + 3 * 3_600 + 4 * 60,
        };
        assert_eq!(facts.uptime_human(), "2d 3h 4m");
    }

    #[test]
    fn the_cached_snapshot_is_the_same_value() {
        assert_eq!(cached(), cached());
    }
}
