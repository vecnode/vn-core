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

pub mod devices;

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

/// The disk space the machine's filesystems report.
///
/// Read on demand rather than in [`snapshot`]: a disk can be plugged in or unmounted
/// while the window is open, and "how much room is left" is a page's question.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DiskSpace {
    /// Total bytes across the machine's disks.
    pub total: u64,
    /// Bytes available to the user across them.
    pub available: u64,
}

/// Read the disk totals.
#[must_use]
pub fn disks() -> DiskSpace {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let mut space = DiskSpace::default();
    for disk in &disks {
        space.total = space.total.saturating_add(disk.total_space());
        space.available = space.available.saturating_add(disk.available_space());
    }
    space
}

/// One network interface.
///
/// The addresses are the raw set the platform holds; which of them a person would
/// recognise is the page's policy, not a fact about the machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interface {
    /// The interface's name.
    pub name: String,
    /// Every address it holds, loopback included.
    pub addresses: Vec<std::net::IpAddr>,
    /// Whether the platform reports it as up.
    pub up: bool,
    /// Its maximum transmission unit.
    pub mtu: u64,
    /// Its hardware address, as the platform writes it.
    pub mac: String,
    /// Bytes received since it was brought up.
    pub received: u64,
    /// Bytes transmitted since it was brought up.
    pub transmitted: u64,
    /// Packets received.
    pub packets_received: u64,
    /// Packets transmitted.
    pub packets_transmitted: u64,
    /// Receive and transmit errors together.
    pub errors: u64,
}

/// Read every network interface, sorted by name.
#[must_use]
pub fn networks() -> Vec<Interface> {
    let networks = sysinfo::Networks::new_with_refreshed_list();
    let mut interfaces: Vec<Interface> = networks
        .iter()
        .map(|(name, data)| Interface {
            name: name.clone(),
            addresses: data.ip_networks().iter().map(|network| network.addr).collect(),
            up: matches!(data.operational_state(), sysinfo::InterfaceOperationalState::Up),
            mtu: data.mtu(),
            mac: data.mac_address().to_string(),
            received: data.total_received(),
            transmitted: data.total_transmitted(),
            packets_received: data.total_packets_received(),
            packets_transmitted: data.total_packets_transmitted(),
            errors: data
                .total_errors_on_received()
                .saturating_add(data.total_errors_on_transmitted()),
        })
        .collect();
    interfaces.sort_by(|left, right| left.name.cmp(&right.name));
    interfaces
}

/// The kernel version the platform reports, when it reports one.
#[must_use]
pub fn kernel_version() -> Option<String> {
    sysinfo::System::kernel_version()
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

    #[test]
    fn the_disks_have_at_least_as_much_room_as_they_report() {
        let space = disks();
        assert!(space.total >= space.available);
    }

    #[test]
    fn every_interface_has_a_name_and_the_list_is_sorted() {
        let interfaces = networks();
        for interface in &interfaces {
            assert!(!interface.name.is_empty());
        }
        let names: Vec<&str> = interfaces
            .iter()
            .map(|interface| interface.name.as_str())
            .collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(names, sorted, "the interfaces are sorted by name");
    }

    #[test]
    fn a_kernel_version_is_a_string_when_it_is_known() {
        if let Some(version) = kernel_version() {
            assert!(!version.is_empty());
        }
    }
}
