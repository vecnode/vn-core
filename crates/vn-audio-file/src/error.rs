use std::error::Error as StdError;
use std::fmt;
use std::io;

/// Everything a bounded file adapter can refuse or report.
#[derive(Debug)]
pub enum Error {
    /// A file or reader failed.
    Io(io::Error),
    /// The WAV container was malformed; the message names what hound rejected.
    Format(String),
    /// The sample encoding is not one the first codec slice supports.
    UnsupportedFormat,
    /// A spec field is zero or outside the supported range.
    InvalidSpec {
        /// What is invalid.
        reason: &'static str,
    },
    /// The caller supplied a different channel count than the stream carries.
    ChannelCount {
        /// The stream's channel count.
        expected: usize,
        /// The caller's channel count.
        got: usize,
    },
    /// A planar channel buffer is shorter than the requested block.
    BufferTooShort {
        /// The channel index.
        channel: usize,
        /// Frames the channel must hold.
        required: usize,
        /// Frames the channel actually holds.
        available: usize,
    },
    /// The requested block exceeds the contract's per-call frame limit.
    FrameLimit {
        /// Requested frames.
        frames: usize,
        /// The contract's per-call limit.
        limit: usize,
    },
    /// The stream declares more channels than the contract allows.
    ChannelLimit {
        /// Channels the stream declares.
        channels: usize,
        /// The contract's channel limit.
        limit: usize,
    },
    /// The stream declares more frames than the contract allows.
    TotalFrameLimit {
        /// Frames the stream declares.
        frames: u64,
        /// The contract's total-frame limit.
        limit: u64,
    },
    /// A file is larger than the contract's byte limit.
    ByteLimit {
        /// Bytes on disk.
        bytes: u64,
        /// The contract's byte limit.
        limit: u64,
    },
    /// A live ring was requested with a zero capacity.
    RingFrames {
        /// Requested ring capacity in frames.
        frames: usize,
    },
    /// A sample is NaN or infinite; the engine path is finite-only.
    NonFiniteSample {
        /// Frame within the block.
        frame: usize,
        /// Channel index.
        channel: usize,
    },
    /// The stream ended in the middle of a frame.
    UnfinishedFrame,
    /// The engine's rate differs from the file's rate.
    SampleRateMismatch {
        /// The engine's rate.
        engine: f64,
        /// The file's rate.
        file: u32,
    },
    /// The engine's input channel count differs from the file's count.
    EngineInputChannels {
        /// Channels the engine expects.
        expected: usize,
        /// Channels in the file.
        got: usize,
    },
    /// The engine's output channel count differs from the encoder's spec.
    EngineOutputChannels {
        /// Channels the engine writes.
        expected: usize,
        /// Channels the encoder expects.
        got: usize,
    },
    /// A recording engine must have no external inputs for this first session.
    RecordingEngineInputs {
        /// Channels the engine expects.
        channels: usize,
    },
    /// The block size is zero or exceeds the engine's prepared maximum.
    BlockFrames {
        /// Requested frames.
        frames: usize,
        /// The engine's prepared maximum.
        limit: usize,
    },
    /// The engine refused the offline block.
    Engine(vn_audio::OfflineError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "audio file I/O: {error}"),
            Self::Format(message) => write!(f, "malformed WAV: {message}"),
            Self::UnsupportedFormat => {
                write!(
                    f,
                    "unsupported WAV sample format (first slice supports PCM 8/16/24/32 and float 32)"
                )
            }
            Self::InvalidSpec { reason } => write!(f, "invalid audio spec: {reason}"),
            Self::ChannelCount { expected, got } => {
                write!(f, "channel count mismatch: expected {expected}, got {got}")
            }
            Self::BufferTooShort {
                channel,
                required,
                available,
            } => write!(
                f,
                "channel {channel} has {available} frames but the block needs {required}"
            ),
            Self::FrameLimit { frames, limit } => {
                write!(f, "block of {frames} frames exceeds the limit of {limit}")
            }
            Self::ChannelLimit { channels, limit } => {
                write!(f, "{channels} channels exceed the limit of {limit}")
            }
            Self::TotalFrameLimit { frames, limit } => {
                write!(f, "{frames} frames exceed the total limit of {limit}")
            }
            Self::ByteLimit { bytes, limit } => {
                write!(f, "file has {bytes} bytes, more than the limit of {limit}")
            }
            Self::RingFrames { frames } => {
                write!(f, "live ring capacity must be greater than zero (got {frames})")
            }
            Self::NonFiniteSample { frame, channel } => {
                write!(f, "non-finite sample at frame {frame}, channel {channel}")
            }
            Self::UnfinishedFrame => write!(f, "the stream ended in the middle of a frame"),
            Self::SampleRateMismatch { engine, file } => {
                write!(f, "engine rate {engine} Hz differs from file rate {file} Hz")
            }
            Self::EngineInputChannels { expected, got } => {
                write!(f, "engine expects {expected} input channels, file has {got}")
            }
            Self::EngineOutputChannels { expected, got } => {
                write!(f, "engine writes {expected} output channels, encoder has {got}")
            }
            Self::RecordingEngineInputs { channels } => write!(
                f,
                "the simple recording session needs an engine with no external inputs, not {channels}"
            ),
            Self::BlockFrames { frames, limit } => {
                write!(
                    f,
                    "block of {frames} frames is invalid for an engine prepared for {limit}"
                )
            }
            Self::Engine(error) => write!(f, "engine refused the offline render: {error}"),
        }
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Engine(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<hound::Error> for Error {
    fn from(error: hound::Error) -> Self {
        match error {
            hound::Error::IoError(error) => Self::Io(error),
            hound::Error::FormatError(message) => Self::Format(message.to_owned()),
            hound::Error::UnfinishedSample => Self::UnfinishedFrame,
            hound::Error::TooWide | hound::Error::InvalidSampleFormat | hound::Error::Unsupported => {
                Self::UnsupportedFormat
            }
        }
    }
}

impl From<vn_audio::OfflineError> for Error {
    fn from(error: vn_audio::OfflineError) -> Self {
        Self::Engine(error)
    }
}
