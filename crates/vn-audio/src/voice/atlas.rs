//! The voice atlas and event mapping: assigning a note to a voice, the prepared note-on/off
//! and gate events, and the readback handles the control side uses while the graph runs.

use crate::envelope::GATE as ENVELOPE_GATE;
use crate::event::{NodeKey, ParameterId, ScheduledEvent};
use crate::lfo::RESET as LFO_RESET;
use crate::modulation::{
    AFTERTOUCH as SIGNAL_AFTERTOUCH, GATE as SIGNAL_GATE, MOD_WHEEL as SIGNAL_MOD_WHEEL, NOTE as SIGNAL_NOTE,
    PERFORMANCE_MOD_WHEEL, PERFORMANCE_PITCH_WHEEL, PITCH_BEND as SIGNAL_PITCH_BEND,
    PITCH_WHEEL as SIGNAL_PITCH_WHEEL, TIMBRE as SIGNAL_TIMBRE, VELOCITY as SIGNAL_VELOCITY,
};
use crate::osc::FREQUENCY as OSCILLATOR_FREQUENCY;
use crate::poly::{VoiceAssignment, VoiceRelease, note_to_hz};

use super::builder::*;
use super::templates::*;
use super::*;

/// The stable node addresses for every voice, plus the shared mixer and DC blocker.
#[derive(Debug, Clone)]
pub struct VoiceAtlas {
    pub(crate) voices: Vec<VoiceNodes>,
    pub(crate) mixer: NodeKey,
    pub(crate) dc: NodeKey,
    pub(crate) shared_lfos: Vec<NodeKey>,
    pub(crate) step_sequencer: Option<NodeKey>,
    pub(crate) master_filter: Option<NodeKey>,
    pub(crate) output_clip: Option<NodeKey>,
    pub(crate) arpeggiator: Option<NodeKey>,
    pub(crate) effects: Option<MasterEffectsKeys>,
    pub(crate) shared_matrix: Option<NodeKey>,
    pub(crate) shared_performance: Option<NodeKey>,
}

impl VoiceAtlas {
    /// How many voices the graph holds.
    #[must_use]
    pub fn voice_count(&self) -> usize {
        self.voices.len()
    }

    /// One voice's node addresses.
    #[must_use]
    pub fn voice(&self, index: usize) -> Option<VoiceNodes> {
        self.voices.get(index).copied()
    }

    /// The shared mixer's stable key.
    #[must_use]
    pub const fn mixer(&self) -> NodeKey {
        self.mixer
    }

    /// The shared DC blocker's stable key.
    #[must_use]
    pub const fn dc(&self) -> NodeKey {
        self.dc
    }

    /// The first shared LFO's stable key, when the builder enabled one.
    #[must_use]
    pub fn shared_lfo(&self) -> Option<NodeKey> {
        self.shared_lfos.first().copied()
    }

    /// Every shared LFO's stable key, in builder order.
    #[must_use]
    pub fn shared_lfos(&self) -> &[NodeKey] {
        &self.shared_lfos
    }

    /// How many shared LFOs the graph carries.
    #[must_use]
    pub fn shared_lfo_count(&self) -> usize {
        self.shared_lfos.len()
    }

    /// The optional shared modulation matrix's stable key.
    #[must_use]
    pub const fn shared_matrix(&self) -> Option<NodeKey> {
        self.shared_matrix
    }

    /// The optional shared performance source's stable key.
    #[must_use]
    pub const fn shared_performance(&self) -> Option<NodeKey> {
        self.shared_performance
    }

    /// The optional master filter's stable key.
    #[must_use]
    pub const fn master_filter(&self) -> Option<NodeKey> {
        self.master_filter
    }

    /// The optional Helm-style master hard clip's stable key.
    ///
    /// The builder adds it by default at the end of the shared chain; it sits after the master
    /// filter when one is enabled.
    #[must_use]
    pub const fn output_clip(&self) -> Option<NodeKey> {
        self.output_clip
    }

    /// The optional audio-rate arpeggiator node's stable key.
    #[must_use]
    pub const fn arpeggiator(&self) -> Option<NodeKey> {
        self.arpeggiator
    }

    /// The optional master effects chain's stable keys.
    #[must_use]
    pub const fn effects(&self) -> Option<MasterEffectsKeys> {
        self.effects
    }

    /// The optional shared step sequencer's stable key.
    #[must_use]
    pub const fn step_sequencer(&self) -> Option<NodeKey> {
        self.step_sequencer
    }

    /// The events that start one note on the assigned voice.
    ///
    /// A retrigger emits a gate-off and gate-on pair at the same frame; the engine preserves
    /// arrival order, so an already-open envelope restarts its attack. A legato assignment has
    /// `retrigger` false and only sends gate-on, leaving the envelope in its current stage and
    /// leaving the per-voice LFO where it is. The voice signal's aftertouch starts at the
    /// pressed velocity (Helm's fallback for keyboard without aftertouch).
    #[must_use]
    pub fn note_on(&self, assignment: VoiceAssignment, frame: u64) -> VoiceEvents {
        let mut events = VoiceEvents::new();
        let Some(voice) = self.voices.get(assignment.voice).copied() else {
            return events;
        };
        push_note_on_events(&voice, &assignment, frame, &mut events);
        events
    }

    /// The events that release one note, or nothing when sustain deferred the release.
    #[must_use]
    pub fn note_off(&self, release: VoiceRelease, frame: u64) -> VoiceEvents {
        if release.deferred {
            return VoiceEvents::new();
        }
        self.gate_off(release.voice, frame)
    }

    /// Set one voice's aftertouch, when the template carries a `VoiceSignal`.
    ///
    /// The value is clamped to `0..=1`; a non-finite value is ignored. The page's keyboard and
    /// the MIDI/MPE router both use this hook.
    #[must_use]
    pub fn aftertouch(&self, voice: usize, value: f64, frame: u64) -> VoiceEvents {
        let mut events = VoiceEvents::new();
        if !value.is_finite() {
            return events;
        }
        let Some(node) = self.voices.get(voice).copied() else {
            return events;
        };
        if let Some(signal) = node.signal {
            events.push(ScheduledEvent::new(
                signal,
                SIGNAL_AFTERTOUCH,
                frame,
                value.clamp(0.0, 1.0),
            ));
        }
        events
    }

    /// Set one voice's pitch bend in semitones, when the template carries a `VoiceSignal`.
    ///
    /// The value is clamped to `-48..=48` semitones and becomes the `VoiceSignal`'s
    /// normalized pitch-bend channel. The default voice feeds that channel into its
    /// oscillator's frequency modulation input. A non-finite value is ignored.
    #[must_use]
    pub fn pitch_bend(&self, voice: usize, semitones: f64, frame: u64) -> VoiceEvents {
        let mut events = VoiceEvents::new();
        if !semitones.is_finite() {
            return events;
        }
        let Some(node) = self.voices.get(voice).copied() else {
            return events;
        };
        if let Some(signal) = node.signal {
            events.push(ScheduledEvent::new(
                signal,
                SIGNAL_PITCH_BEND,
                frame,
                semitones.clamp(-48.0, 48.0),
            ));
        }
        events
    }

    /// Set one voice's mod wheel, when the template carries a `VoiceSignal`.
    ///
    /// The value is clamped to `0..=1`; a non-finite value is ignored. This is the matrix
    /// source rather than a performance gesture.
    #[must_use]
    pub fn mod_wheel(&self, voice: usize, value: f64, frame: u64) -> VoiceEvents {
        let mut events = VoiceEvents::new();
        if !value.is_finite() {
            return events;
        }
        let Some(node) = self.voices.get(voice).copied() else {
            return events;
        };
        if let Some(signal) = node.signal {
            events.push(ScheduledEvent::new(
                signal,
                SIGNAL_MOD_WHEEL,
                frame,
                value.clamp(0.0, 1.0),
            ));
        }
        events
    }

    /// Set one voice's MPE timbre (CC 74), when the template carries a `VoiceSignal`.
    ///
    /// The value is clamped to `0..=1`; a non-finite value is ignored. It reaches the voice's
    /// separate timbre source channel, so a route from `timbre` follows the note it belongs to
    /// instead of conflating timbre with aftertouch.
    #[must_use]
    pub fn timbre(&self, voice: usize, value: f64, frame: u64) -> VoiceEvents {
        let mut events = VoiceEvents::new();
        if !value.is_finite() {
            return events;
        }
        let Some(node) = self.voices.get(voice).copied() else {
            return events;
        };
        if let Some(signal) = node.signal {
            events.push(ScheduledEvent::new(
                signal,
                SIGNAL_TIMBRE,
                frame,
                value.clamp(0.0, 1.0),
            ));
        }
        events
    }

    /// Set one voice's raw pitch wheel, when the template carries a `VoiceSignal`.
    ///
    /// The value is normalized to `-1..=1`, independent of the selected performance bend
    /// range. The separate [`Self::pitch_bend`] method carries the scaled performance bend.
    #[must_use]
    pub fn pitch_wheel(&self, voice: usize, value: f64, frame: u64) -> VoiceEvents {
        let mut events = VoiceEvents::new();
        if !value.is_finite() {
            return events;
        }
        let Some(node) = self.voices.get(voice).copied() else {
            return events;
        };
        if let Some(signal) = node.signal {
            events.push(ScheduledEvent::new(
                signal,
                SIGNAL_PITCH_WHEEL,
                frame,
                value.clamp(-1.0, 1.0),
            ));
        }
        events
    }

    /// Set the shared mod wheel at `frame`, for shared-matrix routes.
    ///
    /// This targets the shared performance source, not a voice signal. It returns no events
    /// when the graph has no shared routes or the value is not finite.
    #[must_use]
    pub fn shared_mod_wheel(&self, value: f64, frame: u64) -> VoiceEvents {
        let mut events = VoiceEvents::new();
        if !value.is_finite() {
            return events;
        }
        if let Some(node) = self.shared_performance {
            events.push(ScheduledEvent::new(
                node,
                PERFORMANCE_MOD_WHEEL,
                frame,
                value.clamp(0.0, 1.0),
            ));
        }
        events
    }

    /// Set the shared raw pitch wheel at `frame`, for shared-matrix routes.
    ///
    /// This targets the shared performance source, not a voice signal. It returns no events
    /// when the graph has no shared routes or the value is not finite.
    #[must_use]
    pub fn shared_pitch_wheel(&self, value: f64, frame: u64) -> VoiceEvents {
        let mut events = VoiceEvents::new();
        if !value.is_finite() {
            return events;
        }
        if let Some(node) = self.shared_performance {
            events.push(ScheduledEvent::new(
                node,
                PERFORMANCE_PITCH_WHEEL,
                frame,
                value.clamp(-1.0, 1.0),
            ));
        }
        events
    }

    /// Close one voice's gates at `frame`, regardless of the allocator's pedal state.
    ///
    /// This is the event pair for a voice that
    /// [`VoiceAllocator::set_sustain`](crate::VoiceAllocator::set_sustain) released, or for an
    /// explicit panic.
    #[must_use]
    pub fn gate_off(&self, voice: usize, frame: u64) -> VoiceEvents {
        let mut events = VoiceEvents::new();
        let Some(node) = self.voices.get(voice).copied() else {
            return events;
        };
        push_gate_off_events(&node, frame, &mut events);
        events
    }
}

/// Append the scheduled events for one note-on on `voice`.
///
/// This is shared by [`VoiceAtlas`] and the audio-rate arpeggiator so a voice started by either
/// path receives exactly the same frequency, gate, aftertouch, velocity and per-voice LFO
/// events.
pub(crate) fn push_note_on_events(
    voice: &VoiceNodes,
    assignment: &VoiceAssignment,
    frame: u64,
    events: &mut VoiceEvents,
) {
    events.push(ScheduledEvent::new(
        voice.oscillator,
        OSCILLATOR_FREQUENCY,
        frame,
        note_to_hz(f64::from(assignment.note)),
    ));
    if assignment.retrigger {
        events.push(ScheduledEvent::new(voice.envelope, ENVELOPE_GATE, frame, 0.0));
    }
    events.push(ScheduledEvent::new(voice.envelope, ENVELOPE_GATE, frame, 1.0));
    if let Some(filter_envelope) = voice.filter_envelope {
        if assignment.retrigger {
            events.push(ScheduledEvent::new(filter_envelope, ENVELOPE_GATE, frame, 0.0));
        }
        events.push(ScheduledEvent::new(filter_envelope, ENVELOPE_GATE, frame, 1.0));
    }
    if let Some(mod_envelope) = voice.mod_envelope {
        if assignment.retrigger {
            events.push(ScheduledEvent::new(mod_envelope, ENVELOPE_GATE, frame, 0.0));
        }
        events.push(ScheduledEvent::new(mod_envelope, ENVELOPE_GATE, frame, 1.0));
    }
    if let Some(poly_lfo) = voice.poly_lfo
        && !assignment.legato
    {
        events.push(ScheduledEvent::new(poly_lfo, LFO_RESET, frame, 1.0));
    }
    if let Some(signal) = voice.signal {
        events.push(ScheduledEvent::new(
            signal,
            SIGNAL_NOTE,
            frame,
            f64::from(assignment.note),
        ));
        events.push(ScheduledEvent::new(
            signal,
            SIGNAL_VELOCITY,
            frame,
            assignment.velocity,
        ));
        // Helm uses the pressed velocity as the aftertouch value until a real pressure message
        // arrives, so keyboards without aftertouch still drive the source.
        events.push(ScheduledEvent::new(
            signal,
            SIGNAL_AFTERTOUCH,
            frame,
            assignment.velocity,
        ));
        if assignment.retrigger {
            events.push(ScheduledEvent::new(signal, SIGNAL_GATE, frame, 0.0));
        }
        events.push(ScheduledEvent::new(signal, SIGNAL_GATE, frame, 1.0));
    }
}

/// Append the scheduled gate-off events for one voice.
pub(crate) fn push_gate_off_events(voice: &VoiceNodes, frame: u64, events: &mut VoiceEvents) {
    events.push(ScheduledEvent::new(voice.envelope, ENVELOPE_GATE, frame, 0.0));
    if let Some(filter_envelope) = voice.filter_envelope {
        events.push(ScheduledEvent::new(filter_envelope, ENVELOPE_GATE, frame, 0.0));
    }
    if let Some(mod_envelope) = voice.mod_envelope {
        events.push(ScheduledEvent::new(mod_envelope, ENVELOPE_GATE, frame, 0.0));
    }
    if let Some(signal) = voice.signal {
        events.push(ScheduledEvent::new(signal, SIGNAL_GATE, frame, 0.0));
    }
}

/// A fixed-size batch of scheduled events produced by one note transition.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceEvents {
    events: [ScheduledEvent; MAX_VOICE_EVENTS],
    len: usize,
}

impl VoiceEvents {
    pub(crate) fn new() -> Self {
        Self {
            events: [ScheduledEvent::new(NodeKey::new(0), ParameterId::new(0), 0, 0.0); MAX_VOICE_EVENTS],
            len: 0,
        }
    }

    pub(crate) fn push(&mut self, event: ScheduledEvent) {
        if let Some(slot) = self.events.get_mut(self.len) {
            *slot = event;
            self.len += 1;
        }
    }

    /// The events in the order they must be submitted.
    #[must_use]
    pub fn as_slice(&self) -> &[ScheduledEvent] {
        &self.events[..self.len]
    }

    /// How many events the batch holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the batch holds no events.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}
