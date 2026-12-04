//! Body signatures: a bounded hex pattern, and the `.ndb` line that carries one.
//!
//! A signature database is data from outside the program — somebody else's file, read by a
//! scanner that must not trust it. This crate is the two halves of reading one:
//!
//! - [`Pattern`] compiles the hex vocabulary (bytes, `??`, gaps, alternatives) under a
//!   [`Limits`], and matches it over a buffer under a [`Budget`];
//! - [`parse_line`] reads one `.ndb` line into a [`Signature`], and [`parse_library`] reads a
//!   whole file while reporting every line it could not use.
//!
//! There is no I/O, no clock and no `unsafe`. A caller reads the bytes of the database and the
//! bytes of the file; this crate decides whether the pattern is in the file, and what the
//! database said it was.
//!
//! The matcher has two properties that make it safe on hostile input, and both are tested:
//! every match spends from a budget, so a pattern that would cost more than the file is long
//! ends rather than hangs; and a pattern's literal prefix anchors the search, so the common
//! case is one scan of the buffer.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod ndb;
pub mod pattern;

pub use ndb::{MAX_NAME, Signature, SignatureError, Target, parse_library, parse_line};
pub use pattern::{Budget, Limits, Pattern, PatternError, Token};
