//! The opt-in network half of the suite.
//!
//! Kept in its own crate on purpose. `vn-finance` and `vn-ranger` promise, in print, that
//! their applications contain no socket, and they enforce it by reading `Cargo.lock`. A
//! disabled *feature* would still place the transport crates in that lockfile under
//! resolver 3; a crate that is simply not a dependency does not. So the rule is simple:
//! if an application must not open a socket, it does not depend on `vn-net`.
//!
//! The two pieces are small: [`http`] is a bounded JSON `GET`, and [`cache`] is a TTL
//! cache for the answers, because a launcher that rechecks six repositories on every
//! window is rude to the API and slow for the person.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod cache;
pub mod http;

pub use cache::ResponseCache;
pub use http::{Client, HttpError, Reply};
