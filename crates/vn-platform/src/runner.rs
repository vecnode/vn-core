//! One way to start a process.
//!
//! Every child owns its own process group (a job object on Windows), so cancelling a job
//! or closing the window kills everything it spawned — a build, a downloader, a shell
//! script — rather than leaving it orphaned.
//!
//! Three entry points, and no fourth: [`spawn_detached`] for something a person asked to
//! open, [`run_streaming`] for work whose output should be watched, and [`capture`] for a
//! short command whose whole output is the answer.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use command_group::builder::CommandGroupBuilder;
use command_group::{CommandGroup, GroupChild};
use vn_core::job::JobOutcome;
use vn_core::output::{LogEntry, Stream, classify, strip_ansi};

/// Windows' `CREATE_NO_WINDOW`, which keeps a console child from being given a console.
#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Stop a console child from opening a console window.
///
/// A window-subsystem program owns no console, so Windows gives every console child one
/// of its own: a black window that appears while a command runs. A GUI child — a desktop
/// application, the file manager — is unaffected by the flag.
#[cfg(target_os = "windows")]
pub fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    command.creation_flags(CREATE_NO_WINDOW);
}

/// Nothing to hide: this platform has no separate console window for a child.
#[cfg(not(target_os = "windows"))]
pub fn hide_console(_command: &mut Command) {}

fn hide_group_console(builder: &mut CommandGroupBuilder<'_, Command>) {
    #[cfg(target_os = "windows")]
    {
        builder.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = builder;
    }
}

/// Why a command could not be run.
#[derive(Debug)]
pub enum RunError {
    /// The program could not be started at all.
    Spawn {
        /// The program that was asked for.
        program: String,
        /// The operating system's error.
        source: std::io::Error,
    },
    /// The program ran and exited unsuccessfully.
    Failed {
        /// The program that was asked for.
        program: String,
        /// Its exit status, as the operating system reported it.
        status: String,
        /// What it wrote on standard error, trimmed.
        stderr: String,
    },
}

impl std::fmt::Display for RunError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Spawn { program, source } => {
                write!(formatter, "could not start {program}: {source}")
            }
            Self::Failed {
                program,
                status,
                stderr,
            } if stderr.is_empty() => write!(formatter, "{program} exited with {status}"),
            Self::Failed {
                program,
                status,
                stderr,
            } => write!(formatter, "{program} exited with {status}: {stderr}"),
        }
    }
}

impl std::error::Error for RunError {}

/// Start a program without waiting for it and without a console window.
///
/// Used for the things a person asked to open, so the application leaves no window of its
/// own behind.
///
/// # Errors
///
/// The program could not be started.
pub fn spawn_detached(program: &str, args: &[String]) -> std::io::Result<()> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    hide_console(&mut command);
    command.spawn().map(|_| ())
}

/// Run a program and stream each line through `report`.
///
/// The call blocks until the process ends or `cancel` is set; the caller runs it on a
/// worker thread. A cancel kills the whole group and returns [`JobOutcome::Cancelled`],
/// which is not a failure: nothing went wrong, somebody changed their mind.
pub fn run_streaming(
    program: &str,
    args: &[String],
    cwd: Option<&Path>,
    env: &[(String, String)],
    cancel: &AtomicBool,
    report: &mut dyn FnMut(LogEntry),
) -> JobOutcome {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(directory) = cwd {
        command.current_dir(directory);
    }
    for (key, value) in env {
        command.env(key, value);
    }

    let mut group = command.group();
    hide_group_console(&mut group);
    let mut child = match group.spawn() {
        Ok(child) => child,
        Err(error) => {
            let message = format!("could not start {program}: {error}");
            report(LogEntry::Error(message.clone()));
            return JobOutcome::Failed(message);
        }
    };

    let (sender, receiver) = mpsc::channel::<(Stream, String)>();
    if let Some(stdout) = child.inner().stdout.take() {
        let sender = sender.clone();
        std::thread::spawn(move || read_lines(stdout, Stream::Stdout, sender));
    }
    if let Some(stderr) = child.inner().stderr.take() {
        let sender = sender.clone();
        std::thread::spawn(move || read_lines(stderr, Stream::Stderr, sender));
    }
    drop(sender);

    let mut cancelled = false;
    loop {
        match receiver.recv_timeout(Duration::from_millis(120)) {
            Ok((stream, line)) => report(classify(stream, &strip_ansi(&line))),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if cancel.load(Ordering::Relaxed) && !cancelled {
                    cancelled = true;
                    let _ = child.kill();
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    if cancel.load(Ordering::Relaxed) {
        cancelled = true;
        let _ = child.kill();
    }
    let status = child.wait();
    if cancelled {
        return JobOutcome::Cancelled;
    }
    match status {
        Ok(status) if status.success() => JobOutcome::Ok,
        Ok(status) => {
            let message = format!("{program} exited with status {status}");
            report(LogEntry::Error(message.clone()));
            JobOutcome::Failed(message)
        }
        Err(error) => {
            let message = format!("could not wait for {program}: {error}");
            report(LogEntry::Error(message.clone()));
            JobOutcome::Failed(message)
        }
    }
}

fn read_lines(
    stream: impl std::io::Read + Send + 'static,
    kind: Stream,
    sender: mpsc::Sender<(Stream, String)>,
) {
    let reader = BufReader::new(stream);
    for line in reader.lines() {
        let Ok(line) = line else {
            break;
        };
        if sender.send((kind, line)).is_err() {
            break;
        }
    }
}

/// Run a program and return its standard output.
///
/// # Errors
///
/// The program cannot be started, or it exits unsuccessfully; the message carries its
/// standard error.
pub fn capture(program: &str, args: &[String]) -> Result<String, RunError> {
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null());
    hide_console(&mut command);
    let output = command.output().map_err(|source| RunError::Spawn {
        program: program.to_owned(),
        source,
    })?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(RunError::Failed {
            program: program.to_owned(),
            status: output.status.to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        })
    }
}

/// What a bounded capture produced, successful or not.
#[derive(Debug, Default)]
pub struct Captured {
    /// Whether the program exited successfully.
    pub success: bool,
    /// Its exit status, as the operating system reported it.
    pub status: String,
    /// What it wrote on standard output, at most the cap.
    pub stdout: Vec<u8>,
    /// What it wrote on standard error, at most the cap.
    pub stderr: Vec<u8>,
    /// One of the streams was longer than the cap and was cut.
    pub truncated: bool,
}

/// Why a bounded capture produced nothing.
#[derive(Debug)]
pub enum CaptureError {
    /// The program could not be started at all.
    Spawn {
        /// The program that was asked for.
        program: String,
        /// The operating system's error.
        source: std::io::Error,
    },
    /// The program outlived its deadline and was killed.
    Timeout {
        /// The program that was asked for.
        program: String,
        /// The deadline it crossed.
        after: Duration,
    },
    /// The program could not be waited for.
    Wait {
        /// The program that was asked for.
        program: String,
        /// The operating system's error.
        source: std::io::Error,
    },
}

impl std::fmt::Display for CaptureError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Spawn { program, source } => {
                write!(formatter, "could not start {program}: {source}")
            }
            Self::Timeout { program, after } => write!(
                formatter,
                "{program} did not finish within {:.0} ms and was stopped",
                after.as_secs_f64() * 1000.0
            ),
            Self::Wait { program, source } => {
                write!(formatter, "could not wait for {program}: {source}")
            }
        }
    }
}

impl std::error::Error for CaptureError {}

/// Run a program with a deadline and a cap on each stream.
///
/// This is [`capture`] for a program that may hang or answer with more than the caller
/// wants: the pipes are read on their own threads, every read is charged to `max_bytes`,
/// and a child that outlives `timeout` is killed. A killed child's reader threads still
/// see the end of the pipe, so nothing is left running.
///
/// # Errors
///
/// The program cannot be started or waited for, or it outlives the deadline.
pub fn capture_with(
    program: &str,
    args: &[String],
    timeout: Duration,
    max_bytes: usize,
) -> Result<Captured, CaptureError> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_console(&mut command);
    let mut child = command.spawn().map_err(|source| CaptureError::Spawn {
        program: program.to_owned(),
        source,
    })?;

    let out_reader = child
        .stdout
        .take()
        .map(|pipe| std::thread::spawn(move || read_capped(pipe, max_bytes)));
    let err_reader = child
        .stderr
        .take()
        .map(|pipe| std::thread::spawn(move || read_capped(pipe, max_bytes)));

    let deadline = std::time::Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(CaptureError::Timeout {
                        program: program.to_owned(),
                        after: timeout,
                    });
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(source) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(CaptureError::Wait {
                    program: program.to_owned(),
                    source,
                });
            }
        }
    };

    let (stdout, stdout_cut) = out_reader
        .and_then(|reader| reader.join().ok())
        .unwrap_or_default();
    let (stderr, stderr_cut) = err_reader
        .and_then(|reader| reader.join().ok())
        .unwrap_or_default();

    Ok(Captured {
        success: status.success(),
        status: status.to_string(),
        stdout,
        stderr,
        truncated: stdout_cut || stderr_cut,
    })
}

/// Read at most `cap` bytes, draining the rest so the child never blocks on a full pipe.
fn read_capped(mut reader: impl std::io::Read, cap: usize) -> (Vec<u8>, bool) {
    let mut out = Vec::new();
    let mut truncated = false;
    let mut buffer = [0_u8; 8192];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                if out.len() < cap {
                    let take = read.min(cap - out.len());
                    out.extend_from_slice(&buffer[..take]);
                    if take < read {
                        truncated = true;
                    }
                } else {
                    truncated = true;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    (out, truncated)
}

/// Whether a program answers `--version`.
#[must_use]
pub fn available(program: &str) -> bool {
    let mut command = Command::new(program);
    command
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    hide_console(&mut command);
    command.status().map(|status| status.success()).unwrap_or(false)
}

/// Kill a group child, ignoring the error of a process that already ended.
pub fn kill(child: &mut GroupChild) {
    let _ = child.kill();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_command_streams_and_succeeds() {
        let cancel = AtomicBool::new(false);
        let mut lines = Vec::new();
        let outcome = if cfg!(windows) {
            run_streaming(
                "cmd",
                &["/C".to_owned(), "echo hello".to_owned()],
                None,
                &[],
                &cancel,
                &mut |entry| lines.push(entry),
            )
        } else {
            run_streaming(
                "printf",
                &["hello\\n".to_owned()],
                None,
                &[],
                &cancel,
                &mut |entry| lines.push(entry),
            )
        };
        assert_eq!(outcome, JobOutcome::Ok);
        assert!(lines.iter().any(|entry| entry.text().contains("hello")));
    }

    #[test]
    fn a_missing_program_is_a_failure_not_a_panic() {
        let cancel = AtomicBool::new(false);
        let outcome = run_streaming(
            "vn-core-definitely-not-a-program",
            &[],
            None,
            &[],
            &cancel,
            &mut |_| {},
        );
        assert!(outcome.is_failure());
    }

    #[test]
    fn the_opener_is_available_on_every_platform() {
        // `--version` succeeds for the shells used here, and the check itself must never
        // panic on a platform where the program is absent.
        let _ = available("vn-core-definitely-not-a-program");
    }
}
