use std::io::{Read, Seek, SeekFrom, Write};

use crate::error::Error;
use crate::spec::{AudioSpec, Limits, SampleFormat};
use crate::traits::{AudioDecoder, AudioEncoder};

const WAVE_FORMAT_PCM: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;
const GUID_TAIL: [u8; 14] = [
    0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71,
];

/// A streaming bounded WAV decoder over any reader.
///
/// The RIFF/WAVE container and the sample conversion are implemented here in safe Rust. The
/// decoder reads one frame block at a time; no allocation is sized from the header's duration.
pub struct WavDecoder<R: Read> {
    reader: R,
    spec: AudioSpec,
    limits: Limits,
    total_frames: u64,
    read_frames: u64,
    frame_bytes: Vec<u8>,
}

impl<R: Read> WavDecoder<R> {
    /// Open a WAV stream and validate its format against `limits`.
    pub fn new(mut reader: R, limits: Limits) -> Result<Self, Error> {
        let (spec, total_frames) = read_header(&mut reader, limits)?;
        let block_align = usize::from(spec.block_align()?);
        Ok(Self {
            reader,
            spec,
            limits,
            total_frames,
            read_frames: 0,
            frame_bytes: vec![0; block_align],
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
        let format = self.spec.format;
        let bytes = format.bytes();
        for frame in 0..count {
            self.reader.read_exact(&mut self.frame_bytes).map_err(|error| {
                if error.kind() == std::io::ErrorKind::UnexpectedEof {
                    Error::UnfinishedFrame
                } else {
                    Error::Io(error)
                }
            })?;
            for (channel, buffer) in output.iter_mut().enumerate() {
                let start = channel * bytes;
                let value = decode_sample(format, &self.frame_bytes[start..start + bytes]);
                if !value.is_finite() {
                    return Err(Error::NonFiniteSample { frame, channel });
                }
                buffer[frame] = value;
            }
        }
        self.read_frames += count as u64;
        Ok(count)
    }
}

impl<R: Read> AudioDecoder for WavDecoder<R> {
    fn spec(&self) -> AudioSpec {
        Self::spec(self)
    }

    fn frames(&self) -> Option<u64> {
        Some(Self::frames(self))
    }

    fn read_into(&mut self, output: &mut [&mut [f64]], frames: usize) -> Result<usize, Error> {
        Self::read_into(self, output, frames)
    }
}

fn read_header<R: Read>(reader: &mut R, limits: Limits) -> Result<(AudioSpec, u64), Error> {
    let mut riff = [0_u8; 12];
    reader.read_exact(&mut riff)?;
    if &riff[..4] != b"RIFF" || &riff[8..12] != b"WAVE" {
        return Err(Error::Format("not a RIFF/WAVE stream".to_owned()));
    }
    let mut header_bytes = 12_u64;
    let mut spec = None;
    loop {
        let mut chunk = [0_u8; 8];
        reader.read_exact(&mut chunk)?;
        header_bytes = header_bytes.saturating_add(8);
        if header_bytes > limits.max_bytes {
            return Err(Error::ByteLimit {
                bytes: header_bytes,
                limit: limits.max_bytes,
            });
        }
        let id = [chunk[0], chunk[1], chunk[2], chunk[3]];
        let size = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        let padding = u64::from(size & 1);
        if id == *b"fmt " {
            if header_bytes.saturating_add(u64::from(size)) > limits.max_bytes {
                return Err(Error::ByteLimit {
                    bytes: header_bytes.saturating_add(u64::from(size)),
                    limit: limits.max_bytes,
                });
            }
            let parsed = read_fmt(reader, size, limits)?;
            if spec.is_none() {
                spec = Some(parsed);
            }
            skip_bytes(reader, padding)?;
            header_bytes = header_bytes.saturating_add(u64::from(size) + padding);
            continue;
        }
        if id == *b"data" {
            let Some(spec) = spec else {
                return Err(Error::Format("the data chunk appears before fmt".to_owned()));
            };
            if u64::from(size) > limits.max_bytes {
                return Err(Error::ByteLimit {
                    bytes: u64::from(size),
                    limit: limits.max_bytes,
                });
            }
            let block_align = u64::from(spec.block_align()?);
            if u64::from(size) % block_align != 0 {
                return Err(Error::Format(
                    "the data chunk is not a whole number of frames".to_owned(),
                ));
            }
            let total_frames = u64::from(size) / block_align;
            if total_frames > limits.max_total_frames {
                return Err(Error::TotalFrameLimit {
                    frames: total_frames,
                    limit: limits.max_total_frames,
                });
            }
            return Ok((spec, total_frames));
        }
        if header_bytes.saturating_add(u64::from(size) + padding) > limits.max_bytes {
            return Err(Error::ByteLimit {
                bytes: header_bytes.saturating_add(u64::from(size) + padding),
                limit: limits.max_bytes,
            });
        }
        skip_bytes(reader, u64::from(size))?;
        skip_bytes(reader, padding)?;
        header_bytes = header_bytes.saturating_add(u64::from(size) + padding);
    }
}

fn read_fmt<R: Read>(reader: &mut R, size: u32, limits: Limits) -> Result<AudioSpec, Error> {
    if size < 16 {
        return Err(Error::Format("the fmt chunk is shorter than 16 bytes".to_owned()));
    }
    let mut base = [0_u8; 16];
    reader.read_exact(&mut base)?;
    let tag = u16::from_le_bytes([base[0], base[1]]);
    let channels = usize::from(u16::from_le_bytes([base[2], base[3]]));
    let sample_rate = u32::from_le_bytes([base[4], base[5], base[6], base[7]]);
    let block_align = u16::from_le_bytes([base[12], base[13]]);
    let bits = u16::from_le_bytes([base[14], base[15]]);
    let (tag, consumed) = if tag == WAVE_FORMAT_EXTENSIBLE {
        if size < 40 {
            return Err(Error::Format(
                "the extensible fmt chunk is shorter than 40 bytes".to_owned(),
            ));
        }
        let mut ext = [0_u8; 24];
        reader.read_exact(&mut ext)?;
        let valid_bits = u16::from_le_bytes([ext[2], ext[3]]);
        if valid_bits != 0 && valid_bits != bits {
            return Err(Error::UnsupportedFormat);
        }
        if ext[10..24] != GUID_TAIL {
            return Err(Error::UnsupportedFormat);
        }
        let subformat = u16::from_le_bytes([ext[8], ext[9]]);
        (subformat, 40_u32)
    } else {
        (tag, 16_u32)
    };
    skip_bytes(reader, u64::from(size - consumed))?;
    let format = match (tag, bits) {
        (WAVE_FORMAT_PCM, 8) => SampleFormat::Pcm8,
        (WAVE_FORMAT_PCM, 16) => SampleFormat::Pcm16,
        (WAVE_FORMAT_PCM, 24) => SampleFormat::Pcm24,
        (WAVE_FORMAT_PCM, 32) => SampleFormat::Pcm32,
        (WAVE_FORMAT_IEEE_FLOAT, 32) => SampleFormat::Float32,
        (WAVE_FORMAT_IEEE_FLOAT, 64) => SampleFormat::Float64,
        _ => return Err(Error::UnsupportedFormat),
    };
    let spec = AudioSpec::new(sample_rate, channels, format)?;
    spec.check_limits(limits)?;
    if block_align != spec.block_align()? {
        return Err(Error::Format(
            "the fmt block alignment does not match the sample layout".to_owned(),
        ));
    }
    Ok(spec)
}

fn skip_bytes<R: Read>(reader: &mut R, mut bytes: u64) -> Result<(), Error> {
    let mut buffer = [0_u8; 8_192];
    while bytes > 0 {
        let take = bytes.min(buffer.len() as u64) as usize;
        reader.read_exact(&mut buffer[..take])?;
        bytes -= take as u64;
    }
    Ok(())
}

fn decode_sample(format: SampleFormat, bytes: &[u8]) -> f64 {
    match format {
        SampleFormat::Pcm8 => f64::from(i16::from(bytes[0]) - 128) / 128.0,
        SampleFormat::Pcm16 => f64::from(i16::from_le_bytes([bytes[0], bytes[1]])) / 32_768.0,
        SampleFormat::Pcm24 => {
            let sign = if bytes[2] & 0x80 == 0 { 0x00 } else { 0xff };
            let value = i32::from_le_bytes([bytes[0], bytes[1], bytes[2], sign]);
            f64::from(value) / 8_388_608.0
        }
        SampleFormat::Pcm32 => {
            f64::from(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])) / 2_147_483_648.0
        }
        SampleFormat::Float32 => f64::from(f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])),
        SampleFormat::Float64 => f64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]),
    }
}

/// A streaming bounded WAV encoder over any seekable writer.
pub struct WavEncoder<W: Write + Seek> {
    writer: W,
    spec: AudioSpec,
    limits: Limits,
    frame_bytes: Vec<u8>,
    header_len: u64,
    data_size_offset: u64,
    data_bytes: u64,
}

impl<W: Write + Seek> WavEncoder<W> {
    /// Start a WAV stream with a validated spec.
    pub fn new(mut writer: W, spec: AudioSpec, limits: Limits) -> Result<Self, Error> {
        let spec = AudioSpec::new(spec.sample_rate, spec.channels, spec.format)?;
        spec.check_limits(limits)?;
        let block_align = spec.block_align()?;
        let byte_rate = spec.byte_rate()?;
        let extensible = spec.channels > 2 || spec.format.bits() > 16;
        let fmt_size: u32 = if extensible { 40 } else { 16 };
        let header_len = 12_u64 + 8 + u64::from(fmt_size) + 8;
        let mut header = Vec::with_capacity(header_len as usize);
        header.extend_from_slice(b"RIFF");
        header.extend_from_slice(&0_u32.to_le_bytes());
        header.extend_from_slice(b"WAVE");
        header.extend_from_slice(b"fmt ");
        header.extend_from_slice(&fmt_size.to_le_bytes());
        if extensible {
            header.extend_from_slice(&WAVE_FORMAT_EXTENSIBLE.to_le_bytes());
        } else {
            let tag = if spec.format.is_float() {
                WAVE_FORMAT_IEEE_FLOAT
            } else {
                WAVE_FORMAT_PCM
            };
            header.extend_from_slice(&tag.to_le_bytes());
        }
        header.extend_from_slice(&(spec.channels as u16).to_le_bytes());
        header.extend_from_slice(&spec.sample_rate.to_le_bytes());
        header.extend_from_slice(&byte_rate.to_le_bytes());
        header.extend_from_slice(&block_align.to_le_bytes());
        header.extend_from_slice(&spec.format.bits().to_le_bytes());
        if extensible {
            header.extend_from_slice(&22_u16.to_le_bytes());
            header.extend_from_slice(&spec.format.bits().to_le_bytes());
            header.extend_from_slice(&channel_mask(spec.channels).to_le_bytes());
            header.extend_from_slice(&subformat_guid(spec.format));
        }
        header.extend_from_slice(b"data");
        header.extend_from_slice(&0_u32.to_le_bytes());
        writer.write_all(&header)?;
        let data_size_offset = header_len.saturating_sub(4);
        Ok(Self {
            writer,
            spec,
            limits,
            frame_bytes: vec![0; usize::from(block_align)],
            header_len,
            data_size_offset,
            data_bytes: 0,
        })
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
        let block_align = u64::from(self.spec.block_align()?);
        let add = (frames as u64).checked_mul(block_align).ok_or(Error::ByteLimit {
            bytes: u64::MAX,
            limit: u32::MAX.into(),
        })?;
        let new_data = self.data_bytes.checked_add(add).ok_or(Error::ByteLimit {
            bytes: u64::MAX,
            limit: u32::MAX.into(),
        })?;
        let pad = new_data & 1;
        let riff_size = self
            .header_len
            .saturating_sub(8)
            .checked_add(new_data)
            .and_then(|size| size.checked_add(pad))
            .ok_or(Error::ByteLimit {
                bytes: new_data,
                limit: u32::MAX.into(),
            })?;
        if riff_size > u64::from(u32::MAX) {
            return Err(Error::ByteLimit {
                bytes: new_data,
                limit: u32::MAX.into(),
            });
        }
        let format = self.spec.format;
        let bytes_per_sample = format.bytes();
        for frame in 0..frames {
            for (channel, buffer) in input.iter().enumerate() {
                let value = buffer[frame];
                if !value.is_finite() {
                    return Err(Error::NonFiniteSample { frame, channel });
                }
                let start = channel * bytes_per_sample;
                encode_sample(
                    format,
                    value,
                    &mut self.frame_bytes[start..start + bytes_per_sample],
                )
                .ok_or(Error::NonFiniteSample { frame, channel })?;
            }
            self.writer.write_all(&self.frame_bytes)?;
            self.data_bytes = self.data_bytes.saturating_add(block_align);
        }
        Ok(())
    }

    /// Finalize the RIFF header, pad the data chunk when its length is odd, and release the
    /// writer.
    pub fn finalize(mut self) -> Result<(), Error> {
        let pad = self.data_bytes & 1;
        if pad == 1 {
            self.writer.write_all(&[0])?;
        }
        let riff_size = self
            .header_len
            .saturating_sub(8)
            .checked_add(self.data_bytes)
            .and_then(|size| size.checked_add(pad))
            .ok_or(Error::ByteLimit {
                bytes: self.data_bytes,
                limit: u32::MAX.into(),
            })?;
        let riff_size = u32::try_from(riff_size).map_err(|_| Error::ByteLimit {
            bytes: riff_size,
            limit: u32::MAX.into(),
        })?;
        let data_size = u32::try_from(self.data_bytes).map_err(|_| Error::ByteLimit {
            bytes: self.data_bytes,
            limit: u32::MAX.into(),
        })?;
        self.writer.seek(SeekFrom::Start(4))?;
        self.writer.write_all(&riff_size.to_le_bytes())?;
        self.writer.seek(SeekFrom::Start(self.data_size_offset))?;
        self.writer.write_all(&data_size.to_le_bytes())?;
        let end = self
            .header_len
            .saturating_add(self.data_bytes)
            .saturating_add(pad);
        self.writer.seek(SeekFrom::Start(end))?;
        self.writer.flush()?;
        Ok(())
    }
}

impl<W: Write + Seek> AudioEncoder for WavEncoder<W> {
    fn spec(&self) -> AudioSpec {
        Self::spec(self)
    }

    fn write_planar(&mut self, input: &[&[f64]], frames: usize) -> Result<(), Error> {
        Self::write_planar(self, input, frames)
    }
}

fn channel_mask(channels: usize) -> u32 {
    let count = channels.min(18);
    (0..count).fold(0_u32, |mask, channel| mask | (1_u32 << channel))
}

fn subformat_guid(format: SampleFormat) -> [u8; 16] {
    let tag = if format.is_float() {
        WAVE_FORMAT_IEEE_FLOAT
    } else {
        WAVE_FORMAT_PCM
    };
    let mut guid = [0_u8; 16];
    guid[..2].copy_from_slice(&tag.to_le_bytes());
    guid[2..].copy_from_slice(&GUID_TAIL);
    guid
}

fn encode_sample(format: SampleFormat, value: f64, out: &mut [u8]) -> Option<()> {
    match format {
        SampleFormat::Float64 => {
            out.copy_from_slice(&value.to_le_bytes());
            Some(())
        }
        SampleFormat::Float32 => {
            let value = value as f32;
            if !value.is_finite() {
                return None;
            }
            out.copy_from_slice(&value.to_le_bytes());
            Some(())
        }
        format => {
            let scale = format.pcm_scale()?;
            let (min, max) = integer_bounds(format);
            let sample = (value * scale).round().clamp(min, max) as i32;
            match format {
                SampleFormat::Pcm8 => out[0] = (sample + 128) as u8,
                SampleFormat::Pcm16 => out.copy_from_slice(&(sample as i16).to_le_bytes()),
                SampleFormat::Pcm24 => out.copy_from_slice(&sample.to_le_bytes()[..3]),
                SampleFormat::Pcm32 => out.copy_from_slice(&sample.to_le_bytes()),
                SampleFormat::Float32 | SampleFormat::Float64 => return None,
            }
            Some(())
        }
    }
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
                    SampleFormat::Float64 => (frame as f64 * 0.031_25 + channel as f64 * 0.1).sin() * 0.75,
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
            SampleFormat::Float64,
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
    fn float_samples_preserve_their_bits_including_negative_zero_and_subnormals() {
        for format in [SampleFormat::Float32, SampleFormat::Float64] {
            let spec = AudioSpec::new(48_000, 1, format).unwrap();
            let values = if format == SampleFormat::Float32 {
                vec![
                    f64::from(0.1_f32),
                    f64::from(-0.0_f32),
                    f64::from(f32::MIN_POSITIVE),
                    f64::from(f32::from_bits(1)),
                ]
            } else {
                vec![0.1_f64, -0.0_f64, f64::MIN_POSITIVE, f64::from_bits(1)]
            };
            let source = vec![values];
            let bytes = encode(spec, &source);
            let decoded = decode_all(&bytes, spec);
            for (left, right) in source[0].iter().zip(&decoded[0]) {
                assert_eq!(left.to_bits(), right.to_bits(), "{format:?}");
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
    fn headers_are_standard_riff_and_extensible_where_needed() {
        let (spec, source) = fixture(SampleFormat::Pcm16, 2);
        let bytes = encode(spec, &source);
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(&bytes[12..16], b"fmt ");
        assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 1);
        assert_eq!(&bytes[36..40], b"data");
        assert_eq!(
            u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]) as usize,
            source[0].len() * spec.block_align().unwrap() as usize
        );

        let (spec, source) = fixture(SampleFormat::Float64, 1);
        let bytes = encode(spec, &source);
        assert_eq!(
            u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]),
            40
        );
        assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), WAVE_FORMAT_EXTENSIBLE);
        assert_eq!(&bytes[44..60], &subformat_guid(SampleFormat::Float64));
        assert_eq!(&bytes[60..64], b"data");
        assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 64);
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
    fn unsupported_format_tags_are_refused() {
        let (spec, source) = fixture(SampleFormat::Pcm16, 1);
        let mut bytes = encode(spec, &source);
        bytes[20..22].copy_from_slice(&2_u16.to_le_bytes());
        assert!(matches!(
            WavDecoder::new(Cursor::new(&bytes), limits()),
            Err(Error::UnsupportedFormat)
        ));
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
