//! Docker as data: what may be asked, and what the answer means.
//!
//! This crate is deliberately *not* a Docker manager. It is the vocabulary an application
//! uses to ask the CLI a small, safe set of questions and to read the answer:
//!
//! - **identifiers are validated on construction** — a container id is 12–64 hex
//!   characters or a name of letters, digits, `_`, `.` and `-`; an image reference may not
//!   begin with `-`, which is the one character that turns a value into a flag;
//! - **every operation is an argv**, never a shell string, so a container name cannot
//!   become a second command;
//! - **the surface is closed**: `ps`, `inspect`, `logs`, `stats`, `version`, `info`, and
//!   one-object changes (`start`, `stop`, `restart`, `rm`, `rmi`). There is no `run`,
//!   `exec`, `cp`, `system prune`, `volume rm` or `network rm`, because those are either
//!   bulk operations or capability decisions the application owns;
//! - **the parsers are total**: `docker ps --format json` is one object per line and
//!   `docker inspect` is an array, and a missing field becomes a default or an error, never
//!   a panic.
//!
//! The crate does no I/O and holds no state, so it is tested with a string and executed by
//! `vn_platform::docker`, which is the only part that needs a machine.
//!
//! # The honest limit
//!
//! On Linux, access to Docker is root-equivalent: a member of the `docker` group can mount
//! the host filesystem into a container. No client library can make that safe, and this
//! one does not try; an application that offers Docker says so in its own security page.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use std::fmt;

use serde_json::Value;

/// The program every [`Command`] is an argument for.
pub const BINARY: &str = "docker";

/// A container id or name, validated on construction.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ContainerId(String);

impl ContainerId {
    /// Validate an id or a name.
    ///
    /// # Errors
    ///
    /// The value is empty, longer than a name may be, or contains a character a name
    /// cannot carry — including a leading `-`, which Docker would read as a flag.
    pub fn parse(value: &str) -> Result<Self, DockerError> {
        if is_hex_id(value) || is_container_name(value) {
            Ok(Self(value.to_owned()))
        } else {
            Err(DockerError::InvalidIdentifier {
                value: value.to_owned(),
                why: "a container id is 12–64 hex characters, or a name of letters, digits, '_', '.' and '-'",
            })
        }
    }

    /// The value, as it will be passed on the command line.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ContainerId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// An image reference, validated on construction.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ImageId(String);

impl ImageId {
    /// Validate an image reference (`name`, `name:tag`, `registry:5000/name@sha256:…`).
    ///
    /// # Errors
    ///
    /// The value is empty, too long, begins with `-`, or contains whitespace or a character
    /// an image reference cannot carry.
    pub fn parse(value: &str) -> Result<Self, DockerError> {
        let valid = !value.is_empty()
            && value.len() <= 255
            && !value.starts_with('-')
            && value.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'/' | b':' | b'@' | b'-')
            });
        if valid {
            Ok(Self(value.to_owned()))
        } else {
            Err(DockerError::InvalidIdentifier {
                value: value.to_owned(),
                why: "an image is a name, tag and digest; it may not begin with '-' or carry whitespace",
            })
        }
    }

    /// The value, as it will be passed on the command line.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ImageId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

fn is_hex_id(value: &str) -> bool {
    (12..=64).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn is_container_name(value: &str) -> bool {
    let bytes = value.as_bytes();
    (1..=64).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
}

/// The state of a container, as the CLI reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Running and healthy enough to run.
    Running,
    /// Running, but suspended.
    Paused,
    /// In the process of restarting.
    Restarting,
    /// Created and never started.
    Created,
    /// Stopped, with the exit code the process returned.
    Exited(i32),
    /// Removed or otherwise unusable.
    Dead,
    /// A state this reader does not know.
    Unknown,
}

impl State {
    /// Whether the container is using resources now.
    #[must_use]
    pub fn is_running(self) -> bool {
        matches!(self, Self::Running | Self::Paused | Self::Restarting)
    }

    /// A one-word label, for a row.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Restarting => "restarting",
            Self::Created => "created",
            Self::Exited(_) => "exited",
            Self::Dead => "dead",
            Self::Unknown => "unknown",
        }
    }
}

/// One published or exposed port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Port {
    /// The host address the port is bound to, when it is published.
    pub host_ip: Option<String>,
    /// The host port, when it is published.
    pub host_port: Option<u16>,
    /// The port inside the container.
    pub container_port: u16,
    /// `tcp` or `udp`.
    pub protocol: String,
}

/// One container, as a listing or an inspection describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Container {
    /// The full id.
    pub id: String,
    /// The name, without the leading `/` an inspection reports.
    pub name: String,
    /// The image it was started from.
    pub image: String,
    /// Its state.
    pub state: State,
    /// The human-readable status line (`Up 2 hours`, `Exited (1) 3 minutes ago`).
    pub status: String,
    /// The ports it publishes or exposes.
    pub ports: Vec<Port>,
}

/// One question for the Docker CLI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// List containers, running or all.
    Ps {
        /// Include stopped containers.
        all: bool,
    },
    /// Inspect one container.
    Inspect(ContainerId),
    /// The last `lines` lines of one container's log.
    Logs {
        /// The container.
        id: ContainerId,
        /// How many lines from the end (Docker's `--tail`).
        lines: u16,
    },
    /// One statistics sample, not a stream.
    Stats(ContainerId),
    /// The client and daemon versions.
    Version,
    /// Daemon information: storage, memory, plugins.
    Info,
    /// Start a stopped container.
    Start(ContainerId),
    /// Stop a running container, giving it a grace period.
    Stop {
        /// The container.
        id: ContainerId,
        /// Seconds to wait before the process is killed.
        timeout_seconds: u16,
    },
    /// Restart a container.
    Restart(ContainerId),
    /// Remove a stopped container.
    RemoveContainer(ContainerId),
    /// Remove an image.
    RemoveImage(ImageId),
}

impl Command {
    /// The arguments after the `docker` program itself.
    ///
    /// Every element is one argument: there is no shell, so a name with a space (which
    /// validation refuses) could not become two arguments even if it existed.
    #[must_use]
    pub fn argv(&self) -> Vec<String> {
        let mut argv: Vec<String> = Vec::new();
        match self {
            Self::Ps { all } => {
                argv.push("ps".to_owned());
                if *all {
                    argv.push("--all".to_owned());
                }
                argv.push("--format".to_owned());
                argv.push("json".to_owned());
            }
            Self::Inspect(id) => {
                argv.push("inspect".to_owned());
                argv.push(id.as_str().to_owned());
            }
            Self::Logs { id, lines } => {
                argv.extend(["logs".to_owned(), "--tail".to_owned(), lines.to_string()]);
                argv.push(id.as_str().to_owned());
            }
            Self::Stats(id) => {
                argv.extend([
                    "stats".to_owned(),
                    "--no-stream".to_owned(),
                    "--format".to_owned(),
                    "json".to_owned(),
                ]);
                argv.push(id.as_str().to_owned());
            }
            Self::Version => {
                argv.extend(["version".to_owned(), "--format".to_owned(), "json".to_owned()]);
            }
            Self::Info => {
                argv.extend(["info".to_owned(), "--format".to_owned(), "json".to_owned()]);
            }
            Self::Start(id) => {
                argv.extend(["start".to_owned(), id.as_str().to_owned()]);
            }
            Self::Stop { id, timeout_seconds } => {
                argv.extend([
                    "stop".to_owned(),
                    "--time".to_owned(),
                    timeout_seconds.to_string(),
                ]);
                argv.push(id.as_str().to_owned());
            }
            Self::Restart(id) => {
                argv.extend(["restart".to_owned(), id.as_str().to_owned()]);
            }
            Self::RemoveContainer(id) => {
                argv.extend(["rm".to_owned(), id.as_str().to_owned()]);
            }
            Self::RemoveImage(id) => {
                argv.extend(["rmi".to_owned(), id.as_str().to_owned()]);
            }
        }
        argv
    }

    /// Whether the command changes the machine, for a caller that confirms first.
    #[must_use]
    pub fn changes(&self) -> bool {
        matches!(
            self,
            Self::Start(_)
                | Self::Stop { .. }
                | Self::Restart(_)
                | Self::RemoveContainer(_)
                | Self::RemoveImage(_)
        )
    }
}

/// Why a value or an answer was not usable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DockerError {
    /// A value did not pass validation.
    InvalidIdentifier {
        /// What was given.
        value: String,
        /// Why it was refused.
        why: &'static str,
    },
    /// The CLI's answer is not the JSON it promised.
    Json {
        /// What the parser said.
        message: String,
    },
    /// A listing was empty or the answer had no container.
    Empty,
}

impl fmt::Display for DockerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidIdentifier { value, why } => {
                write!(formatter, "{value:?} is not a valid identifier: {why}")
            }
            Self::Json { message } => write!(formatter, "the answer is not readable JSON: {message}"),
            Self::Empty => formatter.write_str("the answer has no container"),
        }
    }
}

impl std::error::Error for DockerError {}

/// Read `docker ps --format json`: one object per line.
///
/// A line that is not an object is an error naming what was expected; an empty answer is
/// an empty list, because a machine with no containers is not a failure.
///
/// # Errors
///
/// A line is not JSON, or an object has no id.
pub fn parse_ps(text: &str) -> Result<Vec<Container>, DockerError> {
    let mut containers = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let value: Value = serde_json::from_str(line).map_err(|error| DockerError::Json {
            message: error.to_string(),
        })?;
        containers.push(container_from_ps(&value)?);
    }
    Ok(containers)
}

fn container_from_ps(value: &Value) -> Result<Container, DockerError> {
    let Some(id) = string_field(value, "ID").or_else(|| string_field(value, "Id")) else {
        return Err(DockerError::Json {
            message: "a listing line has no ID".to_owned(),
        });
    };
    let name = string_field(value, "Names")
        .unwrap_or_default()
        .split(',')
        .next()
        .unwrap_or_default()
        .trim_start_matches('/')
        .to_owned();
    let state_text = string_field(value, "State").unwrap_or_default();
    let status = string_field(value, "Status").unwrap_or_default().to_owned();
    Ok(Container {
        id: id.to_owned(),
        name,
        image: string_field(value, "Image").unwrap_or_default().to_owned(),
        state: state_from(state_text, exit_code(&status), None),
        status,
        ports: parse_ports(string_field(value, "Ports").unwrap_or_default()),
    })
}

/// Read `docker inspect`: an array with one object.
///
/// # Errors
///
/// The text is not JSON, the array is empty, or the first object has no id.
pub fn parse_inspect(text: &str) -> Result<Container, DockerError> {
    let value: Value = serde_json::from_str(text).map_err(|error| DockerError::Json {
        message: error.to_string(),
    })?;
    let Some(first) = value.as_array().and_then(|items| items.first()) else {
        return Err(DockerError::Empty);
    };
    let Some(id) = string_field(first, "Id") else {
        return Err(DockerError::Json {
            message: "the inspected object has no Id".to_owned(),
        });
    };
    let state = first.get("State");
    let status = state
        .and_then(|state| string_field(state, "Status"))
        .unwrap_or_default()
        .to_owned();
    let exit = state
        .and_then(|state| state.get("ExitCode"))
        .and_then(Value::as_i64)
        .and_then(|code| i32::try_from(code).ok());
    let running = state
        .and_then(|state| state.get("Running"))
        .and_then(Value::as_bool);
    Ok(Container {
        id: id.to_owned(),
        name: string_field(first, "Name")
            .unwrap_or_default()
            .trim_start_matches('/')
            .to_owned(),
        image: first
            .pointer("/Config/Image")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        state: state_from(&status, exit, running),
        status,
        ports: inspect_ports(first),
    })
}

fn string_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn state_from(status: &str, exit_code: Option<i32>, running: Option<bool>) -> State {
    match status.to_ascii_lowercase().as_str() {
        "running" => State::Running,
        "paused" => State::Paused,
        "restarting" => State::Restarting,
        "created" => State::Created,
        "dead" => State::Dead,
        "exited" => State::Exited(exit_code.unwrap_or(0)),
        _ if running == Some(true) => State::Running,
        _ => State::Unknown,
    }
}

/// `Exited (1) 3 minutes ago` → `Some(1)`.
fn exit_code(status: &str) -> Option<i32> {
    let start = status.find('(')? + 1;
    let end = status[start..].find(')')? + start;
    status[start..end].trim().parse().ok()
}

/// `0.0.0.0:8080->80/tcp, :::8080->80/tcp, 443/tcp`.
fn parse_ports(text: &str) -> Vec<Port> {
    text.split(',')
        .filter_map(|entry| parse_port_entry(entry.trim()))
        .collect()
}

fn parse_port_entry(entry: &str) -> Option<Port> {
    if entry.is_empty() {
        return None;
    }
    let (host, container) = match entry.split_once("->") {
        Some((host, container)) => (Some(host), container),
        None => (None, entry),
    };
    let (port, protocol) = container.split_once('/')?;
    let container_port: u16 = port.parse().ok()?;
    let (host_ip, host_port) = match host {
        Some(host) if host.starts_with('[') => {
            let (ip, port) = host.strip_prefix('[')?.split_once("]:")?;
            (Some(ip.to_owned()), port.parse().ok())
        }
        Some(host) => match host.rsplit_once(':') {
            Some((ip, port)) => ((!ip.is_empty()).then(|| ip.to_owned()), port.parse().ok()),
            None => (None, host.parse().ok()),
        },
        None => (None, None),
    };
    Some(Port {
        host_ip,
        host_port,
        container_port,
        protocol: protocol.to_owned(),
    })
}

fn inspect_ports(value: &Value) -> Vec<Port> {
    let Some(map) = value.pointer("/NetworkSettings/Ports").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut ports = Vec::new();
    for (key, bindings) in map {
        let Some((port, protocol)) = key.split_once('/') else {
            continue;
        };
        let Ok(container_port) = port.parse::<u16>() else {
            continue;
        };
        match bindings.as_array() {
            Some(bindings) if !bindings.is_empty() => {
                for binding in bindings {
                    let host_ip = binding.get("HostIp").and_then(Value::as_str).unwrap_or_default();
                    ports.push(Port {
                        host_ip: (!host_ip.is_empty()).then(|| host_ip.to_owned()),
                        host_port: binding
                            .get("HostPort")
                            .and_then(Value::as_str)
                            .and_then(|port| port.parse().ok()),
                        container_port,
                        protocol: protocol.to_owned(),
                    });
                }
            }
            // Exposed but not published: there is no host side to report.
            _ => ports.push(Port {
                host_ip: None,
                host_port: None,
                container_port,
                protocol: protocol.to_owned(),
            }),
        }
    }
    ports
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(value: &str) -> ContainerId {
        ContainerId::parse(value).expect("a valid id")
    }

    #[test]
    fn an_id_or_name_is_validated_once() {
        assert_eq!(id("a1b2c3d4e5f6").as_str(), "a1b2c3d4e5f6");
        assert_eq!(id("web").as_str(), "web");
        assert_eq!(id("web_1.old").as_str(), "web_1.old");
        assert!(ContainerId::parse("-v").is_err());
        assert!(ContainerId::parse("../etc").is_err());
        assert!(ContainerId::parse("a b").is_err());
        assert!(ContainerId::parse("").is_err());
        assert!(ContainerId::parse(&"a".repeat(65)).is_err());
    }

    #[test]
    fn an_image_reference_cannot_become_a_flag() {
        assert!(ImageId::parse("nginx:1.27").is_ok());
        assert!(ImageId::parse("ghcr.io/org/app@sha256:abc").is_ok());
        assert!(ImageId::parse("registry:5000/app:tag").is_ok());
        assert!(ImageId::parse("-v").is_err());
        assert!(ImageId::parse("a b").is_err());
        assert!(ImageId::parse("").is_err());
    }

    #[test]
    fn every_command_is_an_argv() {
        assert_eq!(Command::Ps { all: false }.argv(), ["ps", "--format", "json"]);
        assert_eq!(
            Command::Ps { all: true }.argv(),
            ["ps", "--all", "--format", "json"]
        );
        assert_eq!(Command::Inspect(id("web")).argv(), ["inspect", "web"]);
        assert_eq!(
            Command::Logs {
                id: id("web"),
                lines: 50
            }
            .argv(),
            ["logs", "--tail", "50", "web"]
        );
        assert_eq!(
            Command::Stop {
                id: id("web"),
                timeout_seconds: 10
            }
            .argv(),
            ["stop", "--time", "10", "web"]
        );
        assert_eq!(
            Command::RemoveImage(ImageId::parse("nginx:1.27").expect("valid")).argv(),
            ["rmi", "nginx:1.27"]
        );
    }

    #[test]
    fn only_the_changing_commands_say_so() {
        assert!(!Command::Ps { all: true }.changes());
        assert!(!Command::Version.changes());
        assert!(
            Command::Stop {
                id: id("web"),
                timeout_seconds: 10
            }
            .changes()
        );
        assert!(Command::RemoveContainer(id("web")).changes());
    }

    #[test]
    fn a_ps_line_becomes_a_container() {
        let line = r#"{"ID":"a1b2c3d4e5f6","Names":"web","Image":"nginx:latest","State":"running","Status":"Up 2 hours","Ports":"0.0.0.0:8080->80/tcp, :::8080->80/tcp, 443/tcp"}"#;
        let containers = parse_ps(line).expect("a listing");
        let container = &containers[0];
        assert_eq!(container.id, "a1b2c3d4e5f6");
        assert_eq!(container.name, "web");
        assert_eq!(container.image, "nginx:latest");
        assert_eq!(container.state, State::Running);
        assert_eq!(container.ports.len(), 3);
        assert_eq!(container.ports[0].host_port, Some(8080));
        assert_eq!(container.ports[0].container_port, 80);
        assert_eq!(container.ports[2].host_port, None);
        assert_eq!(container.ports[2].container_port, 443);
    }

    #[test]
    fn an_exited_container_carries_its_code() {
        let line = r#"{"ID":"a1b2c3d4e5f6","Names":"job","Image":"tool","State":"exited","Status":"Exited (137) 3 minutes ago","Ports":""}"#;
        let containers = parse_ps(line).expect("a listing");
        assert_eq!(containers[0].state, State::Exited(137));
    }

    #[test]
    fn an_empty_listing_is_an_empty_list() {
        assert!(parse_ps("").expect("no containers").is_empty());
        assert!(parse_ps("  \n\n").expect("no containers").is_empty());
    }

    #[test]
    fn a_listing_line_that_is_not_json_is_an_error() {
        assert!(matches!(parse_ps("not json"), Err(DockerError::Json { .. })));
    }

    #[test]
    fn an_inspection_becomes_a_container_with_its_ports() {
        let text = r#"[{"Id":"a1b2c3d4e5f6","Name":"/web","Config":{"Image":"nginx:1.27"},"State":{"Status":"running","Running":true,"ExitCode":0},"NetworkSettings":{"Ports":{"80/tcp":[{"HostIp":"0.0.0.0","HostPort":"8080"}],"443/tcp":null}}}]"#;
        let container = parse_inspect(text).expect("an inspection");
        assert_eq!(container.name, "web");
        assert_eq!(container.image, "nginx:1.27");
        assert_eq!(container.state, State::Running);
        assert_eq!(container.ports.len(), 2);
        assert_eq!(container.ports[0].host_port, Some(8080));
        assert_eq!(container.ports[1].host_port, None);
    }

    #[test]
    fn an_empty_inspection_is_refused() {
        assert_eq!(parse_inspect("[]"), Err(DockerError::Empty));
    }
}
