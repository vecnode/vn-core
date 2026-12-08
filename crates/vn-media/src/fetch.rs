//! The one seam between this crate and a socket.
//!
//! A caller implements [`Fetch`] and owns every network decision: which schemes are allowed,
//! which addresses may be connected to, how a redirect is re-checked, and which TLS roots
//! are trusted. This crate only asks for a `GET` and reads the answer. The reason is
//! contrast, not laziness: vn-personal refuses a private address and revalidates every
//! redirect, while a test server is loopback by construction, and a single built-in client
//! would have to weaken one of them.

use std::io::Read;
use std::sync::atomic::AtomicBool;

use url::Url;

/// One response whose body has not been read yet.
pub struct Response {
    /// The address the body actually came from, after any redirect the caller followed.
    pub url: Url,
    /// The HTTP status.
    pub status: u16,
    /// The headers, with their names lower-cased by the caller.
    pub headers: Vec<(String, String)>,
    /// The body. Reading it may fail; the error is the caller's own `io::Error`.
    pub body: Box<dyn Read + Send>,
}

impl Response {
    /// One header, by a name that is compared without case.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// The `Content-Length` as a number, when the header is one.
    #[must_use]
    pub fn content_length(&self) -> Option<u64> {
        self.header("content-length")
            .and_then(|value| value.trim().parse().ok())
    }
}

/// Why a request produced no response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// The request could not be made: name resolution, TLS, timeout, connection.
    Request {
        /// The address that was asked for.
        url: String,
        /// A one-line description the caller can show.
        message: String,
    },
    /// The caller's policy refused the address or the scheme.
    Blocked {
        /// The address that was refused.
        url: String,
        /// Why the caller's policy refused it.
        reason: String,
    },
    /// The server answered with a status outside 2xx where a body was required.
    Status {
        /// The address that was asked for.
        url: String,
        /// The status.
        status: u16,
    },
    /// The body exceeded the cap the caller set.
    TooLarge {
        /// The address that was asked for.
        url: String,
        /// The cap.
        limit: u64,
    },
    /// The caller asked to stop.
    Cancelled,
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Request { url, message } => write!(formatter, "{url}: {message}"),
            Self::Blocked { url, reason } => write!(formatter, "{url}: {reason}"),
            Self::Status { url, status } => {
                write!(formatter, "{url}: the server answered {status}")
            }
            Self::TooLarge { url, limit } => {
                write!(formatter, "{url}: the answer is larger than {limit} bytes")
            }
            Self::Cancelled => formatter.write_str("the transfer was cancelled"),
        }
    }
}

impl std::error::Error for FetchError {}

/// A `GET` with optional request headers.
///
/// `cancel` is checked by the implementation before it connects and between every chunk it
/// reads, so a stopped download stops the socket rather than waiting for a body to end.
pub trait Fetch: Send + Sync {
    /// Fetch one address.
    ///
    /// A redirect is the implementation's business: it follows one only when its own policy
    /// allows the new address, and the returned [`Response::url`] names where the body
    /// actually came from.
    ///
    /// # Errors
    ///
    /// The caller's policy refused the address, the request failed, the status is not a
    /// success, the body exceeded the implementation's cap, or the caller cancelled.
    fn get(&self, url: &Url, headers: &[(&str, &str)], cancel: &AtomicBool) -> Result<Response, FetchError>;
}
