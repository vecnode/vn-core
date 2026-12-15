//! Typed failures from opening or driving an output stream.

use core::fmt;

/// Why an output stream or a device query failed.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The host has no default output device.
    NoOutputDevice,
    /// The named output device is not in the host's current list.
    UnknownDevice(String),
    /// The host refused to list its devices.
    DeviceQuery(String),
    /// The host has no config for this channel count and sample rate.
    UnsupportedConfig {
        /// The requested channels.
        channels: usize,
        /// The requested sample rate.
        sample_rate: u32,
    },
    /// The host offered a sample format this layer does not convert to.
    UnsupportedSampleFormat(String),
    /// The engine's output channel count cannot be opened.
    InvalidChannelCount(usize),
    /// Zero sample rate cannot open a stream.
    InvalidSampleRate(u32),
    /// A zero-frame fixed buffer cannot open a stream.
    InvalidBufferFrames(u32),
    /// The engine was built for a different sample rate than the requested stream.
    EngineSampleRate {
        /// What the engine was prepared for.
        engine: f64,
        /// What the stream was asked for.
        requested: u32,
    },
    /// The engine reads external inputs; this layer only opens output-only streams.
    EngineHasInputChannels(usize),
    /// The engine has no external input channels; a duplex stream needs at least one.
    EngineHasNoInputChannels,
    /// The engine's input channel count cannot be opened.
    InvalidInputChannelCount(usize),
    /// The host has no input config for this channel count and sample rate.
    UnsupportedInputConfig {
        /// The requested channels.
        channels: usize,
        /// The requested sample rate.
        sample_rate: u32,
    },
    /// The host offered an input sample format this layer does not convert from.
    UnsupportedInputSampleFormat(String),
    /// The input ring size is zero or smaller than one prepared block.
    InvalidInputRingFrames {
        /// The requested ring size.
        frames: u32,
        /// The smallest useful ring size.
        minimum: usize,
    },
    /// The input ring's sample capacity would overflow the address space.
    InputRingOverflow {
        /// Frames per channel requested.
        frames: usize,
        /// Channels per frame.
        channels: usize,
    },
    /// The planar input scratch would overflow the address space.
    InputBufferOverflow {
        /// Frames per prepared block.
        frames: usize,
        /// Channels per frame.
        channels: usize,
    },
    /// cpal refused to build the output stream.
    BuildStream(String),
    /// cpal refused to start the output stream.
    StartStream(String),
    /// cpal refused to build the input stream.
    BuildInputStream(String),
    /// cpal refused to start the input stream.
    StartInputStream(String),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoOutputDevice => write!(formatter, "this machine has no output audio device"),
            Self::UnknownDevice(name) => write!(formatter, "no output device named {name}"),
            Self::DeviceQuery(reason) => write!(formatter, "the audio devices could not be listed: {reason}"),
            Self::UnsupportedConfig {
                channels,
                sample_rate,
            } => write!(
                formatter,
                "the output device supports no {channels}-channel {sample_rate} Hz format"
            ),
            Self::UnsupportedSampleFormat(format) => {
                write!(
                    formatter,
                    "the output device offered an unsupported sample format: {format}"
                )
            }
            Self::InvalidChannelCount(channels) => {
                write!(
                    formatter,
                    "an engine with {channels} output channels cannot open a stream"
                )
            }
            Self::InvalidSampleRate(rate) => write!(formatter, "a {rate} Hz stream cannot be opened"),
            Self::InvalidBufferFrames(frames) => {
                write!(formatter, "a fixed buffer of {frames} frames cannot be opened")
            }
            Self::EngineSampleRate { engine, requested } => write!(
                formatter,
                "the engine is prepared for {engine} Hz but the stream was asked for {requested} Hz"
            ),
            Self::EngineHasInputChannels(channels) => write!(
                formatter,
                "the engine has {channels} external input channel(s); output-only streams cannot feed them"
            ),
            Self::EngineHasNoInputChannels => {
                write!(
                    formatter,
                    "the engine has no external input channels; use Output for an output-only stream"
                )
            }
            Self::InvalidInputChannelCount(channels) => {
                write!(
                    formatter,
                    "an engine with {channels} input channels cannot open a stream"
                )
            }
            Self::UnsupportedInputConfig {
                channels,
                sample_rate,
            } => write!(
                formatter,
                "the input device supports no {channels}-channel {sample_rate} Hz format"
            ),
            Self::UnsupportedInputSampleFormat(format) => {
                write!(
                    formatter,
                    "the input device offered an unsupported sample format: {format}"
                )
            }
            Self::InvalidInputRingFrames { frames, minimum } => write!(
                formatter,
                "an input ring of {frames} frames is too small; at least {minimum} frames are required"
            ),
            Self::InputRingOverflow { frames, channels } => write!(
                formatter,
                "an input ring of {frames} frames and {channels} channels overflows the address space"
            ),
            Self::InputBufferOverflow { frames, channels } => write!(
                formatter,
                "an input block of {frames} frames and {channels} channels overflows the address space"
            ),
            Self::BuildStream(reason) => write!(formatter, "the output stream could not be built: {reason}"),
            Self::StartStream(reason) => {
                write!(formatter, "the output stream could not be started: {reason}")
            }
            Self::BuildInputStream(reason) => {
                write!(formatter, "the input stream could not be built: {reason}")
            }
            Self::StartInputStream(reason) => {
                write!(formatter, "the input stream could not be started: {reason}")
            }
        }
    }
}

impl std::error::Error for Error {}

/// Why a control-side plan publication was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublishError {
    /// The bounded replacement queue has no room for another plan.
    ReplacementQueueFull,
    /// The fixed target table has no room for a parameter the plan declares.
    TargetTableFull,
    /// A control-side queue lock was poisoned.
    LockPoisoned,
}

impl fmt::Display for PublishError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReplacementQueueFull => {
                write!(formatter, "the audio replacement queue is full")
            }
            Self::TargetTableFull => {
                write!(
                    formatter,
                    "the target table has no room for the plan's parameters"
                )
            }
            Self::LockPoisoned => write!(formatter, "a control-side audio queue lock was poisoned"),
        }
    }
}

impl std::error::Error for PublishError {}
