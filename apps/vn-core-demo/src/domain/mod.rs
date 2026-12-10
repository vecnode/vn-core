//! vn-personal's domain.
//!
//! Everything here is deterministic and total: the same inputs produce the same outputs,
//! nothing reads a file, starts a process or opens a socket, and anything that needs
//! "now" takes it as a parameter. The requests and the native tasks live here as data, so
//! the interface can name an operation without ever seeing a path or a shell string.

// The caller of this module is the worker, which lands next; the allowance comes out with
// `worker.rs` rather than being left behind.
#![allow(dead_code)]
#![warn(missing_docs)]
#![forbid(unsafe_code)]
#![allow(unreachable_pub)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod dependencies;
pub mod docproc;
pub mod downloads;
pub mod library;
pub mod settings;
pub mod state;
pub mod tag;
pub mod tasks;
