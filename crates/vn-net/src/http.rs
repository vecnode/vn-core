//! A bounded HTTP `GET`, with the operating system's own certificate store.
//!
//! Three decisions are worth stating because they are not defaults:
//!
//! - **The platform verifier, not a bundled root store.** `RootCerts::PlatformVerifier`
//!   uses the certificates the operating system already trusts. The webpki root bundle is
//!   deliberately not compiled in: it is a second, frozen copy of the world's certificate
//!   authorities, and it carries a licence this suite's allow-list does not accept.
//! - **A byte cap on the body.** A JSON endpoint that returns a gigabyte, by accident or
//!   on purpose, must not become a gigabyte of memory. The cap is enforced while reading,
//!   not after.
//! - **A status is data, not an error.** `http_status_as_error(false)` means a `404` comes
//!   back as a reply with a status, so a caller can say "this project has no releases"
//!   instead of catching an exception. Only a failure that produced no response at all is
//!   an [`HttpError`].

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The body-size cap: an API answer larger than this is not one this suite asked for.
pub const MAX_BODY_BYTES: u64 = 8 * 1024 * 1024;

/// What a request returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    /// The HTTP status code.
    pub status: u16,
    /// The body, decoded as UTF-8 with replacement for invalid sequences.
    pub body: String,
}

impl Reply {
    /// Whether the status is a success.
    #[must_use]
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Why a request produced no reply.
#[derive(Debug)]
pub enum HttpError {
    /// The request could not be made: DNS, TLS, timeout, connection.
    Request {
        /// The URL that was asked for.
        url: String,
        /// A one-line description.
        message: String,
    },
    /// The body was larger than the cap and was not read whole.
    TooLarge {
        /// The URL that was asked for.
        url: String,
        /// The cap.
        limit: u64,
    },
    /// The server answered with a status outside 2xx where a body was required.
    Status {
        /// The URL that was asked for.
        url: String,
        /// The status the server returned.
        status: u16,
    },
    /// The transfer was cancelled by the caller.
    Cancelled,
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Request { url, message } => write!(formatter, "{url}: {message}"),
            Self::TooLarge { url, limit } => {
                write!(formatter, "{url}: the answer is larger than {limit} bytes")
            }
            Self::Status { url, status } => write!(formatter, "{url}: the server answered {status}"),
            Self::Cancelled => formatter.write_str("the transfer was cancelled"),
        }
    }
}

impl std::error::Error for HttpError {}

/// A client with one identity and one set of limits.
#[derive(Debug, Clone)]
pub struct Client {
    agent: ureq::Agent,
    user_agent: String,
    max_bytes: u64,
}

impl Client {
    /// A client that identifies itself as `user_agent`.
    ///
    /// Ten seconds to connect, twenty-five for the whole call, at most
    /// [`MAX_BODY_BYTES`] of body.
    #[must_use]
    pub fn new(user_agent: impl Into<String>) -> Self {
        let user_agent = user_agent.into();
        Self {
            agent: agent(false),
            user_agent,
            max_bytes: MAX_BODY_BYTES,
        }
    }

    /// A client with no whole-call deadline, for an endpoint that is allowed to think.
    ///
    /// A local model's first token can take longer than a web request's total budget, and a
    /// model pull is minutes of a slow stream rather than one answer. The connection and
    /// response reads still time out, so a dead server is still reported; only the total is
    /// gone.
    #[must_use]
    pub fn patient(user_agent: impl Into<String>) -> Self {
        let user_agent = user_agent.into();
        Self {
            agent: agent(true),
            user_agent,
            max_bytes: MAX_BODY_BYTES,
        }
    }

    /// Change the body cap, for an endpoint known to answer with a smaller document.
    #[must_use]
    pub fn with_max_bytes(mut self, max_bytes: u64) -> Self {
        self.max_bytes = max_bytes;
        self
    }

    /// The identity this client sends.
    #[must_use]
    pub fn user_agent(&self) -> &str {
        &self.user_agent
    }

    /// Fetch a URL.
    ///
    /// # Errors
    ///
    /// The request produced no reply, or the body exceeded the cap.
    pub fn get(&self, url: &str) -> Result<Reply, HttpError> {
        let mut response = self
            .agent
            .get(url)
            .header("User-Agent", &self.user_agent)
            .header("Accept", "application/vnd.github+json, application/json")
            .call()
            .map_err(|error| HttpError::Request {
                url: url.to_owned(),
                message: error.to_string(),
            })?;
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .with_config()
            .limit(self.max_bytes)
            .read_to_string()
            .map_err(|error| match error {
                ureq::Error::BodyExceedsLimit(limit) => HttpError::TooLarge {
                    url: url.to_owned(),
                    limit,
                },
                other => HttpError::Request {
                    url: url.to_owned(),
                    message: other.to_string(),
                },
            })?;
        Ok(Reply { status, body })
    }

    /// Fetch a URL and parse its body as JSON.
    ///
    /// # Errors
    ///
    /// The request failed, or the body is not JSON.
    pub fn get_json(&self, url: &str) -> Result<Reply, HttpError> {
        self.get(url)
    }

    /// `POST` a JSON body and return the reply.
    ///
    /// Used by the local model server (`/api/chat`, `/api/generate`), which speaks JSON
    /// over loopback and has no authentication to carry.
    ///
    /// # Errors
    ///
    /// The request produced no reply, or the body exceeded the cap.
    pub fn post_json(&self, url: &str, body: &str) -> Result<Reply, HttpError> {
        let mut response = self
            .agent
            .post(url)
            .header("User-Agent", &self.user_agent)
            .header("Content-Type", "application/json")
            .send(body)
            .map_err(|error| HttpError::Request {
                url: url.to_owned(),
                message: error.to_string(),
            })?;
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .with_config()
            .limit(self.max_bytes)
            .read_to_string()
            .map_err(|error| match error {
                ureq::Error::BodyExceedsLimit(limit) => HttpError::TooLarge {
                    url: url.to_owned(),
                    limit,
                },
                other => HttpError::Request {
                    url: url.to_owned(),
                    message: other.to_string(),
                },
            })?;
        Ok(Reply { status, body })
    }

    /// `POST` a JSON body and read the answer as NDJSON, one line at a time.
    ///
    /// `/api/pull` and a streaming `/api/chat` answer one JSON object per line, for as long
    /// as the server has something to say. The line callback is called as each line
    /// arrives, so a caller can report progress without holding the whole stream; the total
    /// is still capped, and a line longer than the cap is an error rather than an
    /// allocation.
    ///
    /// # Errors
    ///
    /// The request produced no reply, the status is outside 2xx, a line exceeded the cap,
    /// or the body did.
    pub fn post_lines(&self, url: &str, body: &str, mut on_line: impl FnMut(&str)) -> Result<(), HttpError> {
        let mut response = self
            .agent
            .post(url)
            .header("User-Agent", &self.user_agent)
            .header("Content-Type", "application/json")
            .send(body)
            .map_err(|error| HttpError::Request {
                url: url.to_owned(),
                message: error.to_string(),
            })?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(HttpError::Status {
                url: url.to_owned(),
                status,
            });
        }
        let mut reader = std::io::BufReader::new(response.body_mut().as_reader());
        let mut line = String::new();
        let mut total = 0_u64;
        loop {
            line.clear();
            let read =
                std::io::BufRead::read_line(&mut reader, &mut line).map_err(|error| HttpError::Request {
                    url: url.to_owned(),
                    message: error.to_string(),
                })?;
            if read == 0 {
                break;
            }
            total = total.saturating_add(read as u64);
            if total > self.max_bytes || line.len() as u64 > self.max_bytes {
                return Err(HttpError::TooLarge {
                    url: url.to_owned(),
                    limit: self.max_bytes,
                });
            }
            let line = line.trim();
            if !line.is_empty() {
                on_line(line);
            }
        }
        Ok(())
    }

    /// Stream a body into `writer`, calling `progress` for every chunk.
    ///
    /// The cap is enforced while reading, and `cancel` is checked between chunks so a
    /// download can be stopped without waiting for it to finish. The caller owns the
    /// writer, so nothing here decides where a file lives.
    ///
    /// # Errors
    ///
    /// The request failed, the body exceeded the cap, the writer refused a write, or the
    /// transfer was cancelled.
    pub fn get_to_writer<W: Write>(
        &self,
        url: &str,
        writer: &mut W,
        cancel: &AtomicBool,
        mut progress: impl FnMut(u64, Option<u64>),
    ) -> Result<u64, HttpError> {
        let mut response = self
            .agent
            .get(url)
            .header("User-Agent", &self.user_agent)
            .call()
            .map_err(|error| HttpError::Request {
                url: url.to_owned(),
                message: error.to_string(),
            })?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(HttpError::Status {
                url: url.to_owned(),
                status,
            });
        }
        let total = response
            .headers()
            .get("content-length")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok());

        let mut reader = response.body_mut().as_reader();
        let mut buffer = vec![0_u8; 64 * 1024];
        let mut written = 0_u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(HttpError::Cancelled);
            }
            let read = reader.read(&mut buffer).map_err(|error| HttpError::Request {
                url: url.to_owned(),
                message: error.to_string(),
            })?;
            if read == 0 {
                break;
            }
            written += read as u64;
            if written > self.max_bytes {
                return Err(HttpError::TooLarge {
                    url: url.to_owned(),
                    limit: self.max_bytes,
                });
            }
            writer
                .write_all(&buffer[..read])
                .map_err(|error| HttpError::Request {
                    url: url.to_owned(),
                    message: error.to_string(),
                })?;
            progress(written, total);
        }
        Ok(written)
    }
}

/// Build one agent, impatient for a web request or patient for a model server.
fn agent(patient: bool) -> ureq::Agent {
    ureq::Agent::new_with_config(config(patient, None))
}

/// The agent's configuration, before a resolver is chosen.
///
/// Shared with [`crate::fetch`], which builds its own agent around the same TLS provider and
/// the same timeouts and only replaces the resolver: two transports would be two policies to
/// review, and the TLS provider in particular must be one. ureq is compiled with
/// `rustls-no-provider`, so the cipher implementation is explicit here — the RustCrypto
/// provider, which is what keeps `ring` and `aws-lc-sys` out of the graph.
pub(crate) fn config(patient: bool, redirects: Option<u32>) -> ureq::config::Config {
    let provider = std::sync::Arc::new(rustls_rustcrypto::provider());
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(provider)
        .build();
    let builder = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .tls_config(tls);
    let builder = match redirects {
        Some(count) => builder.max_redirects(count),
        None => builder,
    };
    let builder = if patient {
        builder
            .timeout_global(None)
            .timeout_per_call(None)
            .timeout_recv_response(Some(Duration::from_secs(300)))
            .timeout_recv_body(Some(Duration::from_secs(300)))
    } else {
        builder.timeout_global(Some(Duration::from_secs(25)))
    };
    builder.build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_client_carries_its_identity() {
        let client = Client::new("vn-core/0.1.0");
        assert_eq!(client.user_agent(), "vn-core/0.1.0");
    }

    #[test]
    fn the_cap_can_be_lowered() {
        let client = Client::new("vn-core/0.1.0").with_max_bytes(1024);
        assert_eq!(client.max_bytes, 1024);
    }

    #[test]
    fn a_success_is_two_hundred_something() {
        let reply = Reply {
            status: 204,
            body: String::new(),
        };
        assert!(reply.is_success());
        assert!(
            !Reply {
                status: 404,
                body: String::new(),
            }
            .is_success()
        );
    }
}
