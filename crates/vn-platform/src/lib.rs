//! The side effects of a desktop application, in one crate.
//!
//! `vn-core` is pure; this crate is where purity ends. Reading a file, taking a lock,
//! starting a process, opening a browser, hashing a disk image and installing a logger
//! all live here, behind interfaces small enough to reason about.
//!
//! The crate deliberately contains **no network client**: an application that promises
//! "no socket" must be able to depend on the foundation without a transport crate
//! appearing in its lockfile. `vn_net` is the separate, opt-in half.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

#[cfg(feature = "archive")]
pub mod archive;
pub mod autostart;
pub mod detect;
pub mod docker;
pub mod elevation;
pub mod git;
pub mod hash;
pub mod instance;
pub mod log;
pub mod open;
pub mod paths;
pub mod power;
pub mod runner;
pub mod store;
pub mod walk;
pub mod watch;

#[cfg(feature = "archive")]
pub use archive::{ArchiveError, ArchiveLimits, Unpacked, unpack_zip};
pub use instance::InstanceGuard;
pub use paths::Paths;
pub use store::{JsonFile, StoreError, folder_writable, write_atomic};
