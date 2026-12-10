//! A local Ollama server, as a small typed client.
//!
//! Ollama listens on loopback and speaks JSON; this module is the suite's one client for
//! it, so the launcher, the assistant and any future application ask the same questions
//! and agree about what a model is. It is **not** a chat UI or an agent: [`Client::chat`]
//! and [`Client::generate`] are one request and one answer, and [`Client::chat_stream`] is
//! the same request with the answer handed over as it is written, over [`crate::stream`],
//! because a person who presses Stop must end the request and not only the drawing.
//!
//! Everything here is plain Rust over [`crate::http`] and [`crate::stream`]; there is no SDK
//! and no C library.

use serde::{Deserialize, Serialize};

use crate::http::{Client as Http, HttpError};
use crate::stream::{Abort, Endpoint, MAX_STREAM_BYTES, StreamError};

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
    /// A streamed request failed, or the caller stopped it.
    Stream(StreamError),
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
            Self::Stream(error) => write!(formatter, "{error}"),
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
            Self::Stream(error) => Some(error),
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

    /// What a model declares about itself.
    ///
    /// `/api/show` is the only endpoint that answers a model's capabilities and its context
    /// window, so it is asked once per model when a picker is built rather than once per
    /// chat turn. The context is what the application needs to keep a conversation inside it.
    ///
    /// # Errors
    ///
    /// The server is unreachable, answers with an error, or the answer is not readable.
    pub fn show(&self, model: &str) -> Result<ModelShow, OllamaError> {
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
        Ok(wire.into_show())
    }

    /// Whether a model reports the tools capability.
    ///
    /// # Errors
    ///
    /// The server is unreachable, answers with an error, or the answer is not readable.
    pub fn supports_tools(&self, model: &str) -> Result<bool, OllamaError> {
        Ok(self
            .show(model)?
            .capabilities
            .iter()
            .any(|capability| capability == "tools"))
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

    /// Ask a model to answer a conversation, handing the answer over as it is written.
    ///
    /// The request goes over [`crate::stream`] rather than [`crate::http`] because a stream
    /// has to be **abandonable**: `abort` shuts the connection down, so a turn stops at the
    /// daemon rather than running on for a window that no longer shows it.
    ///
    /// `on_delta` sees every piece as it arrives, in the order the server sent it: the
    /// model's reasoning, the answer, and the tools it asked for. The counts come back when
    /// the stream ends, because the server reports them on its last line.
    ///
    /// # Errors
    ///
    /// The server is unreachable, answers with an error, sends a line that is not readable,
    /// reports an error inside its stream, or the caller aborted.
    pub fn chat_stream(
        &self,
        model: &str,
        messages: &[Message],
        tools: &[ToolDef],
        num_ctx: Option<u64>,
        abort: &Abort,
        on_delta: &mut dyn FnMut(ChatDelta),
    ) -> Result<ChatStats, OllamaError> {
        let endpoint = Endpoint::parse(&self.base).map_err(OllamaError::Stream)?;
        let body = request_body(model, messages, tools, true, num_ctx);
        let mut stats = ChatStats::default();
        let mut failure: Option<String> = None;
        {
            let mut on_line = |line: &str| {
                if failure.is_some() {
                    return;
                }
                if let Err(message) = consume(line, &mut stats, on_delta) {
                    failure = Some(message);
                }
            };
            crate::stream::post_ndjson(
                &endpoint,
                "/api/chat",
                &body,
                MAX_STREAM_BYTES,
                abort,
                &mut on_line,
            )
            .map_err(OllamaError::Stream)?;
        }
        match failure {
            Some(message) => Err(OllamaError::Parse(message)),
            None => Ok(stats),
        }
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

/// The JSON body one chat request is made of.
///
/// A separate function because the request's shape is what the server reads: a tool list
/// that is present when empty, or nested one level too deep, is a request the daemon ignores
/// or rejects, and no socket is needed to prove the shape.
fn request_body(
    model: &str,
    messages: &[Message],
    tools: &[ToolDef],
    stream: bool,
    num_ctx: Option<u64>,
) -> String {
    let mut body = serde_json::json!({
        "model": model,
        "messages": messages,
        "stream": stream,
    });
    // Ollama's default window is smaller than most models declare. Asking for the window
    // the caller budgeted against is what makes that budget true instead of aspirational.
    if let Some(context) = num_ctx {
        body["options"] = serde_json::json!({ "num_ctx": context });
    }
    if !tools.is_empty() {
        let offered: Vec<serde_json::Value> = tools
            .iter()
            .map(|tool| {
                serde_json::json!({
                    "type": "function",
                    "function": {
                        "name": tool.name,
                        "description": tool.description,
                        "parameters": tool.parameters,
                    }
                })
            })
            .collect();
        body["tools"] = serde_json::Value::Array(offered);
    }
    body.to_string()
}

/// How much work one streamed turn was, as the server counted it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChatStats {
    /// The tokens the prompt and the conversation took.
    pub prompt_tokens: u32,
    /// The tokens the model wrote.
    pub reply_tokens: u32,
    /// How long the model spent writing them, in nanoseconds; zero when the server did not say.
    ///
    /// It is the server's `eval_duration`, which covers generation and not the prompt or the
    /// model load — the only one of the three that a tokens-per-second figure may divide by.
    pub eval_nanos: u64,
}

/// What a model declares about itself through `/api/show`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModelShow {
    /// The capabilities the server lists, e.g. `completion` and `tools`.
    pub capabilities: Vec<String>,
    /// The context window, when the model's metadata names one.
    pub context_length: Option<u64>,
    /// The parameter count as the model card states it, e.g. `8.0B`.
    pub parameter_size: String,
    /// The quantization, e.g. `Q4_K_M`.
    pub quantization: String,
    /// The model family, e.g. `llama`.
    pub family: String,
}

/// A tool a caller offers the model.
///
/// The schema is the JSON Schema `/api/chat` documents under `function.parameters`; this
/// type carries it without interpreting it, so the suite's client stays a transport and the
/// application decides which tools exist and what they may do.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ToolDef {
    /// The name the model calls.
    pub name: String,
    /// One sentence saying what the tool does, which is what the model reads when choosing.
    pub description: String,
    /// The JSON Schema of the arguments object.
    pub parameters: serde_json::Value,
}

/// A tool the model asked to call, as it named it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    /// The function's name.
    pub name: String,
    /// Its arguments, as JSON text: some models send an object, others a string holding one.
    pub arguments: String,
}

/// One step of a streamed turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatDelta {
    /// The model's reasoning, when it reports one.
    Thinking(String),
    /// A piece of the answer.
    Content(String),
    /// A tool the model asked to call.
    Tool(ToolCall),
}

/// What one line of a streamed turn carries.
///
/// A function rather than a closure inside the request: the lines are a wire format, and a
/// parser tested only through a socket is tested only while a daemon is running.
///
/// # Errors
///
/// The line is not JSON, or it carries the `error` field Ollama uses to fail a stream.
pub fn parse_delta(line: &str) -> Result<Vec<ChatDelta>, String> {
    let line = line.trim();
    if line.is_empty() || line == "[DONE]" {
        return Ok(Vec::new());
    }
    let wire: WireStream = serde_json::from_str(line)
        .map_err(|error| format!("a streamed line is not readable ({error}): {line}"))?;
    if let Some(error) = wire.error {
        return Err(error);
    }
    Ok(deltas(wire.message))
}

/// The token counts a streamed line reports, on the line that closes the stream.
#[must_use]
pub fn parse_counts(line: &str) -> Option<ChatStats> {
    let wire: WireStream = serde_json::from_str(line).ok()?;
    Some(ChatStats {
        prompt_tokens: u32::try_from(wire.prompt_eval_count?).ok()?,
        reply_tokens: u32::try_from(wire.eval_count?).ok()?,
        eval_nanos: wire.eval_duration.unwrap_or(0),
    })
}

/// One line, as its counts and then its pieces.
fn consume(line: &str, stats: &mut ChatStats, on_delta: &mut dyn FnMut(ChatDelta)) -> Result<(), String> {
    let wire: WireStream = serde_json::from_str(line)
        .map_err(|error| format!("a streamed line is not readable ({error}): {line}"))?;
    if let Some(error) = wire.error {
        return Err(error);
    }
    if let (Some(prompt), Some(reply)) = (wire.prompt_eval_count, wire.eval_count) {
        *stats = ChatStats {
            prompt_tokens: u32::try_from(prompt).unwrap_or(u32::MAX),
            reply_tokens: u32::try_from(reply).unwrap_or(u32::MAX),
            eval_nanos: wire.eval_duration.unwrap_or(0),
        };
    }
    for delta in deltas(wire.message) {
        on_delta(delta);
    }
    Ok(())
}

/// The pieces one message carries, in the order a page draws them.
fn deltas(message: WireStreamMessage) -> Vec<ChatDelta> {
    let mut deltas = Vec::new();
    if !message.thinking.is_empty() {
        deltas.push(ChatDelta::Thinking(message.thinking));
    }
    if !message.content.is_empty() {
        deltas.push(ChatDelta::Content(message.content));
    }
    for call in message.tool_calls {
        let arguments = match call.function.arguments {
            serde_json::Value::String(text) => text,
            serde_json::Value::Null => String::new(),
            value => value.to_string(),
        };
        let name = if call.function.name.is_empty() {
            "tool".to_owned()
        } else {
            call.function.name
        };
        deltas.push(ChatDelta::Tool(ToolCall { name, arguments }));
    }
    deltas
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
    #[serde(default)]
    model_info: serde_json::Map<String, serde_json::Value>,
    #[serde(default)]
    details: WireShowDetails,
}

#[derive(Debug, Default, Deserialize)]
struct WireShowDetails {
    #[serde(default)]
    parameter_size: String,
    #[serde(default)]
    quantization_level: String,
    #[serde(default)]
    family: String,
}

impl WireShow {
    fn into_show(self) -> ModelShow {
        ModelShow {
            capabilities: self.capabilities,
            context_length: context_length(&self.model_info),
            parameter_size: self.details.parameter_size,
            quantization: self.details.quantization_level,
            family: self.details.family,
        }
    }
}

/// The context window inside a model's `model_info` map.
///
/// Ollama keys the window by architecture — `llama.context_length`, `qwen2.context_length` —
/// so the suffix, not one fixed key, is what names it. A value that is not a number is not a
/// window, and an absent one means the model did not declare it.
fn context_length(info: &serde_json::Map<String, serde_json::Value>) -> Option<u64> {
    info.iter()
        .find(|(key, _)| key.ends_with(".context_length"))
        .and_then(|(_, value)| value.as_u64())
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

/// One line of a streamed `/api/chat` answer.
#[derive(Debug, Default, Deserialize)]
struct WireStream {
    #[serde(default)]
    message: WireStreamMessage,
    #[serde(default)]
    prompt_eval_count: Option<u64>,
    #[serde(default)]
    eval_count: Option<u64>,
    #[serde(default)]
    eval_duration: Option<u64>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct WireStreamMessage {
    #[serde(default)]
    content: String,
    #[serde(default)]
    thinking: String,
    #[serde(default)]
    tool_calls: Vec<WireToolCall>,
}

#[derive(Debug, Default, Deserialize)]
struct WireToolCall {
    #[serde(default)]
    function: WireFunction,
}

#[derive(Debug, Default, Deserialize)]
struct WireFunction {
    #[serde(default)]
    name: String,
    #[serde(default)]
    arguments: serde_json::Value,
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
    fn a_show_answer_carries_the_context_window_and_the_card_details() {
        let wire: WireShow = serde_json::from_str(
            r#"{
                "capabilities":["completion","tools"],
                "model_info":{"llama.context_length":32768,"llama.embedding_length":4096},
                "details":{"family":"llama","parameter_size":"8.0B","quantization_level":"Q4_K_M"}
            }"#,
        )
        .expect("a show answer");
        let show = wire.into_show();
        assert_eq!(show.context_length, Some(32_768));
        assert_eq!(show.parameter_size, "8.0B");
        assert_eq!(show.quantization, "Q4_K_M");
        assert_eq!(show.family, "llama");
        assert!(show.capabilities.iter().any(|capability| capability == "tools"));
        // A model that says nothing is not given a made-up window.
        let without: WireShow =
            serde_json::from_str(r#"{"capabilities":["completion"]}"#).expect("a show answer");
        assert_eq!(without.into_show().context_length, None);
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

    #[test]
    fn a_request_offers_tools_only_when_there_are_any() {
        let messages = [Message::user("hi")];
        let body: serde_json::Value =
            serde_json::from_str(&request_body("m", &messages, &[], true, None)).expect("json");
        assert!(body.get("tools").is_none(), "no empty tool list");
        assert_eq!(body["stream"], true);
        assert!(body.get("options").is_none(), "no window asked for, none sent");

        // A caller that budgeted against a window asks the server for that window.
        let sized: serde_json::Value =
            serde_json::from_str(&request_body("m", &messages, &[], true, Some(32_768))).expect("json");
        assert_eq!(sized["options"]["num_ctx"], 32_768);

        let tools = [ToolDef {
            name: "read".to_owned(),
            description: "read a file".to_owned(),
            parameters: serde_json::json!({"type": "object", "properties": {}}),
        }];
        let body: serde_json::Value =
            serde_json::from_str(&request_body("m", &messages, &tools, true, None)).expect("json");
        assert_eq!(body["tools"][0]["type"], "function");
        assert_eq!(body["tools"][0]["function"]["name"], "read");
    }

    #[test]
    fn a_streamed_line_carries_its_pieces_in_order() {
        let deltas = parse_delta(r#"{"message":{"thinking":"I see","content":"Hello"}}"#).expect("a frame");
        assert_eq!(
            deltas,
            vec![
                ChatDelta::Thinking("I see".to_owned()),
                ChatDelta::Content("Hello".to_owned()),
            ]
        );
        assert!(parse_delta("").expect("an empty line").is_empty());
        assert!(parse_delta("[DONE]").expect("the sentinel").is_empty());
    }

    #[test]
    fn a_tool_call_keeps_its_name_and_its_arguments_either_way() {
        let object = parse_delta(
            r#"{"message":{"tool_calls":[{"function":{"name":"read","arguments":{"path":"a.pdf"}}}]}}"#,
        )
        .expect("a frame");
        assert_eq!(
            object,
            vec![ChatDelta::Tool(ToolCall {
                name: "read".to_owned(),
                arguments: r#"{"path":"a.pdf"}"#.to_owned(),
            })]
        );
        let text = parse_delta(
            r#"{"message":{"tool_calls":[{"function":{"name":"read","arguments":"{\"path\":\"a.pdf\"}"}}]}}"#,
        )
        .expect("a frame");
        assert_eq!(
            text,
            vec![ChatDelta::Tool(ToolCall {
                name: "read".to_owned(),
                arguments: r#"{"path":"a.pdf"}"#.to_owned(),
            })]
        );
    }

    #[test]
    fn an_error_line_is_the_server_s_failure_and_not_a_delta() {
        let error = parse_delta(r#"{"error":"model not found"}"#).expect_err("the server failed");
        assert_eq!(error, "model not found");
    }

    #[test]
    fn the_counts_arrive_only_on_the_frame_that_has_them() {
        assert_eq!(parse_counts(r#"{"message":{"content":"x"}}"#), None);
        assert_eq!(
            parse_counts(r#"{"done":true,"prompt_eval_count":7,"eval_count":3,"eval_duration":1500000000}"#),
            Some(ChatStats {
                prompt_tokens: 7,
                reply_tokens: 3,
                eval_nanos: 1_500_000_000,
            })
        );
        // An older or quieter server that reports the tokens but not the time still parses;
        // zero is the difference between "no rate" and "a rate of zero".
        assert_eq!(
            parse_counts(r#"{"done":true,"prompt_eval_count":7,"eval_count":3}"#),
            Some(ChatStats {
                prompt_tokens: 7,
                reply_tokens: 3,
                eval_nanos: 0,
            })
        );
    }

    #[test]
    fn a_streamed_answer_arrives_as_deltas_and_ends_with_its_counts() {
        let server = crate::local_server::Stream::chunked(&[
            "{\"message\":{\"content\":\"Hel\"}}\n{\"message\":{\"content\":\"lo\"}}\n",
            "{\"message\":{\"content\":\"!\"},\"prompt_eval_count\":7,\"eval_count\":3}\n",
        ]);
        let client = Client::new(server.url.clone());
        let mut text = String::new();
        let stats = client
            .chat_stream(
                "qwen2.5:7b",
                &[Message::user("hi")],
                &[],
                None,
                &Abort::new(),
                &mut |delta| {
                    if let ChatDelta::Content(piece) = delta {
                        text.push_str(&piece);
                    }
                },
            )
            .expect("the stream completes");
        server.finish();
        assert_eq!(text, "Hello!");
        assert_eq!(
            stats,
            ChatStats {
                prompt_tokens: 7,
                reply_tokens: 3,
                eval_nanos: 0,
            }
        );
    }
}
