use std::io::{Read, Seek, Write};

use crate::error::Error;
use crate::spec::{AudioSpec, Limits, SampleFormat};

/// A streaming bounded WAV decoder over any reader.
///
/// The reader is pulled one frame block at a time; no allocation is sized from the header's
/// duration. `hound` owns the RIFF parsing and the sample-format conversion.
pub struct WavDecoder<R: Read> {
    reader: hound::WavReader<R>,
    spec: AudioSpec,
    limits: Limits,
    total_frames: u64,
    read_frames: u64,
}

impl<R: Read> WavDecoder<R> {
    /// Open a WAV stream and validate its format against `limits`.
    pub fn new(reader: R, limits: Limits) -> Result<Self, Error> {
        let reader = hound::WavReader::new(reader)?;
        let spec = AudioSpec::from_hound(reader.spec())?;
        spec.check_limits(limits)?;
        let total_frames = u64::from(reader.duration());
        if total_frames > limits.max_total_frames {
            return Err(Error::TotalFrameLimit {
                frames: total_frames,
                limit: limits.max_total_frames,
            });
        }
        Ok(Self {
            reader,
            spec,
            limits,
            total_frames,
            read_frames: 0,
        })
    }

    /// The stream's rate, channel count and encoding.
    #[must_use]
    pub fn spec(&self) -> AudioSpec {
        self.spec
    }

    /// Frames the header declares.
    #[must_use]
    pub fn frames(&self) -> u64 {
        self.total_frames
    }

    /// Frames not yet read.
    #[must_use]
    pub fn remaining_frames(&self) -> u64 {
        self.total_frames.saturating_sub(self.read_frames)
    }

    /// Decode at most `frames` frames into caller-owned planar buffers.
    ///
    /// Returns the number of frames written. A short result means end of stream; a short
    /// output buffer or a block above `limits.max_frames_per_call` is a typed error.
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
        let remaining = self.remaining_frames();
        let count = if remaining < frames as u64 {
            usize::try_from(remaining).map_err(|_| Error::FrameLimit {
                frames,
                limit: self.limits.max_frames_per_call,
            })?
        } else {
            frames
        };
        if count == 0 {
            return Ok(0);
        }
        for (channel, buffer) in output.iter().enumerate() {
            if buffer.len() < count {
                return Err(Error::BufferTooShort {
                    channel,
                    required: count,
                    available: buffer.len(),
                });
            }
        }

        let count = match self.spec.format {
            SampleFormat::Pcm8 => read_block::<i32, _, _>(&mut self.reader, count, output, |sample| {
                f64::from(sample) / 128.0
            })?,
            SampleFormat::Pcm16 => read_block::<i32, _, _>(&mut self.reader, count, output, |sample| {
                f64::from(sample) / 32_768.0
            })?,
            SampleFormat::Pcm24 => read_block::<i32, _, _>(&mut self.reader, count, output, |sample| {
                f64::from(sample) / 8_388_608.0
            })?,
            SampleFormat::Pcm32 => read_block::<i32, _, _>(&mut self.reader, count, output, |sample| {
                f64::from(sample) / 2_147_483_648.0
            })?,
            SampleFormat::Float32 => read_block::<f32, _, _>(&mut self.reader, count, output, f64::from)?,
        };
        self.read_frames += count as u64;
        Ok(count)
    }
}

fn read_block<S, R, F>(
    reader: &mut hound::WavReader<R>,
    frames: usize,
    output: &mut [&mut [f64]],
    convert: F,
) -> Result<usize, Error>
where
    S: hound::Sample,
    R: Read,
    F: Fn(S) -> f64,
{
    let mut samples = reader.samples::<S>();
    let mut read = 0;
    for frame in 0..frames {
        for (channel, buffer) in output.iter_mut().enumerate() {
            match samples.next() {
                Some(Ok(sample)) => {
                    let value = convert(sample);
                    if !value.is_finite() {
                        return Err(Error::NonFiniteSample { frame, channel });
                    }
                    buffer[frame] = value;
                }
                Some(Err(error)) => return Err(Error::from(error)),
                None if channel == 0 => return Ok(read),
                None => return Err(Error::UnfinishedFrame),
            }
        }
        read += 1;
    }
    Ok(read)
}

/// A streaming bounded WAV encoder over any seekable writer.
pub struct WavEncoder<W: Write + Seek> {
    writer: hound::WavWriter<W>,
    spec: AudioSpec,
    limits: Limits,
}

impl<W: Write + Seek> WavEncoder<W> {
    /// Start a WAV stream with a validated spec.
    pub fn new(writer: W, spec: AudioSpec, limits: Limits) -> Result<Self, Error> {
        let spec = AudioSpec::new(spec.sample_rate, spec.channels, spec.format)?;
        spec.check_limits(limits)?;
        let writer = hound::WavWriter::new(writer, spec.hound_spec())?;
        Ok(Self { writer, spec, limits })
    }

    /// The stream's rate, channel count and encoding.
    #[must_use]
    pub fn spec(&self) -> AudioSpec {
        self.spec
    }

    /// Encode one planar block. Frames outside the integer range are clamped; non-finite
    /// samples are refused.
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
        for frame in 0..frames {
            for (channel, buffer) in input.iter().enumerate() {
                let value = buffer[frame];
                if !value.is_finite() {
                    return Err(Error::NonFiniteSample { frame, channel });
                }
                match self.spec.format {
                    SampleFormat::Float32 => {
                        let value = value as f32;
                        if !value.is_finite() {
                            return Err(Error::NonFiniteSample { frame, channel });
                        }
                        self.writer.write_sample::<f32>(value)?;
                    }
                    format => {
                        let Some(scale) = format.pcm_scale() else {
                            return Err(Error::UnsupportedFormat);
                        };
                        let (min, max) = integer_bounds(format);
                        let value = (value * scale).round().clamp(min, max) as i32;
                        self.writer.write_sample::<i32>(value)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Finalize the RIFF header and release the writer.
    pub fn finalize(self) -> Result<(), Error> {
        self.writer.finalize()?;
        Ok(())
    }
}

fn integer_bounds(format: SampleFormat) -> (f64, f64) {
    match format {
        SampleFormat::Pcm8 => (-128.0, 127.0),
        SampleFormat::Pcm16 => (-32_768.0, 32_767.0),
        SampleFormat::Pcm24 => (-8_388_608.0, 8_388_607.0),
        SampleFormat::Pcm32 => (-2_147_483_648.0, 2_147_483_647.0),
        SampleFormat::Float32 => (-1.0, 1.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn limits() -> Limits {
        Limits {
            max_channels: 8,
            max_frames_per_call: 4_096,
            max_total_frames: 1_000_000,
            max_bytes: 1_000_000,
        }
    }

    fn encode(spec: AudioSpec, planar: &[Vec<f64>]) -> Vec<u8> {
        let frames = planar.first().map_or(0, Vec::len);
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut encoder = WavEncoder::new(&mut cursor, spec, limits()).unwrap();
            let refs: Vec<&[f64]> = planar.iter().map(Vec::as_slice).collect();
            encoder.write_planar(&refs, frames).unwrap();
            encoder.finalize().unwrap();
        }
        cursor.into_inner()
    }

    fn decode_all(bytes: &[u8], spec: AudioSpec) -> Vec<Vec<f64>> {
        let mut decoder = WavDecoder::new(Cursor::new(bytes), limits()).unwrap();
        let frames = decoder.frames() as usize;
        let mut output = vec![vec![0.0; frames]; spec.channels];
        let mut slices: Vec<&mut [f64]> = output.iter_mut().map(Vec::as_mut_slice).collect();
        assert_eq!(decoder.read_into(&mut slices, frames + 1).unwrap(), frames);
        assert_eq!(decoder.read_into(&mut slices, 1).unwrap(), 0);
        output
    }

    fn fixture(format: SampleFormat, channels: usize) -> (AudioSpec, Vec<Vec<f64>>) {
        let spec = AudioSpec::new(48_000, channels, format).unwrap();
        let frames = 37;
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
                    SampleFormat::Float32 => {
                        let sample = (frame as f32 * 0.031_25 + channel as f32 * 0.1).sin() * 0.75;
                        f64::from(sample)
                    }
                };
                buffer.push(value);
            }
        }
        (spec, planar)
    }

    #[test]
    fn every_supported_format_round_trips_at_the_same_rate() {
        for format in [
            SampleFormat::Pcm8,
            SampleFormat::Pcm16,
            SampleFormat::Pcm24,
            SampleFormat::Pcm32,
            SampleFormat::Float32,
        ] {
            for channels in [1, 2, 3] {
                let (spec, source) = fixture(format, channels);
                let bytes = encode(spec, &source);
                let decoded = decode_all(&bytes, spec);
                assert_eq!(decoded, source, "{format:?}, {channels} channels");
            }
        }
    }

    #[test]
    fn decode_is_block_partition_invariant() {
        let (spec, source) = fixture(SampleFormat::Pcm24, 2);
        let bytes = encode(spec, &source);
        let total = source[0].len();
        for block in [1, 2, 5, 16, total, total + 10] {
            let mut decoder = WavDecoder::new(Cursor::new(&bytes), limits()).unwrap();
            let mut output = vec![vec![0.0; total]; spec.channels];
            let mut slices: Vec<&mut [f64]> = output.iter_mut().map(Vec::as_mut_slice).collect();
            let mut read = 0;
            loop {
                let mut block_slices: Vec<&mut [f64]> =
                    slices.iter_mut().map(|slice| &mut slice[read..]).collect();
                let count = decoder.read_into(&mut block_slices, block).unwrap();
                if count == 0 {
                    break;
                }
                read += count;
            }
            assert_eq!(read, total);
            assert_eq!(output, source, "block {block}");
        }
    }

    #[test]
    fn malformed_or_truncated_inputs_are_refused() {
        let (spec, source) = fixture(SampleFormat::Pcm16, 2);
        let bytes = encode(spec, &source);
        assert!(matches!(
            WavDecoder::new(Cursor::new(&bytes[..12]), limits()),
            Err(Error::Format(_) | Error::Io(_))
        ));
        let mut decoder = WavDecoder::new(Cursor::new(&bytes[..bytes.len() - 3]), limits()).unwrap();
        let mut output = vec![vec![0.0; 40]; spec.channels];
        let mut slices: Vec<&mut [f64]> = output.iter_mut().map(Vec::as_mut_slice).collect();
        assert!(decoder.read_into(&mut slices, 40).is_err());
    }

    #[test]
    fn caps_and_buffers_are_enforced() {
        let (spec, source) = fixture(SampleFormat::Float32, 2);
        let bytes = encode(spec, &source);
        let mut small_limits = limits();
        small_limits.max_channels = 1;
        assert!(matches!(
            WavDecoder::new(Cursor::new(&bytes), small_limits),
            Err(Error::ChannelLimit { .. })
        ));
        let mut decoder = WavDecoder::new(Cursor::new(&bytes), limits()).unwrap();
        let mut output = vec![Vec::new(); spec.channels];
        let mut slices: Vec<&mut [f64]> = output.iter_mut().map(Vec::as_mut_slice).collect();
        assert!(matches!(
            decoder.read_into(&mut slices, 1),
            Err(Error::BufferTooShort { .. })
        ));
        let mut output = vec![vec![0.0; 1]; spec.channels];
        let mut slices: Vec<&mut [f64]> = output.iter_mut().map(Vec::as_mut_slice).collect();
        assert!(matches!(
            decoder.read_into(&mut slices, limits().max_frames_per_call + 1),
            Err(Error::FrameLimit { .. })
        ));
    }

    #[test]
    fn non_finite_samples_are_refused_on_encode() {
        let spec = AudioSpec::new(48_000, 1, SampleFormat::Float32).unwrap();
        let mut cursor = Cursor::new(Vec::new());
        let mut encoder = WavEncoder::new(&mut cursor, spec, limits()).unwrap();
        assert!(matches!(
            encoder.write_planar(&[&[f64::NAN]], 1),
            Err(Error::NonFiniteSample { .. })
        ));
        assert!(matches!(
            encoder.write_planar(&[&[f64::INFINITY]], 1),
            Err(Error::NonFiniteSample { .. })
        ));
    }

    #[test]
    fn integer_encoding_clamps_instead_of_wrapping() {
        let spec = AudioSpec::new(48_000, 1, SampleFormat::Pcm16).unwrap();
        let bytes = encode(spec, &[vec![-2.0, 2.0]]);
        let decoded = decode_all(&bytes, spec);
        assert_eq!(decoded, vec![vec![-1.0, 32_767.0 / 32_768.0]]);
    }
}
