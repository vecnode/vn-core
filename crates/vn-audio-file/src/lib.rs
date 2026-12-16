//! Bounded WAV decoding and encoding, and file playback/recording through [`vn_audio::Engine`].
//!
//! The codec core works on byte slices and caller-owned planar blocks; the `file` feature adds
//! explicit file readers and writers. Codecs and files never enter the pure engine crate.
//!
//! The codec supports WAV PCM 8/16/24/32-bit and IEEE float 32/64-bit through an in-crate
//! bounded RIFF/WAVE implementation, including WAVE_FORMAT_EXTENSIBLE headers. No external WAV
//! codec dependency is used, and no hidden fallback path guesses at the format. The optional
//! `flac` feature adds lossless FLAC for integer PCM 8/16/24/32-bit through `flac-codec`; the
//! default build stays WAV-only.
//!
//! ```no_run
//! use std::io::Cursor;
//! use vn_audio_file::{AudioSpec, Limits, SampleFormat, WavDecoder, WavEncoder};
//!
//! let spec = AudioSpec::new(48_000, 2, SampleFormat::Pcm16)?;
//! let mut bytes = Cursor::new(Vec::new());
//! {
//!     let mut encoder = WavEncoder::new(&mut bytes, spec, Limits::default())?;
//!     let left = vec![0.0; 128];
//!     let right = vec![0.0; 128];
//!     encoder.write_planar(&[&left, &right], 128)?;
//!     encoder.finalize()?;
//! }
//! let mut decoder = WavDecoder::new(Cursor::new(bytes.into_inner()), Limits::default())?;
//! let mut left = vec![0.0; 64];
//! let mut right = vec![0.0; 64];
//! let frames = decoder.read_into(&mut [&mut left, &mut right], 64)?;
//! assert_eq!(frames, 64);
//! # Ok::<(), vn_audio_file::Error>(())
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![allow(unreachable_pub)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod error;
#[cfg(feature = "file")]
mod file;
#[cfg(feature = "flac")]
mod flac;
#[cfg(feature = "live")]
mod live;
mod session;
mod spec;
mod traits;
mod wav;

pub use error::Error;
#[cfg(feature = "file")]
pub use file::{FileDecoder, FileEncoder};
#[cfg(all(feature = "flac", feature = "file"))]
pub use flac::{FileFlacDecoder, FileFlacEncoder};
#[cfg(feature = "flac")]
pub use flac::{FlacDecoder, FlacEncoder};
#[cfg(feature = "live")]
pub use live::{FileSink, FileSinkHandle, FileSource, FileSourceHandle};
pub use session::{record_engine, render_wav_through_engine};
pub use spec::{AudioSpec, Limits, SampleFormat};
pub use traits::{AudioDecoder, AudioEncoder};
pub use wav::{WavDecoder, WavEncoder};
