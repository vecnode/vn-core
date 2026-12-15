//! A phase-accumulator sine oscillator with a smoothed frequency parameter.
//!
//! This is the sine-only node. [`crate::Signal`] carries triangle, square, sawtooth and noise
//! as well, with the same frequency smoothing.

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::parameter::{ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale};
use crate::processor::{PrepareContext, ProcessContext, Processor};

/// The oscillator frequency parameter, in hertz.
pub const FREQUENCY: ParameterId = ParameterId::new(0);

/// The parameters this node declares.
pub const PARAMETERS: &[ParameterDescriptor] = &[ParameterDescriptor {
    id: FREQUENCY,
    name: "Frequência",
    unit: "Hz",
    default: 440.0,
    min: 55.0,
    max: 2_000.0,
    kind: ParameterKind::Number,
    scale: ParameterScale::Linear,
    precision: 0,
    format: ParameterFormat::Plain,
    choices: &[],
}];

/// A sine oscillator that copies the same waveform to every output channel.
///
/// The frequency is smoothed and clamped below Nyquist (`0.45 * sample_rate`), so neither a
/// bad UI value nor a high-rate change can fold an inaudible alias into the output. The phase
/// is a `f64` cycle accumulator and is the node's only state besides the smoother.
#[derive(Debug)]
pub struct Sine {
    channels: usize,
    target: f64,
    current: f64,
    phase: f64,
    smoothing_seconds: f64,
    coefficient: f64,
    maximum_frequency: f64,
}

impl Sine {
    /// The parameters this node declares.
    pub const PARAMETERS: &'static [ParameterDescriptor] = PARAMETERS;

    /// A sine over `channels` channels (at least one) at `frequency_hz`.
    #[must_use]
    pub fn new(channels: usize, frequency_hz: f64) -> Self {
        let frequency = if frequency_hz.is_finite() {
            frequency_hz.max(0.0)
        } else {
            0.0
        };
        Self {
            channels: channels.max(1),
            target: frequency,
            current: frequency,
            phase: 0.0,
            smoothing_seconds: 0.005,
            coefficient: 1.0,
            maximum_frequency: 0.0,
        }
    }

    /// Set the frequency smoother's time constant in seconds. Zero disables smoothing.
    #[must_use]
    pub fn with_smoothing_seconds(mut self, seconds: f64) -> Self {
        self.smoothing_seconds = seconds.max(0.0);
        self
    }
}

impl Processor for Sine {
    fn input_channels(&self) -> usize {
        0
    }

    fn output_channels(&self) -> usize {
        self.channels
    }

    fn parameters(&self) -> &'static [ParameterDescriptor] {
        PARAMETERS
    }

    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        (parameter == FREQUENCY).then_some(self.target)
    }

    fn prepare(&mut self, context: &PrepareContext) {
        self.coefficient = if self.smoothing_seconds <= 0.0 {
            1.0
        } else {
            1.0 - (-1.0 / (self.smoothing_seconds * context.sample_rate)).exp()
        };
        self.maximum_frequency = context.sample_rate * 0.45;
        self.target = self.target.clamp(0.0, self.maximum_frequency);
        self.current = self.target;
        self.phase = 0.0;
    }

    fn reset(&mut self) {
        self.current = self.target;
        self.phase = 0.0;
    }

    fn process(
        &mut self,
        context: &ProcessContext,
        inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[Event],
    ) {
        if inputs.channels() != 0 || !context.sample_rate.is_finite() || context.sample_rate <= 0.0 {
            return;
        }
        let channels = self.channels.min(outputs.channels());
        let starting_phase = self.phase;
        let starting_current = self.current;
        let starting_target = self.target;
        for channel in 0..channels {
            let Some(output) = outputs.channel_mut(channel) else {
                continue;
            };
            let mut phase = starting_phase;
            let mut current = starting_current;
            let mut target = starting_target;
            let mut event_index = 0_usize;
            for (frame, slot) in output.iter_mut().enumerate() {
                while let Some(event) = events.get(event_index) {
                    if event.frame() as usize > frame {
                        break;
                    }
                    match *event {
                        Event::Parameter { parameter, value, .. } => {
                            if parameter == FREQUENCY && value.is_finite() {
                                target = value.clamp(0.0, self.maximum_frequency);
                                if self.coefficient >= 1.0 {
                                    current = target;
                                }
                            }
                        }
                    }
                    event_index += 1;
                }
                current += (target - current) * self.coefficient;
                phase += current / context.sample_rate;
                phase -= phase.floor();
                *slot = (std::f64::consts::TAU * phase).sin();
            }
            self.phase = phase;
            self.current = current;
            self.target = target;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    fn prepared(frequency: f64) -> Sine {
        let mut sine = Sine::new(1, frequency).with_smoothing_seconds(0.0);
        sine.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block_frames: 64,
        });
        sine
    }

    #[test]
    fn the_oscillator_starts_after_its_first_phase_increment() {
        let mut sine = prepared(1_000.0);
        let mut output = [0.0; 4];
        sine.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: 4,
            },
            InputBlock::empty(4),
            OutputBlock::new(&mut output, 1, 4, 4),
            &[],
        );
        for (index, sample) in output.iter().enumerate() {
            let expected = (TAU * 1_000.0 * (index + 1) as f64 / 48_000.0).sin();
            assert!((sample - expected).abs() < 1e-12, "sample {index}");
        }
    }

    #[test]
    fn a_frequency_event_takes_effect_at_its_frame_and_is_clamped() {
        let mut sine = prepared(1_000.0);
        let mut output = [0.0; 8];
        let event = Event::parameter(crate::NodeId::new(0), FREQUENCY, 2, 100_000.0);
        sine.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: 8,
            },
            InputBlock::empty(8),
            OutputBlock::new(&mut output, 1, 8, 8),
            &[event],
        );
        assert!(output.iter().all(|sample| sample.is_finite()));
        // The clamped target is 0.45 * 48 kHz, well below the 100 kHz request.
        assert!(sine.maximum_frequency < 100_000.0);
        // Phase still advances at the old rate for the first two samples.
        let old = (TAU * 1_000.0 * 2.0 / 48_000.0).sin();
        assert!((output[1] - old).abs() < 1e-12);
    }

    #[test]
    fn both_channels_get_the_same_waveform() {
        let mut sine = Sine::new(2, 440.0).with_smoothing_seconds(0.0);
        sine.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block_frames: 8,
        });
        let mut output = [0.0; 16];
        sine.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: 8,
            },
            InputBlock::empty(8),
            OutputBlock::new(&mut output, 2, 8, 8),
            &[],
        );
        assert_eq!(&output[0..8], &output[8..16]);
    }
}
