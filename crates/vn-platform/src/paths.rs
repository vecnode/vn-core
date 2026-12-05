//! Where an application keeps its files, and one policy for finding it.
//!
//! Four applications resolved this four ways with four different fallbacks. The policy
//! here is the one all four were reaching for:
//!
//! 1. an **environment override**, honoured only when it is an absolute path — a relative
//!    one would resolve against whatever folder the process happened to start in;
//! 2. the platform's per-user directories (Roaming/AppData on Windows,
//!    `$XDG_CONFIG_HOME`/`$XDG_DATA_HOME` on Linux, `~/Library` on macOS);
//! 3. a **writability probe**: a folder that cannot be written falls back to the local
//!    data directory, and finally to a folder under the system temp directory, rather
//!    than failing to start.
//!
//! The directories are resolved from the environment with the standard library, not from
//! a crate: the rules are four lines per platform and they are written down here, where a
//! reader can check them against the platform's own documentation.

use std::path::{Path, PathBuf};

/// The folders one application owns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// The application's stable name, as it appears in every folder.
    pub app: &'static str,
    /// Where the application's data lives: the store, the documents, the state.
    pub data_dir: PathBuf,
    /// Where hand-edited configuration lives.
    pub config_dir: PathBuf,
    /// Where rebuildable caches live.
    pub cache_dir: PathBuf,
    /// Where the log file lives.
    pub log_dir: PathBuf,
    /// The user's home directory, for callers that expand a `~`.
    pub home: PathBuf,
    /// The sentence to show when a folder had to move, if it did.
    pub fallback_note: Option<String>,
    /// Whether the data folder refused a test write when it was resolved.
    ///
    /// `ensure` only creates folders, and `create_dir_all` on an existing folder succeeds even
    /// when nothing may be written inside it — so a folder can look healthy and refuse every
    /// save. This is the one place that asks the folder directly, with a real write, and an
    /// application that sees `true` can keep its settings in memory for the session instead of
    /// failing on every change.
    pub read_only: bool,
}

/// Why a folder could not be resolved.
#[derive(Debug)]
pub enum PathsError {
    /// The operating system would not name a home or data directory.
    NoHome(&'static str),
    /// The override was set but is not an absolute path.
    RelativeOverride {
        /// The variable that was set.
        variable: String,
        /// The value it held.
        value: String,
    },
}

impl std::fmt::Display for PathsError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoHome(what) => write!(formatter, "the operating system named no {what} folder"),
            Self::RelativeOverride { variable, value } => {
                write!(formatter, "{variable} must be an absolute path, not {value:?}")
            }
        }
    }
}

impl std::error::Error for PathsError {}

impl Paths {
    /// Resolve the folders for an application.
    ///
    /// `env_prefix` is the prefix of the override variable, for example `VN_FINANCE`
    /// for `VN_FINANCE_DATA_DIR`. Passing `""` disables the override.
    ///
    /// # Errors
    ///
    /// The operating system names no home directory, or the override is relative.
    pub fn for_app(app: &'static str, env_prefix: &str) -> Result<Self, PathsError> {
        let home = home_dir()?;
        let directories = platform_dirs(app, &home)?;

        let (data_dir, fallback_note) = resolve_data_dir(app, env_prefix, directories.data, &home)?;
        Ok(Self {
            app,
            log_dir: data_dir.join("logs"),
            config_dir: directories.config,
            cache_dir: directories.cache,
            read_only: !probe(&data_dir),
            data_dir,
            home,
            fallback_note,
        })
    }

    /// A set of folders rooted at one directory, for tests and for `--data-dir`.
    #[must_use]
    pub fn under(app: &'static str, root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        let read_only = !probe(&root);
        Self {
            app,
            log_dir: root.join("logs"),
            config_dir: root.join("config"),
            cache_dir: root.join("cache"),
            data_dir: root.clone(),
            home: root,
            fallback_note: None,
            read_only,
        }
    }

    /// Create every folder this application owns.
    ///
    /// # Errors
    ///
    /// A folder exists as a file, or the account may not create it.
    pub fn ensure(&self) -> std::io::Result<()> {
        for folder in [&self.data_dir, &self.config_dir, &self.cache_dir, &self.log_dir] {
            std::fs::create_dir_all(folder)?;
        }
        Ok(())
    }

    /// A file inside the data directory.
    #[must_use]
    pub fn data_file(&self, name: &str) -> PathBuf {
        self.data_dir.join(name)
    }

    /// Expand a leading `~` against the home directory.
    #[must_use]
    pub fn expand_tilde(&self, value: &str) -> PathBuf {
        if let Some(rest) = value.strip_prefix("~/").or_else(|| value.strip_prefix("~\\")) {
            self.home.join(rest)
        } else if value == "~" {
            self.home.clone()
        } else {
            PathBuf::from(value)
        }
    }
}

struct PlatformDirs {
    data: PathBuf,
    config: PathBuf,
    cache: PathBuf,
}

fn home_dir() -> Result<PathBuf, PathsError> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .ok_or(PathsError::NoHome("home"))
}

// macOS derives every folder from the home directory; the other platforms read the
// environment the desktop sets.
#[cfg(not(target_os = "macos"))]
fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

#[cfg(target_os = "windows")]
fn platform_dirs(app: &str, _home: &Path) -> Result<PlatformDirs, PathsError> {
    let roaming = env_path("APPDATA").ok_or(PathsError::NoHome("APPDATA"))?;
    let local = env_path("LOCALAPPDATA").unwrap_or_else(|| roaming.clone());
    Ok(PlatformDirs {
        data: roaming.join(app),
        config: roaming.join(app),
        cache: local.join(app).join("cache"),
    })
}

#[cfg(target_os = "macos")]
fn platform_dirs(app: &str, home: &Path) -> Result<PlatformDirs, PathsError> {
    let support = home.join("Library").join("Application Support");
    Ok(PlatformDirs {
        data: support.join(app),
        config: support.join(app),
        cache: home.join("Library").join("Caches").join(app),
    })
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn platform_dirs(app: &str, home: &Path) -> Result<PlatformDirs, PathsError> {
    let data = env_path("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local").join("share"));
    let config = env_path("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
    let cache = env_path("XDG_CACHE_HOME").unwrap_or_else(|| home.join(".cache"));
    Ok(PlatformDirs {
        data: data.join(app),
        config: config.join(app),
        cache: cache.join(app),
    })
}

/// The root a fallback data folder is created under, per platform.
fn local_data_root(home: &Path) -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        env_path("LOCALAPPDATA")
            .or_else(|| env_path("APPDATA"))
            .unwrap_or_else(|| home.to_path_buf())
    }
    #[cfg(target_os = "macos")]
    {
        home.join("Library").join("Application Support")
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        env_path("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local").join("share"))
    }
}

/// Pick a data folder this process can actually write, and say why if it moved.
fn resolve_data_dir(
    app: &'static str,
    env_prefix: &str,
    preferred: PathBuf,
    home: &Path,
) -> Result<(PathBuf, Option<String>), PathsError> {
    if !env_prefix.is_empty() {
        let variable = format!("{env_prefix}_DATA_DIR");
        if let Some(value) = std::env::var_os(&variable) {
            let path = validate_override(&variable, Path::new(&value))?;
            if probe(&path) {
                return Ok((path, None));
            }
            let alternative = fallback(app, &preferred, home);
            let note = format!(
                "{variable} points at {}, which this session cannot write; using {} instead.",
                path.display(),
                alternative.display()
            );
            return Ok((alternative, Some(note)));
        }
    }
    if probe(&preferred) {
        return Ok((preferred, None));
    }
    let alternative = fallback(app, &preferred, home);
    if alternative == preferred {
        // Nothing writable was found: say so once, rather than "kept in the same folder",
        // which reads as if the move succeeded.
        let note = format!(
            "no writable data folder was found ({} refused a write); settings will last until the window closes.",
            preferred.display()
        );
        return Ok((preferred, Some(note)));
    }
    let note = format!(
        "{} is not writable by this session; data is kept in {} instead.",
        preferred.display(),
        alternative.display()
    );
    Ok((alternative, Some(note)))
}

/// The folder to use when the preferred one refuses a write.
fn fallback(app: &'static str, preferred: &Path, home: &Path) -> PathBuf {
    let candidate = local_data_root(home).join(app);
    if probe(&candidate) {
        return candidate;
    }
    let temp = std::env::temp_dir().join(format!("{app}-data"));
    if probe(&temp) {
        return temp;
    }
    preferred.to_path_buf()
}

/// Check an override: it must be absolute, or it would resolve against the process's
/// working directory.
fn validate_override(variable: &str, path: &Path) -> Result<PathBuf, PathsError> {
    if path.as_os_str().is_empty() || !path.is_absolute() {
        return Err(PathsError::RelativeOverride {
            variable: variable.to_owned(),
            value: path.display().to_string(),
        });
    }
    Ok(path.to_path_buf())
}

/// Whether this process may create a file in a folder.
#[must_use]
pub fn probe(folder: &Path) -> bool {
    if std::fs::create_dir_all(folder).is_err() {
        return false;
    }
    let marker = folder.join(format!(".vn-write-{}.tmp", std::process::id()));
    match std::fs::File::create(&marker) {
        Ok(file) => {
            drop(file);
            let _ = std::fs::remove_file(&marker);
            true
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn under_roots_every_folder_at_one_place() {
        let paths = Paths::under("vn-test", std::env::temp_dir().join("vn-test-root"));
        assert!(paths.data_dir.ends_with("vn-test-root"));
        assert!(paths.log_dir.ends_with("logs"));
        assert_eq!(paths.config_dir, paths.data_dir.join("config"));
    }

    #[test]
    fn a_folder_that_cannot_take_a_write_is_marked_read_only() {
        let root = std::env::temp_dir().join(format!("vn-paths-{}", std::process::id()));
        let paths = Paths::under("vn-test", root.clone());
        assert!(!paths.read_only, "a temp folder takes a write");
        // A path *under a file* cannot be a folder on any platform, so the probe must fail
        // and the application must be told before it tries to save anything.
        let file = root.join("a-file");
        std::fs::write(&file, b"x").expect("a file");
        let impossible = Paths::under("vn-test", file.join("sub"));
        assert!(impossible.read_only);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_absolute_override_is_accepted() {
        let root = if cfg!(windows) {
            "C:\\vn-test"
        } else {
            "/tmp/vn-test"
        };
        assert!(validate_override("VN_TEST_DATA_DIR", Path::new(root)).is_ok());
    }

    #[test]
    fn a_relative_override_is_refused() {
        let error = validate_override("VN_TEST_DATA_DIR", Path::new("relative/folder"));
        assert!(matches!(error, Err(PathsError::RelativeOverride { .. })));
    }

    #[test]
    fn a_tilde_expands_against_home() {
        let paths = Paths::under("vn-test", "/tmp/vn-test");
        assert_eq!(paths.expand_tilde("~/notes"), paths.home.join("notes"));
        assert_eq!(paths.expand_tilde("/absolute"), PathBuf::from("/absolute"));
    }

    #[test]
    fn a_writable_folder_probes_true_and_a_file_probes_false() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        assert!(probe(directory.path()));
        let file = directory.path().join("a-file");
        std::fs::write(&file, b"x").expect("write");
        assert!(!probe(&file));
    }

    #[test]
    fn the_platform_folders_are_below_the_home_on_unix() {
        if cfg!(any(target_os = "windows", target_os = "macos")) {
            return;
        }
        let directories = platform_dirs("vn-test", Path::new("/home/someone")).expect("linux");
        assert!(directories.data.starts_with("/home/someone") || std::env::var_os("XDG_DATA_HOME").is_some());
        assert!(directories.config.ends_with("vn-test"));
    }
}
