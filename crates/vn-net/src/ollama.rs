//! A local Ollama server, as a small typed client.
//!
//! Ollama listens on loopback and speaks JSON; this module is the suite's one client for
//! it, so the launcher, the assistant and any future application ask the same questions
//! and agree about what a model is. It is **not** a chat UI, an agent, or a streaming
//! protocol: [`Client::chat`] and [`Client::generate`] are one request and one answer, and
//! a streaming caller is a later addition rather than a different interpretation of the
//! API.
//!
//! Everything here is plain Rust over [`crate::http`]; there is no SDK and no C library.

use serde::{Deserialize, Serialize};

use crate::http::{Client as Http, HttpError};

/// Where a locally installed Ollama listens unless it says otherwise.
pub const DEFAULT_BASE: &str = "http://127.0.0.1:11434";

/// One model the server has on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// The tag the person types, for example `qwen2.5:7b`.
    pub name: String,
    /// Its size in bytes.
    pub size: u64,
    /// The digest the server recorded.
    pub digest: String,
    /// When it was last modified, as the server's ISO string.
    pub modified_at: Option<String>,
    /// The parameter count, when the server knows it.
    pub parameter_size: Option<String>,
}

/// Who wrote a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// The system prompt.
    System,
    /// The person.
    User,
    /// The model.
    Assistant,
}

/// One turn of a conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// Who wrote it.
    pub role: Role,
    /// What it says.
    pub content: String,
}

impl Message {
    /// A message from the person.
    #[must_use]
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            content: content.into(),
        }
    }

    /// A message from the model.
    #[must_use]
    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: Role::Assistant,
            content: content.into(),
        }
    }

    /// A system instruction.
    #[must_use]
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: Role::System,
            content: content.into(),
        }
    }
}

/// The answer to one chat request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatReply {
    /// The model that answered.
    pub model: String,
    /// The text.
    pub content: String,
    /// Whether the server finished the answer.
    pub done: bool,
}

/// The answer to one completion request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerateReply {
    /// The model that answered.
    pub model: String,
    /// The text.
    pub response: String,
    /// Whether the server finished the answer.
    pub done: bool,
}

/// One line of a model pull.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullProgress {
    /// What the server says it is doing: `pulling manifest`, `downloading`, `success`.
    pub status: String,
    /// Bytes received, when the line is a progress line.
    pub completed: Option<u64>,
    /// The model's total size, when the line is a progress line.
    pub total: Option<u64>,
}

impl PullProgress {
    /// The whole percent, when both numbers are known and the total is not zero.
    #[must_use]
    pub fn percent(&self) -> Option<u32> {
        let total = self.total.filter(|total| *total > 0)?;
        let completed = self.completed?;
        Some(u32::try_from(completed.saturating_mul(100) / total).unwrap_or(100))
    }

    /// Whether the server says the pull finished.
    #[must_use]
    pub fn is_done(&self) -> bool {
        self.status.eq_ignore_ascii_case("success")
    }
}

/// Why a request to the model server failed.
#[derive(Debug)]
pub enum OllamaError {
    /// The transport failed.
    Http(HttpError),
    /// The server answered with a status outside 2xx.
    Status {
        /// The endpoint.
        endpoint: String,
        /// The status.
        status: u16,
    },
    /// The answer was not the shape expected.
    Parse(String),
}

impl std::fmt::Display for OllamaError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Http(error) => write!(formatter, "{error}"),
            Self::Status { endpoint, status } => {
                write!(formatter, "{endpoint}: the model server answered {status}")
            }
            Self::Parse(message) => write!(formatter, "the model server's answer is not readable: {message}"),
        }
    }
}

impl std::error::Error for OllamaError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Http(error) => Some(error),
            Self::Status { .. } | Self::Parse(_) => None,
        }
    }
}

/// A client for one Ollama server.
#[derive(Debug, Clone)]
pub struct Client {
    http: Http,
    base: String,
}

impl Client {
    /// A client for the server at `base`, without a trailing slash.
    #[must_use]
    pub fn new(base: impl Into<String>) -> Self {
        let mut base = base.into();
        while base.ends_with('/') {
            base.pop();
        }
        Self {
            http: Http::patient(format!("vn-core/{}", env!("CARGO_PKG_VERSION"))),
            base,
        }
    }

    /// A client for the default loopback server.
    #[must_use]
    pub fn local() -> Self {
        Self::new(DEFAULT_BASE)
    }

    /// The server this client talks to.
    #[must_use]
    pub fn base(&self) -> &str {
        &self.base
    }

    /// The models on disk.
    ///
    /// # Errors
    ///
    /// The server is unreachable, answers with an error, or the answer is not readable.
    pub fn models(&self) -> Result<Vec<Model>, OllamaError> {
        let url = format!("{}/api/tags", self.base);
        let reply = self.http.get(&url).map_err(OllamaError::Http)?;
        if !reply.is_success() {
            return Err(OllamaError::Status {
                endpoint: url,
                status: reply.status,
            });
        }
        parse_models(&reply.body).map_err(OllamaError::Parse)
    }

    /// The server's version, which is also the cheapest liveness check.
    ///
    /// # Errors
    ///
    /// The server is unreachable, answers with an error, or the answer is not readable.
    pub fn version(&self) -> Result<String, OllamaError> {
        let url = format!("{}/api/version", self.base);
        let reply = self.http.get(&url).map_err(OllamaError::Http)?;
        if !reply.is_success() {
            return Err(OllamaError::Status {
                endpoint: url,
                status: reply.status,
            });
        }
        let wire: WireVersion =
            serde_json::from_str(&reply.body).map_err(|error| OllamaError::Parse(error.to_string()))?;
        Ok(wire.version)
    }

    /// Whether the server answers at all.
    #[must_use]
    pub fn is_up(&self) -> bool {
        self.version().is_ok()
    }

    /// Whether a model reports the tools capability.
    ///
    /// `/api/show` is the only endpoint that answers this, so it is asked once per model
    /// when a picker is built rather than once per chat turn.
    ///
    /// # Errors
    ///
    /// The server is unreachable, answers with an error, or the answer is not readable.
    pub fn supports_tools(&self, model: &str) -> Result<bool, OllamaError> {
        let url = format!("{}/api/show", self.base);
        let body = serde_json::json!({ "model": model }).to_string();
        let reply = self.http.post_json(&url, &body).map_err(OllamaError::Http)?;
        if !reply.is_success() {
            return Err(OllamaError::Status {
                endpoint: url,
                status: reply.status,
            });
        }
        let wire: WireShow =
            serde_json::from_str(&reply.body).map_err(|error| OllamaError::Parse(error.to_string()))?;
        Ok(wire.capabilities.iter().any(|capability| capability == "tools"))
    }

    /// Download a model, reporting one event per line the server sends.
    ///
    /// `/api/pull` answers NDJSON for as long as it has something to say: a status line, a
    /// progress line with `completed` and `total`, and finally a success line. The callback
    /// sees every line as a [`PullProgress`]; a caller that shows one message per whole
    /// percent does the de-duplication, because that is a presentation decision.
    ///
    /// # Errors
    ///
    /// The server is unreachable, answers with an error, or reports a failed pull in its
    /// stream.
    pub fn pull(&self, model: &str, report: &mut dyn FnMut(PullProgress)) -> Result<(), OllamaError> {
        let url = format!("{}/api/pull", self.base);
        let body = serde_json::json!({ "model": model, "stream": true }).to_string();
        let mut failure: Option<String> = None;
        self.http
            .post_lines(&url, &body, |line| {
                if failure.is_some() {
                    return;
                }
                let Ok(wire) = serde_json::from_str::<WirePull>(line) else {
                    failure = Some(format!("a pull line is not readable: {line}"));
                    return;
                };
                if let Some(error) = wire.error {
                    failure = Some(error);
                    return;
                }
                report(PullProgress {
                    status: wire.status,
                    completed: wire.completed,
                    total: wire.total,
                });
            })
            .map_err(OllamaError::Http)?;
        match failure {
            Some(message) => Err(OllamaError::Parse(message)),
            None => Ok(()),
        }
    }

    /// Ask a model to answer a conversation.
    ///
    /// # Errors
    ///
    /// The server is unreachable, answers with an error, or the answer is not readable.
    pub fn chat(&self, model: &str, messages: &[Message]) -> Result<ChatReply, OllamaError> {
        let url = format!("{}/api/chat", self.base);
        let body = serde_json::json!({
            "model": model,
            "messages": messages,
            "stream": false,
        });
        let reply = self
            .http
            .post_json(&url, &body.to_string())
            .map_err(OllamaError::Http)?;
        if !reply.is_success() {
            return Err(OllamaError::Status {
                endpoint: url,
                status: reply.status,
            });
        }
        let wire: WireChat =
            serde_json::from_str(&reply.body).map_err(|error| OllamaError::Parse(error.to_string()))?;
        Ok(ChatReply {
            model: wire.model,
            content: wire.message.content,
            done: wire.done,
        })
    }

    /// Ask a model to complete a prompt.
    ///
    /// # Errors
    ///
    /// The server is unreachable, answers with an error, or the answer is not readable.
    pub fn generate(&self, model: &str, prompt: &str) -> Result<GenerateReply, OllamaError> {
        let url = format!("{}/api/generate", self.base);
        let body = serde_json::json!({
            "model": model,
            "prompt": prompt,
            "stream": false,
        });
        let reply = self
            .http
            .post_json(&url, &body.to_string())
            .map_err(OllamaError::Http)?;
        if !reply.is_success() {
            return Err(OllamaError::Status {
                endpoint: url,
                status: reply.status,
            });
        }
        let wire: WireGenerate =
            serde_json::from_str(&reply.body).map_err(|error| OllamaError::Parse(error.to_string()))?;
        Ok(GenerateReply {
            model: wire.model,
            response: wire.response,
            done: wire.done,
        })
    }
}

/// Parse an `/api/tags` answer.
///
/// # Errors
///
/// The text is not the expected JSON.
pub fn parse_models(json: &str) -> Result<Vec<Model>, String> {
    let wire: WireTags = serde_json::from_str(json).map_err(|error| error.to_string())?;
    Ok(wire
        .models
        .into_iter()
        .map(|model| Model {
            name: model.name,
            size: model.size,
            digest: model.digest,
            modified_at: model.modified_at,
            parameter_size: model.details.and_then(|details| details.parameter_size),
        })
        .collect())
}

#[derive(Debug, Deserialize)]
struct WireTags {
    #[serde(default)]
    models: Vec<WireModel>,
}

#[derive(Debug, Deserialize)]
struct WireModel {
    #[serde(default)]
    name: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: String,
    #[serde(default)]
    modified_at: Option<String>,
    #[serde(default)]
    details: Option<WireDetails>,
}

#[derive(Debug, Deserialize)]
struct WireDetails {
    #[serde(default)]
    parameter_size: Option<String>,
}

#[derive(Debug, Deserialize)]
struct WireVersion {
    #[serde(default)]
    version: String,
}

#[derive(Debug, Default, Deserialize)]
struct WireShow {
    #[serde(default)]
    capabilities: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct WirePull {
    #[serde(default)]
    status: String,
    #[serde(default)]
    completed: Option<u64>,
    #[serde(default)]
    total: Option<u64>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct WireChat {
    #[serde(default)]
    model: String,
    #[serde(default)]
    message: WireMessage,
    #[serde(default)]
    done: bool,
}

#[derive(Debug, Default, Deserialize)]
struct WireMessage {
    #[serde(default)]
    content: String,
}

#[derive(Debug, Deserialize)]
struct WireGenerate {
    #[serde(default)]
    model: String,
    #[serde(default)]
    response: String,
    #[serde(default)]
    done: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_base_url_loses_its_trailing_slash() {
        assert_eq!(Client::new("http://127.0.0.1:11434/").base(), DEFAULT_BASE);
        assert_eq!(Client::local().base(), DEFAULT_BASE);
    }

    #[test]
    fn a_tags_answer_becomes_models() {
        let json = r#"{"models":[
          {"name":"qwen2.5:7b","size":4683087000,"digest":"abc","modified_at":"2026-01-01T00:00:00Z","details":{"parameter_size":"7.6B"}},
          {"name":"llama3.2:3b","size":2019393189,"digest":"def"}
        ]}"#;
        let models = parse_models(json).expect("valid");
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].name, "qwen2.5:7b");
        assert_eq!(models[0].size, 4_683_087_000);
        assert_eq!(models[0].parameter_size.as_deref(), Some("7.6B"));
        assert_eq!(models[1].parameter_size, None);
    }

    #[test]
    fn an_empty_tag_list_is_not_an_error() {
        assert_eq!(parse_models(r#"{"models":[]}"#).expect("valid"), Vec::new());
    }

    #[test]
    fn a_message_round_trips_through_json() {
        let json = serde_json::to_string(&Message::user("hello")).expect("serialisable");
        assert!(json.contains("\"role\":\"user\""));
    }

    #[test]
    fn a_pull_line_reports_the_whole_percent_it_has() {
        let line: WirePull =
            serde_json::from_str(r#"{"status":"downloading","completed":25,"total":100}"#).expect("a line");
        let progress = PullProgress {
            status: line.status,
            completed: line.completed,
            total: line.total,
        };
        assert_eq!(progress.percent(), Some(25));
        assert!(!progress.is_done());
        let done = PullProgress {
            status: "success".to_owned(),
            completed: None,
            total: None,
        };
        assert_eq!(done.percent(), None, "a phase line has no percentage");
        assert!(done.is_done());
    }

    #[test]
    fn a_show_line_names_the_tools_capability() {
        let json = r#"{"capabilities":["completion","tools"]}"#;
        let wire: WireShow = serde_json::from_str(json).expect("a show answer");
        assert!(wire.capabilities.iter().any(|capability| capability == "tools"));
        let without: WireShow =
            serde_json::from_str(r#"{"capabilities":["completion"]}"#).expect("a show answer");
        assert!(
            !without
                .capabilities
                .iter()
                .any(|capability| capability == "tools")
        );
    }
}
