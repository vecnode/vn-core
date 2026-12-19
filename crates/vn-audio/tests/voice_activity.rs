//! The built-in voice chain sleeps when its amplitude envelope is idle and wakes for the next
//! note. These tests drive the public graph API, so they check the behaviour a caller hears:
//! silence after the release and sound again on the next gate.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use vn_audio::{Engine, InputBlock, OutputBlock, VoiceAllocator, VoiceBuilder};

const RATE: f64 = 48_000.0;
const BLOCK: usize = 64;

fn render_block(engine: &mut Engine, events: &[vn_audio::ScheduledEvent]) -> Vec<f64> {
    let mut output = vec![0.0; 2 * BLOCK];
    engine
        .process(
            InputBlock::empty(BLOCK),
            OutputBlock::new(&mut output, 2, BLOCK, BLOCK),
            events,
        )
        .expect("the prepared block");
    output
}

fn peak(samples: &[f64]) -> f64 {
    samples
        .iter()
        .fold(0.0_f64, |peak, sample| peak.max(sample.abs()))
}

#[test]
fn an_idle_voice_goes_silent_and_keeps_sounding_on_the_next_note() {
    let graph = VoiceBuilder::new(1, RATE, BLOCK)
        .with_shared_lfo_count(0)
        .build()
        .expect("a one-voice graph");
    let atlas = graph.atlas.clone();
    let mut engine = Engine::new(graph.plan);
    let mut allocator = VoiceAllocator::new(1);
    allocator.set_polyphony(1);

    let first = allocator.note_on(60, 0.8);
    let note_on = atlas.note_on(first, 0);
    let first_block = render_block(&mut engine, note_on.as_slice());
    assert!(peak(&first_block) > 1e-4, "the first note is silent");

    let release = allocator.note_off(60).expect("the note was held");
    let mut frame = BLOCK as u64;
    let gate_off = atlas.note_off(release, frame);
    let mut heard_release = false;
    for block in 0..800 {
        let events = if block == 0 { gate_off.as_slice() } else { &[] };
        let output = render_block(&mut engine, events);
        heard_release = heard_release || peak(&output) > 1e-6;
        frame += BLOCK as u64;
    }
    assert!(heard_release, "the release tail disappeared");

    let mut idle_peak = 0.0_f64;
    for _ in 0..20 {
        let output = render_block(&mut engine, &[]);
        idle_peak = idle_peak.max(peak(&output));
        frame += BLOCK as u64;
    }
    assert!(
        idle_peak < 1e-6,
        "the idle voice still writes audible samples: {idle_peak}"
    );

    let second = allocator.note_on(64, 0.8);
    let note_on = atlas.note_on(second, frame);
    let next = render_block(&mut engine, note_on.as_slice());
    assert!(peak(&next) > 1e-4, "the next note did not wake the voice");
}
