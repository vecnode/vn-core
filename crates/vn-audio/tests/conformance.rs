//! Conformance tests for the meaning of a block and an event.
//!
//! One prepared graph is rendered through different block partitions and preparation sizes.
//! The samples must be identical: the caller's chunking is a delivery detail, not part of the
//! signal. The schedule includes events on both sides of block boundaries and at the very
//! last frame of the render.
//!
//! These tests are the seed of `docs/AUDIO-CONFORMANCE.md`; they are not a benchmark. A
//! timing claim belongs in `benches/render.rs`, outside the correctness gate.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{FullChainNodes, SAMPLE_RATE, full_chain_engine, render_engine_with_blocks};
use vn_audio::{
    ATTACK, CUTOFF, DECAY, ENABLED, FILTER_FORM, FILTER_TYPE, FREQUENCY, GAIN_DB, GATE, MASTER_GAIN_DB, PAN,
    Q, RELEASE, SUSTAIN, ScheduledEvent, WAVEFORM, Waveform,
};

/// Frames in the conformance render. It is deliberately not a power of two of blocks: the
/// last partition is an awkward length and every event remains at its global frame.
const FRAMES: usize = 8_192;
/// The rate the conformance tests use in addition to the sample rates they enumerate.
const RATES: [f64; 3] = [44_100.0, SAMPLE_RATE, 96_000.0];

/// A changing schedule that touches every parameter family in the fixture.
///
/// The frames include block boundaries (63/64/65 and 127/128), interior positions, the last
/// frame, and an event that changes a shape while its crossfade is still settling.
fn schedule(nodes: &FullChainNodes) -> Vec<ScheduledEvent> {
    let mut events = vec![
        ScheduledEvent::new(nodes.envelope_a, GATE, 0, 1.0),
        ScheduledEvent::new(nodes.envelope_b, GATE, 0, 1.0),
        ScheduledEvent::new(nodes.envelope_a, ATTACK, 0, 8.0),
        ScheduledEvent::new(nodes.envelope_b, ATTACK, 0, 20.0),
        ScheduledEvent::new(nodes.envelope_a, DECAY, 0, 120.0),
        ScheduledEvent::new(nodes.envelope_b, SUSTAIN, 0, 75.0),
        ScheduledEvent::new(nodes.filter, FILTER_FORM, 63, 0.0),
        ScheduledEvent::new(nodes.filter, CUTOFF, 64, 2_000.0),
        ScheduledEvent::new(nodes.filter, FILTER_TYPE, 65, 1.0),
        ScheduledEvent::new(nodes.signal_a, WAVEFORM, 127, Waveform::Triangle.code()),
        ScheduledEvent::new(nodes.signal_b, WAVEFORM, 255, Waveform::Brown.code()),
        ScheduledEvent::new(nodes.signal_b, FREQUENCY, 256, 220.0),
        ScheduledEvent::new(nodes.mixer, MASTER_GAIN_DB, 513, -9.0),
        ScheduledEvent::new(nodes.envelope_a, SUSTAIN, 1_024, 80.0),
        ScheduledEvent::new(nodes.signal_a, FREQUENCY, 1_535, 660.0),
        ScheduledEvent::new(nodes.filter, Q, 2_048, 2.0),
        ScheduledEvent::new(nodes.strip_a, GAIN_DB, 2_047, -6.0),
        ScheduledEvent::new(nodes.strip_b, PAN, 4_096, -20.0),
        ScheduledEvent::new(nodes.filter, FILTER_TYPE, 4_097, 2.0),
        ScheduledEvent::new(nodes.filter, FILTER_FORM, 4_098, 1.0),
        ScheduledEvent::new(nodes.dc, ENABLED, 6_143, 0.0),
        ScheduledEvent::new(nodes.envelope_a, GATE, 7_000, 0.0),
        ScheduledEvent::new(nodes.envelope_b, RELEASE, 7_001, 50.0),
        ScheduledEvent::new(
            nodes.signal_a,
            WAVEFORM,
            (FRAMES - 1) as u64,
            Waveform::Sine.code(),
        ),
    ];
    events.sort_by_key(|event| event.frame());
    events
}

/// A mixed partition of [`FRAMES`] with blocks from one frame to a long tail.
fn varied_partition() -> Vec<usize> {
    let mut blocks = vec![
        1, 2, 3, 7, 15, 31, 63, 64, 65, 127, 128, 129, 255, 256, 511, 512, 1_024, 2_048,
    ];
    let used: usize = blocks.iter().sum();
    blocks.push(FRAMES - used);
    blocks
}

/// Compare every channel and frame bit for bit, reporting the first mismatch.
fn assert_identical(left: &[Vec<f64>], right: &[Vec<f64>]) {
    assert_eq!(left.len(), right.len(), "channel count differs");
    for (channel, (left, right)) in left.iter().zip(right).enumerate() {
        assert_eq!(
            left.len(),
            right.len(),
            "frame count differs in channel {channel}"
        );
        for (frame, (left, right)) in left.iter().zip(right).enumerate() {
            assert_eq!(
                left.to_bits(),
                right.to_bits(),
                "channel {channel}, frame {frame}: {left} != {right}"
            );
        }
    }
}

#[test]
fn a_block_partition_does_not_change_the_full_chain() {
    for sample_rate in RATES {
        let blocks = varied_partition();
        assert_eq!(blocks.iter().sum::<usize>(), FRAMES);

        let (mut single_engine, nodes) = full_chain_engine(sample_rate, FRAMES);
        let events = schedule(&nodes);
        let single = render_engine_with_blocks(&mut single_engine, &[], &[FRAMES], &events);

        let (mut split_engine, split_nodes) = full_chain_engine(sample_rate, FRAMES);
        let split_events = schedule(&split_nodes);
        let split = render_engine_with_blocks(&mut split_engine, &[], &blocks, &split_events);

        assert_identical(&single, &split);
    }
}

#[test]
fn a_preparation_size_does_not_change_the_full_chain() {
    for sample_rate in RATES {
        let (mut large_engine, nodes) = full_chain_engine(sample_rate, FRAMES);
        let large_events = schedule(&nodes);
        let small_blocks = vec![64; FRAMES / 64];
        let large = render_engine_with_blocks(&mut large_engine, &[], &small_blocks, &large_events);

        let (mut small_engine, small_nodes) = full_chain_engine(sample_rate, 64);
        let small_events = schedule(&small_nodes);
        let small = render_engine_with_blocks(&mut small_engine, &[], &small_blocks, &small_events);

        assert_identical(&large, &small);
    }
}
