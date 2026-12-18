//! The reverb effect: its parameter descriptors, the eight damped comb/all-pass channels and
//! the stereo processor that exposes the feedback, damping and wet/dry controls.

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::parameter::{ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale};
use crate::processor::{PrepareContext, ProcessContext, Processor, Tail};
use crate::smooth;

use super::{
    EffectModulationInputs, EffectModulationTarget, EffectNode, SWITCH_CHOICES, enabled_goal, finite_or,
    modulation_sample, switch_value,
};

/// The reverb damping modulation range.
pub const REVERB_DAMPING_MODULATION: f64 = 1.0;
/// The reverb feedback modulation range.
pub const REVERB_FEEDBACK_MODULATION: f64 = 0.19;
/// The reverb mix modulation range.
pub const REVERB_MIX_MODULATION: f64 = 1.0;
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
