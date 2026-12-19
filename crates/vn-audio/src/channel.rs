//! A stereo channel strip: gain in decibels and a stereo balance.

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::parameter::{ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale};
use crate::processor::{PrepareContext, ProcessContext, Processor};
use crate::smooth;
use crate::trace::{VoiceTraceReadback, VoiceTraceTap};
use crate::voice::VoiceActivity;

/// The channel gain parameter, in decibels.
pub const GAIN_DB: ParameterId = ParameterId::new(0);
/// The channel balance parameter, in percent: `-100` is hard left and `+100` hard right.
pub const PAN: ParameterId = ParameterId::new(1);

/// The parameters this node declares.
pub const PARAMETERS: &[ParameterDescriptor] = &[
    ParameterDescriptor {
        id: GAIN_DB,
        name: "Gain",
        unit: "dB",
        default: -12.0,
        min: -60.0,
        max: 6.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 1,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: PAN,
        name: "Pan",
        unit: "%",
        default: 0.0,
        min: -100.0,
        max: 100.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Pan,
        choices: &[],
    },
];

/// A gain stage and a stereo balance for one mixer channel.
///
/// The gain is specified in decibels and smoothed in the linear domain, so a gain change is
/// a smooth amplitude ramp. Pan is a balance, not a mono pan: at centre both sides are at
/// unity, and moving toward one side attenuates the other side while leaving the near side
/// untouched. The node is stereo; it has two inputs and two outputs.
#[derive(Debug)]
pub struct ChannelStrip {
    pan_modulation: bool,
    target_gain_db: f64,
    target_gain: f64,
    current_gain: f64,
    target_pan: f64,
    current_pan: f64,
    smoothing_seconds: f64,
    coefficient: f64,
    trace: Option<VoiceTraceTap>,
    activity: Option<VoiceActivity>,
}

impl ChannelStrip {
    /// The parameters this node declares.
    pub const PARAMETERS: &'static [ParameterDescriptor] = PARAMETERS;

    /// A stereo channel strip at `gain_db` decibels and `pan_percent` percent.
    ///
    /// A non-finite value degrades to the metadata default for that control; values beyond the
    /// declared range are still performed after a wide safety clamp, so an automation lane can
    /// deliberately push the gain without the node ever accepting infinity.
    #[must_use]
    pub fn new(gain_db: f64, pan_percent: f64) -> Self {
        let gain_db = if gain_db.is_finite() {
            gain_db.clamp(-120.0, 24.0)
        } else {
            -12.0
        };
        let pan = if pan_percent.is_finite() {
            (pan_percent / 100.0).clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let target_gain = smooth::decibels_to_linear(gain_db);
        Self {
            pan_modulation: false,
            target_gain_db: gain_db,
            target_gain,
            current_gain: target_gain,
            target_pan: pan,
            current_pan: pan,
            smoothing_seconds: 0.010,
            coefficient: 1.0,
            trace: None,
            activity: None,
        }
    }

    /// Follow the built-in voice chain's activity and write silence while it is idle.
    pub(crate) fn with_activity(mut self, activity: VoiceActivity) -> Self {
        self.activity = Some(activity);
        self
    }

    /// Publish this strip's left output into one voice's bounded waveform trace.
    ///
    /// The tap stores every [`crate::VOICE_TRACE_DECIMATION`]th output sample with atomics and
    /// allocates nothing in [`Processor::process`]. Replacing an existing tap is harmless; the
    /// last one wins.
    #[must_use]
    pub fn with_trace(mut self, readback: VoiceTraceReadback, voice: usize) -> Self {
        self.trace = readback.tap(voice);
        self
    }

    /// Set the smoother's time constant in seconds. Zero makes a change immediate.
    #[must_use]
    pub fn with_smoothing_seconds(mut self, seconds: f64) -> Self {
        self.smoothing_seconds = seconds.max(0.0);
        self
    }

    /// The gain the next event reaches, in decibels.
    #[must_use]
    pub fn gain_db(&self) -> f64 {
        self.target_gain_db
    }

    /// The balance the next event reaches, in percent.
    #[must_use]
    pub fn pan_percent(&self) -> f64 {
        self.target_pan * 100.0
    }

    /// Add an audio-rate pan modulation input after the two audio channels.
    ///
    /// The modulation channel is normalised to `-1..=1` and is added to the base pan. A
    /// positive value moves toward the right; the result is clamped to hard left/right. The
    /// base pan still comes from the [`PAN`] parameter or event.
    #[must_use]
    pub fn with_pan_modulation(mut self) -> Self {
        self.pan_modulation = true;
        self
    }
}

impl Processor for ChannelStrip {
    fn input_channels(&self) -> usize {
        2 + usize::from(self.pan_modulation)
    }

    fn output_channels(&self) -> usize {
        2
    }

    fn parameters(&self) -> &'static [ParameterDescriptor] {
        PARAMETERS
    }

    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        match parameter {
            GAIN_DB => Some(self.target_gain_db),
            PAN => Some(self.target_pan * 100.0),
            _ => None,
        }
    }

    fn prepare(&mut self, context: &PrepareContext) {
        self.coefficient = smooth::coefficient(self.smoothing_seconds, context.sample_rate);
        self.target_gain = smooth::decibels_to_linear(self.target_gain_db);
        self.current_gain = self.target_gain;
        self.current_pan = self.target_pan;
    }

    fn reset(&mut self) {
        self.current_gain = self.target_gain;
        self.current_pan = self.target_pan;
    }

    fn process(
        &mut self,
        _context: &ProcessContext,
        inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[Event],
    ) {
        let channels = outputs.channels().min(2);
        if let Some(activity) = &self.activity
            && !activity.is_active()
        {
            for event in events {
                let Event::Parameter { parameter, value, .. } = *event;
                if !value.is_finite() {
                    continue;
                }
                if parameter == GAIN_DB {
                    self.target_gain_db = value.clamp(-120.0, 24.0);
                    self.target_gain = smooth::decibels_to_linear(self.target_gain_db);
                } else if parameter == PAN {
                    self.target_pan = (value / 100.0).clamp(-1.0, 1.0);
                }
            }
            self.current_gain = self.target_gain;
            self.current_pan = self.target_pan;
            let frames = outputs.frames();
            if let Some(trace) = self.trace.as_mut() {
                for _ in 0..frames {
                    trace.push(0.0);
                }
            }
            for channel in 0..channels {
                if let Some(output) = outputs.channel_mut(channel) {
                    output.fill(0.0);
                }
            }
            return;
        }
        let pan_modulation = if self.pan_modulation {
            inputs.channel(2)
        } else {
            None
        };
        let starting_gain = self.current_gain;
        let starting_pan = self.current_pan;
        let starting_target_gain_db = self.target_gain_db;
        let starting_target_gain = self.target_gain;
        let starting_target_pan = self.target_pan;
        let mut trace = self.trace.take();

        for channel in 0..channels {
            let Some(output) = outputs.channel_mut(channel) else {
                continue;
            };
            let input = inputs.channel(channel);
            let mut current_gain = starting_gain;
            let mut current_pan = starting_pan;
            let mut target_gain_db = starting_target_gain_db;
            let mut target_gain = starting_target_gain;
            let mut target_pan = starting_target_pan;
            let mut event_index = 0_usize;
            for (frame, slot) in output.iter_mut().enumerate() {
                while let Some(event) = events.get(event_index) {
                    if event.frame() as usize > frame {
                        break;
                    }
                    match *event {
                        Event::Parameter { parameter, value, .. } => {
                            if parameter == GAIN_DB && value.is_finite() {
                                target_gain_db = value.clamp(-120.0, 24.0);
                                target_gain = smooth::decibels_to_linear(target_gain_db);
                                if self.coefficient >= 1.0 {
                                    current_gain = target_gain;
                                }
                            } else if parameter == PAN && value.is_finite() {
                                target_pan = (value / 100.0).clamp(-1.0, 1.0);
                                if self.coefficient >= 1.0 {
                                    current_pan = target_pan;
                                }
                            }
                        }
                    }
                    event_index += 1;
                }
                current_gain += (target_gain - current_gain) * self.coefficient;
                current_pan += (target_pan - current_pan) * self.coefficient;
                let pan_modulation = pan_modulation
                    .and_then(|channel| channel.get(frame).copied())
                    .filter(|value| value.is_finite())
                    .unwrap_or(0.0)
                    .clamp(-1.0, 1.0);
                let pan = (current_pan + pan_modulation).clamp(-1.0, 1.0);
                let balance = if channel == 0 {
                    (1.0 - pan.max(0.0)).clamp(0.0, 1.0)
                } else {
                    (1.0 + pan.min(0.0)).clamp(0.0, 1.0)
                };
                let sample = input
                    .and_then(|channel| channel.get(frame).copied())
                    .unwrap_or(0.0);
                *slot = sample * current_gain * balance;
                if channel == 0
                    && let Some(trace) = trace.as_mut()
                {
                    trace.push(*slot);
                }
            }
            self.current_gain = current_gain;
            self.current_pan = current_pan;
            self.target_gain_db = target_gain_db;
            self.target_gain = target_gain;
            self.target_pan = target_pan;
        }
        self.trace = trace;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::processor::PrepareContext;

    fn prepared_strip(pan_modulation: bool) -> ChannelStrip {
        let mut strip = ChannelStrip::new(0.0, 0.0).with_smoothing_seconds(0.0);
        if pan_modulation {
            strip = strip.with_pan_modulation();
        }
        strip.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block_frames: 4,
        });
        strip
    }

    #[test]
    fn pan_modulation_moves_the_balance_after_the_base_pan() {
        let frames = 4;
        let input = [1.0; 12];
        let mut data = [0.0; 8];
        let mut strip = prepared_strip(true);
        strip.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: frames,
            },
            InputBlock::new(&input, 3, frames, frames),
            OutputBlock::new(&mut data, 2, frames, frames),
            &[],
        );
        assert!(data[..frames].iter().all(|sample| *sample == 0.0));
        assert!(data[frames..].iter().all(|sample| *sample == 1.0));
    }

    #[test]
    fn pan_modulation_is_absent_from_the_default_channel_strip() {
        let strip = ChannelStrip::new(0.0, 0.0);
        assert_eq!(strip.input_channels(), 2);
        let modulated = strip.with_pan_modulation();
        assert_eq!(modulated.input_channels(), 3);
    }
}
