//! Whether a host can be reached, separated into the two facts that fail independently.
//!
//! "No internet" is three different problems: the name does not resolve, the name resolves
//! but nothing accepts a connection, or something accepts a connection and the request is
//! refused. A window that says only "offline" hides which one it is, and the person cannot
//! act on it. This module answers the first two directly; the third belongs to whoever
//! made the request.

use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

/// What a check found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reachability {
    /// Whether the name resolved.
    pub dns: bool,
    /// Whether a TCP connection was accepted.
    pub tcp: bool,
}

impl Reachability {
    /// Whether both facts hold.
    #[must_use]
    pub fn is_up(&self) -> bool {
        self.dns && self.tcp
    }

    /// A sentence for the person, or `None` when everything is up.
    #[must_use]
    pub fn sentence(&self) -> Option<&'static str> {
        match (self.dns, self.tcp) {
            (true, true) => None,
            (false, _) => Some("the name did not resolve; check the DNS or the name"),
            (true, false) => Some("the name resolved but nothing accepted the connection"),
        }
    }
}

/// Whether a name resolves to at least one address.
#[must_use]
pub fn dns_resolves(host: &str) -> bool {
    (host, 0)
        .to_socket_addrs()
        .map(|mut addresses| addresses.next().is_some())
        .unwrap_or(false)
}

/// Whether a TCP connection to `host:port` is accepted within `timeout`.
#[must_use]
pub fn tcp_reachable(host: &str, port: u16, timeout: Duration) -> bool {
    let Ok(addresses) = (host, port).to_socket_addrs() else {
        return false;
    };
    for address in addresses {
        if TcpStream::connect_timeout(&address, timeout).is_ok() {
            return true;
        }
    }
    false
}

/// Resolve and connect, reporting both facts.
#[must_use]
pub fn check(host: &str, port: u16, timeout: Duration) -> Reachability {
    let dns = dns_resolves(host);
    Reachability {
        dns,
        tcp: dns && tcp_reachable(host, port, timeout),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localhost_resolves() {
        assert!(dns_resolves("localhost"));
    }

    #[test]
    fn a_name_that_cannot_exist_does_not_resolve() {
        assert!(!dns_resolves("vn-core.invalid.example"));
    }

    #[test]
    fn a_closed_port_is_reported_as_no_tcp() {
        // Port 1 on loopback is not a service; the point is that the check returns rather
        // than hanging or panicking.
        let reachable = check("127.0.0.1", 1, Duration::from_millis(200));
        assert!(reachable.dns);
        assert!(!reachable.tcp);
        assert_eq!(
            reachable.sentence(),
            Some("the name resolved but nothing accepted the connection")
        );
    }

    #[test]
    fn up_has_no_sentence() {
        let up = Reachability { dns: true, tcp: true };
        assert!(up.is_up());
        assert_eq!(up.sentence(), None);
    }
}
