//! The distortion effect: its parameter descriptors, its four waveshaping shapes and the
//! stereo processor that applies the smoothed bypass, drive and mix.

use std::f64::consts::TAU;

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::parameter::{
    ParameterChoice, ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale,
};
use crate::processor::{PrepareContext, ProcessContext, Processor};
use crate::smooth;

use super::{
    EffectModulationInputs, EffectModulationTarget, EffectNode, SWITCH_CHOICES, enabled_goal, finite_or,
    modulation_sample, switch_value,
};

/// The distortion drive modulation input's full-scale range, in decibels.
pub const DISTORTION_DRIVE_MODULATION_DB: f64 = 30.0;
/// The distortion mix modulation range.
pub const DISTORTION_MIX_MODULATION: f64 = 1.0;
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
