//! The master-tail effects: distortion, delay, reverb, formant and stutter.
//!
//! The module owns the shared effect catalogue (nodes and modulation targets), the small
//! helpers every effect needs, and the re-exports that keep the crate-level effect API in one
//! place. Each effect lives in its own file beside this one, with its parameters and processor
//! together; the shared regression tests stay at this root because they also cover the
//! cross-effect modulation catalogue. The root re-exports the public names so
//! `vn_audio::Distortion` and its companions do not move.
//!
//! Each node is an ordinary stereo processor: fixed buffers allocated in
//! [`Processor::prepare`], sample-accurate parameter events and no allocation, lock or I/O in
//! [`Processor::process`]. The algorithms are Helm-shaped rather than line-for-line ports; the
//! deliberate differences are guarded by the fixtures under `crates/vn-audio/tests/`.

use crate::parameter::ParameterChoice;

const SWITCH_CHOICES: &[ParameterChoice] = &[
    ParameterChoice {
        value: 0.0,
        label: "Off",
    },
    ParameterChoice {
        value: 1.0,
        label: "On",
    },
];

fn switch_value(value: f64) -> bool {
    value.is_finite() && value >= 0.5
}

fn enabled_goal(enabled: bool) -> f64 {
    if enabled { 1.0 } else { 0.0 }
}

fn finite_or(value: f64, fallback: f64) -> f64 {
    if value.is_finite() { value } else { fallback }
}

fn modulation_sample(signal: Option<&[f64]>, frame: usize) -> f64 {
    signal
        .and_then(|channel| channel.get(frame).copied())
        .filter(|value| value.is_finite())
        .unwrap_or(0.0)
        .clamp(-1.0, 1.0)
}
/// One master-effects node that can receive routed modulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EffectNode {
    /// The distortion node.
    Distortion,
    /// The delay node.
    Delay,
    /// The reverb node.
    Reverb,
    /// The formant node.
    Formant,
    /// The stutter node.
    Stutter,
}

/// A shared effect parameter that a routed modulation input can drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EffectModulationTarget {
    /// Distortion drive.
    DistortionDrive,
    /// Distortion mix.
    DistortionMix,
    /// Delay time.
    DelayTime,
    /// Delay feedback.
    DelayFeedback,
    /// Delay mix.
    DelayMix,
    /// Reverb damping.
    ReverbDamping,
    /// Reverb feedback.
    ReverbFeedback,
    /// Reverb mix.
    ReverbMix,
    /// Formant X.
    FormantX,
    /// Formant Y.
    FormantY,
    /// Stutter rate.
    StutterRate,
    /// Stutter resample rate.
    StutterResampleRate,
    /// Stutter softness.
    StutterSoftness,
}

impl EffectModulationTarget {
    /// Every effect modulation target, in the shared input order.
    pub const ALL: [Self; 13] = [
        Self::DistortionDrive,
        Self::DistortionMix,
        Self::DelayTime,
        Self::DelayFeedback,
        Self::DelayMix,
        Self::ReverbDamping,
        Self::ReverbFeedback,
        Self::ReverbMix,
        Self::FormantX,
        Self::FormantY,
        Self::StutterRate,
        Self::StutterResampleRate,
        Self::StutterSoftness,
    ];

    /// The stable position in the shared input order.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// The effect node this target belongs to.
    #[must_use]
    pub const fn node(self) -> EffectNode {
        match self {
            Self::DistortionDrive | Self::DistortionMix => EffectNode::Distortion,
            Self::DelayTime | Self::DelayFeedback | Self::DelayMix => EffectNode::Delay,
            Self::ReverbDamping | Self::ReverbFeedback | Self::ReverbMix => EffectNode::Reverb,
            Self::FormantX | Self::FormantY => EffectNode::Formant,
            Self::StutterRate | Self::StutterResampleRate | Self::StutterSoftness => EffectNode::Stutter,
        }
    }
}

/// The effect modulation inputs enabled on one node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EffectModulationInputs {
    mask: u16,
}

impl EffectModulationInputs {
    /// No effect modulation inputs.
    #[must_use]
    pub const fn none() -> Self {
        Self { mask: 0 }
    }

    /// Enable one effect target.
    #[must_use]
    pub const fn with(mut self, target: EffectModulationTarget) -> Self {
        self.mask |= 1 << target.index();
        self
    }

    /// Whether a target is enabled.
    #[must_use]
    pub const fn contains(self, target: EffectModulationTarget) -> bool {
        self.mask & (1 << target.index()) != 0
    }

    /// How many inputs are enabled in total.
    #[must_use]
    pub const fn count(self) -> usize {
        self.mask.count_ones() as usize
    }

    /// Whether no input is enabled.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.mask == 0
    }

    /// How many inputs are enabled for one node.
    #[must_use]
    pub fn count_for(self, node: EffectNode) -> usize {
        EffectModulationTarget::ALL
            .iter()
            .filter(|target| target.node() == node && self.contains(**target))
            .count()
    }

    /// The input channel of an enabled target for one node, relative to the audio channels.
    #[must_use]
    pub fn input_index_for(self, node: EffectNode, target: EffectModulationTarget) -> Option<usize> {
        if target.node() != node || !self.contains(target) {
            return None;
        }
        let mut index = 0;
        for candidate in EffectModulationTarget::ALL {
            if candidate.node() == node && self.contains(candidate) {
                if candidate == target {
                    return Some(index);
                }
                index += 1;
            }
        }
        None
    }
}
mod delay;
mod distortion;
mod formant;
mod reverb;
mod stutter;

pub use delay::{
    DELAY_ENABLED, DELAY_FEEDBACK, DELAY_FEEDBACK_MODULATION_PERCENT, DELAY_MIX, DELAY_MIX_MODULATION,
    DELAY_PARAMETERS, DELAY_TIME_MODULATION_MS, DELAY_TIME_MS, Delay,
};
pub use distortion::{
    DISTORTION_DRIVE, DISTORTION_DRIVE_MODULATION_DB, DISTORTION_ENABLED, DISTORTION_MIX,
    DISTORTION_MIX_MODULATION, DISTORTION_PARAMETERS, DISTORTION_TYPE, Distortion, DistortionType,
};
pub use formant::{
    FORMANT_BAND_COUNT, FORMANT_BAND_LEVEL, FORMANT_BAND_RESONANCE, FORMANT_BAND_TUNE, FORMANT_ENABLED,
    FORMANT_PARAMETERS, FORMANT_X, FORMANT_X_MODULATION, FORMANT_Y, FORMANT_Y_MODULATION, Formant,
    FormantBand, FormantTuning, formant_bands, formant_response_db,
};
pub use reverb::{
    REVERB_DAMPING, REVERB_DAMPING_MODULATION, REVERB_ENABLED, REVERB_FEEDBACK, REVERB_FEEDBACK_MODULATION,
    REVERB_INPUT_GAIN, REVERB_MIX, REVERB_MIX_MODULATION, REVERB_PARAMETERS, Reverb,
};
pub use stutter::{
    STUTTER_ENABLED, STUTTER_PARAMETERS, STUTTER_RATE, STUTTER_RATE_MODULATION_HZ,
    STUTTER_RESAMPLE_MODULATION_HZ, STUTTER_RESAMPLE_RATE, STUTTER_SOFTNESS,
    STUTTER_SOFTNESS_MODULATION_PERCENT, Stutter,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::{InputBlock, OutputBlock};
    use crate::event::{Event, NodeId};
    use crate::osc::{FEEDBACK, FEEDBACK_TRANSPOSE, FEEDBACK_TUNE, OscStack};
    use crate::processor::{PrepareContext, ProcessContext, Processor};
    use std::f64::consts::TAU;

    fn prepared<P: Processor>(mut processor: P, sample_rate: f64, max_block_frames: usize) -> P {
        processor.prepare(&PrepareContext {
            sample_rate,
            max_block_frames,
        });
        processor
    }

    fn render<P: Processor>(
        processor: &mut P,
        input: &[f64],
        output: &mut [f64],
        events: &[Event],
        sample_rate: f64,
    ) {
        let frames = input.len();
        processor.process(
            &ProcessContext {
                sample_rate,
                frame: 0,
                block_frames: frames,
            },
            InputBlock::new(input, 1, frames, frames),
            OutputBlock::new(output, 1, frames, frames),
            events,
        );
    }

    #[test]
    fn distortion_bypasses_then_shapes_into_a_finite_signal() {
        let sample_rate = 48_000.0;
        let frames = 512;
        let input: Vec<f64> = (0..frames)
            .map(|index| (TAU * 440.0 * index as f64 / sample_rate).sin() * 0.8)
            .collect();
        let mut node = prepared(
            Distortion::new(1).with_smoothing_seconds(0.0),
            sample_rate,
            frames,
        );
        let mut output = vec![0.0; frames];
        render(&mut node, &input, &mut output, &[], sample_rate);
        assert_eq!(output, input, "a bypassed distortion must pass the dry signal");
        let events = [
            Event::parameter(NodeId::new(0), DISTORTION_ENABLED, 0, 1.0),
            Event::parameter(NodeId::new(0), DISTORTION_TYPE, 0, 1.0),
            Event::parameter(NodeId::new(0), DISTORTION_DRIVE, 0, 20.0),
            Event::parameter(NodeId::new(0), DISTORTION_MIX, 0, 1.0),
        ];
        render(&mut node, &input, &mut output, &events, sample_rate);
        assert_ne!(output, input);
        assert!(output.iter().all(|sample| sample.is_finite()));
        assert!(output.iter().all(|sample| sample.abs() <= 1.0));
    }

    #[test]
    fn delay_places_the_impulse_at_the_declared_time() {
        let sample_rate = 48_000.0;
        let frames = 6_000;
        let mut input = vec![0.0; frames];
        input[0] = 1.0;
        let mut node = prepared(Delay::new(1).with_smoothing_seconds(0.0), sample_rate, frames);
        let events = [
            Event::parameter(NodeId::new(0), DELAY_ENABLED, 0, 1.0),
            Event::parameter(NodeId::new(0), DELAY_TIME_MS, 0, 100.0),
            Event::parameter(NodeId::new(0), DELAY_FEEDBACK, 0, 0.0),
            Event::parameter(NodeId::new(0), DELAY_MIX, 0, 1.0),
        ];
        let mut output = vec![0.0; frames];
        render(&mut node, &input, &mut output, &events, sample_rate);
        assert!(output[..4_800].iter().all(|sample| sample.abs() < 1e-12));
        assert!((output[4_800] - 1.0).abs() < 1e-9, "{}", output[4_800]);
        assert!(output.iter().all(|sample| sample.is_finite()));
    }

    #[test]
    fn feedback_transpose_and_tune_change_the_feedback_loop() {
        let render_feedback = |transpose: f64, tune: f64| {
            let sample_rate = 48_000.0;
            let frames = 2_048;
            let mut stack = prepared(OscStack::new(1), sample_rate, frames);
            let events = [
                Event::parameter(NodeId::new(0), FEEDBACK, 0, 80.0),
                Event::parameter(NodeId::new(0), FEEDBACK_TRANSPOSE, 0, transpose),
                Event::parameter(NodeId::new(0), FEEDBACK_TUNE, 0, tune),
            ];
            let mut output = vec![0.0; frames];
            stack.process(
                &ProcessContext {
                    sample_rate,
                    frame: 0,
                    block_frames: frames,
                },
                InputBlock::empty(frames),
                OutputBlock::new(&mut output, 1, frames, frames),
                &events,
            );
            assert!(output.iter().all(|sample| sample.is_finite()));
            output
        };
        let plain = render_feedback(0.0, 0.0);
        let transposed = render_feedback(12.0, 0.0);
        let tuned = render_feedback(0.0, 50.0);
        assert_ne!(plain, transposed);
        assert_ne!(plain, tuned);
    }

    #[test]
    fn reverb_rings_after_the_dry_impulse() {
        let sample_rate = 48_000.0;
        let frames = 4_096;
        let mut input = vec![0.0; frames];
        input[0] = 1.0;
        let mut node = prepared(Reverb::new(1).with_smoothing_seconds(0.0), sample_rate, frames);
        let events = [
            Event::parameter(NodeId::new(0), REVERB_ENABLED, 0, 1.0),
            Event::parameter(NodeId::new(0), REVERB_DAMPING, 0, 0.5),
            Event::parameter(NodeId::new(0), REVERB_FEEDBACK, 0, 0.9),
            Event::parameter(NodeId::new(0), REVERB_MIX, 0, 1.0),
        ];
        let mut output = vec![0.0; frames];
        render(&mut node, &input, &mut output, &events, sample_rate);
        assert!(output.iter().all(|sample| sample.is_finite()));
        assert!(
            output.iter().skip(1_000).any(|sample| sample.abs() > 1e-6),
            "the reverb produced no tail"
        );
    }

    #[test]
    fn the_reverb_uses_helms_input_gain_and_an_equal_power_mix() {
        let sample_rate = 48_000.0;
        let frames = 64;
        let mut input = vec![0.0; frames];
        input[0] = 1.0;
        let mut node = prepared(Reverb::new(1).with_smoothing_seconds(0.0), sample_rate, frames);
        let events = [
            Event::parameter(NodeId::new(0), REVERB_ENABLED, 0, 1.0),
            Event::parameter(NodeId::new(0), REVERB_MIX, 0, 0.5),
        ];
        let mut output = vec![0.0; frames];
        render(&mut node, &input, &mut output, &events, sample_rate);
        // With an empty dry buffer the wet path is silent on the first frame, so the first
        // sample is exactly the equal-power dry share. The old linear mix would give 0.5.
        assert!(
            (output[0] - 0.5_f64.sqrt()).abs() < 1e-12,
            "equal-power dry share: {}",
            output[0]
        );
        assert_eq!(REVERB_INPUT_GAIN, 0.015);
    }

    #[test]
    fn formant_morphs_between_vowels_and_stays_finite() {
        let sample_rate = 48_000.0;
        let frames = 2_048;
        let input: Vec<f64> = (0..frames)
            .map(|index| (TAU * 220.0 * index as f64 / sample_rate).sin() * 0.5)
            .collect();
        let render = |x: f64, y: f64| {
            let mut node = prepared(Formant::new(1).with_smoothing_seconds(0.0), sample_rate, frames);
            let events = [
                Event::parameter(NodeId::new(0), FORMANT_ENABLED, 0, 1.0),
                Event::parameter(NodeId::new(0), FORMANT_X, 0, x),
                Event::parameter(NodeId::new(0), FORMANT_Y, 0, y),
            ];
            let mut output = vec![0.0; frames];
            render(&mut node, &input, &mut output, &events, sample_rate);
            assert!(output.iter().all(|sample| sample.is_finite()));
            output
        };
        let i = render(0.0, 0.0);
        let e = render(1.0, 0.0);
        let a = render(0.0, 1.0);
        assert_ne!(i, e);
        assert_ne!(i, a);
    }

    #[test]
    fn the_formant_tuner_moves_each_band_and_reads_back_its_target() {
        let neutral = formant_bands(0.5, 0.5, &FormantTuning::default());
        let mut tuning = FormantTuning::default();
        tuning.tune_semitones[0] = 12.0;
        tuning.resonance_percent[1] = 200.0;
        tuning.level_db[2] = 6.0;
        let tuned = formant_bands(0.5, 0.5, &tuning);
        assert!((tuned[0].frequency_hz - neutral[0].frequency_hz * 2.0).abs() < 1e-9);
        assert!((tuned[1].q - neutral[1].q * 2.0).abs() < 1e-9);
        assert!((tuned[2].gain - neutral[2].gain * 10.0_f64.powf(6.0 / 20.0)).abs() < 1e-12);
        assert!(tuned.iter().all(|band| band.frequency_hz.is_finite()));
        assert!(
            tuned
                .iter()
                .all(|band| band.q.is_finite() && band.gain.is_finite())
        );

        let mut poisoned = FormantTuning::default();
        poisoned.tune_semitones[0] = f64::NAN;
        poisoned.resonance_percent[1] = f64::INFINITY;
        poisoned.level_db[2] = f64::NEG_INFINITY;
        let fallback = formant_bands(f64::NAN, 4.0, &poisoned);
        assert!(fallback.iter().all(|band| band.frequency_hz.is_finite()));
        assert!(
            fallback
                .iter()
                .all(|band| band.q.is_finite() && band.gain.is_finite())
        );
        assert_eq!(fallback, formant_bands(0.5, 1.0, &FormantTuning::default()));

        let sample_rate = 48_000.0;
        let mut formant = prepared(Formant::new(1).with_smoothing_seconds(0.0), sample_rate, 64);
        let events = [
            Event::parameter(NodeId::new(0), FORMANT_X, 0, 0.5),
            Event::parameter(NodeId::new(0), FORMANT_Y, 0, 0.5),
            Event::parameter(NodeId::new(0), FORMANT_BAND_TUNE[0], 0, -7.0),
            Event::parameter(NodeId::new(0), FORMANT_BAND_RESONANCE[1], 0, 250.0),
            Event::parameter(NodeId::new(0), FORMANT_BAND_LEVEL[2], 0, -9.0),
        ];
        let input = [0.0; 64];
        let mut output = [0.0; 64];
        formant.process(
            &ProcessContext {
                sample_rate,
                frame: 0,
                block_frames: 64,
            },
            InputBlock::new(&input, 1, 64, 64),
            OutputBlock::new(&mut output, 1, 64, 64),
            &events,
        );
        assert_eq!(formant.parameter_value(FORMANT_BAND_TUNE[0]), Some(-7.0));
        assert_eq!(formant.parameter_value(FORMANT_BAND_RESONANCE[1]), Some(250.0));
        assert_eq!(formant.parameter_value(FORMANT_BAND_LEVEL[2]), Some(-9.0));
        let mut tuned_node = prepared(Formant::new(1).with_smoothing_seconds(0.0), sample_rate, 64);
        let tuned_events = [
            Event::parameter(NodeId::new(0), FORMANT_ENABLED, 0, 1.0),
            Event::parameter(NodeId::new(0), FORMANT_X, 0, 0.5),
            Event::parameter(NodeId::new(0), FORMANT_Y, 0, 0.5),
            Event::parameter(NodeId::new(0), FORMANT_BAND_TUNE[0], 0, 12.0),
            Event::parameter(NodeId::new(0), FORMANT_BAND_LEVEL[1], 0, 12.0),
        ];
        let mut plain_node = prepared(Formant::new(1).with_smoothing_seconds(0.0), sample_rate, 64);
        let plain_events = [
            Event::parameter(NodeId::new(0), FORMANT_ENABLED, 0, 1.0),
            Event::parameter(NodeId::new(0), FORMANT_X, 0, 0.5),
            Event::parameter(NodeId::new(0), FORMANT_Y, 0, 0.5),
        ];
        let source = [0.5; 64];
        let mut tuned_output = [0.0; 64];
        let mut plain_output = [0.0; 64];
        render(
            &mut tuned_node,
            &source,
            &mut tuned_output,
            &tuned_events,
            sample_rate,
        );
        render(
            &mut plain_node,
            &source,
            &mut plain_output,
            &plain_events,
            sample_rate,
        );
        assert_ne!(tuned_output, plain_output);
    }

    #[test]
    fn the_formant_response_peaks_by_the_morphed_band_frequency() {
        let sample_rate = 48_000.0;
        let tuning = FormantTuning::default();
        let bands = formant_bands(0.0, 1.0, &tuning);
        let peak = formant_response_db(0.0, 1.0, &tuning, bands[0].frequency_hz, sample_rate);
        let far = formant_response_db(0.0, 1.0, &tuning, bands[0].frequency_hz * 4.0, sample_rate);
        assert!(peak.is_finite(), "the peak response was not finite: {peak}");
        assert!(far.is_finite(), "the far response was not finite: {far}");
        assert!(peak > far + 6.0, "peak {peak} dB was not above far {far} dB");
        assert_eq!(
            formant_response_db(0.5, 0.5, &tuning, 1_000.0, 0.0),
            f64::NEG_INFINITY
        );
        assert_eq!(
            formant_response_db(0.5, 0.5, &tuning, f64::NAN, sample_rate),
            f64::NEG_INFINITY
        );
    }

    #[test]
    fn stutter_loops_the_captured_slice_at_the_repeat_rate() {
        let sample_rate = 1_000.0;
        let frames = 400;
        let input: Vec<f64> = (0..frames).map(|index| (index as f64 + 1.0) * 0.001).collect();
        let mut node = prepared(Stutter::new(1).with_smoothing_seconds(0.0), sample_rate, frames);
        let events = [
            Event::parameter(NodeId::new(0), STUTTER_ENABLED, 0, 1.0),
            Event::parameter(NodeId::new(0), STUTTER_RATE, 0, 8.0),
            Event::parameter(NodeId::new(0), STUTTER_RESAMPLE_RATE, 0, 1.0),
            Event::parameter(NodeId::new(0), STUTTER_SOFTNESS, 0, 0.0),
        ];
        let mut output = vec![0.0; frames];
        render(&mut node, &input, &mut output, &events, sample_rate);
        // The slice is 125 frames at 8 steps/s. Helm's window is silent at each period edge
        // even with zero softness, so the interior frames loop the captured slice.
        for (offset, sample) in output[1..125].iter().enumerate() {
            let expected = input[offset + 1];
            assert!(
                (sample - expected).abs() < 1e-12,
                "capture frame {}: {sample} != {expected}",
                offset + 1
            );
        }
        for (index, sample) in output[125..375].iter().enumerate() {
            if index % 125 == 0 {
                assert!(sample.abs() < 1e-12, "edge sample {index}: {sample}");
            } else {
                let expected = input[index % 125];
                assert!(
                    (sample - expected).abs() < 1e-12,
                    "loop frame {index}: {sample} != {expected}"
                );
            }
        }
        assert!(output.iter().all(|sample| sample.is_finite()));
    }

    #[test]
    fn effect_modulation_input_order_is_stable_per_node() {
        let mask = EffectModulationInputs::none()
            .with(EffectModulationTarget::DelayMix)
            .with(EffectModulationTarget::DelayTime);
        assert_eq!(mask.count(), 2);
        assert_eq!(mask.count_for(EffectNode::Delay), 2);
        assert_eq!(
            mask.input_index_for(EffectNode::Delay, EffectModulationTarget::DelayTime),
            Some(0)
        );
        assert_eq!(
            mask.input_index_for(EffectNode::Delay, EffectModulationTarget::DelayMix),
            Some(1)
        );
        assert_eq!(
            mask.input_index_for(EffectNode::Delay, EffectModulationTarget::DistortionDrive),
            None
        );
        assert_eq!(
            EffectModulationTarget::DelayTime.modulation_target().key(),
            "delay_time"
        );
    }

    fn effect_target_value(target: EffectModulationTarget, value: f64) -> Vec<f64> {
        let samples = 16_384;
        let sample_rate = 48_000.0;
        let mask = EffectModulationInputs::none().with(target);
        let mut processor: Box<dyn Processor> = match target.node() {
            EffectNode::Distortion => Box::new(
                Distortion::new(1)
                    .with_smoothing_seconds(0.0)
                    .with_modulation_inputs(mask),
            ),
            EffectNode::Delay => Box::new(
                Delay::new(1)
                    .with_smoothing_seconds(0.0)
                    .with_modulation_inputs(mask),
            ),
            EffectNode::Reverb => Box::new(
                Reverb::new(1)
                    .with_smoothing_seconds(0.0)
                    .with_modulation_inputs(mask),
            ),
            EffectNode::Formant => Box::new(
                Formant::new(1)
                    .with_smoothing_seconds(0.0)
                    .with_modulation_inputs(mask),
            ),
            EffectNode::Stutter => Box::new(
                Stutter::new(1)
                    .with_smoothing_seconds(0.0)
                    .with_modulation_inputs(mask),
            ),
        };
        let node = NodeId::new(0);
        let events = match target {
            EffectModulationTarget::DistortionDrive => vec![
                Event::parameter(node, DISTORTION_ENABLED, 0, 1.0),
                Event::parameter(node, DISTORTION_DRIVE, 0, 0.0),
                Event::parameter(node, DISTORTION_MIX, 0, 1.0),
            ],
            EffectModulationTarget::DistortionMix => vec![
                Event::parameter(node, DISTORTION_ENABLED, 0, 1.0),
                Event::parameter(node, DISTORTION_DRIVE, 0, 20.0),
                Event::parameter(node, DISTORTION_MIX, 0, 0.0),
            ],
            EffectModulationTarget::DelayTime => vec![
                Event::parameter(node, DELAY_ENABLED, 0, 1.0),
                Event::parameter(node, DELAY_TIME_MS, 0, 1.0),
                Event::parameter(node, DELAY_FEEDBACK, 0, 0.0),
                Event::parameter(node, DELAY_MIX, 0, 1.0),
            ],
            EffectModulationTarget::DelayFeedback => vec![
                Event::parameter(node, DELAY_ENABLED, 0, 1.0),
                Event::parameter(node, DELAY_TIME_MS, 0, 1.0),
                Event::parameter(node, DELAY_FEEDBACK, 0, 0.0),
                Event::parameter(node, DELAY_MIX, 0, 1.0),
            ],
            EffectModulationTarget::DelayMix => vec![
                Event::parameter(node, DELAY_ENABLED, 0, 1.0),
                Event::parameter(node, DELAY_TIME_MS, 0, 1.0),
                Event::parameter(node, DELAY_FEEDBACK, 0, 0.0),
                Event::parameter(node, DELAY_MIX, 0, 0.0),
            ],
            EffectModulationTarget::ReverbDamping => vec![
                Event::parameter(node, REVERB_ENABLED, 0, 1.0),
                Event::parameter(node, REVERB_DAMPING, 0, 0.0),
                Event::parameter(node, REVERB_FEEDBACK, 0, 0.8),
                Event::parameter(node, REVERB_MIX, 0, 1.0),
            ],
            EffectModulationTarget::ReverbFeedback => vec![
                Event::parameter(node, REVERB_ENABLED, 0, 1.0),
                Event::parameter(node, REVERB_DAMPING, 0, 0.5),
                Event::parameter(node, REVERB_FEEDBACK, 0, 0.8),
                Event::parameter(node, REVERB_MIX, 0, 1.0),
            ],
            EffectModulationTarget::ReverbMix => vec![
                Event::parameter(node, REVERB_ENABLED, 0, 1.0),
                Event::parameter(node, REVERB_DAMPING, 0, 0.5),
                Event::parameter(node, REVERB_FEEDBACK, 0, 0.9),
                Event::parameter(node, REVERB_MIX, 0, 0.0),
            ],
            EffectModulationTarget::FormantX | EffectModulationTarget::FormantY => {
                vec![Event::parameter(node, FORMANT_ENABLED, 0, 1.0)]
            }
            EffectModulationTarget::StutterRate | EffectModulationTarget::StutterResampleRate => vec![
                Event::parameter(node, STUTTER_ENABLED, 0, 1.0),
                Event::parameter(node, STUTTER_RATE, 0, 8.0),
                Event::parameter(node, STUTTER_RESAMPLE_RATE, 0, 1.0),
                Event::parameter(node, STUTTER_SOFTNESS, 0, 20.0),
            ],
            EffectModulationTarget::StutterSoftness => vec![
                Event::parameter(node, STUTTER_ENABLED, 0, 1.0),
                Event::parameter(node, STUTTER_RATE, 0, 8.0),
                Event::parameter(node, STUTTER_RESAMPLE_RATE, 0, 1.0),
                Event::parameter(node, STUTTER_SOFTNESS, 0, 0.0),
            ],
        };
        processor.prepare(&PrepareContext {
            sample_rate,
            max_block_frames: samples,
        });
        let audio: Vec<f64> = (0..samples)
            .map(|index| {
                let phase = (index as f64 * 220.0 / sample_rate).fract();
                (phase * 2.0 - 1.0) * 0.5
            })
            .collect();
        let channels = processor.input_channels();
        let mut data = vec![0.0; channels * samples];
        data[..samples].copy_from_slice(&audio);
        data[samples..].fill(value);
        let mut output = vec![0.0; samples];
        processor.process(
            &ProcessContext {
                sample_rate,
                frame: 0,
                block_frames: samples,
            },
            InputBlock::new(&data, channels, samples, samples),
            OutputBlock::new(&mut output, 1, samples, samples),
            &events,
        );
        output
    }

    #[test]
    fn every_effect_modulation_target_changes_the_output() {
        for target in EffectModulationTarget::ALL {
            let baseline = effect_target_value(target, 0.0);
            let modulated = effect_target_value(target, 1.0);
            assert!(
                baseline
                    .iter()
                    .zip(&modulated)
                    .any(|(left, right)| left.to_bits() != right.to_bits()),
                "{target:?} should change its effect's output"
            );
        }
    }
}
