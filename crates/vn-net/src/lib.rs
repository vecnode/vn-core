//! The opt-in network half of the suite.
//!
//! Kept in its own crate on purpose. `vn-finance` and `vn-ranger` promise, in print, that
//! their applications contain no socket, and they enforce it by reading what their binary
//! links. A disabled *feature* would still place the transport crates in that lockfile
//! under resolver 3; a crate that is simply not a dependency does not. So the rule is
//! simple: if an application must not open a socket, it does not depend on `vn-net`.
//!
//! What it offers, all of it plain Rust over the same bounded client:
//!
//! - [`http`] — a `GET`/`POST` with the platform certificate store and a byte cap;
//! - [`cache`] — a TTL cache for answers, because a launcher that rechecks six
//!   repositories on every window is rude to the API and slow for the person;
//! - [`fetch`] — a `GET` that refuses every address this machine owns, as the
//!   `vn_media::Fetch` seam, with the policy pinned at the resolver;
//! - [`github`] — releases as data, with the one asset that names a target;
//! - [`ollama`] — a typed client for the local model server;
//! - [`stream`] — one request whose answer arrives a line at a time and can be abandoned;
//! - [`connectivity`] — whether a name resolves and whether a port answers, reported
//!   separately because they fail independently, and [`connectivity::survey`] as the whole
//!   picture a Network page draws;
//! - [`mod@scan`] — a bounded TCP port scan: a `/24` over the common ports, or one host over
//!   every port, with a fixed number of workers and a cancel that stops the next connect;
//! - [`services`] — what conventionally listens on a port, so a scan can say "445 microsoft-ds"
//!   instead of a bare number — a convention, never a claim about the host that answered.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod cache;
pub mod connectivity;
pub mod download;
pub mod fetch;
pub mod github;
pub mod http;
pub mod install;
pub mod ollama;
pub mod scan;
pub mod services;
pub mod stream;

#[cfg(test)]
pub(crate) mod local_server;

pub use cache::ResponseCache;
pub use connectivity::{Adapter, Connectivity, DnsAnswer, Probe, Reachability, Verdict, survey};
pub use download::{DownloadError, Downloaded, Request, download};
pub use fetch::{MAX_REDIRECTS, Strict, is_public};
pub use github::{Asset, OwnerKind, Release, Repo, Repository, owner_url, parse_owner, parse_repositories};
pub use http::{Client, HttpError, Reply};
pub use install::{InstallError, install_zip};
pub use ollama::{ChatDelta, ChatStats, PullProgress, ToolCall};
pub use scan::{Found, Plan, ScanError, plan as scan_plan, scan};
pub use services::{KNOWN, Service, describe, service};
pub use stream::{Abort, Endpoint, StreamError};
