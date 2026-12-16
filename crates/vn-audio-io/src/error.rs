//! Typed failures from opening or driving an output stream.

use core::fmt;

/// Why an output stream or a device query failed.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The host has no default output device.
    NoOutputDevice,
    /// The host has no default input device.
    NoInputDevice,
    /// The named output device is not in the host's current list.
    UnknownDevice(String),
    /// The device identity is not in the host's current list.
    UnknownDeviceId(String),
    /// The named input device is not in the host's current list.
    UnknownInputDevice(String),
    /// The input device identity is not in the host's current list.
    UnknownInputDeviceId(String),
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
    /// An output tap was requested with a zero-frame ring.
    InvalidTapFrames(usize),
    /// The output tap's sample capacity would overflow the address space.
    TapRingOverflow {
        /// Frames per channel requested.
        frames: usize,
        /// Channels per frame.
        channels: usize,
    },
    /// The output tap's planar outputs do not match its channel count.
    TapChannelCount {
        /// Channels the tap produces.
        expected: usize,
        /// Channels the caller passed.
        got: usize,
    },
    /// One of the output tap's planar buffers is shorter than the requested frames.
    TapBufferTooShort {
        /// The offending channel.
        channel: usize,
        /// Frames requested.
        required: usize,
        /// Frames the buffer holds.
        available: usize,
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
            Self::NoInputDevice => write!(formatter, "this machine has no input audio device"),
            Self::UnknownDevice(name) => write!(formatter, "no output device named {name}"),
            Self::UnknownDeviceId(id) => write!(formatter, "no audio device with identity {id}"),
            Self::UnknownInputDevice(name) => write!(formatter, "no input device named {name}"),
            Self::UnknownInputDeviceId(id) => write!(formatter, "no input device with identity {id}"),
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
            Self::InvalidTapFrames(frames) => {
                write!(formatter, "an output tap of {frames} frames cannot be empty")
            }
            Self::TapRingOverflow { frames, channels } => write!(
                formatter,
                "an output tap of {frames} frames and {channels} channels overflows the address space"
            ),
            Self::TapChannelCount { expected, got } => write!(
                formatter,
                "the output tap has {expected} channel(s) but {got} planar buffer(s) were supplied"
            ),
            Self::TapBufferTooShort {
                channel,
                required,
                available,
            } => write!(
                formatter,
                "the output tap buffer for channel {channel} needs {required} frames but holds {available}"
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

/// A stream error classified from the host's error kind.
///
/// This is an observation for the control side, not a recovery policy. The callback records the
/// kind on [`crate::OutputStatus`] and returns; it never reopens a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamError {
    /// The device is temporarily busy.
    DeviceBusy,
    /// The active audio route changed; the host may have rerouted the stream.
    DeviceChanged,
    /// The selected device is no longer available.
    DeviceNotAvailable,
    /// The audio host or server is no longer available.
    HostUnavailable,
    /// The host reported invalid input.
    InvalidInput,
    /// The host denied access to the device.
    PermissionDenied,
    /// The host refused a real-time scheduling promotion.
    RealtimeDenied,
    /// An operating-system resource limit was reached.
    ResourceExhausted,
    /// The stream configuration is no longer valid.
    StreamInvalidated,
    /// The requested stream configuration is not supported.
    UnsupportedConfig,
    /// The requested operation is not supported.
    UnsupportedOperation,
    /// A buffer underrun or overrun occurred.
    Xrun,
    /// The backend returned an error it did not classify further.
    BackendError,
    /// An error this layer does not classify further.
    Other,
}

impl StreamError {
    /// Classify one cpal error kind without losing the typed reason.
    pub(crate) fn from_cpal(kind: cpal::ErrorKind) -> Self {
        match kind {
            cpal::ErrorKind::DeviceBusy => Self::DeviceBusy,
            cpal::ErrorKind::DeviceChanged => Self::DeviceChanged,
            cpal::ErrorKind::DeviceNotAvailable => Self::DeviceNotAvailable,
            cpal::ErrorKind::HostUnavailable => Self::HostUnavailable,
            cpal::ErrorKind::InvalidInput => Self::InvalidInput,
            cpal::ErrorKind::PermissionDenied => Self::PermissionDenied,
            cpal::ErrorKind::RealtimeDenied => Self::RealtimeDenied,
            cpal::ErrorKind::ResourceExhausted => Self::ResourceExhausted,
            cpal::ErrorKind::StreamInvalidated => Self::StreamInvalidated,
            cpal::ErrorKind::UnsupportedConfig => Self::UnsupportedConfig,
            cpal::ErrorKind::UnsupportedOperation => Self::UnsupportedOperation,
            cpal::ErrorKind::Xrun => Self::Xrun,
            cpal::ErrorKind::BackendError => Self::BackendError,
            _ => Self::Other,
        }
    }

    /// Whether a control-side stop and rebuild is a reasonable response.
    ///
    /// This is advice, not an automatic action: the owner decides. `DeviceChanged` is reported
    /// but does not itself require a rebuild; the host may have rerouted the stream. A
    /// default-device change is followed only by a control-side decision.
    #[must_use]
    pub fn suggests_rebuild(self) -> bool {
        matches!(
            self,
            Self::DeviceBusy
                | Self::DeviceNotAvailable
                | Self::HostUnavailable
                | Self::PermissionDenied
                | Self::ResourceExhausted
                | Self::StreamInvalidated
        )
    }

    pub(crate) fn code(self) -> u8 {
        match self {
            Self::DeviceBusy => 1,
            Self::DeviceChanged => 2,
            Self::DeviceNotAvailable => 3,
            Self::HostUnavailable => 4,
            Self::InvalidInput => 5,
            Self::PermissionDenied => 6,
            Self::RealtimeDenied => 7,
            Self::ResourceExhausted => 8,
            Self::StreamInvalidated => 9,
            Self::UnsupportedConfig => 10,
            Self::UnsupportedOperation => 11,
            Self::Xrun => 12,
            Self::BackendError => 13,
            Self::Other => 14,
        }
    }

    pub(crate) fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::DeviceBusy),
            2 => Some(Self::DeviceChanged),
            3 => Some(Self::DeviceNotAvailable),
            4 => Some(Self::HostUnavailable),
            5 => Some(Self::InvalidInput),
            6 => Some(Self::PermissionDenied),
            7 => Some(Self::RealtimeDenied),
            8 => Some(Self::ResourceExhausted),
            9 => Some(Self::StreamInvalidated),
            10 => Some(Self::UnsupportedConfig),
            11 => Some(Self::UnsupportedOperation),
            12 => Some(Self::Xrun),
            13 => Some(Self::BackendError),
            14 => Some(Self::Other),
            _ => None,
        }
    }
}

/// Which stream a stream error came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamSource {
    /// The output stream.
    Output,
    /// The input stream.
    Input,
}

impl StreamSource {
    pub(crate) fn code(self) -> u8 {
        match self {
            Self::Output => 1,
            Self::Input => 2,
        }
    }

    pub(crate) fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Output),
            2 => Some(Self::Input),
            _ => None,
        }
    }
}

/// The most recent classified stream error and which stream reported it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamFailure {
    /// The stream that reported the error.
    pub source: StreamSource,
    /// The classified reason.
    pub kind: StreamError,
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cpal_error_kind_is_classified_and_round_trips() {
        let cases = [
            (cpal::ErrorKind::DeviceBusy, StreamError::DeviceBusy),
            (cpal::ErrorKind::DeviceChanged, StreamError::DeviceChanged),
            (
                cpal::ErrorKind::DeviceNotAvailable,
                StreamError::DeviceNotAvailable,
            ),
            (cpal::ErrorKind::HostUnavailable, StreamError::HostUnavailable),
            (cpal::ErrorKind::InvalidInput, StreamError::InvalidInput),
            (cpal::ErrorKind::PermissionDenied, StreamError::PermissionDenied),
            (cpal::ErrorKind::RealtimeDenied, StreamError::RealtimeDenied),
            (cpal::ErrorKind::ResourceExhausted, StreamError::ResourceExhausted),
            (cpal::ErrorKind::StreamInvalidated, StreamError::StreamInvalidated),
            (cpal::ErrorKind::UnsupportedConfig, StreamError::UnsupportedConfig),
            (
                cpal::ErrorKind::UnsupportedOperation,
                StreamError::UnsupportedOperation,
            ),
            (cpal::ErrorKind::Xrun, StreamError::Xrun),
            (cpal::ErrorKind::BackendError, StreamError::BackendError),
            (cpal::ErrorKind::Other, StreamError::Other),
        ];
        for (cpal_kind, expected) in cases {
            let classified = StreamError::from_cpal(cpal_kind);
            assert_eq!(classified, expected);
            assert_eq!(StreamError::from_code(classified.code()), Some(expected));
        }
        assert_eq!(StreamError::from_code(0), None);
        assert_eq!(StreamError::from_code(u8::MAX), None);
    }

    #[test]
    fn rebuild_advice_is_conservative_and_never_automatic() {
        assert!(StreamError::DeviceNotAvailable.suggests_rebuild());
        assert!(StreamError::StreamInvalidated.suggests_rebuild());
        assert!(!StreamError::DeviceChanged.suggests_rebuild());
        assert!(!StreamError::RealtimeDenied.suggests_rebuild());
        assert!(!StreamError::Xrun.suggests_rebuild());
        assert!(!StreamError::Other.suggests_rebuild());
        assert_eq!(
            StreamSource::from_code(StreamSource::Output.code()),
            Some(StreamSource::Output)
        );
        assert_eq!(
            StreamSource::from_code(StreamSource::Input.code()),
            Some(StreamSource::Input)
        );
        assert_eq!(StreamSource::from_code(0), None);
    }
}
