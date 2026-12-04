//! The Docker CLI, run through the one process runner.
//!
//! `vn-docker` decides *what* may be asked and reads the answer; this module is the
//! executor. It never uses a shell, never elevates, and gives every call a deadline and a
//! cap, because the CLI can hang on an unresponsive daemon and `inspect` can answer with
//! more than a window wants to draw.
//!
//! A permission error becomes a sentence, not a retry with `sudo`: on Linux, Docker access
//! is root-equivalent, and an application that silently elevated would be making a
//! security decision on the person's behalf.

use std::time::Duration;

use vn_docker::{Command, Container, ContainerId, DockerError as ModelError};

/// The default output cap for one call.
pub const MAX_OUTPUT_BYTES: usize = 1024 * 1024;

/// The default deadline for one call.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);

/// What one call may spend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// How long the CLI may take before it is stopped.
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

/// What a successful call printed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    /// Standard output, as text.
    pub stdout: String,
    /// Standard error, as text. Usually empty on success.
    pub stderr: String,
}

/// Why a call produced no usable answer.
#[derive(Debug)]
pub enum DockerError {
    /// The identifier or the answer was not readable; see [`vn_docker::DockerError`].
    Invalid(ModelError),
    /// The `docker` program could not be started, or could not be waited for.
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
    /// The CLI exited unsuccessfully.
    Failed {
        /// Its exit status.
        status: String,
        /// What it wrote on standard error.
        stderr: String,
    },
    /// Docker refused the account.
    Denied {
        /// What the CLI said.
        message: String,
    },
    /// The output was longer than the cap and was cut.
    TooLarge {
        /// The cap.
        limit: usize,
    },
}

impl From<ModelError> for DockerError {
    fn from(error: ModelError) -> Self {
        Self::Invalid(error)
    }
}

impl std::fmt::Display for DockerError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(error) => write!(formatter, "{error}"),
            Self::Unavailable { program, message } => write!(
                formatter,
                "could not run {program}: {message} — is Docker installed and on PATH?"
            ),
            Self::Timeout { after } => write!(
                formatter,
                "Docker did not answer within {:.0} s and the call was stopped",
                after.as_secs_f64()
            ),
            Self::Failed { status, stderr } if stderr.is_empty() => {
                write!(formatter, "Docker exited with {status}")
            }
            Self::Failed { status, stderr } => {
                write!(formatter, "Docker exited with {status}: {stderr}")
            }
            Self::Denied { message } => write!(
                formatter,
                "Docker refused this account: {message}. On Linux the account must be in \
                 the docker group; this program does not elevate"
            ),
            Self::TooLarge { limit } => {
                write!(formatter, "Docker's answer was longer than {limit} bytes")
            }
        }
    }
}

impl std::error::Error for DockerError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Invalid(error) => Some(error),
            Self::Unavailable { .. }
            | Self::Timeout { .. }
            | Self::Failed { .. }
            | Self::Denied { .. }
            | Self::TooLarge { .. } => None,
        }
    }
}

/// Run one command as `docker`.
///
/// # Errors
///
/// Docker cannot be started, times out, refuses the account, answers with more than the
/// cap, exits unsuccessfully, or prints something the model cannot read.
pub fn run(command: &Command, options: &Options) -> Result<Output, DockerError> {
    run_with(vn_docker::BINARY, command, options)
}

/// Run one command as a specific program, for a test or a wrapped Docker.
///
/// # Errors
///
/// As [`run`].
pub fn run_with(program: &str, command: &Command, options: &Options) -> Result<Output, DockerError> {
    let args = command.argv();
    let captured =
        crate::runner::capture_with(program, &args, options.timeout, options.max_bytes).map_err(|error| {
            match error {
                crate::runner::CaptureError::Spawn { program, source } => DockerError::Unavailable {
                    program,
                    message: source.to_string(),
                },
                crate::runner::CaptureError::Timeout { after, .. } => DockerError::Timeout { after },
                crate::runner::CaptureError::Wait { program, source } => DockerError::Unavailable {
                    program,
                    message: source.to_string(),
                },
            }
        })?;

    if captured.truncated {
        return Err(DockerError::TooLarge {
            limit: options.max_bytes,
        });
    }
    let stdout = String::from_utf8_lossy(&captured.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&captured.stderr).into_owned();
    if !captured.success {
        let lower = stderr.to_ascii_lowercase();
        if lower.contains("permission denied") || lower.contains("access is denied") {
            return Err(DockerError::Denied {
                message: stderr.trim().to_owned(),
            });
        }
        return Err(DockerError::Failed {
            status: captured.status,
            stderr: stderr.trim().to_owned(),
        });
    }
    Ok(Output { stdout, stderr })
}

/// List containers, running and stopped.
///
/// # Errors
///
/// As [`run`], or the listing is not the JSON it promised.
pub fn list(options: &Options) -> Result<Vec<Container>, DockerError> {
    let output = run(&Command::Ps { all: true }, options)?;
    vn_docker::parse_ps(&output.stdout).map_err(DockerError::Invalid)
}

/// Inspect one container.
///
/// # Errors
///
/// As [`run`], or the answer is not a container.
pub fn inspect(id: &ContainerId, options: &Options) -> Result<Container, DockerError> {
    let output = run(&Command::Inspect(id.clone()), options)?;
    vn_docker::parse_inspect(&output.stdout).map_err(DockerError::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vn_docker::Command;

    /// A fake `docker` for this test: a shell script that ignores its arguments.
    #[cfg(unix)]
    fn fake(body: &str) -> (tempfile::TempDir, String) {
        use std::os::unix::fs::PermissionsExt;

        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("docker");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write the fake");
        let mut permissions = std::fs::metadata(&path).expect("metadata").permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&path, permissions).expect("make it executable");
        (directory, path.to_string_lossy().into_owned())
    }

    /// Run the fake, retrying the one race a test can meet on Linux: a sibling test forks
    /// while the script's file descriptor is still open, and the kernel reports
    /// `ETXTBSY` until that short-lived child execs and the close-on-exec flag fires.
    #[cfg(unix)]
    fn run_fake(binary: &str, command: &Command, options: &Options) -> Result<Output, DockerError> {
        for _ in 0..20 {
            match run_with(binary, command, options) {
                Err(DockerError::Unavailable { message, .. }) if message.contains("Text file busy") => {
                    std::thread::sleep(Duration::from_millis(25));
                }
                other => return other,
            }
        }
        run_with(binary, command, options)
    }

    #[test]
    fn a_missing_program_is_an_unavailable_error() {
        let error = run_with(
            "vn-docker-definitely-not-a-program",
            &Command::Ps { all: false },
            &Options::default(),
        )
        .expect_err("a refusal");
        assert!(matches!(error, DockerError::Unavailable { .. }), "{error:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_listing_is_parsed_through_the_executor() {
        let (_directory, binary) = fake(
            r#"echo '{"ID":"a1b2c3d4e5f6","Names":"web","Image":"nginx","State":"running","Status":"Up","Ports":""}'"#,
        );
        let output = run_fake(&binary, &Command::Ps { all: false }, &Options::default()).expect("an answer");
        let containers = vn_docker::parse_ps(&output.stdout).expect("a listing");
        assert_eq!(containers[0].name, "web");
        assert_eq!(containers[0].state, vn_docker::State::Running);
    }

    #[cfg(unix)]
    #[test]
    fn a_nonzero_exit_is_a_failure_with_its_stderr() {
        let (_directory, binary) = fake("echo boom >&2; exit 3");
        let error = run_fake(&binary, &Command::Version, &Options::default()).expect_err("a refusal");
        match error {
            DockerError::Failed { stderr, .. } => assert!(stderr.contains("boom"), "{stderr}"),
            other => panic!("unexpected: {other}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_permission_error_becomes_a_sentence_not_a_retry() {
        let (_directory, binary) =
            fake("echo 'permission denied while trying to connect to the daemon' >&2; exit 1");
        let error = run_fake(&binary, &Command::Version, &Options::default()).expect_err("a refusal");
        assert!(matches!(error, DockerError::Denied { .. }), "{error:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_slow_command_is_stopped_at_the_deadline() {
        use std::time::Instant;

        let (_directory, binary) = fake("sleep 5");
        let options = Options {
            timeout: Duration::from_millis(150),
            ..Options::default()
        };
        let started = Instant::now();
        let error = run_fake(&binary, &Command::Version, &options).expect_err("a refusal");
        assert!(matches!(error, DockerError::Timeout { .. }), "{error:?}");
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[cfg(unix)]
    #[test]
    fn a_flood_is_cut_at_the_cap() {
        let (_directory, binary) =
            fake("i=0; while [ $i -lt 2000 ]; do printf 'xxxxxxxxxx'; i=$((i+1)); done");
        let options = Options {
            max_bytes: 64,
            ..Options::default()
        };
        let error = run_fake(&binary, &Command::Version, &options).expect_err("a refusal");
        assert!(matches!(error, DockerError::TooLarge { limit: 64 }), "{error:?}");
    }
}
