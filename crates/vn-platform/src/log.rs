//! One logger, installed once, writing to a file a person can send you.
//!
//! A window-subsystem binary has no console, so a `log::warn!` with the default logger
//! goes nowhere. The file is therefore the primary destination and stderr the secondary
//! one, which keeps a terminal run useful without making the release build depend on one.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Why the logger could not be installed.
#[derive(Debug)]
pub enum LogError {
    /// The log folder could not be created or the file opened.
    Io(std::io::Error),
}

impl std::fmt::Display for LogError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "could not open the log file: {error}"),
        }
    }
}

impl std::error::Error for LogError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
        }
    }
}

/// Where the log went, so a window can say it.
#[derive(Debug, Clone)]
pub struct LogHandle {
    /// The file being appended to.
    pub path: PathBuf,
}

/// Install the logger for an application.
///
/// `default_level` is what `RUST_LOG` overrides, for example `"info"` or `"warn"`.
/// The function is idempotent: a second call (a test harness, a second window in one
/// process) leaves the first logger in place rather than failing.
///
/// # Errors
///
/// The log folder cannot be created or the file cannot be opened.
pub fn init(app: &str, log_dir: &Path, default_level: &str) -> Result<LogHandle, LogError> {
    std::fs::create_dir_all(log_dir).map_err(LogError::Io)?;
    let path = log_dir.join(format!("{app}.log"));
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(LogError::Io)?;

    let writer = Tee {
        file: Mutex::new(file),
        mirror_to_stderr: cfg!(debug_assertions),
    };

    let mut builder =
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(default_level));
    builder
        .target(env_logger::Target::Pipe(Box::new(writer)))
        .format_timestamp_millis()
        .format_target(true);
    // A logger may already be installed by the host or by a test; that is not an error.
    let _ = builder.try_init();
    Ok(LogHandle { path })
}

/// A writer that appends to the file and, in a development build, echoes to stderr.
struct Tee {
    file: Mutex<std::fs::File>,
    mirror_to_stderr: bool,
}

impl Write for Tee {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        if let Ok(mut file) = self.file.lock() {
            file.write_all(buffer)?;
        }
        if self.mirror_to_stderr {
            let _ = std::io::stderr().write_all(buffer);
        }
        Ok(buffer.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        if let Ok(mut file) = self.file.lock() {
            file.flush()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_created_under_the_named_folder() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let handle = init("vn-core-test", &directory.path().join("logs"), "warn").expect("init");
        assert!(handle.path.ends_with("vn-core-test.log"));
        assert!(handle.path.exists());
    }
}
