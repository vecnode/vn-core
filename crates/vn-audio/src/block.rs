//! Planar views over audio buffers a caller already owns.
//!
//! A block is channels laid out one after another, each with the same stride. The graph owns
//! its scratch buffers, the device layer owns its conversion scratch, and tests own flat
//! vectors; none of them needs a `Vec<Vec<f64>>` to pass a block around. Reading a channel
//! returns `None` for an index the block does not have, so a malformed request is a value
//! rather than a panic.

/// A non-interleaved, read-only view of one audio block.
///
/// Channel `c`, frame `f` lives at `c * stride + f` in the backing data. `frames` may be
/// smaller than `stride`; the tail is not part of this block and must not be read as audio.
#[derive(Debug, Clone, Copy)]
pub struct InputBlock<'a> {
    data: &'a [f64],
    channels: usize,
    stride: usize,
    frames: usize,
}

impl<'a> InputBlock<'a> {
    /// A view over `channels` channels of `frames` frames, each channel starting every
    /// `stride` samples in `data`.
    ///
    /// The constructor does not allocate and does not validate. [`Self::is_valid`] answers
    /// whether the view fits its backing data; [`Engine::process`](crate::Engine::process)
    /// refuses a block that does not.
    #[must_use]
    pub const fn new(data: &'a [f64], channels: usize, stride: usize, frames: usize) -> Self {
        Self {
            data,
            channels,
            stride,
            frames,
        }
    }

    /// An input block with no channels, for a node or engine that only generates audio.
    #[must_use]
    pub const fn empty(frames: usize) -> Self {
        Self {
            data: &[],
            channels: 0,
            stride: frames,
            frames,
        }
    }

    /// The number of channels in the block.
    #[must_use]
    pub const fn channels(&self) -> usize {
        self.channels
    }

    /// The number of frames in the block.
    #[must_use]
    pub const fn frames(&self) -> usize {
        self.frames
    }

    /// The distance between the starts of two channels, in samples.
    #[must_use]
    pub const fn stride(&self) -> usize {
        self.stride
    }

    /// Whether the view fits its backing data and its frames fit its stride.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.frames <= self.stride
            && self
                .channels
                .checked_mul(self.stride)
                .is_some_and(|needed| needed <= self.data.len())
    }

    /// The frames of one channel, or `None` when the channel does not exist or the view is
    /// malformed.
    #[must_use]
    pub fn channel(&self, channel: usize) -> Option<&'a [f64]> {
        if channel >= self.channels || !self.is_valid() {
            return None;
        }
        let start = channel.checked_mul(self.stride)?;
        let end = start.checked_add(self.frames)?;
        self.data.get(start..end)
    }
}

/// A non-interleaved, writable view of one audio block.
///
/// Channel `c`, frame `f` lives at `c * stride + f` in the backing data. A processor writes
/// every frame of every channel it declares; the engine clears the output before calling it.
#[derive(Debug)]
pub struct OutputBlock<'a> {
    data: &'a mut [f64],
    channels: usize,
    stride: usize,
    frames: usize,
}

impl<'a> OutputBlock<'a> {
    /// A view over `channels` channels of `frames` frames, each channel starting every
    /// `stride` samples in `data`.
    ///
    /// The constructor does not allocate and does not validate. [`Self::is_valid`] answers
    /// whether the view fits its backing data; [`Engine::process`](crate::Engine::process)
    /// refuses a block that does not.
    #[must_use]
    pub fn new(data: &'a mut [f64], channels: usize, stride: usize, frames: usize) -> Self {
        Self {
            data,
            channels,
            stride,
            frames,
        }
    }

    /// The number of channels in the block.
    #[must_use]
    pub const fn channels(&self) -> usize {
        self.channels
    }

    /// The number of frames in the block.
    #[must_use]
    pub const fn frames(&self) -> usize {
        self.frames
    }

    /// The distance between the starts of two channels, in samples.
    #[must_use]
    pub const fn stride(&self) -> usize {
        self.stride
    }

    /// Whether the view fits its backing data and its frames fit its stride.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.frames <= self.stride
            && self
                .channels
                .checked_mul(self.stride)
                .is_some_and(|needed| needed <= self.data.len())
    }

    /// The frames of one channel, or `None` when the channel does not exist or the view is
    /// malformed.
    pub fn channel_mut(&mut self, channel: usize) -> Option<&mut [f64]> {
        if channel >= self.channels || !self.is_valid() {
            return None;
        }
        let start = channel.checked_mul(self.stride)?;
        let end = start.checked_add(self.frames)?;
        self.data.get_mut(start..end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_is_a_view_of_its_own_frames() {
        let data = [0.0, 1.0, 2.0, 3.0, 10.0, 11.0, 20.0, 21.0];
        let block = InputBlock::new(&data, 2, 4, 2);
        assert!(block.is_valid());
        assert_eq!(block.channel(0), Some(&[0.0, 1.0][..]));
        assert_eq!(block.channel(1), Some(&[10.0, 11.0][..]));
        assert_eq!(block.channel(2), None);
    }

    #[test]
    fn a_short_backing_store_or_stride_is_not_a_valid_block() {
        let data = [0.0; 3];
        assert!(!InputBlock::new(&data, 2, 2, 1).is_valid());
        assert!(!InputBlock::new(&data, 1, 1, 2).is_valid());
        assert!(InputBlock::empty(16).is_valid());
        assert_eq!(InputBlock::empty(16).channel(0), None);
    }

    #[test]
    fn a_writable_channel_is_disjoint_and_checked() {
        let mut data = [0.0; 4];
        {
            let mut block = OutputBlock::new(&mut data, 2, 2, 2);
            block.channel_mut(0).unwrap().copy_from_slice(&[1.0, 2.0]);
            block.channel_mut(1).unwrap().copy_from_slice(&[3.0, 4.0]);
            assert!(block.channel_mut(2).is_none());
        }
        assert_eq!(data, [1.0, 2.0, 3.0, 4.0]);
    }
}
