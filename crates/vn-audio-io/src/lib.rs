//! The suite's audio device layer.
//!
//! [`Output::start`] takes a prepared [`vn_audio::Engine`], opens one output stream through
//! [cpal](https://docs.rs/cpal), and moves the engine into the callback. The callback drains a
//! lock-free queue of [`vn_audio::ScheduledEvent`]s, takes the latest targets from a separate
//! lossless table, renders in sub-blocks no larger than the engine's prepared maximum, converts
//! the planar `f64` result to the negotiated device format, and publishes a few atomics for
//! meters and diagnostics. The engine retains future events, so the callback submits a drained
//! event once and never drops one merely because it belongs to a later callback. It never
//! allocates, locks, logs, opens a file or waits for another thread.
//!
//! # What it is honest about
//!
//! - **Output only.** Capture and full-duplex streams are not implemented yet; an engine with
//!   external input channels is refused.
//! - **No sample-rate conversion.** The engine must already be built for the requested rate.
//!   A device that does not expose that rate is an error, not a silent resample.
//! - **No exclusive-mode or ASIO backend in this layer yet.** It uses cpal's baseline host:
//!   WASAPI (shared) on Windows, CoreAudio on macOS, ALSA on Linux. JACK/PipeWire/PulseAudio
//!   and ASIO are later, separately licensed/platform features.
//! - **No dither.** Integer device formats are converted with `dasp_sample`'s scaling; a
//!   transparent dither for integer output belongs to the next quality milestone.
//! - **Device errors are counted, not healed.** A device change or unlinking increments the
//!   error count; the control side stops and rebuilds. It never tries to re-open a device from
//!   the callback.
//!
//! The engine ready to run is built on a control thread; [`Output`] is created off the UI
//! thread for the same reason. The handle it returns is cheap to clone. It can publish
//! parameter target values through a lossless per-parameter table, and scheduled events
//! through the bounded queue; event-queue pressure cannot remove a target.
//!
//! The handle can also publish a prepared [`vn_audio::GraphPlan`]. The callback installs at most
//! one replacement at a block boundary and returns the retired plan through a bounded queue;
//! the control side calls [`OutputHandle::reclaim_retired`] to free it. The target table is
//! fixed-capacity and keyed by stable `NodeKey`, so a plan can register new parameters and
//! surviving targets are sent again for the new plan's first block. The status also reports the
//! installed plan's compiled latency and conservative tail; the device's measured latency is
//! separate.
#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![allow(unreachable_pub)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

#[cfg(test)]
#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

mod device;
mod error;
mod output;
mod status;
mod targets;

pub use device::{OutputDevice, output_devices};
pub use error::{Error, PublishError};
pub use output::{Output, OutputHandle, OutputInfo, Request};
pub use status::OutputStatus;
