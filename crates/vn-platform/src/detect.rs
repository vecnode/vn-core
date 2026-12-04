//! Finding a program on `PATH`, without a shell.
//!
//! `PATH` is a list of folders and, on Windows, `PATHEXT` a list of suffixes. Two rules
//! matter for safety and are the reason this is not a one-liner:
//!
//! - **only absolute entries are searched.** A relative `PATH` entry resolves against
//!   whatever folder the process happened to start in, which is exactly how a program is
//!   tricked into running something else.
//! - **the name is a name, not a path.** A separator in the program name is refused rather
//!   than resolved, so `..\\evil` is not a lookup and a caller that wants a path says so.
//!
//! The result is an absolute candidate list; the caller decides whether to run it, and
//! [`crate::runner`] runs it as an argv, never through a shell.

use std::path::{Path, PathBuf};

/// One `PATH` lookup, as data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Search {
    /// The program name, without a path.
    pub program: String,
    /// The absolute folders to look in, in `PATH` order.
    pub directories: Vec<PathBuf>,
    /// The suffixes to try, in order (`PATHEXT` on Windows; empty elsewhere).
    pub extensions: Vec<String>,
}

impl Search {
    /// Every candidate path, in the order the operating system would try them.
    #[must_use]
    pub fn candidates(&self) -> Vec<PathBuf> {
        let mut candidates = Vec::new();
        let has_extension = Path::new(&self.program).extension().is_some();
        for directory in &self.directories {
            if has_extension || self.extensions.is_empty() {
                candidates.push(directory.join(&self.program));
                continue;
            }
            for extension in &self.extensions {
                candidates.push(directory.join(format!("{}{extension}", self.program)));
            }
            // Some launchers are extensionless even on Windows; the bare name is last.
            candidates.push(directory.join(&self.program));
        }
        candidates
    }

    /// The first candidate that exists and is executable.
    #[must_use]
    pub fn find(&self) -> Option<PathBuf> {
        self.candidates().into_iter().find(|path| is_executable(path))
    }
}

/// A lookup for the current process.
#[must_use]
pub fn search(program: &str) -> Search {
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    let extensions = if cfg!(windows) {
        std::env::var("PATHEXT")
            .map(|value| {
                value
                    .split(';')
                    .filter(|extension| !extension.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_else(|_| {
                [".COM", ".EXE", ".BAT", ".CMD"]
                    .iter()
                    .map(|extension| (*extension).to_owned())
                    .collect()
            })
    } else {
        Vec::new()
    };
    search_in(program, &path_var.to_string_lossy(), extensions)
}

/// A lookup from a `PATH` string and a suffix list, so a test can state both.
#[must_use]
pub fn search_in(program: &str, path_var: &str, extensions: Vec<String>) -> Search {
    let directories = std::env::split_paths(path_var)
        .filter(|directory| !directory.as_os_str().is_empty() && directory.is_absolute())
        .collect();
    Search {
        program: program.to_owned(),
        directories,
        extensions,
    }
}

/// Find `program` on the current `PATH`.
///
/// Returns `None` for a name that contains a path separator, an empty name, or a name that
/// is not found in any absolute folder.
#[must_use]
pub fn find(program: &str) -> Option<PathBuf> {
    if !is_lookup_name(program) {
        return None;
    }
    search(program).find()
}

/// Find `program` in one search.
#[must_use]
pub fn find_in(search: &Search) -> Option<PathBuf> {
    if !is_lookup_name(&search.program) {
        return None;
    }
    search.find()
}

/// Whether a program is executable by this account.
#[cfg(unix)]
#[must_use]
pub fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    std::fs::metadata(path)
        .map(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

/// Whether a program is executable by this account.
///
/// Windows has no executable bit; the extension is the operating system's rule, and the
/// candidate list already tried `PATHEXT`.
#[cfg(not(unix))]
#[must_use]
pub fn is_executable(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|metadata| metadata.is_file())
        .unwrap_or(false)
}

fn is_lookup_name(program: &str) -> bool {
    !program.is_empty()
        && !program.starts_with('-')
        && !program.contains('/')
        && !program.contains('\\')
        && !program.contains(':')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn search_for(program: &str, dirs: &[&Path], extensions: &[&str]) -> Search {
        Search {
            program: program.to_owned(),
            directories: dirs.iter().map(|directory| directory.to_path_buf()).collect(),
            extensions: extensions
                .iter()
                .map(|extension| (*extension).to_owned())
                .collect(),
        }
    }

    #[test]
    fn a_relative_path_entry_is_never_searched() {
        let search = search_in("tool", "relative;also-relative", Vec::new());
        assert!(search.directories.is_empty());
    }

    #[test]
    fn a_name_with_a_separator_is_not_a_lookup() {
        assert!(find_in(&search_for("../evil", &[], &[])).is_none());
        assert!(find_in(&search_for("a/b", &[], &[])).is_none());
        assert!(find_in(&search_for("", &[], &[])).is_none());
        assert!(find_in(&search_for("-v", &[], &[])).is_none());
    }

    #[test]
    fn the_extensions_are_tried_before_the_bare_name() {
        let search = search_for("tool", &[Path::new("/opt/bin")], &[".COM", ".EXE"]);
        assert_eq!(
            search.candidates(),
            [
                PathBuf::from("/opt/bin/tool.COM"),
                PathBuf::from("/opt/bin/tool.EXE"),
                PathBuf::from("/opt/bin/tool"),
            ]
        );
    }

    #[test]
    fn a_name_that_already_has_an_extension_is_not_suffixed() {
        let search = search_for("tool.exe", &[Path::new("/opt/bin")], &[".EXE"]);
        assert_eq!(search.candidates(), [PathBuf::from("/opt/bin/tool.exe")]);
    }

    #[test]
    fn a_program_is_found_in_a_folder() {
        let directory = tempfile::tempdir().expect("a temporary folder");
        let path = directory.path().join("tool");
        std::fs::write(&path, b"#!/bin/sh\n").expect("write the fake");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            let mut permissions = std::fs::metadata(&path).expect("metadata").permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(&path, permissions).expect("make it executable");
        }
        let search = search_for("tool", &[directory.path()], &[]);
        assert_eq!(find_in(&search), Some(path));
    }

    #[test]
    fn a_missing_program_is_none_not_an_error() {
        let directory = tempfile::tempdir().expect("a temporary folder");
        let search = search_for("missing", &[directory.path()], &[]);
        assert_eq!(find_in(&search), None);
    }
}
