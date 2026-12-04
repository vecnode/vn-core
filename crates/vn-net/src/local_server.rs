//! A loopback server for the tests that need a real HTTP exchange.
//!
//! It answers exactly one request and then exits, which is all a download test needs. A
//! test whose code path never makes a request drops the server instead of joining it: the
//! thread is waiting in `accept` and would wait for ever.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread::JoinHandle;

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

    /// Wait for the server thread to finish, after the client is done with it.
    pub(crate) fn finish(self) {
        self.handle.join().expect("the server finished");
    }
}
