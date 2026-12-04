//! One window per data folder, and a way to raise it.
//!
//! The lock is an advisory exclusive lock on `window.lock`, held for the life of the
//! process and released by the operating system when the handle closes — including when
//! the process is killed, which a lock *file* cannot promise.
//!
//! A second launch cannot draw the first window: it is a different process. So the
//! protocol is a file: the second launch writes `window.wake` and exits, and the window
//! that holds the lock checks for it once a frame and brings itself to the front. The
//! same mechanism carries `window.stop`, which is how `--replace` asks the running copy
//! to step aside before trying the lock again.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use fs4::fs_std::FileExt;

const LOCK_FILE: &str = "window.lock";
const WAKE_FILE: &str = "window.wake";
const STOP_FILE: &str = "window.stop";

/// The lock a running window holds.
#[derive(Debug)]
pub struct InstanceGuard {
    file: File,
    path: PathBuf,
    data_dir: PathBuf,
    pid: u32,
}

/// Why a window could not take the lock.
#[derive(Debug)]
pub enum LockError {
    /// Another window holds it.
    Held,
    /// The data folder could not be created or the lock file opened.
    Io(std::io::Error),
}

impl std::fmt::Display for LockError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Held => formatter.write_str("another window is already open for this data folder"),
            Self::Io(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for LockError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Held => None,
        }
    }
}

impl InstanceGuard {
    /// Take the lock, or say that it is held.
    ///
    /// # Errors
    ///
    /// [`LockError::Held`] when another window holds it, [`LockError::Io`] when the folder
    /// cannot be created or the lock file cannot be opened.
    pub fn acquire(data_dir: &Path) -> Result<Self, LockError> {
        fs::create_dir_all(data_dir).map_err(LockError::Io)?;
        let path = data_dir.join(LOCK_FILE);
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&path)
            .map_err(LockError::Io)?;
        // `try_lock_exclusive` reports "held" as `Ok(false)`, not as an error: treating a
        // refused lock as success is exactly the bug that lets two windows open.
        match file.try_lock_exclusive() {
            Ok(true) => {}
            Ok(false) => return Err(LockError::Held),
            Err(error) => return Err(LockError::Io(error)),
        }
        let mut file = file;
        let _ = file.set_len(0);
        let pid = std::process::id();
        let _ = writeln!(file, "{pid}");
        Ok(Self {
            file,
            path,
            data_dir: data_dir.to_path_buf(),
            pid,
        })
    }

    /// The lock file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The data folder the lock belongs to.
    #[must_use]
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// The process id the lock file records.
    ///
    /// Held on the guard rather than re-read from the file: an exclusive lock denies a
    /// second handle the read, so a second launch cannot learn the pid — it only needs to
    /// write the wake flag, which is not locked.
    #[must_use]
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Whether another launch asked this window to come forward, clearing the request.
    #[must_use]
    pub fn take_wake(&self) -> bool {
        take_wake(&self.data_dir)
    }

    /// Whether another launch asked this window to close, clearing the request.
    #[must_use]
    pub fn take_stop(&self) -> bool {
        take_stop(&self.data_dir)
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        let _ = FileExt::unlock(&self.file);
        let _ = fs::remove_file(&self.path);
    }
}

/// Ask the running window to come forward.
///
/// # Errors
///
/// The data folder cannot be written.
pub fn request_wake(data_dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(data_dir)?;
    fs::write(data_dir.join(WAKE_FILE), b"1")
}

/// Ask the running window to close.
///
/// # Errors
///
/// The data folder cannot be written.
pub fn request_stop(data_dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(data_dir)?;
    fs::write(data_dir.join(STOP_FILE), b"1")
}

/// Whether a wake was requested, clearing the request.
#[must_use]
pub fn take_wake(data_dir: &Path) -> bool {
    take(&data_dir.join(WAKE_FILE))
}

/// Whether a stop was requested, clearing the request.
#[must_use]
pub fn take_stop(data_dir: &Path) -> bool {
    take(&data_dir.join(STOP_FILE))
}

/// Whether a wake is pending, without clearing it.
#[must_use]
pub fn wake_pending(data_dir: &Path) -> bool {
    data_dir.join(WAKE_FILE).exists()
}

fn take(path: &Path) -> bool {
    if path.exists() {
        let _ = fs::remove_file(path);
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_guard_is_refused_and_the_first_is_not() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let first = InstanceGuard::acquire(directory.path()).expect("first lock");
        assert!(matches!(
            InstanceGuard::acquire(directory.path()),
            Err(LockError::Held)
        ));
        drop(first);
        assert!(InstanceGuard::acquire(directory.path()).is_ok());
    }

    #[test]
    fn a_wake_is_a_one_shot() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        request_wake(directory.path()).expect("request");
        assert!(wake_pending(directory.path()));
        assert!(take_wake(directory.path()));
        assert!(!take_wake(directory.path()));
    }

    #[test]
    fn a_stop_is_a_one_shot() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        request_stop(directory.path()).expect("request");
        assert!(take_stop(directory.path()));
        assert!(!take_stop(directory.path()));
    }

    #[test]
    fn the_guard_knows_its_own_pid() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let guard = InstanceGuard::acquire(directory.path()).expect("lock");
        assert_eq!(guard.pid(), std::process::id());
        assert!(directory.path().join("window.lock").exists());
        drop(guard);
    }
}
