//! Optional lossless FLAC support through `flac-codec`.
//!
//! FLAC stores integer PCM, so the adapter accepts PCM 8/16/24/32-bit specs and converts at
//! the edge to and from the engine's planar `f64` blocks. The codec is never part of the
//! render callback; decode/encode stays on the control side or in an offline session.

use std::io::{Read, Seek, Write};

use flac_codec::decode::FlacSampleReader;
use flac_codec::encode::{FlacSampleWriter, Options};

use crate::error::Error;
use crate::spec::{AudioSpec, Limits, SampleFormat};
use crate::traits::{AudioDecoder, AudioEncoder};

/// A streaming FLAC decoder over any reader.
pub struct FlacDecoder<R: Read> {
    reader: FlacSampleReader<R>,
    spec: AudioSpec,
    limits: Limits,
    total_frames: Option<u64>,
    read_frames: u64,
    interleaved: Vec<i32>,
    bits: u16,
}

impl<R: Read> FlacDecoder<R> {
    /// Open a FLAC stream and validate its depth and channel count against `limits`.
    pub fn new(reader: R, limits: Limits) -> Result<Self, Error> {
        let reader = FlacSampleReader::new(reader).map_err(codec_error)?;
        let info = reader.metadata().streaminfo();
        let channels = usize::from(info.channels.get());
        let bits = u32::from(info.bits_per_sample);
        let format = match bits {
            8 => SampleFormat::Pcm8,
            16 => SampleFormat::Pcm16,
            24 => SampleFormat::Pcm24,
            32 => SampleFormat::Pcm32,
            _ => return Err(Error::UnsupportedFormat),
        };
        let spec = AudioSpec::new(info.sample_rate, channels, format)?;
        spec.check_limits(limits)?;
        let total_frames = info.total_samples.map(|count| count.get());
        if let Some(frames) = total_frames
            && frames > limits.max_total_frames
        {
            return Err(Error::TotalFrameLimit {
                frames,
                limit: limits.max_total_frames,
            });
        }
        let chunk_frames = limits.max_frames_per_call.clamp(1, 4_096);
        let interleaved = vec![0; chunk_frames.saturating_mul(channels)];
        Ok(Self {
            reader,
            spec,
            limits,
            total_frames,
            read_frames: 0,
            interleaved,
            bits: bits as u16,
        })
    }

    /// The stream's rate, channel count and encoding.
    #[must_use]
    pub fn spec(&self) -> AudioSpec {
        self.spec
    }

    /// Total frames when STREAMINFO states them.
    #[must_use]
    pub fn frames(&self) -> Option<u64> {
        self.total_frames
    }

    /// Frames not yet read, when the total is known.
    #[must_use]
    pub fn remaining_frames(&self) -> Option<u64> {
        self.total_frames
            .map(|total| total.saturating_sub(self.read_frames))
    }

    /// Decode at most `frames` frames into caller-owned planar buffers.
    pub fn read_into(&mut self, output: &mut [&mut [f64]], frames: usize) -> Result<usize, Error> {
        if output.len() != self.spec.channels {
            return Err(Error::ChannelCount {
                expected: self.spec.channels,
                got: output.len(),
            });
        }
        if frames > self.limits.max_frames_per_call {
            return Err(Error::FrameLimit {
                frames,
                limit: self.limits.max_frames_per_call,
            });
        }
        if frames == 0 {
            return Ok(0);
        }
        let count = match self.remaining_frames() {
            Some(remaining) if remaining < frames as u64 => {
                usize::try_from(remaining).map_err(|_| Error::FrameLimit {
                    frames,
                    limit: self.limits.max_frames_per_call,
                })?
            }
            _ => frames,
        };
        for (channel, buffer) in output.iter().enumerate() {
            if buffer.len() < count {
                return Err(Error::BufferTooShort {
                    channel,
                    required: count,
                    available: buffer.len(),
                });
            }
        }
        if count == 0 {
            return Ok(0);
        }
        let channels = self.spec.channels;
        let chunk_frames = self.interleaved.len() / channels;
        let scale = (1_u64 << (self.bits - 1)) as f64;
        let mut written = 0;
        while written < count {
            let chunk = (count - written).min(chunk_frames);
            let want = chunk * channels;
            let samples = self
                .reader
                .read(&mut self.interleaved[..want])
                .map_err(codec_error)?;
            if samples == 0 {
                break;
            }
            if samples % channels != 0 {
                return Err(Error::Codec(
                    "the FLAC decoder returned a partial frame".to_owned(),
                ));
            }
            let got = samples / channels;
            for frame in 0..got {
                for (channel, buffer) in output.iter_mut().enumerate() {
                    let sample = self.interleaved[frame * channels + channel];
                    buffer[written + frame] = f64::from(sample) / scale;
                }
            }
            written += got;
        }
        self.read_frames = self.read_frames.saturating_add(written as u64);
        Ok(written)
    }
}

impl<R: Read> AudioDecoder for FlacDecoder<R> {
    fn spec(&self) -> AudioSpec {
        Self::spec(self)
    }

    fn frames(&self) -> Option<u64> {
        Self::frames(self)
    }

    fn read_into(&mut self, output: &mut [&mut [f64]], frames: usize) -> Result<usize, Error> {
        Self::read_into(self, output, frames)
    }
}

/// A streaming FLAC encoder over any seekable writer.
pub struct FlacEncoder<W: Write + Seek> {
    writer: FlacSampleWriter<W>,
    spec: AudioSpec,
    limits: Limits,
    scratch: Vec<i32>,
}

impl<W: Write + Seek> FlacEncoder<W> {
    /// Create a FLAC stream with a validated integer-PCM spec.
    pub fn new(writer: W, spec: AudioSpec, limits: Limits) -> Result<Self, Error> {
        let spec = AudioSpec::new(spec.sample_rate, spec.channels, spec.format)?;
        spec.check_limits(limits)?;
        if spec.format.is_float() {
            return Err(Error::UnsupportedFormat);
        }
        if spec.channels > 8 || spec.sample_rate == 0 || spec.sample_rate >= (1 << 20) {
            return Err(Error::UnsupportedFormat);
        }
        let writer = FlacSampleWriter::new(
            writer,
            Options::default(),
            spec.sample_rate,
            u32::from(spec.format.bits()),
            spec.channels as u8,
            None,
        )
        .map_err(codec_error)?;
        let chunk_frames = limits.max_frames_per_call.clamp(1, 4_096);
        let scratch = vec![0; chunk_frames * spec.channels];
        Ok(Self {
            writer,
            spec,
            limits,
            scratch,
        })
    }

    /// The stream's rate, channel count and encoding.
    #[must_use]
    pub fn spec(&self) -> AudioSpec {
        self.spec
    }

    /// Encode one planar block. Integer inputs are rounded and clamped at the format's range.
    pub fn write_planar(&mut self, input: &[&[f64]], frames: usize) -> Result<(), Error> {
        if input.len() != self.spec.channels {
            return Err(Error::ChannelCount {
                expected: self.spec.channels,
                got: input.len(),
            });
        }
        if frames > self.limits.max_frames_per_call {
            return Err(Error::FrameLimit {
                frames,
                limit: self.limits.max_frames_per_call,
            });
        }
        for (channel, buffer) in input.iter().enumerate() {
            if buffer.len() < frames {
                return Err(Error::BufferTooShort {
                    channel,
                    required: frames,
                    available: buffer.len(),
                });
            }
        }
        let scale = self.spec.format.pcm_scale().ok_or(Error::UnsupportedFormat)?;
        let (min, max) = integer_bounds(self.spec.format);
        let channels = self.spec.channels;
        let chunk_frames = self.scratch.len() / channels;
        let mut written = 0;
        while written < frames {
            let chunk = (frames - written).min(chunk_frames);
            for frame in 0..chunk {
                for (channel, buffer) in input.iter().enumerate() {
                    let value = buffer[written + frame];
                    if !value.is_finite() {
                        return Err(Error::NonFiniteSample {
                            frame: written + frame,
                            channel,
                        });
                    }
                    let sample = (value * scale).round().clamp(min, max) as i32;
                    self.scratch[frame * channels + channel] = sample;
                }
            }
            self.writer
                .write(&self.scratch[..chunk * channels])
                .map_err(codec_error)?;
            written += chunk;
        }
        Ok(())
    }

    /// Finalize the FLAC stream and update its STREAMINFO.
    pub fn finalize(self) -> Result<(), Error> {
        self.writer.finalize().map_err(codec_error)
    }
}

impl<W: Write + Seek> AudioEncoder for FlacEncoder<W> {
    fn spec(&self) -> AudioSpec {
        Self::spec(self)
    }

    fn write_planar(&mut self, input: &[&[f64]], frames: usize) -> Result<(), Error> {
        Self::write_planar(self, input, frames)
    }
}

fn codec_error(error: flac_codec::Error) -> Error {
    Error::Codec(error.to_string())
}

fn integer_bounds(format: SampleFormat) -> (f64, f64) {
    match format {
        SampleFormat::Pcm8 => (-128.0, 127.0),
        SampleFormat::Pcm16 => (-32_768.0, 32_767.0),
        SampleFormat::Pcm24 => (-8_388_608.0, 8_388_607.0),
        SampleFormat::Pcm32 => (-2_147_483_648.0, 2_147_483_647.0),
        SampleFormat::Float32 | SampleFormat::Float64 => (-1.0, 1.0),
    }
}

#[cfg(feature = "file")]
mod files {
    use std::fs::File;
    use std::io::{BufReader, BufWriter};
    use std::path::Path;

    use super::{FlacDecoder, FlacEncoder};
    use crate::error::Error;
    use crate::spec::{AudioSpec, Limits};

    /// A FLAC file opened for bounded streaming decode.
    pub struct FileFlacDecoder {
        inner: FlacDecoder<BufReader<File>>,
    }

    impl FileFlacDecoder {
        /// Open a FLAC file and enforce the file byte limit before decode.
        pub fn open(path: impl AsRef<Path>, limits: Limits) -> Result<Self, Error> {
            let file = File::open(path)?;
            let bytes = file.metadata()?.len();
            if bytes > limits.max_bytes {
                return Err(Error::ByteLimit {
                    bytes,
                    limit: limits.max_bytes,
                });
            }
            let inner = FlacDecoder::new(BufReader::new(file), limits)?;
            Ok(Self { inner })
        }

        /// The file's rate, channel count and encoding.
        #[must_use]
        pub fn spec(&self) -> AudioSpec {
            self.inner.spec()
        }

        /// Total frames when STREAMINFO states them.
        #[must_use]
        pub fn frames(&self) -> Option<u64> {
            self.inner.frames()
        }

        /// Decode at most `frames` frames into caller-owned planar buffers.
        pub fn read_into(&mut self, output: &mut [&mut [f64]], frames: usize) -> Result<usize, Error> {
            self.inner.read_into(output, frames)
        }
    }

    /// A FLAC file opened for bounded streaming encode.
    pub struct FileFlacEncoder {
        inner: FlacEncoder<BufWriter<File>>,
    }

    impl FileFlacEncoder {
        /// Create a FLAC file with a validated integer-PCM spec.
        pub fn create(path: impl AsRef<Path>, spec: AudioSpec, limits: Limits) -> Result<Self, Error> {
            let file = File::create(path)?;
            let inner = FlacEncoder::new(BufWriter::new(file), spec, limits)?;
            Ok(Self { inner })
        }

        /// The file's rate, channel count and encoding.
        #[must_use]
        pub fn spec(&self) -> AudioSpec {
            self.inner.spec()
        }

        /// Encode one planar block.
        pub fn write_planar(&mut self, input: &[&[f64]], frames: usize) -> Result<(), Error> {
            self.inner.write_planar(input, frames)
        }

        /// Finalize and close the FLAC file.
        pub fn finalize(self) -> Result<(), Error> {
            self.inner.finalize()
        }
    }
}

#[cfg(feature = "file")]
pub use files::{FileFlacDecoder, FileFlacEncoder};

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    use crate::wav::WavEncoder;

    fn limits() -> Limits {
        Limits {
            max_channels: 8,
            max_frames_per_call: 4_096,
            max_total_frames: 1_000_000,
            max_bytes: 10_000_000,
        }
    }

    fn fixture(format: SampleFormat, channels: usize) -> (AudioSpec, Vec<Vec<f64>>) {
        let spec = AudioSpec::new(48_000, channels, format).unwrap();
        let frames = 300;
        let mut planar = vec![Vec::new(); channels];
        for (channel, buffer) in planar.iter_mut().enumerate() {
            for frame in 0..frames {
                let value = match format {
                    SampleFormat::Pcm8 => {
                        let sample = ((frame * 7 + channel as i32 * 3) % 255) - 127;
                        f64::from(sample) / 128.0
                    }
                    SampleFormat::Pcm16 => {
                        let sample = ((frame * 317 + channel as i32 * 101) % 65_535) - 32_767;
                        f64::from(sample) / 32_768.0
                    }
                    SampleFormat::Pcm24 => {
                        let sample = ((frame * 65_537 + channel as i32 * 17) % 16_777_215) - 8_388_607;
                        f64::from(sample) / 8_388_608.0
                    }
                    SampleFormat::Pcm32 => {
                        let sample = frame * 1_234_567 + channel as i32 * 7_654_321;
                        f64::from(sample) / 2_147_483_648.0
                    }
                    SampleFormat::Float32 | SampleFormat::Float64 => 0.0,
                };
                buffer.push(value);
            }
        }
        (spec, planar)
    }

    fn encode(spec: AudioSpec, planar: &[Vec<f64>]) -> Vec<u8> {
        let frames = planar.first().map_or(0, Vec::len);
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut encoder = FlacEncoder::new(&mut cursor, spec, limits()).unwrap();
            let refs: Vec<&[f64]> = planar.iter().map(Vec::as_slice).collect();
            encoder.write_planar(&refs, frames).unwrap();
            encoder.finalize().unwrap();
        }
        cursor.into_inner()
    }

    fn decode(bytes: &[u8], spec: AudioSpec) -> Vec<Vec<f64>> {
        let mut decoder = FlacDecoder::new(Cursor::new(bytes), limits()).unwrap();
        let frames = usize::try_from(decoder.frames().unwrap()).unwrap();
        let mut output = vec![vec![0.0; frames]; spec.channels];
        let mut slices: Vec<&mut [f64]> = output.iter_mut().map(Vec::as_mut_slice).collect();
        let mut read = 0;
        loop {
            let mut block: Vec<&mut [f64]> = slices.iter_mut().map(|slice| &mut slice[read..]).collect();
            let count = decoder.read_into(&mut block, 64).unwrap();
            if count == 0 {
                break;
            }
            read += count;
        }
        assert_eq!(read, frames);
        output
    }

    #[test]
    fn flac_round_trips_integer_pcm_through_the_adapter() {
        for format in [
            SampleFormat::Pcm8,
            SampleFormat::Pcm16,
            SampleFormat::Pcm24,
            SampleFormat::Pcm32,
        ] {
            for channels in [1, 2, 3] {
                let (spec, source) = fixture(format, channels);
                let bytes = encode(spec, &source);
                let decoded = decode(&bytes, spec);
                assert_eq!(decoded, source, "{format:?}, {channels} channels");
            }
        }
    }

    #[test]
    fn flac_rejects_float_specs_and_unknown_colours() {
        let spec = AudioSpec::new(48_000, 1, SampleFormat::Float32).unwrap();
        let mut cursor = Cursor::new(Vec::new());
        assert!(matches!(
            FlacEncoder::new(&mut cursor, spec, limits()),
            Err(Error::UnsupportedFormat)
        ));
        let spec = AudioSpec::new(48_000, 9, SampleFormat::Pcm16).unwrap();
        let mut cursor = Cursor::new(Vec::new());
        assert!(matches!(
            FlacEncoder::new(&mut cursor, spec, limits()),
            Err(Error::ChannelLimit { .. })
        ));
        assert!(matches!(
            FlacDecoder::new(Cursor::new(b"fLaC-not-a-stream"), limits()),
            Err(Error::Codec(_) | Error::Format(_) | Error::Io(_))
        ));
    }

    #[test]
    fn a_truncated_flac_stream_returns_a_typed_error() {
        let (spec, source) = fixture(SampleFormat::Pcm16, 2);
        let mut bytes = encode(spec, &source);
        bytes.truncate(bytes.len() / 2);
        let error = match FlacDecoder::new(Cursor::new(bytes), limits()) {
            Err(error) => error,
            Ok(mut decoder) => {
                let frames = usize::try_from(decoder.frames().unwrap_or(300)).unwrap();
                let mut output = vec![vec![0.0; frames]; spec.channels];
                let mut slices: Vec<&mut [f64]> = output.iter_mut().map(Vec::as_mut_slice).collect();
                match decoder.read_into(&mut slices, frames) {
                    Err(error) => error,
                    Ok(decoded) => panic!("truncated stream decoded {decoded} frames"),
                }
            }
        };
        assert!(matches!(error, Error::Codec(_) | Error::Format(_) | Error::Io(_)));
    }

    #[test]
    fn flac_and_wav_use_the_same_player_contract() {
        let spec = AudioSpec::new(48_000, 1, SampleFormat::Pcm16).unwrap();
        let source = vec![vec![0.25; 300]];
        let mut wav_cursor = Cursor::new(Vec::new());
        {
            let mut encoder = WavEncoder::new(&mut wav_cursor, spec, limits()).unwrap();
            encoder.write_planar(&[source[0].as_slice()], 300).unwrap();
            encoder.finalize().unwrap();
        }
        let bytes = encode(spec, &source);
        let mut wav = crate::wav::WavDecoder::new(Cursor::new(wav_cursor.get_ref()), limits()).unwrap();
        let mut flac = FlacDecoder::new(Cursor::new(&bytes), limits()).unwrap();
        assert_eq!(wav.spec(), flac.spec());
        let mut wav_out = vec![vec![0.0; 300]];
        let mut flac_out = vec![vec![0.0; 300]];
        let mut wav_slices: [&mut [f64]; 1] = [&mut wav_out[0]];
        let mut flac_slices: [&mut [f64]; 1] = [&mut flac_out[0]];
        assert_eq!(wav.read_into(&mut wav_slices, 300).unwrap(), 300);
        assert_eq!(flac.read_into(&mut flac_slices, 300).unwrap(), 300);
        assert_eq!(wav_out, flac_out);
    }
}
