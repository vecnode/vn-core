//! A manual output soak/burn-in harness. It opens an output stream, keeps a scheduled gain
//! pattern running, reports counters at intervals and uses the control-side restart when the
//! host reports a recoverable stream error.
//!
//! Run for a smoke: `cargo run -p vn-audio-io --example soak`.
//! Run the instrumented guard: add `--features alloc-guard`; the callback threads abort on an
//! allocation. Run a 24-hour soak:
//! `VN_AUDIO_SOAK_SECONDS=86400 cargo run -p vn-audio-io --example soak --release`.
//! `VN_AUDIO_OUTPUT` selects a device by display name; the default is the host's default output.

use std::time::{Duration, Instant};

use vn_audio::{Engine, EngineBuilder, GAIN, Gain, NodeKey, ScheduledEvent, Sine, Source};
use vn_audio_io::{DeviceSelection, Output, OutputHandle, Request};

#[cfg(feature = "alloc-guard")]
#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const SAMPLE_RATE: u32 = 48_000;
const BUFFER_FRAMES: u32 = 256;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let seconds = env_u64("VN_AUDIO_SOAK_SECONDS", 60);
    let interval = env_u64("VN_AUDIO_SOAK_INTERVAL", 10).max(1);
    let device = selection("VN_AUDIO_OUTPUT");

    let mut output = Output::start(
        Request {
            device: device.clone(),
            sample_rate: SAMPLE_RATE,
            buffer_frames: Some(BUFFER_FRAMES),
        },
        engine()?,
    )?;
    let mut handle = output.handle();
    let info = output.info().clone();
    println!(
        "soak: {} · {} Hz · {} ch · {} · buffer {:?} · duration {}s · interval {}s",
        info.device,
        info.sample_rate,
        info.channels,
        info.sample_format,
        info.buffer_frames,
        seconds,
        interval
    );
    #[cfg(feature = "alloc-guard")]
    println!("allocator guard: on");
    #[cfg(not(feature = "alloc-guard"))]
    println!("allocator guard: off (use --features alloc-guard for the instrumented build)");

    let start = Instant::now();
    let end = start + Duration::from_secs(seconds);
    let mut next_report = start + Duration::from_secs(interval);
    let mut next_event_frame = u64::from(SAMPLE_RATE);
    let mut toggle = false;
    let mut restarts = 0_u64;
    let mut last_error = handle.last_error();

    while Instant::now() < end {
        if Instant::now() >= next_report {
            report(&handle, start.elapsed());
            next_report += Duration::from_secs(interval);
        }
        let error = handle.last_error();
        if error != last_error {
            if let Some(failure) = error {
                println!("stream error: {failure:?}");
            }
            last_error = error;
        }
        if let Some(failure) = handle.recovery_needed() {
            println!("recovery: {failure:?}");
            output = output.restart(engine()?)?;
            handle = output.handle();
            restarts += 1;
            last_error = handle.last_error();
            next_event_frame = handle.status().frames() + u64::from(SAMPLE_RATE);
            continue;
        }
        let frames = handle.status().frames();
        if frames >= next_event_frame {
            let gain = if toggle { 0.02 } else { 0.04 };
            let _ = handle.send_event(ScheduledEvent::new(
                NodeKey::new(2),
                GAIN,
                frames + u64::from(SAMPLE_RATE),
                gain,
            ));
            toggle = !toggle;
            next_event_frame = frames + u64::from(SAMPLE_RATE);
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    report(&handle, start.elapsed());
    let status = handle.status();
    println!("restarts: {restarts}");
    if status.callbacks() == 0 {
        return Err("no callbacks reached the engine during the soak".into());
    }
    Ok(())
}

fn engine() -> Result<Engine, vn_audio::GraphError> {
    let mut builder = EngineBuilder::new(
        f64::from(SAMPLE_RATE),
        usize::try_from(BUFFER_FRAMES).unwrap_or(256),
        0,
        2,
    )?;
    let sine = builder.add(NodeKey::new(1), Box::new(Sine::new(2, 440.0)));
    let gain = builder.add(NodeKey::new(2), Box::new(Gain::new(2, 0.02)));
    builder.connect(gain, 0, Source::node(sine, 0))?;
    builder.connect(gain, 1, Source::node(sine, 1))?;
    builder.connect_output(0, Source::node(gain, 0))?;
    builder.connect_output(1, Source::node(gain, 1))?;
    builder.build()
}

fn selection(variable: &str) -> DeviceSelection {
    std::env::var(variable).map_or(DeviceSelection::Default, DeviceSelection::Name)
}

fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

fn report(handle: &OutputHandle, elapsed: Duration) {
    let status = handle.status();
    println!(
        "t={:.1}s callbacks={} frames={} peak={:.4} errors={} dropped={} clipped={}",
        elapsed.as_secs_f64(),
        status.callbacks(),
        status.frames(),
        status.peak(),
        status.errors(),
        status.dropped_events(),
        status.clipped()
    );
}
