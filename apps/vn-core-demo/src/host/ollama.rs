//! Ollama, as this application configures and shows it.
//!
//! The client is the suite's: `vn_net::ollama` owns the endpoints, the model list, the
//! streaming pull and the streamed chat, and its transport carries the same RustCrypto
//! provider as the rest of the tree. What lives here is what is *this* application's — the
//! host policy (loopback unless `ollama.allow_remote` says otherwise, plain `http` only) and
//! the two shapes the pages draw.

pub use vn_net::ollama::{ChatDelta, ChatStats};
pub use vn_net::stream::Abort as Stop;

use crate::domain::state::{AiStatus, ModelInfo};

/// A configured session with Ollama.
#[derive(Debug, Clone)]
pub struct Client {
    /// The host, without scheme or port.
    pub host: String,
    /// The port.
    pub port: u16,
    /// The suite's client for the endpoint those two name.
    inner: vn_net::ollama::Client,
}

impl Client {
    /// Build a client from the configured URL, refusing what this application refuses.
    ///
    /// # Errors
    ///
    /// The URL is malformed, uses TLS, or points at a non-loopback host without the explicit
    /// opt-in.
    pub fn from_url(url: &str, allow_remote: bool) -> anyhow::Result<Self> {
        let url = url.trim().trim_end_matches('/');
        let rest = if let Some(rest) = url.strip_prefix("http://") {
            rest
        } else if url.starts_with("https://") {
            anyhow::bail!(
                "Ollama is configured as https://, and this application speaks plain HTTP only; use http://"
            );
        } else {
            url
        };
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) if port.chars().all(|character| character.is_ascii_digit()) => {
                (host.to_owned(), port.parse().unwrap_or(11434))
            }
            _ => (rest.to_owned(), 11434),
        };
        if host.is_empty() {
            anyhow::bail!("the Ollama URL has no host");
        }
        let loopback = matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1");
        if !loopback && !allow_remote {
            anyhow::bail!(
                "Ollama is configured at {host}, which is not this machine. Set ollama.allow_remote = true to allow it."
            );
        }
        let base = format!("http://{host}:{port}");
        Ok(Self {
            host,
            port,
            inner: vn_net::ollama::Client::new(base),
        })
    }

    /// The base URL.
    #[must_use]
    pub fn url(&self) -> String {
        format!("http://{}:{}", self.host, self.port)
    }

    /// Whether the server answers, and with which models.
    ///
    /// # Errors
    ///
    /// The connection fails or the answer is not the shape Ollama documents.
    pub fn status(&self) -> anyhow::Result<AiStatus> {
        Ok(AiStatus::Ready {
            host: self.url(),
            models: self.models()?,
        })
    }

    /// The installed models, with the tools capability and the context window.
    ///
    /// `/api/tags` says neither; `/api/show` says both, and it is asked once per model here
    /// rather than once per chat turn. A model that does not answer costs its row a `None`,
    /// not the whole list.
    ///
    /// # Errors
    ///
    /// The endpoint does not answer or its JSON is not the shape Ollama documents.
    pub fn models(&self) -> anyhow::Result<Vec<ModelInfo>> {
        let models = self.inner.models().map_err(|error| anyhow::anyhow!("{error}"))?;
        let mut models: Vec<ModelInfo> = models
            .into_iter()
            .map(|model| {
                let shown = self.inner.show(&model.name).ok();
                ModelInfo {
                    tools: shown
                        .as_ref()
                        .is_some_and(|show| show.capabilities.iter().any(|cap| cap == "tools")),
                    context: shown.and_then(|show| show.context_length),
                    name: model.name,
                }
            })
            .collect();
        models.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(models)
    }

    /// Download a model, reporting progress as it arrives.
    ///
    /// One message per whole percent or phase change: the suite hands over every line, and the
    /// de-duplication is the page's business.
    ///
    /// # Errors
    ///
    /// The endpoint does not answer, or the download reports an error.
    pub fn pull(&self, name: &str, report: &mut dyn FnMut(&str)) -> anyhow::Result<()> {
        let mut last = String::new();
        self.inner
            .pull(name, &mut |progress| {
                let message = match progress.percent() {
                    Some(percent) => format!("{} - {percent}%", progress.status),
                    None => progress.status.clone(),
                };
                if message != last {
                    report(&message);
                    last = message;
                }
            })
            .map_err(|error| anyhow::anyhow!("{error}"))
    }

    /// One chat turn, streamed: every piece of it is handed to `on_delta` as it arrives.
    ///
    /// `stop` ends the request rather than the drawing: `vn_net::stream::Abort` shuts the
    /// socket down, so a turn stops at the daemon instead of running on for a page that no
    /// longer shows it.
    ///
    /// # Errors
    ///
    /// The endpoint does not answer, a line is not readable, Ollama reports an error mid
    /// answer, or the caller stopped it.
    pub fn chat_stream(
        &self,
        model: &str,
        system: Option<&str>,
        history: &[(String, String)],
        message: &str,
        tools: &[vn_net::ollama::ToolDef],
        num_ctx: Option<u64>,
        stop: &Stop,
        on_delta: &mut dyn FnMut(ChatDelta),
    ) -> anyhow::Result<ChatStats> {
        let messages = messages(system, history, message);
        self.inner
            .chat_stream(model, &messages, tools, num_ctx, stop, on_delta)
            .map_err(|error| anyhow::anyhow!("{error}"))
    }
}

/// The messages `/api/chat` is asked with.
fn messages(
    system: Option<&str>,
    history: &[(String, String)],
    message: &str,
) -> Vec<vn_net::ollama::Message> {
    use vn_net::ollama::{Message, Role};
    let mut messages = Vec::new();
    if let Some(system) = system.filter(|text| !text.trim().is_empty()) {
        messages.push(Message::system(system));
    }
    for (role, content) in history {
        let role = match role.as_str() {
            "assistant" => Role::Assistant,
            "system" => Role::System,
            _ => Role::User,
        };
        messages.push(Message {
            role,
            content: content.clone(),
        });
    }
    messages.push(Message::user(message));
    messages
}

/// Whether the error is a turn the person stopped rather than a server that failed.
#[must_use]
pub fn is_stopped(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<vn_net::ollama::OllamaError>()
        .is_some_and(|error| {
            matches!(
                error,
                vn_net::ollama::OllamaError::Stream(vn_net::stream::StreamError::Aborted)
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loopback_url_is_accepted_and_a_remote_one_is_not() {
        assert!(Client::from_url("http://127.0.0.1:11434", false).is_ok());
        assert!(Client::from_url("http://localhost", false).is_ok());
        assert!(Client::from_url("http://192.168.1.9:11434", false).is_err());
        assert!(Client::from_url("http://192.168.1.9:11434", true).is_ok());
    }

    #[test]
    fn tls_is_refused_with_the_reason() {
        let error = Client::from_url("https://127.0.0.1:11434", false).expect_err("refused");
        assert!(error.to_string().contains("plain HTTP only"));
    }

    #[test]
    fn the_history_becomes_messages_in_order() {
        let messages = messages(
            Some("be brief"),
            &[("user".to_owned(), "hi".to_owned())],
            "and then?",
        );
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[0].content, "be brief");
        assert_eq!(messages[2].content, "and then?");
    }
}
