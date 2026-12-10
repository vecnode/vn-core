//! One snapshot of the machine: `vn_sys`'s, in the shape this application's page draws.
//!
//! `vn_sys` is the suite's single reading of the host — the operating system, the
//! architecture, the name, the processors and the memory, taken once, plus the disk and
//! kernel questions a page asks on demand. What is left here is the page's own shape
//! ([`SysFacts`]), so the foundation holds the facts and this module holds the page.

use crate::domain::state::SysFacts;

/// Read the host's facts.
#[must_use]
pub fn facts() -> SysFacts {
    let facts = vn_sys::snapshot();
    let disks = vn_sys::disks();
    let os = match &facts.os_version {
        Some(version) if !version.is_empty() => format!("{} {version}", facts.os),
        _ => facts.os.clone(),
    };
    SysFacts {
        host: facts.hostname.unwrap_or_else(|| "unknown".to_owned()),
        os: os.trim().to_owned(),
        kernel: vn_sys::kernel_version().unwrap_or_else(|| "unknown".to_owned()),
        cpu_cores: facts.cpus,
        ram_total: facts.memory_total,
        ram_used: facts.memory_used,
        disk_total: disks.total,
        disk_available: disks.available,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_snapshot_names_the_machine_it_runs_on() {
        let facts = facts();
        assert!(!facts.host.is_empty());
        assert!(!facts.os.is_empty());
        assert!(facts.cpu_cores >= 1);
        assert!(facts.ram_total > 0);
        assert!(facts.disk_total >= facts.disk_available);
    }
}
