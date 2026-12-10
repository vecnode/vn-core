//! A loopback server for the tests that need a real HTTP exchange.
//!
//! [`Server`] answers exactly one request and exits, which is all a download test needs. A
//! test whose code path never makes a request drops the server instead of joining it: the
//! thread is waiting in `accept` and would wait for ever.
//!
//! [`Stream`] is the same idea for an answer that arrives in pieces: it writes a chunk at a
//! time, can withhold the terminator so a client blocks mid-answer, and joins only once the
//! client has gone away.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread::JoinHandle;
use std::time::Duration;

/// One request, one response, one thread.
pub(crate) struct Server {
    /// The URL to hand the client.
    pub(crate) url: String,
    handle: JoinHandle<()>,
}

impl Server {
    /// Serve `body` with `status` to the first connection.
    pub(crate) fn serve(status: &'static str, body: Vec<u8>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind a loopback port");
        let address = listener.local_addr().expect("the bound address");
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept one request");
            let mut request = [0_u8; 2048];
            let _ = stream.read(&mut request);
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        });
        Self {
            url: format!("http://{address}/file"),
            handle,
        }
    }

    /// Serve a `302` whose `Location` is `location`, to the first connection.
    pub(crate) fn redirect(location: String) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind a loopback port");
        let address = listener.local_addr().expect("the bound address");
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept one request");
            let mut request = [0_u8; 2048];
            let _ = stream.read(&mut request);
            let head = format!(
                "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(head.as_bytes());
        });
        Self {
            url: format!("http://{address}/file"),
            handle,
        }
    }

    /// Wait for the server thread to finish, after the client is done with it.
    pub(crate) fn finish(self) {
        self.handle.join().expect("the server finished");
    }
}

/// A server that answers with a body written in pieces.
pub(crate) struct Stream {
    /// The URL to hand the client.
    pub(crate) url: String,
    handle: JoinHandle<()>,
}

impl Stream {
    /// A chunked answer: every piece is one HTTP chunk, then the terminating chunk.
    pub(crate) fn chunked(chunks: &[&str]) -> Self {
        Self::spawn(chunks, Ending::Chunked)
    }

    /// A chunked answer that never terminates: the client blocks mid-answer.
    ///
    /// This is the shape the abort test needs — the last chunk has arrived and the next one
    /// never does, so only shutting the socket ends the read.
    pub(crate) fn stalling(chunks: &[&str]) -> Self {
        Self::spawn(chunks, Ending::Hold)
    }

    /// An answer with no `Transfer-Encoding`: it ends when the connection closes.
    pub(crate) fn closed(chunks: &[&str]) -> Self {
        Self::spawn(chunks, Ending::Close)
    }

    /// A status line this server chooses, then a short body.
    pub(crate) fn status(status_line: &'static str, body: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind a loopback port");
        let address = listener.local_addr().expect("the bound address");
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept one request");
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .expect("a read timeout");
            let mut request = [0_u8; 2048];
            let _ = stream.read(&mut request);
            let head = format!(
                "{status_line}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(body.as_bytes());
        });
        Self {
            url: format!("http://{address}/api/chat"),
            handle,
        }
    }

    fn spawn(chunks: &[&str], ending: Ending) -> Self {
        let chunks: Vec<String> = chunks.iter().map(|chunk| (*chunk).to_owned()).collect();
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind a loopback port");
        let address = listener.local_addr().expect("the bound address");
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept one request");
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .expect("a read timeout");
            let mut request = [0_u8; 2048];
            let _ = stream.read(&mut request);
            let head = match ending {
                Ending::Chunked | Ending::Hold => {
                    "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nTransfer-Encoding: chunked\r\n\r\n"
                }
                Ending::Close => {
                    "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nConnection: close\r\n\r\n"
                }
            };
            let _ = stream.write_all(head.as_bytes());
            for chunk in &chunks {
                match ending {
                    Ending::Chunked | Ending::Hold => {
                        let size = format!("{:x}\r\n", chunk.len());
                        let _ = stream.write_all(size.as_bytes());
                        let _ = stream.write_all(chunk.as_bytes());
                        let _ = stream.write_all(b"\r\n");
                    }
                    Ending::Close => {
                        let _ = stream.write_all(chunk.as_bytes());
                    }
                }
            }
            match ending {
                Ending::Chunked => {
                    let _ = stream.write_all(b"0\r\n\r\n");
                }
                Ending::Hold | Ending::Close => {}
            }
            // Hold the connection until the client closes it. An abort test asserts exactly
            // this: the read returns because the socket went away, not because the answer
            // ended.
            let mut sink = [0_u8; 64];
            let _ = stream.read(&mut sink);
        });
        Self {
            url: format!("http://{address}/api/chat"),
            handle,
        }
    }

    /// Wait for the server thread to finish, after the client is done with it.
    pub(crate) fn finish(self) {
        self.handle.join().expect("the server finished");
    }
}

/// How a streamed answer ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    /// A terminating zero-length chunk.
    Chunked,
    /// No terminator: hold the connection until the client gives up.
    Hold,
    /// No terminator and no framing: the close is the end.
    Close,
}
