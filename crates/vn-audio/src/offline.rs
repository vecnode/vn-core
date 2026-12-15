//! A deterministic offline render driver over the public engine block path.
//!
//! This is a convenience for tests, tools and file renderers that already own planar buffers.
//! It is not a second engine, a transport or a file layer, and it is not a callback function:
//! it allocates its block scratch before rendering.

use crate::block::{InputBlock, OutputBlock};
use crate::error::OfflineError;
use crate::event::{ParameterTarget, ScheduledEvent};
use crate::graph::Engine;

impl Engine {
    /// Render `frames` frames from the engine's current position into caller-owned planar
    /// buffers.
    ///
    /// The span is processed in blocks of at most `min(max_block_frames, frames)`, in order.
    /// Input channel `c` is read from `inputs[c][0..]` and output channel `c` is written to
    /// `outputs[c][0..]`; extra buffer length beyond `frames` is untouched. The buffers are
    /// validated before anything is rendered.
    ///
    /// `targets` are applied at the first block's start. `events` are submitted once with the
    /// first block; the engine retains future events, including events beyond this span. The
    /// driver does not reset the engine: it starts at the current frame position and leaves
    /// retained events and targets in place.
    ///
    /// The block scratch is allocated once before rendering. This is an offline path, not a
    /// real-time callback; the engine block path it calls remains allocation-free.
    ///
    /// A zero-frame span validates the buffers and returns without applying targets, submitting
    /// events or advancing the clock. Pass controls with a non-zero span.
    ///
    /// # Errors
    ///
    /// Returns [`OfflineError::InputChannels`] or [`OfflineError::OutputChannels`] for a channel
    /// count that does not match the engine, and the corresponding `*ChannelTooShort` variant
    /// when a buffer cannot cover the span. Any engine refusal is returned as
    /// [`OfflineError::Render`].
    pub fn render_offline(
        &mut self,
        inputs: &[&[f64]],
        outputs: &mut [&mut [f64]],
        frames: usize,
        events: &[ScheduledEvent],
        targets: &[ParameterTarget],
    ) -> Result<(), OfflineError> {
        let input_channels = self.input_channels();
        if inputs.len() != input_channels {
            return Err(OfflineError::InputChannels {
                expected: input_channels,
                got: inputs.len(),
            });
        }
        let output_channels = self.output_channels();
        if outputs.len() != output_channels {
            return Err(OfflineError::OutputChannels {
                expected: output_channels,
                got: outputs.len(),
            });
        }
        for (channel, input) in inputs.iter().enumerate() {
            if input.len() < frames {
                return Err(OfflineError::InputChannelTooShort {
                    channel,
                    available: input.len(),
                    required: frames,
                });
            }
        }
        for (channel, output) in outputs.iter().enumerate() {
            if output.len() < frames {
                return Err(OfflineError::OutputChannelTooShort {
                    channel,
                    available: output.len(),
                    required: frames,
                });
            }
        }
        if frames == 0 {
            return Ok(());
        }

        let block_limit = self.max_block_frames().min(frames);
        let mut scratch_input = vec![0.0; input_channels * block_limit];
        let mut scratch_output = vec![0.0; output_channels * block_limit];
        let mut start = 0;
        while start < frames {
            let block_frames = (frames - start).min(block_limit);
            for (channel, input) in inputs.iter().enumerate() {
                let scratch_start = channel * block_limit;
                scratch_input[scratch_start..scratch_start + block_frames]
                    .copy_from_slice(&input[start..start + block_frames]);
            }

            let (block_events, block_targets): (&[ScheduledEvent], &[ParameterTarget]) =
                if start == 0 { (events, targets) } else { (&[], &[]) };
            let input_block = if input_channels == 0 {
                InputBlock::empty(block_frames)
            } else {
                InputBlock::new(&scratch_input, input_channels, block_limit, block_frames)
            };
            self.process_with_targets(
                input_block,
                OutputBlock::new(&mut scratch_output, output_channels, block_limit, block_frames),
                block_events,
                block_targets,
            )?;

            for (channel, output) in outputs.iter_mut().enumerate() {
                let scratch_start = channel * block_limit;
                output[start..start + block_frames]
                    .copy_from_slice(&scratch_output[scratch_start..scratch_start + block_frames]);
            }
            start += block_frames;
        }
        Ok(())
    }
}
