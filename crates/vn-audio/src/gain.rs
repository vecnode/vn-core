//! Gain with a sample-rate-independent, one-pole level smoother.

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::parameter::{ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale};
use crate::processor::{PrepareContext, ProcessContext, Processor};
use crate::voice::VoiceActivity;

/// The gain parameter: a linear amplitude, where `1.0` is unity.
pub const GAIN: ParameterId = ParameterId::new(0);

/// The widest linear gain the node accepts, about +24 dB. The editor range is narrower.
const MAX_GAIN: f64 = 16.0;
/// The gain modulation input's range, in octaves around the base gain.
pub const GAIN_MODULATION_OCTAVES: f64 = 2.0;

/// The parameters this node declares.
pub const PARAMETERS: &[ParameterDescriptor] = &[ParameterDescriptor {
    id: GAIN,
    name: "Gain",
    unit: "",
    default: 1.0,
    min: 0.0,
    max: 2.0,
    kind: ParameterKind::Number,
    scale: ParameterScale::Linear,
    precision: 2,
    format: ParameterFormat::Plain,
    choices: &[],
}];

/// A linear gain stage.
///
/// The level moves toward a new target with a one-pole smoother so that a changed knob does
/// not click. The default time constant is 10 ms; [`Self::with_smoothing_seconds`] changes it
/// and `0.0` makes a change immediate. A parameter event is applied at its frame offset, and
/// every channel shares the same target while keeping its own smoother state.
#[derive(Debug)]
pub struct Gain {
    channels: usize,
    gain_modulation: bool,
    linear_modulation: bool,
    smoothing_seconds: f64,
    coefficient: f64,
    current: Vec<f64>,
    target: f64,
    activity: Option<VoiceActivity>,
}

impl Gain {
    /// The parameters this node declares.
    pub const PARAMETERS: &'static [ParameterDescriptor] = PARAMETERS;

    /// A gain over `channels` channels (at least one) starting at `gain`.
    ///
    /// A non-finite starting value becomes silence instead of poisoning the mixer. A finite
    /// value is clamped to the safety range `0.0..=16.0` (about +24 dB); the declared editor
    /// range is narrower, so a finite out-of-range automation value still reaches the node but
    /// cannot produce infinity.
    #[must_use]
    pub fn new(channels: usize, gain: f64) -> Self {
        let target = if gain.is_finite() {
            gain.clamp(0.0, MAX_GAIN)
        } else {
            0.0
        };
        let channels = channels.max(1);
        Self {
            channels,
            gain_modulation: false,
            linear_modulation: false,
            smoothing_seconds: 0.010,
            coefficient: 1.0,
            current: Vec::new(),
            target,
            activity: None,
        }
    }

    /// Follow the built-in voice chain's activity and write silence while it is idle.
    ///
    /// The gain keeps its target and smoothing state so a knob change made before the next
    /// note is still there when the voice wakes.
    pub(crate) fn with_activity(mut self, activity: VoiceActivity) -> Self {
        self.activity = Some(activity);
        self
    }

    /// Set the smoother's time constant in seconds. Zero disables smoothing.
    #[must_use]
    pub fn with_smoothing_seconds(mut self, seconds: f64) -> Self {
        self.smoothing_seconds = seconds.max(0.0);
        self
    }

    /// Add an audio-rate amplitude modulation input after the audio channels.
    ///
    /// The modulation channel is normalised to `-1..=1` and multiplies the base gain by
    /// `2^(modulation * GAIN_MODULATION_OCTAVES)`. The base gain still comes from the
    /// [`GAIN`] parameter or event.
    #[must_use]
    pub fn with_gain_modulation(mut self) -> Self {
        self.gain_modulation = true;
        self
    }

    /// Use a linear modulation law instead of the default octave law.
    ///
    /// The modulation channel is clamped to `0..=1` and multiplies the base gain directly; this
    /// is the law a velocity-to-amplitude row wants. The default law remains
    /// `2^(modulation * GAIN_MODULATION_OCTAVES)`, which is bipolar and musical for tremolo.
    #[must_use]
    pub fn with_linear_modulation(mut self) -> Self {
        self.linear_modulation = true;
        self
    }
}

impl Processor for Gain {
    fn input_channels(&self) -> usize {
        self.channels + usize::from(self.gain_modulation)
    }

    fn output_channels(&self) -> usize {
        self.channels
    }

    fn parameters(&self) -> &'static [ParameterDescriptor] {
        PARAMETERS
    }

    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        (parameter == GAIN).then_some(self.target)
    }

    fn prepare(&mut self, context: &PrepareContext) {
        self.coefficient = if self.smoothing_seconds <= 0.0 {
            1.0
        } else {
            1.0 - (-1.0 / (self.smoothing_seconds * context.sample_rate)).exp()
        };
        self.current.resize(self.channels, 0.0);
        self.current.fill(self.target);
    }

    fn reset(&mut self) {
        self.current.fill(self.target);
    }

    fn process(
        &mut self,
        _context: &ProcessContext,
        inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[Event],
    ) {
        let channels = self.channels.min(inputs.channels()).min(outputs.channels());
        if let Some(activity) = &self.activity
            && !activity.is_active()
        {
            for event in events {
                let Event::Parameter { parameter, value, .. } = *event;
                if parameter == GAIN && value.is_finite() {
                    self.target = value.clamp(0.0, MAX_GAIN);
                }
            }
            self.current.fill(self.target);
            for channel in 0..channels {
                if let Some(output) = outputs.channel_mut(channel) {
                    output.fill(0.0);
                }
            }
            return;
        }
        let modulation = if self.gain_modulation {
            inputs.channel(self.channels)
        } else {
            None
        };
        for channel in 0..channels {
            let Some(input) = inputs.channel(channel) else {
                continue;
            };
            let Some(output) = outputs.channel_mut(channel) else {
                continue;
            };
            let Some(current) = self.current.get_mut(channel) else {
                continue;
            };

            let mut state = *current;
            let mut target = self.target;
            let mut event_index = 0_usize;
            for (frame, slot) in output.iter_mut().enumerate() {
                while let Some(event) = events.get(event_index) {
                    if event.frame() as usize > frame {
                        break;
                    }
                    match *event {
                        Event::Parameter { parameter, value, .. } => {
                            if parameter == GAIN && value.is_finite() {
                                target = value.clamp(0.0, MAX_GAIN);
                                if self.coefficient >= 1.0 {
                                    state = target;
                                }
                            }
                        }
                    }
                    event_index += 1;
                }
                let modulation = modulation
                    .and_then(|channel| channel.get(frame).copied())
                    .filter(|value| value.is_finite())
                    .unwrap_or(0.0)
                    .clamp(-1.0, 1.0);
                let gain = if self.linear_modulation {
                    state * modulation.clamp(0.0, 1.0)
                } else {
                    state * 2.0_f64.powf(modulation * GAIN_MODULATION_OCTAVES)
                }
                .clamp(0.0, MAX_GAIN);
                *slot = input.get(frame).copied().unwrap_or(0.0) * gain;
                state += (target - state) * self.coefficient;
            }
            *current = state;
            self.target = target;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> ProcessContext {
        ProcessContext {
            sample_rate: 48_000.0,
            frame: 0,
            block_frames: 8,
        }
    }

    #[test]
    fn an_event_changes_the_gain_at_its_frame() {
        let mut gain = Gain::new(1, 0.25).with_smoothing_seconds(0.0);
        gain.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block_frames: 8,
        });
        let input = [1.0; 8];
        let mut output = [0.0; 8];
        let event = Event::parameter(crate::NodeId::new(0), GAIN, 2, 0.5);
        gain.process(
            &context(),
            InputBlock::new(&input, 1, 8, 8),
            OutputBlock::new(&mut output, 1, 8, 8),
            &[event],
        );
        assert_eq!(output[0], 0.25);
        assert_eq!(output[1], 0.25);
        assert_eq!(output[2], 0.5);
        assert_eq!(output[3], 0.5);
    }

    #[test]
    fn a_non_finite_or_unknown_event_cannot_poison_the_level() {
        let mut gain = Gain::new(1, 0.5).with_smoothing_seconds(0.0);
        gain.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block_frames: 4,
        });
        let input = [1.0; 4];
        let mut output = [0.0; 4];
        let node = crate::NodeId::new(0);
        let events = [
            Event::parameter(node, GAIN, 0, f64::NAN),
            Event::parameter(node, ParameterId::new(9), 1, 2.0),
        ];
        gain.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: 4,
            },
            InputBlock::new(&input, 1, 4, 4),
            OutputBlock::new(&mut output, 1, 4, 4),
            &events,
        );
        assert!(output.iter().all(|sample| *sample == 0.5));
    }

    #[test]
    fn linear_modulation_scales_the_base_gain_directly() {
        let mut gain = Gain::new(1, 1.0)
            .with_smoothing_seconds(0.0)
            .with_gain_modulation()
            .with_linear_modulation();
        gain.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block_frames: 4,
        });
        let input = [1.0, 1.0, 1.0, 1.0, 0.5, 0.5, 0.5, 0.5];
        let mut output = [0.0; 4];
        let event = Event::parameter(crate::NodeId::new(0), GAIN, 2, 0.5);
        gain.process(
            &context(),
            InputBlock::new(&input, 2, 4, 4),
            OutputBlock::new(&mut output, 1, 4, 4),
            &[event],
        );
        assert_eq!(output, [0.5, 0.5, 0.25, 0.25]);
    }

    #[test]
    fn a_finite_out_of_range_event_is_clamped_to_the_safety_range() {
        let mut gain = Gain::new(1, 0.5).with_smoothing_seconds(0.0);
        gain.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block_frames: 4,
        });
        let input = [1.0; 4];
        let mut output = [0.0; 4];
        let event = Event::parameter(crate::NodeId::new(0), GAIN, 1, 99.0);
        gain.process(
            &context(),
            InputBlock::new(&input, 1, 4, 4),
            OutputBlock::new(&mut output, 1, 4, 4),
            &[event],
        );
        assert_eq!(output[0], 0.5);
        assert!(output[1..].iter().all(|sample| *sample == MAX_GAIN));
        assert_eq!(gain.parameter_value(GAIN), Some(MAX_GAIN));
    }

    #[test]
    fn every_channel_receives_the_same_gain_change() {
        let mut gain = Gain::new(2, 1.0).with_smoothing_seconds(0.0);
        gain.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block_frames: 4,
        });
        let event = Event::parameter(crate::NodeId::new(0), GAIN, 1, 0.25);
        let mut flat = [0.0; 8];
        gain.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: 4,
            },
            InputBlock::new(&[1.0, 1.0, 1.0, 1.0, 2.0, 2.0, 2.0, 2.0], 2, 4, 4),
            OutputBlock::new(&mut flat, 2, 4, 4),
            &[event],
        );
        assert_eq!(&flat[0..4], &[1.0, 0.25, 0.25, 0.25]);
        assert_eq!(&flat[4..8], &[2.0, 0.5, 0.5, 0.5]);
    }
}
