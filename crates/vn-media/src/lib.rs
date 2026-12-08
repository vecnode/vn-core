//! The suite's media reader: what a link contains, and how to take a copy of it.
//!
//! Five pieces, and each one is usable without a socket:
//!
//! - [`page`] scans an HTML document for the media address a player would use, and says why
//!   a page that names none names none;
//! - [`hls`] reads a master or media playlist: its variants, its segments, and the two
//!   features a downloader must refuse (encryption and byte ranges);
//! - [`naming`] turns a response into a file name that cannot escape its folder, and picks a
//!   free one instead of replacing a file that is already there;
//! - [`download`](mod@download) is the downloader: a direct file, a page, or an HLS stream, written through
//!   a part file beside the destination and capped at every step;
//! - [`probe`](mod@probe) answers "what is in this link, before I spend 200 MB on it": a `Range` of the
//!   first and last kilobytes, and an ISO-BMFF box walk that jumps over `mdat` using its
//!   declared size instead of reading it.
//!
//! The transport is [`Fetch`], a one-method seam, and not a client. The suite has more than
//! one kind of caller: an application that may talk only to public addresses and must check
//! every redirect, a test that answers from a byte slice, and a future local host that is
//! allowed to be loopback. Putting the socket policy inside this crate would either weaken
//! the first or forbid the third; putting the format knowledge in every application is what
//! this crate replaces. A `Fetch` implementation answers a `GET` with headers and a body
//! reader, and owns its own scheme, address, redirect and TLS rules.
//!
//! Nothing here is a decoder, a transcoder or an interpreter: a download copies bytes, and
//! a probe reads box headers. There is no `yt-dlp`, no ffmpeg and no browser.

#![warn(missing_docs)]
#![forbid(unsafe_code)]
#![allow(unreachable_pub)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod download;
pub mod hls;
pub mod naming;
pub mod page;
pub mod probe;

mod error;
mod fetch;

pub use download::{Downloaded, Kind, Settings, download};
pub use error::{HlsError, MediaError, PageError};
pub use fetch::{Fetch, FetchError, Response};
pub use hls::{Playlist, Segment, Variant};
pub use page::{Evidence, Found};
pub use probe::{ProbeReport, ProbeSettings, Track, TrackKind, probe};
