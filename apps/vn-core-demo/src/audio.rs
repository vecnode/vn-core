//! The reference application's tiny audio rig.
//!
//! Two source voices feed a strip each, then a mixer, a DC blocker and a filter. This is not a
//! product; it is the smallest graph that proves the engine, the device layer and the UI can
//! share one live parameter path. A real application replaces [`test_signal_engine`] with its
//! own modules and keeps the same `Engine` / `OutputHandle` arrangement.
//!
//! The implementation is split by level: `model` is the patch/control data, `render` builds
//! the graph and renders offline, `state` owns the client-side runtime and `midi`/`synth`
//! hold the byte protocol and timing helpers as inherent methods on [`AudioUi`]. The public
//! names are re-exported here so `crate::audio` keeps one entry point.

mod midi;
mod model;
mod render;
mod state;
mod synth;

pub use model::*;
pub use render::*;
pub use state::*;

#[cfg(test)]
mod tests {
    use super::*;

    use std::io::Cursor;

    use vn_audio::{
        ATTACK, CUTOFF, ChannelStrip, DISTORTION_DRIVE, DISTORTION_PARAMETERS, Engine, Envelope,
        FILTER_ENV_DEPTH, FREQUENCY, Filter, GAIN_DB, GATE, LFO_PARAMETERS, LFO_RATE, MASTER_GAIN_DB,
        MAX_MODULATION_ROWS, Mixer, ModulationSource, ModulationTarget, NodeId, NodeKey, OSC_LEVEL,
        OSC_NOISE_LEVEL, OSC_PARAMETERS, OSC_TRANSPOSE, OSC_WAVEFORM, PATTERN_BPM, ParameterId,
        PortamentoType, Q, STEP_SEQUENCER_PARAMETERS, ScheduledEvent, Signal, Tail, TempoSync,
        VoiceAllocator, VoiceAssignment, VoiceMode,
    };
    use vn_audio_analysis::{DEFAULT_WINDOW_FRAMES, SpectrumAnalyzer};
    use vn_audio_file::{Limits, SampleFormat};

    use vn_audio::{InputBlock, OutputBlock, StateTransfer, Transition};

    #[test]
    fn the_opened_stream_starts_silent() {
        let mut engine = test_signal_engine(48_000).expect("the test graph");
        let mut output = [0.0; 2 * 64];
        engine
            .process(
                InputBlock::empty(64),
                OutputBlock::new(&mut output, 2, 64, 64),
                &[],
            )
            .expect("a prepared block");
        assert!(output.iter().all(|sample| sample.abs() < 1e-12));
    }

    #[test]
    fn the_signal_cannot_sound_without_an_open_stream() {
        let mut audio = AudioUi::default();
        audio.set_signal(true);
        assert!(!audio.signal_on);
    }

    #[test]
    fn the_test_graph_sounds_after_both_gates_open() {
        let mut engine = test_signal_engine(48_000).expect("the test graph");
        let mut output = [0.0; 2 * 64];
        let events = [
            ScheduledEvent::new(ENVELOPE_A_KEY, GATE, 0, 1.0),
            ScheduledEvent::new(ENVELOPE_B_KEY, GATE, 0, 1.0),
        ];
        let mut peak = 0.0_f64;
        for block in 0..200 {
            let events = if block == 0 { &events[..] } else { &[] };
            engine
                .process(
                    InputBlock::empty(64),
                    OutputBlock::new(&mut output, 2, 64, 64),
                    events,
                )
                .expect("a prepared block");
            peak = peak.max(output.iter().fold(0.0, |peak, sample| peak.max(sample.abs())));
        }
        assert!(peak > 1e-4, "the full graph stayed silent: peak {peak}");
    }

    #[test]
    fn the_graph_has_the_expected_nodes_and_stable_keys() {
        let engine = test_signal_engine(48_000).expect("the test graph");
        assert_eq!(engine.node_count(), 9);
        assert_eq!(engine.node_id(SIGNAL_A_KEY).map(NodeId::get), Some(0));
        assert_eq!(engine.node_id(ENVELOPE_A_KEY).map(NodeId::get), Some(2));
        assert_eq!(engine.node_id(STRIP_A_KEY).map(NodeId::get), Some(4));
        assert_eq!(engine.node_id(FILTER_KEY).map(NodeId::get), Some(8));
    }

    #[test]
    fn the_page_defaults_come_from_the_parameter_descriptors() {
        let audio = AudioUi::default();
        assert_eq!(
            audio.channel_a.frequency,
            default_of(Signal::PARAMETERS, FREQUENCY)
        );
        assert_eq!(
            audio.channel_a.gain_db,
            default_of(ChannelStrip::PARAMETERS, GAIN_DB)
        );
        assert_eq!(
            audio.channel_a.attack_ms,
            default_of(Envelope::PARAMETERS, ATTACK)
        );
        assert_eq!(
            audio.master_gain_db,
            default_of(Mixer::PARAMETERS, MASTER_GAIN_DB)
        );
        assert_eq!(audio.filter_cutoff_hz, default_of(Filter::PARAMETERS, CUTOFF));
        assert_eq!(audio.prepared_filter_form, audio.filter_form);
        assert_eq!(audio.filter_key, FILTER_KEY);
    }

    #[test]
    fn the_reference_graph_reports_nine_nodes_and_a_timing_summary() {
        let audio = AudioUi::default();
        assert_eq!(audio.graph.nodes.len(), 9);
        assert_eq!(audio.graph.latency_frames, 0);
        assert_eq!(audio.graph.tail, Tail::Unbounded);
        let filter = audio.graph.node(FILTER_KEY).expect("the filter node");
        assert_eq!(filter.key, FILTER_KEY);
        assert_eq!(filter.latency_frames, 0);
        assert_eq!(filter.tail, Tail::Unbounded);
    }

    #[test]
    fn the_prepared_graph_replaces_the_filter_and_reports_the_transition() {
        let mut audio = AudioUi::default();
        assert!(!audio.prepared_changed());
        audio.prepared_filter_form = if audio.filter_form == 0.0 { 1.0 } else { 0.0 };
        assert!(audio.prepared_changed());
        audio.transition = GraphTransition::CutRetain;
        assert_eq!(audio.prepared_preserved_nodes(), 8);
        audio.transition = GraphTransition::CutFresh;
        assert_eq!(audio.prepared_preserved_nodes(), 0);
        audio.transition = GraphTransition::Fade;
        assert_eq!(audio.prepared_preserved_nodes(), 0);
        assert!(audio.apply_prepared_graph().is_err());

        let replacement = test_signal_plan(
            48_000,
            FilterSettings {
                node: NodeKey::new(10),
                form: 1.0,
                ..FilterSettings::default()
            },
        )
        .expect("the replacement plan");
        assert_eq!(replacement.node_count(), 9);
        assert!(replacement.node_id(FILTER_KEY).is_none());
        assert_eq!(replacement.node_id(NodeKey::new(10)).map(NodeId::get), Some(8));
        let summary = GraphSummary::of_plan(&replacement);
        assert_eq!(summary.nodes.len(), 9);
        assert!(summary.node(NodeKey::new(10)).is_some());
    }

    fn sine(rate: u32, window: usize, bin: usize, amplitude: f64) -> Vec<f64> {
        let frequency = bin as f64 * f64::from(rate) / window as f64;
        (0..window)
            .map(|index| {
                amplitude * (std::f64::consts::TAU * frequency * index as f64 / f64::from(rate)).sin()
            })
            .collect()
    }

    #[test]
    fn the_spectrum_channel_selector_switches_between_left_and_right() {
        let mut audio = AudioUi::default();
        let mut left = SpectrumAnalyzer::new(48_000, 1_024).unwrap();
        let mut right = SpectrumAnalyzer::new(48_000, 1_024).unwrap();
        left.push(&sine(48_000, 1_024, 20, 0.5));
        right.push(&sine(48_000, 1_024, 40, 0.5));
        audio.analyzers = vec![left, right];
        assert_eq!(audio.spectrum_channels(), 2);

        audio.spectrum_channel = SpectrumChannel::Left;
        assert_eq!(audio.spectrum_peak().unwrap().bin, 20);
        audio.spectrum_channel = SpectrumChannel::Right;
        assert_eq!(audio.spectrum_peak().unwrap().bin, 40);
    }

    #[test]
    fn the_analysis_controls_start_at_a_known_window_and_no_smoothing() {
        let audio = AudioUi::default();
        assert_eq!(audio.spectrum_channel, SpectrumChannel::Left);
        assert_eq!(audio.spectrum_window_frames, DEFAULT_WINDOW_FRAMES);
        assert_eq!(audio.spectrum_smoothing_percent, 0);
        assert!(SPECTRUM_WINDOWS.contains(&audio.spectrum_window_frames));
        assert!(SPECTRUM_SMOOTHING.contains(&audio.spectrum_smoothing_percent));
    }

    #[test]
    fn the_synth_graph_has_two_shared_lfos_one_poly_lfo_and_the_default_routes() {
        let graph = synth_graph(48_000).expect("the synth graph");
        let routes = default_synth_routes();
        assert_eq!(graph.atlas.voice_count(), SYNTH_VOICES);
        assert_eq!(graph.atlas.shared_lfo_count(), SYNTH_SHARED_LFOS);
        assert_eq!(graph.atlas.shared_lfos().len(), SYNTH_SHARED_LFOS);
        let mixer = graph.atlas.mixer();
        for (index, key) in graph.atlas.shared_lfos().iter().enumerate() {
            assert_eq!(*key, NodeKey::new(mixer.get() + 2 + index as u64));
            assert!(graph.plan.node_id(*key).is_some());
        }
        for voice in 0..SYNTH_VOICES {
            let nodes = graph.atlas.voice(voice).expect("the voice");
            let matrix = nodes.matrix.expect("the voice matrix");
            for row in 0..MAX_MODULATION_ROWS {
                let expected = routes.get(row).map_or(0.0, |route| route.depth);
                assert_eq!(
                    graph.plan.parameter_value(matrix, ParameterId::new(row as u16)),
                    Some(expected),
                    "voice {voice} row {row}"
                );
            }
            assert!(nodes.filter.is_some());
            assert!(nodes.filter_envelope.is_some());
            assert!(nodes.mod_envelope.is_some());
            assert!(nodes.poly_lfo.is_some());
            assert!(nodes.envelope.get() > 0);
            assert_eq!(nodes.poly_lfo, Some(NodeKey::new(voice as u64 * 1_024 + 11)));
        }
        let effects = graph.atlas.effects().expect("the effects chain");
        for key in [
            effects.distortion,
            effects.delay,
            effects.reverb,
            effects.formant,
            effects.stutter,
        ] {
            assert!(graph.plan.node_id(key).is_some());
        }
        let readback = graph.modulation.as_ref().expect("the modulation readback");
        assert_eq!(readback.voice_count(), SYNTH_VOICES);
    }

    #[test]
    fn the_synth_allocator_tracks_keys_without_an_open_stream() {
        let mut audio = AudioUi::default();
        assert!(audio.synth.layout.is_some());
        audio.synth_note_on(60, 0.8);
        assert!(audio.synth.pressed[60]);
        assert_eq!(audio.synth.allocator.held_voices(), 1);
        assert_eq!(audio.synth.last_note, Some(60));
        audio.synth_note_on(64, 0.5);
        assert_eq!(audio.synth.allocator.active_voices(), 2);
        audio.synth_note_off(60);
        assert!(!audio.synth.pressed[60]);
        assert_eq!(audio.synth.allocator.held_voices(), 1);
        assert_eq!(audio.synth.allocator.released_voices(), 1);
        audio.set_synth_sustain(true);
        audio.synth_note_off(64);
        assert_eq!(
            audio.synth.allocator.held_voices(),
            1,
            "the pedal defers the release"
        );
        audio.set_synth_sustain(false);
        assert_eq!(audio.synth.allocator.held_voices(), 0);
        assert_eq!(audio.synth.allocator.released_voices(), 2);
        audio.synth_all_off();
        assert_eq!(audio.synth.allocator.active_voices(), 0);
        assert!(audio.synth.pressed.iter().all(|held| !held));
        audio.set_synth_aftertouch(2.0);
        assert_eq!(audio.synth.aftertouch, 1.0);
        audio.set_synth_aftertouch(f64::NAN);
        assert_eq!(audio.synth.aftertouch, 1.0);
    }

    #[test]
    fn the_polyphony_limit_velocity_track_and_portamento_type_change_the_allocation() {
        let mut audio = AudioUi::default();
        assert_eq!(audio.synth.allocator.voice_count(), SYNTH_VOICES);
        assert_eq!(audio.synth.allocator.polyphony(), DEFAULT_SYNTH_POLYPHONY);
        audio.set_synth_polyphony(2.0);
        assert_eq!(audio.synth.polyphony, 2.0);
        assert_eq!(audio.synth.allocator.polyphony(), 2);
        audio.synth.velocity_track = 0.0;
        audio.synth_note_on(60, 0.5);
        assert_eq!(audio.synth.allocator.voice_state(0).unwrap().velocity, 1.0);
        audio.synth.velocity_track = 1.0;
        audio.synth_note_on(64, 0.5);
        assert_eq!(audio.synth.allocator.voice_state(1).unwrap().velocity, 0.5);
        audio.synth_note_on(67, 0.5);
        assert_eq!(audio.synth.allocator.active_voices(), 2);
        assert_eq!(audio.synth.allocator.voice_state(0).unwrap().note, Some(67));
        audio.set_synth_polyphony(4.0);
        assert_eq!(audio.synth.allocator.polyphony(), 4);
        assert_eq!(audio.synth.allocator.active_voices(), 0);

        let reused = VoiceAssignment {
            voice: 0,
            note: 60,
            velocity: 0.8,
            stolen: None,
            retrigger: true,
            legato: false,
        };
        let fresh = VoiceAssignment {
            retrigger: false,
            ..reused
        };
        audio.synth.osc.portamento_ms = 250.0;
        audio.synth.portamento_type = PortamentoType::Auto.code();
        assert_eq!(audio.portamento_time(&reused), 250.0);
        assert_eq!(audio.portamento_time(&fresh), 0.0);
        audio.synth.mode = VoiceMode::Legato;
        assert_eq!(audio.portamento_time(&fresh), 250.0);
        audio.synth.portamento_type = PortamentoType::On.code();
        assert_eq!(audio.portamento_time(&fresh), 250.0);
        audio.synth.portamento_type = PortamentoType::Off.code();
        assert_eq!(audio.portamento_time(&reused), 0.0);
    }

    #[test]
    fn the_tempo_sync_controls_map_to_the_effective_targets() {
        let mut audio = AudioUi::default();
        audio.synth.tempo_bpm = 120.0;
        audio.synth.lfos[0].sync = TempoSync::Tempo.code();
        audio.synth.lfos[0].tempo = 7.0;
        assert!((audio.lfo_effective_rate(&audio.synth.lfos[0]) - 2.0).abs() < 1e-12);
        audio.synth.lfos[0].sync = TempoSync::TempoTriplet.code();
        assert!((audio.lfo_effective_rate(&audio.synth.lfos[0]) - 3.0).abs() < 1e-12);
        audio.synth.lfos[0].sync = TempoSync::Seconds.code();
        audio.synth.lfos[0].rate_hz = 1.25;
        assert_eq!(audio.lfo_effective_rate(&audio.synth.lfos[0]), 1.25);

        audio.synth.step.sync = TempoSync::Seconds.code();
        audio.synth.step.free_hz = 5.0;
        assert!((audio.step_effective_hz() - 5.0).abs() < 1e-12);
        audio.synth.step.sync = TempoSync::Tempo.code();
        audio.synth.step.tempo = 9.0;
        assert!((audio.step_effective_hz() - 8.0).abs() < 1e-12);

        audio.synth.arp.sync = TempoSync::Tempo.code();
        audio.synth.arp.tempo = 9.0;
        assert!((audio.arp_effective_hz() - 8.0).abs() < 1e-12);
        assert_eq!(audio.arp_step_frames(48_000.0), 6_000.0);
        audio.synth.arp.sync = TempoSync::Seconds.code();
        audio.synth.arp.free_hz = 5.0;
        assert_eq!(audio.arp_effective_hz(), 5.0);

        audio.synth.effects.delay_sync = TempoSync::Tempo.code();
        audio.synth.effects.delay_tempo = 7.0;
        assert_eq!(audio.delay_effective_ms(), 500.0);
        audio.synth.effects.delay_sync = TempoSync::Seconds.code();
        audio.synth.effects.delay_time_ms = 350.0;
        assert_eq!(audio.delay_effective_ms(), 350.0);
        audio.synth.effects.stutter_sync = TempoSync::Tempo.code();
        audio.synth.effects.stutter_tempo = 9.0;
        assert_eq!(audio.stutter_effective_hz(), 8.0);
        audio.synth.effects.stutter_resample_sync = TempoSync::Tempo.code();
        audio.synth.effects.stutter_resample_tempo = 7.0;
        assert_eq!(audio.stutter_resample_effective_hz(), 2.0);
    }

    #[test]
    fn the_tempo_grid_helper_rounds_forward_to_the_period() {
        assert_eq!(next_grid_frame(0, 0.0, 2.0), 0);
        assert_eq!(next_grid_frame(0, 48_000.0, 0.0), 0);
        assert_eq!(next_grid_frame(0, 48_000.0, 2.0), 0);
        assert_eq!(next_grid_frame(1, 48_000.0, 2.0), 24_000);
        assert_eq!(next_grid_frame(24_000, 48_000.0, 2.0), 24_000);
    }

    #[test]
    fn the_synth_mode_release_and_zero_time_notes_still_follow_the_descriptor_defaults() {
        let mut audio = AudioUi::default();
        audio.synth_note_on(60, 0.8);
        audio.set_synth_mode(VoiceMode::Mono);
        assert_eq!(audio.synth.allocator.mode(), VoiceMode::Mono);
        assert_eq!(audio.synth.allocator.active_voices(), 0);
        audio.synth_note_on(60, 0.8);
        audio.synth_note_on(64, 0.8);
        assert_eq!(audio.synth.allocator.active_voices(), 1);
        assert_eq!(audio.synth.allocator.voice_state(0).unwrap().note, Some(64));
        assert_eq!(audio.synth.osc.waveform, default_of(OSC_PARAMETERS, OSC_WAVEFORM));
        assert_eq!(audio.synth.lfos[0].rate_hz, default_of(LFO_PARAMETERS, LFO_RATE));
        assert_eq!(
            audio.synth.routes,
            vec![
                SynthRoute::new(ModulationSource::Velocity, ModulationTarget::AmpGain, 1.0),
                SynthRoute::new(ModulationSource::StepSequencer, ModulationTarget::Cutoff, 0.5),
            ]
        );
        assert_eq!(
            audio.synth.tempo_bpm,
            default_of(STEP_SEQUENCER_PARAMETERS, PATTERN_BPM)
        );
        assert!(!audio.synth.arp.enabled);
        assert_eq!(
            audio.synth.filter_envelope.attack_ms,
            default_of(Envelope::PARAMETERS, ATTACK)
        );
        assert_eq!(
            audio.synth.mod_envelope.attack_ms,
            default_of(Envelope::PARAMETERS, ATTACK)
        );
        assert_eq!(
            audio.filter_env_depth,
            default_of(Filter::PARAMETERS, FILTER_ENV_DEPTH)
        );
        assert_eq!(
            audio.synth.osc.noise_level,
            default_of(OSC_PARAMETERS, OSC_NOISE_LEVEL)
        );
        assert_eq!(
            audio.synth.osc.a_transpose,
            default_of(OSC_PARAMETERS, OSC_TRANSPOSE)
        );
        assert!(!audio.synth.osc.a_harmonize);
        assert_eq!(audio.synth.osc.level, default_of(OSC_PARAMETERS, OSC_LEVEL));
    }

    #[test]
    fn the_synth_graph_renders_an_allocated_note() {
        let graph = synth_graph(48_000).expect("the synth graph");
        let atlas = graph.atlas.clone();
        let mut engine = Engine::new(graph.plan);
        let mut allocator = VoiceAllocator::new(SYNTH_VOICES);
        let assignment = allocator.note_on(60, 0.8);
        let events = atlas.note_on(assignment, 0);
        let mut output = [0.0; 2 * 128];
        let mut peak = 0.0_f64;
        for block in 0..8 {
            let events = if block == 0 { events.as_slice() } else { &[] };
            engine
                .process(
                    InputBlock::empty(128),
                    OutputBlock::new(&mut output, 2, 128, 128),
                    events,
                )
                .expect("a prepared block");
            peak = peak.max(output.iter().fold(0.0_f64, |peak, sample| peak.max(sample.abs())));
        }
        assert!(peak > 1e-4, "the synth graph stayed silent: peak {peak}");
    }

    #[test]
    fn the_transition_choice_maps_to_the_install_options() {
        let fade = GraphTransition::Fade.options(48_000);
        assert_eq!(fade.transition, Transition::Fade { frames: 960 });
        assert_eq!(fade.state, StateTransfer::Fresh);
        let cut = GraphTransition::CutRetain.options(48_000);
        assert_eq!(cut.transition, Transition::Cut);
        assert_eq!(cut.state, StateTransfer::Retain);
        let fresh = GraphTransition::CutFresh.options(48_000);
        assert_eq!(fresh.state, StateTransfer::Fresh);
    }

    #[test]
    fn a_midi_hex_list_accepts_pairs_contiguous_bytes_and_prefixes() {
        assert_eq!(
            parse_midi_hex("90 3C 7F; E0,00,40").expect("the bytes"),
            [0x90, 0x3C, 0x7F, 0xE0, 0x00, 0x40]
        );
        assert_eq!(parse_midi_hex("0x903C7F").expect("the bytes"), [0x90, 0x3C, 0x7F]);
        assert!(parse_midi_hex("90 3").is_err());
        assert!(parse_midi_hex("ZZ").is_err());
    }

    #[test]
    fn injected_midi_reaches_the_parser_and_the_allocator() {
        let mut audio = AudioUi {
            midi_hex: "90 3C 7F".to_owned(),
            ..AudioUi::default()
        };
        assert_eq!(audio.inject_midi_hex(), Some(3));
        assert!(audio.synth.pressed[60]);
        assert_eq!(audio.midi_channel_notes[0], Some(60));
        audio.midi_hex = "80 3C 00".to_owned();
        assert_eq!(audio.inject_midi_hex(), Some(3));
        assert!(!audio.synth.pressed[60]);
        assert_eq!(audio.midi_channel_notes[0], None);
        audio.midi_hex = "B0 01 40".to_owned();
        assert_eq!(audio.inject_midi_hex(), Some(3));
        assert!((audio.synth.mod_wheel - 64.0 / 127.0).abs() < 1e-12);
        assert!((audio.midi_channel_mod_wheel[0] - 64.0 / 127.0).abs() < 1e-12);
        audio.midi_hex.clear();
        assert_eq!(audio.inject_midi_hex(), None);
    }

    #[test]
    fn rpn_sets_the_bend_range_and_configures_the_mpe_zones() {
        let mut audio = AudioUi::default();
        assert!(
            audio.channel_is_member(7),
            "no zone keeps the legacy member mapping"
        );
        let messages = audio.handle_midi_bytes(&[0xB0, 101, 0, 0xB0, 100, 0, 0xB0, 6, 12, 0xB0, 38, 50]);
        assert_eq!(messages, 4, "two selections and two data entries");
        assert!((audio.synth.pitch_bend_range - 12.5).abs() < 1e-12);

        let messages = audio.handle_midi_bytes(&[0xB0, 101, 0, 0xB0, 100, 6, 0xB0, 6, 4]);
        assert_eq!(messages, 3);
        assert_eq!(audio.mpe_lower_members, 4);
        assert!(audio.channel_is_member(1));
        assert!(audio.channel_is_member(4));
        assert!(!audio.channel_is_member(5));
        assert!(!audio.channel_is_member(0));
        let ignored = audio.handle_midi_bytes(&[0xB2, 101, 0, 0xB2, 100, 6, 0xB2, 6, 2]);
        assert_eq!(ignored, 3);
        assert_eq!(
            audio.mpe_lower_members, 4,
            "a member channel cannot configure a zone"
        );

        let _ = audio.handle_midi_bytes(&[0xBF, 101, 0, 0xBF, 100, 6, 0xBF, 6, 3]);
        assert_eq!(audio.mpe_upper_members, 3);
        assert!(audio.channel_is_member(12));
        assert!(audio.channel_is_member(14));
        assert!(!audio.channel_is_member(15));
        assert!(audio.channel_is_master(15));

        let _ = audio.handle_midi_bytes(&[0xB0, 101, 0, 0xB0, 100, 6, 0xB0, 6, 15]);
        assert_eq!(
            audio.mpe_lower_members, 11,
            "the upper zone's members are not taken"
        );

        let _ = audio.handle_midi_bytes(&[0xB0, 101, 0, 0xB0, 100, 0, 0xB0, 6, 127]);
        assert_eq!(audio.synth.pitch_bend_range, 48.0, "the page's range caps an RPN");
        audio.handle_midi_bytes(&[0xB0, 74, 64]);
        assert!((audio.synth.timbre - 64.0 / 127.0).abs() < 1e-12);
        assert!((audio.midi_channel_timbre[0] - 64.0 / 127.0).abs() < 1e-12);
    }

    #[test]
    fn the_mod_wheel_is_clamped_and_keeps_the_last_valid_value() {
        let mut audio = AudioUi::default();
        audio.set_synth_mod_wheel(2.0);
        assert_eq!(audio.synth.mod_wheel, 1.0);
        audio.set_synth_mod_wheel(-1.0);
        assert_eq!(audio.synth.mod_wheel, 0.0);
        audio.set_synth_mod_wheel(0.25);
        audio.set_synth_mod_wheel(f64::NAN);
        assert_eq!(audio.synth.mod_wheel, 0.25);
    }

    #[test]
    fn a_patch_captures_applies_and_missing_fields_fall_back() {
        let mut original = AudioUi::default();
        original.synth.osc.waveform = 4.0;
        original.synth.step.pattern[0] = 0.5;
        original.synth.effects.delay_enabled = true;
        original.synth.effects.formant_band_tune[0] = 5.0;
        original.synth.effects.formant_band_resonance[1] = 220.0;
        original.synth.effects.formant_band_level[2] = -6.0;
        original.synth.pitch_bend_range = 7.0;
        original.synth.velocity_track = 0.25;
        original.synth.portamento_type = PortamentoType::Auto.code();
        original.synth.lfos[0].sync = TempoSync::TempoDotted.code();
        original.synth.effects.delay_sync = TempoSync::Tempo.code();
        original.set_synth_polyphony(8.0);
        original.patch_name = "Test patch".to_owned();
        let patch = original.synth_patch();
        assert_eq!(patch.name, "Test patch");
        assert_eq!(patch.polyphony, 8.0);
        let mut target = AudioUi::default();
        target.apply_synth_patch(&patch).expect("the captured patch");
        assert_eq!(target.synth.osc.waveform, 4.0);
        assert_eq!(target.synth.step.pattern[0], 0.5);
        assert!(target.synth.effects.delay_enabled);
        assert_eq!(target.synth.effects.formant_band_tune[0], 5.0);
        assert_eq!(target.synth.effects.formant_band_resonance[1], 220.0);
        assert_eq!(target.synth.effects.formant_band_level[2], -6.0);
        assert_eq!(target.synth.pitch_bend_range, 7.0);
        assert_eq!(target.synth.velocity_track, 0.25);
        assert_eq!(target.synth.portamento_type, PortamentoType::Auto.code());
        assert_eq!(target.synth.lfos[0].sync, TempoSync::TempoDotted.code());
        assert_eq!(target.synth.effects.delay_sync, TempoSync::Tempo.code());
        assert_eq!(target.synth.allocator.polyphony(), 8);
        let minimal: SynthPatch = serde_json::from_str(r#"{"name":"Minimal"}"#).expect("a patch");
        assert_eq!(minimal.version, PATCH_VERSION);
        assert_eq!(minimal.name, "Minimal");
        assert_eq!(minimal.osc, OscControls::default());
    }

    #[test]
    fn the_voice_envelope_history_is_bounded_oldest_first_and_resets_on_selection() {
        let mut history = VoiceEnvelopeHistory::default();
        for index in 0..VOICE_TRACE_FRAMES {
            let value = index as f64 / 100.0;
            history.push(value, value, value);
        }
        let traces = history.traces();
        assert_eq!(traces[0][0], 0.0);
        assert!((traces[0][VOICE_TRACE_FRAMES - 1] - (VOICE_TRACE_FRAMES - 1) as f64 / 100.0).abs() < 1e-12);
        history.push(f64::NAN, -1.0, 2.0);
        let traces = history.traces();
        assert_eq!(traces[0][VOICE_TRACE_FRAMES - 1], 0.0);
        assert_eq!(traces[1][VOICE_TRACE_FRAMES - 1], 0.0);
        assert_eq!(traces[2][VOICE_TRACE_FRAMES - 1], 1.0);
        let mut synth = SynthUi::default();
        synth.voice_envelopes.push(0.5, 0.5, 0.5);
        synth.select_voice(3);
        assert_eq!(synth.selected_voice, 3);
        assert_eq!(synth.voice_envelopes.traces()[0], [0.0; VOICE_TRACE_FRAMES]);
    }

    #[test]
    fn arpeggiator_mode_keeps_held_notes_until_toggled_off() {
        let mut audio = AudioUi::default();
        audio.set_synth_arp(true);
        audio.synth_note_on(60, 0.8);
        assert!(audio.synth.pressed[60]);
        assert!(audio.synth.arp.enabled);
        assert_eq!(audio.synth.allocator.active_voices(), 0);
        audio.set_synth_arp(false);
        assert!(!audio.synth.arp.enabled);
        assert!(!audio.synth.pressed[60]);
        assert_eq!(audio.synth.allocator.active_voices(), 0);
    }

    #[test]
    fn a_version_2_patch_migrates_its_fixed_rows_to_routes() {
        let mut patch = SynthPatch {
            version: 2,
            matrix_depths: [0.0; SYNTH_MATRIX_ROWS],
            routes: Vec::new(),
            ..SynthPatch::default()
        };
        patch.matrix_depths[0] = 1.0;
        patch.matrix_depths[4] = 0.25;
        patch.upgrade();
        assert_eq!(patch.version, PATCH_VERSION);
        assert_eq!(
            patch.routes,
            vec![
                SynthRoute::new(ModulationSource::Velocity, ModulationTarget::AmpGain, 1.0),
                SynthRoute::new(ModulationSource::FilterEnvelope, ModulationTarget::Cutoff, 0.25),
            ]
        );
    }

    #[test]
    fn a_minimal_patch_defaults_to_the_current_version_and_routes() {
        let minimal: SynthPatch = serde_json::from_str(r#"{"name":"Minimal"}"#).expect("a patch");
        assert_eq!(minimal.version, PATCH_VERSION);
        assert_eq!(minimal.routes, default_synth_routes());
        let value = serde_json::to_value(&minimal).expect("a serialized patch");
        assert!(value.get("routes").is_some());
        assert!(value.get("matrix_depths").is_none());
    }

    #[test]
    fn applying_a_version_2_patch_upgrades_its_routes_offline() {
        let mut audio = AudioUi::default();
        let mut patch = SynthPatch {
            version: 2,
            matrix_depths: [0.0; SYNTH_MATRIX_ROWS],
            routes: Vec::new(),
            ..SynthPatch::default()
        };
        patch.matrix_depths[0] = 1.0;
        patch.matrix_depths[4] = 0.5;
        audio.apply_synth_patch(&patch).expect("the migrated patch");
        assert_eq!(
            audio.synth.routes,
            vec![
                SynthRoute::new(ModulationSource::Velocity, ModulationTarget::AmpGain, 1.0),
                SynthRoute::new(ModulationSource::FilterEnvelope, ModulationTarget::Cutoff, 0.5),
            ]
        );
        assert!(audio.synth.layout.is_some());
    }

    #[test]
    fn an_invalid_route_set_is_refused_and_leaves_the_current_route_list() {
        let mut audio = AudioUi::default();
        let before = audio.synth.routes.clone();
        let patch = SynthPatch {
            routes: vec![SynthRoute {
                source: "velocity".to_owned(),
                target: "not_a_target".to_owned(),
                depth: 0.5,
            }],
            ..SynthPatch::default()
        };
        let error = audio
            .apply_synth_patch(&patch)
            .expect_err("the unknown target is refused");
        assert!(error.contains("unknown modulation target"));
        assert_eq!(audio.synth.routes, before);
    }

    #[test]
    fn apply_synth_routes_updates_the_offline_layout() {
        let mut audio = AudioUi::default();
        let routes = vec![
            SynthRoute::new(ModulationSource::Velocity, ModulationTarget::AmpGain, 1.0),
            SynthRoute::new(ModulationSource::MonoLfo1, ModulationTarget::Cutoff, 0.3),
        ];
        audio
            .apply_synth_routes(routes.clone())
            .expect("the offline route plan");
        assert_eq!(audio.synth.routes, routes);
        assert!(audio.synth.layout.is_some());
    }

    #[test]
    fn animation_off_returns_the_shell_to_the_quiet_cadence() {
        let mut audio = AudioUi::default();
        assert!(!audio.wants_animation(), "no stream, no animation");
        audio.starting = true;
        assert!(audio.wants_animation(), "a starting stream animates by default");
        audio.animate_graphics = false;
        assert!(
            !audio.wants_animation(),
            "the Info-panel toggle stops the live trace"
        );
    }

    #[test]
    fn a_patch_round_trips_the_voice_mode() {
        let patch = SynthPatch {
            voice_mode: VoiceMode::Legato.code(),
            ..SynthPatch::default()
        };
        let mut audio = AudioUi::default();
        audio.apply_synth_patch(&patch).expect("the legato patch applies");
        assert_eq!(audio.synth.mode, VoiceMode::Legato);
        assert_eq!(audio.synth_patch().voice_mode, VoiceMode::Legato.code());
    }

    #[test]
    fn midi_learn_binds_each_cc_to_its_target_and_rebinds_cleanly() {
        let mut audio = AudioUi {
            midi_learn_target: Some(ModulationTarget::Cutoff),
            ..AudioUi::default()
        };
        audio.handle_midi_bytes(&[0xB0, 20, 64]);
        assert_eq!(audio.midi_learn_target, None);
        assert_eq!(
            audio.midi_learn_bindings,
            vec![MidiLearnBinding {
                controller: 20,
                target: ModulationTarget::Cutoff,
            }]
        );
        let expected = midi_scaled(Filter::PARAMETERS, CUTOFF, 64.0 / 127.0);
        assert!((audio.filter_cutoff_hz - expected).abs() < 1e-9);

        let cutoff = audio.filter_cutoff_hz;
        audio.midi_learn_target = Some(ModulationTarget::Resonance);
        audio.handle_midi_bytes(&[0xB0, 20, 0]);
        assert_eq!(
            audio.midi_learn_bindings,
            vec![MidiLearnBinding {
                controller: 20,
                target: ModulationTarget::Resonance,
            }]
        );
        assert_eq!(audio.filter_cutoff_hz, cutoff, "the old assignment is gone");
        assert_eq!(audio.filter_q, midi_scaled(Filter::PARAMETERS, Q, 0.0));

        audio.handle_midi_bytes(&[0xB0, 21, 127]);
        assert_eq!(
            audio.midi_learn_bindings.len(),
            1,
            "an unlearned controller changes no target"
        );
    }

    #[test]
    fn midi_learn_drives_several_target_families() {
        let mut audio = AudioUi::default();
        audio.synth.lfos[0].depth_percent = 0.0;
        audio.midi_learn_target = Some(ModulationTarget::MonoLfo1Amplitude);
        audio.handle_midi_bytes(&[0xB1, 22, 64]);
        assert!(audio.synth.lfos[0].depth_percent > 0.0);
        audio.midi_learn_target = Some(ModulationTarget::DistortionDrive);
        audio.handle_midi_bytes(&[0xB2, 23, 127]);
        assert!(
            audio.synth.effects.distortion_drive
                >= DISTORTION_PARAMETERS
                    .iter()
                    .find(|parameter| parameter.id == DISTORTION_DRIVE)
                    .map_or(0.0, |parameter| parameter.max)
                    - 1e-9
        );
    }

    #[test]
    fn the_offline_wav_renderers_produce_stereo_pcm24_at_48k() {
        let tone = render_test_tone_wav().expect("the test tone renders");
        let patch = render_patch_wav(&SynthPatch::default()).expect("the patch renders");
        for (bytes, expected_frames) in [(&tone, 96_000_u64), (&patch, 168_000)] {
            let mut decoder = vn_audio_file::WavDecoder::new(Cursor::new(bytes), Limits::default())
                .expect("a readable WAV");
            assert_eq!(decoder.spec().sample_rate, RENDER_SAMPLE_RATE);
            assert_eq!(decoder.spec().channels, 2);
            assert_eq!(decoder.spec().format, SampleFormat::Pcm24);
            assert_eq!(decoder.frames(), expected_frames);
            let total = usize::try_from(decoder.frames()).expect("a bounded frame count");
            let mut left = vec![0.0; 4_096];
            let mut right = vec![0.0; 4_096];
            let mut energy = 0.0;
            let mut read = 0usize;
            while read < total {
                let want = (total - read).min(4_096);
                let mut slices: [&mut [f64]; 2] = [&mut left[..want], &mut right[..want]];
                let count = decoder.read_into(&mut slices, want).expect("WAV frames");
                if count == 0 {
                    break;
                }
                energy += left[..count]
                    .iter()
                    .chain(right[..count].iter())
                    .map(|sample| sample * sample)
                    .sum::<f64>();
                read += count;
            }
            assert_eq!(read, total);
            assert!(energy > 1e-6, "the render is silent");
        }
    }
}
