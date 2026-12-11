//! vn-personal's domain.
//!
//! Everything here is deterministic and total: the same inputs produce the same outputs,
//! nothing reads a file, starts a process or opens a socket, and anything that needs
//! "now" takes it as a parameter. The requests and the native tasks live here as data, so
//! the interface can name an operation without ever seeing a path or a shell string.

// The domain is a library for the worker and for the tests: a value that only a test reads is
// still part of the contract, and the compiler cannot see that reader in a non-test build.
#![allow(dead_code)]
#![warn(missing_docs)]
#![forbid(unsafe_code)]
#![allow(unreachable_pub)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod context;
pub mod dependencies;
#[cfg(feature = "doc")]
pub mod docproc;
pub mod downloads;
pub mod library;
pub mod session;
pub mod settings;
pub mod state;
pub mod tag;
pub mod tasks;
