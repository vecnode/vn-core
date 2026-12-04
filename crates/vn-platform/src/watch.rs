//! A folder watched by polling: a snapshot, then a diff.
//!
//! `notify` is the event-driven answer and a platform matrix (inotify, kqueue, FSEvents,
//! `ReadDirectoryChangesW`); the suite's consumers read a folder on demand, and a watcher
//! that needs one extra dependency per platform for a folder scanned once a minute is not a
//! good trade. This watcher is the honest alternative: the caller scans on its own interval,
//! the first scan primes the snapshot, and later scans report what was added, changed or
//! removed. **Latency is the interval**, and a scan that was truncated or cancelled cannot
//! prove a removal, so it does not claim one.
//!
//! The walk is [`crate::walk`], so the depth, entry, symlink and exclusion policies are the
//! same ones the rest of the suite uses, and `cancel` stops a scan between entries.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use crate::walk::{EntryKind, Visit, WalkOptions, WalkReport, walk};

/// What identifies a file's content for a diff: enough to notice an edit, cheap to take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    /// The file's size.
    pub length: u64,
    /// Its modification time, when the platform reports one.
    pub modified: Option<SystemTime>,
}

/// One difference between two scans.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// A file that was not in the previous scan.
    Added(PathBuf),
    /// A file that was in the previous scan and is not in this one.
    Removed(PathBuf),
    /// A file whose size or modification time changed.
    Modified(PathBuf),
}

/// What one scan found.
#[derive(Debug, Clone, Default)]
pub struct Scan {
    /// The differences, in path order: additions and edits first, then removals.
    pub changes: Vec<Change>,
    /// What the walk did, including whether it was complete.
    pub report: WalkReport,
}

/// A folder and the last snapshot of it.
#[derive(Debug, Clone)]
pub struct Watcher {
    root: PathBuf,
    options: WalkOptions,
    known: BTreeMap<PathBuf, Stamp>,
}

impl Watcher {
    /// A watcher for `root`; nothing is read until the first scan.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>, options: WalkOptions) -> Self {
        Self {
            root: root.into(),
            options,
            known: BTreeMap::new(),
        }
    }

    /// Take the first snapshot and report nothing: everything would be "added".
    pub fn prime(&mut self, cancel: &AtomicBool) -> WalkReport {
        let snapshot = self.snapshot(cancel);
        self.known = snapshot.stamps;
        snapshot.report
    }

    /// Scan again and report what changed since the last scan.
    pub fn scan(&mut self, cancel: &AtomicBool) -> Scan {
        let snapshot = self.snapshot(cancel);
        let mut changes = Vec::new();

        for (path, stamp) in &snapshot.stamps {
            match self.known.get(path) {
                None => changes.push(Change::Added(path.clone())),
                Some(previous) if previous != stamp => changes.push(Change::Modified(path.clone())),
                Some(_) => {}
            }
        }
        // A scan that stopped early saw a subset of the folder; calling the unseen files
        // "removed" would be a lie, so removals are only claimed from a complete scan.
        if snapshot.report.is_complete() {
            for path in self.known.keys() {
                if !snapshot.stamps.contains_key(path) {
                    changes.push(Change::Removed(path.clone()));
                }
            }
        }

        self.known = snapshot.stamps;
        Scan {
            changes,
            report: snapshot.report,
        }
    }

    /// The stamp of one file, or `None` when it is not in the snapshot.
    #[must_use]
    pub fn stamp(&self, relative: &Path) -> Option<Stamp> {
        self.known.get(relative).copied()
    }

    /// How many files the last snapshot holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.known.len()
    }

    /// Whether the snapshot is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.known.is_empty()
    }

    fn snapshot(&self, cancel: &AtomicBool) -> Snapshot {
        let mut stamps = BTreeMap::new();
        let report = walk(&self.root, &self.options, cancel, &mut |entry| {
            if entry.kind == EntryKind::File {
                let modified = std::fs::metadata(&entry.path)
                    .ok()
                    .and_then(|metadata| metadata.modified().ok());
                stamps.insert(
                    entry.relative,
                    Stamp {
                        length: entry.size,
                        modified,
                    },
                );
            }
            Visit::Continue
        });
        Snapshot { stamps, report }
    }
}

struct Snapshot {
    stamps: BTreeMap<PathBuf, Stamp>,
    report: WalkReport,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watcher(root: &Path) -> Watcher {
        Watcher::new(root, WalkOptions::new())
    }

    fn touch(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).expect("folders");
        std::fs::write(path, bytes).expect("write");
    }

    #[test]
    fn the_first_scan_primes_and_later_scans_report_the_difference() {
        let directory = tempfile::tempdir().expect("a temporary folder");
        let root = directory.path();
        touch(&root.join("a.txt"), b"one");
        let mut watcher = watcher(root);
        let cancel = AtomicBool::new(false);

        let report = watcher.prime(&cancel);
        assert!(report.is_complete());
        assert_eq!(watcher.len(), 1);

        // Modify one file (a different length, so the stamp differs even where mtime has a
        // coarse resolution) and add another.
        touch(&root.join("a.txt"), b"one, edited");
        touch(&root.join("b.txt"), b"two");
        let scan = watcher.scan(&cancel);
        assert!(scan.report.is_complete());
        assert_eq!(
            scan.changes,
            vec![
                Change::Modified(PathBuf::from("a.txt")),
                Change::Added(PathBuf::from("b.txt")),
            ]
        );

        // Remove one.
        std::fs::remove_file(root.join("a.txt")).expect("remove");
        let scan = watcher.scan(&cancel);
        assert_eq!(scan.changes, vec![Change::Removed(PathBuf::from("a.txt"))]);

        // Nothing changed.
        let scan = watcher.scan(&cancel);
        assert!(scan.changes.is_empty());
    }

    #[test]
    fn a_cancelled_prime_leaves_an_empty_snapshot() {
        let directory = tempfile::tempdir().expect("a temporary folder");
        let root = directory.path();
        touch(&root.join("a.txt"), b"one");
        let mut watcher = watcher(root);
        let cancel = AtomicBool::new(true);

        let report = watcher.prime(&cancel);
        assert!(report.cancelled);
        assert!(watcher.is_empty());
    }

    #[test]
    fn a_truncated_scan_does_not_claim_a_removal() {
        let directory = tempfile::tempdir().expect("a temporary folder");
        let root = directory.path();
        touch(&root.join("a.txt"), b"a");
        touch(&root.join("b.txt"), b"b");
        let mut watcher = Watcher::new(
            root,
            WalkOptions {
                max_entries: 1,
                ..WalkOptions::new()
            },
        );
        let cancel = AtomicBool::new(false);
        watcher.prime(&cancel);

        let scan = watcher.scan(&cancel);
        assert!(scan.report.truncated);
        assert!(
            !scan
                .changes
                .iter()
                .any(|change| matches!(change, Change::Removed(_))),
            "{:?}",
            scan.changes
        );
    }

    #[test]
    fn the_walk_options_are_respected() {
        let directory = tempfile::tempdir().expect("a temporary folder");
        let root = directory.path();
        touch(&root.join("a.txt"), b"a");
        touch(&root.join(".hidden"), b"h");
        let mut watcher = Watcher::new(
            root,
            WalkOptions {
                include_hidden: false,
                ..WalkOptions::new()
            },
        );
        let cancel = AtomicBool::new(false);
        watcher.prime(&cancel);
        assert_eq!(watcher.len(), 1);
        assert!(watcher.stamp(Path::new("a.txt")).is_some());
        assert!(watcher.stamp(Path::new(".hidden")).is_none());
    }
}
