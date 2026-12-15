//! Write a short FLAC and read it back with the bounded file adapter.
//!
//! Run with a path to keep the file for an external probe:
//! `cargo run -p vn-audio-file --features flac --example flac_roundtrip -- target/flac.flac`

use vn_audio_file::{AudioSpec, FileFlacDecoder, FileFlacEncoder, Limits, SampleFormat};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "flac-example.flac".to_owned());
    let spec = AudioSpec::new(48_000, 1, SampleFormat::Pcm16)?;
    let source: Vec<f64> = (0..480)
        .map(|frame| {
            let sample = ((frame as f64 / 48_000.0 * 440.0 * std::f64::consts::TAU).sin() * 0.5 * 32_768.0)
                .round() as i32;
            f64::from(sample) / 32_768.0
        })
        .collect();
    let limits = Limits::default();
    {
        let mut encoder = FileFlacEncoder::create(&path, spec, limits)?;
        encoder.write_planar(&[&source], source.len())?;
        encoder.finalize()?;
    }
    let mut decoder = FileFlacDecoder::open(&path, limits)?;
    let frames = usize::try_from(decoder.frames().unwrap_or(0))?;
    let mut output = vec![0.0; frames];
    {
        let mut slices: [&mut [f64]; 1] = [&mut output];
        decoder.read_into(&mut slices, frames)?;
    }
    let exact = output == source;
    println!(
        "wrote {path}: {} ch, {} Hz, {:?}, {frames} frames, exact_readback={exact}",
        decoder.spec().channels,
        decoder.spec().sample_rate,
        decoder.spec().format
    );
    Ok(())
}
