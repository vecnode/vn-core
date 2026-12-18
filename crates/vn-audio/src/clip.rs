//! A final hard clip for the reference synthesizer's master output.
//!
//! Helm's master stage clamps its stereo output to `-2.1..=2.1` after the master volume and
//! effects. The synth graph keeps that ceiling so a hot unison or formant patch has the same
//! peak as the Helm reference without clipping inside the oscillators themselves.

use crate::block::{InputBlock, OutputBlock};
use crate::event::Event;
use crate::processor::{PrepareContext, ProcessContext, Processor};

/// Helm's master output ceiling.
pub const MASTER_CLIP_LIMIT: f64 = 2.1;

/// A per-channel hard clip at a fixed symmetric limit.
#[derive(Debug)]
pub struct HardClip {
    channels: usize,
    limit: f64,
}

impl HardClip {
    /// A clip over `channels` channels (at least one) at `limit` in either direction.
    ///
    /// A non-finite or negative limit falls back to [`MASTER_CLIP_LIMIT`].
    #[must_use]
    pub fn new(channels: usize, limit: f64) -> Self {
        Self {
            channels: channels.max(1),
            limit: if limit.is_finite() && limit > 0.0 {
                limit
            } else {
                MASTER_CLIP_LIMIT
            },
        }
    }

    /// The clip ceiling.
    #[must_use]
    pub fn limit(&self) -> f64 {
        self.limit
    }
}

impl Processor for HardClip {
    fn input_channels(&self) -> usize {
        self.channels
    }

    fn output_channels(&self) -> usize {
        self.channels
    }

    fn prepare(&mut self, _context: &PrepareContext) {}

    fn process(
        &mut self,
        _context: &ProcessContext,
        inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        _events: &[Event],
    ) {
        let channels = self.channels.min(inputs.channels()).min(outputs.channels());
        for channel in 0..channels {
            let Some(input) = inputs.channel(channel) else {
                continue;
            };
            let Some(output) = outputs.channel_mut(channel) else {
                continue;
            };
            for (frame, slot) in output.iter_mut().enumerate() {
                let sample = input.get(frame).copied().unwrap_or(0.0);
                *slot = if sample.is_finite() {
                    sample.clamp(-self.limit, self.limit)
                } else {
                    0.0
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hard_clip_limits_both_signs_and_keeps_finite_samples() {
        const FRAMES: usize = 4;
        let input = [3.0, -3.0, 0.5, f64::NAN];
        let mut output = [0.0; FRAMES];
        let mut clip = HardClip::new(1, MASTER_CLIP_LIMIT);
        clip.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block_frames: 64,
        });
        clip.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: FRAMES,
            },
            InputBlock::new(&input, 1, FRAMES, FRAMES),
            OutputBlock::new(&mut output, 1, FRAMES, FRAMES),
            &[],
        );
        assert_eq!(output, [2.1, -2.1, 0.5, 0.0]);
        assert_eq!(HardClip::new(1, f64::NAN).limit(), MASTER_CLIP_LIMIT);
    }
}
