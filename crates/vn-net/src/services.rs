//! What conventionally listens on a TCP port.
//!
//! A completed connect says a socket accepted; this table says which service usually asks for
//! that socket. It is not proof: [`service`] names a convention, and the note beside the name
//! says what usually answers there rather than what answered on the host in front of you. The
//! difference is the whole reason the scan reports "answered" and not "open service", and it
//! survives here — a bare `445` on a page is a number, while `445 microsoft-ds` is a question
//! the person can act on.
//!
//! The names follow `/etc/services` where it has one. Where the registered name is not what
//! actually answers — a development server, a second web port — the table says what people
//! conventionally mean instead of an IANA label nobody uses. Nothing here opens a socket,
//! reads a clock or fetches anything: it is a table and a lookup, and the scan that found the
//! port stays the only thing that touched the network.

/// One port and what conventionally listens on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Service {
    /// The TCP port.
    pub port: u16,
    /// The conventional short name, lowercase as `/etc/services` writes it.
    pub name: &'static str,
    /// One plain sentence: what usually answers there, and why it can matter.
    pub note: &'static str,
}

/// Every port this table knows, sorted by port so a lookup can bisect it.
///
/// The order is part of what [`service`] relies on, and a test keeps it sorted, unique and
/// lowercase rather than trusting the hand that added a row.
pub const KNOWN: &[Service] = &[
    Service {
        port: 21,
        name: "ftp",
        note: "File Transfer Protocol; anonymous FTP is a file exchange nobody meant to run.",
    },
    Service {
        port: 22,
        name: "ssh",
        note: "Secure Shell; a machine that answers here accepts logins from the network.",
    },
    Service {
        port: 23,
        name: "telnet",
        note: "Telnet; an unencrypted remote shell, which almost nothing should still run.",
    },
    Service {
        port: 25,
        name: "smtp",
        note: "SMTP mail transfer; a relay that forwards for strangers is an open relay.",
    },
    Service {
        port: 53,
        name: "domain",
        note: "DNS; usually the local resolver, and one that answers anyone is worth poisoning.",
    },
    Service {
        port: 80,
        name: "http",
        note: "Unencrypted web; on a router, a printer or a NAS it is the administration page.",
    },
    Service {
        port: 110,
        name: "pop3",
        note: "POP3 mail retrieval; the older protocol, usually offered beside IMAP.",
    },
    Service {
        port: 111,
        name: "sunrpc",
        note: "Sun RPC portmapper; it names the NFS and NIS services a machine offers.",
    },
    Service {
        port: 135,
        name: "msrpc",
        note: "Microsoft RPC endpoint mapper; Windows services announce themselves through it.",
    },
    Service {
        port: 139,
        name: "netbios-ssn",
        note: "NetBIOS session service; the older Windows file-sharing path, still open beside 445.",
    },
    Service {
        port: 143,
        name: "imap",
        note: "IMAP mail retrieval; a mailbox server, and its login prompt is a guessable door.",
    },
    Service {
        port: 161,
        name: "snmp",
        note: "SNMP; a device reports its state here, and the usual read community is public.",
    },
    Service {
        port: 389,
        name: "ldap",
        note: "LDAP directory; an address book of users, sometimes readable without a login.",
    },
    Service {
        port: 443,
        name: "https",
        note: "TLS web; the ordinary encrypted web, and the port a machine is meant to expose.",
    },
    Service {
        port: 445,
        name: "microsoft-ds",
        note: "SMB file sharing; on a machine you do not administer, an open 445 is worth a question.",
    },
    Service {
        port: 587,
        name: "submission",
        note: "Mail submission; a mail client hands a message to its own server here.",
    },
    Service {
        port: 636,
        name: "ldaps",
        note: "LDAP over TLS; the same directory, encrypted.",
    },
    Service {
        port: 993,
        name: "imaps",
        note: "IMAP over TLS; the normal way a mail client reads a mailbox today.",
    },
    Service {
        port: 995,
        name: "pop3s",
        note: "POP3 over TLS; the older mail retrieval, wrapped.",
    },
    Service {
        port: 1433,
        name: "ms-sql-s",
        note: "Microsoft SQL Server; a database port that should rarely face a network it does not own.",
    },
    Service {
        port: 1723,
        name: "pptp",
        note: "PPTP VPN; an old tunnelling protocol no longer considered safe.",
    },
    Service {
        port: 1883,
        name: "mqtt",
        note: "MQTT; the message bus of home automation, often without authentication.",
    },
    Service {
        port: 2049,
        name: "nfs",
        note: "NFS; a filesystem exported over the network, usually trusting the client's word.",
    },
    Service {
        port: 3000,
        name: "development",
        note: "Usually a development web server (Node, Rails, a dashboard): a work in progress.",
    },
    Service {
        port: 3306,
        name: "mysql",
        note: "MySQL or MariaDB; a database port that should rarely face a network it does not own.",
    },
    Service {
        port: 3389,
        name: "ms-wbt-server",
        note: "Remote Desktop; a desktop session the network can reach, behind only a login.",
    },
    Service {
        port: 5000,
        name: "development",
        note: "Usually a development web server (Flask, .NET) or a NAS management page.",
    },
    Service {
        port: 5353,
        name: "mdns",
        note: "Multicast DNS; the discovery behind .local names, reaching every machine on the link.",
    },
    Service {
        port: 5432,
        name: "postgresql",
        note: "PostgreSQL; a database port that should rarely face a network it does not own.",
    },
    Service {
        port: 5601,
        name: "kibana",
        note: "Kibana; a log dashboard often left with no login in front of it.",
    },
    Service {
        port: 5900,
        name: "vnc",
        note: "VNC remote desktop (RFB); a screen shared, unencrypted in its basic form.",
    },
    Service {
        port: 6379,
        name: "redis",
        note: "Redis; an in-memory store that answers without a password until it is configured not to.",
    },
    Service {
        port: 8000,
        name: "http-alt",
        note: "Alternate web; often a second development server (Django's default is 8000).",
    },
    Service {
        port: 8080,
        name: "http-alt",
        note: "Alternate web; proxies, development servers and router administration pages.",
    },
    Service {
        port: 8081,
        name: "http-alt",
        note: "Alternate web; a second instance, a Nexus repository or a proxy admin page.",
    },
    Service {
        port: 8443,
        name: "https-alt",
        note: "Alternate TLS web; the encrypted twin of 8080.",
    },
    Service {
        port: 8888,
        name: "http-alt",
        note: "Alternate web; Jupyter notebooks and development proxies.",
    },
    Service {
        port: 9000,
        name: "php-fpm",
        note: "PHP-FPM, the FastCGI manager behind many PHP sites; Portainer and MinIO take it too.",
    },
    Service {
        port: 9090,
        name: "metrics",
        note: "Prometheus and other metric servers; often a dashboard with no login in front of it.",
    },
    Service {
        port: 9200,
        name: "elasticsearch",
        note: "Elasticsearch; a search index whose HTTP API answers without a password until configured.",
    },
    Service {
        port: 11211,
        name: "memcache",
        note: "Memcached; a cache store that answers anyone who can reach it until it is configured.",
    },
    Service {
        port: 11434,
        name: "ollama",
        note: "Ollama; the local model server this crate talks to, usually bound to the loopback address.",
    },
    Service {
        port: 27017,
        name: "mongodb",
        note: "MongoDB; a database port that, unconfigured, answers without authentication.",
    },
];

/// The service conventionally associated with `port`, or `None` when the table has no entry.
///
/// `None` means this table has never heard of the port — not that nothing listens there.
#[must_use]
pub fn service(port: u16) -> Option<Service> {
    KNOWN
        .binary_search_by_key(&port, |entry| entry.port)
        .ok()
        .and_then(|index| KNOWN.get(index).copied())
}

/// The services for `ports`, in the order given, with ports the table does not know omitted.
///
/// This is the shape a page wants: the scan's own order, with a name and a caveat beside each
/// number, and a number that stays bare rather than being guessed at.
#[must_use]
pub fn describe(ports: &[u16]) -> Vec<Service> {
    ports.iter().filter_map(|port| service(*port)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::COMMON_PORTS;

    #[test]
    fn port_445_is_microsoft_ds() {
        let found = service(445).expect("445 is in the table");
        assert_eq!(found.name, "microsoft-ds");
        assert!(
            found.note.contains("SMB"),
            "the note says what usually answers, not only a name"
        );
    }

    #[test]
    fn port_53_is_domain() {
        assert_eq!(service(53).map(|service| service.name), Some("domain"));
    }

    #[test]
    fn an_unassigned_port_has_no_service() {
        assert!(service(64999).is_none());
    }

    #[test]
    fn describe_keeps_the_order_it_was_given_and_omits_the_unknown() {
        let described = describe(&[445, 64999, 80]);
        let ports: Vec<u16> = described.iter().map(|service| service.port).collect();
        assert_eq!(ports, vec![445, 80]);
    }

    #[test]
    fn every_common_port_has_a_service() {
        let missing: Vec<u16> = COMMON_PORTS
            .iter()
            .copied()
            .filter(|port| service(*port).is_none())
            .collect();
        assert!(missing.is_empty(), "ports with no entry: {missing:?}");
    }

    #[test]
    fn the_table_is_sorted_by_port_and_names_each_port_once() {
        let ports: Vec<u16> = KNOWN.iter().map(|service| service.port).collect();
        let mut expected = ports.clone();
        expected.sort_unstable();
        expected.dedup();
        assert_eq!(ports, expected, "KNOWN is sorted and free of duplicates");
        assert!(
            KNOWN
                .iter()
                .all(|service| service.name.bytes().all(|byte| !byte.is_ascii_uppercase())),
            "names are lowercase, as /etc/services writes them"
        );
    }
}
