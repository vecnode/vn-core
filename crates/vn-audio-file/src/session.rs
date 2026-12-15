use std::io::{Read, Seek, Write};

use vn_audio::Engine;

use crate::error::Error;
use crate::wav::{WavDecoder, WavEncoder};

/// Render a WAV stream through an engine and encode the result.
///
/// The file's channels feed the engine's external inputs; the engine's outputs are encoded
/// with the encoder's format. The engine must already run at the file's sample rate and have
/// matching input/output channel counts. The offline driver is the same render path a live
/// stream uses; this function does not add a second renderer.
pub fn render_wav_through_engine<R: Read, W: Write + Seek>(
    decoder: &mut WavDecoder<R>,
    encoder: &mut WavEncoder<W>,
    engine: &mut Engine,
    block_frames: usize,
) -> Result<u64, Error> {
    let file = decoder.spec();
    let output = encoder.spec();
    validate_rate(engine, file.sample_rate)?;
    validate_rate(engine, output.sample_rate)?;
    if engine.input_channels() != file.channels {
        return Err(Error::EngineInputChannels {
            expected: engine.input_channels(),
            got: file.channels,
        });
    }
    if engine.output_channels() != output.channels {
        return Err(Error::EngineOutputChannels {
            expected: engine.output_channels(),
            got: output.channels,
        });
    }
    validate_block(engine, block_frames)?;

    let mut input = vec![vec![0.0; block_frames]; file.channels];
    let mut output = vec![vec![0.0; block_frames]; output.channels];
    let mut total = 0_u64;
    loop {
        let mut input_slices: Vec<&mut [f64]> = input.iter_mut().map(Vec::as_mut_slice).collect();
        let frames = decoder.read_into(&mut input_slices, block_frames)?;
        if frames == 0 {
            break;
        }
        let inputs: Vec<&[f64]> = input.iter().map(|channel| &channel[..frames]).collect();
        let mut outputs: Vec<&mut [f64]> = output.iter_mut().map(|channel| &mut channel[..frames]).collect();
        engine.render_offline(&inputs, &mut outputs, frames, &[], &[])?;
        let output_refs: Vec<&[f64]> = output.iter().map(|channel| &channel[..frames]).collect();
        encoder.write_planar(&output_refs, frames)?;
        total = total.saturating_add(frames as u64);
    }
    Ok(total)
}

/// Record an engine's output into a WAV encoder for a fixed number of frames.
///
/// The simple session requires an engine with no external inputs; a graph with an input is
/// driven by the playback session or by the caller's own live feed. The engine must run at the
/// encoder's sample rate and have the encoder's channel count.
pub fn record_engine<W: Write + Seek>(
    engine: &mut Engine,
    encoder: &mut WavEncoder<W>,
    frames: u64,
    block_frames: usize,
) -> Result<(), Error> {
    if engine.input_channels() != 0 {
        return Err(Error::RecordingEngineInputs {
            channels: engine.input_channels(),
        });
    }
    let output = encoder.spec();
    validate_rate(engine, output.sample_rate)?;
    if engine.output_channels() != output.channels {
        return Err(Error::EngineOutputChannels {
            expected: engine.output_channels(),
            got: output.channels,
        });
    }
    validate_block(engine, block_frames)?;

    let mut remaining = frames;
    let mut buffer = vec![vec![0.0; block_frames]; output.channels];
    let no_inputs: [&[f64]; 0] = [];
    while remaining > 0 {
        let count = usize::try_from(remaining.min(block_frames as u64)).map_err(|_| Error::BlockFrames {
            frames: block_frames,
            limit: engine.max_block_frames(),
        })?;
        let mut outputs: Vec<&mut [f64]> = buffer.iter_mut().map(|channel| &mut channel[..count]).collect();
        engine.render_offline(&no_inputs, &mut outputs, count, &[], &[])?;
        let refs: Vec<&[f64]> = buffer.iter().map(|channel| &channel[..count]).collect();
        encoder.write_planar(&refs, count)?;
        remaining -= count as u64;
    }
    Ok(())
}

fn validate_rate(engine: &Engine, file_rate: u32) -> Result<(), Error> {
    if (engine.sample_rate() - f64::from(file_rate)).abs() > 1e-9 {
        return Err(Error::SampleRateMismatch {
            engine: engine.sample_rate(),
            file: file_rate,
        });
    }
    Ok(())
}

fn validate_block(engine: &Engine, block_frames: usize) -> Result<(), Error> {
    if block_frames == 0 || block_frames > engine.max_block_frames() {
        return Err(Error::BlockFrames {
            frames: block_frames,
            limit: engine.max_block_frames(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    use vn_audio::{EngineBuilder, Gain, NodeKey, Sine, Source};

    use crate::spec::{AudioSpec, Limits, SampleFormat};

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

    fn decode(bytes: &[u8], spec: AudioSpec) -> Vec<Vec<f64>> {
        let mut decoder = WavDecoder::new(Cursor::new(bytes), limits()).unwrap();
        let frames = usize::try_from(decoder.frames()).unwrap();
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

    fn passthrough(rate: f64, channels: usize, block_frames: usize) -> Engine {
        let mut builder = EngineBuilder::new(rate, block_frames, channels, channels).unwrap();
        for channel in 0..channels {
            let gain = builder.add(
                NodeKey::new((channel + 1) as u64),
                Box::new(Gain::new(1, 1.0).with_smoothing_seconds(0.0)),
            );
            builder.connect(gain, 0, Source::input(channel)).unwrap();
            builder.connect_output(channel, Source::node(gain, 0)).unwrap();
        }
        builder.build().unwrap()
    }

    #[test]
    fn playback_and_recording_use_the_engine_render_path() {
        let spec = AudioSpec::new(48_000, 2, SampleFormat::Pcm16).unwrap();
        let source = vec![
            (0..333)
                .map(|frame| (frame as f64 / 48_000.0 * 440.0 * std::f64::consts::TAU).sin() * 0.7)
                .collect(),
            (0..333)
                .map(|frame| (frame as f64 / 48_000.0 * 660.0 * std::f64::consts::TAU).sin() * 0.5)
                .collect(),
        ];
        let input = encode(spec, &source);
        let mut decoder = WavDecoder::new(Cursor::new(input), limits()).unwrap();
        let mut output_cursor = Cursor::new(Vec::new());
        let mut encoder = WavEncoder::new(&mut output_cursor, spec, limits()).unwrap();
        let mut engine = passthrough(48_000.0, 2, 64);
        let frames = render_wav_through_engine(&mut decoder, &mut encoder, &mut engine, 64).unwrap();
        encoder.finalize().unwrap();
        assert_eq!(frames, 333);
        let output = decode(output_cursor.get_ref(), spec);
        for channel in 0..2 {
            for (left, right) in source[channel].iter().zip(&output[channel]) {
                assert!((left - right).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn recording_an_engine_matches_a_direct_offline_render() {
        let spec = AudioSpec::new(48_000, 1, SampleFormat::Float32).unwrap();
        let mut cursor = Cursor::new(Vec::new());
        let mut encoder = WavEncoder::new(&mut cursor, spec, limits()).unwrap();
        let mut engine = {
            let mut builder = EngineBuilder::new(48_000.0, 64, 0, 1).unwrap();
            let sine = builder.add(
                NodeKey::new(1),
                Box::new(Sine::new(1, 440.0).with_smoothing_seconds(0.0)),
            );
            builder.connect_output(0, Source::node(sine, 0)).unwrap();
            builder.build().unwrap()
        };
        record_engine(&mut engine, &mut encoder, 100, 64).unwrap();
        encoder.finalize().unwrap();
        let recorded = decode(cursor.get_ref(), spec);

        let mut reference_engine = {
            let mut builder = EngineBuilder::new(48_000.0, 64, 0, 1).unwrap();
            let sine = builder.add(
                NodeKey::new(1),
                Box::new(Sine::new(1, 440.0).with_smoothing_seconds(0.0)),
            );
            builder.connect_output(0, Source::node(sine, 0)).unwrap();
            builder.build().unwrap()
        };
        let mut reference = vec![0.0; 100];
        let mut reference_out: [&mut [f64]; 1] = [&mut reference];
        reference_engine
            .render_offline(&[], &mut reference_out, 100, &[], &[])
            .unwrap();
        for (left, right) in recorded[0].iter().zip(&reference) {
            assert!((left - *right).abs() < 1e-6);
        }
    }

    #[test]
    fn a_rate_mismatch_is_a_named_error() {
        let spec = AudioSpec::new(44_100, 1, SampleFormat::Pcm16).unwrap();
        let bytes = encode(spec, &[vec![0.0; 8]]);
        let mut decoder = WavDecoder::new(Cursor::new(bytes), limits()).unwrap();
        let mut cursor = Cursor::new(Vec::new());
        let mut encoder = WavEncoder::new(&mut cursor, spec, limits()).unwrap();
        let mut engine = passthrough(48_000.0, 1, 8);
        assert!(matches!(
            render_wav_through_engine(&mut decoder, &mut encoder, &mut engine, 8),
            Err(Error::SampleRateMismatch { .. })
        ));
    }
}
