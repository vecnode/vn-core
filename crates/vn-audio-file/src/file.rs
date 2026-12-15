//! Explicit filesystem adapters. The byte-slice codec in [`crate::wav`] never opens a file.

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use crate::error::Error;
use crate::spec::{AudioSpec, Limits};
use crate::wav::{WavDecoder, WavEncoder};

/// A WAV file opened for bounded streaming decode.
pub struct FileDecoder {
    inner: WavDecoder<BufReader<File>>,
}

impl FileDecoder {
    /// Open a WAV file and reject it before reading if it exceeds `limits.max_bytes`.
    pub fn open(path: impl AsRef<Path>, limits: Limits) -> Result<Self, Error> {
        let file = File::open(path)?;
        let bytes = file.metadata()?.len();
        if bytes > limits.max_bytes {
            return Err(Error::ByteLimit {
                bytes,
                limit: limits.max_bytes,
            });
        }
        let inner = WavDecoder::new(BufReader::new(file), limits)?;
        Ok(Self { inner })
    }

    /// The file's rate, channel count and encoding.
    #[must_use]
    pub fn spec(&self) -> AudioSpec {
        self.inner.spec()
    }

    /// Frames the header declares.
    #[must_use]
    pub fn frames(&self) -> u64 {
        self.inner.frames()
    }

    /// Frames not yet read.
    #[must_use]
    pub fn remaining_frames(&self) -> u64 {
        self.inner.remaining_frames()
    }

    /// Decode at most `frames` frames into caller-owned planar buffers.
    pub fn read_into(&mut self, output: &mut [&mut [f64]], frames: usize) -> Result<usize, Error> {
        self.inner.read_into(output, frames)
    }
}

/// A WAV file opened for bounded streaming encode.
pub struct FileEncoder {
    inner: WavEncoder<BufWriter<File>>,
}

impl FileEncoder {
    /// Create a WAV file with a validated spec.
    pub fn create(path: impl AsRef<Path>, spec: AudioSpec, limits: Limits) -> Result<Self, Error> {
        let file = File::create(path)?;
        let inner = WavEncoder::new(BufWriter::new(file), spec, limits)?;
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

    /// Finalize the RIFF header and close the file.
    pub fn finalize(self) -> Result<(), Error> {
        self.inner.finalize()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::SampleFormat;

    #[test]
    fn a_file_round_trips_through_the_explicit_adapter() {
        let path = std::env::temp_dir().join(format!("vn-audio-file-{}.wav", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let limits = Limits {
            max_channels: 2,
            max_frames_per_call: 128,
            max_total_frames: 10_000,
            max_bytes: 1_000_000,
        };
        let spec = AudioSpec::new(48_000, 2, SampleFormat::Pcm16).unwrap();
        let source = [
            (0..37).map(|frame| frame as f64 / 37.0).collect::<Vec<_>>(),
            (0..37).map(|frame| -frame as f64 / 37.0).collect::<Vec<_>>(),
        ];
        {
            let mut encoder = FileEncoder::create(&path, spec, limits).unwrap();
            let refs: Vec<&[f64]> = source.iter().map(Vec::as_slice).collect();
            encoder.write_planar(&refs, 37).unwrap();
            encoder.finalize().unwrap();
        }
        let mut decoder = FileDecoder::open(&path, limits).unwrap();
        assert_eq!(decoder.spec(), spec);
        assert_eq!(decoder.frames(), 37);
        let mut output = vec![vec![0.0; 37]; 2];
        let mut slices: Vec<&mut [f64]> = output.iter_mut().map(Vec::as_mut_slice).collect();
        assert_eq!(decoder.read_into(&mut slices, 37).unwrap(), 37);
        for channel in 0..2 {
            for (left, right) in source[channel].iter().zip(&output[channel]) {
                assert!((left - right).abs() < 1.0 / 32_768.0);
            }
        }
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn file_byte_limit_is_enforced_before_decode() {
        let path = std::env::temp_dir().join(format!("vn-audio-file-limit-{}.wav", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let limits = Limits {
            max_channels: 2,
            max_frames_per_call: 32,
            max_total_frames: 100,
            max_bytes: 1_000,
        };
        let spec = AudioSpec::new(48_000, 1, SampleFormat::Pcm16).unwrap();
        {
            let mut encoder = FileEncoder::create(&path, spec, limits).unwrap();
            let block = vec![0.0; 64];
            encoder.write_planar(&[&block], 32).unwrap();
            encoder.write_planar(&[&block], 32).unwrap();
            encoder.finalize().unwrap();
        }
        let mut small = limits;
        small.max_bytes = 10;
        assert!(matches!(
            FileDecoder::open(&path, small),
            Err(Error::ByteLimit { .. })
        ));
        let _ = std::fs::remove_file(&path);
    }
}
