//! The stutter effect: its parameter descriptors, the capture/loop timings and the stereo
//! processor that repeats a captured slice with a cosine edge.

use std::f64::consts::PI;

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::parameter::{ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale};
use crate::processor::{PrepareContext, ProcessContext, Processor, Tail};
use crate::smooth;

use super::{
    EffectModulationInputs, EffectModulationTarget, EffectNode, SWITCH_CHOICES, enabled_goal, finite_or,
    modulation_sample, switch_value,
};

/// The stutter rate modulation input's full-scale range, in hertz.
pub const STUTTER_RATE_MODULATION_HZ: f64 = 31.0;
/// The stutter resample-rate modulation input's full-scale range, in hertz.
pub const STUTTER_RESAMPLE_MODULATION_HZ: f64 = 7.75;
/// The stutter softness modulation input's full-scale range, in percentage points.
pub const STUTTER_SOFTNESS_MODULATION_PERCENT: f64 = 100.0;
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
