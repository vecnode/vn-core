//! A bounded tap of the engine output for control-side analysis.
//!
//! The callback copies the sanitized engine output into an SPSC ring. It does no FFT and
//! allocates nothing. The control side drains the ring at its own pace and can feed a spectrum
//! analyzer or another bounded analysis adapter.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use rtrb::{Consumer, Producer, RingBuffer};

use crate::error::Error;

#[derive(Default)]
struct Counters {
    dropped: AtomicU64,
}

/// A control-side reader for a bounded tap of the engine output.
///
/// `read_planar` drains whole frames; a full tap drops whole frames on the callback and counts
/// them. The callback never waits for the reader.
pub struct OutputTapHandle {
    consumer: Consumer<f64>,
    channels: usize,
    counters: Arc<Counters>,
}

impl fmt::Debug for OutputTapHandle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OutputTapHandle")
            .field("channels", &self.channels)
            .field("ready_frames", &self.ready_frames())
            .field("dropped_frames", &self.dropped_frames())
            .finish()
    }
}

impl OutputTapHandle {
    /// The number of channels the tap contains.
    #[must_use]
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Whole frames currently waiting in the ring.
    #[must_use]
    pub fn ready_frames(&self) -> usize {
        self.consumer.slots() / self.channels
    }

    /// Frames the callback could not enqueue because the ring was full.
    #[must_use]
    pub fn dropped_frames(&self) -> u64 {
        self.counters.dropped.load(Ordering::Relaxed)
    }

    /// Drain whole frames into caller-owned planar buffers.
    ///
    /// Returns the number of frames read. A short output buffer is a typed error; a short ring
    /// simply returns fewer frames. This is a control-side operation and never runs in the
    /// callback.
    pub fn read_planar(&mut self, output: &mut [&mut [f64]], frames: usize) -> Result<usize, Error> {
        if output.len() != self.channels {
            return Err(Error::TapChannelCount {
                expected: self.channels,
                got: output.len(),
            });
        }
        for (channel, buffer) in output.iter().enumerate() {
            if buffer.len() < frames {
                return Err(Error::TapBufferTooShort {
                    channel,
                    required: frames,
                    available: buffer.len(),
                });
            }
        }
        let mut read = 0;
        while read < frames && self.consumer.slots() >= self.channels {
            for buffer in output.iter_mut() {
                let Ok(sample) = self.consumer.pop() else {
                    return Ok(read);
                };
                buffer[read] = sample;
            }
            read += 1;
        }
        Ok(read)
    }
}

/// The callback-side producer for an output tap.
pub(crate) struct OutputTapFeed {
    producer: Producer<f64>,
    channels: usize,
    counters: Arc<Counters>,
}

/// Build one tap ring and its control-side reader.
pub(crate) fn new(channels: usize, frames: usize) -> Result<(OutputTapFeed, OutputTapHandle), Error> {
    if frames == 0 {
        return Err(Error::InvalidTapFrames(frames));
    }
    let samples = frames
        .checked_mul(channels)
        .ok_or(Error::TapRingOverflow { frames, channels })?;
    let (producer, consumer) = RingBuffer::<f64>::new(samples);
    let counters = Arc::new(Counters::default());
    Ok((
        OutputTapFeed {
            producer,
            channels,
            counters: Arc::clone(&counters),
        },
        OutputTapHandle {
            consumer,
            channels,
            counters,
        },
    ))
}

impl OutputTapFeed {
    /// Copy one rendered chunk of the planar engine output into the ring.
    ///
    /// The scratch layout is `channel * max_block + frame`. A full ring drops the remaining
    /// frames of this chunk and counts them; it never blocks or grows.
    pub(crate) fn push_block(&mut self, scratch: &[f64], max_block: usize, channels: usize, frames: usize) {
        if channels != self.channels {
            return;
        }
        for frame in 0..frames {
            if self.producer.slots() < self.channels {
                let remaining = (frames - frame) as u64;
                self.counters.dropped.fetch_add(remaining, Ordering::Relaxed);
                break;
            }
            for channel in 0..self.channels {
                let sample = scratch
                    .get(channel * max_block + frame)
                    .copied()
                    .filter(|sample| sample.is_finite())
                    .unwrap_or(0.0);
                // The whole-frame slot check above passed and this is the only producer.
                let _ = self.producer.push(sample);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_reads_whole_frames_and_counts_a_full_ring() {
        let (mut feed, mut handle) = new(1, 4).unwrap();
        let scratch = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        feed.push_block(&scratch[..4], 4, 1, 4);
        feed.push_block(&scratch[4..], 2, 1, 2);
        assert_eq!(handle.ready_frames(), 4);
        assert_eq!(handle.dropped_frames(), 2);

        let mut output = [0.0; 4];
        assert_eq!(handle.read_planar(&mut [&mut output], 4).unwrap(), 4);
        assert_eq!(output, [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(handle.ready_frames(), 0);
    }

    #[test]
    fn a_tap_rejects_a_bad_shape_and_sanitizes_non_finite_samples() {
        let (mut feed, mut handle) = new(1, 2).unwrap();
        feed.push_block(&[f64::NAN, f64::INFINITY, 0.5], 4, 1, 3);
        assert_eq!(handle.dropped_frames(), 1);

        let mut output = [0.0; 2];
        assert_eq!(handle.read_planar(&mut [&mut output], 2).unwrap(), 2);
        assert_eq!(output, [0.0, 0.0]);
        assert!(matches!(
            handle.read_planar(&mut [], 0),
            Err(Error::TapChannelCount { expected: 1, got: 0 })
        ));
        assert!(matches!(
            handle.read_planar(&mut [&mut output[..1]], 2),
            Err(Error::TapBufferTooShort {
                required: 2,
                available: 1,
                ..
            })
        ));
    }

    #[test]
    fn a_tap_preserves_stereo_frame_order() {
        let (mut feed, mut handle) = new(2, 4).unwrap();
        let scratch = [0.1, 0.2, 1.1, 1.2];
        feed.push_block(&scratch, 2, 2, 2);
        assert_eq!(handle.channels(), 2);
        assert_eq!(handle.ready_frames(), 2);

        let mut left = [0.0; 2];
        let mut right = [0.0; 2];
        assert_eq!(
            handle
                .read_planar(&mut [&mut left[..], &mut right[..]], 2)
                .unwrap(),
            2
        );
        assert_eq!(left, [0.1, 0.2]);
        assert_eq!(right, [1.1, 1.2]);
    }

    #[test]
    fn a_tap_with_zero_frames_is_refused() {
        assert!(matches!(new(1, 0), Err(Error::InvalidTapFrames(0))));
    }
}
