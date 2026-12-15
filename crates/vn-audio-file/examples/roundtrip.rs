//! Write a short IEEE float-64 WAV and read it back with the bounded file adapter.
//!
//! Run with a path to keep the file for an external probe:
//! `cargo run -p vn-audio-file --example roundtrip -- target/float64.wav`

use vn_audio_file::{AudioSpec, FileDecoder, FileEncoder, Limits, SampleFormat};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "float64-example.wav".to_owned());
    let spec = AudioSpec::new(48_000, 1, SampleFormat::Float64)?;
    let source: Vec<f64> = (0..480)
        .map(|frame| (frame as f64 / 48_000.0 * 440.0 * std::f64::consts::TAU).sin() * 0.5)
        .collect();
    let limits = Limits::default();
    {
        let mut encoder = FileEncoder::create(&path, spec, limits)?;
        encoder.write_planar(&[&source], source.len())?;
        encoder.finalize()?;
    }
    let mut decoder = FileDecoder::open(&path, limits)?;
    let frames = usize::try_from(decoder.frames())?;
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
