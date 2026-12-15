//! A manual loopback measurement: play a known noise burst, record the input path, and report
//! the measured round trip with the external path kept separate.
//!
//! Run on a machine with an output routed back to an input. Set `VN_AUDIO_OUTPUT` and
//! `VN_AUDIO_INPUT` to choose devices by display name, and `VN_AUDIO_EXTERNAL_PATH` to the
//! external loopback delay in frames recorded with the instrument. The host must expose an input
//! endpoint; a host with output only cannot run a loopback row.

use std::time::{Duration, Instant};

use vn_audio::{
    EngineBuilder, Event, InputBlock, NodeKey, OutputBlock, PrepareContext, ProcessContext, Processor, Source,
};
use vn_audio_io::{
    Capture, CaptureRequest, ClockRelation, DeviceSelection, Output, Request, measure_round_trip,
};

#[cfg(feature = "alloc-guard")]
#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const SAMPLE_RATE: u32 = 48_000;
const BUFFER_FRAMES: u32 = 256;
const STIMULUS_FRAMES: usize = 4_096;
const EXTERNAL_PATH_DEFAULT: u32 = 0;

struct Stimulus {
    samples: Vec<f64>,
    position: usize,
}

impl Processor for Stimulus {
    fn input_channels(&self) -> usize {
        0
    }

    fn output_channels(&self) -> usize {
        1
    }

    fn prepare(&mut self, _context: &PrepareContext) {
        self.position = 0;
    }

    fn process(
        &mut self,
        context: &ProcessContext,
        _inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        _events: &[Event],
    ) {
        let Some(output) = outputs.channel_mut(0) else {
            return;
        };
        for frame in 0..context.block_frames {
            let sample = self.samples.get(self.position).copied().unwrap_or(0.0);
            self.position = self.position.saturating_add(1);
            if let Some(slot) = output.get_mut(frame) {
                *slot = sample;
            }
        }
    }
}

fn selection(variable: &str) -> DeviceSelection {
    std::env::var(variable).map_or(DeviceSelection::Default, DeviceSelection::Name)
}

fn external_path() -> u32 {
    std::env::var("VN_AUDIO_EXTERNAL_PATH")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(EXTERNAL_PATH_DEFAULT)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let stimulus = stimulus();
    let mut builder = EngineBuilder::new(f64::from(SAMPLE_RATE), BUFFER_FRAMES as usize, 0, 1)?;
    let source = builder.add(
        NodeKey::new(1),
        Box::new(Stimulus {
            samples: stimulus.clone(),
            position: 0,
        }),
    );
    builder.connect_output(0, Source::node(source, 0))?;
    let engine = builder.build()?;

    let capture = Capture::start(CaptureRequest {
        device: selection("VN_AUDIO_INPUT"),
        sample_rate: SAMPLE_RATE,
        channels: 1,
        buffer_frames: Some(BUFFER_FRAMES),
        ring_frames: Some(SAMPLE_RATE.saturating_mul(2)),
    })?;
    let capture_handle = capture.handle();
    #[cfg(feature = "alloc-guard")]
    println!("allocator guard: on");
    #[cfg(not(feature = "alloc-guard"))]
    println!("allocator guard: off (use --features alloc-guard for the instrumented build)");
    std::thread::sleep(Duration::from_millis(100));

    let output = Output::start(
        Request {
            device: selection("VN_AUDIO_OUTPUT"),
            sample_rate: SAMPLE_RATE,
            buffer_frames: Some(BUFFER_FRAMES),
        },
        engine,
    )?;
    let output_handle = output.handle();

    let play = Duration::from_millis(
        u64::from(SAMPLE_RATE) * 2 * 1_000 / u64::from(SAMPLE_RATE)
            + (STIMULUS_FRAMES as u64 * 1_000 / u64::from(SAMPLE_RATE)),
    );
    let deadline = Instant::now() + play;
    let mut captured = Vec::new();
    let mut chunk = vec![0.0_f64; 4_096];
    while Instant::now() < deadline {
        let count = capture_handle.read(&mut chunk);
        captured.extend_from_slice(&chunk[..count]);
        std::thread::sleep(Duration::from_millis(5));
    }

    let input = capture_handle.info();
    let output_info = output_handle.info();
    println!(
        "capture: {} · {} Hz · {} ch · {} · buffer {:?} · ring {} frames",
        input.device,
        input.sample_rate,
        input.channels,
        input.sample_format,
        input.buffer_frames,
        input.ring_frames
    );
    println!(
        "output: {} · {} Hz · {} ch · {} · buffer {:?} · errors {}",
        output_info.device,
        output_info.sample_rate,
        output_info.channels,
        output_info.sample_format,
        output_info.buffer_frames,
        output_handle.status().errors()
    );
    println!(
        "capture counters: frames {} · callbacks {} · overruns {} · underruns {} · errors {}",
        capture_handle.status().input_frames(),
        capture_handle.status().input_callbacks(),
        capture_handle.status().input_overruns(),
        capture_handle.status().input_underruns(),
        capture_handle.status().input_errors()
    );

    let external = external_path();
    match measure_round_trip(
        &stimulus,
        &[captured.as_slice()],
        SAMPLE_RATE,
        external,
        ClockRelation::Unmeasured,
    ) {
        Some(report) => println!(
            "latency: round trip {} frames · external {} · device {} · spread {} · captures {} · clock {:?}",
            report.round_trip_frames,
            report.external_path_frames,
            report.device_path_frames,
            report.spread_frames,
            report.captures,
            report.clock_relation
        ),
        None => eprintln!(
            "latency: no correlated response in {} captured frames; check the loopback routing and the input device",
            captured.len()
        ),
    }
    Ok(())
}

fn stimulus() -> Vec<f64> {
    let mut state = 0x1234_5678_9abc_def0_u64;
    (0..STIMULUS_FRAMES)
        .map(|_| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let unit = (state >> 40) as f64 / f64::from(1_u32 << 24);
            (unit * 2.0 - 1.0) * 0.25
        })
        .collect()
}
