//! `git` as an argument vector, with no credential and no shell.
//!
//! The suite needs three operations from git — what changed, pull, clone — and every
//! application that shells out writes them again. The rules here are the ones a careful
//! caller would write:
//!
//! - **the folder must be a repository.** `.git` exists before anything runs, so `status`
//!   in the wrong folder is a typed error and not git's exit code;
//! - **every call is an argv**, with `-C <folder>` rather than a shell `cd`;
//! - **a remote may not carry a credential.** `https://user:pass@…` is refused; an SSH URL
//!   with a username (`ssh://git@…`, `git@host:path`) is allowed, because a username is not
//!   a secret and the key never passes through this module;
//! - **every call has a deadline and a cap**, and a clone may not overwrite a folder that
//!   already exists.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::runner::{CaptureError, capture_with};

/// The default deadline for one call.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);

/// The default cap on each stream.
pub const MAX_OUTPUT_BYTES: usize = 4 * 1024 * 1024;

/// What one call may spend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// How long git may take before it is stopped.
    pub timeout: Duration,
    /// How many bytes of each stream are kept.
    pub max_bytes: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            timeout: DEFAULT_TIMEOUT,
            max_bytes: MAX_OUTPUT_BYTES,
        }
    }
}

impl Options {
    /// The defaults, spelled out at the call site.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

/// One line of `git status --porcelain=v1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusEntry {
    /// The two-character status code (` M`, `??`, `R `, …), exactly as git wrote it.
    pub code: String,
    /// The path, relative to the repository root. A rename reports its new path.
    pub path: String,
}

/// Why a git call produced no usable answer.
#[derive(Debug)]
pub enum GitError {
    /// The folder does not contain `.git`.
    NotARepository(PathBuf),
    /// The remote is not a URL this module will pass to git.
    InvalidRemote {
        /// What was given.
        value: String,
        /// Why it was refused.
        why: &'static str,
    },
    /// `git` could not be started, or could not be waited for.
    Unavailable {
        /// The program that was asked for.
        program: String,
        /// What the operating system said.
        message: String,
    },
    /// The call outlived its deadline and was stopped.
    Timeout {
        /// The deadline it crossed.
        after: Duration,
    },
    /// `git` exited unsuccessfully.
    Failed {
        /// Its exit status.
        status: String,
        /// What it wrote on standard error.
        stderr: String,
    },
    /// The output was longer than the cap and was cut.
    TooLarge {
        /// The cap.
        limit: usize,
    },
    /// A clone destination already exists.
    DestinationExists(PathBuf),
}

impl std::fmt::Display for GitError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotARepository(path) => {
                write!(formatter, "{} is not a git repository", path.display())
            }
            Self::InvalidRemote { value, why } => {
                write!(formatter, "{value:?} is not a remote this module accepts: {why}")
            }
            Self::Unavailable { program, message } => {
                write!(formatter, "could not run {program}: {message}")
            }
            Self::Timeout { after } => write!(
                formatter,
                "git did not finish within {:.0} s and the call was stopped",
                after.as_secs_f64()
            ),
            Self::Failed { status, stderr } if stderr.is_empty() => {
                write!(formatter, "git exited with {status}")
            }
            Self::Failed { status, stderr } => {
                write!(formatter, "git exited with {status}: {stderr}")
            }
            Self::TooLarge { limit } => {
                write!(formatter, "git's answer was longer than {limit} bytes")
            }
            Self::DestinationExists(path) => {
                write!(
                    formatter,
                    "{} already exists; choose an empty name",
                    path.display()
                )
            }
        }
    }
}

impl std::error::Error for GitError {}

/// The argv for `git status --porcelain=v1` in `root`.
#[must_use]
pub fn status_argv(root: &Path) -> Vec<String> {
    vec![
        "-C".to_owned(),
        root.display().to_string(),
        "status".to_owned(),
        "--porcelain=v1".to_owned(),
        "--untracked-files=normal".to_owned(),
    ]
}

/// The argv for `git pull --ff-only` in `root`.
#[must_use]
pub fn pull_argv(root: &Path) -> Vec<String> {
    vec![
        "-C".to_owned(),
        root.display().to_string(),
        "pull".to_owned(),
        "--ff-only".to_owned(),
    ]
}

/// The argv for `git clone -- <url> <destination>`.
///
/// # Errors
///
/// The remote is not an accepted URL, or the destination exists.
pub fn clone_argv(url: &str, destination: &Path) -> Result<Vec<String>, GitError> {
    validate_remote(url)?;
    if destination.exists() {
        return Err(GitError::DestinationExists(destination.to_path_buf()));
    }
    Ok(vec![
        "clone".to_owned(),
        "--".to_owned(),
        url.to_owned(),
        destination.display().to_string(),
    ])
}

/// Read the porcelain status of a repository.
///
/// # Errors
///
/// The folder is not a repository, git cannot run, times out, fails or answers with more
/// than the cap.
pub fn status(root: &Path, options: &Options) -> Result<Vec<StatusEntry>, GitError> {
    require_repository(root)?;
    let output = run("git", &status_argv(root), options)?;
    Ok(parse_porcelain(&output))
}

/// Pull the current branch, fast-forward only.
///
/// # Errors
///
/// As [`status`].
pub fn pull(root: &Path, options: &Options) -> Result<String, GitError> {
    require_repository(root)?;
    run("git", &pull_argv(root), options)
}

/// Clone `url` into `destination`, which must not exist.
///
/// # Errors
///
/// The remote is refused, the destination exists, or the call fails.
pub fn clone(url: &str, destination: &Path, options: &Options) -> Result<(), GitError> {
    let argv = clone_argv(url, destination)?;
    run("git", &argv, options).map(|_| ())
}

/// Parse `git status --porcelain=v1`.
///
/// A porcelain line is `XY PATH`, with `??` for untracked and `R  old -> new` for a rename;
/// the entry keeps the code and the path a person would open (the new one).
#[must_use]
pub fn parse_porcelain(text: &str) -> Vec<StatusEntry> {
    let mut entries = Vec::new();
    for line in text.lines() {
        if line.len() < 3 {
            continue;
        }
        let code = line[..2].to_owned();
        let mut path = line[3..].to_owned();
        if let Some((_, new)) = path.rsplit_once(" -> ") {
            path = new.to_owned();
        }
        entries.push(StatusEntry { code, path });
    }
    entries
}

fn require_repository(root: &Path) -> Result<(), GitError> {
    if root.join(".git").exists() {
        Ok(())
    } else {
        Err(GitError::NotARepository(root.to_path_buf()))
    }
}

fn run(program: &str, args: &[String], options: &Options) -> Result<String, GitError> {
    let captured =
        capture_with(program, args, options.timeout, options.max_bytes).map_err(|error| match error {
            CaptureError::Spawn { program, source } => GitError::Unavailable {
                program,
                message: source.to_string(),
            },
            CaptureError::Timeout { after, .. } => GitError::Timeout { after },
            CaptureError::Wait { program, source } => GitError::Unavailable {
                program,
                message: source.to_string(),
            },
        })?;
    if captured.truncated {
        return Err(GitError::TooLarge {
            limit: options.max_bytes,
        });
    }
    let stdout = String::from_utf8_lossy(&captured.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&captured.stderr).into_owned();
    if !captured.success {
        return Err(GitError::Failed {
            status: captured.status,
            stderr: stderr.trim().to_owned(),
        });
    }
    Ok(stdout)
}

/// A remote this module will hand to git.
fn validate_remote(url: &str) -> Result<(), GitError> {
    let refuse = |why: &'static str| {
        Err(GitError::InvalidRemote {
            value: url.to_owned(),
            why,
        })
    };
    if url.is_empty() || url.len() > 2048 {
        return refuse("a remote is a non-empty URL");
    }
    if url.starts_with('-') {
        return refuse("a remote may not begin with '-'");
    }
    if url.chars().any(char::is_control) || url.contains(char::is_whitespace) {
        return refuse("a remote may not contain whitespace or control characters");
    }

    if let Some(scheme_at) = url.find("://") {
        let scheme = &url[..scheme_at];
        if !matches!(scheme, "https" | "ssh" | "git") {
            return refuse("the scheme must be https, ssh or git");
        }
        let rest = &url[scheme_at + 3..];
        let authority = rest.split('/').next().unwrap_or_default();
        if authority.is_empty() {
            return refuse("the URL has no host");
        }
        // `git@host` is a username, not a secret; `user:pass@host` is a credential.
        if let Some((userinfo, _host)) = authority.rsplit_once('@')
            && userinfo.contains(':')
        {
            return refuse("a credential in the URL is not accepted; use the key the person already has");
        }
        return Ok(());
    }

    // `git@host:path`, the scp-like spelling: a username, a host and a non-empty path.
    if let Some((user_host, path)) = url.split_once(':')
        && let Some((user, host)) = user_host.split_once('@')
    {
        let ok_user = !user.is_empty()
            && user
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-'));
        let ok_host = !host.is_empty()
            && host
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-'));
        let ok_path = !path.is_empty() && !path.starts_with('-');
        if ok_user && ok_host && ok_path {
            return Ok(());
        }
    }
    refuse("use an https, ssh or git URL, or user@host:path")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn porcelain_lines_become_entries() {
        let entries = parse_porcelain(" M src/main.rs\n?? new.txt\nR  old.txt -> new.txt\n");
        assert_eq!(
            entries,
            vec![
                StatusEntry {
                    code: " M".to_owned(),
                    path: "src/main.rs".to_owned()
                },
                StatusEntry {
                    code: "??".to_owned(),
                    path: "new.txt".to_owned()
                },
                StatusEntry {
                    code: "R ".to_owned(),
                    path: "new.txt".to_owned()
                },
            ]
        );
    }

    #[test]
    fn a_short_line_is_ignored() {
        assert!(parse_porcelain("\n \nM\n").is_empty());
    }

    #[test]
    fn https_urls_are_accepted_and_credentials_are_not() {
        assert!(validate_remote("https://github.com/vecnode/vn-core.git").is_ok());
        assert!(validate_remote("https://user@github.com/org/repo").is_ok());
        assert!(validate_remote("https://user:pass@github.com/org/repo").is_err());
        assert!(validate_remote("ssh://git@github.com/org/repo").is_ok());
        assert!(validate_remote("git@github.com:org/repo.git").is_ok());
        assert!(validate_remote("git://github.com/org/repo").is_ok());
    }

    #[test]
    fn a_remote_that_is_not_a_remote_is_refused() {
        assert!(validate_remote("").is_err());
        assert!(validate_remote("-x").is_err());
        assert!(validate_remote("a b").is_err());
        assert!(validate_remote("file:///tmp/repo").is_err());
        assert!(validate_remote("/tmp/repo").is_err());
        assert!(validate_remote("user:pass@host:path").is_err());
    }

    #[test]
    fn the_argv_names_the_folder_and_the_operation() {
        let root = Path::new("/work/repo");
        assert_eq!(
            status_argv(root),
            [
                "-C",
                "/work/repo",
                "status",
                "--porcelain=v1",
                "--untracked-files=normal"
            ]
        );
        assert_eq!(pull_argv(root), ["-C", "/work/repo", "pull", "--ff-only"]);
        assert_eq!(
            clone_argv("https://example.test/r.git", Path::new("/work/new")).expect("an argv"),
            ["clone", "--", "https://example.test/r.git", "/work/new"]
        );
    }

    #[test]
    fn a_folder_without_git_is_not_a_repository() {
        let directory = tempfile::tempdir().expect("a temporary folder");
        assert!(matches!(
            status(directory.path(), &Options::default()),
            Err(GitError::NotARepository(_))
        ));
    }

    #[test]
    fn a_clone_destination_that_exists_is_refused() {
        let directory = tempfile::tempdir().expect("a temporary folder");
        assert!(matches!(
            clone(
                "https://example.test/r.git",
                directory.path(),
                &Options::default()
            ),
            Err(GitError::DestinationExists(_))
        ));
    }
}
