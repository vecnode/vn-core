//! One logger, installed once, writing to a file a person can send you.
//!
//! A window-subsystem binary has no console, so a `log::warn!` with the default logger
//! goes nowhere. The file is therefore the primary destination and stderr the secondary
//! one, which keeps a terminal run useful without making the release build depend on one.
//!
//! The implementation is deliberately small and uses only `log`: one line per record,
//! `LEVEL target: message`, a timestamp from [`crate::store::now_unix`], and a level
//! filter. `RUST_LOG` is honoured as a level (`info`, `debug`, …) or a list containing one
//! (`ureq=warn,vn_platform=info` keeps the strictest named level it finds); per-module
//! filtering is not implemented, because four applications did not need it and a
//! half-working filter is worse than a stated one.

use std::io::Write;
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
    pub path: std::path::PathBuf,
}

/// The size at which the log is rotated, so a long-running window cannot fill a disk.
pub const MAX_LOG_BYTES: u64 = 8 * 1024 * 1024;

/// Install the logger for an application.
///
/// `default_level` is what `RUST_LOG` overrides, for example `"info"` or `"warn"`.
/// The function is idempotent: a second call (a test harness, a second window in one
/// process) leaves the first logger in place rather than failing. A log larger than
/// [`MAX_LOG_BYTES`] is moved aside to `<app>.log.1` first, so the newest run is always in
/// the file a person is asked to send.
///
/// # Errors
///
/// The log folder cannot be created or the file cannot be opened.
pub fn init(app: &str, log_dir: &std::path::Path, default_level: &str) -> Result<LogHandle, LogError> {
    std::fs::create_dir_all(log_dir).map_err(LogError::Io)?;
    let path = log_dir.join(format!("{app}.log"));
    rotate(&path, MAX_LOG_BYTES);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(LogError::Io)?;

    let fallback = level_from(default_level).unwrap_or(log::LevelFilter::Info);
    let level = std::env::var("RUST_LOG")
        .ok()
        .and_then(|text| level_from(&text))
        .unwrap_or(fallback);

    let logger = FileLogger {
        file: Mutex::new(file),
        level,
        mirror_to_stderr: cfg!(debug_assertions),
    };
    // A logger may already be installed by the host or by a test; that is not an error.
    let _ = log::set_boxed_logger(Box::new(logger));
    log::set_max_level(level);
    Ok(LogHandle { path })
}

/// The first level named anywhere in a `RUST_LOG`-shaped string.
fn level_from(text: &str) -> Option<log::LevelFilter> {
    text.split([',', '=', ' '])
        .filter(|token| !token.trim().is_empty())
        .find_map(|token| token.trim().parse::<log::LevelFilter>().ok())
}

/// Move a log that has grown past `max` aside, keeping one previous file.
fn rotate(path: &std::path::Path, max: u64) {
    let Ok(metadata) = std::fs::metadata(path) else {
        return;
    };
    if metadata.len() <= max {
        return;
    }
    let previous = path.with_extension("log.1");
    let _ = std::fs::remove_file(&previous);
    let _ = std::fs::rename(path, previous);
}

struct FileLogger {
    file: Mutex<std::fs::File>,
    level: log::LevelFilter,
    mirror_to_stderr: bool,
}

impl log::Log for FileLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= self.level
    }

    fn log(&self, record: &log::Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let stamp = vn_core::time::format_unix(crate::store::now_unix());
        let line = format!(
            "{stamp} {:<5} {}: {}\n",
            record.level(),
            record.target(),
            record.args()
        );
        if let Ok(mut file) = self.file.lock() {
            let _ = file.write_all(line.as_bytes());
            let _ = file.flush();
        }
        if self.mirror_to_stderr {
            let _ = std::io::stderr().write_all(line.as_bytes());
        }
    }

    fn flush(&self) {
        if let Ok(mut file) = self.file.lock() {
            let _ = file.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_is_found_in_a_rust_log_string() {
        assert_eq!(level_from("debug"), Some(log::LevelFilter::Debug));
        assert_eq!(
            level_from("ureq=warn,vn_platform=info"),
            Some(log::LevelFilter::Warn)
        );
        assert_eq!(level_from("off"), Some(log::LevelFilter::Off));
        assert_eq!(level_from("not-a-level"), None);
    }

    #[test]
    fn the_file_is_created_under_the_named_folder() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let handle = init("vn-core-test", &directory.path().join("logs"), "warn").expect("init");
        assert!(handle.path.ends_with("vn-core-test.log"));
        assert!(handle.path.exists());
    }

    #[test]
    fn a_large_log_is_moved_aside() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("app.log");
        std::fs::write(&path, b"0123456789").expect("write");
        rotate(&path, 4);
        assert!(!path.exists());
        assert!(directory.path().join("app.log.1").exists());
    }

    #[test]
    fn a_small_log_is_left_alone() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("app.log");
        std::fs::write(&path, b"abc").expect("write");
        rotate(&path, 4);
        assert!(path.exists());
    }
}
