//! A file that is either the old value or the new one.
//!
//! Every settings-shaped file in the suite was written with the same three rules, copied
//! three times: a uniquely named temporary file in the same directory, `sync_all`, a
//! rename, then a directory sync. The rename is what makes the file atomic; the
//! directory sync is what makes the *rename* durable, and it is the step everybody
//! forgets.
//!
//! On Windows a rename can fail with a sharing violation while a scanner or an indexer
//! still holds the previous file open for a few milliseconds. That is not a reason to
//! lose a setting, so the replace is retried a small number of times before it gives up.

use std::io::Write;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
use serde::de::DeserializeOwned;
use vn_core::load::Load;

/// Why a file could not be written.
#[derive(Debug)]
pub enum StoreError {
    /// The path has no parent folder, so there is nowhere to put the temporary file.
    NoParent(PathBuf),
    /// The file or its folder could not be used.
    Io {
        /// The path being written.
        path: PathBuf,
        /// What was being attempted.
        action: &'static str,
        /// The operating system's own error.
        source: std::io::Error,
    },
    /// The value could not be serialised.
    Serialize(String),
}

impl StoreError {
    /// Whether the folder refused the write, which is a property of the session rather than of
    /// this one file.
    ///
    /// A read-only profile, a redirected folder or a sandbox denies `create` and `write` with
    /// [`std::io::ErrorKind::PermissionDenied`]. Retrying on every change would repeat the same
    /// failure and the same notice; an application that sees this can keep its settings in
    /// memory for the rest of the session and say so once.
    #[must_use]
    pub fn is_read_only(&self) -> bool {
        match self {
            Self::Io { source, .. } => source.kind() == std::io::ErrorKind::PermissionDenied,
            Self::NoParent(_) | Self::Serialize(_) => false,
        }
    }
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoParent(path) => write!(formatter, "{} has no parent folder", path.display()),
            Self::Io { path, action, source } => {
                write!(formatter, "could not {action} {}: {source}", path.display())
            }
            Self::Serialize(message) => write!(formatter, "could not serialise: {message}"),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::NoParent(_) | Self::Serialize(_) => None,
        }
    }
}

/// A counter that makes every temporary file name unique within the process.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Replace a file atomically.
///
/// # Errors
///
/// The folder cannot be created, the temporary file cannot be written or synced, or the
/// rename does not succeed within the retry budget.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    let parent = path
        .parent()
        .ok_or_else(|| StoreError::NoParent(path.to_path_buf()))?;
    std::fs::create_dir_all(parent).map_err(|source| StoreError::Io {
        path: parent.to_path_buf(),
        action: "create",
        source,
    })?;

    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let name = path
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or("vn-file");
    let temporary = parent.join(format!(".{name}.{}.{counter}.tmp", std::process::id()));

    {
        let mut file = std::fs::File::create(&temporary).map_err(|source| StoreError::Io {
            path: temporary.clone(),
            action: "create",
            source,
        })?;
        file.write_all(bytes).map_err(|source| StoreError::Io {
            path: temporary.clone(),
            action: "write",
            source,
        })?;
        file.sync_all().map_err(|source| StoreError::Io {
            path: temporary.clone(),
            action: "sync",
            source,
        })?;
    }

    let mut attempts = 0;
    loop {
        match std::fs::rename(&temporary, path) {
            Ok(()) => break,
            Err(error) if attempts < 3 && error.kind() == std::io::ErrorKind::PermissionDenied => {
                attempts += 1;
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(source) => {
                let _ = std::fs::remove_file(&temporary);
                return Err(StoreError::Io {
                    path: path.to_path_buf(),
                    action: "replace",
                    source,
                });
            }
        }
    }

    // The rename is durable only once the directory itself is synced. Not every platform
    // allows opening a directory as a file; where it does not, the rename is still the
    // best guarantee available.
    if let Ok(directory) = std::fs::File::open(parent) {
        let _ = directory.sync_all();
    }
    Ok(())
}

/// Whether this process may create a file in a folder.
#[must_use]
pub fn folder_writable(folder: &Path) -> bool {
    crate::paths::probe(folder)
}

/// The current Unix time in seconds.
///
/// The one place the suite reads a clock: `vn-core` is clock-free, so the value is
/// obtained here and passed down. A time before the epoch is reported as `0`.
#[must_use]
pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

/// The current instant in milliseconds since the Unix epoch.
///
/// A log line orders three things that happen in one second by this value; a whole-second
/// clock would give them the same timestamp and a reader no order.
#[must_use]
pub fn now_unix_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}

/// A JSON file with an atomic writer.
///
/// The type parameter is the value, not a schema: a caller that adds a field with
/// `#[serde(default)]` keeps every file that was written before the field existed.
#[derive(Debug, Clone)]
pub struct JsonFile<T> {
    path: PathBuf,
    marker: PhantomData<T>,
}

impl<T> JsonFile<T> {
    /// A handle to the file at `path`. Nothing is read or created yet.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            marker: PhantomData,
        }
    }

    /// The path this handle writes.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl<T> JsonFile<T>
where
    T: Serialize + DeserializeOwned + Default,
{
    /// Read the file, reporting absence and corruption rather than failing.
    ///
    /// A corrupt file yields [`Load::invalid`] with the defaults, so the caller can both
    /// open the window and tell the person what happened.
    #[must_use]
    pub fn load(&self) -> Load<T> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Load::missing(T::default());
            }
            Err(error) => {
                return Load::invalid(
                    format!("{} could not be read: {error}", self.path.display()),
                    T::default(),
                );
            }
        };
        match serde_json::from_str(&text) {
            Ok(value) => Load::loaded(value),
            Err(error) => Load::invalid(
                format!("{} is not valid JSON for this file: {error}", self.path.display()),
                T::default(),
            ),
        }
    }

    /// Read the file only if it is no larger than `max_bytes`.
    ///
    /// A document may be edited by hand, so its size is checked before it is read: a
    /// hundred-megabyte JSON file is refused with a sentence rather than parsed into memory.
    /// The outcome otherwise matches [`JsonFile::load`].
    #[must_use]
    pub fn load_bounded(&self, max_bytes: u64) -> Load<T> {
        match std::fs::metadata(&self.path) {
            Ok(metadata) if metadata.len() > max_bytes => Load::invalid(
                format!(
                    "{} is {} bytes, above the {} byte limit",
                    self.path.display(),
                    metadata.len(),
                    max_bytes
                ),
                T::default(),
            ),
            Ok(_) => self.load(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Load::missing(T::default()),
            Err(error) => Load::invalid(
                format!("{} could not be read: {error}", self.path.display()),
                T::default(),
            ),
        }
    }

    /// Write the value atomically.
    ///
    /// # Errors
    ///
    /// The value cannot be serialised, or the file cannot be replaced.
    pub fn save(&self, value: &T) -> Result<(), StoreError> {
        let text =
            serde_json::to_string_pretty(value).map_err(|error| StoreError::Serialize(error.to_string()))?;
        write_atomic(&self.path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    struct Prefs {
        dark: bool,
        page: String,
    }

    #[test]
    fn a_file_above_the_limit_is_refused_before_it_is_parsed() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("prefs.json");
        std::fs::write(&path, br#"{"dark":true,"page":"a-long-page-name"}"#).expect("write");
        let file = JsonFile::<Prefs>::new(&path);
        let load = file.load_bounded(8);
        assert!(load.is_invalid());
        assert_eq!(load.value, Prefs::default());
        assert!(
            load.warning().is_some_and(|why| why.contains("byte limit")),
            "{:?}",
            load.warning()
        );
    }

    #[test]
    fn a_file_within_the_limit_is_read() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let file = JsonFile::<Prefs>::new(directory.path().join("prefs.json"));
        let prefs = Prefs {
            dark: true,
            page: "ledger".to_owned(),
        };
        file.save(&prefs).expect("save");
        assert!(file.load_bounded(4_096).is_loaded());
        assert_eq!(file.load_bounded(4_096).value, prefs);
    }

    #[test]
    fn a_missing_file_is_the_default() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let file = JsonFile::<Prefs>::new(directory.path().join("prefs.json"));
        let load = file.load();
        assert_eq!(load.value, Prefs::default());
        assert!(!load.is_invalid());
    }

    #[test]
    fn a_value_round_trips() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let file = JsonFile::<Prefs>::new(directory.path().join("prefs.json"));
        let prefs = Prefs {
            dark: true,
            page: "ledger".to_owned(),
        };
        file.save(&prefs).expect("save");
        assert_eq!(file.load().value, prefs);
    }

    #[test]
    fn a_corrupt_file_reports_and_falls_back() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("prefs.json");
        std::fs::write(&path, b"{ this is not json").expect("write");
        let file = JsonFile::<Prefs>::new(&path);
        let load = file.load();
        assert!(load.is_invalid());
        assert_eq!(load.value, Prefs::default());
        assert!(load.warning().is_some());
    }

    #[test]
    fn the_write_leaves_no_temporary_file_behind() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("prefs.json");
        let file = JsonFile::<Prefs>::new(&path);
        file.save(&Prefs::default()).expect("save");
        let leftovers: Vec<_> = std::fs::read_dir(directory.path())
            .expect("read")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn a_permission_failure_is_read_only_and_another_io_failure_is_not() {
        let denied = StoreError::Io {
            path: PathBuf::from("prefs.json"),
            action: "create",
            source: std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        };
        assert!(denied.is_read_only());
        let missing = StoreError::Io {
            path: PathBuf::from("prefs.json"),
            action: "create",
            source: std::io::Error::from(std::io::ErrorKind::NotFound),
        };
        assert!(!missing.is_read_only());
        assert!(!StoreError::NoParent(PathBuf::from("x")).is_read_only());
        assert!(!StoreError::Serialize("nope".to_owned()).is_read_only());
    }
}
