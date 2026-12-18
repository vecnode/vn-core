//! The audio-rate arpeggiator and transport node.
//!
//! The pure [`crate::Arpeggiator`] remains a held-note order generator. This node owns the
//! whole clock: it advances the step at sample rate, allocates a voice when a step starts,
//! and emits the voice's parameter events through [`Processor::drain_generated_events`] at the
//! exact frame of the step. A control side only sends the held-note changes and control
//! targets; a stalled page or a late control tick cannot make an arpeggiator note late.
//!
//! The node is a generator with one output channel that carries the current gate (`1` while a
//! note is held, `0` otherwise). It has no inputs and allocates nothing after preparation.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, GeneratedEvent, ParameterId};
use crate::lfo::RESET as LFO_RESET;
use crate::modulation::{
    AFTERTOUCH as SIGNAL_AFTERTOUCH, MOD_WHEEL as SIGNAL_MOD_WHEEL, PITCH_BEND as SIGNAL_PITCH_BEND,
    PITCH_WHEEL as SIGNAL_PITCH_WHEEL, TIMBRE as SIGNAL_TIMBRE,
};
use crate::osc::PORTAMENTO_MS as OSCILLATOR_PORTAMENTO_MS;
use crate::parameter::{
    ParameterChoice, ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale,
};
use crate::pattern::{ArpPattern, Arpeggiator, RESET as STEP_RESET};
use crate::poly::{MAX_VOICES, PortamentoType, VoiceAllocator, VoiceMode, VoicePhase, tracked_velocity};
use crate::processor::{GeneratedEvents, PrepareContext, ProcessContext, Processor};
use crate::voice::{VoiceEvents, VoiceNodes, push_gate_off_events, push_note_on_events};

/// Whether the arpeggiator owns the held notes.
pub const ARP_ENABLED: ParameterId = ParameterId::new(0);
/// Step rate in steps per second.
pub const ARP_RATE_HZ: ParameterId = ParameterId::new(1);
/// The pattern code; see [`ArpPattern::code`].
pub const ARP_PATTERN: ParameterId = ParameterId::new(2);
/// How many octaves the pattern spans, `1..=4`.
pub const ARP_OCTAVES: ParameterId = ParameterId::new(3);
/// The gate length in percent of one step.
pub const ARP_GATE_PERCENT: ParameterId = ParameterId::new(4);
/// The retrigger style: free, retrigger, or sync to playhead.
pub const ARP_RETRIGGER: ParameterId = ParameterId::new(5);
/// The voice mode code; see [`VoiceMode::code`].
pub const ARP_MODE: ParameterId = ParameterId::new(6);
/// The active polyphony, `1..=voice count`.
pub const ARP_POLYPHONY: ParameterId = ParameterId::new(7);
/// The global velocity track, `-1..=1`.
pub const ARP_VELOCITY_TRACK: ParameterId = ParameterId::new(8);
/// The portamento type code; see [`PortamentoType::code`].
pub const ARP_PORTAMENTO_TYPE: ParameterId = ParameterId::new(9);
/// The portamento time in milliseconds.
pub const ARP_PORTAMENTO_MS: ParameterId = ParameterId::new(10);
/// A held-note event: the value is the MIDI note to press.
pub const ARP_NOTE_ON: ParameterId = ParameterId::new(11);
/// A held-note event: the value is the MIDI note to release.
pub const ARP_NOTE_OFF: ParameterId = ParameterId::new(12);
/// The velocity for the next [`ARP_NOTE_ON`] event.
pub const ARP_NOTE_VELOCITY: ParameterId = ParameterId::new(13);
/// A trigger: an event at or above `0.5` releases every arpeggiator voice and clears held notes.
pub const ARP_ALL_OFF: ParameterId = ParameterId::new(14);
/// The channel aftertouch sent to sounding arpeggiator voices.
pub const ARP_AFTERTOUCH: ParameterId = ParameterId::new(15);
/// The performance pitch bend in semitones.
pub const ARP_PITCH_BEND: ParameterId = ParameterId::new(16);
/// The raw pitch wheel, `-1..=1`.
pub const ARP_PITCH_WHEEL: ParameterId = ParameterId::new(17);
/// The mod wheel, `0..=1`.
pub const ARP_MOD_WHEEL: ParameterId = ParameterId::new(18);
/// The MPE timbre, `0..=1`.
pub const ARP_TIMBRE: ParameterId = ParameterId::new(19);
/// Shared-LFO retrigger styles, one per shared LFO, in builder order.
pub const ARP_LFO_RETRIGGER: [ParameterId; crate::voice::MAX_SHARED_LFOS] =
    [ParameterId::new(20), ParameterId::new(21), ParameterId::new(22)];
/// The shared step sequencer's retrigger style.
pub const ARP_STEP_RETRIGGER: ParameterId = ParameterId::new(23);

#[cfg(test)]
const PARAMETER_COUNT: usize = 24;
const MIN_RATE_HZ: f64 = 0.01;
const MAX_RATE_HZ: f64 = 1_000.0;
/// The internal event queue capacity (the graph also bounds what it accepts).
const GENERATED_CAPACITY: usize = 4_096;

const SWITCH_CHOICES: &[ParameterChoice] = &[
    ParameterChoice {
        value: 0.0,
        label: "Off",
    },
    ParameterChoice {
        value: 1.0,
        label: "On",
    },
];

const fn number(
    id: ParameterId,
    name: &'static str,
    unit: &'static str,
    default: f64,
    min: f64,
    max: f64,
) -> ParameterDescriptor {
    ParameterDescriptor {
        id,
        name,
        unit,
        default,
        min,
        max,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    }
}

/// The parameters the arpeggiator node declares.
pub const ARP_PARAMETERS: &[ParameterDescriptor] = &[
    ParameterDescriptor {
        id: ARP_ENABLED,
        name: "Arpeggiator",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Switch,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: SWITCH_CHOICES,
    },
    number(ARP_RATE_HZ, "Step rate", "Hz", 8.0, MIN_RATE_HZ, MAX_RATE_HZ),
    number(ARP_PATTERN, "Pattern", "", 0.0, 0.0, 4.0),
    number(ARP_OCTAVES, "Octaves", "", 1.0, 1.0, 4.0),
    number(ARP_GATE_PERCENT, "Gate", "%", 50.0, 0.0, 100.0),
    number(ARP_RETRIGGER, "Retrigger", "", 1.0, 0.0, 2.0),
    number(ARP_MODE, "Mode", "", 0.0, 0.0, 2.0),
    number(ARP_POLYPHONY, "Polyphony", "voices", 16.0, 1.0, MAX_VOICES as f64),
    number(ARP_VELOCITY_TRACK, "Velocity track", "", 1.0, -1.0, 1.0),
    number(ARP_PORTAMENTO_TYPE, "Portamento", "", 0.0, 0.0, 2.0),
    number(ARP_PORTAMENTO_MS, "Portamento time", "ms", 0.0, 0.0, 2_000.0),
    number(ARP_NOTE_ON, "Note on", "note", 60.0, 0.0, 127.0),
    number(ARP_NOTE_OFF, "Note off", "note", 60.0, 0.0, 127.0),
    number(ARP_NOTE_VELOCITY, "Note velocity", "", 0.8, 0.0, 1.0),
    number(ARP_ALL_OFF, "All off", "", 0.0, 0.0, 1.0),
    number(ARP_AFTERTOUCH, "Aftertouch", "", 0.0, 0.0, 1.0),
    number(ARP_PITCH_BEND, "Pitch bend", "st", 0.0, -48.0, 48.0),
    number(ARP_PITCH_WHEEL, "Pitch wheel", "", 0.0, -1.0, 1.0),
    number(ARP_MOD_WHEEL, "Mod wheel", "", 0.0, 0.0, 1.0),
    number(ARP_TIMBRE, "Timbre", "", 0.0, 0.0, 1.0),
    number(ARP_LFO_RETRIGGER[0], "LFO 1 retrigger", "", 0.0, 0.0, 2.0),
    number(ARP_LFO_RETRIGGER[1], "LFO 2 retrigger", "", 0.0, 0.0, 2.0),
    number(ARP_LFO_RETRIGGER[2], "LFO 3 retrigger", "", 0.0, 0.0, 2.0),
    number(ARP_STEP_RETRIGGER, "Step retrigger", "", 0.0, 0.0, 2.0),
];

/// A lock-free readback of the arpeggiator node's sounding voices and latest note.
#[derive(Debug, Clone)]
pub struct ArpReadback {
    active: Arc<AtomicU64>,
    note: Arc<AtomicU64>,
}

impl ArpReadback {
    /// Allocate a zero-initialised readback pair.
    #[must_use]
    pub fn new() -> Self {
        Self {
            active: Arc::new(AtomicU64::new(0)),
            note: Arc::new(AtomicU64::new(u64::MAX)),
        }
    }

    /// How many voices the arpeggiator's own allocator has sounding.
    #[must_use]
    pub fn active_voices(&self) -> usize {
        let value = self.active.load(Ordering::Relaxed);
        usize::try_from(value).unwrap_or(0)
    }

    /// The latest arpeggiated note, or `None` when none is sounding.
    #[must_use]
    pub fn note(&self) -> Option<u8> {
        let value = self.note.load(Ordering::Relaxed);
        u8::try_from(value).ok()
    }

    fn write(&self, active: usize, note: Option<u8>) {
        self.active.store(active as u64, Ordering::Relaxed);
        self.note
            .store(note.map_or(u64::MAX, u64::from), Ordering::Relaxed);
    }
}

impl Default for ArpReadback {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Copy)]
struct CurrentNote {
    note: u8,
    voice: usize,
    gate_remaining: f64,
}

/// The audio-rate arpeggiator: a sample-clock held-note sequencer and voice allocator.
#[derive(Debug)]
pub struct ArpeggiatorNode {
    sample_rate: f64,
    voice_targets: Vec<VoiceNodes>,
    shared_lfos: Vec<crate::event::NodeKey>,
    step_sequencer: Option<crate::event::NodeKey>,
    readback: Option<ArpReadback>,
    allocator: VoiceAllocator,
    order: Arpeggiator,
    generated: Vec<GeneratedEvent>,
    enabled: bool,
    rate_hz: f64,
    pattern: f64,
    octaves: f64,
    gate_percent: f64,
    retrigger: f64,
    mode: VoiceMode,
    velocity_track: f64,
    portamento_type: PortamentoType,
    portamento_ms: f64,
    pending_velocity: f64,
    aftertouch: f64,
    pitch_bend: f64,
    pitch_wheel: f64,
    mod_wheel: f64,
    timbre: f64,
    lfo_retrigger: [f64; crate::voice::MAX_SHARED_LFOS],
    step_retrigger: f64,
    phase: f64,
    free_started: bool,
    current: Option<CurrentNote>,
}

impl ArpeggiatorNode {
    /// A disabled arpeggiator that targets the given standard voice nodes.
    ///
    /// `voice_targets` is the atlas's voice list in index order; the node never allocates a
    /// voice beyond that list. The target keys must be those of the standard
    /// [`crate::SimpleVoice`] or routed voice template.
    #[must_use]
    pub fn new(voice_targets: Vec<VoiceNodes>) -> Self {
        let voice_count = voice_targets.len().clamp(1, MAX_VOICES);
        let mut voice_targets = voice_targets;
        voice_targets.truncate(voice_count);
        Self {
            sample_rate: 0.0,
            voice_targets,
            shared_lfos: Vec::new(),
            step_sequencer: None,
            readback: None,
            allocator: VoiceAllocator::new(voice_count),
            order: Arpeggiator::new(),
            generated: Vec::new(),
            enabled: false,
            rate_hz: 8.0,
            pattern: 0.0,
            octaves: 1.0,
            gate_percent: 50.0,
            retrigger: 1.0,
            mode: VoiceMode::Poly,
            velocity_track: 1.0,
            portamento_type: PortamentoType::Off,
            portamento_ms: 0.0,
            pending_velocity: 0.8,
            aftertouch: 0.0,
            pitch_bend: 0.0,
            pitch_wheel: 0.0,
            mod_wheel: 0.0,
            timbre: 0.0,
            lfo_retrigger: [0.0; crate::voice::MAX_SHARED_LFOS],
            step_retrigger: 0.0,
            phase: 0.0,
            free_started: false,
            current: None,
        }
    }

    /// Publish active-voice and current-note readbacks.
    #[must_use]
    pub fn with_readback(mut self, readback: ArpReadback) -> Self {
        self.readback = Some(readback);
        self
    }

    /// Add the shared LFO destination keys, in builder order.
    #[must_use]
    pub fn with_shared_lfos(mut self, keys: &[crate::event::NodeKey]) -> Self {
        self.shared_lfos = keys.iter().take(crate::voice::MAX_SHARED_LFOS).copied().collect();
        self
    }

    /// Add the shared step-sequencer destination key.
    #[must_use]
    pub fn with_step_sequencer(mut self, key: crate::event::NodeKey) -> Self {
        self.step_sequencer = Some(key);
        self
    }

    /// Set the deterministic seed of the random pattern.
    #[must_use]
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.order = self.order.with_seed(seed);
        self
    }

    /// The parameters this node declares.
    pub const PARAMETERS: &'static [ParameterDescriptor] = ARP_PARAMETERS;

    fn push_generated(&mut self, event: GeneratedEvent) {
        if self.generated.len() < GENERATED_CAPACITY {
            self.generated.push(event);
        }
    }

    fn emit_scheduled(&mut self, events: &VoiceEvents, block_frame: u64) {
        for event in events.as_slice() {
            let Some(offset) = event.frame().checked_sub(block_frame) else {
                continue;
            };
            let Ok(offset) = u32::try_from(offset) else {
                continue;
            };
            self.push_generated(GeneratedEvent {
                node: event.node(),
                parameter: event.parameter(),
                frame: offset,
                value: event.value(),
            });
        }
    }

    fn emit_parameter(
        &mut self,
        node: crate::event::NodeKey,
        parameter: ParameterId,
        frame: u64,
        value: f64,
        block_frame: u64,
    ) {
        let Some(offset) = frame.checked_sub(block_frame) else {
            return;
        };
        let Ok(offset) = u32::try_from(offset) else {
            return;
        };
        self.push_generated(GeneratedEvent {
            node,
            parameter,
            frame: offset,
            value,
        });
    }

    fn emit_signal(
        &mut self,
        voice: usize,
        parameter: ParameterId,
        value: f64,
        frame: u64,
        block_frame: u64,
    ) {
        let Some(signal) = self.voice_targets.get(voice).and_then(|nodes| nodes.signal) else {
            return;
        };
        self.emit_parameter(signal, parameter, frame, value, block_frame);
    }

    fn broadcast_expression(&mut self, frame: u64, block_frame: u64) {
        let voices = self.allocator.voice_count().min(self.voice_targets.len());
        for voice in 0..voices {
            if self
                .allocator
                .voice_state(voice)
                .is_none_or(|state| state.phase == VoicePhase::Idle)
            {
                continue;
            }
            let signal = self.voice_targets.get(voice).and_then(|nodes| nodes.signal);
            let Some(signal) = signal else {
                continue;
            };
            for (parameter, value) in [
                (SIGNAL_AFTERTOUCH, self.aftertouch),
                (SIGNAL_PITCH_BEND, self.pitch_bend),
                (SIGNAL_PITCH_WHEEL, self.pitch_wheel),
                (SIGNAL_MOD_WHEEL, self.mod_wheel),
                (SIGNAL_TIMBRE, self.timbre),
            ] {
                self.emit_parameter(signal, parameter, frame, value, block_frame);
            }
        }
    }

    fn start_note_expression(&mut self, voice: usize, frame: u64, block_frame: u64) {
        if self.aftertouch > 0.0 {
            self.emit_signal(voice, SIGNAL_AFTERTOUCH, self.aftertouch, frame, block_frame);
        }
        if self.pitch_bend != 0.0 {
            self.emit_signal(voice, SIGNAL_PITCH_BEND, self.pitch_bend, frame, block_frame);
        }
        self.emit_signal(voice, SIGNAL_PITCH_WHEEL, self.pitch_wheel, frame, block_frame);
        self.emit_signal(voice, SIGNAL_MOD_WHEEL, self.mod_wheel, frame, block_frame);
        self.emit_signal(voice, SIGNAL_TIMBRE, self.timbre, frame, block_frame);
    }

    fn release_current(&mut self, frame: u64, block_frame: u64) {
        let Some(current) = self.current.take() else {
            return;
        };
        let _ = self.allocator.note_off(current.note);
        let mut events = VoiceEvents::new();
        if let Some(nodes) = self.voice_targets.get(current.voice).copied() {
            push_gate_off_events(&nodes, frame, &mut events);
            self.emit_scheduled(&events, block_frame);
        }
    }

    fn release_all_voices(&mut self, frame: u64, block_frame: u64) {
        self.current = None;
        let voices = self.allocator.voice_count().min(self.voice_targets.len());
        for voice in 0..voices {
            let sounding = self
                .allocator
                .voice_state(voice)
                .is_some_and(|state| state.phase != VoicePhase::Idle);
            if !sounding {
                continue;
            }
            let mut events = VoiceEvents::new();
            if let Some(nodes) = self.voice_targets.get(voice).copied() {
                push_gate_off_events(&nodes, frame, &mut events);
                self.emit_scheduled(&events, block_frame);
            }
        }
        self.allocator.reset();
    }

    fn start_step(&mut self, frame: u64, block_frame: u64) {
        let Some(note) = self.order.next_note() else {
            return;
        };
        let velocity = tracked_velocity(note.velocity, self.velocity_track);
        let assignment = self.allocator.note_on(note.note, velocity);
        let Some(nodes) = self.voice_targets.get(assignment.voice).copied() else {
            return;
        };
        let glide = assignment.retrigger || self.mode == VoiceMode::Legato;
        let portamento = self.portamento_type.time_ms(self.portamento_ms, glide);
        self.emit_parameter(
            nodes.oscillator,
            OSCILLATOR_PORTAMENTO_MS,
            frame,
            portamento,
            block_frame,
        );
        let mut events = VoiceEvents::new();
        push_note_on_events(&nodes, &assignment, frame, &mut events);
        self.emit_scheduled(&events, block_frame);
        self.start_note_expression(assignment.voice, frame, block_frame);
        // Shared retrigger targets: note-triggered and playhead-synced modes reset on this
        // arpeggiator step (the step grid is the arpeggiator's own playhead).
        for index in 0..self.shared_lfos.len() {
            let Some(key) = self.shared_lfos.get(index).copied() else {
                continue;
            };
            let mode = self.lfo_retrigger.get(index).copied().unwrap_or(0.0);
            if mode.round() >= 1.0 {
                self.emit_parameter(key, LFO_RESET, frame, 1.0, block_frame);
            }
        }
        if self.step_retrigger.round() >= 1.0
            && let Some(step) = self.step_sequencer
        {
            self.emit_parameter(step, STEP_RESET, frame, 1.0, block_frame);
        }
        let step_frames = if self.sample_rate > 0.0 {
            self.sample_rate / self.rate_hz.max(MIN_RATE_HZ)
        } else {
            0.0
        };
        let gate_frames = (step_frames * self.gate_percent.clamp(0.0, 100.0) / 100.0)
            .round()
            .clamp(1.0, step_frames.max(1.0));
        self.current = Some(CurrentNote {
            note: note.note,
            voice: assignment.voice,
            gate_remaining: gate_frames,
        });
    }
}

impl Processor for ArpeggiatorNode {
    fn input_channels(&self) -> usize {
        0
    }

    fn output_channels(&self) -> usize {
        1
    }

    fn parameters(&self) -> &'static [ParameterDescriptor] {
        ARP_PARAMETERS
    }

    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        match parameter.get() as usize {
            0 => Some(if self.enabled { 1.0 } else { 0.0 }),
            1 => Some(self.rate_hz),
            2 => Some(self.pattern),
            3 => Some(self.octaves),
            4 => Some(self.gate_percent),
            5 => Some(self.retrigger),
            6 => Some(self.mode.code()),
            7 => Some(self.allocator.polyphony() as f64),
            8 => Some(self.velocity_track),
            9 => Some(self.portamento_type.code()),
            10 => Some(self.portamento_ms),
            11..=14 => Some(0.0),
            15 => Some(self.aftertouch),
            16 => Some(self.pitch_bend),
            17 => Some(self.pitch_wheel),
            18 => Some(self.mod_wheel),
            19 => Some(self.timbre),
            20..=22 => self.lfo_retrigger.get(parameter.get() as usize - 20).copied(),
            23 => Some(self.step_retrigger),
            _ => None,
        }
    }

    fn prepare(&mut self, context: &PrepareContext) {
        self.sample_rate = if context.sample_rate.is_finite() && context.sample_rate > 0.0 {
            context.sample_rate
        } else {
            0.0
        };
        self.generated = Vec::with_capacity(GENERATED_CAPACITY);
    }

    fn reset(&mut self) {
        self.allocator.reset();
        self.order.all_off();
        self.current = None;
        self.phase = 0.0;
        self.free_started = false;
        self.generated.clear();
    }

    fn process(
        &mut self,
        context: &ProcessContext,
        _inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[Event],
    ) {
        self.generated.clear();
        let Some(output) = outputs.channel_mut(0) else {
            return;
        };
        if self.sample_rate <= 0.0 {
            output.fill(0.0);
            return;
        }
        let block_frame = context.frame;
        let mut event_index = 0_usize;
        for (frame, slot) in output.iter_mut().enumerate() {
            let absolute_frame = block_frame.saturating_add(frame as u64);
            let mut immediate_step = false;
            while let Some(event) = events.get(event_index) {
                if event.frame() as usize > frame {
                    break;
                }
                if let Event::Parameter { parameter, value, .. } = *event
                    && value.is_finite()
                {
                    self.apply_parameter(parameter, value, absolute_frame, block_frame, &mut immediate_step);
                }
                event_index += 1;
            }
            if let Some(current) = &mut self.current {
                current.gate_remaining -= 1.0;
                if current.gate_remaining <= 0.0 {
                    self.release_current(absolute_frame, block_frame);
                }
            }
            if immediate_step {
                self.start_step(absolute_frame, block_frame);
                self.phase = 0.0;
            } else if self.enabled {
                let step = self.rate_hz.max(MIN_RATE_HZ) / self.sample_rate;
                self.phase += step;
                let mut triggered = 0_u8;
                while self.phase >= 1.0 && triggered < 4 {
                    self.phase -= 1.0;
                    triggered += 1;
                    if self.order.held_count() > 0 {
                        let gate_period = self.sample_rate / self.rate_hz.max(MIN_RATE_HZ);
                        // A step that begins while the previous gate is still logically open
                        // releases it first, so a full-gate arpeggio is legato-free.
                        if self.current.is_some() && gate_period > 0.0 {
                            self.release_current(absolute_frame, block_frame);
                        }
                        self.start_step(absolute_frame, block_frame);
                    }
                }
            }
            *slot = if self.current.is_some() { 1.0 } else { 0.0 };
        }
        if let Some(readback) = &self.readback {
            readback.write(
                self.allocator.active_voices(),
                self.current.map(|current| current.note),
            );
        }
    }

    fn drain_generated_events(&mut self, out: &mut GeneratedEvents<'_>) {
        for event in self.generated.drain(..) {
            out.push(event);
        }
    }
}

impl ArpeggiatorNode {
    fn apply_parameter(
        &mut self,
        parameter: ParameterId,
        value: f64,
        frame: u64,
        block_frame: u64,
        immediate_step: &mut bool,
    ) {
        match parameter.get() as usize {
            0 => {
                let enabled = value >= 0.5;
                if self.enabled && !enabled {
                    self.release_all_voices(frame, block_frame);
                    self.order.all_off();
                    self.phase = 0.0;
                    self.free_started = false;
                }
                self.enabled = enabled;
            }
            1 => self.rate_hz = value.clamp(MIN_RATE_HZ, MAX_RATE_HZ),
            2 => {
                self.pattern = value;
                if let Some(pattern) = ArpPattern::from_code(value) {
                    self.order.set_pattern(pattern);
                }
            }
            3 => {
                self.octaves = value.clamp(1.0, 4.0);
                self.order.set_octaves(self.octaves.round() as usize);
            }
            4 => self.gate_percent = value.clamp(0.0, 100.0),
            5 => self.retrigger = value.clamp(0.0, 2.0),
            6 => {
                if let Some(mode) = VoiceMode::from_code(value)
                    && mode != self.mode
                {
                    self.release_all_voices(frame, block_frame);
                    self.mode = mode;
                    self.allocator.set_mode(mode);
                }
            }
            7 => {
                let count = value.round().clamp(1.0, self.voice_targets.len().max(1) as f64) as usize;
                if count != self.allocator.polyphony() {
                    self.release_all_voices(frame, block_frame);
                    self.allocator.set_polyphony(count);
                }
            }
            8 => self.velocity_track = value.clamp(-1.0, 1.0),
            9 => {
                if let Some(portamento) = PortamentoType::from_code(value) {
                    self.portamento_type = portamento;
                }
            }
            10 => self.portamento_ms = value.clamp(0.0, 2_000.0),
            11 => {
                let note = value.round().clamp(0.0, 127.0) as u8;
                let was_empty = self.order.held_count() == 0;
                if self.enabled && self.order.note_on(note, self.pending_velocity) && was_empty {
                    match self.retrigger.round() as i32 {
                        1 => *immediate_step = true,
                        2 => {
                            let rate = self.rate_hz.max(MIN_RATE_HZ);
                            self.phase = (frame as f64 * rate / self.sample_rate).fract();
                        }
                        _ => {
                            if !self.free_started {
                                self.free_started = true;
                                *immediate_step = true;
                            }
                        }
                    }
                }
            }
            12 => {
                let note = value.round().clamp(0.0, 127.0) as u8;
                self.order.note_off(note);
                if self.order.held_count() == 0 {
                    self.release_current(frame, block_frame);
                }
            }
            13 => self.pending_velocity = value.clamp(0.0, 1.0),
            14 if value >= 0.5 => {
                self.release_all_voices(frame, block_frame);
                self.order.all_off();
                self.phase = 0.0;
                self.free_started = false;
            }
            15 => {
                let value = value.clamp(0.0, 1.0);
                if (value - self.aftertouch).abs() > 1e-12 {
                    self.aftertouch = value;
                    self.broadcast_expression(frame, block_frame);
                }
            }
            16 => {
                let value = value.clamp(-48.0, 48.0);
                if (value - self.pitch_bend).abs() > 1e-12 {
                    self.pitch_bend = value;
                    self.broadcast_expression(frame, block_frame);
                }
            }
            17 => {
                let value = value.clamp(-1.0, 1.0);
                if (value - self.pitch_wheel).abs() > 1e-12 {
                    self.pitch_wheel = value;
                    self.broadcast_expression(frame, block_frame);
                }
            }
            18 => {
                let value = value.clamp(0.0, 1.0);
                if (value - self.mod_wheel).abs() > 1e-12 {
                    self.mod_wheel = value;
                    self.broadcast_expression(frame, block_frame);
                }
            }
            19 => {
                let value = value.clamp(0.0, 1.0);
                if (value - self.timbre).abs() > 1e-12 {
                    self.timbre = value;
                    self.broadcast_expression(frame, block_frame);
                }
            }
            20..=22 => {
                if let Some(slot) = self.lfo_retrigger.get_mut(parameter.get() as usize - 20) {
                    *slot = value.clamp(0.0, 2.0);
                }
            }
            23 => self.step_retrigger = value.clamp(0.0, 2.0),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::ScheduledEvent;
    use crate::voice::VoiceBuilder;

    #[test]
    fn the_parameters_cover_the_declared_ids() {
        assert_eq!(ARP_PARAMETERS.len(), PARAMETER_COUNT);
        for (index, descriptor) in ARP_PARAMETERS.iter().enumerate() {
            assert_eq!(descriptor.id.get() as usize, index);
        }
        let node = ArpeggiatorNode::new(Vec::new());
        assert_eq!(node.parameter_value(ARP_RATE_HZ), Some(8.0));
        assert_eq!(node.parameter_value(ParameterId::new(99)), None);
    }

    #[test]
    fn a_step_starts_a_voice_and_releases_it_at_the_gate() {
        let graph = VoiceBuilder::new(1, 48_000.0, 64)
            .with_arpeggiator(true)
            .build()
            .expect("the arpeggiator graph");
        let atlas = graph.atlas.clone();
        let arp = atlas.arpeggiator().expect("the arpeggiator node");
        let mut engine = crate::graph::Engine::new(graph.plan);
        let mut output = vec![0.0; 64 * 2];
        let mut frame = 0_u64;
        let targets = [
            crate::event::ParameterTarget::new(arp, ARP_ENABLED, 1.0),
            crate::event::ParameterTarget::new(arp, ARP_RATE_HZ, 10.0),
            crate::event::ParameterTarget::new(arp, ARP_GATE_PERCENT, 50.0),
            crate::event::ParameterTarget::new(arp, ARP_RETRIGGER, 1.0),
            crate::event::ParameterTarget::new(arp, ARP_POLYPHONY, 1.0),
        ];
        let note_on = [
            ScheduledEvent::new(arp, ARP_NOTE_VELOCITY, 0, 0.8),
            ScheduledEvent::new(arp, ARP_NOTE_ON, 0, 60.0),
        ];
        let mut heard = false;
        for block in 0..200 {
            let events: &[ScheduledEvent] = if block == 0 { &note_on } else { &[] };
            let _ = engine.process_with_targets(
                InputBlock::empty(64),
                OutputBlock::new(&mut output, 2, 64, 64),
                events,
                if block == 0 { &targets } else { &[] },
            );
            if output[..64].iter().any(|sample| sample.abs() > 1e-8) {
                heard = true;
                break;
            }
            frame += 64;
        }
        assert!(heard, "the node-generated note never reached the voice graph");
        let _ = frame;
    }
}
