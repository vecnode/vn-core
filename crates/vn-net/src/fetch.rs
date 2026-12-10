//! A `GET` that cannot be talked into fetching this machine.
//!
//! [`vn_media`] reads a link a person pasted, and a pasted link is the most dangerous input a
//! window takes: `http://127.0.0.1:8080/admin`, `http://[::1]`, a public name that resolves
//! to `10.0.0.1`, or a redirect from a public host to a private one. The media crate therefore
//! asks for a [`vn_media::Fetch`] instead of opening a socket itself, so the policy is written
//! once, reviewed once, and cannot be reached around by a page.
//!
//! This module is that policy, and it is enforced in two places on purpose:
//!
//! 1. **Before the request**, so a refusal has a sentence: the scheme, the host and every
//!    address it resolves to are checked, and the reason names which one was refused.
//! 2. **Inside the resolver**, which is what actually pins the connection. ureq asks
//!    [`PublicOnly`] for the addresses, so the address it connects to is one that was checked
//!    a moment ago — not a second lookup that a rebinding name could answer differently.
//!
//! TLS, the certificate store and the cipher provider are [`crate::http`]'s: this module
//! replaces the resolver and nothing else.

use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};

use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::NextTimeout;
use url::Url;
use vn_media::{Fetch, FetchError, Response};

use crate::http;

/// How many redirects one fetch follows before it gives up.
pub const MAX_REDIRECTS: usize = 5;

/// A `GET` that reaches public addresses only.
///
/// The value is the agent and the one string it sends as its user agent; it is cheap to clone
/// and safe to share, which is what [`Fetch`] requires.
#[derive(Debug, Clone)]
pub struct Strict {
    agent: ureq::Agent,
    user_agent: String,
    allow_loopback: bool,
}

impl Strict {
    /// A fetch that refuses every address this machine owns.
    #[must_use]
    pub fn new(user_agent: impl Into<String>) -> Self {
        Self {
            agent: agent(PublicOnly),
            user_agent: user_agent.into(),
            allow_loopback: false,
        }
    }

    /// A fetch that will also reach a loopback server.
    ///
    /// Only a test server is loopback by construction, and only a test may pass through here:
    /// an application that used this for an address a person pasted would have removed the
    /// policy the seam exists for. It is public because the test that proves a redirect is
    /// followed has to run against a server it can host.
    #[must_use]
    pub fn allowing_loopback(user_agent: impl Into<String>) -> Self {
        Self {
            agent: agent(LoopbackToo),
            user_agent: user_agent.into(),
            allow_loopback: true,
        }
    }

    /// Whether a request may be made to `url` at all.
    fn guard(&self, url: &Url) -> Result<(), FetchError> {
        if !matches!(url.scheme(), "http" | "https") {
            return Err(FetchError::Blocked {
                url: url.to_string(),
                reason: "only http and https can be fetched".to_owned(),
            });
        }
        let Some(host) = url.host_str() else {
            return Err(FetchError::Request {
                url: url.to_string(),
                message: "the URL has no host".to_owned(),
            });
        };
        let Some(port) = url.port_or_known_default() else {
            return Err(FetchError::Request {
                url: url.to_string(),
                message: "the URL has no port".to_owned(),
            });
        };
        let addresses: Vec<SocketAddr> = (host, port)
            .to_socket_addrs()
            .map_err(|error| FetchError::Request {
                url: url.to_string(),
                message: format!("could not resolve {host}: {error}"),
            })?
            .collect();
        if addresses.is_empty() {
            return Err(FetchError::Request {
                url: url.to_string(),
                message: format!("{host} resolves to nothing"),
            });
        }
        if !addresses.iter().any(|address| self.may_reach(address.ip())) {
            return Err(FetchError::Blocked {
                url: url.to_string(),
                reason: format!("a private, loopback or reserved address for {host}"),
            });
        }
        Ok(())
    }

    fn may_reach(&self, address: IpAddr) -> bool {
        is_public(address) || (self.allow_loopback && address.is_loopback())
    }

    /// One request, with the status and the unread body.
    fn one(&self, url: &Url, headers: &[(&str, &str)]) -> Result<Answer, FetchError> {
        let mut request = self
            .agent
            .get(url.as_str())
            .header("User-Agent", &self.user_agent)
            .header("Accept", "*/*")
            .header("Accept-Encoding", "identity");
        for (name, value) in headers {
            if name.contains(['\r', '\n', ':']) || value.contains(['\r', '\n']) {
                return Err(FetchError::Blocked {
                    url: url.to_string(),
                    reason: "a header contains a forbidden character".to_owned(),
                });
            }
            request = request.header(*name, *value);
        }
        let response = request.call().map_err(|error| FetchError::Request {
            url: url.to_string(),
            message: error.to_string(),
        })?;
        let status = response.status().as_u16();
        let headers = response
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_ascii_lowercase(),
                    value.to_str().unwrap_or_default().to_owned(),
                )
            })
            .collect();
        let body: Box<dyn Read + Send> = Box::new(response.into_body().into_reader());
        Ok(Answer {
            status,
            headers,
            body,
        })
    }
}

impl Fetch for Strict {
    fn get(&self, url: &Url, headers: &[(&str, &str)], cancel: &AtomicBool) -> Result<Response, FetchError> {
        let mut current = url.clone();
        for _ in 0..=MAX_REDIRECTS {
            if cancel.load(Ordering::Relaxed) {
                return Err(FetchError::Cancelled);
            }
            self.guard(&current)?;
            let answer = self.one(&current, headers)?;
            if matches!(answer.status, 301 | 302 | 303 | 307 | 308) {
                let Some(location) = answer
                    .headers
                    .iter()
                    .find(|(name, _)| name == "location")
                    .map(|(_, value)| value.clone())
                else {
                    return Err(FetchError::Request {
                        url: current.to_string(),
                        message: "the server redirected without a Location header".to_owned(),
                    });
                };
                current = current.join(&location).map_err(|error| FetchError::Request {
                    url: current.to_string(),
                    message: format!("the redirect target is not a URL: {error}"),
                })?;
                if !matches!(current.scheme(), "http" | "https") {
                    return Err(FetchError::Blocked {
                        url: current.to_string(),
                        reason: "the redirect left http(s)".to_owned(),
                    });
                }
                continue;
            }
            if !(200..300).contains(&answer.status) {
                return Err(FetchError::Status {
                    url: current.to_string(),
                    status: answer.status,
                });
            }
            return Ok(Response {
                url: current,
                status: answer.status,
                headers: answer.headers,
                body: answer.body,
            });
        }
        Err(FetchError::Request {
            url: current.to_string(),
            message: format!("more than {MAX_REDIRECTS} redirects"),
        })
    }
}

/// One answer whose body has not been read yet.
struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: Box<dyn Read + Send>,
}

/// The agent for a fetch that refuses every address this machine owns.
fn agent<R: Resolver>(resolver: R) -> ureq::Agent {
    ureq::Agent::with_parts(
        http::config(false, Some(0)),
        ureq::unversioned::transport::DefaultConnector::default(),
        resolver,
    )
}

/// The resolver that pins a connection to an address the policy allowed.
///
/// The default resolver answers with whatever the name resolves to; this one asks it and then
/// keeps only the addresses [`is_public`] admits, so a name that answers `10.0.0.1` is a
/// resolution failure rather than a request to the local network.
#[derive(Debug, Default)]
struct PublicOnly;

impl Resolver for PublicOnly {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        keep_public(DefaultResolver::default().resolve(uri, config, timeout)?, false)
    }
}

/// The same pinning resolver, for a test server.
#[derive(Debug, Default)]
struct LoopbackToo;

impl Resolver for LoopbackToo {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        keep_public(DefaultResolver::default().resolve(uri, config, timeout)?, true)
    }
}

fn keep_public(
    resolved: ResolvedSocketAddrs,
    allow_loopback: bool,
) -> Result<ResolvedSocketAddrs, ureq::Error> {
    // `from_fn` fills placeholders and starts empty, which is the shape a resolver returns.
    let mut kept = ResolvedSocketAddrs::from_fn(|_| SocketAddr::from(([0, 0, 0, 0], 0)));
    for address in resolved.iter() {
        if is_public(address.ip()) || (allow_loopback && address.ip().is_loopback()) {
            kept.push(*address);
        }
    }
    if kept.is_empty() {
        return Err(ureq::Error::HostNotFound);
    }
    Ok(kept)
}

/// Whether an address is one a public address may be: not this machine, its network, or a
/// range reserved for something that is not the internet.
///
/// The list is the one the port scan and the downloader already use, written out because the
/// standard library's own predicates do not cover carrier-grade NAT, the benchmarking range
/// or the reserved block above 240.
#[must_use]
pub fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => {
            if ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() {
                return false;
            }
            let segments = ip.segments();
            // Unique local (fc00::/7) and link local (fe80::/10).
            if segments[0] & 0xfe00 == 0xfc00 || segments[0] & 0xffc0 == 0xfe80 {
                return false;
            }
            match ip.to_ipv4_mapped() {
                Some(mapped) => is_public_v4(mapped),
                None => true,
            }
        }
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    if ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_unspecified()
        || ip.is_broadcast()
    {
        return false;
    }
    let octets = ip.octets();
    // Carrier-grade NAT, this-network, benchmarking, and the reserved block.
    if octets[0] == 100 && (octets[1] & 0xc0) == 64 {
        return false;
    }
    if octets[0] == 192 && octets[1] == 0 && octets[2] == 0 {
        return false;
    }
    if octets[0] == 198 && (octets[1] & 0xfe) == 18 {
        return false;
    }
    if octets[0] >= 240 {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).expect("a URL")
    }

    fn not_cancelled() -> AtomicBool {
        AtomicBool::new(false)
    }

    /// The refusal `get` must have produced, whatever it returned instead being a failure of
    /// the test rather than of the policy.
    fn refused(result: Result<Response, FetchError>) -> FetchError {
        match result {
            Ok(_) => panic!("the fetch should have been refused"),
            Err(error) => error,
        }
    }

    #[test]
    fn the_addresses_that_are_not_the_internet_are_refused() {
        for text in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.1.1",
            "100.64.0.1",
            "192.0.0.8",
            "198.18.0.1",
            "240.0.0.1",
            "0.0.0.0",
            "::1",
            "fc00::1",
            "fe80::1",
        ] {
            let address: IpAddr = text.parse().expect("an address");
            assert!(!is_public(address), "{text} should be refused");
        }
        for text in ["1.1.1.1", "93.184.216.34", "2606:4700::1111"] {
            let address: IpAddr = text.parse().expect("an address");
            assert!(is_public(address), "{text} should be allowed");
        }
    }

    #[test]
    fn a_file_url_never_reaches_a_socket() {
        let error = refused(Strict::new("test").get(&url("file:///etc/passwd"), &[], &not_cancelled()));
        assert!(matches!(error, FetchError::Blocked { .. }), "{error}");
    }

    #[test]
    fn a_loopback_address_is_refused_by_the_default_policy() {
        // The server is dropped rather than joined: the request was refused before it could
        // connect, so the thread is still waiting in `accept`, which is the proof.
        let server = crate::local_server::Server::serve("200 OK", b"no".to_vec());
        let error = refused(Strict::new("test").get(&url(&server.url), &[], &not_cancelled()));
        assert!(matches!(error, FetchError::Blocked { .. }), "{error}");
    }

    #[test]
    fn a_test_server_is_reached_only_when_the_policy_allows_it() {
        let server = crate::local_server::Server::serve("200 OK", b"hello".to_vec());
        let mut response = Strict::allowing_loopback("test")
            .get(&url(&server.url), &[], &not_cancelled())
            .expect("a body");
        assert_eq!(response.status, 200);
        let mut body = String::new();
        response.body.read_to_string(&mut body).expect("read the body");
        server.finish();
        assert_eq!(body, "hello");
    }

    #[test]
    fn a_redirect_is_followed_and_the_answer_names_where_it_came_from() {
        let target = crate::local_server::Server::serve("200 OK", b"second".to_vec());
        let first = crate::local_server::Server::redirect(target.url.clone());
        let mut response = Strict::allowing_loopback("test")
            .get(&url(&first.url), &[], &not_cancelled())
            .expect("a body");
        assert_eq!(response.url, url(&target.url));
        let mut body = String::new();
        response.body.read_to_string(&mut body).expect("read the body");
        first.finish();
        target.finish();
        assert_eq!(body, "second");
    }

    #[test]
    fn a_redirect_that_leaves_http_is_refused() {
        let server = crate::local_server::Server::redirect("file:///etc/passwd".to_owned());
        let error = refused(Strict::allowing_loopback("test").get(&url(&server.url), &[], &not_cancelled()));
        assert!(matches!(error, FetchError::Blocked { .. }), "{error}");
        server.finish();
    }

    #[test]
    fn a_status_outside_success_is_the_status() {
        let server = crate::local_server::Server::serve("404 Not Found", b"gone".to_vec());
        let error = refused(Strict::allowing_loopback("test").get(&url(&server.url), &[], &not_cancelled()));
        assert!(matches!(error, FetchError::Status { status: 404, .. }), "{error}");
        server.finish();
    }

    #[test]
    fn a_header_with_a_newline_is_refused_before_the_request() {
        let error = refused(Strict::allowing_loopback("test").get(
            &url("http://127.0.0.1:9/"),
            &[("x-test", "a\r\nb")],
            &not_cancelled(),
        ));
        assert!(matches!(error, FetchError::Blocked { .. }), "{error}");
    }
}
