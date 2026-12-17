//! The render path is allocation-free. This is a separate test binary because it installs
//! the allocator guard for its own process only.
//!
//! A test binary is allowed to panic on a failed assertion; the library lints relaxing that
//! are stated here rather than inherited from the crate under test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use assert_no_alloc::assert_no_alloc;
use vn_audio::{
    ARP_ENABLED, ARP_NOTE_ON, ARP_NOTE_VELOCITY, ARP_POLYPHONY, ARP_RATE_HZ, ARP_RETRIGGER, ATTACK, CUTOFF,
    ChannelStrip, ENABLED, Engine, EngineBuilder, Envelope, FILTER_FORM, FILTER_TYPE, FREQUENCY, Filter,
    GAIN, GAIN_DB, GATE, Gain, GraphPlan, InputBlock, InstallOptions, Lfo, LfoWaveform, MASTER_GAIN_DB,
    ModulationMatrix, ModulationRoute, ModulationSource, ModulationTarget, NodeKey, OSC_B_LEVEL, OSC_B_RATIO,
    OSC_DETUNE, OSC_FEEDBACK, OSC_FM_AMOUNT, OSC_SATURATION, OSC_SPREAD, OSC_SUB_LEVEL, OSC_SUB_SHUFFLE,
    OSC_SYNC, OSC_UNISON, OSC_WAVEFORM, OscStack, OutputBlock, PAN, ParameterTarget, PrepareContext,
    ProcessContext, Processor, Q, SUSTAIN, ScheduledEvent, Signal, Sine, Source, VoiceAllocator,
    VoiceBuilder, VoiceKeySpace, VoiceNodes, VoiceSignal, WAVEFORM, Waveform,
};

#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

fn engine() -> Engine {
    let mut builder = EngineBuilder::new(48_000.0, 64, 0, 2).unwrap();
    let sine = builder.add(NodeKey::new(1), Box::new(Sine::new(2, 440.0)));
    let gain = builder.add(NodeKey::new(2), Box::new(Gain::new(2, 0.125)));
    builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
    builder.connect(gain, 1, Source::node(sine, 1)).unwrap();
    builder.connect_output(0, Source::node(gain, 0)).unwrap();
    builder.connect_output(1, Source::node(gain, 1)).unwrap();
    builder.build().unwrap()
}

fn replacement_plan() -> GraphPlan {
    let mut builder = EngineBuilder::new(48_000.0, 64, 0, 2).unwrap();
    let sine = builder.add(NodeKey::new(1), Box::new(Sine::new(2, 440.0)));
    let gain = builder.add(NodeKey::new(2), Box::new(Gain::new(2, 0.125)));
    builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
    builder.connect(gain, 1, Source::node(sine, 1)).unwrap();
    builder.connect_output(0, Source::node(gain, 0)).unwrap();
    builder.connect_output(1, Source::node(gain, 1)).unwrap();
    builder.build_plan().unwrap()
}

#[test]
fn repeated_cut_and_fade_installs_allocate_nothing_and_return_every_plan() {
    const CYCLES: usize = 256;
    const FADE_FRAMES: usize = 16;
    let (mut engine, _nodes) = common::full_chain_engine(48_000.0, 64);
    let mut plans: Vec<GraphPlan> = (0..CYCLES)
        .map(|_| common::full_chain_plan(48_000.0, 64, 800.0).0)
        .collect();
    // Both vectors reserve their full capacity before the guard; the plans themselves are
    // dropped after it, on the control side.
    let mut retired: Vec<GraphPlan> = Vec::with_capacity(CYCLES);
    let mut output = vec![0.0; 2 * 64];
    assert_no_alloc(|| {
        for cycle in 0..CYCLES {
            let Some(plan) = plans.pop() else {
                return;
            };
            let options = if cycle % 2 == 0 {
                InstallOptions::cut()
            } else {
                InstallOptions::fade(FADE_FRAMES)
            };
            let refused = match engine.install_plan(plan, options) {
                Ok(()) => None,
                Err((plan, _)) => Some(plan),
            };
            if let Some(plan) = refused {
                plans.push(plan);
                return;
            }
            if engine
                .process(
                    InputBlock::empty(64),
                    OutputBlock::new(&mut output, 2, 64, 64),
                    &[],
                )
                .is_err()
            {
                return;
            }
            if let Some(old) = engine.take_retired_plan() {
                retired.push(old);
            }
        }
    });
    assert!(plans.is_empty(), "every plan must have been installed");
    assert_eq!(retired.len(), CYCLES, "every retired plan must be reclaimed");
    assert!(engine.can_install());
    assert_eq!(engine.frame_position(), (CYCLES * 64) as u64);
    assert_eq!(engine.dropped_events(), 0);
    assert_eq!(engine.dropped_targets(), 0);
    assert!(output.iter().all(|sample| sample.is_finite()));
}

#[test]
fn installing_a_graph_plan_and_fading_allocates_nothing() {
    let mut engine = engine();
    let mut replacement = Some(replacement_plan());
    let mut output = vec![0.0; 2 * 64];
    let events = vec![ScheduledEvent::new(NodeKey::new(1), FREQUENCY, 100_000, 440.0); 1_024];
    assert_no_alloc(|| {
        engine
            .install_plan(replacement.take().unwrap(), InstallOptions::fade(8))
            .unwrap();
        engine
            .process_with_targets(
                InputBlock::empty(64),
                OutputBlock::new(&mut output, 2, 64, 64),
                &events,
                &[],
            )
            .unwrap();
    });
    assert!(engine.frame_position() >= 64);
}

#[test]
fn rendering_allocates_nothing() {
    let mut engine = engine();
    let mut output = vec![0.0; 2 * 64];
    // Warm the graph and both channels outside the guard. The scheduled events below are
    // accepted inside it, including a future one that is retained.
    engine
        .process(
            InputBlock::empty(64),
            OutputBlock::new(&mut output, 2, 64, 64),
            &[],
        )
        .unwrap();
    let base = engine.frame_position();
    let events = [
        ScheduledEvent::new(NodeKey::new(2), GAIN, base, 0.25),
        ScheduledEvent::new(NodeKey::new(1), FREQUENCY, base + 32, 660.0),
        ScheduledEvent::new(NodeKey::new(1), FREQUENCY, base + 1_024, 550.0),
    ];

    assert_no_alloc(|| {
        for iteration in 0..64 {
            let events = if iteration == 0 { &events[..] } else { &[] };
            engine
                .process(
                    InputBlock::empty(64),
                    OutputBlock::new(&mut output, 2, 64, 64),
                    events,
                )
                .unwrap();
        }
    });
    assert!(engine.frame_position() >= base + 64 * 64);
}

fn signal_engine() -> Engine {
    let mut builder = EngineBuilder::new(48_000.0, 64, 0, 2).unwrap();
    let signal = builder.add(
        NodeKey::new(1),
        Box::new(Signal::new(2, 440.0, Waveform::Sawtooth)),
    );
    let gain = builder.add(NodeKey::new(2), Box::new(Gain::new(2, 0.125)));
    builder.connect(gain, 0, Source::node(signal, 0)).unwrap();
    builder.connect(gain, 1, Source::node(signal, 1)).unwrap();
    builder.connect_output(0, Source::node(gain, 0)).unwrap();
    builder.connect_output(1, Source::node(gain, 1)).unwrap();
    builder.build().unwrap()
}

#[test]
fn rendering_a_signal_generator_allocates_nothing() {
    let mut engine = signal_engine();
    let mut output = vec![0.0; 2 * 64];
    // Warm the crossfade and the noise path once outside the guard.
    engine
        .process(
            InputBlock::empty(64),
            OutputBlock::new(&mut output, 2, 64, 64),
            &[],
        )
        .unwrap();
    let base = engine.frame_position();
    let events = [
        ScheduledEvent::new(NodeKey::new(2), GAIN, base, 0.25),
        ScheduledEvent::new(NodeKey::new(1), FREQUENCY, base + 32, 660.0),
        ScheduledEvent::new(NodeKey::new(1), WAVEFORM, base + 16, Waveform::Noise.code()),
    ];

    assert_no_alloc(|| {
        for iteration in 0..64 {
            let events = if iteration == 0 { &events[..] } else { &[] };
            engine
                .process(
                    InputBlock::empty(64),
                    OutputBlock::new(&mut output, 2, 64, 64),
                    events,
                )
                .unwrap();
        }
    });
    assert!(engine.frame_position() >= base + 64 * 64);
}

fn full_mix_engine() -> (Engine, common::FullChainNodes) {
    common::full_chain_engine(48_000.0, 64)
}

#[test]
fn rendering_the_full_mix_chain_allocates_nothing() {
    let (mut engine, nodes) = full_mix_engine();
    let mut output = vec![0.0; 2 * 64];
    engine
        .process(
            InputBlock::empty(64),
            OutputBlock::new(&mut output, 2, 64, 64),
            &[],
        )
        .unwrap();
    let base = engine.frame_position();
    let events = [
        ScheduledEvent::new(nodes.signal_a, WAVEFORM, base, Waveform::Brown.code()),
        ScheduledEvent::new(nodes.signal_a, FREQUENCY, base + 16, 660.0),
        ScheduledEvent::new(nodes.envelope_a, GATE, base, 1.0),
        ScheduledEvent::new(nodes.envelope_a, ATTACK, base, 5.0),
        ScheduledEvent::new(nodes.envelope_a, SUSTAIN, base, 80.0),
        ScheduledEvent::new(nodes.strip_a, GAIN_DB, base, -6.0),
        ScheduledEvent::new(nodes.strip_a, PAN, base, 35.0),
        ScheduledEvent::new(nodes.signal_b, WAVEFORM, base, Waveform::Sweep.code()),
        ScheduledEvent::new(nodes.signal_b, FREQUENCY, base + 32, 880.0),
        ScheduledEvent::new(nodes.envelope_b, GATE, base, 1.0),
        ScheduledEvent::new(nodes.envelope_b, ATTACK, base, 5.0),
        ScheduledEvent::new(nodes.strip_b, GAIN_DB, base, -6.0),
        ScheduledEvent::new(nodes.strip_b, PAN, base, -35.0),
        ScheduledEvent::new(nodes.mixer, MASTER_GAIN_DB, base, -3.0),
        ScheduledEvent::new(nodes.dc, ENABLED, base, 0.0),
        ScheduledEvent::new(nodes.filter, FILTER_TYPE, base, 3.0),
        ScheduledEvent::new(nodes.filter, FILTER_FORM, base, 0.0),
        ScheduledEvent::new(nodes.filter, CUTOFF, base, 2_000.0),
        ScheduledEvent::new(nodes.filter, Q, base, 2.0),
    ];
    assert_no_alloc(|| {
        for iteration in 0..64 {
            let events = if iteration == 0 { &events[..] } else { &[] };
            engine
                .process(
                    InputBlock::empty(64),
                    OutputBlock::new(&mut output, 2, 64, 64),
                    events,
                )
                .unwrap();
        }
    });
    assert!(engine.frame_position() >= base + 64 * 64);
    assert!(output.iter().all(|sample| sample.is_finite()));
}

#[test]
fn rendering_with_parameter_targets_allocates_nothing() {
    let (mut engine, nodes) = common::full_chain_engine(48_000.0, 64);
    let mut output = vec![0.0; 2 * 64];
    let targets = [
        ParameterTarget::new(nodes.signal_a, FREQUENCY, 660.0),
        ParameterTarget::new(nodes.envelope_a, GATE, 1.0),
        ParameterTarget::new(nodes.strip_a, GAIN_DB, -6.0),
        ParameterTarget::new(nodes.mixer, MASTER_GAIN_DB, -3.0),
        ParameterTarget::new(nodes.filter, Q, 2.0),
    ];
    // Warm the target-event path and the nodes that receive one, then measure the path.
    engine
        .process_with_targets(
            InputBlock::empty(64),
            OutputBlock::new(&mut output, 2, 64, 64),
            &[],
            &targets,
        )
        .unwrap();
    assert_no_alloc(|| {
        for _ in 0..64 {
            engine
                .process_with_targets(
                    InputBlock::empty(64),
                    OutputBlock::new(&mut output, 2, 64, 64),
                    &[],
                    &targets,
                )
                .unwrap();
        }
    });
    assert_eq!(engine.dropped_targets(), 0);
    assert!(output.iter().all(|sample| sample.is_finite()));
}

#[test]
fn the_lfo_and_voice_allocator_allocate_nothing_after_preparation() {
    let mut lfo = Lfo::new(2, LfoWaveform::SampleAndHold)
        .with_smoothing_seconds(0.0)
        .with_waveform_fade_seconds(0.0);
    lfo.prepare(&PrepareContext {
        sample_rate: 48_000.0,
        max_block_frames: 64,
    });
    let mut allocator = VoiceAllocator::new(32);
    let mut output = vec![0.0; 2 * 64];
    assert_no_alloc(|| {
        for _ in 0..64 {
            lfo.process(
                &ProcessContext {
                    sample_rate: 48_000.0,
                    frame: 0,
                    block_frames: 64,
                },
                InputBlock::empty(64),
                OutputBlock::new(&mut output, 2, 64, 64),
                &[],
            );
        }
        for note in 0..128_u8 {
            let _ = allocator.note_on(note, 0.5);
            if note % 2 == 0 {
                let _ = allocator.note_off(note / 2);
            }
        }
        let _ = allocator.all_off();
    });
    assert!(output.iter().all(|sample| sample.is_finite()));
    assert_eq!(allocator.active_voices(), 32);
}

#[test]
fn the_oscillator_stack_allocates_nothing_after_preparation() {
    let mut stack = OscStack::new(2);
    for (parameter, value) in [
        (OSC_WAVEFORM, 3.0),
        (OSC_UNISON, 15.0),
        (OSC_DETUNE, 50.0),
        (OSC_SPREAD, 100.0),
        (OSC_SUB_LEVEL, 50.0),
        (OSC_SUB_SHUFFLE, 50.0),
        (OSC_B_RATIO, 2.0),
        (OSC_B_LEVEL, 50.0),
        (OSC_FM_AMOUNT, 50.0),
        (OSC_SYNC, 1.0),
        (OSC_FEEDBACK, 50.0),
        (OSC_SATURATION, 50.0),
    ] {
        assert!(stack.set_parameter(parameter, value));
    }
    stack.prepare(&PrepareContext {
        sample_rate: 48_000.0,
        max_block_frames: 64,
    });
    let mut output = vec![0.0; 2 * 64];
    assert_no_alloc(|| {
        for _ in 0..64 {
            stack.process(
                &ProcessContext {
                    sample_rate: 48_000.0,
                    frame: 0,
                    block_frames: 64,
                },
                InputBlock::empty(64),
                OutputBlock::new(&mut output, 2, 64, 64),
                &[],
            );
        }
    });
    assert!(output.iter().all(|sample| sample.is_finite()));
    assert!(output.iter().all(|sample| sample.abs() <= 16.0));
}

#[test]
fn a_modulated_voice_graph_allocates_nothing_after_preparation() {
    let graph = VoiceBuilder::new(1, 48_000.0, 64)
        .build_with(
            |_voice: usize, keys: VoiceKeySpace, builder: &mut EngineBuilder| {
                let signal = builder.add(keys.key(0), Box::new(VoiceSignal::new()));
                let matrix = builder.add(
                    keys.key(1),
                    Box::new(
                        ModulationMatrix::new(1, 4)
                            .with_row(0, 0, 1.0, false)
                            .with_row(0, 1, 0.5, false)
                            .with_row(0, 2, 0.7, false)
                            .with_row(0, 3, 0.5, false),
                    ),
                );
                let oscillator = builder.add(
                    keys.key(2),
                    Box::new(OscStack::new(2).with_frequency_modulation()),
                );
                let envelope = builder.add(keys.key(3), Box::new(Envelope::new(2)));
                let gain = builder.add(
                    keys.key(4),
                    Box::new(
                        Gain::new(2, 0.5)
                            .with_smoothing_seconds(0.0)
                            .with_gain_modulation(),
                    ),
                );
                let filter = builder.add(keys.key(5), Box::new(Filter::new(2).with_cutoff_modulation()));
                let strip = builder.add(
                    keys.key(6),
                    Box::new(ChannelStrip::new(-12.0, 0.0).with_pan_modulation()),
                );
                builder.connect(matrix, 0, Source::node(signal, 0)).unwrap();
                builder.connect(oscillator, 0, Source::node(matrix, 1)).unwrap();
                builder.connect(gain, 2, Source::node(matrix, 3)).unwrap();
                builder.connect(filter, 2, Source::node(matrix, 0)).unwrap();
                builder.connect(strip, 2, Source::node(matrix, 2)).unwrap();
                for channel in 0..2 {
                    builder
                        .connect(envelope, channel, Source::node(oscillator, channel))
                        .unwrap();
                    builder
                        .connect(gain, channel, Source::node(envelope, channel))
                        .unwrap();
                    builder
                        .connect(filter, channel, Source::node(gain, channel))
                        .unwrap();
                    builder
                        .connect(strip, channel, Source::node(filter, channel))
                        .unwrap();
                }
                Ok(VoiceNodes {
                    oscillator: keys.key(2),
                    envelope: keys.key(3),
                    filter_envelope: None,
                    mod_envelope: None,
                    poly_lfo: None,
                    signal: Some(keys.key(0)),
                    matrix: Some(keys.key(1)),
                    filter: Some(keys.key(5)),
                    gain: Some(keys.key(4)),
                    strip: Some(keys.key(6)),
                    output: strip,
                })
            },
        )
        .unwrap();
    let atlas = graph.atlas.clone();
    let mut engine = Engine::new(graph.plan);
    let mut allocator = VoiceAllocator::new(1);
    let mut output = vec![0.0; 2 * 64];
    assert_no_alloc(|| {
        let assignment = allocator.note_on(60, 0.7);
        let events = atlas.note_on(assignment, 0);
        engine
            .process(
                InputBlock::empty(64),
                OutputBlock::new(&mut output, 2, 64, 64),
                events.as_slice(),
            )
            .unwrap();
    });
    assert!(output.iter().all(|sample| sample.is_finite()));
}

#[test]
fn a_full_synth_graph_with_effects_and_readback_allocates_nothing() {
    let graph = VoiceBuilder::new(1, 48_000.0, 64)
        .with_shared_lfo_count(2)
        .with_filter_envelope(true)
        .with_mod_envelope(true)
        .with_poly_lfo(true)
        .with_envelope_time_modulation(true)
        .with_effects(true)
        .with_step_sequencer(true)
        .with_arpeggiator(true)
        .with_modulation_readback(true)
        .with_voice_trace(true)
        .build()
        .expect("the full synth graph");
    let atlas = graph.atlas.clone();
    let arp = atlas.arpeggiator().expect("the arpeggiator node");
    let arp_events = [
        ScheduledEvent::new(arp, ARP_ENABLED, 0, 1.0),
        ScheduledEvent::new(arp, ARP_RATE_HZ, 0, 10.0),
        ScheduledEvent::new(arp, ARP_RETRIGGER, 0, 1.0),
        ScheduledEvent::new(arp, ARP_POLYPHONY, 0, 1.0),
        ScheduledEvent::new(arp, ARP_NOTE_VELOCITY, 0, 0.75),
        ScheduledEvent::new(arp, ARP_NOTE_ON, 0, 60.0),
    ];
    let mut engine = Engine::new(graph.plan);
    let mut allocator = VoiceAllocator::new(1);
    let mut output = vec![0.0; 2 * 64];
    let assignment = allocator.note_on(60, 0.75);
    let mut combined = atlas.note_on(assignment, 0).as_slice().to_vec();
    combined.extend_from_slice(&arp_events);
    assert_no_alloc(|| {
        engine
            .process(
                InputBlock::empty(64),
                OutputBlock::new(&mut output, 2, 64, 64),
                &combined,
            )
            .unwrap();
    });
    assert!(output.iter().all(|sample| sample.is_finite()));
}

#[test]
fn a_routed_synth_graph_allocates_nothing_after_preparation() {
    let routes = [
        ModulationRoute {
            source: ModulationSource::Velocity,
            target: ModulationTarget::AmpGain,
            depth: 1.0,
        },
        ModulationRoute {
            source: ModulationSource::MonoLfo1,
            target: ModulationTarget::Cutoff,
            depth: 0.2,
        },
        ModulationRoute {
            source: ModulationSource::Velocity,
            target: ModulationTarget::Osc1Transpose,
            depth: 0.1,
        },
        ModulationRoute {
            source: ModulationSource::Velocity,
            target: ModulationTarget::Resonance,
            depth: 0.1,
        },
        ModulationRoute {
            source: ModulationSource::Velocity,
            target: ModulationTarget::FilterBlend,
            depth: 0.1,
        },
        ModulationRoute {
            source: ModulationSource::Velocity,
            target: ModulationTarget::FilterDrive,
            depth: 0.1,
        },
        ModulationRoute {
            source: ModulationSource::Velocity,
            target: ModulationTarget::FilterEnvDepth,
            depth: 0.1,
        },
        ModulationRoute {
            source: ModulationSource::Velocity,
            target: ModulationTarget::Keytrack,
            depth: 0.1,
        },
        ModulationRoute {
            source: ModulationSource::Velocity,
            target: ModulationTarget::PolyLfoFrequency,
            depth: 0.1,
        },
        ModulationRoute {
            source: ModulationSource::Velocity,
            target: ModulationTarget::PolyLfoAmplitude,
            depth: 0.1,
        },
        ModulationRoute {
            source: ModulationSource::FilterEnvelope,
            target: ModulationTarget::Cutoff,
            depth: 0.1,
        },
        ModulationRoute {
            source: ModulationSource::Velocity,
            target: ModulationTarget::ModAttack,
            depth: 0.2,
        },
        ModulationRoute {
            source: ModulationSource::Velocity,
            target: ModulationTarget::AmpAttack,
            depth: 0.2,
        },
        ModulationRoute {
            source: ModulationSource::StepSequencer,
            target: ModulationTarget::Cutoff,
            depth: 0.3,
        },
        ModulationRoute {
            source: ModulationSource::ModWheel,
            target: ModulationTarget::MasterGain,
            depth: 0.1,
        },
        ModulationRoute {
            source: ModulationSource::ModWheel,
            target: ModulationTarget::DistortionDrive,
            depth: 0.1,
        },
        ModulationRoute {
            source: ModulationSource::ModWheel,
            target: ModulationTarget::DelayTime,
            depth: 0.1,
        },
        ModulationRoute {
            source: ModulationSource::ModWheel,
            target: ModulationTarget::ReverbMix,
            depth: 0.1,
        },
        ModulationRoute {
            source: ModulationSource::ModWheel,
            target: ModulationTarget::FormantX,
            depth: 0.1,
        },
        ModulationRoute {
            source: ModulationSource::ModWheel,
            target: ModulationTarget::StutterRate,
            depth: 0.1,
        },
        ModulationRoute {
            source: ModulationSource::ModWheel,
            target: ModulationTarget::MonoLfo2Frequency,
            depth: 0.1,
        },
    ];
    let graph = VoiceBuilder::new(1, 48_000.0, 64)
        .with_shared_lfo_count(2)
        .with_filter_envelope(true)
        .with_mod_envelope(true)
        .with_poly_lfo(true)
        .with_effects(true)
        .with_step_sequencer(true)
        .with_modulation_readback(true)
        .build_routed(&routes)
        .expect("the routed synth graph");
    let atlas = graph.atlas.clone();
    let mut engine = Engine::new(graph.plan);
    let mut allocator = VoiceAllocator::new(1);
    let mut output = vec![0.0; 2 * 64];
    assert_no_alloc(|| {
        let assignment = allocator.note_on(60, 0.75);
        let events = atlas.note_on(assignment, 0);
        engine
            .process(
                InputBlock::empty(64),
                OutputBlock::new(&mut output, 2, 64, 64),
                events.as_slice(),
            )
            .unwrap();
    });
    assert!(output.iter().all(|sample| sample.is_finite()));
}

#[test]
fn an_amplitude_envelope_source_allocates_nothing_after_preparation() {
    let routes = [
        ModulationRoute {
            source: ModulationSource::Velocity,
            target: ModulationTarget::AmpGain,
            depth: 1.0,
        },
        ModulationRoute {
            source: ModulationSource::AmplitudeEnvelope,
            target: ModulationTarget::Cutoff,
            depth: 0.4,
        },
        ModulationRoute {
            source: ModulationSource::AmplitudeEnvelope,
            target: ModulationTarget::Osc1Tune,
            depth: 0.2,
        },
    ];
    let graph = VoiceBuilder::new(1, 48_000.0, 64)
        .with_shared_lfo_count(2)
        .with_filter_envelope(true)
        .with_mod_envelope(true)
        .with_poly_lfo(true)
        .with_effects(true)
        .with_step_sequencer(true)
        .with_modulation_readback(true)
        .build_routed(&routes)
        .expect("the amplitude-envelope routed graph");
    let atlas = graph.atlas.clone();
    let mut engine = Engine::new(graph.plan);
    let mut allocator = VoiceAllocator::new(1);
    let mut output = vec![0.0; 2 * 64];
    assert_no_alloc(|| {
        let assignment = allocator.note_on(60, 0.75);
        let events = atlas.note_on(assignment, 0);
        engine
            .process(
                InputBlock::empty(64),
                OutputBlock::new(&mut output, 2, 64, 64),
                events.as_slice(),
            )
            .unwrap();
    });
    assert!(output.iter().all(|sample| sample.is_finite()));
}
