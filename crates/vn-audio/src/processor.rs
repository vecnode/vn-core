//! The unit of audio work: one stateful block processor.

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::parameter::ParameterDescriptor;

/// What a processor is told once, off the audio thread, before it is called for the first
/// time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PrepareContext {
    /// The sample rate the engine runs at, in hertz.
    pub sample_rate: f64,
    /// The largest block [`Processor::process`] will be given.
    pub max_block_frames: usize,
}

/// What a processor is told for one block, on the audio thread.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProcessContext {
    /// The sample rate the engine runs at, in hertz.
    pub sample_rate: f64,
    /// The absolute frame at which this block starts. It advances by the frame count of each
    /// processed block, so a node can keep time without reading a clock.
    pub frame: u64,
    /// How many frames are in this block.
    pub block_frames: usize,
}

/// One stateful audio unit.
///
/// Implementations allocate in [`prepare`](Self::prepare) and not in
/// [`process`](Self::process). The engine requires `Send` because it moves the prepared node
/// to the audio thread; it never calls two methods on the node concurrently.
///
/// `input_channels` and `output_channels` must stay constant after construction; the engine
/// caches them while building the plan.
pub trait Processor: Send {
    /// How many input channels the node reads. Zero makes it a generator.
    fn input_channels(&self) -> usize;

    /// How many output channels the node writes. Zero makes it a sink.
    fn output_channels(&self) -> usize;

    /// Allocate and recompute for this rate and block size.
    ///
    /// Called once by the engine builder on the thread that builds the graph. It may allocate.
    /// It must not be called from the audio callback.
    fn prepare(&mut self, context: &PrepareContext);

    /// The parameter descriptors this node declares, in the node's own order.
    ///
    /// A host uses these to draw a generic editor and an automation lane. The default is no
    /// parameters, so a processor that uses none can leave the method alone and a third-party
    /// processor may add metadata without breaking the trait.
    fn parameters(&self) -> &'static [ParameterDescriptor] {
        &[]
    }

    /// The current target value of one parameter, for readback and snapshotting.
    ///
    /// This is the value the node is moving toward, not the smoother's instantaneous state or
    /// a filter's memory. The default returns `None`, so a processor that declares parameters
    /// must implement this method if its targets are to be readable. The engine never invents
    /// a default in place of a missing answer.
    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        let _ = parameter;
        None
    }

    /// Clear this node's DSP history without changing its parameter targets.
    ///
    /// This is called off the audio thread; it must not allocate. It restores the processing
    /// state a node gets after construction and preparation, not a saved set of knob values.
    /// Use the target rail to restore parameters.
    fn reset(&mut self) {}

    /// Render one block.
    ///
    /// `inputs` and `outputs` are valid planar views for this block, with the counts the node
    /// declared. `events` contains only events addressed to this node, in non-decreasing
    /// frame order. The process method must write every frame of every declared output
    /// channel, must not allocate, must not lock, must not log and must not panic.
    fn process(
        &mut self,
        context: &ProcessContext,
        inputs: InputBlock<'_>,
        outputs: OutputBlock<'_>,
        events: &[Event],
    );
}
