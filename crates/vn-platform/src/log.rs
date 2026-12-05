//! One logger, installed once, writing a file a person can send you — and follow.
//!
//! A window-subsystem binary has no console, so a `log::warn!` with the default logger
//! goes nowhere. The file is therefore the primary destination and stderr the secondary
//! one, which keeps a terminal run useful without making the release build depend on one.
//!
//! The writer is a **thread with a bounded queue**, not a mutex around a file. A record is
//! formatted on the caller's thread and handed over with `try_send`; when the queue is
//! full the record is dropped and counted, never waited for. That is the contract a frame
//! needs: `log::info!` from a paint pass cannot block on a disk, and a writer that falls
//! behind says so instead of stalling the window. [`LogHandle::dropped`] is the count.
//!
//! What the file holds is one line per record:
//!
//! ```text
//! 2026-12-05T10:43:14.123Z INFO  vn_net::http: GET https://example.invalid
//! ```
//!
//! or, with [`LogConfig::json`], one JSON object per line. Both are read back by
//! [`tail`], which returns only the bytes that are new and names a truncated or rotated
//! file rather than replaying it. The parser and the filter are in [`vn_core::log`], pure
//! and shared with the window; this module owns the file, the thread and the clock.
//!
//! `RUST_LOG` is honoured with per-module directives: `info,vn_net::http=debug` sets the
//! default and raises one module. A directive that cannot be parsed is reported through
//! `vn_core::Problems` and skipped by the filter; it is not silently discarded.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Once, OnceLock};
use std::time::Duration;

use vn_core::log::{Filter, Level, Record};

/// Why the logger could not be installed.
#[derive(Debug)]
pub enum LogError {
    /// The log folder could not be created or the file opened.
    Io(std::io::Error),
    /// Another logger was installed in this process first.
    ///
    /// A process has one `log` sink. The suite installs it in `main`, before anything
    /// else; a second install is a programming mistake rather than a race to hide.
    AlreadyInstalled,
}

impl std::fmt::Display for LogError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "could not open the log file: {error}"),
            Self::AlreadyInstalled => formatter.write_str("a logger is already installed"),
        }
    }
}

impl std::error::Error for LogError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::AlreadyInstalled => None,
        }
    }
}

/// The size at which the log is rotated, so a long-running window cannot fill a disk.
pub const MAX_LOG_BYTES: u64 = 8 * 1024 * 1024;

/// How many records may wait for the writer before the queue drops them.
pub const CHANNEL_CAPACITY: usize = 4_096;

/// The longest message kept, in characters. A log is not a place to dump a document.
pub const MAX_MESSAGE_CHARS: usize = 4_096;

/// How the logger writes.
#[derive(Debug, Clone)]
pub struct LogConfig {
    /// The default level, after `RUST_LOG` and `directives` have had their say.
    pub level: log::LevelFilter,
    /// Per-module rules: `vn_net::http=debug,vn_platform=info`.
    pub directives: String,
    /// One JSON object per line instead of the text format.
    pub json: bool,
    /// Rotate when the file reaches this many bytes.
    pub max_bytes: u64,
    /// How many rotated files to keep, newest first. Zero removes the old one.
    pub keep: usize,
    /// Echo each line to stderr. On in development, off in a release window.
    pub mirror_stderr: bool,
}

impl Default for LogConfig {
    fn default() -> Self {
        Self {
            level: log::LevelFilter::Info,
            directives: String::new(),
            json: false,
            max_bytes: MAX_LOG_BYTES,
            keep: 3,
            mirror_stderr: cfg!(debug_assertions),
        }
    }
}

impl LogConfig {
    /// A configuration at one level with the suite's defaults for everything else.
    #[must_use]
    pub fn at(level: log::LevelFilter) -> Self {
        Self {
            level,
            ..Self::default()
        }
    }

    /// Add a per-module directive string.
    #[must_use]
    pub fn with_directives(mut self, directives: impl Into<String>) -> Self {
        self.directives = directives.into();
        self
    }

    /// Write JSONL.
    #[must_use]
    pub fn json(mut self) -> Self {
        self.json = true;
        self
    }
}

/// Where the log went, and the live stream of what it is writing.
///
/// The first install in a process owns the receiver; a later `init` returns a handle that
/// names the same file and counter but has no stream, because a process has one log. The
/// handle is `Drop`ped by the application at exit: that is what stops the writer and
/// flushes the last line.
#[derive(Debug)]
pub struct LogHandle {
    /// The file being appended to.
    pub path: PathBuf,
    dropped: Arc<AtomicU64>,
    receiver: Option<Receiver<Record>>,
    stop: Option<SyncSender<Message>>,
    writer: Option<std::thread::JoinHandle<()>>,
}

impl LogHandle {
    /// Take up to `max` records that have not been read yet.
    ///
    /// This is `try_recv` in a loop: it never waits, and a window calls it once per
    /// frame. The receiver belongs to this handle, so two callers cannot each see half
    /// the stream; share the handle or the snapshot instead.
    pub fn drain(&mut self, max: usize) -> Vec<Record> {
        let Some(receiver) = &self.receiver else {
            return Vec::new();
        };
        let mut records = Vec::new();
        while records.len() < max {
            match receiver.try_recv() {
                Ok(record) => records.push(record),
                Err(_) => break,
            }
        }
        records
    }

    /// How many records were dropped because the writer could not keep up.
    #[must_use]
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Wait for the writer to flush what it has, up to two seconds.
    ///
    /// Returns `false` when the writer is gone or busy; a caller that is about to crash
    /// should not hang on a log.
    pub fn flush(&self) -> bool {
        let (done, wait) = mpsc::sync_channel(1);
        let Some(stop) = &self.stop else {
            return false;
        };
        if stop.send(Message::Flush(done)).is_err() {
            return false;
        }
        wait.recv_timeout(Duration::from_secs(2)).is_ok()
    }

    /// Whether this handle owns the stream (the first install in the process).
    #[must_use]
    pub fn is_live(&self) -> bool {
        self.receiver.is_some()
    }
}

impl Drop for LogHandle {
    fn drop(&mut self) {
        // The application is leaving. Stop the writer after the records already queued
        // (the channel is FIFO), then join it so the file is closed before a test's
        // temporary directory is removed.
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(Message::Stop);
        }
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

/// One thing sent to the writer.
enum Message {
    Record(Record),
    Flush(SyncSender<()>),
    Stop,
}

/// The `log` facade over the channel.
struct ChannelLogger {
    sender: SyncSender<Message>,
    filter: Filter,
    dropped: Arc<AtomicU64>,
    off: bool,
}

impl log::Log for ChannelLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        if self.off {
            return false;
        }
        self.filter.enabled(metadata.target(), level_of(metadata.level()))
    }

    fn log(&self, record: &log::Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let mut message = record.args().to_string();
        if message.chars().count() > MAX_MESSAGE_CHARS {
            message = vn_core::elide(&message, MAX_MESSAGE_CHARS).into_owned();
        }
        let mut entry = Record::new(
            crate::store::now_unix_millis(),
            level_of(record.level()),
            record.target(),
            message,
        );
        if let (Some(file), Some(line)) = (record.file(), record.line()) {
            entry = entry.at(file, line);
        }
        match self.sender.try_send(Message::Record(entry)) {
            Ok(()) => {}
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    fn flush(&self) {
        let (done, wait) = mpsc::sync_channel(1);
        if self.sender.try_send(Message::Flush(done)).is_ok() {
            let _ = wait.recv_timeout(Duration::from_secs(2));
        }
    }
}

/// The first install in this process, so a second one can answer truthfully.
static INSTALLED: OnceLock<(PathBuf, Arc<AtomicU64>)> = OnceLock::new();

/// Install the logger for an application.
///
/// `default_level` is what `RUST_LOG` overrides, for example `"info"` or `"warn"`. The
/// function is idempotent: a second call leaves the first logger in place and returns a
/// handle naming the file it is writing. A log larger than [`MAX_LOG_BYTES`] is moved
/// aside before the file is opened, so the newest run is always in the file a person is
/// asked to send.
///
/// # Errors
///
/// The log folder cannot be created, the file cannot be opened, or another logger was
/// installed before this call.
pub fn init(app: &str, log_dir: &Path, default_level: &str) -> Result<LogHandle, LogError> {
    let level = level_from(default_level).unwrap_or(log::LevelFilter::Info);
    let mut config = LogConfig::at(level);
    if let Ok(text) = std::env::var("RUST_LOG") {
        config.directives = text;
    }
    init_with(app, log_dir, config)
}

/// Install a logger with a full configuration.
///
/// # Errors
///
/// The same as [`init`].
pub fn init_with(app: &str, log_dir: &Path, config: LogConfig) -> Result<LogHandle, LogError> {
    if let Some((path, dropped)) = INSTALLED.get() {
        return Ok(LogHandle {
            path: path.clone(),
            dropped: Arc::clone(dropped),
            receiver: None,
            stop: None,
            writer: None,
        });
    }

    let (logger, handle) = build(app, log_dir, config.clone())?;
    log::set_boxed_logger(logger).map_err(|_| LogError::AlreadyInstalled)?;
    log::set_max_level(max_filter(&config));
    install_panic_hook();
    let _ = INSTALLED.set((handle.path.clone(), Arc::clone(&handle.dropped)));
    Ok(handle)
}

/// Create the file, start the writer and build the facade over it.
fn build(app: &str, log_dir: &Path, config: LogConfig) -> Result<(Box<dyn log::Log>, LogHandle), LogError> {
    std::fs::create_dir_all(log_dir).map_err(LogError::Io)?;
    let path = log_dir.join(format!("{app}.log"));
    rotate(&path, config.max_bytes, config.keep);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(LogError::Io)?;

    let (filter, problems) = Filter::parse(&config.directives, level_of_filter(config.level));
    for problem in problems.iter() {
        // The logger is not installed yet, so a record would be lost. The filter's own
        // caller reads `Problems`; here the honest move is to write the note to stderr,
        // which is the one destination that exists before the log does.
        let _ = writeln!(std::io::stderr(), "log: {}", problem.sentence);
    }
    let off = max_filter(&config) == log::LevelFilter::Off;
    let dropped = Arc::new(AtomicU64::new(0));
    let (sender, receiver) = mpsc::sync_channel::<Message>(CHANNEL_CAPACITY);
    // A second, bounded queue carries the same records to the window. It is separate from
    // the writer's queue on purpose: a window that stops reading must not stop the file,
    // and the file is the record that survives the window.
    let (live, live_receiver) = mpsc::sync_channel::<Record>(CHANNEL_CAPACITY);
    let logger = ChannelLogger {
        sender: sender.clone(),
        filter,
        dropped: Arc::clone(&dropped),
        off,
    };

    let writer = std::thread::Builder::new()
        .name(format!("{app}-log"))
        .spawn({
            let path = path.clone();
            let config = config.clone();
            move || write_loop(&path, file, receiver, live, &config)
        })
        .map_err(LogError::Io)?;

    Ok((
        Box::new(logger),
        LogHandle {
            path,
            dropped,
            receiver: Some(live_receiver),
            stop: Some(sender),
            writer: Some(writer),
        },
    ))
}

/// The writer thread: drain the queue, write one batch, flush, rotate when told to.
fn write_loop(
    path: &Path,
    mut file: std::fs::File,
    receiver: Receiver<Message>,
    live: SyncSender<Record>,
    config: &LogConfig,
) {
    let mut bytes = file.metadata().map(|metadata| metadata.len()).unwrap_or(0);
    let mut batch = String::new();
    loop {
        let Ok(first) = receiver.recv() else {
            break;
        };
        let mut stop = false;
        let mut flush = None;
        batch.clear();
        match first {
            Message::Stop => break,
            Message::Flush(done) => flush = Some(done),
            Message::Record(record) => {
                let _ = live.try_send(record.clone());
                batch.push_str(&render(&record, config.json));
            }
        }
        if flush.is_none() && !stop {
            for _ in 0..255 {
                match receiver.try_recv() {
                    Ok(Message::Record(record)) => {
                        let _ = live.try_send(record.clone());
                        batch.push_str(&render(&record, config.json));
                    }
                    Ok(Message::Flush(done)) => {
                        flush = Some(done);
                        break;
                    }
                    Ok(Message::Stop) => {
                        stop = true;
                        break;
                    }
                    Err(_) => break,
                }
            }
        }
        if !batch.is_empty() {
            if file.write_all(batch.as_bytes()).is_err() {
                break;
            }
            bytes = bytes.saturating_add(batch.len() as u64);
            let _ = file.flush();
        }
        if config.mirror_stderr && !batch.is_empty() {
            let _ = std::io::stderr().write_all(batch.as_bytes());
        }
        if let Some(done) = flush {
            let _ = file.flush();
            let _ = done.send(());
        }
        if config.max_bytes > 0 && bytes >= config.max_bytes {
            // Closing the handle first is what makes the rename legal on Windows; a
            // rotated file that is still open is a file that cannot be moved.
            let _ = file.flush();
            drop(file);
            rotate(path, config.max_bytes, config.keep);
            let Ok(reopened) = std::fs::OpenOptions::new().create(true).append(true).open(path) else {
                break;
            };
            file = reopened;
            bytes = 0;
        }
        if stop {
            break;
        }
    }
}

/// One record as the file holds it.
fn render(record: &Record, json: bool) -> String {
    if json {
        format!("{}\n", json_line(record))
    } else {
        format!("{record}\n")
    }
}

/// One JSONL record. The field names are the contract `tail` reads back.
fn json_line(record: &Record) -> String {
    serde_json::json!({
        "time_unix_ms": record.time_unix_ms,
        "time": record.timestamp(),
        "level": record.level.as_str(),
        "target": record.target,
        "message": record.message,
        "file": record.file,
        "line": record.line,
    })
    .to_string()
}

/// Move a log that has grown past `max` aside, keeping `keep` previous files.
fn rotate(path: &Path, max: u64, keep: usize) {
    let Ok(metadata) = std::fs::metadata(path) else {
        return;
    };
    if metadata.len() <= max || max == 0 {
        return;
    }
    if keep == 0 {
        let _ = std::fs::remove_file(path);
        return;
    }
    let rotated = |index: usize| -> PathBuf {
        let mut name = path.as_os_str().to_owned();
        name.push(format!(".{index}"));
        PathBuf::from(name)
    };
    let _ = std::fs::remove_file(rotated(keep));
    for index in (1..keep).rev() {
        let _ = std::fs::rename(rotated(index), rotated(index + 1));
    }
    let _ = std::fs::rename(path, rotated(1));
}

/// A chunk of a log file that has not been read before.
#[derive(Debug, Clone)]
pub struct Tail {
    /// The complete lines read, in order.
    pub records: Vec<Record>,
    /// Where the next read should start.
    pub offset: u64,
    /// The file is shorter than the caller's offset: it was truncated or rotated.
    pub reset: bool,
}

/// Read what is new in a log file, from `offset`.
///
/// Only complete lines are returned; the offset is left at the last newline, so a line
/// that is still being written is read on the next call instead of half-parsed. A file
/// shorter than `offset` was truncated or rotated: `reset` is `true` and the read starts
/// at the beginning.
///
/// `max_bytes` bounds one call. A single line longer than it is not read at all; a caller
/// that expects one raises the budget rather than receiving half a record.
///
/// # Errors
///
/// The file cannot be opened or read.
pub fn tail(path: &Path, offset: u64, max_bytes: usize) -> Result<Tail, LogError> {
    let mut file = std::fs::File::open(path).map_err(LogError::Io)?;
    let length = file.metadata().map_err(LogError::Io)?.len();
    let reset = offset > length;
    let start = if reset { 0 } else { offset };
    if max_bytes == 0 || start == length {
        return Ok(Tail {
            records: Vec::new(),
            offset: start,
            reset,
        });
    }
    file.seek(SeekFrom::Start(start)).map_err(LogError::Io)?;
    let mut bytes = Vec::new();
    file.take(max_bytes as u64)
        .read_to_end(&mut bytes)
        .map_err(LogError::Io)?;
    let Some(last) = bytes.iter().rposition(|byte| *byte == b'\n') else {
        return Ok(Tail {
            records: Vec::new(),
            offset: start,
            reset,
        });
    };
    let consumed = &bytes[..=last];
    let mut records = Vec::new();
    for line in consumed.split(|byte| *byte == b'\n') {
        if line.is_empty() {
            continue;
        }
        let Ok(line) = std::str::from_utf8(line) else {
            continue;
        };
        let record = if line.starts_with('{') {
            parse_json_line(line)
        } else {
            vn_core::log::parse_line(line).map(vn_core::log::Line::to_record)
        };
        if let Some(record) = record {
            records.push(record);
        }
    }
    Ok(Tail {
        records,
        offset: start + consumed.len() as u64,
        reset,
    })
}

/// Read one JSONL record back.
fn parse_json_line(line: &str) -> Option<Record> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    let time = value.get("time_unix_ms")?.as_i64()?;
    let level = Level::parse(value.get("level")?.as_str()?)?;
    let target = value.get("target")?.as_str()?;
    let message = value.get("message")?.as_str()?;
    let mut record = Record::new(time, level, target, message);
    if let (Some(file), Some(line)) = (
        value.get("file").and_then(|file| file.as_str()),
        value.get("line").and_then(|line| line.as_u64()),
    ) {
        record = record.at(file, u32::try_from(line).unwrap_or(u32::MAX));
    }
    Some(record)
}

/// The first level named anywhere in a `RUST_LOG`-shaped string.
fn level_from(text: &str) -> Option<log::LevelFilter> {
    text.split([',', '=', ' '])
        .filter(|token| !token.trim().is_empty())
        .find_map(|token| token.trim().parse::<log::LevelFilter>().ok())
}

/// The facade's level as the vocabulary's.
fn level_of(level: log::Level) -> Level {
    match level {
        log::Level::Error => Level::Error,
        log::Level::Warn => Level::Warn,
        log::Level::Info => Level::Info,
        log::Level::Debug => Level::Debug,
        log::Level::Trace => Level::Trace,
    }
}

/// The filter's level as the vocabulary's. `Off` has no vocabulary variant; the caller
/// treats it as the quietest level and turns the logger off separately.
fn level_of_filter(level: log::LevelFilter) -> Level {
    match level {
        log::LevelFilter::Off | log::LevelFilter::Error => Level::Error,
        log::LevelFilter::Warn => Level::Warn,
        log::LevelFilter::Info => Level::Info,
        log::LevelFilter::Debug => Level::Debug,
        log::LevelFilter::Trace => Level::Trace,
    }
}

/// The most verbose level the filter allows, for the facade's own global check.
fn max_filter(config: &LogConfig) -> log::LevelFilter {
    if config.level == log::LevelFilter::Off && config.directives.is_empty() {
        return log::LevelFilter::Off;
    }
    let (filter, _) = Filter::parse(&config.directives, level_of_filter(config.level));
    match filter.max_level() {
        Level::Error => log::LevelFilter::Error,
        Level::Warn => log::LevelFilter::Warn,
        Level::Info => log::LevelFilter::Info,
        Level::Debug => log::LevelFilter::Debug,
        Level::Trace => log::LevelFilter::Trace,
    }
}

/// Write one `ERROR` line for a panic, then let the previous hook speak.
fn install_panic_hook() {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let message = info
                .payload()
                .downcast_ref::<&str>()
                .map(|text| (*text).to_owned())
                .or_else(|| info.payload().downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic with no message".to_owned());
            match info.location() {
                Some(location) => log::error!(
                    target: "panic",
                    "{message} ({}:{})",
                    location.file(),
                    location.line()
                ),
                None => log::error!(target: "panic", "{message}"),
            }
            previous(info);
        }));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use log::Log;

    fn record(message: &str) -> Record {
        Record::new(1_766_000_000_123, Level::Info, "vn_test", message)
    }

    fn log_with(logger: &dyn log::Log, target: &str, message: &str) {
        logger.log(
            &log::Record::builder()
                .args(format_args!("{message}"))
                .level(log::Level::Info)
                .target(target)
                .build(),
        );
    }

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
    fn a_level_reaches_the_writer_and_the_file() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let (logger, mut handle) = build(
            "vn-core-test",
            &directory.path().join("logs"),
            LogConfig::at(log::LevelFilter::Info),
        )
        .expect("build");
        log_with(&*logger, "vn_test", "hello");
        drop(logger);
        // One record may still be in the queue when the sender drops; the handle's drop
        // orders the stop after it, and `flush` waits for the writer.
        assert!(handle.flush());
        let records = handle.drain(10);
        assert_eq!(records.len(), 1, "the live stream saw the record");
        let tail = tail(&handle.path, 0, 1_000_000).expect("tail");
        assert_eq!(tail.records.len(), 1);
        assert!(tail.records[0].message.contains("hello"));
        assert!(tail.records[0].target.contains("vn_test"));
    }

    #[test]
    fn a_full_channel_drops_and_counts_instead_of_waiting() {
        // A receiver this logger does not own: every send is disconnected, which is the
        // same branch a full queue takes. The point is that `log` returns and counts.
        let (sender, receiver) = mpsc::sync_channel(1);
        drop(receiver);
        let logger = ChannelLogger {
            sender,
            filter: Filter::new(Level::Info),
            dropped: Arc::new(AtomicU64::new(0)),
            off: false,
        };
        log_with(&logger, "vn_test", "lost");
        assert_eq!(logger.dropped.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_directive_silences_one_module_and_not_its_neighbour() {
        let (sender, _receiver) = mpsc::sync_channel(1);
        let logger = ChannelLogger {
            sender,
            filter: Filter::parse("info,vn_quiet=error", Level::Info).0,
            dropped: Arc::new(AtomicU64::new(0)),
            off: false,
        };
        assert!(logger.enabled(&metadata("vn_test")));
        assert!(!logger.enabled(&metadata("vn_quiet")));
        assert!(!logger.enabled(&metadata("vn_quiet::inner")));
        assert!(logger.enabled(&metadata("vn_quietly")));
    }

    fn metadata(target: &str) -> log::Metadata<'_> {
        log::MetadataBuilder::new()
            .level(log::Level::Info)
            .target(target)
            .build()
    }

    #[test]
    fn a_json_record_round_trips_through_tail() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let (logger, handle) = build(
            "vn-core-json",
            &directory.path().join("logs"),
            LogConfig::at(log::LevelFilter::Info).json(),
        )
        .expect("build");
        log_with(&*logger, "vn_net::http", "GET /x: ok");
        drop(logger);
        assert!(handle.flush());
        let tail = tail(&handle.path, 0, 1_000_000).expect("tail");
        assert_eq!(tail.records.len(), 1);
        assert_eq!(tail.records[0].target, "vn_net::http");
        assert_eq!(tail.records[0].message, "GET /x: ok");
        assert!(tail.records[0].time_unix_ms > 0);
    }

    #[test]
    fn a_tail_reads_only_what_is_new() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("app.log");
        std::fs::write(&path, format!("{}\n", record("one"))).expect("write");
        let first = tail(&path, 0, 1_000_000).expect("tail");
        assert_eq!(first.records.len(), 1);
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .and_then(|mut file| writeln!(file, "{}", record("two")))
            .expect("append");
        let second = tail(&path, first.offset, 1_000_000).expect("tail");
        assert_eq!(second.records.len(), 1);
        assert_eq!(second.records[0].message, "two");
        let third = tail(&path, second.offset, 1_000_000).expect("tail");
        assert!(third.records.is_empty());
    }

    #[test]
    fn a_shorter_file_is_reported_as_reset() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("app.log");
        std::fs::write(&path, format!("{}\n", record("one"))).expect("write");
        let read = tail(&path, 10_000, 1_000_000).expect("tail");
        assert!(read.reset, "the caller's offset is past the end");
        assert_eq!(read.offset, std::fs::metadata(&path).expect("metadata").len());
        assert_eq!(read.records.len(), 1);
    }

    #[test]
    fn a_partial_line_is_left_for_the_next_read() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("app.log");
        let full = format!("{}\n", record("one"));
        std::fs::write(&path, &full[..full.len() - 3]).expect("write");
        let read = tail(&path, 0, 1_000_000).expect("tail");
        assert!(read.records.is_empty(), "an unfinished line is not a record");
        assert_eq!(read.offset, 0);
    }

    #[test]
    fn a_small_log_is_left_alone() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("app.log");
        std::fs::write(&path, b"abc").expect("write");
        rotate(&path, 4, 3);
        assert!(path.exists());
    }

    #[test]
    fn a_large_log_is_moved_aside_and_kept() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("app.log");
        std::fs::write(&path, b"0123456789").expect("write");
        rotate(&path, 4, 3);
        assert!(!path.exists());
        assert!(directory.path().join("app.log.1").exists());
    }
}
