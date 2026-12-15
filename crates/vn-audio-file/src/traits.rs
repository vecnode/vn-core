use crate::error::Error;
use crate::spec::AudioSpec;

/// A bounded streaming audio decoder.
///
/// Implementations own their codec state and write caller-owned planar `f64` blocks. The
/// codec is control-side or offline work; it never runs in the audio callback.
pub trait AudioDecoder {
    /// The stream's rate, channel count and sample encoding.
    fn spec(&self) -> AudioSpec;

    /// Frames the stream declares, when the container states a total.
    fn frames(&self) -> Option<u64>;

    /// Decode at most `frames` frames into caller-owned planar buffers.
    fn read_into(&mut self, output: &mut [&mut [f64]], frames: usize) -> Result<usize, Error>;
}

/// A bounded streaming audio encoder.
pub trait AudioEncoder {
    /// The stream's rate, channel count and sample encoding.
    fn spec(&self) -> AudioSpec;

    /// Encode one planar block.
    fn write_planar(&mut self, input: &[&[f64]], frames: usize) -> Result<(), Error>;
}
