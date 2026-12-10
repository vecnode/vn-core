//! Whether a host can be reached, separated into the two facts that fail independently.
//!
//! "No internet" is three different problems: the name does not resolve, the name resolves
//! but nothing accepts a connection, or something accepts a connection and the request is
//! refused. A window that says only "offline" hides which one it is, and the person cannot
//! act on it. This module answers the first two directly; the third belongs to whoever
//! made the request.
//!
//! [`survey`] is the whole picture a Network page draws: the name lookup with how long it
//! took, three public endpoints whether they answered or not, the traffic the interfaces have
//! counted, and one [`Verdict`] derived from the two signals. The interfaces themselves are
//! *not* read here — that is `vn-sys`'s job, and pulling a system-information dependency into
//! every application that downloads a file would be a cost paid for one page. The caller adds
//! them with [`Connectivity::push_adapter`], which also keeps the traffic totals.

use std::net::{IpAddr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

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

/// The public endpoints a survey probes, in order. One answering is enough; all three
/// failing is the signal.
pub const PROBES: [&str; 3] = ["1.1.1.1:443", "8.8.8.8:53", "1.1.1.1:53"];

/// The names a survey resolves, in order: the second only when the first is refused.
pub const NAMES: [&str; 2] = ["www.microsoft.com", "one.one.one.one"];

/// How long one probe may take before the route is called black.
pub const PROBE_TIMEOUT: Duration = Duration::from_millis(1_500);

/// One network interface, as a survey reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adapter {
    /// The name the system gives the interface.
    pub name: String,
    /// Every address it holds that a person would recognise, a global IPv4 first.
    pub addresses: Vec<String>,
    /// Whether the interface itself says it can pass packets.
    pub up: bool,
    /// The largest packet it carries, in bytes.
    pub mtu: u64,
    /// The hardware address it was given; `00:00:00:00:00:00` when it has none.
    pub mac: String,
    /// Bytes it received since the system started.
    pub received: u64,
    /// Bytes it transmitted since the system started.
    pub transmitted: u64,
}

impl Adapter {
    /// The address a person would recognise, when the interface holds one.
    #[must_use]
    pub fn primary(&self) -> Option<&str> {
        self.addresses.first().map(String::as_str)
    }
}

/// A name the survey resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsAnswer {
    /// The name that was asked for.
    pub host: String,
    /// The addresses that came back, as text, sorted and without repeats.
    pub addresses: Vec<String>,
    /// How long the lookup took, in milliseconds.
    pub milliseconds: u64,
}

/// One TCP probe to a public endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Probe {
    /// The endpoint, as `1.1.1.1:443`.
    pub target: String,
    /// Whether the connection was made before the timeout.
    pub ok: bool,
    /// How long it took, in milliseconds — the timeout when it did not answer.
    pub milliseconds: u64,
}

/// What the two signals concluded.
///
/// There is no sentence on this type on purpose: a sentence is language, and the window whose
/// copy is Portuguese matches the variant and writes its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Verdict {
    /// Nothing answered and no name resolved.
    #[default]
    Offline,
    /// Names resolve, but no endpoint answered: a firewall or a route problem.
    DnsOnly,
    /// An endpoint answered, but names do not resolve: a DNS problem.
    ReachOnly,
    /// Both signals are healthy.
    Online,
}

impl Verdict {
    /// Whether the connection is fully usable.
    #[must_use]
    pub fn is_online(self) -> bool {
        matches!(self, Self::Online)
    }
}

/// The whole answer a connection survey reports.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Connectivity {
    /// Every interface the caller added.
    pub adapters: Vec<Adapter>,
    /// The name lookup, when one succeeded.
    pub dns: Option<DnsAnswer>,
    /// The probes, whether they answered or not.
    pub probes: Vec<Probe>,
    /// Bytes received on every interface since the system started.
    pub received: u64,
    /// Bytes transmitted on every interface since the system started.
    pub transmitted: u64,
    /// Packets received on every interface since the system started.
    pub packets_received: u64,
    /// Packets transmitted on every interface since the system started.
    pub packets_transmitted: u64,
    /// Receive and transmit errors the interfaces counted.
    pub errors: u64,
    /// How long the whole check took, in milliseconds.
    pub elapsed_ms: u64,
}

impl Connectivity {
    /// Whether any probe answered.
    #[must_use]
    pub fn reachable(&self) -> bool {
        self.probes.iter().any(|probe| probe.ok)
    }

    /// The interfaces that hold an address.
    #[must_use]
    pub fn connected_adapters(&self) -> usize {
        self.adapters
            .iter()
            .filter(|adapter| !adapter.addresses.is_empty())
            .count()
    }

    /// Whether a person could use this connection.
    #[must_use]
    pub fn verdict(&self) -> Verdict {
        classify(self.dns.is_some(), self.reachable())
    }

    /// Add one interface, and count its traffic in the report's totals.
    ///
    /// The counting belongs here rather than in each caller: two windows summing four
    /// counters is four places for a saturating add to be forgotten.
    pub fn push_adapter(&mut self, adapter: Adapter) {
        self.received = self.received.saturating_add(adapter.received);
        self.transmitted = self.transmitted.saturating_add(adapter.transmitted);
        self.adapters.push(adapter);
    }
}

/// The verdict from the two signals: a name resolved, an endpoint answered.
#[must_use]
pub fn classify(dns_ok: bool, reach_ok: bool) -> Verdict {
    match (dns_ok, reach_ok) {
        (true, true) => Verdict::Online,
        (true, false) => Verdict::DnsOnly,
        (false, true) => Verdict::ReachOnly,
        (false, false) => Verdict::Offline,
    }
}

/// Run the check's two network signals, timed, with no interfaces in the report yet.
///
/// The interfaces are the machine's, and `vn-sys` reads them; an application fills
/// [`Connectivity::adapters`] through [`Connectivity::push_adapter`] so this crate does not
/// pull a system-information dependency into every application that fetches a file.
#[must_use]
pub fn survey() -> Connectivity {
    let started = Instant::now();
    let mut report = Connectivity {
        dns: resolve_any(),
        probes: probe_all(),
        ..Connectivity::default()
    };
    report.elapsed_ms = elapsed_ms(started);
    report
}

/// Every address an interface holds that a person would recognise.
///
/// Windows lists a link-local IPv6 address for every interface, and a Wi-Fi card can hold
/// four addresses at once; the first one is rarely the LAN address. The global IPv4 addresses
/// come first, then the global IPv6 ones, and only then the link-local pair — all of them,
/// because "which address is this machine on" has more than one answer.
#[must_use]
pub fn usable_addresses(addresses: &[IpAddr]) -> Vec<String> {
    let mut global_v4 = Vec::new();
    let mut global_v6 = Vec::new();
    let mut link_v4 = Vec::new();
    let mut link_v6 = Vec::new();
    for address in addresses {
        match *address {
            IpAddr::V4(address) if address.is_loopback() => {}
            IpAddr::V4(address) if address.is_link_local() => link_v4.push(address.to_string()),
            IpAddr::V4(address) => global_v4.push(address.to_string()),
            IpAddr::V6(address) if address.is_loopback() => {}
            IpAddr::V6(address) if is_link_local_v6(address) => link_v6.push(address.to_string()),
            IpAddr::V6(address) => global_v6.push(address.to_string()),
        }
    }
    let mut addresses = Vec::new();
    for mut group in [global_v4, global_v6, link_v4, link_v6] {
        group.sort();
        addresses.extend(group);
    }
    addresses.dedup();
    addresses
}

/// Whether an IPv6 address is in `fe80::/10`, which is the link-local range.
fn is_link_local_v6(address: Ipv6Addr) -> bool {
    (address.segments()[0] & 0xffc0) == 0xfe80
}

/// Resolve the first name that answers, timing the lookup.
fn resolve_any() -> Option<DnsAnswer> {
    for host in NAMES {
        let started = Instant::now();
        let Ok(addresses) = (host, 443_u16).to_socket_addrs() else {
            continue;
        };
        let mut list: Vec<String> = addresses.map(|address| address.ip().to_string()).collect();
        list.sort();
        list.dedup();
        if list.is_empty() {
            continue;
        }
        return Some(DnsAnswer {
            host: host.to_owned(),
            addresses: list,
            milliseconds: elapsed_ms(started),
        });
    }
    None
}

/// Connect to every probe endpoint, keeping the time each one took.
fn probe_all() -> Vec<Probe> {
    PROBES
        .iter()
        .map(|target| {
            let started = Instant::now();
            let ok = target
                .parse::<SocketAddr>()
                .is_ok_and(|address| TcpStream::connect_timeout(&address, PROBE_TIMEOUT).is_ok());
            Probe {
                target: (*target).to_owned(),
                ok,
                milliseconds: elapsed_ms(started),
            }
        })
        .collect()
}

/// Milliseconds since an instant, saturating rather than wrapping.
fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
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

    #[test]
    fn the_two_signals_name_the_four_verdicts() {
        assert_eq!(classify(true, true), Verdict::Online);
        assert_eq!(classify(true, false), Verdict::DnsOnly);
        assert_eq!(classify(false, true), Verdict::ReachOnly);
        assert_eq!(classify(false, false), Verdict::Offline);
        assert!(Verdict::Online.is_online());
        assert!(!Verdict::DnsOnly.is_online());
    }

    fn adapter() -> Adapter {
        Adapter {
            name: "Ethernet".to_owned(),
            addresses: vec!["192.168.1.92".to_owned(), "fe80::1".to_owned()],
            up: true,
            mtu: 1500,
            mac: "aa:bb:cc:dd:ee:ff".to_owned(),
            received: 10,
            transmitted: 20,
        }
    }

    #[test]
    fn an_interface_names_its_first_address() {
        assert_eq!(adapter().primary(), Some("192.168.1.92"));
        let bare = Adapter {
            addresses: Vec::new(),
            ..adapter()
        };
        assert_eq!(bare.primary(), None);
    }

    #[test]
    fn the_traffic_an_interface_reports_is_counted_once() {
        let mut report = Connectivity::default();
        report.push_adapter(adapter());
        report.push_adapter(Adapter {
            received: 5,
            transmitted: 7,
            ..adapter()
        });
        assert_eq!(report.adapters.len(), 2, "every interface stays named");
        assert_eq!(report.received, 15);
        assert_eq!(report.transmitted, 27);
        assert_eq!(report.connected_adapters(), 2);
    }

    #[test]
    fn a_report_reaches_its_verdict_from_what_it_holds() {
        let probe = Probe {
            target: "1.1.1.1:443".to_owned(),
            ok: true,
            milliseconds: 12,
        };
        let answer = DnsAnswer {
            host: "www.microsoft.com".to_owned(),
            addresses: vec!["20.76.201.171".to_owned()],
            milliseconds: 6,
        };
        let mut report = Connectivity {
            probes: vec![probe],
            dns: Some(answer),
            ..Connectivity::default()
        };
        assert!(report.reachable());
        assert_eq!(report.verdict(), Verdict::Online);

        report.dns = None;
        assert_eq!(report.verdict(), Verdict::ReachOnly);

        report.probes[0].ok = false;
        assert_eq!(report.verdict(), Verdict::Offline);
    }

    #[test]
    fn the_usable_addresses_put_the_global_four_first() {
        let addresses: Vec<IpAddr> = [
            "fe80::1",
            "2001:db8::5",
            "127.0.0.1",
            "192.168.1.92",
            "169.254.7.7",
            "10.0.0.4",
        ]
        .iter()
        .map(|text| text.parse().expect("an address"))
        .collect();
        assert_eq!(
            usable_addresses(&addresses),
            vec![
                "10.0.0.4".to_owned(),
                "192.168.1.92".to_owned(),
                "2001:db8::5".to_owned(),
                "169.254.7.7".to_owned(),
                "fe80::1".to_owned(),
            ]
        );
        assert!(
            !usable_addresses(&addresses).contains(&"127.0.0.1".to_owned()),
            "loopback is not an address a person recognises"
        );
    }
}
