//! The local network port scan, in process.
//!
//! The plan, the workers, the timeout and the cancellation are `vn_net::scan`'s: a `/24`
//! keeps to the common ports so 254 dead hosts do not become 65,535 timeouts each, and one
//! named host gets every port. What lives here is the application's part — the lines the
//! activity log shows, and the hosts the page draws.

use std::sync::atomic::{AtomicBool, Ordering};

use vn_core::output::LogEntry;
use vn_net::scan::{self, Found};

use crate::domain::state::JobOutcome;

/// How many connects run at once.
///
/// A `/24` over the common ports is 8 382 connects, and the wall clock is that number times
/// the timeout divided by this one: at 128 workers and 150 ms the worst case was ten seconds.
/// 256 halves it, and stays below the ephemeral port range a small machine keeps.
const WORKERS: usize = 256;

/// Scan the local `/24`, a `/24` the caller named, or one host.
///
/// # Errors
///
/// The local address cannot be determined, the target cannot be resolved, or it is not a
/// `/24` or a single address.
pub fn scan(
    target: Option<String>,
    report: &mut dyn FnMut(LogEntry),
    on_found: &(dyn Fn(&Found) + Sync),
    cancel: &AtomicBool,
) -> anyhow::Result<(Vec<Found>, JobOutcome)> {
    let plan = scan::plan(target.as_deref()).map_err(|error| anyhow::anyhow!("{error}"))?;
    report(LogEntry::Info("[NET] Digitalização de portos em Rust".to_owned()));
    report(LogEntry::Info(format!(
        "[NET] Alvo: {} host(s) · {} porta(s)",
        plan.hosts().len(),
        plan.ports().len()
    )));
    if plan.is_subnet() {
        report(LogEntry::Info(
            "[NET] Âmbito: os portos comuns, para uma varredura rápida da rede.".to_owned(),
        ));
    } else {
        report(LogEntry::Info(
            "[NET] Âmbito: as 65535 portas deste host.".to_owned(),
        ));
    }
    if cancel.load(Ordering::Relaxed) {
        return Ok((Vec::new(), JobOutcome::Cancelled));
    }

    let found = scan::scan_streaming(&plan, WORKERS, plan.timeout(), cancel, on_found);
    for entry in &found {
        report_line(entry, report);
    }
    let outcome = if cancel.load(Ordering::Relaxed) {
        JobOutcome::Cancelled
    } else {
        JobOutcome::Ok
    };
    Ok((found, outcome))
}

/// One result line per host, with its ports in one bracketed list.
fn report_line(entry: &Found, report: &mut dyn FnMut(LogEntry)) {
    let list = entry
        .ports
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(",");
    report(LogEntry::Info(format!("{} -> [{list}]", entry.host)));
}
