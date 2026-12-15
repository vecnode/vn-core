//! A DC blocker with a switchable, click-free bypass.

use std::f64::consts::TAU;

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::parameter::{
    ParameterChoice, ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale,
};
use crate::processor::{PrepareContext, ProcessContext, Processor};
use crate::smooth;

/// The DC blocker's enabled switch. `0` bypasses it and `1` engages it.
pub const ENABLED: ParameterId = ParameterId::new(0);

const ENABLED_CHOICES: &[ParameterChoice] = &[
    ParameterChoice {
        value: 0.0,
        label: "Desligado",
    },
    ParameterChoice {
        value: 1.0,
        label: "Ligado",
    },
];

/// The parameters this node declares.
pub const PARAMETERS: &[ParameterDescriptor] = &[ParameterDescriptor {
    id: ENABLED,
    name: "Bloqueador DC",
    unit: "",
    default: 1.0,
    min: 0.0,
    max: 1.0,
    kind: ParameterKind::Switch,
    scale: ParameterScale::Linear,
    precision: 0,
    format: ParameterFormat::Plain,
    choices: ENABLED_CHOICES,
}];

/// A one-pole DC blocker with a smoothed bypass.
///
/// The high-pass pole is fixed at 10 Hz, which removes an offset without audibly thinning the
/// low end at an audio rate. The filter keeps running while bypassed, and the bypass is a
/// short one-pole crossfade rather than a hard cut, so toggling it does not click.
#[derive(Debug)]
pub struct DcBlocker {
    channels: usize,
    enabled_target: bool,
    mix_target: f64,
    mix_current: f64,
    smoothing_seconds: f64,
    coefficient: f64,
    pole: f64,
    previous_input: Vec<f64>,
    previous_output: Vec<f64>,
}

impl DcBlocker {
    /// The parameters this node declares.
    pub const PARAMETERS: &'static [ParameterDescriptor] = PARAMETERS;

    /// A blocker over `channels` channels (at least one), engaged initially.
    #[must_use]
    pub fn new(channels: usize) -> Self {
        let channels = channels.max(1);
        Self {
            channels,
            enabled_target: true,
            mix_target: 1.0,
            mix_current: 1.0,
            smoothing_seconds: 0.005,
            coefficient: 1.0,
            pole: 0.995,
            previous_input: vec![0.0; channels],
            previous_output: vec![0.0; channels],
        }
    }

    /// Set the bypass crossfade's time constant in seconds. Zero makes a change immediate.
    #[must_use]
    pub fn with_smoothing_seconds(mut self, seconds: f64) -> Self {
        self.smoothing_seconds = seconds.max(0.0);
        self
    }

    /// Whether the next event should leave the blocker engaged.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.enabled_target
    }
}

impl Processor for DcBlocker {
    fn input_channels(&self) -> usize {
        self.channels
    }

    fn output_channels(&self) -> usize {
        self.channels
    }

    fn parameters(&self) -> &'static [ParameterDescriptor] {
        PARAMETERS
    }

    fn tail(&self) -> crate::processor::Tail {
        crate::processor::Tail::Unbounded
    }

    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        (parameter == ENABLED).then_some(if self.enabled_target { 1.0 } else { 0.0 })
    }

    fn prepare(&mut self, context: &PrepareContext) {
        self.coefficient = smooth::coefficient(self.smoothing_seconds, context.sample_rate);
        self.pole = if context.sample_rate.is_finite() && context.sample_rate > 0.0 {
            (1.0 - TAU * 10.0 / context.sample_rate).clamp(0.0, 0.999_999)
        } else {
            0.995
        };
        self.previous_input.resize(self.channels, 0.0);
        self.previous_input.fill(0.0);
        self.previous_output.resize(self.channels, 0.0);
        self.previous_output.fill(0.0);
        self.mix_current = if self.enabled_target { 1.0 } else { 0.0 };
        self.mix_target = self.mix_current;
    }

    fn reset(&mut self) {
        self.previous_input.fill(0.0);
        self.previous_output.fill(0.0);
        self.mix_current = if self.enabled_target { 1.0 } else { 0.0 };
        self.mix_target = self.mix_current;
    }

    fn process(
        &mut self,
        _context: &ProcessContext,
        inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[Event],
    ) {
        let channels = self.channels.min(outputs.channels());
        let starting_mix = self.mix_current;
        let starting_target = self.mix_target;
        let starting_enabled = self.enabled_target;
        for channel in 0..channels {
            let Some(output) = outputs.channel_mut(channel) else {
                continue;
            };
            let input = inputs.channel(channel);
            let mut previous_input = self.previous_input.get(channel).copied().unwrap_or(0.0);
            let mut previous_output = self.previous_output.get(channel).copied().unwrap_or(0.0);
            let mut mix_current = starting_mix;
            let mut mix_target = starting_target;
            let mut enabled = starting_enabled;
            let mut event_index = 0_usize;
            for (frame, slot) in output.iter_mut().enumerate() {
                while let Some(event) = events.get(event_index) {
                    if event.frame() as usize > frame {
                        break;
                    }
                    match *event {
                        Event::Parameter { parameter, value, .. } => {
                            if parameter == ENABLED && value.is_finite() {
                                enabled = value >= 0.5;
                                mix_target = if enabled { 1.0 } else { 0.0 };
                                if self.coefficient >= 1.0 {
                                    mix_current = mix_target;
                                }
                            }
                        }
                    }
                    event_index += 1;
                }
                let sample = input
                    .and_then(|channel| channel.get(frame).copied())
                    .unwrap_or(0.0);
                let filtered = sample - previous_input + self.pole * previous_output;
                previous_input = sample;
                previous_output = filtered;
                mix_current += (mix_target - mix_current) * self.coefficient;
                *slot = sample + (filtered - sample) * mix_current;
            }
            if let Some(state) = self.previous_input.get_mut(channel) {
                *state = previous_input;
            }
            if let Some(state) = self.previous_output.get_mut(channel) {
                *state = previous_output;
            }
            self.mix_current = mix_current;
            self.mix_target = mix_target;
            self.enabled_target = enabled;
        }
    }
}
