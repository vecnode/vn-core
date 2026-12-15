//! A manual smoke tone: open the default output, play a quiet sine for a moment, print the
//! counters. Run with `cargo run -p vn-audio-io --example tone`.

use std::time::Duration;

use vn_audio::{EngineBuilder, Gain, NodeKey, Sine, Source};
use vn_audio_io::{DeviceSelection, Output, Request};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let sample_rate = 48_000_u32;
    let mut builder = EngineBuilder::new(f64::from(sample_rate), 64, 0, 2)?;
    let sine = builder.add(NodeKey::new(1), Box::new(Sine::new(2, 440.0)));
    let gain = builder.add(NodeKey::new(2), Box::new(Gain::new(2, 0.04)));
    builder.connect(gain, 0, Source::node(sine, 0))?;
    builder.connect(gain, 1, Source::node(sine, 1))?;
    builder.connect_output(0, Source::node(gain, 0))?;
    builder.connect_output(1, Source::node(gain, 1))?;
    let engine = builder.build()?;

    let output = Output::start(
        Request {
            device: DeviceSelection::Default,
            sample_rate,
            buffer_frames: Some(128),
        },
        engine,
    )?;
    let info = output.info().clone();
    println!(
        "device: {} · {} Hz · {} channels · {} · buffer {:?}",
        info.device, info.sample_rate, info.channels, info.sample_format, info.buffer_frames
    );
    let handle = output.handle();
    std::thread::sleep(Duration::from_millis(600));
    let status = handle.status();
    println!(
        "callbacks: {} · frames: {} · peak: {:.4} · errors: {} · dropped events: {} · clipped: {}",
        status.callbacks(),
        status.frames(),
        status.peak(),
        status.errors(),
        status.dropped_events(),
        status.clipped()
    );
    Ok(())
}
