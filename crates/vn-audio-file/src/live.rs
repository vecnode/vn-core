//! Live file playback and recording as bounded processors.
//!
//! The audio callback runs [`FileSource::process`] or [`FileSink::process`], which touch only
//! preallocated ring state and atomics. File I/O and encoding stay on the control side, which
//! uses [`FileSourceHandle`] and [`FileSinkHandle`].

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use rtrb::{Consumer, Producer, RingBuffer};
use vn_audio::{InputBlock, OutputBlock, PrepareContext, ProcessContext, Processor};

use crate::error::Error;

#[derive(Default)]
struct Counters {
    underruns: AtomicU64,
    dropped: AtomicU64,
}

impl Counters {
    fn underruns(&self) -> u64 {
        self.underruns.load(Ordering::Relaxed)
    }

    fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

/// A generator node that plays samples pushed by the control side.
pub struct FileSource {
    consumer: Consumer<f64>,
    channels: usize,
    counters: Arc<Counters>,
}

/// The control-side producer for a [`FileSource`].
pub struct FileSourceHandle {
    producer: Producer<f64>,
    channels: usize,
    counters: Arc<Counters>,
}

impl FileSource {
    /// Build a source and its control-side handle.
    ///
    /// `ring_frames` is the ring capacity in frames. A zero channel count or ring capacity
    /// is a typed error; the ring is allocated here, off the audio thread.
    pub fn new(channels: usize, ring_frames: usize) -> Result<(Self, FileSourceHandle), Error> {
        validate_live(channels, ring_frames)?;
        let (producer, consumer) = RingBuffer::<f64>::new(ring_frames);
        let counters = Arc::new(Counters::default());
        Ok((
            Self {
                consumer,
                channels,
                counters: Arc::clone(&counters),
            },
            FileSourceHandle {
                producer,
                channels,
                counters,
            },
        ))
    }
}

impl Processor for FileSource {
    fn input_channels(&self) -> usize {
        0
    }

    fn output_channels(&self) -> usize {
        self.channels
    }

    fn prepare(&mut self, _context: &PrepareContext) {}

    fn process(
        &mut self,
        context: &ProcessContext,
        _inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        _events: &[vn_audio::Event],
    ) {
        for frame in 0..context.block_frames {
            let mut missing = false;
            for channel in 0..self.channels {
                let sample = match self.consumer.pop() {
                    Ok(sample) => sample,
                    Err(_) => {
                        missing = true;
                        0.0
                    }
                };
                if let Some(buffer) = outputs.channel_mut(channel)
                    && let Some(slot) = buffer.get_mut(frame)
                {
                    *slot = sample;
                }
            }
            if missing {
                self.counters.underruns.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

impl FileSourceHandle {
    /// Push as many whole frames as the ring has room for.
    ///
    /// Returns the number of frames pushed. It never pushes part of a frame, and a full ring
    /// is a short result rather than an allocation or a wait.
    pub fn push_planar(&mut self, input: &[&[f64]], frames: usize) -> Result<usize, Error> {
        if input.len() != self.channels {
            return Err(Error::ChannelCount {
                expected: self.channels,
                got: input.len(),
            });
        }
        for (channel, buffer) in input.iter().enumerate() {
            if buffer.len() < frames {
                return Err(Error::BufferTooShort {
                    channel,
                    required: frames,
                    available: buffer.len(),
                });
            }
        }
        let mut pushed = 0;
        while pushed < frames && self.producer.slots() >= self.channels {
            for buffer in input {
                // `slots` was checked for a whole frame and this handle is the only producer;
                // the push therefore cannot fail while the consumer only frees slots.
                let _ = self.producer.push(buffer[pushed]);
            }
            pushed += 1;
        }
        Ok(pushed)
    }

    /// Whole frames the ring can accept right now.
    #[must_use]
    pub fn free_frames(&self) -> usize {
        self.producer.slots() / self.channels
    }

    /// Frames for which at least one channel found the ring empty and was zero-filled.
    #[must_use]
    pub fn underruns(&self) -> u64 {
        self.counters.underruns()
    }
}

/// A sink node that records samples for the control side to drain.
pub struct FileSink {
    producer: Producer<f64>,
    channels: usize,
    counters: Arc<Counters>,
}

/// The control-side consumer for a [`FileSink`].
pub struct FileSinkHandle {
    consumer: Consumer<f64>,
    channels: usize,
    counters: Arc<Counters>,
}

impl FileSink {
    /// Build a sink and its control-side handle.
    pub fn new(channels: usize, ring_frames: usize) -> Result<(Self, FileSinkHandle), Error> {
        validate_live(channels, ring_frames)?;
        let (producer, consumer) = RingBuffer::<f64>::new(ring_frames);
        let counters = Arc::new(Counters::default());
        Ok((
            Self {
                producer,
                channels,
                counters: Arc::clone(&counters),
            },
            FileSinkHandle {
                consumer,
                channels,
                counters,
            },
        ))
    }
}

impl Processor for FileSink {
    fn input_channels(&self) -> usize {
        self.channels
    }

    fn output_channels(&self) -> usize {
        0
    }

    fn prepare(&mut self, _context: &PrepareContext) {}

    fn process(
        &mut self,
        context: &ProcessContext,
        inputs: InputBlock<'_>,
        _outputs: OutputBlock<'_>,
        _events: &[vn_audio::Event],
    ) {
        for frame in 0..context.block_frames {
            if self.producer.slots() < self.channels {
                let remaining = context.block_frames.saturating_sub(frame) as u64;
                self.counters.dropped.fetch_add(remaining, Ordering::Relaxed);
                break;
            }
            for channel in 0..self.channels {
                let sample = inputs
                    .channel(channel)
                    .and_then(|buffer| buffer.get(frame))
                    .copied()
                    .unwrap_or(0.0);
                // A whole-frame slot check just passed and this node is the only producer.
                let _ = self.producer.push(sample);
            }
        }
    }
}

impl FileSinkHandle {
    /// Drain whole frames into caller-owned planar buffers.
    ///
    /// Returns the number of frames read. A short output buffer is a typed error; a short
    /// ring simply returns fewer frames.
    pub fn read_planar(&mut self, output: &mut [&mut [f64]], frames: usize) -> Result<usize, Error> {
        if output.len() != self.channels {
            return Err(Error::ChannelCount {
                expected: self.channels,
                got: output.len(),
            });
        }
        for (channel, buffer) in output.iter().enumerate() {
            if buffer.len() < frames {
                return Err(Error::BufferTooShort {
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

    /// Whole frames the ring currently holds.
    #[must_use]
    pub fn ready_frames(&self) -> usize {
        self.consumer.slots() / self.channels
    }

    /// Frames the sink could not enqueue because the ring was full.
    #[must_use]
    pub fn dropped_frames(&self) -> u64 {
        self.counters.dropped()
    }
}

fn validate_live(channels: usize, ring_frames: usize) -> Result<(), Error> {
    if channels == 0 {
        return Err(Error::InvalidSpec {
            reason: "channel count must be greater than zero",
        });
    }
    if ring_frames == 0 {
        return Err(Error::RingFrames { frames: ring_frames });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use vn_audio::{EngineBuilder, NodeKey, Sine, Source};

    #[test]
    fn a_source_plays_pushed_frames_and_counts_missing_ones() {
        let (source, mut handle) = FileSource::new(1, 8).unwrap();
        let mut builder = EngineBuilder::new(48_000.0, 4, 0, 1).unwrap();
        let node = builder.add(NodeKey::new(1), Box::new(source));
        builder.connect_output(0, Source::node(node, 0)).unwrap();
        let mut engine = builder.build().unwrap();
        let pushed: Vec<f64> = (0..4).map(|n| n as f64 / 10.0).collect();
        assert_eq!(handle.push_planar(&[&pushed], 4).unwrap(), 4);
        let mut output = vec![0.0; 8];
        let mut refs: [&mut [f64]; 1] = [output.as_mut_slice()];
        engine.render_offline(&[], &mut refs, 8, &[], &[]).unwrap();
        assert_eq!(&output[..4], pushed.as_slice());
        assert_eq!(&output[4..], &[0.0; 4]);
        assert_eq!(handle.underruns(), 4);
    }

    #[test]
    fn a_source_push_never_splits_a_frame() {
        let (source, mut handle) = FileSource::new(2, 8).unwrap();
        let left: Vec<f64> = (0..10).map(|n| n as f64).collect();
        let right: Vec<f64> = (0..10).map(|n| -n as f64).collect();
        let pushed = handle.push_planar(&[&left, &right], 10).unwrap();
        assert!(pushed > 0 && pushed < 10);
        assert_eq!(handle.free_frames(), 0);
        let _ = source;
    }

    #[test]
    fn a_sink_records_the_engine_output_without_allocating_its_own_buffer() {
        let (sink, mut handle) = FileSink::new(1, 64).unwrap();
        let mut builder = EngineBuilder::new(48_000.0, 4, 0, 1).unwrap();
        let sine = builder.add(
            NodeKey::new(1),
            Box::new(Sine::new(1, 440.0).with_smoothing_seconds(0.0)),
        );
        let sink_node = builder.add(NodeKey::new(2), Box::new(sink));
        builder.connect(sink_node, 0, Source::node(sine, 0)).unwrap();
        builder.connect_output(0, Source::node(sine, 0)).unwrap();
        let mut engine = builder.build().unwrap();
        let mut output = vec![0.0; 16];
        let mut refs: [&mut [f64]; 1] = [output.as_mut_slice()];
        engine.render_offline(&[], &mut refs, 16, &[], &[]).unwrap();
        let mut recorded = vec![0.0; 16];
        let mut recorded_refs: [&mut [f64]; 1] = [recorded.as_mut_slice()];
        assert_eq!(handle.read_planar(&mut recorded_refs, 16).unwrap(), 16);
        assert_eq!(recorded, output);
        assert_eq!(handle.dropped_frames(), 0);
    }

    #[test]
    fn a_full_sink_ring_drops_whole_frames_and_counts_them() {
        let (sink, mut handle) = FileSink::new(1, 8).unwrap();
        let mut builder = EngineBuilder::new(48_000.0, 4, 0, 1).unwrap();
        let sine = builder.add(
            NodeKey::new(1),
            Box::new(Sine::new(1, 440.0).with_smoothing_seconds(0.0)),
        );
        let sink_node = builder.add(NodeKey::new(2), Box::new(sink));
        builder.connect(sink_node, 0, Source::node(sine, 0)).unwrap();
        builder.connect_output(0, Source::node(sine, 0)).unwrap();
        let mut engine = builder.build().unwrap();
        let mut output = vec![0.0; 20];
        let mut refs: [&mut [f64]; 1] = [output.as_mut_slice()];
        engine.render_offline(&[], &mut refs, 20, &[], &[]).unwrap();
        assert!(handle.dropped_frames() > 0);
        let ready = handle.ready_frames();
        let mut recorded = vec![0.0; 20];
        let mut recorded_refs: [&mut [f64]; 1] = [recorded.as_mut_slice()];
        assert_eq!(handle.read_planar(&mut recorded_refs, 20).unwrap(), ready);
    }

    #[test]
    fn live_construction_rejects_zero_values() {
        assert!(matches!(FileSource::new(0, 8), Err(Error::InvalidSpec { .. })));
        assert!(matches!(FileSink::new(1, 0), Err(Error::RingFrames { .. })));
    }
}
