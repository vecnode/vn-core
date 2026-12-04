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
//! The last rule is what keeps a window opening when a policy, an elevated previous run
//! or another account has taken the primary folder away.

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
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .ok_or(PathsError::NoHome("home"))?;
        let directories = directories::ProjectDirs::from("", "", app);
        let data = directories
            .as_ref()
            .map(|dirs| dirs.data_dir().to_path_buf())
            .unwrap_or_else(|| home.join(format!(".{app}")));
        let config = directories
            .as_ref()
            .map(|dirs| dirs.config_dir().to_path_buf())
            .unwrap_or_else(|| data.join("config"));
        let cache = directories
            .as_ref()
            .map(|dirs| dirs.cache_dir().to_path_buf())
            .unwrap_or_else(|| data.join("cache"));

        let (data_dir, fallback_note) = resolve_data_dir(app, env_prefix, data, &home)?;
        Ok(Self {
            app,
            log_dir: data_dir.join("logs"),
            config_dir: config,
            cache_dir: cache,
            data_dir,
            home,
            fallback_note,
        })
    }

    /// A set of folders rooted at one directory, for tests and for `--data-dir`.
    #[must_use]
    pub fn under(app: &'static str, root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self {
            app,
            log_dir: root.join("logs"),
            config_dir: root.join("config"),
            cache_dir: root.join("cache"),
            data_dir: root.clone(),
            home: root,
            fallback_note: None,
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

/// Pick a data folder this process can actually write, and say why if it moved.
fn resolve_data_dir(
    app: &'static str,
    env_prefix: &str,
    preferred: PathBuf,
    _home: &Path,
) -> Result<(PathBuf, Option<String>), PathsError> {
    if !env_prefix.is_empty() {
        let variable = format!("{env_prefix}_DATA_DIR");
        if let Some(value) = std::env::var_os(&variable) {
            let path = validate_override(&variable, Path::new(&value))?;
            if probe(&path) {
                return Ok((path, None));
            }
            let alternative = fallback(app, &preferred);
            let note = format!(
                "{variable} points at {}, which this session cannot write; using {} instead.",
                path.display(),
                alternative.display()
            );
            return Ok((alternative, note.into()));
        }
    }
    if probe(&preferred) {
        return Ok((preferred, None));
    }
    let fallback = fallback(app, &preferred);
    let note = format!(
        "{} is not writable by this session; data is kept in {} instead.",
        preferred.display(),
        fallback.display()
    );
    Ok((fallback, Some(note)))
}

/// The folder to use when the preferred one refuses a write.
fn fallback(app: &'static str, preferred: &Path) -> PathBuf {
    if let Some(local) = directories::BaseDirs::new() {
        let candidate = local.data_local_dir().join(app);
        if probe(&candidate) {
            return candidate;
        }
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
    if path.as_os_str().is_empty() {
        return Err(PathsError::RelativeOverride {
            variable: variable.to_owned(),
            value: String::new(),
        });
    }
    if !path.is_absolute() {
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
}
