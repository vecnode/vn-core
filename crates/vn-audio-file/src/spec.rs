use crate::error::Error;

/// Limits applied to every stream and file operation.
///
/// A WAV header is untrusted input. These limits are deliberately conservative defaults and
/// may be raised by a caller that knows its content; no decode allocates from a declared size
/// before the declared size is checked against them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Largest channel count accepted.
    pub max_channels: usize,
    /// Largest block of frames accepted by one decode or encode call.
    pub max_frames_per_call: usize,
    /// Largest total frame count accepted from a stream.
    pub max_total_frames: u64,
    /// Largest file size accepted by the file adapters.
    pub max_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_channels: 64,
            max_frames_per_call: 65_536,
            max_total_frames: 1_000_000_000,
            max_bytes: 4 * 1024 * 1024 * 1024,
        }
    }
}

/// The sample encodings the WAV slice supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleFormat {
    /// Unsigned 8-bit PCM, presented as signed samples by the codec.
    Pcm8,
    /// Signed 16-bit PCM.
    Pcm16,
    /// Signed 24-bit PCM.
    Pcm24,
    /// Signed 32-bit PCM.
    Pcm32,
    /// IEEE 32-bit float.
    Float32,
    /// IEEE 64-bit float.
    Float64,
}

impl SampleFormat {
    /// Bits per stored sample.
    #[must_use]
    pub fn bits(self) -> u16 {
        match self {
            Self::Pcm8 => 8,
            Self::Pcm16 => 16,
            Self::Pcm24 => 24,
            Self::Pcm32 => 32,
            Self::Float32 => 32,
            Self::Float64 => 64,
        }
    }

    /// Bytes per stored sample.
    #[must_use]
    pub fn bytes(self) -> usize {
        usize::from(self.bits().div_ceil(8))
    }

    /// Whether the encoding stores floating-point samples.
    #[must_use]
    pub fn is_float(self) -> bool {
        matches!(self, Self::Float32 | Self::Float64)
    }

    /// The integer full-scale divisor for a PCM format; `None` for float.
    #[must_use]
    pub fn pcm_scale(self) -> Option<f64> {
        match self {
            Self::Pcm8 => Some(128.0),
            Self::Pcm16 => Some(32_768.0),
            Self::Pcm24 => Some(8_388_608.0),
            Self::Pcm32 => Some(2_147_483_648.0),
            Self::Float32 | Self::Float64 => None,
        }
    }
}

/// The rate, channel count and sample encoding of a stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioSpec {
    /// Sample rate in Hz.
    pub sample_rate: u32,
    /// Channel count.
    pub channels: usize,
    /// Sample encoding.
    pub format: SampleFormat,
}

impl AudioSpec {
    /// Build a spec and reject zero values.
    pub fn new(sample_rate: u32, channels: usize, format: SampleFormat) -> Result<Self, Error> {
        if sample_rate == 0 {
            return Err(Error::InvalidSpec {
                reason: "sample rate must be greater than zero",
            });
        }
        if channels == 0 {
            return Err(Error::InvalidSpec {
                reason: "channel count must be greater than zero",
            });
        }
        if channels > usize::from(u16::MAX) {
            return Err(Error::InvalidSpec {
                reason: "channel count must fit in the WAV header's 16-bit field",
            });
        }
        Ok(Self {
            sample_rate,
            channels,
            format,
        })
    }

    pub(crate) fn check_limits(self, limits: Limits) -> Result<(), Error> {
        if self.channels > limits.max_channels {
            return Err(Error::ChannelLimit {
                channels: self.channels,
                limit: limits.max_channels,
            });
        }
        Ok(())
    }

    pub(crate) fn block_align(self) -> Result<u16, Error> {
        let bytes = self
            .channels
            .checked_mul(self.format.bytes())
            .ok_or(Error::InvalidSpec {
                reason: "channel count times bytes per sample overflows",
            })?;
        u16::try_from(bytes).map_err(|_| Error::InvalidSpec {
            reason: "block alignment does not fit in the WAV header's 16-bit field",
        })
    }

    pub(crate) fn byte_rate(self) -> Result<u32, Error> {
        let align = u64::from(self.block_align()?);
        let rate = u64::from(self.sample_rate)
            .checked_mul(align)
            .ok_or(Error::InvalidSpec {
                reason: "byte rate overflows",
            })?;
        u32::try_from(rate).map_err(|_| Error::InvalidSpec {
            reason: "byte rate does not fit in the WAV header's 32-bit field",
        })
    }
}
