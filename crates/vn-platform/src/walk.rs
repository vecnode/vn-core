//! A folder walk with the caps and the refusals a shared walker needs.
//!
//! Three applications walked a folder three ways, each with its own depth limit, its own
//! symlink rule and its own idea of what a permission error means. The rules below are the
//! union of what they were reaching for, written once:
//!
//! - **Bounded.** A depth cap, an entry cap and a cancellation flag are part of the call,
//!   so a walk of a folder holding a million files cannot freeze a window or exhaust
//!   memory while it collects a list.
//! - **A symlink is data, not a door.** It is recorded as a skip and not followed unless
//!   [`WalkOptions::follow_symlinks`] says otherwise, and then only to a target inside the
//!   root, with a visited set that turns a loop into a skip.
//! - **Only files and folders are yielded.** A fifo, socket or device is recorded and left
//!   alone: reading one can block for ever or mean something entirely different.
//! - **A problem is a skip, not a failure.** A folder the process may not read is one skip
//!   with the operating system's own sentence, and the walk continues. The report is what
//!   the caller shows, not an error that aborts everything.
//! - **Deterministic order.** Entries are visited depth-first in name order, so two runs
//!   over one tree produce the same report, and a test can assert it.
//!
//! The walk is synchronous and takes no locks. A UI calls it from a job thread with the
//! job's cancel flag, which is the shape the rest of the suite already uses.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// How far and how wide a walk may go, and what it leaves alone.
///
/// The defaults are the ones the downstream applications already use: eight levels deep,
/// a hundred thousand entries, no symlinks, hidden entries included, and the three folders
/// that are never content (`.git`, `node_modules`, `target`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalkOptions {
    /// How many folder levels below the root to visit. Entries at this depth are yielded;
    /// the contents of a folder at this depth are not, and the folder is recorded as
    /// [`SkipReason::TooDeep`].
    pub max_depth: u8,
    /// How many directory entries may be looked at, skipped ones included. Reaching the
    /// cap sets [`WalkReport::truncated`].
    pub max_entries: usize,
    /// Follow a symlink when its target stays inside the root. Off by default: a walk of
    /// a corpus should not wander through a link to the rest of the disk.
    pub follow_symlinks: bool,
    /// Visit entries whose name begins with a dot (and, on Windows, the hidden attribute).
    pub include_hidden: bool,
    /// Folder names not to descend into, compared without case. A file with one of these
    /// names is still yielded.
    pub exclude: Vec<String>,
}

impl Default for WalkOptions {
    fn default() -> Self {
        Self {
            max_depth: 8,
            max_entries: 100_000,
            follow_symlinks: false,
            include_hidden: true,
            exclude: vec![".git".to_owned(), "node_modules".to_owned(), "target".to_owned()],
        }
    }
}

impl WalkOptions {
    /// The defaults, spelled out at the call site.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Replace the excluded folder names.
    #[must_use]
    pub fn excluding(mut self, names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.exclude = names.into_iter().map(Into::into).collect();
        self
    }
}

/// What an entry is.
///
/// Deliberately two variants: a walk yields content, and a device is not content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntryKind {
    /// A regular file.
    File,
    /// A folder, which the walk visits after yielding it.
    Directory,
}

/// One file or folder the walk reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The absolute or root-relative path, as the root was given.
    pub path: PathBuf,
    /// The path relative to the root: what a report shows and a store records.
    pub relative: PathBuf,
    /// Whether this is a file or a folder.
    pub kind: EntryKind,
    /// How many levels below the root it sits; the root itself is `0`.
    pub depth: u8,
    /// The size in bytes, and `0` for a folder.
    pub size: u64,
}

/// What the visitor wants next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visit {
    /// Keep walking.
    Continue,
    /// Stop now, without a skip: the visitor has what it needed.
    Stop,
}

/// Why an entry was not visited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkipReason {
    /// The name begins with a dot, and hidden entries were not asked for.
    Hidden,
    /// The name is in [`WalkOptions::exclude`].
    Excluded,
    /// It is a symlink, and following it was not allowed.
    Symlink,
    /// It is a symlink whose target is outside the root.
    OutsideRoot,
    /// It is a symlink to a folder the walk already visited.
    AlreadyVisited,
    /// It is not a regular file or a folder: a fifo, a socket, a device.
    NotRegular,
    /// The root itself is not a folder.
    NotDirectory,
    /// The folder is at the depth cap, and its contents were not read.
    TooDeep,
    /// The operating system refused to read it, with its own sentence.
    Unreadable(String),
}

impl SkipReason {
    /// A short label for a report line or a summary.
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Hidden => "hidden",
            Self::Excluded => "excluded",
            Self::Symlink => "symlink",
            Self::OutsideRoot => "outside the root",
            Self::AlreadyVisited => "already visited",
            Self::NotRegular => "not a regular file",
            Self::NotDirectory => "not a folder",
            Self::TooDeep => "too deep",
            Self::Unreadable(_) => "unreadable",
        }
    }
}

/// One entry the walk did not visit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skip {
    /// The path that was skipped.
    pub path: PathBuf,
    /// Why it was skipped.
    pub reason: SkipReason,
}

/// What a walk did, in the form a caller reports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WalkReport {
    /// How many entries were yielded, files and folders together.
    pub entries: usize,
    /// How many of them were files.
    pub files: usize,
    /// How many of them were folders.
    pub directories: usize,
    /// The total size of the yielded files.
    pub bytes: u64,
    /// Everything left alone, with the reason.
    pub skipped: Vec<Skip>,
    /// The entry cap was reached, so the walk stopped early.
    pub truncated: bool,
    /// The cancel flag was set, so the walk stopped early.
    pub cancelled: bool,
    /// The visitor returned [`Visit::Stop`].
    pub stopped: bool,
}

impl WalkReport {
    /// Whether the walk saw everything it was allowed to see.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        !self.truncated && !self.cancelled && !self.stopped
    }

    /// How many entries were skipped.
    #[must_use]
    pub fn skipped_count(&self) -> usize {
        self.skipped.len()
    }
}

/// Walk `root`, handing every file and folder to `visit`.
///
/// The root itself is not yielded: the caller named it. A root that does not exist, or is
/// not a folder, produces a report with no entries and one skip, so the same call works
/// for a folder the person may have deleted a moment ago.
///
/// `cancel` is checked once per entry; `visit` may stop the walk by returning
/// [`Visit::Stop`]. Both leave the report's `cancelled` or `stopped` field set.
#[must_use]
pub fn walk(
    root: &Path,
    options: &WalkOptions,
    cancel: &AtomicBool,
    visit: &mut dyn FnMut(Entry) -> Visit,
) -> WalkReport {
    let mut report = WalkReport::default();

    match std::fs::metadata(root) {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => {
            report.skipped.push(Skip {
                path: root.to_path_buf(),
                reason: SkipReason::NotDirectory,
            });
            return report;
        }
        Err(error) => {
            report.skipped.push(Skip {
                path: root.to_path_buf(),
                reason: SkipReason::Unreadable(error.to_string()),
            });
            return report;
        }
    }

    // The canonical root is needed only when following links, and it is the boundary a
    // followed link may not leave. When it cannot be resolved, no link is followed.
    let canonical_root = options
        .follow_symlinks
        .then(|| std::fs::canonicalize(root).ok())
        .flatten();
    let mut visited: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    if let Some(canonical) = &canonical_root {
        visited.insert(canonical.clone());
    }

    let mut seen = 0_usize;
    let mut stack: Vec<(PathBuf, PathBuf, u8)> = vec![(root.to_path_buf(), PathBuf::new(), 0)];

    'walk: while let Some((folder, relative_folder, depth)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            report.cancelled = true;
            break;
        }

        if depth >= options.max_depth {
            // Reading the folder is how the walk learns whether anything was actually
            // omitted; an empty folder at the cap is not a skip.
            match read_folder(&folder, 1) {
                Ok((entries, _)) if entries.is_empty() => continue,
                Ok(_) => {
                    report.skipped.push(Skip {
                        path: folder,
                        reason: SkipReason::TooDeep,
                    });
                    continue;
                }
                Err(error) => {
                    report.skipped.push(Skip {
                        path: folder,
                        reason: SkipReason::Unreadable(error.to_string()),
                    });
                    continue;
                }
            }
        }

        let budget = options.max_entries.saturating_sub(seen);
        if budget == 0 {
            report.truncated = true;
            break;
        }

        let (children, overflow) = match read_folder(&folder, budget) {
            Ok(result) => result,
            Err(error) => {
                report.skipped.push(Skip {
                    path: folder,
                    reason: SkipReason::Unreadable(error.to_string()),
                });
                continue;
            }
        };
        if overflow {
            report.truncated = true;
        }

        let mut folders: Vec<(PathBuf, PathBuf, u8)> = Vec::new();
        for child in children {
            if cancel.load(Ordering::Relaxed) {
                report.cancelled = true;
                break 'walk;
            }
            seen += 1;

            let name = child.file_name();
            let path = child.path();
            let relative = relative_folder.join(&name);

            if !options.include_hidden && is_hidden(&name, &child) {
                report.skipped.push(Skip {
                    path,
                    reason: SkipReason::Hidden,
                });
                continue;
            }

            let file_type = match child.file_type() {
                Ok(file_type) => file_type,
                Err(error) => {
                    report.skipped.push(Skip {
                        path,
                        reason: SkipReason::Unreadable(error.to_string()),
                    });
                    continue;
                }
            };

            // Only a folder (or a link that may be one) is excluded: `target` is a folder
            // to skip, not a file name to hide.
            if (file_type.is_dir() || file_type.is_symlink()) && is_excluded(&name, options) {
                report.skipped.push(Skip {
                    path,
                    reason: SkipReason::Excluded,
                });
                continue;
            }

            if file_type.is_symlink() {
                if !options.follow_symlinks {
                    report.skipped.push(Skip {
                        path,
                        reason: SkipReason::Symlink,
                    });
                    continue;
                }
                follow_link(
                    &path,
                    &relative,
                    depth,
                    canonical_root.as_deref(),
                    &mut visited,
                    options,
                    &mut report,
                    &mut folders,
                    visit,
                );
                if report.stopped {
                    break 'walk;
                }
                continue;
            }

            // With links followed, the visited set has to know the real folders too, or a
            // link and its target would both be walked. The canonical path is computed
            // only on this branch: a walk that refuses links must not pay for it.
            if file_type.is_dir()
                && options.follow_symlinks
                && let Ok(canonical) = std::fs::canonicalize(&path)
                && !visited.insert(canonical)
            {
                report.skipped.push(Skip {
                    path,
                    reason: SkipReason::AlreadyVisited,
                });
                continue;
            }

            let (entry, is_folder) = if file_type.is_dir() {
                (
                    Entry {
                        path: path.clone(),
                        relative: relative.clone(),
                        kind: EntryKind::Directory,
                        depth: depth + 1,
                        size: 0,
                    },
                    true,
                )
            } else if file_type.is_file() {
                let size = match child.metadata() {
                    Ok(metadata) => metadata.len(),
                    Err(error) => {
                        report.skipped.push(Skip {
                            path,
                            reason: SkipReason::Unreadable(error.to_string()),
                        });
                        continue;
                    }
                };
                (
                    Entry {
                        path: path.clone(),
                        relative: relative.clone(),
                        kind: EntryKind::File,
                        depth: depth + 1,
                        size,
                    },
                    false,
                )
            } else {
                report.skipped.push(Skip {
                    path,
                    reason: SkipReason::NotRegular,
                });
                continue;
            };

            if is_folder {
                report.directories += 1;
            } else {
                report.files += 1;
                report.bytes = report.bytes.saturating_add(entry.size);
            }
            report.entries += 1;

            if visit(entry) == Visit::Stop {
                report.stopped = true;
                break 'walk;
            }
            if is_folder {
                folders.push((path, relative, depth + 1));
            }
        }

        // A stack visits in reverse; pushing the folders backwards keeps the walk in name
        // order, which is what makes the report deterministic.
        stack.extend(folders.into_iter().rev());
    }

    report
}

/// Record or follow one symlink. The caller has already counted it.
///
/// The argument list is long on purpose: this is the one place a link is resolved, and an
/// extra options struct for a private helper would hide what the decision depends on.
#[allow(clippy::too_many_arguments)]
fn follow_link(
    path: &Path,
    relative: &Path,
    depth: u8,
    canonical_root: Option<&Path>,
    visited: &mut std::collections::HashSet<PathBuf>,
    options: &WalkOptions,
    report: &mut WalkReport,
    folders: &mut Vec<(PathBuf, PathBuf, u8)>,
    visit: &mut dyn FnMut(Entry) -> Visit,
) {
    if depth.saturating_add(1) > options.max_depth {
        report.skipped.push(Skip {
            path: path.to_path_buf(),
            reason: SkipReason::TooDeep,
        });
        return;
    }

    let canonical = match std::fs::canonicalize(path) {
        Ok(canonical) => canonical,
        Err(error) => {
            report.skipped.push(Skip {
                path: path.to_path_buf(),
                reason: SkipReason::Unreadable(error.to_string()),
            });
            return;
        }
    };
    if !canonical_root.is_some_and(|root| canonical.starts_with(root)) {
        report.skipped.push(Skip {
            path: path.to_path_buf(),
            reason: SkipReason::OutsideRoot,
        });
        return;
    }

    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) => {
            report.skipped.push(Skip {
                path: path.to_path_buf(),
                reason: SkipReason::Unreadable(error.to_string()),
            });
            return;
        }
    };

    let (kind, size) = if metadata.is_dir() {
        if !visited.insert(canonical) {
            report.skipped.push(Skip {
                path: path.to_path_buf(),
                reason: SkipReason::AlreadyVisited,
            });
            return;
        }
        (EntryKind::Directory, 0)
    } else if metadata.is_file() {
        (EntryKind::File, metadata.len())
    } else {
        report.skipped.push(Skip {
            path: path.to_path_buf(),
            reason: SkipReason::NotRegular,
        });
        return;
    };

    if kind == EntryKind::Directory {
        report.directories += 1;
    } else {
        report.files += 1;
        report.bytes = report.bytes.saturating_add(size);
    }
    report.entries += 1;

    let entry = Entry {
        path: path.to_path_buf(),
        relative: relative.to_path_buf(),
        kind,
        depth: depth + 1,
        size,
    };
    if visit(entry) == Visit::Stop {
        report.stopped = true;
        return;
    }
    if kind == EntryKind::Directory {
        folders.push((path.to_path_buf(), relative.to_path_buf(), depth + 1));
    }
}

/// The entries of one folder, at most `budget` of them, in name order.
///
/// The second value is `true` when the folder held more entries than the budget allowed,
/// which is how a cap in the middle of a very large folder is reported instead of quietly
/// shortening the list.
fn read_folder(folder: &Path, budget: usize) -> std::io::Result<(Vec<std::fs::DirEntry>, bool)> {
    let mut entries = Vec::new();
    let mut overflow = false;
    for entry in std::fs::read_dir(folder)? {
        // A name the operating system lists but will not hand over is not a reason to
        // abandon the folder; it is one entry the walk cannot see.
        let Ok(entry) = entry else {
            continue;
        };
        if entries.len() == budget {
            overflow = true;
            break;
        }
        entries.push(entry);
    }
    entries.sort_by_cached_key(std::fs::DirEntry::file_name);
    Ok((entries, overflow))
}

/// Whether the entry is hidden, under the platform's own definition.
#[cfg(not(windows))]
fn is_hidden(name: &OsStr, _entry: &std::fs::DirEntry) -> bool {
    name.to_string_lossy().starts_with('.')
}

/// Whether the entry is hidden: a dot name, or the Windows hidden attribute.
///
/// The attribute is a real platform difference, not a preference: Explorer marks files
/// hidden without renaming them, and a walk that ignored the attribute would show the
/// person files their own file manager hides.
#[cfg(windows)]
fn is_hidden(name: &OsStr, entry: &std::fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;

    /// `FILE_ATTRIBUTE_HIDDEN`, from the Windows file attribute constants.
    const HIDDEN: u32 = 0x2;

    name.to_string_lossy().starts_with('.')
        || entry
            .metadata()
            .is_ok_and(|metadata| metadata.file_attributes() & HIDDEN != 0)
}

fn is_excluded(name: &OsStr, options: &WalkOptions) -> bool {
    let name = name.to_string_lossy();
    options
        .exclude
        .iter()
        .any(|excluded| excluded.eq_ignore_ascii_case(name.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(path: &Path, bytes: &[u8]) {
        std::fs::write(path, bytes).expect("write a fixture");
    }

    fn tree() -> tempfile::TempDir {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let root = directory.path();
        touch(&root.join("a.txt"), b"alpha");
        std::fs::create_dir_all(root.join("sub/deep")).expect("folders");
        touch(&root.join("sub/b.txt"), b"beta!");
        touch(&root.join("sub/deep/c.txt"), b"gamma");
        directory
    }

    fn never() -> AtomicBool {
        AtomicBool::new(false)
    }

    #[test]
    fn a_tree_is_walked_depth_first_in_name_order() {
        let directory = tree();
        let mut relative = Vec::new();
        let report = walk(directory.path(), &WalkOptions::new(), &never(), &mut |entry| {
            relative.push(entry.relative.display().to_string());
            Visit::Continue
        });

        assert_eq!(
            relative,
            ["a.txt", "sub", "sub\\b.txt", "sub\\deep", "sub\\deep\\c.txt"]
                .iter()
                .map(|path| path.replace('\\', std::path::MAIN_SEPARATOR_STR))
                .collect::<Vec<_>>()
        );
        assert_eq!(report.entries, 5);
        assert_eq!(report.files, 3);
        assert_eq!(report.directories, 2);
        assert_eq!(report.bytes, 5 + 5 + 5);
        assert!(report.is_complete());
        assert!(report.skipped.is_empty());
    }

    #[test]
    fn the_depth_cap_records_the_folder_it_did_not_open() {
        let directory = tree();
        let options = WalkOptions {
            max_depth: 1,
            ..WalkOptions::new()
        };
        let mut entries = 0;
        let report = walk(directory.path(), &options, &never(), &mut |_entry| {
            entries += 1;
            Visit::Continue
        });

        assert_eq!(entries, 2, "a.txt and sub sit at depth 1");
        let skipped: Vec<_> = report.skipped.iter().map(|skip| skip.reason.label()).collect();
        assert_eq!(skipped, ["too deep"]);
        assert_eq!(report.skipped[0].path, directory.path().join("sub"));
    }

    #[test]
    fn a_hidden_entry_is_skipped_when_it_was_not_asked_for() {
        let directory = tree();
        touch(&directory.path().join(".secret"), b"shh");
        let options = WalkOptions {
            include_hidden: false,
            ..WalkOptions::new()
        };
        let mut seen = Vec::new();
        let report = walk(directory.path(), &options, &never(), &mut |entry| {
            seen.push(entry.relative.clone());
            Visit::Continue
        });

        assert!(!seen.iter().any(|path| path.ends_with(".secret")));
        assert!(
            report
                .skipped
                .iter()
                .any(|skip| skip.reason == SkipReason::Hidden)
        );
    }

    #[test]
    fn an_excluded_folder_is_not_entered() {
        let directory = tree();
        std::fs::create_dir_all(directory.path().join("target/out")).expect("folders");
        touch(&directory.path().join("target/out/artifact.bin"), b"binary");
        let mut seen = Vec::new();
        let report = walk(directory.path(), &WalkOptions::new(), &never(), &mut |entry| {
            seen.push(entry.relative.clone());
            Visit::Continue
        });

        assert!(!seen.iter().any(|path| path.starts_with("target")));
        assert!(
            report
                .skipped
                .iter()
                .any(|skip| skip.path.ends_with("target") && skip.reason == SkipReason::Excluded)
        );
    }

    #[test]
    fn the_entry_cap_stops_the_walk_and_says_so() {
        let directory = tree();
        let options = WalkOptions {
            max_entries: 2,
            ..WalkOptions::new()
        };
        let mut entries = 0;
        let report = walk(directory.path(), &options, &never(), &mut |_entry| {
            entries += 1;
            Visit::Continue
        });

        assert_eq!(entries, 2);
        assert!(report.truncated);
        assert!(!report.is_complete());
    }

    #[test]
    fn a_cancelled_walk_yields_nothing() {
        let directory = tree();
        let cancel = AtomicBool::new(true);
        let mut entries = 0;
        let report = walk(directory.path(), &WalkOptions::new(), &cancel, &mut |_entry| {
            entries += 1;
            Visit::Continue
        });

        assert_eq!(entries, 0);
        assert!(report.cancelled);
    }

    #[test]
    fn the_visitor_can_stop_the_walk() {
        let directory = tree();
        let mut entries = 0;
        let report = walk(directory.path(), &WalkOptions::new(), &never(), &mut |_entry| {
            entries += 1;
            Visit::Stop
        });

        assert_eq!(entries, 1);
        assert!(report.stopped);
    }

    #[test]
    fn a_missing_root_is_one_skip_not_a_failure() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let missing = directory.path().join("gone");
        let report = walk(&missing, &WalkOptions::new(), &never(), &mut |_entry| {
            Visit::Continue
        });

        assert_eq!(report.entries, 0);
        assert_eq!(report.skipped.len(), 1);
        assert!(matches!(report.skipped[0].reason, SkipReason::Unreadable(_)));
    }

    #[test]
    fn a_root_that_is_a_file_is_refused_as_a_walk() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let file = directory.path().join("a.txt");
        touch(&file, b"not a folder");
        let report = walk(&file, &WalkOptions::new(), &never(), &mut |_entry| {
            Visit::Continue
        });

        assert_eq!(report.skipped.len(), 1);
        assert_eq!(report.skipped[0].reason, SkipReason::NotDirectory);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_is_not_followed_by_default() {
        let directory = tree();
        let outside = tempfile::tempdir().expect("a second directory");
        touch(&outside.path().join("elsewhere.txt"), b"outside");
        std::os::unix::fs::symlink(outside.path(), directory.path().join("link")).expect("symlink");

        let mut seen = Vec::new();
        let report = walk(directory.path(), &WalkOptions::new(), &never(), &mut |entry| {
            seen.push(entry.relative.clone());
            Visit::Continue
        });

        assert!(!seen.iter().any(|path| path == Path::new("link")));
        assert!(
            report
                .skipped
                .iter()
                .any(|skip| skip.path.ends_with("link") && skip.reason == SkipReason::Symlink)
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_followed_symlink_may_not_leave_the_root() {
        let directory = tree();
        let outside = tempfile::tempdir().expect("a second directory");
        touch(&outside.path().join("elsewhere.txt"), b"outside");
        std::os::unix::fs::symlink(outside.path(), directory.path().join("link")).expect("symlink");

        let options = WalkOptions {
            follow_symlinks: true,
            ..WalkOptions::new()
        };
        let report = walk(directory.path(), &options, &never(), &mut |_entry| {
            Visit::Continue
        });

        assert!(
            report
                .skipped
                .iter()
                .any(|skip| skip.reason == SkipReason::OutsideRoot)
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_followed_symlink_inside_the_root_is_visited_once() {
        let directory = tree();
        std::os::unix::fs::symlink(directory.path().join("sub"), directory.path().join("alias"))
            .expect("symlink");

        let options = WalkOptions {
            follow_symlinks: true,
            ..WalkOptions::new()
        };
        let mut seen = Vec::new();
        let report = walk(directory.path(), &options, &never(), &mut |entry| {
            seen.push(entry.relative.clone());
            Visit::Continue
        });

        // The folder is reached once: through the link (which sorts first) and not again
        // under its own name, which is recorded as already visited.
        let files: Vec<_> = seen
            .iter()
            .filter(|path| path.extension().is_some_and(|extension| extension == "txt"))
            .collect();
        assert_eq!(files.len(), 3, "each file is visited exactly once");
        assert_eq!(report.skipped_count(), 1);
        assert_eq!(report.skipped[0].reason, SkipReason::AlreadyVisited);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_loop_is_a_skip_not_a_hang() {
        let directory = tree();
        std::os::unix::fs::symlink(directory.path(), directory.path().join("sub/back")).expect("symlink");

        let options = WalkOptions {
            follow_symlinks: true,
            ..WalkOptions::new()
        };
        let report = walk(directory.path(), &options, &never(), &mut |_entry| {
            Visit::Continue
        });

        assert!(!report.cancelled);
        assert!(
            report
                .skipped
                .iter()
                .any(|skip| skip.reason == SkipReason::AlreadyVisited
                    || skip.reason == SkipReason::OutsideRoot)
        );
    }

    #[test]
    fn two_walks_of_one_tree_agree() {
        let directory = tree();
        let collect = || {
            let mut seen = Vec::new();
            let _ = walk(directory.path(), &WalkOptions::new(), &never(), &mut |entry| {
                seen.push(entry.relative.clone());
                Visit::Continue
            });
            seen
        };
        assert_eq!(collect(), collect());
    }
}
