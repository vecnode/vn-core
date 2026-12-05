//! The pure foundation of the `vn-*` desktop suite.
//!
//! Nothing in this crate reads a clock, a file, an environment variable, a process or a
//! socket. Every value a program would otherwise have to fetch from the machine is
//! *passed in*, which is what makes the domain testable and what lets the same code run
//! in a window, in a CLI and in a test.
//!
//! The modules are the vocabulary the rest of the suite shares:
//!
//! - [`time`] — civil dates and ISO-8601 strings (parsed and formatted), without a time-zone
//!   database, and a distance in words as a type a window can localise;
//! - [`bytes`] — human sizes and percentages;
//! - [`load`] — the tri-state of a file that may be missing, valid or corrupt;
//! - [`job`] — the identity and outcome of background work;
//! - [`notice`] — the one sentence a window shows about what just happened;
//! - [`output`] — one line of a child process, classified;
//! - [`debounce`] and [`schedule`] — quiet periods and jittered intervals;
//! - [`target`] — the platform an asset is chosen for, as data;
//! - [`version`] — a release tag and whether it is newer;
//! - [`text`] — the strings a frame draws: cut, flattened and display-safe, without allocating
//!   on the common path;
//! - [`search`] — case and diacritic folding, and the byte range a match occupies;
//! - [`color`] — an sRGB value, its contrast, and the ink that is readable on it;
//! - [`window`] — a bounded history of samples, an exponential average and a per-second rate;
//! - [`diff`] — what appeared, what went away and what changed, in one ordered pass;
//! - [`csv`] — a table written for a spreadsheet, with the formula hazard handled and a
//!   bounded reader;
//! - [`report`] — the bounded, deduplicated list of what a parser could not use;
//! - [`glob`](mod@glob) — `*` and `?` matching that cannot backtrack exponentially and does not
//!   allocate;
//! - [`compare`] — one comparison vocabulary, with the case and absent-field policies explicit;
//! - [`lines`] — a record-per-line reader that survives a torn last line;
//! - [`hex`] — lowercase hexadecimal, and the name a digest makes;
//! - [`log`] — the level, the record and the filter of a log line, as data.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod bytes;
pub mod color;
pub mod compare;
pub mod csv;
pub mod debounce;
pub mod diff;
pub mod glob;
pub mod hex;
pub mod job;
pub mod lines;
pub mod load;
pub mod log;
pub mod notice;
pub mod output;
pub mod report;
pub mod schedule;
pub mod search;
pub mod target;
pub mod text;
pub mod time;
pub mod version;
pub mod window;

pub use bytes::{format_bytes, percent};
pub use color::Rgb;
pub use compare::{Case, Kind, Missing, Op, Rule, under};
pub use csv::{CsvError, Formula, Policy, Row};
pub use debounce::Debounce;
pub use diff::{Change, DiffError, DiffReport, Side};
pub use glob::glob;
pub use job::{JobId, JobOutcome, JobRow, Progress};
pub use load::{Load, LoadState};
pub use log::{Filter, Level, Record, parse_line};
pub use notice::{Notice, Tone};
pub use output::{LogEntry, Stream, classify, strip_ansi};
pub use report::{Problem, Problems};
pub use search::{Hit, Query, fold};
pub use target::{Arch, Os, Target};
pub use text::{elide, elide_middle, one_line, safe, shorten_path};
pub use time::{Age, AgeUnit, DateParts, Elapsed};
pub use version::Tag;
