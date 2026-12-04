//! Whether this process is elevated, without `unsafe`.
//!
//! The answer is one bit, and the safe ways to get it are different on every system:
//!
//! - **Linux** reads `/proc/self/status`: the `Uid:` line is *real, effective, saved, fs*,
//!   and the effective one is the question;
//! - **other Unix** asks `id -u`, which is one small argument vector, not a shell;
//! - **Windows** asks `whoami /groups` and looks for the integrity-level SID: `S-1-16-12288`
//!   is High (elevated) and `S-1-16-16384` is System. The SID is the same in every display
//!   language, which the group's name is not.
//!
//! The result is cached because it cannot change within a process's life. A probe that
//! fails is `false`: "not elevated" is the safe answer, and an application that needs
//! elevation decides that for itself — this module does not try to raise a prompt.

use std::sync::OnceLock;

/// Whether this process is elevated, cached for the life of the process.
#[must_use]
pub fn is_elevated() -> bool {
    static CACHED: OnceLock<bool> = OnceLock::new();
    *CACHED.get_or_init(probe)
}

/// Ask the operating system now, without the cache.
#[must_use]
pub fn probe() -> bool {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|status| parse_proc_status(&status))
            .is_some_and(|effective| effective == 0)
    }
    #[cfg(target_os = "windows")]
    {
        use std::time::Duration;

        use crate::runner::capture_with;

        capture_with(
            "whoami",
            &["/groups".to_owned()],
            Duration::from_secs(5),
            256 * 1024,
        )
        .ok()
        .map(|captured| parse_whoami_groups(&String::from_utf8_lossy(&captured.stdout)))
        .unwrap_or(false)
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        use std::time::Duration;

        use crate::runner::capture_with;

        capture_with("id", &["-u".to_owned()], Duration::from_secs(5), 1024)
            .ok()
            .map(|captured| String::from_utf8_lossy(&captured.stdout).trim() == "0")
            .unwrap_or(false)
    }
    #[cfg(not(any(unix, windows)))]
    {
        false
    }
}

/// The effective uid from `/proc/self/status`.
#[cfg(any(test, target_os = "linux"))]
fn parse_proc_status(text: &str) -> Option<u32> {
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            // real, effective, saved, fs
            return rest.split_whitespace().nth(1)?.parse().ok();
        }
    }
    None
}

/// Whether `whoami /groups` lists a High or System integrity level.
#[cfg(any(test, target_os = "windows"))]
fn parse_whoami_groups(text: &str) -> bool {
    text.contains("S-1-16-12288") || text.contains("S-1-16-16384")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_effective_uid_is_read_from_proc_status() {
        let status = "Name:\tbash\nUid:\t1000\t1000\t1000\t1000\nGid:\t1000\t1000\t1000\t1000\n";
        assert_eq!(parse_proc_status(status), Some(1000));
        let root = "Name:\tbash\nUid:\t0\t0\t0\t0\n";
        assert_eq!(parse_proc_status(root), Some(0));
        assert_eq!(parse_proc_status("Name:\tbash\n"), None);
    }

    #[test]
    fn the_integrity_level_sid_is_what_counts() {
        let medium = "Mandatory Label\\Medium Mandatory Level S-1-16-8192";
        let high = "Mandatory Label\\High Mandatory Level S-1-16-12288";
        let system = "Mandatory Label\\System Mandatory Level S-1-16-16384";
        assert!(!parse_whoami_groups(medium));
        assert!(parse_whoami_groups(high));
        assert!(parse_whoami_groups(system));
    }

    #[test]
    fn the_probe_answers_without_a_panic() {
        let _ = is_elevated();
        let _ = probe();
    }
}
