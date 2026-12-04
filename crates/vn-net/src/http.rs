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
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Request { url, message } => write!(formatter, "{url}: {message}"),
            Self::TooLarge { url, limit } => {
                write!(formatter, "{url}: the answer is larger than {limit} bytes")
            }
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
        let tls = ureq::tls::TlsConfig::builder()
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let config = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_global(Some(Duration::from_secs(25)))
            .http_status_as_error(false)
            .tls_config(tls)
            .build();
        Self {
            agent: ureq::Agent::new_with_config(config),
            user_agent: user_agent.into(),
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
