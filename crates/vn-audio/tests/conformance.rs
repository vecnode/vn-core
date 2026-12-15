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

use common::{
    FullChainNodes, SAMPLE_RATE, full_chain_engine, full_chain_plan, render_engine_with_blocks,
    render_engine_with_controls,
};
use vn_audio::{
    ATTACK, CUTOFF, DECAY, ENABLED, Engine, FILTER_FORM, FILTER_TYPE, FREQUENCY, GAIN_DB, GATE, GraphPlan,
    InstallOptions, MASTER_GAIN_DB, PAN, ParameterTarget, Q, RELEASE, SUSTAIN, ScheduledEvent, WAVEFORM,
    Waveform,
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

/// Immediate controls that do not share the schedule's frame-zero assignments.
///
/// Some of these values are later overridden by the scheduled timeline; others stay in force
/// long enough that a driver which ignored targets would not match the manual renders.
fn targets(nodes: &FullChainNodes) -> Vec<ParameterTarget> {
    vec![
        ParameterTarget::new(nodes.signal_a, WAVEFORM, Waveform::Triangle.code()),
        ParameterTarget::new(nodes.signal_a, FREQUENCY, 330.0),
        ParameterTarget::new(nodes.signal_b, WAVEFORM, Waveform::Brown.code()),
        ParameterTarget::new(nodes.signal_b, FREQUENCY, 550.0),
        ParameterTarget::new(nodes.envelope_a, ATTACK, 5.0),
        ParameterTarget::new(nodes.envelope_a, GATE, 1.0),
        ParameterTarget::new(nodes.strip_a, GAIN_DB, -9.0),
        ParameterTarget::new(nodes.strip_a, PAN, 15.0),
        ParameterTarget::new(nodes.strip_b, GAIN_DB, -14.0),
        ParameterTarget::new(nodes.strip_b, PAN, -30.0),
        ParameterTarget::new(nodes.mixer, MASTER_GAIN_DB, -8.0),
        ParameterTarget::new(nodes.dc, ENABLED, 0.0),
        ParameterTarget::new(nodes.filter, FILTER_TYPE, 1.0),
        ParameterTarget::new(nodes.filter, FILTER_FORM, 0.0),
        ParameterTarget::new(nodes.filter, CUTOFF, 1_500.0),
        ParameterTarget::new(nodes.filter, Q, 0.8),
    ]
}

/// The frame at which the conformance replacement is installed.
///
/// It is a boundary of the mixed partition and a call boundary of every driver, but it is not
/// aligned to the offline driver's 64-frame blocks and not a scheduled-event frame: the
/// install is the caller's block boundary, not a property of the signal.
const INSTALL_FRAME: usize = 2_169;

/// The part of the mixed partition before [`INSTALL_FRAME`]. Its blocks sum to that frame.
fn varied_partition_before_install() -> Vec<usize> {
    vec![1, 2, 3, 7, 15, 31, 63, 64, 65, 127, 128, 129, 255, 256, 511, 512]
}

/// The part of the mixed partition after [`INSTALL_FRAME`].
fn varied_partition_after_install() -> Vec<usize> {
    vec![1_024, 2_048, FRAMES - INSTALL_FRAME - 1_024 - 2_048]
}

/// A mixed partition of [`FRAMES`] with blocks from one frame to a long tail, split at the
/// install frame so the same partition can be used on both sides of a replacement.
fn varied_partition() -> Vec<usize> {
    let mut blocks = varied_partition_before_install();
    blocks.extend(varied_partition_after_install());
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

#[test]
fn targets_and_schedule_match_direct_split_and_offline_rendering() {
    for sample_rate in RATES {
        let blocks = varied_partition();

        let (mut direct_engine, direct_nodes) = full_chain_engine(sample_rate, FRAMES);
        let direct_events = schedule(&direct_nodes);
        let direct_targets = targets(&direct_nodes);
        let direct = render_engine_with_controls(
            &mut direct_engine,
            &[],
            &[FRAMES],
            &direct_events,
            &direct_targets,
        );

        let (mut split_engine, split_nodes) = full_chain_engine(sample_rate, FRAMES);
        let split_events = schedule(&split_nodes);
        let split_targets = targets(&split_nodes);
        let split =
            render_engine_with_controls(&mut split_engine, &[], &blocks, &split_events, &split_targets);

        let (mut offline_engine, offline_nodes) = full_chain_engine(sample_rate, 64);
        let offline_events = schedule(&offline_nodes);
        let offline_targets = targets(&offline_nodes);
        let mut offline = vec![vec![0.0; FRAMES]; 2];
        {
            let mut offline_slices: Vec<&mut [f64]> = offline.iter_mut().map(Vec::as_mut_slice).collect();
            let no_inputs: [&[f64]; 0] = [];
            offline_engine
                .render_offline(
                    &no_inputs,
                    &mut offline_slices,
                    FRAMES,
                    &offline_events,
                    &offline_targets,
                )
                .unwrap();
        }

        assert_identical(&direct, &split);
        assert_identical(&direct, &offline);
    }
}

/// Render two spans around one block-boundary install with the manual test driver.
///
/// The absolute schedule is submitted with the first span and retained by the engine. The
/// initial targets are submitted again on the first block after the install, as the adapter's
/// stable-key table does for surviving keys. The retired plan is returned to the test, which is
/// the control side, and dropped there.
fn render_installed(
    engine: &mut Engine,
    nodes: &FullChainNodes,
    replacement: GraphPlan,
    options: InstallOptions,
    before: &[usize],
    after: &[usize],
) -> Vec<Vec<f64>> {
    let events = schedule(nodes);
    let targets = targets(nodes);
    let mut output = render_engine_with_controls(engine, &[], before, &events, &targets);
    engine.install_plan(replacement, options).unwrap();
    let retired = engine.take_retired_plan();
    let second = render_engine_with_controls(engine, &[], after, &[], &targets);
    let retired = retired.or_else(|| engine.take_retired_plan());
    assert!(retired.is_some(), "the replaced plan must be returned");
    for (channel, frames) in second.into_iter().enumerate() {
        output[channel].extend(frames);
    }
    output
}

/// Render two spans around one install through the public offline driver.
fn render_offline_installed(
    engine: &mut Engine,
    nodes: &FullChainNodes,
    replacement: GraphPlan,
    options: InstallOptions,
) -> Vec<Vec<f64>> {
    let events = schedule(nodes);
    let targets = targets(nodes);
    let no_inputs: [&[f64]; 0] = [];
    let mut output = vec![vec![0.0; FRAMES]; engine.output_channels()];
    {
        let mut slices: Vec<&mut [f64]> = output
            .iter_mut()
            .map(|channel| &mut channel[..INSTALL_FRAME])
            .collect();
        engine
            .render_offline(&no_inputs, &mut slices, INSTALL_FRAME, &events, &targets)
            .unwrap();
    }
    engine.install_plan(replacement, options).unwrap();
    let retired = engine.take_retired_plan();
    {
        let mut slices: Vec<&mut [f64]> = output
            .iter_mut()
            .map(|channel| &mut channel[INSTALL_FRAME..])
            .collect();
        engine
            .render_offline(&no_inputs, &mut slices, FRAMES - INSTALL_FRAME, &[], &targets)
            .unwrap();
    }
    let retired = retired.or_else(|| engine.take_retired_plan());
    assert!(retired.is_some(), "the replaced plan must be returned");
    output
}

#[test]
fn a_plan_install_matches_direct_split_and_offline_rendering() {
    let transitions = [
        InstallOptions::cut(),
        InstallOptions::cut_fresh(),
        InstallOptions::fade(96),
    ];
    for sample_rate in RATES {
        for options in transitions {
            let (mut direct_engine, direct_nodes) = full_chain_engine(sample_rate, FRAMES);
            let (direct_plan, _) = full_chain_plan(sample_rate, FRAMES, 1_200.0);
            let direct = render_installed(
                &mut direct_engine,
                &direct_nodes,
                direct_plan,
                options,
                &[INSTALL_FRAME],
                &[FRAMES - INSTALL_FRAME],
            );

            let (mut split_engine, split_nodes) = full_chain_engine(sample_rate, FRAMES);
            let (split_plan, _) = full_chain_plan(sample_rate, FRAMES, 1_200.0);
            let split = render_installed(
                &mut split_engine,
                &split_nodes,
                split_plan,
                options,
                &varied_partition_before_install(),
                &varied_partition_after_install(),
            );

            let (mut offline_engine, offline_nodes) = full_chain_engine(sample_rate, 64);
            let (offline_plan, _) = full_chain_plan(sample_rate, 64, 1_200.0);
            let offline =
                render_offline_installed(&mut offline_engine, &offline_nodes, offline_plan, options);

            assert_identical(&direct, &split);
            assert_identical(&direct, &offline);
        }
    }
}
