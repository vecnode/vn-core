//! The suite's pure real-time audio engine.
//!
//! This crate is the *engine*, not the device layer and not a plugin wrapper. It owns the
//! things a standalone audio application must get right before it can make a sound:
//!
//! - [`InputBlock`] and [`OutputBlock`] are views over caller-owned planar buffers; a
//!   processor never allocates a block;
//! - [`Processor`] is one stateful unit — an oscillator, a gain, a filter, a hosted plugin;
//! - [`Engine`] compiles processors and their connections into an immutable processing order
//!   and owns every scratch buffer it needs;
//! - [`Event`] carries a parameter change at a frame offset within the block;
//! - [`Gain`], [`Sine`] and [`Signal`] are the first reference processors; `Signal` generates
//!   sine, triangle, square, sawtooth and deterministic white noise.
//!
//! # The real-time contract
//!
//! [`Engine::process`] accepts pre-built blocks and a slice of events. It performs no heap
//! allocation, takes no lock, opens no file, reads no clock and logs nothing. The graph is
//! built and `Processor::prepare` is called off the audio thread; after that the engine is
//! moved to the audio callback and owns itself. A processor implementor has the same duty:
//! [prepare](Processor::prepare) may allocate, [process](Processor::process) must not, must not
//! panic, and must finish in bounded time for the frames it was given.
//!
//! # What this crate does not do
//!
//! No devices, threads, files, sockets, clocks, MIDI I/O, decoding, resampling, plugin loading
//! or UI. Those are separate crates or layers. `vn-audio` deliberately does not depend on
//! `vn-graph`: the value graph is an authoring model, while this engine needs block buffers,
//! sample-offset events and a fixed render plan.
//!
//! Graphs are directed acyclic and ordered by insertion: a node may consume an output of an
//! earlier node or an external input, never a later node or itself. A feedback loop belongs
//! inside one processor, where its state and its delay are explicit.
#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![allow(unreachable_pub)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod block;
mod error;
mod event;
mod gain;
mod graph;
mod processor;
mod signal;
mod sine;

pub use block::{InputBlock, OutputBlock};
pub use error::{GraphError, RenderError};
pub use event::{Event, NodeId, ParameterId};
pub use gain::{GAIN, Gain};
pub use graph::{Engine, EngineBuilder, Source};
pub use processor::{PrepareContext, ProcessContext, Processor};
pub use signal::{Signal, WAVEFORM, Waveform};
pub use sine::{FREQUENCY, Sine};
