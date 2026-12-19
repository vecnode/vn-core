//! The running engine: the frame clock, pending schedule, prepared-plan replacement with its
//! fade state and the block processor that owns no allocator on the audio path.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::block::{InputBlock, OutputBlock};
use crate::error::{InstallError, RenderError};
use crate::event::{NodeId, NodeKey, ParameterId, ParameterTarget, ScheduledEvent};
use crate::parameter::ParameterInfo;
use crate::processor::Tail;

use super::builder::*;
use super::plan::*;

/// A running engine: the prepared plan, the timeline and the transition state.
///
/// The engine is `Send` (every processor is) and is meant to be moved to the audio thread
/// after [`EngineBuilder::build`] returns. It is not intended to be shared between threads.
/// One engine processes one block at a time; callers on one audio thread need no lock. A
/// replacement [`GraphPlan`] is installed at a block boundary with [`Engine::install_plan`];
/// the timeline, frame count and dropped counters stay in this engine.
pub struct Engine {
    plan: GraphPlan,
    retiring: Option<GraphPlan>,
    retired: Option<GraphPlan>,
    fade: Option<FadeState>,
    pending: BinaryHeap<Reverse<PendingEvent>>,
    due: Vec<ScheduledEvent>,
    pending_filter: Vec<PendingEvent>,
    schedule_capacity: usize,
    next_sequence: u64,
    frame_position: u64,
    dropped_events: u64,
    dropped_targets: u64,
    plan_generation: u64,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct FadeState {
    elapsed: usize,
    total: usize,
}

impl core::fmt::Debug for Engine {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter
            .debug_struct("Engine")
            .field("sample_rate", &self.plan.sample_rate)
            .field("max_block_frames", &self.plan.max_block_frames)
            .field("input_channels", &self.plan.input_channels)
            .field("output_channels", &self.plan.output_channels)
            .field("nodes", &self.plan.nodes.len())
            .field("parameters", &self.plan.parameters.len())
            .field("scheduled_events", &self.pending.len())
            .field("schedule_capacity", &self.schedule_capacity)
            .field("frame_position", &self.frame_position)
            .field("dropped_events", &self.dropped_events)
            .field("dropped_targets", &self.dropped_targets)
            .field("plan_generation", &self.plan_generation)
            .field("fading", &self.fade.is_some())
            .field("retired_pending", &self.retired.is_some())
            .finish()
    }
}

impl Engine {
    /// Start an engine from one prepared plan.
    ///
    /// This is the path for a caller that already built a [`GraphPlan`] off the audio thread.
    /// The engine takes the plan, its preallocated schedule and its counters; it allocates
    /// nothing further.
    #[must_use]
    pub fn new(plan: GraphPlan) -> Self {
        let schedule_capacity = plan.schedule_capacity;
        Self {
            plan,
            retiring: None,
            retired: None,
            fade: None,
            pending: BinaryHeap::with_capacity(schedule_capacity),
            due: Vec::with_capacity(schedule_capacity),
            pending_filter: Vec::with_capacity(schedule_capacity),
            schedule_capacity,
            next_sequence: 0,
            frame_position: 0,
            dropped_events: 0,
            dropped_targets: 0,
            plan_generation: 0,
        }
    }

    /// The sample rate the engine was built for.
    #[must_use]
    pub fn sample_rate(&self) -> f64 {
        self.plan.sample_rate()
    }

    /// The largest block [`Self::process`] accepts.
    #[must_use]
    pub fn max_block_frames(&self) -> usize {
        self.plan.max_block_frames()
    }

    /// The number of external input channels the engine expects.
    #[must_use]
    pub fn input_channels(&self) -> usize {
        self.plan.input_channels()
    }

    /// The number of output channels the engine writes.
    #[must_use]
    pub fn output_channels(&self) -> usize {
        self.plan.output_channels()
    }

    /// The absolute frame at which the next block starts.
    #[must_use]
    pub fn frame_position(&self) -> u64 {
        self.frame_position
    }

    /// How many graph plans this engine has installed. It changes at every successful install
    /// and gives a control-side target table a cheap way to know that surviving targets must be
    /// sent again for the new plan.
    #[must_use]
    pub fn plan_generation(&self) -> u64 {
        self.plan_generation
    }

    /// How many nodes the active plan owns.
    #[must_use]
    pub fn node_count(&self) -> usize {
        self.plan.node_count()
    }

    /// The active plan's compiled path latency, in frames.
    #[must_use]
    pub fn latency_frames(&self) -> usize {
        self.plan.latency_frames()
    }

    /// The active plan's conservative ring-out after its sources stop.
    #[must_use]
    pub fn tail(&self) -> Tail {
        self.plan.tail()
    }

    /// One active node's compiled timing metadata, if its stable key exists.
    #[must_use]
    pub fn node_info(&self, key: NodeKey) -> Option<NodeInfo> {
        self.plan.node_info(key)
    }

    /// Every active node's compiled timing metadata, in compiled order.
    pub fn node_infos(&self) -> impl Iterator<Item = NodeInfo> + '_ {
        self.plan.node_infos()
    }

    /// The stable key of a node in the active plan, if the slot exists.
    #[must_use]
    pub fn node_key(&self, node: NodeId) -> Option<NodeKey> {
        self.plan.node_key(node)
    }

    /// The compiled slot of a stable key in the active plan, if the key exists.
    #[must_use]
    pub fn node_id(&self, key: NodeKey) -> Option<NodeId> {
        self.plan.node_id(key)
    }

    /// The parameter addresses and descriptors the active plan declares, sorted by node key and
    /// then by parameter id.
    #[must_use]
    pub fn parameters(&self) -> &[ParameterInfo] {
        self.plan.parameters()
    }

    /// The target value of one node parameter, or `None` when the node or value is unknown.
    ///
    /// The value is the node's target, not the smoother's instantaneous state. This is an
    /// off-audio readback; it takes no lock and allocates nothing.
    #[must_use]
    pub fn parameter_value(&self, node: NodeKey, parameter: ParameterId) -> Option<f64> {
        self.plan.parameter_value(node, parameter)
    }

    /// Whether a prepared plan can be installed now: no fade is running and the previous graph
    /// has already been returned to the control side.
    #[must_use]
    pub fn can_install(&self) -> bool {
        self.fade.is_none() && self.retiring.is_none() && self.retired.is_none()
    }

    /// Install a prepared plan at the next block boundary.
    ///
    /// The plan's sample rate, maximum block, external channel counts and scheduled-event
    /// capacity must match the running engine. A cut can retain unchanged processors by stable
    /// key; a fade starts the new processors from their prepared state. The old plan is kept
    /// in the engine until [`take_retired_plan`](Self::take_retired_plan) returns it; while it
    /// is held, further installs are refused. A failed install returns the plan unchanged.
    ///
    /// This is an audio-thread operation: it allocates nothing, takes no lock and drops
    /// nothing. It does not touch the timeline, frame count or dropped counters; pending
    /// events for addresses the new plan does not declare are rejected and counted.
    ///
    /// # Errors
    ///
    /// Returns the plan with the typed reason when the shape differs, a transition is still
    /// running, a retired plan has not been returned, or a retained node changed its contract.
    // The error carries the rejected plan so the audio thread drops nothing on a failed
    // install. Boxing it would allocate exactly on that failure path, so the large error stays.
    #[allow(clippy::result_large_err)]
    pub fn install_plan(
        &mut self,
        plan: GraphPlan,
        options: InstallOptions,
    ) -> Result<(), (GraphPlan, InstallError)> {
        if (self.plan.sample_rate - plan.sample_rate).abs() > 1e-6 {
            let error = InstallError::SampleRateMismatch {
                engine: self.plan.sample_rate,
                plan: plan.sample_rate,
            };
            return Err((plan, error));
        }
        if self.plan.max_block_frames != plan.max_block_frames {
            let error = InstallError::MaxBlockFramesMismatch {
                engine: self.plan.max_block_frames,
                plan: plan.max_block_frames,
            };
            return Err((plan, error));
        }
        if self.plan.input_channels != plan.input_channels {
            let error = InstallError::InputChannelsMismatch {
                engine: self.plan.input_channels,
                plan: plan.input_channels,
            };
            return Err((plan, error));
        }
        if self.plan.output_channels != plan.output_channels {
            let error = InstallError::OutputChannelsMismatch {
                engine: self.plan.output_channels,
                plan: plan.output_channels,
            };
            return Err((plan, error));
        }
        if self.schedule_capacity != plan.schedule_capacity {
            let error = InstallError::ScheduleCapacityMismatch {
                engine: self.schedule_capacity,
                plan: plan.schedule_capacity,
            };
            return Err((plan, error));
        }
        if self.fade.is_some() || self.retiring.is_some() {
            return Err((plan, InstallError::TransitionInProgress));
        }
        if self.retired.is_some() {
            return Err((plan, InstallError::RetiredPlanPending));
        }
        if matches!(options.transition, Transition::Fade { .. }) && options.state == StateTransfer::Retain {
            return Err((plan, InstallError::FadeCannotRetainState));
        }

        let mut plan = plan;
        if options.state == StateTransfer::Retain
            && let Err(error) = plan.transfer_processors_from(&mut self.plan)
        {
            return Err((plan, error));
        }
        let old = std::mem::replace(&mut self.plan, plan);
        match options.transition {
            Transition::Cut => {
                self.retired = Some(old);
            }
            Transition::Fade { frames: 0 } => {
                self.retired = Some(old);
            }
            Transition::Fade { frames } => {
                self.retiring = Some(old);
                self.fade = Some(FadeState {
                    elapsed: 0,
                    total: frames,
                });
            }
        }
        self.filter_timeline_for_active_plan();
        self.plan_generation = self.plan_generation.saturating_add(1);
        Ok(())
    }

    /// Take the retired plan once the audio side has returned it.
    ///
    /// The caller must destroy it on the control side, not in the audio callback.
    #[must_use]
    pub fn take_retired_plan(&mut self) -> Option<GraphPlan> {
        self.retired.take()
    }

    fn filter_timeline_for_active_plan(&mut self) {
        self.pending_filter.clear();
        while let Some(Reverse(pending)) = self.pending.pop() {
            self.pending_filter.push(pending);
        }
        for pending in self.pending_filter.drain(..) {
            if has_parameter(
                self.plan.parameters(),
                pending.event.node(),
                pending.event.parameter(),
            ) {
                self.pending.push(Reverse(pending));
            } else {
                self.dropped_events = self.dropped_events.saturating_add(1);
            }
        }
        let before = self.due.len();
        self.due
            .retain(|event| has_parameter(self.plan.parameters(), event.node(), event.parameter()));
        self.dropped_events = self
            .dropped_events
            .saturating_add((before - self.due.len()) as u64);
    }

    /// Scheduled events rejected since this engine was built because the schedule was full, an
    /// address or value was invalid, or the event frame had already passed. [`reset`](Self::reset)
    /// does not clear this counter.
    #[must_use]
    pub fn dropped_events(&self) -> u64 {
        self.dropped_events
    }

    /// Parameter targets rejected since this engine was built because their address or value
    /// was invalid, or because a target could not be reserved in a node's event buffer.
    /// [`reset`](Self::reset) does not clear this counter.
    #[must_use]
    pub fn dropped_targets(&self) -> u64 {
        self.dropped_targets
    }

    /// Reset the active and retiring plans, the pending scheduled timeline and the engine's
    /// frame counter. This is off the audio thread and frees nothing. It clears DSP history and
    /// scheduled events, not parameter targets: the values set by events and parameter targets
    /// stay in place. It also keeps the cumulative dropped-event and dropped-target counters;
    /// build a fresh engine to start them at zero. Use the target rail, or a fresh engine, to
    /// change parameters.
    pub fn reset(&mut self) {
        self.plan.reset();
        if let Some(retiring) = &mut self.retiring {
            retiring.reset();
        }
        self.pending.clear();
        self.due.clear();
        self.next_sequence = 0;
        self.frame_position = 0;
    }

    /// Render one block with no immediate parameter targets.
    ///
    /// `inputs` and `outputs` must have the channel counts the builder declared, the same
    /// frame count, and fit their backing data. Scheduled events use absolute frames; future
    /// events are retained, and an event whose frame has already passed is rejected and
    /// counted.
    ///
    /// # Errors
    ///
    /// The block is refused before any node runs when its shape is wrong. A successful call
    /// advances [`frame_position`](Self::frame_position) by the frame count.
    pub fn process(
        &mut self,
        inputs: InputBlock<'_>,
        outputs: OutputBlock<'_>,
        events: &[ScheduledEvent],
    ) -> Result<(), RenderError> {
        self.process_with_targets(inputs, outputs, events, &[])
    }

    /// Render one block with scheduled events and immediate parameter targets.
    ///
    /// Accepted targets become parameter events at the first frame of the block, before any
    /// scheduled event at that frame. A finite value outside the descriptor's range is
    /// delivered; the processor applies its own safety clamp. A target for an unknown node or
    /// parameter, or with a non-finite value, is rejected and counted in
    /// [`dropped_targets`](Self::dropped_targets).
    ///
    /// Scheduled events are ordered by absolute frame and arrival order. An event for a frame
    /// in the current block is applied there; a future event is retained. An event whose frame
    /// is before the current block start is late, and an event that would exceed the schedule
    /// capacity is rejected; both are counted in [`dropped_events`](Self::dropped_events).
    /// Unknown addresses and non-finite values are rejected the same way.
    ///
    /// Every node reserves capacity for all of its parameter targets and for every event the
    /// pending schedule can hold, so a full schedule and a target cannot displace each other.
    /// A zero-frame block applies no target or event and accepts no schedule change.
    ///
    /// # Errors
    ///
    /// The block is refused before any node runs when its shape is wrong. A successful call
    /// advances [`frame_position`](Self::frame_position) by the frame count.
    pub fn process_with_targets(
        &mut self,
        inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[ScheduledEvent],
        targets: &[ParameterTarget],
    ) -> Result<(), RenderError> {
        let frames = inputs.frames();
        if outputs.frames() != frames {
            return Err(RenderError::FramesMismatch {
                inputs: frames,
                outputs: outputs.frames(),
            });
        }
        if frames > self.plan.max_block_frames {
            return Err(RenderError::BlockTooLong {
                frames,
                max_frames: self.plan.max_block_frames,
            });
        }
        if inputs.channels() != self.plan.input_channels {
            return Err(RenderError::InputChannels {
                expected: self.plan.input_channels,
                got: inputs.channels(),
            });
        }
        if outputs.channels() != self.plan.output_channels {
            return Err(RenderError::OutputChannels {
                expected: self.plan.output_channels,
                got: outputs.channels(),
            });
        }
        if !inputs.is_valid() {
            return Err(RenderError::InvalidInputBlock);
        }
        if !outputs.is_valid() {
            return Err(RenderError::InvalidOutputBlock);
        }
        if frames == 0 {
            return Ok(());
        }

        let mut dropped_events = 0_u64;
        let mut dropped_targets = 0_u64;
        for target in targets {
            if !target.value().is_finite()
                || !has_parameter(self.plan.parameters(), target.node(), target.parameter())
            {
                dropped_targets = dropped_targets.saturating_add(1);
            }
        }
        for &event in events {
            if !event.value().is_finite()
                || !has_parameter(self.plan.parameters(), event.node(), event.parameter())
                || event.frame() < self.frame_position
                || self.pending.len() >= self.schedule_capacity
            {
                dropped_events = dropped_events.saturating_add(1);
                continue;
            }
            let sequence = self.next_sequence;
            self.next_sequence = self.next_sequence.saturating_add(1);
            self.pending.push(Reverse(PendingEvent { event, sequence }));
        }
        let block_end = self.frame_position.saturating_add(frames as u64);
        self.due.clear();
        while self
            .pending
            .peek()
            .is_some_and(|pending| pending.0.event.frame() < block_end)
        {
            let Some(Reverse(pending)) = self.pending.pop() else {
                break;
            };
            self.due.push(pending.event);
        }

        let frame_position = self.frame_position;
        let mut plan_dropped_targets = 0_u64;
        let mut plan_dropped_events = 0_u64;
        self.plan.render_block(
            inputs,
            frame_position,
            frames,
            targets,
            &self.due,
            None,
            &mut plan_dropped_targets,
            &mut plan_dropped_events,
        )?;
        if self.fade.is_some() {
            let active_parameters = self.plan.parameters();
            if let Some(retiring) = self.retiring.as_mut() {
                let mut ignored_targets = 0_u64;
                let mut ignored_events = 0_u64;
                retiring.render_block(
                    inputs,
                    frame_position,
                    frames,
                    targets,
                    &self.due,
                    Some(active_parameters),
                    &mut ignored_targets,
                    &mut ignored_events,
                )?;
            }
        }

        self.due.clear();

        let fade = self.fade;
        for channel in 0..self.plan.output_channels {
            let Some(active) = self.plan.output_slice(channel, frames) else {
                return Err(RenderError::InvalidGraph);
            };
            let Some(destination) = outputs.channel_mut(channel) else {
                return Err(RenderError::InvalidOutputBlock);
            };
            if let Some(fade) = fade {
                let Some(retiring) = self
                    .retiring
                    .as_ref()
                    .and_then(|plan| plan.output_slice(channel, frames))
                else {
                    return Err(RenderError::InvalidGraph);
                };
                let total = fade.total.max(1) as f64;
                for (index, sample) in destination.iter_mut().enumerate() {
                    let mix = ((fade.elapsed + index) as f64 / total).clamp(0.0, 1.0);
                    *sample = active[index] * mix + retiring[index] * (1.0 - mix);
                }
            } else {
                destination.copy_from_slice(active);
            }
        }
        if let Some(fade) = &mut self.fade {
            fade.elapsed = fade.elapsed.saturating_add(frames);
            if fade.elapsed >= fade.total {
                self.retired = self.retiring.take();
                self.fade = None;
            }
        }

        self.frame_position = self.frame_position.saturating_add(frames as u64);
        self.dropped_events = self
            .dropped_events
            .saturating_add(dropped_events)
            .saturating_add(plan_dropped_events);
        self.dropped_targets = self
            .dropped_targets
            .saturating_add(dropped_targets)
            .saturating_add(plan_dropped_targets);
        Ok(())
    }
}

/// Whether the built graph declares `node` and `parameter`.
pub(crate) fn has_parameter(parameters: &[ParameterInfo], node: NodeKey, parameter: ParameterId) -> bool {
    parameters
        .binary_search_by_key(&(node, parameter), |info| (info.node, info.descriptor.id))
        .is_ok()
}
