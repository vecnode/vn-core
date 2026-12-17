//! A stereo mixer that sums any number of stereo channels and applies a master gain.

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::parameter::{ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale};
use crate::processor::{PrepareContext, ProcessContext, Processor};
use crate::smooth;

/// The mixer's master gain parameter, in decibels.
pub const MASTER_GAIN_DB: ParameterId = ParameterId::new(0);
/// The master-gain modulation input's full-scale range, in decibels.
pub const MASTER_GAIN_MODULATION_DB: f64 = 24.0;

/// The parameters this node declares.
pub const PARAMETERS: &[ParameterDescriptor] = &[ParameterDescriptor {
    id: MASTER_GAIN_DB,
    name: "Gain",
    unit: "dB",
    default: -6.0,
    min: -60.0,
    max: 6.0,
    kind: ParameterKind::Number,
    scale: ParameterScale::Linear,
    precision: 1,
    format: ParameterFormat::Plain,
    choices: &[],
}];

/// A sum of stereo channels followed by one smoothed master gain.
///
/// Inputs are consumed in pairs: port `2n` is the left side of channel `n` and port `2n + 1`
/// its right side. Each input is added without normalisation, so two correlated channels sum
/// at +6 dB; the master gain is the place to recover headroom. The master gain is smoothed
/// like [`crate::ChannelStrip`]'s gain.
#[derive(Debug)]
pub struct Mixer {
    stereo_inputs: usize,
    target_gain_db: f64,
    target_gain: f64,
    current_gain: f64,
    smoothing_seconds: f64,
    coefficient: f64,
    gain_modulation: bool,
}

impl Mixer {
    /// The parameters this node declares.
    pub const PARAMETERS: &'static [ParameterDescriptor] = PARAMETERS;

    /// A mixer with `stereo_inputs` stereo channels (at least one) at `master_gain_db` dB.
    #[must_use]
    pub fn new(stereo_inputs: usize, master_gain_db: f64) -> Self {
        let master_gain_db = if master_gain_db.is_finite() {
            master_gain_db.clamp(-120.0, 24.0)
        } else {
            -6.0
        };
        let target_gain = smooth::decibels_to_linear(master_gain_db);
        Self {
            stereo_inputs: stereo_inputs.max(1),
            target_gain_db: master_gain_db,
            target_gain,
            current_gain: target_gain,
            smoothing_seconds: 0.010,
            coefficient: 1.0,
            gain_modulation: false,
        }
    }

    /// Add an audio-rate gain modulation input after the stereo channels.
    ///
    /// The input is normalised to `-1..=1`; its full-scale range is
    /// [`MASTER_GAIN_MODULATION_DB`] decibels. The smoothed base gain remains the declared
    /// `MASTER_GAIN_DB` control.
    #[must_use]
    pub fn with_gain_modulation(mut self) -> Self {
        self.gain_modulation = true;
        self
    }

    /// Set the master-gain smoother's time constant in seconds. Zero makes a change immediate.
    #[must_use]
    pub fn with_smoothing_seconds(mut self, seconds: f64) -> Self {
        self.smoothing_seconds = seconds.max(0.0);
        self
    }

    /// The master gain the next event reaches, in decibels.
    #[must_use]
    pub fn master_gain_db(&self) -> f64 {
        self.target_gain_db
    }

    /// How many stereo channels this mixer sums.
    #[must_use]
    pub fn stereo_inputs(&self) -> usize {
        self.stereo_inputs
    }
}

impl Processor for Mixer {
    fn input_channels(&self) -> usize {
        self.stereo_inputs * 2 + usize::from(self.gain_modulation)
    }

    fn output_channels(&self) -> usize {
        2
    }

    fn parameters(&self) -> &'static [ParameterDescriptor] {
        PARAMETERS
    }

    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        (parameter == MASTER_GAIN_DB).then_some(self.target_gain_db)
    }

    fn prepare(&mut self, context: &PrepareContext) {
        self.coefficient = smooth::coefficient(self.smoothing_seconds, context.sample_rate);
        self.target_gain = smooth::decibels_to_linear(self.target_gain_db);
        self.current_gain = self.target_gain;
    }

    fn reset(&mut self) {
        self.current_gain = self.target_gain;
    }

    fn process(
        &mut self,
        _context: &ProcessContext,
        inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[Event],
    ) {
        let outputs_count = outputs.channels().min(2);
        let starting_gain = self.current_gain;
        let starting_target_gain_db = self.target_gain_db;
        let starting_target_gain = self.target_gain;
        let gain_modulation = if self.gain_modulation {
            inputs.channel(self.stereo_inputs * 2)
        } else {
            None
        };
        for channel in 0..outputs_count {
            let Some(output) = outputs.channel_mut(channel) else {
                continue;
            };
            let mut current_gain = starting_gain;
            let mut target_gain = starting_target_gain;
            let mut target_gain_db = starting_target_gain_db;
            let mut event_index = 0_usize;
            for (frame, slot) in output.iter_mut().enumerate() {
                while let Some(event) = events.get(event_index) {
                    if event.frame() as usize > frame {
                        break;
                    }
                    match *event {
                        Event::Parameter { parameter, value, .. } => {
                            if parameter == MASTER_GAIN_DB && value.is_finite() {
                                target_gain_db = value.clamp(-120.0, 24.0);
                                target_gain = smooth::decibels_to_linear(target_gain_db);
                                if self.coefficient >= 1.0 {
                                    current_gain = target_gain;
                                }
                            }
                        }
                    }
                    event_index += 1;
                }
                let mut mixed = 0.0;
                for pair in 0..self.stereo_inputs {
                    let input_channel = pair * 2 + channel;
                    if let Some(input) = inputs.channel(input_channel)
                        && let Some(sample) = input.get(frame)
                    {
                        mixed += *sample;
                    }
                }
                current_gain += (target_gain - current_gain) * self.coefficient;
                let modulation_db = gain_modulation
                    .and_then(|source| source.get(frame).copied())
                    .filter(|value| value.is_finite())
                    .unwrap_or(0.0)
                    .clamp(-1.0, 1.0)
                    * MASTER_GAIN_MODULATION_DB;
                let modulation_gain = 10.0_f64.powf(modulation_db / 20.0);
                *slot = mixed * current_gain * modulation_gain;
            }
            self.current_gain = current_gain;
            self.target_gain_db = target_gain_db;
            self.target_gain = target_gain;
        }
    }
}
