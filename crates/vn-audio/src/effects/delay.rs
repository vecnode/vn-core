//! The delay effect: its parameter descriptors, the bounded stereo delay line and the
//! smoothing that keeps time, feedback and mix changes from clicking.

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::parameter::{ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale};
use crate::processor::{PrepareContext, ProcessContext, Processor, Tail};
use crate::smooth;

use super::{
    EffectModulationInputs, EffectModulationTarget, EffectNode, SWITCH_CHOICES, enabled_goal, finite_or,
    modulation_sample, switch_value,
};

/// The delay time modulation input's full-scale range, in milliseconds.
pub const DELAY_TIME_MODULATION_MS: f64 = 2_000.0;
/// The delay feedback modulation input's full-scale range, in percentage points.
pub const DELAY_FEEDBACK_MODULATION_PERCENT: f64 = 95.0;
/// The delay mix modulation range.
pub const DELAY_MIX_MODULATION: f64 = 1.0;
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
