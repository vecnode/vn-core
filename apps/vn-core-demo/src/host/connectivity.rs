//! The internet check, in this process rather than in a shell script.
//!
//! The signals are `vn_net::connectivity`'s: the name lookup with how long it took, three
//! public endpoints whether they answered or not, and one verdict from the two. The
//! interfaces are the machine's, so they come from `vn-sys` and are pushed into the report
//! here — which is why the network crate does not carry a system-information dependency.

use vn_net::connectivity::{Adapter, Connectivity, survey, usable_addresses};

/// Run the whole check.
#[must_use]
pub fn check() -> Connectivity {
    let mut report = survey();
    for interface in vn_sys::networks() {
        let addresses = usable_addresses(&interface.addresses);
        // An interface with no address and no traffic is not part of the answer.
        if addresses.is_empty() && interface.received == 0 {
            continue;
        }
        report.push_adapter(Adapter {
            name: interface.name,
            addresses,
            up: interface.up,
            mtu: interface.mtu,
            mac: interface.mac,
            received: interface.received,
            transmitted: interface.transmitted,
        });
    }
    report.adapters.sort_by(|left, right| left.name.cmp(&right.name));
    report
}
