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

/// The sample encodings the first WAV slice supports.
///
/// `hound` supports integer PCM through 32 bits and 32-bit IEEE float. A 64-bit float WAV is
/// refused rather than decoded through a second codec path; extending that is future work when
/// a real use needs it.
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
        }
    }

    /// Whether the encoding stores floating-point samples.
    #[must_use]
    pub fn is_float(self) -> bool {
        matches!(self, Self::Float32)
    }

    /// The integer full-scale divisor for a PCM format; `None` for float.
    #[must_use]
    pub fn pcm_scale(self) -> Option<f64> {
        match self {
            Self::Pcm8 => Some(128.0),
            Self::Pcm16 => Some(32_768.0),
            Self::Pcm24 => Some(8_388_608.0),
            Self::Pcm32 => Some(2_147_483_648.0),
            Self::Float32 => None,
        }
    }

    fn from_hound(format: hound::SampleFormat, bits: u16) -> Option<Self> {
        match (format, bits) {
            (hound::SampleFormat::Int, 8) => Some(Self::Pcm8),
            (hound::SampleFormat::Int, 16) => Some(Self::Pcm16),
            (hound::SampleFormat::Int, 24) => Some(Self::Pcm24),
            (hound::SampleFormat::Int, 32) => Some(Self::Pcm32),
            (hound::SampleFormat::Float, 32) => Some(Self::Float32),
            _ => None,
        }
    }

    fn to_hound(self) -> (hound::SampleFormat, u16) {
        match self {
            Self::Pcm8 => (hound::SampleFormat::Int, 8),
            Self::Pcm16 => (hound::SampleFormat::Int, 16),
            Self::Pcm24 => (hound::SampleFormat::Int, 24),
            Self::Pcm32 => (hound::SampleFormat::Int, 32),
            Self::Float32 => (hound::SampleFormat::Float, 32),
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

    pub(crate) fn hound_spec(self) -> hound::WavSpec {
        let (sample_format, bits_per_sample) = self.format.to_hound();
        hound::WavSpec {
            channels: self.channels as u16,
            sample_rate: self.sample_rate,
            bits_per_sample,
            sample_format,
        }
    }

    pub(crate) fn from_hound(spec: hound::WavSpec) -> Result<Self, Error> {
        let format = SampleFormat::from_hound(spec.sample_format, spec.bits_per_sample)
            .ok_or(Error::UnsupportedFormat)?;
        Self::new(spec.sample_rate, usize::from(spec.channels), format)
    }
}
