//! One request whose answer arrives a line at a time, and can be abandoned.
//!
//! [`crate::http`] reads a reply to its end. That is the right shape for a JSON endpoint and
//! the wrong one for a model server writing tokens, because the two things a stream needs
//! are the ones a general client does not expose:
//!
//! 1. **A line as it arrives**, so a window can draw the answer while it is being written;
//! 2. **The socket itself**, so a person who presses Stop can shut the connection down from
//!    another thread instead of waiting for the next byte. A cancel *flag* is not enough: a
//!    model that is reading a long prompt says nothing for a minute, and a flag is only read
//!    when a read returns. Shutting the socket makes the read return now.
//!
//! The cost of that is a hand-written HTTP/1.1 request, so this module is deliberately
//! narrow: `POST`, plain `http` only, one response, chunked or delimited by the close. It
//! refuses `https` rather than upgrading silently — a TLS connection has no exterior handle
//! here, so an abort would stop the drawing and leave the far end generating, which is the
//! bug this module exists to fix.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How long a connection may take to open.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a stream may wait for its next byte.
///
/// A server that says nothing for this long has stopped rather than thought. Without it a
/// read would wait for ever and the job thread behind it would never report.
pub const READ_TIMEOUT: Duration = Duration::from_secs(300);

/// The most one streamed answer may carry.
pub const MAX_STREAM_BYTES: usize = 8 * 1024 * 1024;

/// A handle on the request a stream is reading, so it can be ended from another thread.
///
/// The handle is cheap to clone and may be kept beside the job that runs the request: a page
/// holds one, presses Stop on it, and the read that is blocked on the socket returns.
#[derive(Debug, Clone, Default)]
pub struct Abort {
    socket: Arc<Mutex<Option<TcpStream>>>,
    aborted: Arc<AtomicBool>,
}

impl Abort {
    /// A handle for a request that has not started yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// End the request. Safe before it starts, after it ended, and more than once.
    pub fn abort(&self) {
        self.aborted.store(true, Ordering::SeqCst);
        if let Ok(slot) = self.socket.lock()
            && let Some(socket) = slot.as_ref()
        {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }

    /// Whether Stop was pressed.
    #[must_use]
    pub fn is_aborted(&self) -> bool {
        self.aborted.load(Ordering::SeqCst)
    }

    fn attach(&self, socket: &TcpStream) {
        if let Ok(mut slot) = self.socket.lock() {
            *slot = socket.try_clone().ok();
        }
    }

    fn detach(&self) {
        if let Ok(mut slot) = self.socket.lock() {
            *slot = None;
        }
    }
}

/// Where a plain-HTTP server listens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// The host name or address.
    pub host: String,
    /// The port.
    pub port: u16,
}

impl Endpoint {
    /// Split `http://host[:port]` into the address a socket can be opened to.
    ///
    /// # Errors
    ///
    /// The text is not a plain-`http` URL, names no host, or names a port that is not one.
    pub fn parse(base: &str) -> Result<Self, StreamError> {
        let trimmed = base.trim().trim_end_matches('/');
        let Some(rest) = trimmed.strip_prefix("http://") else {
            let reason = if trimmed.starts_with("https://") {
                "a streamed request is plain http only: a TLS connection cannot be shut down \
                 from another thread, so Stop would not stop the server"
            } else {
                "the address must begin with http://"
            };
            return Err(StreamError::Address {
                endpoint: trimmed.to_owned(),
                reason: reason.to_owned(),
            });
        };
        let authority = rest.split('/').next().unwrap_or(rest);
        if authority.is_empty() {
            return Err(StreamError::Address {
                endpoint: trimmed.to_owned(),
                reason: "the address names no host".to_owned(),
            });
        }
        let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
            let Some((host, tail)) = inner.split_once(']') else {
                return Err(StreamError::Address {
                    endpoint: trimmed.to_owned(),
                    reason: "the IPv6 address is not closed".to_owned(),
                });
            };
            let port = match tail.strip_prefix(':') {
                Some(port) => port_of(trimmed, port)?,
                None => 80,
            };
            (host.to_owned(), port)
        } else {
            match authority.rsplit_once(':') {
                Some((host, port)) => (host.to_owned(), port_of(trimmed, port)?),
                None => (authority.to_owned(), 80),
            }
        };
        if host.is_empty() {
            return Err(StreamError::Address {
                endpoint: trimmed.to_owned(),
                reason: "the address names no host".to_owned(),
            });
        }
        Ok(Self { host, port })
    }

    /// `host:port`, as one string for a message.
    #[must_use]
    pub fn authority(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

fn port_of(endpoint: &str, port: &str) -> Result<u16, StreamError> {
    port.parse::<u16>().map_err(|_| StreamError::Address {
        endpoint: endpoint.to_owned(),
        reason: format!("`{port}` is not a port"),
    })
}

/// Why a streamed request produced no complete answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamError {
    /// The caller ended the request.
    Aborted,
    /// The address is not one this module can open a stream to.
    Address {
        /// The address as written.
        endpoint: String,
        /// Why it was refused.
        reason: String,
    },
    /// The request could not be made or read.
    Request {
        /// The address the request went to.
        endpoint: String,
        /// A one-line description.
        message: String,
    },
    /// The server answered with a status outside 2xx.
    Status {
        /// The address the request went to.
        endpoint: String,
        /// The status it answered.
        status: u16,
    },
    /// The answer was longer than the cap.
    TooLarge {
        /// The address the request went to.
        endpoint: String,
        /// The cap.
        limit: usize,
    },
}

impl std::fmt::Display for StreamError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Aborted => formatter.write_str("the request was stopped"),
            Self::Address { endpoint, reason } => write!(formatter, "{endpoint}: {reason}"),
            Self::Request { endpoint, message } => write!(formatter, "{endpoint}: {message}"),
            Self::Status { endpoint, status } => {
                write!(formatter, "{endpoint}: the server answered {status}")
            }
            Self::TooLarge { endpoint, limit } => {
                write!(formatter, "{endpoint}: the answer is larger than {limit} bytes")
            }
        }
    }
}

impl std::error::Error for StreamError {}

/// `POST` a JSON body and hand every line of the answer to `on_line` as it arrives.
///
/// The body is read either way a server can send one — `Transfer-Encoding: chunked`, or
/// delimited by closing the connection — and both are capped by `limit` while reading, not
/// after. `abort` is checked before the request and after every read, and
/// [`Abort::abort`] shuts the socket so a read that is blocked returns rather than waits.
///
/// # Errors
///
/// The address is refused, the connection fails, the server answers outside 2xx, the answer
/// is longer than `limit`, or the caller aborted.
pub fn post_ndjson(
    endpoint: &Endpoint,
    path: &str,
    body: &str,
    limit: usize,
    abort: &Abort,
    on_line: &mut dyn FnMut(&str),
) -> Result<(), StreamError> {
    if abort.is_aborted() {
        return Err(StreamError::Aborted);
    }
    let target = endpoint.authority();
    let address = target
        .to_socket_addrs()
        .map_err(|error| StreamError::Request {
            endpoint: target.clone(),
            message: error.to_string(),
        })?
        .next()
        .ok_or_else(|| StreamError::Request {
            endpoint: target.clone(),
            message: "the address resolves to nothing".to_owned(),
        })?;
    let socket =
        TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).map_err(|error| StreamError::Request {
            endpoint: target.clone(),
            message: error.to_string(),
        })?;
    // Both timeouts are best effort: a platform that refuses them leaves a blocking stream,
    // which is what this module assumes anyway.
    let _ = socket.set_read_timeout(Some(READ_TIMEOUT));
    let _ = socket.set_write_timeout(Some(READ_TIMEOUT));
    abort.attach(&socket);

    let outcome = exchange(&socket, endpoint, path, body, limit, abort, on_line);
    abort.detach();
    // A read that failed *because* Stop shut the socket is not the server's fault, and the
    // caller already knows what happened: one error, `Aborted`, whatever the platform said.
    if abort.is_aborted() {
        return Err(StreamError::Aborted);
    }
    outcome
}

fn exchange(
    socket: &TcpStream,
    endpoint: &Endpoint,
    path: &str,
    body: &str,
    limit: usize,
    abort: &Abort,
    on_line: &mut dyn FnMut(&str),
) -> Result<(), StreamError> {
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {}\r\nUser-Agent: vn-core/{}\r\n\
         Content-Type: application/json\r\nAccept: application/x-ndjson\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        endpoint.authority(),
        env!("CARGO_PKG_VERSION"),
        body.len()
    );
    let mut writer = socket;
    writer
        .write_all(request.as_bytes())
        .map_err(|error| request_error(endpoint, error))?;
    let _ = writer.flush();

    let reader = socket
        .try_clone()
        .map_err(|error| request_error(endpoint, error))?;
    let mut reader = BufReader::new(reader);

    let mut status_line = String::new();
    read_line(&mut reader, endpoint, abort, &mut status_line)?;
    if status_line.trim().is_empty() {
        return Err(StreamError::Request {
            endpoint: endpoint.authority(),
            message: "the server closed the connection without answering".to_owned(),
        });
    }
    let code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| StreamError::Request {
            endpoint: endpoint.authority(),
            message: format!("the status line is not readable: {}", status_line.trim()),
        })?;
    if !(200..300).contains(&code) {
        return Err(StreamError::Status {
            endpoint: endpoint.authority(),
            status: code,
        });
    }

    let mut chunked = false;
    loop {
        let mut header = String::new();
        if read_line(&mut reader, endpoint, abort, &mut header)? == 0 {
            break;
        }
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        let lower = header.to_ascii_lowercase();
        if lower.starts_with("transfer-encoding:") && lower.contains("chunked") {
            chunked = true;
        }
    }

    let mut pending = String::new();
    let mut total = 0_usize;
    if chunked {
        loop {
            let mut size_line = String::new();
            if read_line(&mut reader, endpoint, abort, &mut size_line)? == 0 {
                break;
            }
            let Some(size) = chunk_size(&size_line) else {
                return Err(StreamError::Request {
                    endpoint: endpoint.authority(),
                    message: "the server sent a chunk whose size is not readable".to_owned(),
                });
            };
            if size == 0 {
                break;
            }
            let mut chunk = vec![0_u8; size];
            read_exact(&mut reader, endpoint, abort, &mut chunk)?;
            let mut separator = [0_u8; 2];
            read_exact(&mut reader, endpoint, abort, &mut separator)?;
            total = total.saturating_add(size);
            check_cap(endpoint, total, limit)?;
            pending.push_str(&String::from_utf8_lossy(&chunk));
            drain(&mut pending, endpoint, limit, on_line)?;
        }
    } else {
        loop {
            let mut line = String::new();
            if read_line(&mut reader, endpoint, abort, &mut line)? == 0 {
                break;
            }
            total = total.saturating_add(line.len());
            check_cap(endpoint, total, limit)?;
            pending.push_str(&line);
            drain(&mut pending, endpoint, limit, on_line)?;
        }
    }

    // A server may close without a final newline; the last line is still a line.
    let trailing = pending.trim();
    if !trailing.is_empty() {
        on_line(trailing);
    }
    Ok(())
}

fn check_cap(endpoint: &Endpoint, total: usize, limit: usize) -> Result<(), StreamError> {
    if total > limit {
        return Err(StreamError::TooLarge {
            endpoint: endpoint.authority(),
            limit,
        });
    }
    Ok(())
}

fn request_error(endpoint: &Endpoint, error: impl std::fmt::Display) -> StreamError {
    StreamError::Request {
        endpoint: endpoint.authority(),
        message: error.to_string(),
    }
}

/// The size in a chunk header, which may carry extensions after a semicolon.
fn chunk_size(line: &str) -> Option<usize> {
    let size = line.trim().split(';').next()?.trim();
    usize::from_str_radix(size, 16).ok()
}

/// Hand every complete line in `pending` to the callback, leaving the partial one behind.
fn drain(
    pending: &mut String,
    endpoint: &Endpoint,
    limit: usize,
    on_line: &mut dyn FnMut(&str),
) -> Result<(), StreamError> {
    while let Some(index) = pending.find('\n') {
        let line: String = pending.drain(..=index).collect();
        let line = line.trim();
        if !line.is_empty() {
            on_line(line);
        }
    }
    // A line with no newline is not a line yet, but it must not grow without a bound: a
    // server that never sends one would be an allocation the cap never sees.
    check_cap(endpoint, pending.len(), limit)
}

fn read_line<R: BufRead>(
    reader: &mut R,
    endpoint: &Endpoint,
    abort: &Abort,
    out: &mut String,
) -> Result<usize, StreamError> {
    match reader.read_line(out) {
        Ok(read) => {
            if abort.is_aborted() {
                return Err(StreamError::Aborted);
            }
            Ok(read)
        }
        Err(_) if abort.is_aborted() => Err(StreamError::Aborted),
        Err(error) => Err(request_error(endpoint, error)),
    }
}

fn read_exact<R: Read>(
    reader: &mut R,
    endpoint: &Endpoint,
    abort: &Abort,
    out: &mut [u8],
) -> Result<(), StreamError> {
    match reader.read_exact(out) {
        Ok(()) => {
            if abort.is_aborted() {
                return Err(StreamError::Aborted);
            }
            Ok(())
        }
        Err(_) if abort.is_aborted() => Err(StreamError::Aborted),
        Err(error) => Err(request_error(endpoint, error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_server::Stream;
    use std::sync::Mutex as StdMutex;
    use std::sync::mpsc;

    fn endpoint(url: &str) -> Endpoint {
        Endpoint::parse(url).expect("a loopback endpoint")
    }

    #[test]
    fn a_base_url_is_split_into_a_socket_address() {
        let parsed = Endpoint::parse("http://127.0.0.1:11434/").expect("parsed");
        assert_eq!(parsed.host, "127.0.0.1");
        assert_eq!(parsed.port, 11434);
        assert_eq!(parsed.authority(), "127.0.0.1:11434");

        let default = Endpoint::parse("http://localhost").expect("parsed");
        assert_eq!(default.port, 80);

        let six = Endpoint::parse("http://[::1]:9000").expect("parsed");
        assert_eq!(six.host, "::1");
        assert_eq!(six.port, 9000);
    }

    #[test]
    fn https_is_refused_with_the_reason() {
        let error = Endpoint::parse("https://example.com").expect_err("refused");
        let sentence = error.to_string();
        assert!(sentence.contains("plain http only"), "{sentence}");
        assert!(sentence.contains("example.com"), "{sentence}");
    }

    #[test]
    fn a_chunked_answer_arrives_one_line_at_a_time() {
        let server = Stream::chunked(&["{\"a\":1}\n{\"b\":2}\n", "{\"c\":3}\n"]);
        let lines = StdMutex::new(Vec::new());
        post_ndjson(
            &endpoint(&server.url),
            "/api/chat",
            "{}",
            1024 * 1024,
            &Abort::new(),
            &mut |line| {
                lines.lock().expect("the line list").push(line.to_owned());
            },
        )
        .expect("the stream completes");
        server.finish();
        assert_eq!(
            *lines.lock().expect("the line list"),
            vec!["{\"a\":1}", "{\"b\":2}", "{\"c\":3}"]
        );
    }

    #[test]
    fn an_answer_delimited_by_the_close_is_read_to_its_end() {
        let server = Stream::closed(&["{\"a\":1}\n{\"b\":2}\n"]);
        let lines = StdMutex::new(Vec::new());
        post_ndjson(
            &endpoint(&server.url),
            "/api/chat",
            "{}",
            1024 * 1024,
            &Abort::new(),
            &mut |line| {
                lines.lock().expect("the line list").push(line.to_owned());
            },
        )
        .expect("the stream completes");
        server.finish();
        assert_eq!(
            *lines.lock().expect("the line list"),
            vec!["{\"a\":1}", "{\"b\":2}"]
        );
    }

    #[test]
    fn an_abort_ends_a_stream_that_has_gone_quiet() {
        // The proof this module exists for: the server writes one line and then says
        // nothing. The flag alone would never be read; shutting the socket ends the read.
        let server = Stream::stalling(&["{\"a\":1}\n"]);
        let abort = Abort::new();
        let (seen, first) = mpsc::channel();
        let stopper = {
            let abort = abort.clone();
            std::thread::spawn(move || {
                if first.recv_timeout(Duration::from_secs(10)).is_ok() {
                    abort.abort();
                }
            })
        };
        let outcome = post_ndjson(
            &endpoint(&server.url),
            "/api/chat",
            "{}",
            1024 * 1024,
            &abort,
            &mut |_line| {
                let _ = seen.send(());
            },
        );
        assert_eq!(outcome, Err(StreamError::Aborted));
        stopper.join().expect("the stopper finished");
        server.finish();
    }

    #[test]
    fn a_status_outside_two_hundreds_is_reported_as_data() {
        let server = Stream::status("HTTP/1.1 500 Oops", "nope");
        let error = post_ndjson(
            &endpoint(&server.url),
            "/api/chat",
            "{}",
            1024,
            &Abort::new(),
            &mut |_line| {},
        )
        .expect_err("a failure");
        assert!(
            matches!(error, StreamError::Status { status: 500, .. }),
            "{error:?}"
        );
        server.finish();
    }

    #[test]
    fn an_answer_past_the_cap_is_refused() {
        let server = Stream::chunked(&["0123456789\n", "0123456789\n"]);
        let error = post_ndjson(
            &endpoint(&server.url),
            "/api/chat",
            "{}",
            16,
            &Abort::new(),
            &mut |_line| {},
        )
        .expect_err("too large");
        assert!(
            matches!(error, StreamError::TooLarge { limit: 16, .. }),
            "{error:?}"
        );
        server.finish();
    }

    #[test]
    fn an_abort_before_the_request_makes_no_connection() {
        let abort = Abort::new();
        abort.abort();
        let outcome = post_ndjson(
            &Endpoint {
                host: "127.0.0.1".to_owned(),
                port: 9,
            },
            "/api/chat",
            "{}",
            1024,
            &abort,
            &mut |_line| {},
        );
        assert_eq!(outcome, Err(StreamError::Aborted));
    }
}
