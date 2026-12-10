//! A TCP port scan, bounded by threads, ports and a cancel.
//!
//! A TCP connect is the whole probe: a port answers when the three-way handshake completes
//! and is closed when it refuses. That is also the limit of what this reports — a filtered
//! port and a closed one look the same — so the result is "answered", not "open service".
//!
//! The shape of the scan follows the question. A subnet sweep keeps to [`COMMON_PORTS`], so
//! 254 dead hosts do not become 254 × 65,535 timeouts; a single named host gets every port.
//! Workers are fixed in number and share one work list, so a fast host cannot starve a slow
//! one, and the cancel flag is checked before every connect, which is what makes a stopped
//! scan stop rather than wait for the last timeout.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

/// The ports a subnet sweep probes.
///
/// The list is the services a working home or office network actually runs: remote shells,
/// DNS, web, mail, file sharing, databases, the usual development servers, and Ollama.
pub const COMMON_PORTS: &[u16] = &[
    21, 22, 23, 25, 53, 80, 110, 111, 135, 139, 143, 443, 445, 587, 993, 995, 1433, 1723, 3000, 3306, 3389,
    5000, 5432, 5900, 6379, 8000, 8080, 8443, 8888, 9000, 9090, 11434, 27017,
];

/// The default connect timeout for a subnet sweep.
///
/// The sweep is 254 hosts times the common ports, and every port that says nothing costs the
/// whole timeout: at 300 ms and 128 workers the worst case was twenty seconds of a page saying
/// "scanning". On a local network a host that is up refuses a closed port in under a
/// millisecond, so 150 ms is generous for the one case that waits — a filtered port — and it
/// halves the wall clock.
pub const SUBNET_TIMEOUT: Duration = Duration::from_millis(150);

/// The default connect timeout for one named host.
pub const HOST_TIMEOUT: Duration = Duration::from_millis(400);

/// What a scan will do, decided before a socket is opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    hosts: Vec<IpAddr>,
    ports: Vec<u16>,
    subnet: bool,
}

impl Plan {
    /// The hosts it will probe, in order.
    #[must_use]
    pub fn hosts(&self) -> &[IpAddr] {
        &self.hosts
    }

    /// The ports it will probe on each host.
    #[must_use]
    pub fn ports(&self) -> &[u16] {
        &self.ports
    }

    /// Whether this is a `/24` sweep rather than one host.
    #[must_use]
    pub fn is_subnet(&self) -> bool {
        self.subnet
    }

    /// The timeout this plan is usually given.
    #[must_use]
    pub fn timeout(&self) -> Duration {
        if self.subnet { SUBNET_TIMEOUT } else { HOST_TIMEOUT }
    }
}

/// One host that answered, and on which ports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The host.
    pub host: IpAddr,
    /// The ports that completed a connection, sorted.
    pub ports: Vec<u16>,
}

/// Why a target could not become a plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanError {
    /// The local address could not be determined.
    LocalAddress(String),
    /// A target did not resolve.
    Resolve {
        /// What was asked for.
        target: String,
        /// The resolver's sentence.
        message: String,
    },
    /// A target resolved to no address.
    NoAddress {
        /// What was asked for.
        target: String,
    },
    /// A `/24` target is not an IPv4 address.
    NotSubnet {
        /// What was asked for.
        target: String,
    },
}

impl fmt::Display for ScanError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LocalAddress(message) => write!(formatter, "{message}"),
            Self::Resolve { target, message } => {
                write!(formatter, "could not resolve {target}: {message}")
            }
            Self::NoAddress { target } => write!(formatter, "{target} resolved to no address"),
            Self::NotSubnet { target } => write!(formatter, "not an IPv4 /24: {target}"),
        }
    }
}

impl std::error::Error for ScanError {}

/// The plan a target implies.
///
/// `None` sweeps this machine's own `/24`; `a.b.c.d/24` sweeps the named one; anything else
/// is resolved and scanned on every port.
///
/// # Errors
///
/// The local address cannot be determined, the target does not resolve, or a `/24` target is
/// not an IPv4 address.
pub fn plan(target: Option<&str>) -> Result<Plan, ScanError> {
    match target.map(str::trim).filter(|value| !value.is_empty()) {
        None => {
            let local = local_ipv4()?;
            Ok(subnet_plan(local))
        }
        Some(target) if target.ends_with("/24") => {
            let base = target.trim_end_matches("/24");
            let address: Ipv4Addr = base.parse().map_err(|_| ScanError::NotSubnet {
                target: target.to_owned(),
            })?;
            Ok(subnet_plan(address.octets()))
        }
        Some(target) => {
            let mut addresses: Vec<IpAddr> = (target, 0)
                .to_socket_addrs()
                .map_err(|error| ScanError::Resolve {
                    target: target.to_owned(),
                    message: error.to_string(),
                })?
                .map(|address| address.ip())
                .collect();
            addresses.sort_unstable();
            addresses.dedup();
            let Some(address) = addresses.into_iter().next() else {
                return Err(ScanError::NoAddress {
                    target: target.to_owned(),
                });
            };
            Ok(Plan {
                hosts: vec![address],
                ports: (1..=u16::MAX).collect(),
                subnet: false,
            })
        }
    }
}

/// The 254 usable hosts of an IPv4 `/24`, and the common ports.
fn subnet_plan(octets: [u8; 4]) -> Plan {
    let hosts = (1..=254_u8)
        .map(|last| IpAddr::V4(Ipv4Addr::new(octets[0], octets[1], octets[2], last)))
        .collect();
    Plan {
        hosts,
        ports: COMMON_PORTS.to_vec(),
        subnet: true,
    }
}

/// The primary local IPv4 address.
///
/// A UDP socket connected toward a public address sends nothing; it makes the operating
/// system choose the outbound interface, whose address is then read back.
///
/// # Errors
///
/// No outbound IPv4 interface could be determined.
pub fn local_ipv4() -> Result<[u8; 4], ScanError> {
    let socket = UdpSocket::bind("0.0.0.0:0")
        .map_err(|error| ScanError::LocalAddress(format!("could not bind a UDP socket: {error}")))?;
    socket.connect("1.1.1.1:80").map_err(|error| {
        ScanError::LocalAddress(format!("could not choose an outbound interface: {error}"))
    })?;
    match socket.local_addr() {
        Ok(address) => match address.ip() {
            IpAddr::V4(address) => Ok(address.octets()),
            IpAddr::V6(_) => Err(ScanError::LocalAddress(
                "the local address is IPv6; pass an explicit target".to_owned(),
            )),
        },
        Err(error) => Err(ScanError::LocalAddress(format!(
            "could not read the local address: {error}"
        ))),
    }
}

/// Scan the plan with `workers` threads.
///
/// Each worker takes the next range of work; a host that answers contributes one [`Found`]
/// with its ports sorted. `cancel` stops the next connect, and the result is what had been
/// found when it was set.
#[must_use]
pub fn scan(plan: &Plan, workers: usize, timeout: Duration, cancel: &AtomicBool) -> Vec<Found> {
    scan_streaming(plan, workers, timeout, cancel, &|_found| {})
}

/// The same scan, telling the caller about every host as it answers.
///
/// A sweep is thousands of connects: the hosts that answer are known long before the last dead
/// one times out, and a page that shows them as they arrive is a page that is working.
#[must_use]
pub fn scan_streaming(
    plan: &Plan,
    workers: usize,
    timeout: Duration,
    cancel: &AtomicBool,
    on_found: &(dyn Fn(&Found) + Sync),
) -> Vec<Found> {
    let hosts = plan.hosts();
    let ports = plan.ports();
    if hosts.is_empty() || ports.is_empty() || cancel.load(Ordering::Relaxed) {
        return Vec::new();
    }
    // One task per host for a sweep; for a single host, a chunk of ports per task, so 65,535
    // connects are spread instead of landing in one thread's lap.
    let tasks: Vec<(usize, usize, usize)> = if plan.is_subnet() {
        (0..hosts.len()).map(|host| (host, 0, ports.len())).collect()
    } else {
        let chunk = ports.len().div_ceil(256).max(1);
        (0..ports.len())
            .step_by(chunk)
            .map(|start| (0, start, (start + chunk).min(ports.len())))
            .collect()
    };
    let next = AtomicUsize::new(0);
    let found = Mutex::new(Vec::new());
    let workers = workers.max(1).min(tasks.len());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                let mut mine = Vec::new();
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some((host, start, end)) = tasks.get(index).copied() else {
                        break;
                    };
                    let address = hosts[host];
                    let answered = probe(address, &ports[start..end], timeout, cancel);
                    if !answered.is_empty() {
                        let entry = Found {
                            host: address,
                            ports: answered,
                        };
                        mine.push(entry.clone());
                        on_found(&entry);
                    }
                }
                if let Ok(mut all) = found.lock() {
                    all.extend(mine);
                }
            });
        }
    });
    let mut found = found.into_inner().unwrap_or_default();
    for entry in &mut found {
        entry.ports.sort_unstable();
        entry.ports.dedup();
    }
    found.sort_by_key(|entry| entry.host);
    found
}

/// Probe one range of ports on one host.
fn probe(address: IpAddr, ports: &[u16], timeout: Duration, cancel: &AtomicBool) -> Vec<u16> {
    let mut answered = Vec::new();
    for port in ports {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if TcpStream::connect_timeout(&SocketAddr::new(address, *port), timeout).is_ok() {
            answered.push(*port);
        }
    }
    answered
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn a_scan_stopped_before_it_starts_reports_nothing() {
        use std::sync::atomic::AtomicUsize;
        let plan = plan(Some("127.0.0.1")).expect("a plan");
        let cancel = AtomicBool::new(true);
        let seen = AtomicUsize::new(0);
        let found = scan_streaming(&plan, 8, Duration::from_millis(10), &cancel, &|_| {
            seen.fetch_add(1, Ordering::Relaxed);
        });
        assert!(found.is_empty());
        assert_eq!(seen.load(Ordering::Relaxed), 0, "a stopped scan answers nothing");
    }

    #[test]
    fn the_common_ports_are_sorted_and_unique() {
        let mut sorted = COMMON_PORTS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted, COMMON_PORTS.to_vec());
    }

    #[test]
    fn a_subnet_plan_is_the_254_usable_hosts_of_its_slash_24() {
        let plan = plan(Some("192.168.7.9/24")).expect("a plan");
        assert!(plan.is_subnet());
        assert_eq!(plan.hosts().len(), 254);
        assert_eq!(plan.hosts()[0].to_string(), "192.168.7.1");
        assert_eq!(plan.hosts()[253].to_string(), "192.168.7.254");
        assert_eq!(plan.ports(), COMMON_PORTS);
    }

    #[test]
    fn a_target_that_is_not_a_slash_24_is_refused() {
        assert!(matches!(
            plan(Some("not-an-address/24")),
            Err(ScanError::NotSubnet { .. })
        ));
    }

    #[test]
    fn a_scan_finds_the_port_that_is_listening() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a listener");
        let open = listener.local_addr().expect("an address").port();
        // A port nobody is listening on: bind one and drop it, so it is refused rather than
        // filtered.
        let closed = {
            let other = TcpListener::bind("127.0.0.1:0").expect("a second listener");
            other.local_addr().expect("an address").port()
        };
        let plan = Plan {
            hosts: vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
            ports: vec![open, closed],
            subnet: false,
        };
        let found = scan(&plan, 2, Duration::from_millis(300), &AtomicBool::new(false));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].ports, vec![open]);
        drop(listener);
    }

    #[test]
    fn a_cancelled_scan_opens_nothing() {
        let plan = Plan {
            hosts: vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
            ports: vec![1, 2, 3],
            subnet: false,
        };
        let cancel = AtomicBool::new(true);
        assert!(scan(&plan, 2, Duration::from_millis(50), &cancel).is_empty());
    }
}
