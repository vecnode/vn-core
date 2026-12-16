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
//! [`Duplex::start`] adds an input stream on the same device for an engine with external input
//! channels. The input callback converts into a bounded, preallocated sample ring; the output
//! callback owns the engine timeline and consumes that ring. A short input block is zero-filled
//! and counted, and an input overrun drops the newest frame and counts it. Each stream records
//! its own callback and capture/playback instants on [`OutputStatus`]; the two stream clocks are
//! not assumed to share an origin.
//!
//! Device selection is typed ([`DeviceSelection`]): a default device, a display name, or a
//! stable backend identity backed by structured metadata from [`output_devices`]. Stream error
//! callbacks classify cpal's error kind into [`StreamError`] and record the last
//! [`StreamFailure`]; [`OutputStatus::last_error`] and [`OutputStatus::recovery_needed`] expose
//! the typed reason, and [`Output::restart`]/[`Duplex::restart`] stop the old stream and open a
//! replacement on the control side. The callback only records; it never opens a device.
//!
//! [`measure_round_trip`] is the control-side measurement core for an external loopback: it
//! correlates a known stimulus with one or more captures and reports the measured round trip,
//! the recorded external path, the resulting device path and the spread. Its [`LatencyReport`]
//! keeps the clock relation exactly as supplied; it never infers one from the captures.
//! [`Capture`] supplies the captured samples, and [`input_devices`] lists the input endpoints
//! that can be selected by identity or name.
//!
//! # What it is honest about
//!
//! - **Output, full-duplex and capture-only.** [`Output`] is output-only and refuses an engine
//!   with inputs. [`Duplex`] requires both input and output channels and pairs two cpal streams
//!   on one device. [`Capture`] records an input stream into a bounded ring for the control
//!   side, which is the surface a loopback measurement or a file adapter reads.
//! - **No sample-rate conversion.** The engine must already be built for the requested rate.
//!   A device that does not expose that rate is an error, not a silent resample, and a duplex
//!   stream requires both configs to match the engine.
//! - **No exclusive-mode or ASIO backend in this layer yet.** It uses cpal's baseline host:
//!   WASAPI (shared) on Windows, CoreAudio on macOS, ALSA on Linux. JACK/PipeWire/PulseAudio
//!   and ASIO are later, separately licensed/platform features.
//! - **No dither.** Integer device formats are converted with `dasp_sample`'s scaling; a
//!   transparent dither for integer output belongs to the next quality milestone.
//! - **Device errors are counted, not healed.** Output and input errors increment their own
//!   counts; the control side stops and rebuilds. The callback never tries to re-open a device.
//! - **No measured round-trip latency claim.** The per-stream timestamps are observations, not a
//!   measured device latency; a loopback measurement belongs to the hardware record.
//!
//! The engine ready to run is built on a control thread; [`Output`] and [`Duplex`] are created
//! off the UI thread for the same reason. The handle they return is cheap to clone. It can
//! publish parameter target values through a lossless per-parameter table, and scheduled events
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

/// Run a callback body under the allocation guard when the instrumented feature is enabled.
///
/// Without `alloc-guard` this is only a transparent call; the callback body's own contract still
/// holds. With `alloc-guard`, the binary's global allocator must be
/// `assert_no_alloc::AllocDisabler` for the guard to observe an allocation.
#[inline]
pub(crate) fn with_allocation_guard<T>(body: impl FnOnce() -> T) -> T {
    #[cfg(feature = "alloc-guard")]
    {
        assert_no_alloc::assert_no_alloc(body)
    }
    #[cfg(not(feature = "alloc-guard"))]
    {
        body()
    }
}

mod capture;
mod device;
mod duplex;
mod error;
mod latency;
mod output;
mod status;
mod tap;
mod targets;

pub use capture::{Capture, CaptureHandle, CaptureInfo, CaptureRequest};
pub use device::{
    DeviceInfo, DeviceKind, DeviceSelection, InterfaceKind, OutputDevice, input_devices, output_devices,
};
pub use duplex::{ClockRelation, Duplex, DuplexHandle, DuplexInfo, DuplexRequest, InputInfo};
pub use error::{Error, PublishError, StreamError, StreamFailure, StreamSource};
pub use latency::{LatencyReport, measure_round_trip};
pub use output::{Output, OutputHandle, OutputInfo, Request};
pub use status::{InputTiming, OutputStatus, OutputTiming};
pub use tap::OutputTapHandle;
