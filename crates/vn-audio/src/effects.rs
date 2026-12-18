//! The master-tail effects: distortion, delay, reverb, formant and stutter.
//!
//! Each node is an ordinary stereo processor: fixed buffers allocated in
//! [`Processor::prepare`], sample-accurate parameter events and no allocation, lock or I/O in
//! [`Processor::process`]. The algorithms are Helm-shaped rather than line-for-line ports; the
//! deliberate differences are recorded in `docs/AUDIO-HELM.md`.

use std::f64::consts::{PI, TAU};

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::parameter::{
    ParameterChoice, ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale,
};
use crate::processor::{PrepareContext, ProcessContext, Processor, Tail};
use crate::smooth;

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

/// The distortion drive modulation input's full-scale range, in decibels.
pub const DISTORTION_DRIVE_MODULATION_DB: f64 = 30.0;
/// The distortion mix modulation range.
pub const DISTORTION_MIX_MODULATION: f64 = 1.0;
/// The delay time modulation input's full-scale range, in milliseconds.
pub const DELAY_TIME_MODULATION_MS: f64 = 2_000.0;
/// The delay feedback modulation input's full-scale range, in percentage points.
pub const DELAY_FEEDBACK_MODULATION_PERCENT: f64 = 95.0;
/// The delay mix modulation range.
pub const DELAY_MIX_MODULATION: f64 = 1.0;
/// The reverb damping modulation range.
pub const REVERB_DAMPING_MODULATION: f64 = 1.0;
/// The reverb feedback modulation range.
pub const REVERB_FEEDBACK_MODULATION: f64 = 0.19;
/// The reverb mix modulation range.
pub const REVERB_MIX_MODULATION: f64 = 1.0;
/// The formant X modulation range.
pub const FORMANT_X_MODULATION: f64 = 1.0;
/// The formant Y modulation range.
pub const FORMANT_Y_MODULATION: f64 = 1.0;
/// The stutter rate modulation input's full-scale range, in hertz.
pub const STUTTER_RATE_MODULATION_HZ: f64 = 31.0;
/// The stutter resample-rate modulation input's full-scale range, in hertz.
pub const STUTTER_RESAMPLE_MODULATION_HZ: f64 = 7.75;
/// The stutter softness modulation input's full-scale range, in percentage points.
pub const STUTTER_SOFTNESS_MODULATION_PERCENT: f64 = 100.0;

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

// ---------------------------------------------------------------------------------------------
// Distortion
// ---------------------------------------------------------------------------------------------

/// The distortion bypass switch.
pub const DISTORTION_ENABLED: ParameterId = ParameterId::new(0);
/// The distortion shape, a [`DistortionType::code`].
pub const DISTORTION_TYPE: ParameterId = ParameterId::new(1);
/// The input drive in decibels.
pub const DISTORTION_DRIVE: ParameterId = ParameterId::new(2);
/// The wet/dry mix in `0..=1`.
pub const DISTORTION_MIX: ParameterId = ParameterId::new(3);

const DISTORTION_TYPE_CHOICES: &[ParameterChoice] = &[
    ParameterChoice {
        value: 0.0,
        label: "Soft clip",
    },
    ParameterChoice {
        value: 1.0,
        label: "Hard clip",
    },
    ParameterChoice {
        value: 2.0,
        label: "Linear fold",
    },
    ParameterChoice {
        value: 3.0,
        label: "Sine fold",
    },
];

/// The parameters [`Distortion`] declares.
pub const DISTORTION_PARAMETERS: &[ParameterDescriptor] = &[
    ParameterDescriptor {
        id: DISTORTION_ENABLED,
        name: "Distortion",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Switch,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: SWITCH_CHOICES,
    },
    ParameterDescriptor {
        id: DISTORTION_TYPE,
        name: "Type",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 3.0,
        kind: ParameterKind::Choice,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: DISTORTION_TYPE_CHOICES,
    },
    ParameterDescriptor {
        id: DISTORTION_DRIVE,
        name: "Drive",
        unit: "dB",
        default: 0.0,
        min: -30.0,
        max: 30.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 1,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: DISTORTION_MIX,
        name: "Mix",
        unit: "",
        default: 1.0,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
];

/// The waveshaping shapes a [`Distortion`] can apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DistortionType {
    /// `tanh` soft saturation.
    #[default]
    SoftClip,
    /// A hard clamp to `-1..=1`.
    HardClip,
    /// A triangle fold.
    LinearFold,
    /// A sine fold.
    SinFold,
}

impl DistortionType {
    /// Every shape, in parameter order.
    pub const ALL: [Self; 4] = [Self::SoftClip, Self::HardClip, Self::LinearFold, Self::SinFold];

    /// The numeric value the [`DISTORTION_TYPE`] parameter uses.
    #[must_use]
    pub const fn code(self) -> f64 {
        match self {
            Self::SoftClip => 0.0,
            Self::HardClip => 1.0,
            Self::LinearFold => 2.0,
            Self::SinFold => 3.0,
        }
    }

    /// Decode a parameter value; fractions round to the nearest shape.
    #[must_use]
    pub fn from_code(value: f64) -> Option<Self> {
        if !value.is_finite() {
            return None;
        }
        let index = value.round();
        if !(0.0..=3.0).contains(&index) {
            return None;
        }
        Self::ALL.get(index as usize).copied()
    }

    fn apply(self, sample: f64) -> f64 {
        match self {
            Self::SoftClip => sample.tanh(),
            Self::HardClip => sample.clamp(-1.0, 1.0),
            Self::LinearFold => {
                let adjust = 0.25 * sample + 0.75;
                let range = adjust - adjust.floor();
                (2.0 - 4.0 * range).abs() - 1.0
            }
            Self::SinFold => {
                let adjust = -0.25 * sample + 0.5;
                let range = adjust - adjust.floor();
                (TAU * range).sin()
            }
        }
    }
}

/// A stereo waveshaper with a smoothed bypass, drive and mix.
#[derive(Debug)]
pub struct Distortion {
    channels: usize,
    enabled_target: bool,
    enabled_mix: f64,
    kind_target: DistortionType,
    drive_target: f64,
    drive_current: f64,
    mix_target: f64,
    mix_current: f64,
    smoothing_seconds: f64,
    coefficient: f64,
    modulation: EffectModulationInputs,
}

impl Distortion {
    /// The parameters this node declares.
    pub const PARAMETERS: &'static [ParameterDescriptor] = DISTORTION_PARAMETERS;

    /// A bypassed distortion over `channels` channels (at least one).
    #[must_use]
    pub fn new(channels: usize) -> Self {
        Self {
            channels: channels.max(1),
            enabled_target: false,
            enabled_mix: 0.0,
            kind_target: DistortionType::SoftClip,
            drive_target: 0.0,
            drive_current: 0.0,
            mix_target: 1.0,
            mix_current: 1.0,
            smoothing_seconds: 0.005,
            coefficient: 1.0,
            modulation: EffectModulationInputs::none(),
        }
    }

    /// Set the parameter smoother's time constant in seconds.
    #[must_use]
    pub fn with_smoothing_seconds(mut self, seconds: f64) -> Self {
        self.smoothing_seconds = finite_or(seconds, 0.005).max(0.0);
        self
    }

    /// Add the enabled routed modulation inputs after the audio channels.
    #[must_use]
    pub fn with_modulation_inputs(mut self, modulation: EffectModulationInputs) -> Self {
        self.modulation = modulation;
        self
    }
}

impl Processor for Distortion {
    fn input_channels(&self) -> usize {
        self.channels + self.modulation.count_for(EffectNode::Distortion)
    }

    fn output_channels(&self) -> usize {
        self.channels
    }

    fn parameters(&self) -> &'static [ParameterDescriptor] {
        DISTORTION_PARAMETERS
    }

    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        match parameter {
            DISTORTION_ENABLED => Some(enabled_goal(self.enabled_target)),
            DISTORTION_TYPE => Some(self.kind_target.code()),
            DISTORTION_DRIVE => Some(self.drive_target),
            DISTORTION_MIX => Some(self.mix_target),
            _ => None,
        }
    }

    fn prepare(&mut self, context: &PrepareContext) {
        self.coefficient = smooth::coefficient(self.smoothing_seconds, context.sample_rate);
        self.enabled_mix = enabled_goal(self.enabled_target);
        self.drive_current = self.drive_target;
        self.mix_current = self.mix_target;
    }

    fn reset(&mut self) {
        self.enabled_mix = enabled_goal(self.enabled_target);
        self.drive_current = self.drive_target;
        self.mix_current = self.mix_target;
    }

    fn process(
        &mut self,
        _context: &ProcessContext,
        inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[Event],
    ) {
        let channels = self.channels.min(inputs.channels()).min(outputs.channels());
        let drive_modulation = self
            .modulation
            .input_index_for(EffectNode::Distortion, EffectModulationTarget::DistortionDrive)
            .and_then(|index| inputs.channel(self.channels + index));
        let mix_modulation = self
            .modulation
            .input_index_for(EffectNode::Distortion, EffectModulationTarget::DistortionMix)
            .and_then(|index| inputs.channel(self.channels + index));
        let starting_enabled = self.enabled_target;
        let starting_enabled_mix = self.enabled_mix;
        let starting_kind = self.kind_target;
        let starting_drive_target = self.drive_target;
        let starting_drive = self.drive_current;
        let starting_mix_target = self.mix_target;
        let starting_mix = self.mix_current;
        for channel in 0..channels {
            let Some(output) = outputs.channel_mut(channel) else {
                continue;
            };
            let input = inputs.channel(channel);
            let mut enabled = starting_enabled;
            let mut enabled_mix = starting_enabled_mix;
            let mut kind = starting_kind;
            let mut drive_target = starting_drive_target;
            let mut drive = starting_drive;
            let mut mix_target = starting_mix_target;
            let mut mix = starting_mix;
            let mut event_index = 0_usize;
            for (frame, slot) in output.iter_mut().enumerate() {
                while let Some(event) = events.get(event_index) {
                    if event.frame() as usize > frame {
                        break;
                    }
                    if let Event::Parameter { parameter, value, .. } = *event
                        && value.is_finite()
                    {
                        match parameter {
                            DISTORTION_ENABLED => enabled = switch_value(value),
                            DISTORTION_TYPE => {
                                if let Some(next) = DistortionType::from_code(value) {
                                    kind = next;
                                }
                            }
                            DISTORTION_DRIVE => drive_target = value.clamp(-30.0, 30.0),
                            DISTORTION_MIX => mix_target = value.clamp(0.0, 1.0),
                            _ => {}
                        }
                    }
                    event_index += 1;
                }
                enabled_mix += (enabled_goal(enabled) - enabled_mix) * self.coefficient;
                drive += (drive_target - drive) * self.coefficient;
                mix += (mix_target - mix) * self.coefficient;
                let dry = input.and_then(|source| source.get(frame)).copied().unwrap_or(0.0);
                let effective_drive = (drive
                    + modulation_sample(drive_modulation, frame) * DISTORTION_DRIVE_MODULATION_DB)
                    .clamp(-30.0, 30.0);
                let effective_mix = (mix
                    + modulation_sample(mix_modulation, frame) * DISTORTION_MIX_MODULATION)
                    .clamp(0.0, 1.0);
                let driven = dry * 10.0_f64.powf(effective_drive / 20.0);
                let shaped = kind.apply(driven);
                *slot = dry + (shaped - dry) * effective_mix * enabled_mix;
            }
            self.enabled_target = enabled;
            self.enabled_mix = enabled_mix;
            self.kind_target = kind;
            self.drive_target = drive_target;
            self.drive_current = drive;
            self.mix_target = mix_target;
            self.mix_current = mix;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Delay
// ---------------------------------------------------------------------------------------------

/// The delay bypass switch.
pub const DELAY_ENABLED: ParameterId = ParameterId::new(0);
/// The delay time in milliseconds.
pub const DELAY_TIME_MS: ParameterId = ParameterId::new(1);
/// The feedback amount in percent; negative values invert the loop.
pub const DELAY_FEEDBACK: ParameterId = ParameterId::new(2);
/// The wet/dry mix in `0..=1`.
pub const DELAY_MIX: ParameterId = ParameterId::new(3);

const DELAY_MAX_TIME_MS: f64 = 2_000.0;

/// The parameters [`Delay`] declares.
pub const DELAY_PARAMETERS: &[ParameterDescriptor] = &[
    ParameterDescriptor {
        id: DELAY_ENABLED,
        name: "Delay",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Switch,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: SWITCH_CHOICES,
    },
    ParameterDescriptor {
        id: DELAY_TIME_MS,
        name: "Time",
        unit: "ms",
        default: 350.0,
        min: 1.0,
        max: DELAY_MAX_TIME_MS,
        kind: ParameterKind::Number,
        scale: ParameterScale::Logarithmic,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: DELAY_FEEDBACK,
        name: "Feedback",
        unit: "%",
        default: 40.0,
        min: -95.0,
        max: 95.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: DELAY_MIX,
        name: "Mix",
        unit: "",
        default: 0.5,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
];

/// A stereo delay line with fractional interpolation, feedback and a smoothed bypass.
#[derive(Debug)]
pub struct Delay {
    channels: usize,
    enabled_target: bool,
    enabled_mix: f64,
    time_target: f64,
    time_current: f64,
    feedback_target: f64,
    feedback_current: f64,
    mix_target: f64,
    mix_current: f64,
    sample_rate: f64,
    smoothing_seconds: f64,
    coefficient: f64,
    modulation: EffectModulationInputs,
    buffers: Vec<Vec<f64>>,
    write: Vec<usize>,
}

impl Delay {
    /// The parameters this node declares.
    pub const PARAMETERS: &'static [ParameterDescriptor] = DELAY_PARAMETERS;

    /// A bypassed delay over `channels` channels (at least one).
    #[must_use]
    pub fn new(channels: usize) -> Self {
        Self {
            channels: channels.max(1),
            enabled_target: false,
            enabled_mix: 0.0,
            time_target: 350.0,
            time_current: 350.0,
            feedback_target: 40.0,
            feedback_current: 40.0,
            mix_target: 0.5,
            mix_current: 0.5,
            sample_rate: 0.0,
            smoothing_seconds: 0.01,
            coefficient: 1.0,
            modulation: EffectModulationInputs::none(),
            buffers: Vec::new(),
            write: Vec::new(),
        }
    }

    /// Set the parameter smoother's time constant in seconds.
    #[must_use]
    pub fn with_smoothing_seconds(mut self, seconds: f64) -> Self {
        self.smoothing_seconds = finite_or(seconds, 0.01).max(0.0);
        self
    }

    /// Add the enabled routed modulation inputs after the audio channels.
    #[must_use]
    pub fn with_modulation_inputs(mut self, modulation: EffectModulationInputs) -> Self {
        self.modulation = modulation;
        self
    }

    fn buffer_frames(&self) -> usize {
        if self.sample_rate > 0.0 {
            ((self.sample_rate * DELAY_MAX_TIME_MS / 1_000.0).ceil() as usize).saturating_add(2)
        } else {
            2
        }
    }
}

impl Processor for Delay {
    fn input_channels(&self) -> usize {
        self.channels + self.modulation.count_for(EffectNode::Delay)
    }

    fn output_channels(&self) -> usize {
        self.channels
    }

    fn parameters(&self) -> &'static [ParameterDescriptor] {
        DELAY_PARAMETERS
    }

    fn tail(&self) -> Tail {
        Tail::Unbounded
    }

    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        match parameter {
            DELAY_ENABLED => Some(enabled_goal(self.enabled_target)),
            DELAY_TIME_MS => Some(self.time_target),
            DELAY_FEEDBACK => Some(self.feedback_target),
            DELAY_MIX => Some(self.mix_target),
            _ => None,
        }
    }

    fn prepare(&mut self, context: &PrepareContext) {
        self.sample_rate = if context.sample_rate.is_finite() && context.sample_rate > 0.0 {
            context.sample_rate
        } else {
            0.0
        };
        self.coefficient = smooth::coefficient(self.smoothing_seconds, self.sample_rate);
        self.enabled_mix = enabled_goal(self.enabled_target);
        self.time_current = self.time_target;
        self.feedback_current = self.feedback_target;
        self.mix_current = self.mix_target;
        let frames = self.buffer_frames();
        self.buffers = vec![vec![0.0; frames]; self.channels];
        self.write = vec![0; self.channels];
    }

    fn reset(&mut self) {
        for buffer in &mut self.buffers {
            buffer.fill(0.0);
        }
        self.write.fill(0);
        self.enabled_mix = enabled_goal(self.enabled_target);
        self.time_current = self.time_target;
        self.feedback_current = self.feedback_target;
        self.mix_current = self.mix_target;
    }

    fn process(
        &mut self,
        _context: &ProcessContext,
        inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[Event],
    ) {
        let channels = self.channels.min(inputs.channels()).min(outputs.channels());
        let time_modulation = self
            .modulation
            .input_index_for(EffectNode::Delay, EffectModulationTarget::DelayTime)
            .and_then(|index| inputs.channel(self.channels + index));
        let feedback_modulation = self
            .modulation
            .input_index_for(EffectNode::Delay, EffectModulationTarget::DelayFeedback)
            .and_then(|index| inputs.channel(self.channels + index));
        let mix_modulation = self
            .modulation
            .input_index_for(EffectNode::Delay, EffectModulationTarget::DelayMix)
            .and_then(|index| inputs.channel(self.channels + index));
        let starting_enabled = self.enabled_target;
        let starting_enabled_mix = self.enabled_mix;
        let starting_time_target = self.time_target;
        let starting_time = self.time_current;
        let starting_feedback_target = self.feedback_target;
        let starting_feedback = self.feedback_current;
        let starting_mix_target = self.mix_target;
        let starting_mix = self.mix_current;
        for channel in 0..channels {
            let Some(output) = outputs.channel_mut(channel) else {
                continue;
            };
            let Some(buffer) = self.buffers.get_mut(channel) else {
                continue;
            };
            let input = inputs.channel(channel);
            let mut enabled = starting_enabled;
            let mut enabled_mix = starting_enabled_mix;
            let mut time_target = starting_time_target;
            let mut time = starting_time;
            let mut feedback_target = starting_feedback_target;
            let mut feedback = starting_feedback;
            let mut mix_target = starting_mix_target;
            let mut mix = starting_mix;
            let mut write = self.write.get(channel).copied().unwrap_or(0);
            let mut event_index = 0_usize;
            for (frame, slot) in output.iter_mut().enumerate() {
                while let Some(event) = events.get(event_index) {
                    if event.frame() as usize > frame {
                        break;
                    }
                    if let Event::Parameter { parameter, value, .. } = *event
                        && value.is_finite()
                    {
                        match parameter {
                            DELAY_ENABLED => enabled = switch_value(value),
                            DELAY_TIME_MS => time_target = value.clamp(1.0, DELAY_MAX_TIME_MS),
                            DELAY_FEEDBACK => feedback_target = value.clamp(-95.0, 95.0),
                            DELAY_MIX => mix_target = value.clamp(0.0, 1.0),
                            _ => {}
                        }
                    }
                    event_index += 1;
                }
                enabled_mix += (enabled_goal(enabled) - enabled_mix) * self.coefficient;
                time += (time_target - time) * self.coefficient;
                feedback += (feedback_target - feedback) * self.coefficient;
                mix += (mix_target - mix) * self.coefficient;
                let effective_time = (time
                    + modulation_sample(time_modulation, frame) * DELAY_TIME_MODULATION_MS)
                    .clamp(1.0, DELAY_MAX_TIME_MS);
                let effective_feedback = (feedback
                    + modulation_sample(feedback_modulation, frame) * DELAY_FEEDBACK_MODULATION_PERCENT)
                    .clamp(-95.0, 95.0);
                let effective_mix =
                    (mix + modulation_sample(mix_modulation, frame) * DELAY_MIX_MODULATION).clamp(0.0, 1.0);
                let capacity = buffer.len();
                let capacity_f = capacity as f64;
                if capacity < 4 {
                    *slot = input.and_then(|source| source.get(frame)).copied().unwrap_or(0.0);
                    continue;
                }
                write %= capacity;
                let delay = (effective_time * self.sample_rate / 1_000.0).clamp(1.0, capacity_f - 2.0);
                let read = (write as f64 - delay).rem_euclid(capacity_f);
                let first = read.floor() as usize % capacity;
                let second = (first + 1) % capacity;
                let fraction = read - read.floor();
                let wet = buffer[first] * (1.0 - fraction) + buffer[second] * fraction;
                let dry = input.and_then(|source| source.get(frame)).copied().unwrap_or(0.0);
                let value = dry + wet * (effective_feedback / 100.0);
                buffer[write] = value;
                write = (write + 1) % capacity;
                *slot = dry + (wet - dry) * effective_mix * enabled_mix;
            }
            self.enabled_target = enabled;
            self.enabled_mix = enabled_mix;
            self.time_target = time_target;
            self.time_current = time;
            self.feedback_target = feedback_target;
            self.feedback_current = feedback;
            self.mix_target = mix_target;
            self.mix_current = mix;
            if let Some(index) = self.write.get_mut(channel) {
                *index = write;
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Reverb
// ---------------------------------------------------------------------------------------------

/// The reverb bypass switch.
pub const REVERB_ENABLED: ParameterId = ParameterId::new(0);
/// The high-frequency damping in `0..=1`.
pub const REVERB_DAMPING: ParameterId = ParameterId::new(1);
/// The feedback/decay amount in `0.8..=0.99`.
pub const REVERB_FEEDBACK: ParameterId = ParameterId::new(2);
/// The wet/dry mix in `0..=1`.
pub const REVERB_MIX: ParameterId = ParameterId::new(3);

/// Helm's fixed reverb input gain.
pub const REVERB_INPUT_GAIN: f64 = 0.015;
const REVERB_COMB_TUNINGS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const REVERB_ALLPASS_TUNINGS: [usize; 4] = [556, 441, 341, 225];
const REVERB_STEREO_SPREAD: usize = 23;

/// The parameters [`Reverb`] declares.
pub const REVERB_PARAMETERS: &[ParameterDescriptor] = &[
    ParameterDescriptor {
        id: REVERB_ENABLED,
        name: "Reverb",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Switch,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: SWITCH_CHOICES,
    },
    ParameterDescriptor {
        id: REVERB_DAMPING,
        name: "Damping",
        unit: "",
        default: 0.5,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: REVERB_FEEDBACK,
        name: "Feedback",
        unit: "",
        default: 0.9,
        min: 0.8,
        max: 0.99,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: REVERB_MIX,
        name: "Mix",
        unit: "",
        default: 0.5,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
];

#[derive(Debug)]
struct ReverbChannel {
    combs: Vec<Vec<f64>>,
    comb_index: Vec<usize>,
    comb_filtered: Vec<f64>,
    allpasses: Vec<Vec<f64>>,
    allpass_index: Vec<usize>,
}

impl ReverbChannel {
    fn new(sample_rate: f64, channel: usize, channels: usize) -> Self {
        let scale = if sample_rate > 0.0 {
            (sample_rate / 44_100.0).clamp(0.1, 8.0)
        } else {
            1.0
        };
        let spread = if channels == 2 {
            channel * REVERB_STEREO_SPREAD
        } else {
            0
        };
        let combs = REVERB_COMB_TUNINGS
            .iter()
            .map(|tuning| {
                let frames = (((tuning + spread) as f64 * scale).round() as usize).max(2);
                vec![0.0; frames]
            })
            .collect();
        let allpasses = REVERB_ALLPASS_TUNINGS
            .iter()
            .map(|tuning| {
                let frames = (((tuning + spread) as f64 * scale).round() as usize).max(2);
                vec![0.0; frames]
            })
            .collect();
        Self {
            combs,
            comb_index: vec![0; REVERB_COMB_TUNINGS.len()],
            comb_filtered: vec![0.0; REVERB_COMB_TUNINGS.len()],
            allpasses,
            allpass_index: vec![0; REVERB_ALLPASS_TUNINGS.len()],
        }
    }

    fn clear(&mut self) {
        for buffer in &mut self.combs {
            buffer.fill(0.0);
        }
        for buffer in &mut self.allpasses {
            buffer.fill(0.0);
        }
        self.comb_index.fill(0);
        self.comb_filtered.fill(0.0);
        self.allpass_index.fill(0);
    }

    fn tick(&mut self, input: f64, feedback: f64, damping: f64) -> f64 {
        let mut total = 0.0;
        for (index, buffer) in self.combs.iter_mut().enumerate() {
            let capacity = buffer.len();
            let position = self.comb_index.get(index).copied().unwrap_or(0) % capacity;
            let read = buffer[position];
            let filtered = read * (1.0 - damping) + self.comb_filtered[index] * damping;
            self.comb_filtered[index] = filtered;
            buffer[position] = input + filtered * feedback;
            self.comb_index[index] = (position + 1) % capacity;
            total += read;
        }
        for (index, buffer) in self.allpasses.iter_mut().enumerate() {
            let capacity = buffer.len();
            let position = self.allpass_index.get(index).copied().unwrap_or(0) % capacity;
            let read = buffer[position];
            let output = read - total;
            buffer[position] = total + read * 0.5;
            self.allpass_index[index] = (position + 1) % capacity;
            total = output;
        }
        total
    }
}

/// A stereo Schroeder/Freeverb-style reverb with damping, feedback and a smoothed bypass.
///
/// The wet input is scaled by Helm's [`REVERB_INPUT_GAIN`] (`0.015`) and the dry/wet control
/// is an equal-power crossfade (`sqrt(1 - mix)` dry and `sqrt(mix)` wet), which is the level
/// and curve the Helm reference reverb uses.
#[derive(Debug)]
pub struct Reverb {
    channels: usize,
    enabled_target: bool,
    enabled_mix: f64,
    damping_target: f64,
    damping_current: f64,
    feedback_target: f64,
    feedback_current: f64,
    mix_target: f64,
    mix_current: f64,
    smoothing_seconds: f64,
    coefficient: f64,
    modulation: EffectModulationInputs,
    states: Vec<ReverbChannel>,
}

impl Reverb {
    /// The parameters this node declares.
    pub const PARAMETERS: &'static [ParameterDescriptor] = REVERB_PARAMETERS;

    /// A bypassed reverb over `channels` channels (at least one).
    #[must_use]
    pub fn new(channels: usize) -> Self {
        Self {
            channels: channels.max(1),
            enabled_target: false,
            enabled_mix: 0.0,
            damping_target: 0.5,
            damping_current: 0.5,
            feedback_target: 0.9,
            feedback_current: 0.9,
            mix_target: 0.5,
            mix_current: 0.5,
            smoothing_seconds: 0.01,
            coefficient: 1.0,
            modulation: EffectModulationInputs::none(),
            states: Vec::new(),
        }
    }

    /// Set the parameter smoother's time constant in seconds.
    #[must_use]
    pub fn with_smoothing_seconds(mut self, seconds: f64) -> Self {
        self.smoothing_seconds = finite_or(seconds, 0.01).max(0.0);
        self
    }

    /// Add the enabled routed modulation inputs after the audio channels.
    #[must_use]
    pub fn with_modulation_inputs(mut self, modulation: EffectModulationInputs) -> Self {
        self.modulation = modulation;
        self
    }
}

impl Processor for Reverb {
    fn input_channels(&self) -> usize {
        self.channels + self.modulation.count_for(EffectNode::Reverb)
    }

    fn output_channels(&self) -> usize {
        self.channels
    }

    fn parameters(&self) -> &'static [ParameterDescriptor] {
        REVERB_PARAMETERS
    }

    fn tail(&self) -> Tail {
        Tail::Unbounded
    }

    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        match parameter {
            REVERB_ENABLED => Some(enabled_goal(self.enabled_target)),
            REVERB_DAMPING => Some(self.damping_target),
            REVERB_FEEDBACK => Some(self.feedback_target),
            REVERB_MIX => Some(self.mix_target),
            _ => None,
        }
    }

    fn prepare(&mut self, context: &PrepareContext) {
        let sample_rate = if context.sample_rate.is_finite() {
            context.sample_rate
        } else {
            0.0
        };
        self.coefficient = smooth::coefficient(self.smoothing_seconds, sample_rate);
        self.enabled_mix = enabled_goal(self.enabled_target);
        self.damping_current = self.damping_target;
        self.feedback_current = self.feedback_target;
        self.mix_current = self.mix_target;
        self.states = (0..self.channels)
            .map(|channel| ReverbChannel::new(sample_rate, channel, self.channels))
            .collect();
    }

    fn reset(&mut self) {
        for state in &mut self.states {
            state.clear();
        }
        self.enabled_mix = enabled_goal(self.enabled_target);
        self.damping_current = self.damping_target;
        self.feedback_current = self.feedback_target;
        self.mix_current = self.mix_target;
    }

    fn process(
        &mut self,
        _context: &ProcessContext,
        inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[Event],
    ) {
        let channels = self.channels.min(inputs.channels()).min(outputs.channels());
        let damping_modulation = self
            .modulation
            .input_index_for(EffectNode::Reverb, EffectModulationTarget::ReverbDamping)
            .and_then(|index| inputs.channel(self.channels + index));
        let feedback_modulation = self
            .modulation
            .input_index_for(EffectNode::Reverb, EffectModulationTarget::ReverbFeedback)
            .and_then(|index| inputs.channel(self.channels + index));
        let mix_modulation = self
            .modulation
            .input_index_for(EffectNode::Reverb, EffectModulationTarget::ReverbMix)
            .and_then(|index| inputs.channel(self.channels + index));
        let starting_enabled = self.enabled_target;
        let starting_enabled_mix = self.enabled_mix;
        let starting_damping_target = self.damping_target;
        let starting_damping = self.damping_current;
        let starting_feedback_target = self.feedback_target;
        let starting_feedback = self.feedback_current;
        let starting_mix_target = self.mix_target;
        let starting_mix = self.mix_current;
        for channel in 0..channels {
            let Some(output) = outputs.channel_mut(channel) else {
                continue;
            };
            let input = inputs.channel(channel);
            let Some(state) = self.states.get_mut(channel) else {
                continue;
            };
            let mut enabled = starting_enabled;
            let mut enabled_mix = starting_enabled_mix;
            let mut damping_target = starting_damping_target;
            let mut damping = starting_damping;
            let mut feedback_target = starting_feedback_target;
            let mut feedback = starting_feedback;
            let mut mix_target = starting_mix_target;
            let mut mix = starting_mix;
            let mut event_index = 0_usize;
            for (frame, slot) in output.iter_mut().enumerate() {
                while let Some(event) = events.get(event_index) {
                    if event.frame() as usize > frame {
                        break;
                    }
                    if let Event::Parameter { parameter, value, .. } = *event
                        && value.is_finite()
                    {
                        match parameter {
                            REVERB_ENABLED => enabled = switch_value(value),
                            REVERB_DAMPING => damping_target = value.clamp(0.0, 1.0),
                            REVERB_FEEDBACK => feedback_target = value.clamp(0.8, 0.99),
                            REVERB_MIX => mix_target = value.clamp(0.0, 1.0),
                            _ => {}
                        }
                    }
                    event_index += 1;
                }
                enabled_mix += (enabled_goal(enabled) - enabled_mix) * self.coefficient;
                damping += (damping_target - damping) * self.coefficient;
                feedback += (feedback_target - feedback) * self.coefficient;
                mix += (mix_target - mix) * self.coefficient;
                let effective_damping = (damping
                    + modulation_sample(damping_modulation, frame) * REVERB_DAMPING_MODULATION)
                    .clamp(0.0, 1.0);
                let effective_feedback = (feedback
                    + modulation_sample(feedback_modulation, frame) * REVERB_FEEDBACK_MODULATION)
                    .clamp(0.8, 0.99);
                let effective_mix =
                    (mix + modulation_sample(mix_modulation, frame) * REVERB_MIX_MODULATION).clamp(0.0, 1.0);
                let dry = input.and_then(|source| source.get(frame)).copied().unwrap_or(0.0);
                let wet = state.tick(dry * REVERB_INPUT_GAIN, effective_feedback, effective_damping);
                let wet_gain = effective_mix.sqrt();
                let dry_gain = (1.0 - effective_mix).sqrt();
                let mixed = dry * dry_gain + wet * wet_gain;
                *slot = dry + (mixed - dry) * enabled_mix;
            }
            self.enabled_target = enabled;
            self.enabled_mix = enabled_mix;
            self.damping_target = damping_target;
            self.damping_current = damping;
            self.feedback_target = feedback_target;
            self.feedback_current = feedback;
            self.mix_target = mix_target;
            self.mix_current = mix;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Formant
// ---------------------------------------------------------------------------------------------

/// The formant bypass switch.
pub const FORMANT_ENABLED: ParameterId = ParameterId::new(0);
/// The horizontal vowel position in `0..=1`.
pub const FORMANT_X: ParameterId = ParameterId::new(1);
/// The vertical vowel position in `0..=1`.
pub const FORMANT_Y: ParameterId = ParameterId::new(2);

/// How many parallel formant bands the node carries.
pub const FORMANT_BAND_COUNT: usize = 4;

/// The four-band tuner: each band's semitone offset from the X/Y vowel target.
///
/// The offset is applied to the vowel frequency after the morph, so the default `0` keeps the
/// Helm vowel family unchanged. Bands are addressed by index in the same order as
/// [`FORMANT_BAND_COUNT`].
pub const FORMANT_BAND_TUNE: [ParameterId; FORMANT_BAND_COUNT] = [
    ParameterId::new(3),
    ParameterId::new(6),
    ParameterId::new(9),
    ParameterId::new(12),
];

/// The four-band tuner: each band's resonance as a percentage of the vowel target.
///
/// `100` keeps the vowel's own Q; lower values widen the band and higher values narrow it.
pub const FORMANT_BAND_RESONANCE: [ParameterId; FORMANT_BAND_COUNT] = [
    ParameterId::new(4),
    ParameterId::new(7),
    ParameterId::new(10),
    ParameterId::new(13),
];

/// The four-band tuner: each band's level offset in decibels from the vowel target.
///
/// `0` keeps the vowel's own band gain; negative values attenuate and positive values lift it.
pub const FORMANT_BAND_LEVEL: [ParameterId; FORMANT_BAND_COUNT] = [
    ParameterId::new(5),
    ParameterId::new(8),
    ParameterId::new(11),
    ParameterId::new(14),
];

const FORMANT_BAND_TUNE_DEFAULT: [f64; FORMANT_BAND_COUNT] = [0.0; FORMANT_BAND_COUNT];
const FORMANT_BAND_RESONANCE_DEFAULT: [f64; FORMANT_BAND_COUNT] = [100.0; FORMANT_BAND_COUNT];
const FORMANT_BAND_LEVEL_DEFAULT: [f64; FORMANT_BAND_COUNT] = [0.0; FORMANT_BAND_COUNT];
const FORMANT_BAND_TUNE_MIN: f64 = -24.0;
const FORMANT_BAND_TUNE_MAX: f64 = 24.0;
const FORMANT_BAND_RESONANCE_MIN: f64 = 25.0;
const FORMANT_BAND_RESONANCE_MAX: f64 = 400.0;
const FORMANT_BAND_LEVEL_MIN: f64 = -48.0;
const FORMANT_BAND_LEVEL_MAX: f64 = 12.0;

/// The parameters [`Formant`] declares.
///
/// The X/Y vowel pair is followed by the four-band tuner in band order, each band carrying a
/// tune, resonance and level descriptor.
pub const FORMANT_PARAMETERS: &[ParameterDescriptor] = &[
    ParameterDescriptor {
        id: FORMANT_ENABLED,
        name: "Formant",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Switch,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: SWITCH_CHOICES,
    },
    ParameterDescriptor {
        id: FORMANT_X,
        name: "Vowel X",
        unit: "",
        default: 0.5,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_Y,
        name: "Vowel Y",
        unit: "",
        default: 0.5,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_TUNE[0],
        name: "Band 1 tune",
        unit: "st",
        default: 0.0,
        min: FORMANT_BAND_TUNE_MIN,
        max: FORMANT_BAND_TUNE_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 1,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_TUNE[1],
        name: "Band 2 tune",
        unit: "st",
        default: 0.0,
        min: FORMANT_BAND_TUNE_MIN,
        max: FORMANT_BAND_TUNE_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 1,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_TUNE[2],
        name: "Band 3 tune",
        unit: "st",
        default: 0.0,
        min: FORMANT_BAND_TUNE_MIN,
        max: FORMANT_BAND_TUNE_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 1,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_TUNE[3],
        name: "Band 4 tune",
        unit: "st",
        default: 0.0,
        min: FORMANT_BAND_TUNE_MIN,
        max: FORMANT_BAND_TUNE_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 1,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_RESONANCE[0],
        name: "Band 1 resonance",
        unit: "%",
        default: 100.0,
        min: FORMANT_BAND_RESONANCE_MIN,
        max: FORMANT_BAND_RESONANCE_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_RESONANCE[1],
        name: "Band 2 resonance",
        unit: "%",
        default: 100.0,
        min: FORMANT_BAND_RESONANCE_MIN,
        max: FORMANT_BAND_RESONANCE_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_RESONANCE[2],
        name: "Band 3 resonance",
        unit: "%",
        default: 100.0,
        min: FORMANT_BAND_RESONANCE_MIN,
        max: FORMANT_BAND_RESONANCE_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_RESONANCE[3],
        name: "Band 4 resonance",
        unit: "%",
        default: 100.0,
        min: FORMANT_BAND_RESONANCE_MIN,
        max: FORMANT_BAND_RESONANCE_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_LEVEL[0],
        name: "Band 1 level",
        unit: "dB",
        default: 0.0,
        min: FORMANT_BAND_LEVEL_MIN,
        max: FORMANT_BAND_LEVEL_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 1,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_LEVEL[1],
        name: "Band 2 level",
        unit: "dB",
        default: 0.0,
        min: FORMANT_BAND_LEVEL_MIN,
        max: FORMANT_BAND_LEVEL_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 1,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_LEVEL[2],
        name: "Band 3 level",
        unit: "dB",
        default: 0.0,
        min: FORMANT_BAND_LEVEL_MIN,
        max: FORMANT_BAND_LEVEL_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 1,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_LEVEL[3],
        name: "Band 4 level",
        unit: "dB",
        default: 0.0,
        min: FORMANT_BAND_LEVEL_MIN,
        max: FORMANT_BAND_LEVEL_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 1,
        format: ParameterFormat::Plain,
        choices: &[],
    },
];

#[derive(Debug, Clone, Copy)]
struct Vowel {
    /// The four band centres on the MIDI note scale, as Helm stores them.
    midi: [f64; FORMANT_BAND_COUNT],
    q: [f64; FORMANT_BAND_COUNT],
    /// The four band gains in decibels before the magnitude conversion.
    gain_db: [f64; FORMANT_BAND_COUNT],
    /// The vowel's overall output gain in decibels.
    decibels: f64,
}

// Helm's vowel tables: the filter centres are MIDI note values (converted by MidiScale), the
// gain column is in decibels (converted by MagnitudeScale) and the last value is the vowel's
// total output gain in decibels. These are behaviour constants measured from the Helm
// reference, not copied assets or source text.
const VOWEL_A: Vowel = Vowel {
    midi: [
        75.755_234_332_7,
        84.545_470_602_3,
        100.085_003_17,
        101.645_729_657,
    ],
    q: [10.0, 12.0, 16.0, 16.0],
    gain_db: [24.0, 18.0, 17.0, 16.0],
    decibels: -4.0,
};
const VOWEL_E: Vowel = Vowel {
    midi: [67.349_957_715, 92.399_511_81, 99.755_234_332_7, 103.349_957_715],
    q: [10.0, 12.0, 16.0, 16.0],
    gain_db: [24.0, 10.0, 12.0, 10.0],
    decibels: -2.0,
};
const VOWEL_I: Vowel = Vowel {
    midi: [61.782_592_517_9, 94.049_554_095, 101.038_216_78, 103.618_371_471],
    q: [13.0, 12.0, 16.0, 16.0],
    gain_db: [24.0, 9.0, 6.0, 4.0],
    decibels: -2.0,
};
const VOWEL_O: Vowel = Vowel {
    midi: [67.349_957_715, 79.349_957_715, 99.755_234_332_7, 101.038_216_78],
    q: [11.0, 12.0, 16.0, 16.0],
    gain_db: [24.0, 14.0, 12.0, 12.0],
    decibels: -4.0,
};

#[derive(Debug, Clone, Copy, Default)]
struct BiquadState {
    z1: f64,
    z2: f64,
}

impl BiquadState {
    fn clear(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    fn bandpass(&mut self, input: f64, frequency: f64, q: f64, sample_rate: f64) -> f64 {
        let nyquist = sample_rate * 0.5;
        if nyquist <= 0.0 {
            return 0.0;
        }
        let frequency = frequency.clamp(1.0, nyquist * 0.95);
        let q = q.clamp(0.1, 64.0);
        let omega = TAU * frequency / sample_rate;
        let alpha = omega.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        let b0 = alpha / a0;
        let b2 = -alpha / a0;
        let a1 = -2.0 * omega.cos() / a0;
        let a2 = (1.0 - alpha) / a0;
        let output = b0 * input + self.z1;
        self.z1 = self.z2 - a1 * output;
        self.z2 = b2 * input - a2 * output;
        output
    }
}

#[derive(Debug, Clone, Copy)]
struct FormantChannel {
    bands: [BiquadState; FORMANT_BAND_COUNT],
}

impl FormantChannel {
    const fn new() -> Self {
        Self {
            bands: [BiquadState { z1: 0.0, z2: 0.0 }; FORMANT_BAND_COUNT],
        }
    }

    fn clear(&mut self) {
        for band in &mut self.bands {
            band.clear();
        }
    }
}

fn blend_row(left: f64, right: f64, x: f64) -> f64 {
    left + (right - left) * x
}

fn blend_vowels(left: Vowel, right: Vowel, x: f64) -> Vowel {
    let mut vowel = Vowel {
        midi: [0.0; FORMANT_BAND_COUNT],
        q: [0.0; FORMANT_BAND_COUNT],
        gain_db: [0.0; FORMANT_BAND_COUNT],
        decibels: 0.0,
    };
    for index in 0..FORMANT_BAND_COUNT {
        // Helm interpolates the MIDI note (a logarithmic frequency) and the decibel gain
        // linearly, then converts both at the end.
        vowel.midi[index] = blend_row(left.midi[index], right.midi[index], x);
        vowel.q[index] = blend_row(left.q[index], right.q[index], x);
        vowel.gain_db[index] = blend_row(left.gain_db[index], right.gain_db[index], x);
    }
    vowel.decibels = blend_row(left.decibels, right.decibels, x);
    vowel
}

fn midi_to_hz(note: f64) -> f64 {
    440.0 * 2.0_f64.powf((note - 69.0) / 12.0)
}

fn formant_magnitude(decibels: f64) -> f64 {
    // Helm's MagnitudeScale clamps its lookup to -60..60 dB.
    10.0_f64.powf(decibels.clamp(-60.0, 60.0) / 20.0)
}

fn formant_vowel(x: f64, y: f64) -> Vowel {
    // Helm's corners: A top-left, O top-right, I bottom-left, E bottom-right.
    let top = blend_vowels(VOWEL_A, VOWEL_O, x);
    let bottom = blend_vowels(VOWEL_I, VOWEL_E, x);
    blend_vowels(bottom, top, y)
}

/// One formant band after the vowel morph and the per-band tuner are applied.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormantBand {
    /// The band-pass centre frequency in hertz.
    pub frequency_hz: f64,
    /// The band-pass quality factor.
    pub q: f64,
    /// The linear band gain summed into the wet signal.
    pub gain: f64,
}

/// The per-band tuner offsets applied on top of the X/Y vowel morph.
///
/// A neutral tuning (all zero decibels and semitones, all resonance at 100%) reproduces the
/// original vowel morph exactly. The offsets are clamped to the descriptor ranges so a
/// control-side response drawing and the audio node agree on the same band values.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormantTuning {
    /// Each band's semitone offset from the morphed vowel frequency.
    pub tune_semitones: [f64; FORMANT_BAND_COUNT],
    /// Each band's resonance as a percentage of the morphed vowel Q.
    pub resonance_percent: [f64; FORMANT_BAND_COUNT],
    /// Each band's decibel offset from the morphed vowel gain.
    pub level_db: [f64; FORMANT_BAND_COUNT],
}

impl Default for FormantTuning {
    fn default() -> Self {
        Self {
            tune_semitones: FORMANT_BAND_TUNE_DEFAULT,
            resonance_percent: FORMANT_BAND_RESONANCE_DEFAULT,
            level_db: FORMANT_BAND_LEVEL_DEFAULT,
        }
    }
}

fn tuner_band(
    midi: [f64; FORMANT_BAND_COUNT],
    q: [f64; FORMANT_BAND_COUNT],
    gain_db: [f64; FORMANT_BAND_COUNT],
    tuning: &FormantTuning,
) -> [FormantBand; FORMANT_BAND_COUNT] {
    let mut bands = [FormantBand {
        frequency_hz: 1.0,
        q: 0.1,
        gain: 0.0,
    }; FORMANT_BAND_COUNT];
    for (index, band) in bands.iter_mut().enumerate() {
        let tune =
            finite_or(tuning.tune_semitones[index], 0.0).clamp(FORMANT_BAND_TUNE_MIN, FORMANT_BAND_TUNE_MAX);
        let resonance = finite_or(tuning.resonance_percent[index], 100.0)
            .clamp(FORMANT_BAND_RESONANCE_MIN, FORMANT_BAND_RESONANCE_MAX);
        let level =
            finite_or(tuning.level_db[index], 0.0).clamp(FORMANT_BAND_LEVEL_MIN, FORMANT_BAND_LEVEL_MAX);
        band.frequency_hz = midi_to_hz(midi[index]) * 2.0_f64.powf(tune / 12.0);
        band.q = (q[index] * resonance / 100.0).clamp(0.1, 64.0);
        band.gain = formant_magnitude(gain_db[index] + level);
    }
    bands
}

/// The four effective formant bands for an X/Y position and a per-band tuner.
///
/// This is the same equation the audio node runs per sample, so a response view or a band
/// readout cannot drift from the rendered filter. Non-finite positions fall back to the
/// centre of the vowel plane; out-of-range positions and tuning offsets are clamped.
#[must_use]
pub fn formant_bands(x: f64, y: f64, tuning: &FormantTuning) -> [FormantBand; FORMANT_BAND_COUNT] {
    let x = finite_or(x, 0.5).clamp(0.0, 1.0);
    let y = finite_or(y, 0.5).clamp(0.0, 1.0);
    let vowel = formant_vowel(x, y);
    tuner_band(vowel.midi, vowel.q, vowel.gain_db, tuning)
}

/// The vowel's overall output gain in decibels at an X/Y position.
fn formant_total_gain_db(x: f64, y: f64) -> f64 {
    let x = finite_or(x, 0.5).clamp(0.0, 1.0);
    let y = finite_or(y, 0.5).clamp(0.0, 1.0);
    formant_vowel(x, y).decibels
}

/// The magnitude of the parallel formant response at one frequency, in decibels.
///
/// The sum is complex, exactly like the parallel biquads the node renders, so two bands whose
/// tails overlap can cancel instead of merely adding magnitudes. A non-positive sample rate
/// or a zero magnitude returns `-inf`, matching [`filter_response_db`](crate::filter_response_db).
#[must_use]
pub fn formant_response_db(
    x: f64,
    y: f64,
    tuning: &FormantTuning,
    frequency_hz: f64,
    sample_rate: f64,
) -> f64 {
    if !sample_rate.is_finite() || sample_rate <= 0.0 {
        return f64::NEG_INFINITY;
    }
    let nyquist = sample_rate * 0.5;
    let frequency = if frequency_hz.is_finite() {
        frequency_hz.clamp(0.0, nyquist)
    } else {
        0.0
    };
    let omega = std::f64::consts::TAU * frequency / sample_rate;
    let z1_re = omega.cos();
    let z1_im = -omega.sin();
    let z2_re = (2.0 * omega).cos();
    let z2_im = -(2.0 * omega).sin();
    let mut wet_re = 0.0;
    let mut wet_im = 0.0;
    for band in formant_bands(x, y, tuning) {
        let frequency = band.frequency_hz.clamp(1.0, nyquist * 0.95);
        if nyquist <= 0.0 {
            continue;
        }
        let omega = std::f64::consts::TAU * frequency / sample_rate;
        let alpha = omega.sin() / (2.0 * band.q.max(0.1));
        let a0 = 1.0 + alpha;
        let b0 = alpha / a0;
        let b2 = -alpha / a0;
        let a1 = -2.0 * omega.cos() / a0;
        let a2 = (1.0 - alpha) / a0;
        // H(z) = (b0 + b2 z^-2) / (1 + a1 z^-1 + a2 z^-2), z^-1 = e^(-j omega).
        let numerator_re = b0 + b2 * z2_re;
        let numerator_im = b2 * z2_im;
        let denominator_re = 1.0 + a1 * z1_re + a2 * z2_re;
        let denominator_im = a1 * z1_im + a2 * z2_im;
        let denominator = denominator_re * denominator_re + denominator_im * denominator_im;
        if denominator <= 0.0 {
            continue;
        }
        let response_re = (numerator_re * denominator_re + numerator_im * denominator_im) / denominator;
        let response_im = (numerator_im * denominator_re - numerator_re * denominator_im) / denominator;
        wet_re += band.gain * response_re;
        wet_im += band.gain * response_im;
    }
    let magnitude = (wet_re * wet_re + wet_im * wet_im).sqrt();
    if magnitude > 0.0 {
        20.0 * magnitude.log10() + formant_total_gain_db(x, y)
    } else {
        f64::NEG_INFINITY
    }
}

/// A four-band parallel formant filter with a two-axis vowel morph, a per-band tuner and a
/// smoothed bypass. The bands are Helm's gained band-pass biquads driven by Helm's vowel
/// tables, and their sum is scaled by the vowel's total output gain.
#[derive(Debug)]
pub struct Formant {
    channels: usize,
    enabled_target: bool,
    enabled_mix: f64,
    x_target: f64,
    x_current: f64,
    y_target: f64,
    y_current: f64,
    band_tune_target: [f64; FORMANT_BAND_COUNT],
    band_resonance_target: [f64; FORMANT_BAND_COUNT],
    band_level_target: [f64; FORMANT_BAND_COUNT],
    band_frequency_scale_target: [f64; FORMANT_BAND_COUNT],
    band_frequency_scale_current: [f64; FORMANT_BAND_COUNT],
    band_q_scale_target: [f64; FORMANT_BAND_COUNT],
    band_q_scale_current: [f64; FORMANT_BAND_COUNT],
    band_gain_scale_target: [f64; FORMANT_BAND_COUNT],
    band_gain_scale_current: [f64; FORMANT_BAND_COUNT],
    sample_rate: f64,
    smoothing_seconds: f64,
    coefficient: f64,
    modulation: EffectModulationInputs,
    states: Vec<FormantChannel>,
}

impl Formant {
    /// The parameters this node declares.
    pub const PARAMETERS: &'static [ParameterDescriptor] = FORMANT_PARAMETERS;

    /// A bypassed formant filter over `channels` channels (at least one).
    #[must_use]
    pub fn new(channels: usize) -> Self {
        Self {
            channels: channels.max(1),
            enabled_target: false,
            enabled_mix: 0.0,
            x_target: 0.5,
            x_current: 0.5,
            y_target: 0.5,
            y_current: 0.5,
            band_tune_target: FORMANT_BAND_TUNE_DEFAULT,
            band_resonance_target: FORMANT_BAND_RESONANCE_DEFAULT,
            band_level_target: FORMANT_BAND_LEVEL_DEFAULT,
            band_frequency_scale_target: [1.0; FORMANT_BAND_COUNT],
            band_frequency_scale_current: [1.0; FORMANT_BAND_COUNT],
            band_q_scale_target: [1.0; FORMANT_BAND_COUNT],
            band_q_scale_current: [1.0; FORMANT_BAND_COUNT],
            band_gain_scale_target: [1.0; FORMANT_BAND_COUNT],
            band_gain_scale_current: [1.0; FORMANT_BAND_COUNT],
            sample_rate: 0.0,
            smoothing_seconds: 0.01,
            coefficient: 1.0,
            modulation: EffectModulationInputs::none(),
            states: Vec::new(),
        }
    }

    /// Set the parameter smoother's time constant in seconds.
    #[must_use]
    pub fn with_smoothing_seconds(mut self, seconds: f64) -> Self {
        self.smoothing_seconds = finite_or(seconds, 0.01).max(0.0);
        self
    }

    /// Add the enabled routed modulation inputs after the audio channels.
    #[must_use]
    pub fn with_modulation_inputs(mut self, modulation: EffectModulationInputs) -> Self {
        self.modulation = modulation;
        self
    }
}

impl Processor for Formant {
    fn input_channels(&self) -> usize {
        self.channels + self.modulation.count_for(EffectNode::Formant)
    }

    fn output_channels(&self) -> usize {
        self.channels
    }

    fn parameters(&self) -> &'static [ParameterDescriptor] {
        FORMANT_PARAMETERS
    }

    fn tail(&self) -> Tail {
        Tail::Unbounded
    }

    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        match parameter {
            FORMANT_ENABLED => Some(enabled_goal(self.enabled_target)),
            FORMANT_X => Some(self.x_target),
            FORMANT_Y => Some(self.y_target),
            _ => {
                for index in 0..FORMANT_BAND_COUNT {
                    if parameter == FORMANT_BAND_TUNE[index] {
                        return Some(self.band_tune_target[index]);
                    }
                    if parameter == FORMANT_BAND_RESONANCE[index] {
                        return Some(self.band_resonance_target[index]);
                    }
                    if parameter == FORMANT_BAND_LEVEL[index] {
                        return Some(self.band_level_target[index]);
                    }
                }
                None
            }
        }
    }

    fn prepare(&mut self, context: &PrepareContext) {
        self.sample_rate = if context.sample_rate.is_finite() && context.sample_rate > 0.0 {
            context.sample_rate
        } else {
            0.0
        };
        self.coefficient = smooth::coefficient(self.smoothing_seconds, self.sample_rate);
        self.enabled_mix = enabled_goal(self.enabled_target);
        self.x_current = self.x_target;
        self.y_current = self.y_target;
        self.band_frequency_scale_current = self.band_frequency_scale_target;
        self.band_q_scale_current = self.band_q_scale_target;
        self.band_gain_scale_current = self.band_gain_scale_target;
        self.states = vec![FormantChannel::new(); self.channels];
    }

    fn reset(&mut self) {
        for state in &mut self.states {
            state.clear();
        }
        self.enabled_mix = enabled_goal(self.enabled_target);
        self.x_current = self.x_target;
        self.y_current = self.y_target;
        self.band_frequency_scale_current = self.band_frequency_scale_target;
        self.band_q_scale_current = self.band_q_scale_target;
        self.band_gain_scale_current = self.band_gain_scale_target;
    }

    fn process(
        &mut self,
        _context: &ProcessContext,
        inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[Event],
    ) {
        let channels = self.channels.min(inputs.channels()).min(outputs.channels());
        let x_modulation = self
            .modulation
            .input_index_for(EffectNode::Formant, EffectModulationTarget::FormantX)
            .and_then(|index| inputs.channel(self.channels + index));
        let y_modulation = self
            .modulation
            .input_index_for(EffectNode::Formant, EffectModulationTarget::FormantY)
            .and_then(|index| inputs.channel(self.channels + index));
        let starting_enabled = self.enabled_target;
        let starting_enabled_mix = self.enabled_mix;
        let starting_x_target = self.x_target;
        let starting_x = self.x_current;
        let starting_y_target = self.y_target;
        let starting_y = self.y_current;
        let starting_tune_target = self.band_tune_target;
        let starting_resonance_target = self.band_resonance_target;
        let starting_level_target = self.band_level_target;
        let starting_frequency_scale_target = self.band_frequency_scale_target;
        let starting_frequency_scale = self.band_frequency_scale_current;
        let starting_q_scale_target = self.band_q_scale_target;
        let starting_q_scale = self.band_q_scale_current;
        let starting_gain_scale_target = self.band_gain_scale_target;
        let starting_gain_scale = self.band_gain_scale_current;
        for channel in 0..channels {
            let Some(output) = outputs.channel_mut(channel) else {
                continue;
            };
            let input = inputs.channel(channel);
            let Some(state) = self.states.get_mut(channel) else {
                continue;
            };
            let mut enabled = starting_enabled;
            let mut enabled_mix = starting_enabled_mix;
            let mut x_target = starting_x_target;
            let mut x = starting_x;
            let mut y_target = starting_y_target;
            let mut y = starting_y;
            let mut tune_target = starting_tune_target;
            let mut resonance_target = starting_resonance_target;
            let mut level_target = starting_level_target;
            let mut frequency_scale_target = starting_frequency_scale_target;
            let mut frequency_scale = starting_frequency_scale;
            let mut q_scale_target = starting_q_scale_target;
            let mut q_scale = starting_q_scale;
            let mut gain_scale_target = starting_gain_scale_target;
            let mut gain_scale = starting_gain_scale;
            let mut event_index = 0_usize;
            for (frame, slot) in output.iter_mut().enumerate() {
                while let Some(event) = events.get(event_index) {
                    if event.frame() as usize > frame {
                        break;
                    }
                    if let Event::Parameter { parameter, value, .. } = *event
                        && value.is_finite()
                    {
                        match parameter {
                            FORMANT_ENABLED => enabled = switch_value(value),
                            FORMANT_X => x_target = value.clamp(0.0, 1.0),
                            FORMANT_Y => y_target = value.clamp(0.0, 1.0),
                            _ => {
                                for index in 0..FORMANT_BAND_COUNT {
                                    if parameter == FORMANT_BAND_TUNE[index] {
                                        let semitones =
                                            value.clamp(FORMANT_BAND_TUNE_MIN, FORMANT_BAND_TUNE_MAX);
                                        tune_target[index] = semitones;
                                        frequency_scale_target[index] = 2.0_f64.powf(semitones / 12.0);
                                    } else if parameter == FORMANT_BAND_RESONANCE[index] {
                                        let percent = value
                                            .clamp(FORMANT_BAND_RESONANCE_MIN, FORMANT_BAND_RESONANCE_MAX);
                                        resonance_target[index] = percent;
                                        q_scale_target[index] = percent / 100.0;
                                    } else if parameter == FORMANT_BAND_LEVEL[index] {
                                        let decibels =
                                            value.clamp(FORMANT_BAND_LEVEL_MIN, FORMANT_BAND_LEVEL_MAX);
                                        level_target[index] = decibels;
                                        gain_scale_target[index] = 10.0_f64.powf(decibels / 20.0);
                                    }
                                }
                            }
                        }
                    }
                    event_index += 1;
                }
                enabled_mix += (enabled_goal(enabled) - enabled_mix) * self.coefficient;
                x += (x_target - x) * self.coefficient;
                y += (y_target - y) * self.coefficient;
                for index in 0..FORMANT_BAND_COUNT {
                    frequency_scale[index] +=
                        (frequency_scale_target[index] - frequency_scale[index]) * self.coefficient;
                    q_scale[index] += (q_scale_target[index] - q_scale[index]) * self.coefficient;
                    gain_scale[index] += (gain_scale_target[index] - gain_scale[index]) * self.coefficient;
                }
                let effective_x =
                    (x + modulation_sample(x_modulation, frame) * FORMANT_X_MODULATION).clamp(0.0, 1.0);
                let effective_y =
                    (y + modulation_sample(y_modulation, frame) * FORMANT_Y_MODULATION).clamp(0.0, 1.0);
                let vowel = formant_vowel(effective_x, effective_y);
                let dry = input.and_then(|source| source.get(frame)).copied().unwrap_or(0.0);
                let mut wet = 0.0;
                for (index, band) in state.bands.iter_mut().enumerate() {
                    let frequency = midi_to_hz(vowel.midi[index]) * frequency_scale[index];
                    let q = (vowel.q[index] * q_scale[index]).clamp(0.1, 64.0);
                    let gain = formant_magnitude(vowel.gain_db[index]) * gain_scale[index];
                    wet += band.bandpass(dry, frequency, q, self.sample_rate) * gain;
                }
                wet *= formant_magnitude(vowel.decibels);
                *slot = dry + (wet - dry) * enabled_mix;
            }
            self.enabled_target = enabled;
            self.enabled_mix = enabled_mix;
            self.x_target = x_target;
            self.x_current = x;
            self.y_target = y_target;
            self.y_current = y;
            self.band_tune_target = tune_target;
            self.band_resonance_target = resonance_target;
            self.band_level_target = level_target;
            self.band_frequency_scale_target = frequency_scale_target;
            self.band_frequency_scale_current = frequency_scale;
            self.band_q_scale_target = q_scale_target;
            self.band_q_scale_current = q_scale;
            self.band_gain_scale_target = gain_scale_target;
            self.band_gain_scale_current = gain_scale;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Stutter
// ---------------------------------------------------------------------------------------------

/// The stutter bypass switch.
pub const STUTTER_ENABLED: ParameterId = ParameterId::new(0);
/// The repeat rate in hertz.
pub const STUTTER_RATE: ParameterId = ParameterId::new(1);
/// How often a fresh slice is captured, in hertz.
pub const STUTTER_RESAMPLE_RATE: ParameterId = ParameterId::new(2);
/// The window-edge softness in percent.
pub const STUTTER_SOFTNESS: ParameterId = ParameterId::new(3);

const STUTTER_MIN_RESAMPLE_RATE: f64 = 0.25;

/// The parameters [`Stutter`] declares.
pub const STUTTER_PARAMETERS: &[ParameterDescriptor] = &[
    ParameterDescriptor {
        id: STUTTER_ENABLED,
        name: "Stutter",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Switch,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: SWITCH_CHOICES,
    },
    ParameterDescriptor {
        id: STUTTER_RATE,
        name: "Repeat rate",
        unit: "Hz",
        default: 8.0,
        min: 1.0,
        max: 32.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Logarithmic,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: STUTTER_RESAMPLE_RATE,
        name: "Resample",
        unit: "Hz",
        default: 1.0,
        min: STUTTER_MIN_RESAMPLE_RATE,
        max: 8.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Logarithmic,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: STUTTER_SOFTNESS,
        name: "Softness",
        unit: "%",
        default: 20.0,
        min: 0.0,
        max: 100.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
];

/// One channel's Helm stutter clock: position in the current slice, frames until the next
/// capture, and whether the current pass is still capturing or already looping.
#[derive(Debug, Clone, Copy, Default)]
struct StutterTiming {
    offset: f64,
    resample_countdown: f64,
    resampling: bool,
}

impl StutterTiming {
    /// Start a new capture: Helm's `startResampling`.
    fn start_resampling(&mut self, sample_period: f64) {
        self.resampling = true;
        self.resample_countdown = sample_period;
        self.offset = 0.0;
    }
}

/// The window amplitude Helm's `computeAmplitude` gives one position in the slice.
fn stutter_amplitude(edge_distance: f64, period: f64, softness: f64) -> f64 {
    if period <= 0.0 {
        return 1.0;
    }
    let progress = (edge_distance / period).clamp(0.0, 0.5);
    let phase = (std::f64::consts::PI - 2.0 * softness * progress).clamp(0.0, std::f64::consts::PI);
    0.5 * phase.cos() + 0.5
}

/// A beat-repeat stutter: a slice at the repeat rate is captured, then looped until the next
/// resample boundary, with optional window-edge softness.
///
/// The window and the capture/loop clock follow Helm's stutter: every sample is multiplied by
/// a cosine window whose edge width is the softness control, including the capture pass, and
/// the softness control is used in Helm's `PI * max(1, 1 / softness)` form.
#[derive(Debug)]
pub struct Stutter {
    channels: usize,
    enabled_target: bool,
    enabled_mix: f64,
    rate_target: f64,
    rate_current: f64,
    resample_target: f64,
    resample_current: f64,
    softness_target: f64,
    softness_current: f64,
    sample_rate: f64,
    smoothing_seconds: f64,
    coefficient: f64,
    modulation: EffectModulationInputs,
    buffers: Vec<Vec<f64>>,
    timings: Vec<StutterTiming>,
}

impl Stutter {
    /// The parameters this node declares.
    pub const PARAMETERS: &'static [ParameterDescriptor] = STUTTER_PARAMETERS;

    /// A bypassed stutter over `channels` channels (at least one).
    #[must_use]
    pub fn new(channels: usize) -> Self {
        Self {
            channels: channels.max(1),
            enabled_target: false,
            enabled_mix: 0.0,
            rate_target: 8.0,
            rate_current: 8.0,
            resample_target: 1.0,
            resample_current: 1.0,
            softness_target: 20.0,
            softness_current: 20.0,
            sample_rate: 0.0,
            smoothing_seconds: 0.01,
            coefficient: 1.0,
            modulation: EffectModulationInputs::none(),
            buffers: Vec::new(),
            timings: Vec::new(),
        }
    }

    /// Set the parameter smoother's time constant in seconds.
    #[must_use]
    pub fn with_smoothing_seconds(mut self, seconds: f64) -> Self {
        self.smoothing_seconds = finite_or(seconds, 0.01).max(0.0);
        self
    }

    /// Add the enabled routed modulation inputs after the audio channels.
    #[must_use]
    pub fn with_modulation_inputs(mut self, modulation: EffectModulationInputs) -> Self {
        self.modulation = modulation;
        self
    }

    fn buffer_frames(&self) -> usize {
        if self.sample_rate > 0.0 {
            ((self.sample_rate / STUTTER_MIN_RESAMPLE_RATE).ceil() as usize).saturating_add(2)
        } else {
            2
        }
    }
}

impl Processor for Stutter {
    fn input_channels(&self) -> usize {
        self.channels + self.modulation.count_for(EffectNode::Stutter)
    }

    fn output_channels(&self) -> usize {
        self.channels
    }

    fn parameters(&self) -> &'static [ParameterDescriptor] {
        STUTTER_PARAMETERS
    }

    fn tail(&self) -> Tail {
        if self.sample_rate > 0.0 {
            Tail::Frames((self.sample_rate / STUTTER_MIN_RESAMPLE_RATE).ceil() as u64)
        } else {
            Tail::Unbounded
        }
    }

    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        match parameter {
            STUTTER_ENABLED => Some(enabled_goal(self.enabled_target)),
            STUTTER_RATE => Some(self.rate_target),
            STUTTER_RESAMPLE_RATE => Some(self.resample_target),
            STUTTER_SOFTNESS => Some(self.softness_target),
            _ => None,
        }
    }

    fn prepare(&mut self, context: &PrepareContext) {
        self.sample_rate = if context.sample_rate.is_finite() && context.sample_rate > 0.0 {
            context.sample_rate
        } else {
            0.0
        };
        self.coefficient = smooth::coefficient(self.smoothing_seconds, self.sample_rate);
        self.enabled_mix = enabled_goal(self.enabled_target);
        self.rate_current = self.rate_target;
        self.resample_current = self.resample_target;
        self.softness_current = self.softness_target;
        self.buffers = vec![vec![0.0; self.buffer_frames()]; self.channels];
        self.timings = vec![StutterTiming::default(); self.channels];
    }

    fn reset(&mut self) {
        for buffer in &mut self.buffers {
            buffer.fill(0.0);
        }
        for timing in &mut self.timings {
            *timing = StutterTiming::default();
        }
        self.enabled_mix = enabled_goal(self.enabled_target);
        self.rate_current = self.rate_target;
        self.resample_current = self.resample_target;
        self.softness_current = self.softness_target;
    }

    fn process(
        &mut self,
        _context: &ProcessContext,
        inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[Event],
    ) {
        let channels = self.channels.min(inputs.channels()).min(outputs.channels());
        let rate_modulation = self
            .modulation
            .input_index_for(EffectNode::Stutter, EffectModulationTarget::StutterRate)
            .and_then(|index| inputs.channel(self.channels + index));
        let resample_modulation = self
            .modulation
            .input_index_for(EffectNode::Stutter, EffectModulationTarget::StutterResampleRate)
            .and_then(|index| inputs.channel(self.channels + index));
        let softness_modulation = self
            .modulation
            .input_index_for(EffectNode::Stutter, EffectModulationTarget::StutterSoftness)
            .and_then(|index| inputs.channel(self.channels + index));
        let starting_enabled = self.enabled_target;
        let starting_enabled_mix = self.enabled_mix;
        let starting_rate_target = self.rate_target;
        let starting_rate = self.rate_current;
        let starting_resample_target = self.resample_target;
        let starting_resample = self.resample_current;
        let starting_softness_target = self.softness_target;
        let starting_softness = self.softness_current;
        for channel in 0..channels {
            let Some(output) = outputs.channel_mut(channel) else {
                continue;
            };
            let Some(buffer) = self.buffers.get_mut(channel) else {
                continue;
            };
            let Some(timing) = self.timings.get_mut(channel) else {
                continue;
            };
            let input = inputs.channel(channel);
            let mut enabled = starting_enabled;
            let mut enabled_mix = starting_enabled_mix;
            let mut rate_target = starting_rate_target;
            let mut rate = starting_rate;
            let mut resample_target = starting_resample_target;
            let mut resample = starting_resample;
            let mut softness_target = starting_softness_target;
            let mut softness = starting_softness;
            let mut timing = *timing;
            let mut event_index = 0_usize;
            for (frame, slot) in output.iter_mut().enumerate() {
                while let Some(event) = events.get(event_index) {
                    if event.frame() as usize > frame {
                        break;
                    }
                    if let Event::Parameter { parameter, value, .. } = *event
                        && value.is_finite()
                    {
                        match parameter {
                            STUTTER_ENABLED => enabled = switch_value(value),
                            STUTTER_RATE => rate_target = value.clamp(1.0, 32.0),
                            STUTTER_RESAMPLE_RATE => {
                                resample_target = value.clamp(STUTTER_MIN_RESAMPLE_RATE, 8.0);
                            }
                            STUTTER_SOFTNESS => softness_target = value.clamp(0.0, 100.0),
                            _ => {}
                        }
                    }
                    event_index += 1;
                }
                enabled_mix += (enabled_goal(enabled) - enabled_mix) * self.coefficient;
                rate += (rate_target - rate) * self.coefficient;
                resample += (resample_target - resample) * self.coefficient;
                softness += (softness_target - softness) * self.coefficient;
                let effective_rate = (rate
                    + modulation_sample(rate_modulation, frame) * STUTTER_RATE_MODULATION_HZ)
                    .clamp(1.0, 32.0);
                let effective_resample = (resample
                    + modulation_sample(resample_modulation, frame) * STUTTER_RESAMPLE_MODULATION_HZ)
                    .clamp(STUTTER_MIN_RESAMPLE_RATE, 8.0);
                let effective_softness = (softness
                    + modulation_sample(softness_modulation, frame) * STUTTER_SOFTNESS_MODULATION_PERCENT)
                    .clamp(0.0, 100.0);
                let dry = input.and_then(|source| source.get(frame)).copied().unwrap_or(0.0);
                let stuttered = if enabled && self.sample_rate > 0.0 && buffer.len() > 4 {
                    let sample_period =
                        (self.sample_rate / effective_resample.max(STUTTER_MIN_RESAMPLE_RATE)).max(1.0);
                    let repeat_period = (self.sample_rate / effective_rate.max(1.0)).max(1.0);
                    let period = repeat_period.min(sample_period).min(buffer.len() as f64).max(1.0);
                    if timing.resample_countdown <= 0.0 {
                        timing.start_resampling(sample_period);
                    }
                    // Helm's window: distance from the nearest period/resample edge, fed
                    // through `computeAmplitude` with `PI * max(1, 1 / softness)`.
                    let read_softness = (effective_softness / 100.0).max(0.000_01);
                    let end_softness = PI * (1.0 / read_softness).max(1.0);
                    let edge = timing
                        .offset
                        .min(period - timing.offset)
                        .min(timing.resample_countdown)
                        .max(0.0);
                    let amplitude = stutter_amplitude(edge, period, end_softness);
                    let index = timing.offset.floor() as usize;
                    let value = if timing.resampling {
                        if let Some(slot) = buffer.get_mut(index) {
                            *slot = dry;
                        }
                        dry * amplitude
                    } else {
                        buffer.get(index).copied().unwrap_or(0.0) * amplitude
                    };
                    timing.offset += 1.0;
                    if timing.offset >= period {
                        timing.resampling = false;
                        timing.offset = 0.0;
                    }
                    timing.resample_countdown -= 1.0;
                    value
                } else {
                    timing = StutterTiming::default();
                    dry
                };
                let value = if enabled { stuttered } else { dry };
                *slot = dry + (value - dry) * enabled_mix;
            }
            self.enabled_target = enabled;
            self.enabled_mix = enabled_mix;
            self.rate_target = rate_target;
            self.rate_current = rate;
            self.resample_target = resample_target;
            self.resample_current = resample;
            self.softness_target = softness_target;
            self.softness_current = softness;
            if let Some(step) = self.timings.get_mut(channel) {
                *step = timing;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::NodeId;
    use crate::osc::{FEEDBACK, FEEDBACK_TRANSPOSE, FEEDBACK_TUNE, OscStack};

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
