//! Audio-rate modulation routing: a bounded matrix and a per-voice control source.
//!
//! The matrix is an ordinary graph node. Its inputs are normalised source signals and its
//! outputs are normalised target signals: each row multiplies one input channel by a depth and
//! adds it to one output channel. Inversion is a negative contribution with the same bounded
//! magnitude. Outputs are clamped to `-1..=1`, so a row cannot drive a target past the range
//! its processor accepts.
//!
//! [`VoiceSignal`] is the source side for values that are not already an audio waveform:
//! velocity, key, aftertouch and gate. LFOs, envelopes fed with a DC signal, and any other
//! audio-rate control signal can feed the matrix directly.

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::meter::{
    MODULATION_SOURCE_AFTERTOUCH, MODULATION_SOURCE_GATE, MODULATION_SOURCE_KEY, MODULATION_SOURCE_MOD_WHEEL,
    MODULATION_SOURCE_PITCH_WHEEL, MODULATION_SOURCE_RANDOM, MODULATION_SOURCE_TIMBRE,
    MODULATION_SOURCE_VELOCITY, ModulationReadback,
};
use crate::parameter::{
    ParameterChoice, ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale,
};
use crate::processor::{PrepareContext, ProcessContext, Processor};
use crate::voice::VoiceActivity;

/// The voice-signal velocity parameter, in `0..=1`.
pub const VELOCITY: ParameterId = ParameterId::new(0);
/// The voice-signal MIDI note parameter, in `0..=127`.
pub const NOTE: ParameterId = ParameterId::new(1);
/// The voice-signal aftertouch parameter, in `0..=1`.
pub const AFTERTOUCH: ParameterId = ParameterId::new(2);
/// The voice-signal gate parameter.
pub const GATE: ParameterId = ParameterId::new(3);
/// The voice-signal pitch-bend parameter in semitones.
///
/// Its audio-rate channel carries `semitones / 48`, the normalized range an oscillator's
/// `FREQUENCY_MODULATION_OCTAVES` of four octaves expects. The caller multiplies the MIDI bend
/// by the selected bend range before sending this event.
pub const PITCH_BEND: ParameterId = ParameterId::new(4);
/// The mod wheel parameter, normalized to `0..=1`.
pub const MOD_WHEEL: ParameterId = ParameterId::new(5);
/// The raw pitch wheel parameter, normalized to `-1..=1`.
pub const PITCH_WHEEL: ParameterId = ParameterId::new(6);
/// The per-voice random parameter, normalized to `-1..=1`.
pub const RANDOM: ParameterId = ParameterId::new(7);
/// The per-voice MPE timbre (CC 74) parameter, normalized to `0..=1`.
///
/// It is a separate expression channel from aftertouch: a member channel's CC 74 addresses the
/// voice holding that channel's note, while the master channel's CC 74 reaches every voice.
pub const TIMBRE: ParameterId = ParameterId::new(8);

const VELOCITY_INDEX: usize = 0;
const NOTE_INDEX: usize = 1;
const AFTERTOUCH_INDEX: usize = 2;
const GATE_INDEX: usize = 3;
const PITCH_BEND_INDEX: usize = 4;
const MOD_WHEEL_INDEX: usize = 5;
const PITCH_WHEEL_INDEX: usize = 6;
const RANDOM_INDEX: usize = 7;
const TIMBRE_INDEX: usize = 8;
const SIGNAL_PARAMETERS: usize = 9;
const PITCH_BEND_SEMITONES: f64 = 48.0;

const GATE_CHOICES: &[ParameterChoice] = &[
    ParameterChoice {
        value: 0.0,
        label: "Closed",
    },
    ParameterChoice {
        value: 1.0,
        label: "Open",
    },
];

/// The parameters [`VoiceSignal`] declares.
pub const VOICE_SIGNAL_PARAMETERS: &[ParameterDescriptor] = &[
    ParameterDescriptor {
        id: VELOCITY,
        name: "Velocity",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: NOTE,
        name: "Note",
        unit: "",
        default: 60.0,
        min: 0.0,
        max: 127.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: AFTERTOUCH,
        name: "Aftertouch",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: GATE,
        name: "Gate",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Switch,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: GATE_CHOICES,
    },
    ParameterDescriptor {
        id: PITCH_BEND,
        name: "Pitch bend",
        unit: "semitones",
        default: 0.0,
        min: -PITCH_BEND_SEMITONES,
        max: PITCH_BEND_SEMITONES,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: MOD_WHEEL,
        name: "Mod wheel",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: PITCH_WHEEL,
        name: "Pitch wheel",
        unit: "",
        default: 0.0,
        min: -1.0,
        max: 1.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: RANDOM,
        name: "Random",
        unit: "",
        default: 0.0,
        min: -1.0,
        max: 1.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: TIMBRE,
        name: "Timbre",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
];

const DEFAULT_SIGNAL: [f64; SIGNAL_PARAMETERS] = [0.0, 60.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];

/// The per-voice control source: velocity, key, aftertouch, gate, pitch bend, mod wheel, raw
/// pitch wheel and random as eight audio-rate channels.
///
/// Channel `0` is velocity (`0..=1`), channel `1` is the key (`note / 127`), channel `2` is
/// aftertouch (`0..=1`), channel `3` is gate (`0` or `1`), channel `4` is the performance pitch
/// bend normalized to the oscillator's four-octave modulation input, channel `5` is the mod
/// wheel (`0..=1`), channel `6` is the raw pitch wheel (`-1..=1`), channel `7` is the
/// per-voice random source (`-1..=1`), which retriggers on a gate-on, and channel `8` is the
/// MPE timbre (CC 74) expression (`0..=1`).
#[derive(Debug)]
pub struct VoiceSignal {
    targets: [f64; SIGNAL_PARAMETERS],
    readback: Option<(ModulationReadback, usize)>,
    rng_seed: u64,
    rng_state: u64,
    gate_open: bool,
    activity: Option<VoiceActivity>,
}

impl VoiceSignal {
    /// A voice signal with closed gate, zero velocity, note 60 and zero expression.
    #[must_use]
    pub fn new() -> Self {
        let seed = 0x9E37_79B9_7F4A_7C15;
        Self {
            targets: DEFAULT_SIGNAL,
            readback: None,
            rng_seed: seed,
            rng_state: seed,
            gate_open: false,
            activity: None,
        }
    }

    /// Wake the built-in voice chain's oscillator when this signal's gate opens.
    ///
    /// The flag is set on a gate event and is lowered by the amplitude envelope once its
    /// release ends. A custom voice template is not given this handle.
    pub(crate) fn with_activity(mut self, activity: VoiceActivity) -> Self {
        self.activity = Some(activity);
        self
    }

    /// Use a deterministic seed for the per-voice random source.
    ///
    /// A zero seed is replaced by a fixed non-zero seed so the xorshift state never becomes
    /// stuck at zero.
    #[must_use]
    pub fn with_seed(mut self, seed: u64) -> Self {
        let seed = if seed == 0 { 1 } else { seed };
        self.rng_seed = seed;
        self.rng_state = seed;
        self
    }

    /// Publish the latest velocity, key, aftertouch and gate values into `readback`.
    ///
    /// The voice index addresses the readback table; a voice outside the table disables the
    /// writes. The writes are atomic stores and allocate nothing.
    #[must_use]
    pub fn with_readback(mut self, readback: ModulationReadback, voice: usize) -> Self {
        self.readback = Some((readback, voice));
        self
    }

    /// Set one control value before the graph is prepared.
    ///
    /// Returns `false` for an unknown parameter or a non-finite value.
    pub fn set_parameter(&mut self, parameter: ParameterId, value: f64) -> bool {
        let index = parameter.get() as usize;
        if index >= SIGNAL_PARAMETERS || !value.is_finite() {
            return false;
        }
        self.targets[index] = clamp_signal(index, value);
        true
    }
}

impl Default for VoiceSignal {
    fn default() -> Self {
        Self::new()
    }
}

impl Processor for VoiceSignal {
    fn input_channels(&self) -> usize {
        0
    }

    fn output_channels(&self) -> usize {
        SIGNAL_PARAMETERS
    }

    fn parameters(&self) -> &'static [ParameterDescriptor] {
        VOICE_SIGNAL_PARAMETERS
    }

    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        let index = parameter.get() as usize;
        if index < SIGNAL_PARAMETERS {
            Some(self.targets[index])
        } else {
            None
        }
    }

    fn prepare(&mut self, _context: &PrepareContext) {
        for (index, value) in self.targets.iter_mut().enumerate() {
            *value = clamp_signal(index, *value);
        }
    }

    fn reset(&mut self) {
        self.rng_state = self.rng_seed;
        self.gate_open = self.targets[GATE_INDEX] >= 0.5;
        self.targets[RANDOM_INDEX] = 0.0;
    }

    fn process(
        &mut self,
        _context: &ProcessContext,
        _inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[Event],
    ) {
        let channels = outputs.channels().min(SIGNAL_PARAMETERS);
        if self.gate_open
            && let Some(activity) = &self.activity
        {
            activity.set(true);
        }
        if let Some(activity) = &self.activity
            && !activity.is_active()
        {
            let opening = events.iter().any(|event| {
                let Event::Parameter { parameter, value, .. } = *event;
                parameter == GATE && value.is_finite() && value >= 0.5
            });
            if !opening {
                for channel in 0..channels {
                    if let Some(output) = outputs.channel_mut(channel) {
                        output.fill(0.0);
                    }
                }
                return;
            }
            activity.set(true);
        }
        let starting = self.targets;
        let mut rng_state = self.rng_state;
        let mut remembered_random = starting[RANDOM_INDEX];
        for channel in 0..channels {
            let Some(output) = outputs.channel_mut(channel) else {
                continue;
            };
            let mut targets = starting;
            let mut gate_open = self.gate_open;
            let mut event_index = 0_usize;
            for (frame, slot) in output.iter_mut().enumerate() {
                while let Some(event) = events.get(event_index) {
                    if event.frame() as usize > frame {
                        break;
                    }
                    if let Event::Parameter { parameter, value, .. } = *event
                        && value.is_finite()
                    {
                        let index = parameter.get() as usize;
                        if index < SIGNAL_PARAMETERS {
                            targets[index] = clamp_signal(index, value);
                            if index == GATE_INDEX {
                                let gate_now = targets[GATE_INDEX] >= 0.5;
                                if channel == RANDOM_INDEX && gate_now && !gate_open {
                                    targets[RANDOM_INDEX] = next_random(&mut rng_state);
                                }
                                if gate_now && let Some(activity) = &self.activity {
                                    activity.set(true);
                                }
                                gate_open = gate_now;
                            }
                        }
                    }
                    event_index += 1;
                }
                *slot = signal_value(channel, &targets);
            }
            if channel == RANDOM_INDEX {
                self.gate_open = gate_open;
                self.rng_state = rng_state;
            }
            if let Some((readback, voice)) = &self.readback
                && let Some(source) = signal_source(channel)
            {
                readback.write(*voice, source, signal_value(channel, &targets));
            }
            if channel == RANDOM_INDEX {
                remembered_random = targets[RANDOM_INDEX];
            }
            self.targets = targets;
            // The random channel is computed once; later output channels must not overwrite
            // the retriggered value with their own stale copy of the starting targets.
            self.targets[RANDOM_INDEX] = remembered_random;
        }
    }
}

fn next_random(state: &mut u64) -> f64 {
    let mut value = *state;
    value ^= value << 13;
    value ^= value >> 7;
    value ^= value << 17;
    *state = value;
    let unit = (value >> 11) as f64 / (1_u64 << 53) as f64;
    unit * 2.0 - 1.0
}

fn signal_source(channel: usize) -> Option<usize> {
    match channel {
        0 => Some(MODULATION_SOURCE_VELOCITY),
        1 => Some(MODULATION_SOURCE_KEY),
        2 => Some(MODULATION_SOURCE_AFTERTOUCH),
        3 => Some(MODULATION_SOURCE_GATE),
        5 => Some(MODULATION_SOURCE_MOD_WHEEL),
        6 => Some(MODULATION_SOURCE_PITCH_WHEEL),
        7 => Some(MODULATION_SOURCE_RANDOM),
        8 => Some(MODULATION_SOURCE_TIMBRE),
        _ => None,
    }
}

fn clamp_signal(index: usize, value: f64) -> f64 {
    let Some(descriptor) = VOICE_SIGNAL_PARAMETERS.get(index) else {
        return 0.0;
    };
    if value.is_finite() {
        value.clamp(descriptor.min, descriptor.max)
    } else {
        descriptor.default
    }
}

fn signal_value(channel: usize, targets: &[f64; SIGNAL_PARAMETERS]) -> f64 {
    match channel {
        VELOCITY_INDEX => targets[VELOCITY_INDEX],
        NOTE_INDEX => targets[NOTE_INDEX] / 127.0,
        AFTERTOUCH_INDEX => targets[AFTERTOUCH_INDEX],
        GATE_INDEX if targets[GATE_INDEX] >= 0.5 => 1.0,
        GATE_INDEX => 0.0,
        PITCH_BEND_INDEX => targets[PITCH_BEND_INDEX] / PITCH_BEND_SEMITONES,
        MOD_WHEEL_INDEX => targets[MOD_WHEEL_INDEX],
        PITCH_WHEEL_INDEX => targets[PITCH_WHEEL_INDEX],
        RANDOM_INDEX => targets[RANDOM_INDEX],
        TIMBRE_INDEX => targets[TIMBRE_INDEX],
        _ => 0.0,
    }
}

/// The shared performance node's mod-wheel parameter, in `0..=1`.
pub const PERFORMANCE_MOD_WHEEL: ParameterId = ParameterId::new(0);
/// The shared performance node's raw pitch-wheel parameter, in `-1..=1`.
pub const PERFORMANCE_PITCH_WHEEL: ParameterId = ParameterId::new(1);

/// The parameters [`SharedPerformance`] declares.
pub const SHARED_PERFORMANCE_PARAMETERS: &[ParameterDescriptor] = &[
    ParameterDescriptor {
        id: PERFORMANCE_MOD_WHEEL,
        name: "Mod wheel",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: PERFORMANCE_PITCH_WHEEL,
        name: "Pitch wheel",
        unit: "",
        default: 0.0,
        min: -1.0,
        max: 1.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
];

/// The instrument-wide performance source: mod wheel on channel `0`, raw pitch wheel on `1`.
///
/// This is the mono counterpart of [`VoiceSignal`]'s expression channels. It carries no voice
/// state and no gate; a shared target reads the latest value at control rate.
#[derive(Debug)]
pub struct SharedPerformance {
    mod_wheel: f64,
    pitch_wheel: f64,
}

impl SharedPerformance {
    /// A performance source with both wheels at zero.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            mod_wheel: 0.0,
            pitch_wheel: 0.0,
        }
    }
}

impl Default for SharedPerformance {
    fn default() -> Self {
        Self::new()
    }
}

impl Processor for SharedPerformance {
    fn input_channels(&self) -> usize {
        0
    }

    fn output_channels(&self) -> usize {
        2
    }

    fn parameters(&self) -> &'static [ParameterDescriptor] {
        SHARED_PERFORMANCE_PARAMETERS
    }

    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        match parameter {
            PERFORMANCE_MOD_WHEEL => Some(self.mod_wheel),
            PERFORMANCE_PITCH_WHEEL => Some(self.pitch_wheel),
            _ => None,
        }
    }

    fn prepare(&mut self, _context: &PrepareContext) {
        self.mod_wheel = self.mod_wheel.clamp(0.0, 1.0);
        self.pitch_wheel = self.pitch_wheel.clamp(-1.0, 1.0);
    }

    fn process(
        &mut self,
        _context: &ProcessContext,
        _inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[Event],
    ) {
        let channels = outputs.channels().min(2);
        for channel in 0..channels {
            let Some(output) = outputs.channel_mut(channel) else {
                continue;
            };
            let mut value = if channel == 0 {
                self.mod_wheel
            } else {
                self.pitch_wheel
            };
            let mut event_index = 0_usize;
            for (frame, slot) in output.iter_mut().enumerate() {
                while let Some(event) = events.get(event_index) {
                    if event.frame() as usize > frame {
                        break;
                    }
                    if let Event::Parameter {
                        parameter,
                        value: next,
                        ..
                    } = *event
                        && next.is_finite()
                    {
                        match (channel, parameter) {
                            (0, PERFORMANCE_MOD_WHEEL) => value = next.clamp(0.0, 1.0),
                            (1, PERFORMANCE_PITCH_WHEEL) => value = next.clamp(-1.0, 1.0),
                            _ => {}
                        }
                    }
                    event_index += 1;
                }
                *slot = value;
            }
            if channel == 0 {
                self.mod_wheel = value;
            } else {
                self.pitch_wheel = value;
            }
        }
    }
}

/// The most rows one matrix can hold.
///
/// Each row has a live depth parameter at the same parameter id as its row index. A negative
/// value inverts the row; the magnitude is used as the depth.
pub const MAX_MODULATION_ROWS: usize = 32;

const fn row_depth_descriptor(id: u16, name: &'static str) -> ParameterDescriptor {
    ParameterDescriptor {
        id: ParameterId::new(id),
        name,
        unit: "",
        default: 0.0,
        min: -1.0,
        max: 1.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    }
}

/// The live depth parameters: one signed control per row, negative for inversion.
pub const MODULATION_PARAMETERS: &[ParameterDescriptor] = &[
    row_depth_descriptor(0, "Row 1 depth"),
    row_depth_descriptor(1, "Row 2 depth"),
    row_depth_descriptor(2, "Row 3 depth"),
    row_depth_descriptor(3, "Row 4 depth"),
    row_depth_descriptor(4, "Row 5 depth"),
    row_depth_descriptor(5, "Row 6 depth"),
    row_depth_descriptor(6, "Row 7 depth"),
    row_depth_descriptor(7, "Row 8 depth"),
    row_depth_descriptor(8, "Row 9 depth"),
    row_depth_descriptor(9, "Row 10 depth"),
    row_depth_descriptor(10, "Row 11 depth"),
    row_depth_descriptor(11, "Row 12 depth"),
    row_depth_descriptor(12, "Row 13 depth"),
    row_depth_descriptor(13, "Row 14 depth"),
    row_depth_descriptor(14, "Row 15 depth"),
    row_depth_descriptor(15, "Row 16 depth"),
    row_depth_descriptor(16, "Row 17 depth"),
    row_depth_descriptor(17, "Row 18 depth"),
    row_depth_descriptor(18, "Row 19 depth"),
    row_depth_descriptor(19, "Row 20 depth"),
    row_depth_descriptor(20, "Row 21 depth"),
    row_depth_descriptor(21, "Row 22 depth"),
    row_depth_descriptor(22, "Row 23 depth"),
    row_depth_descriptor(23, "Row 24 depth"),
    row_depth_descriptor(24, "Row 25 depth"),
    row_depth_descriptor(25, "Row 26 depth"),
    row_depth_descriptor(26, "Row 27 depth"),
    row_depth_descriptor(27, "Row 28 depth"),
    row_depth_descriptor(28, "Row 29 depth"),
    row_depth_descriptor(29, "Row 30 depth"),
    row_depth_descriptor(30, "Row 31 depth"),
    row_depth_descriptor(31, "Row 32 depth"),
];

/// One bounded modulation row: one source channel into one target channel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModulationRow {
    /// The input channel of the matrix.
    pub source: usize,
    /// The output channel of the matrix.
    pub target: usize,
    /// The magnitude in `0..=1`.
    pub depth: f64,
    /// Whether the contribution is negated.
    pub inverted: bool,
}

impl ModulationRow {
    /// The signed contribution this row applies.
    #[must_use]
    pub fn gain(self) -> f64 {
        if self.inverted { -self.depth } else { self.depth }
    }
}

/// A bounded, allocation-free modulation matrix node.
///
/// A row's source and target are fixed when it is added. Its depth is live: parameter events
/// whose id is the row index set a signed depth, and a negative value inverts the row. An input
/// source or target outside the declared channels is ignored. A non-finite input sample is
/// treated as silence, and every output is clamped to `-1..=1`.
#[derive(Debug)]
pub struct ModulationMatrix {
    sources: usize,
    targets: usize,
    rows: [ModulationRow; MAX_MODULATION_ROWS],
    row_count: usize,
    activity: Option<VoiceActivity>,
}

impl ModulationMatrix {
    /// A matrix over `sources` input channels and `targets` output channels with no rows.
    #[must_use]
    pub fn new(sources: usize, targets: usize) -> Self {
        Self {
            sources,
            targets,
            rows: [ModulationRow {
                source: 0,
                target: 0,
                depth: 0.0,
                inverted: false,
            }; MAX_MODULATION_ROWS],
            row_count: 0,
            activity: None,
        }
    }

    /// Follow the built-in voice chain's activity and write silence while it is idle.
    ///
    /// Row depths are applied even while the voice sleeps, so a route changed before the next
    /// note is already in place when the voice wakes.
    pub(crate) fn with_activity(mut self, activity: VoiceActivity) -> Self {
        self.activity = Some(activity);
        self
    }

    /// Add a row and return `true` when it fit and its depth was finite.
    ///
    /// The source and target are checked against the declared channel counts; the magnitude
    /// is clamped to `0..=1`. A full matrix or an out-of-range row is refused rather than
    /// silently wrapping.
    pub fn add_row(&mut self, source: usize, target: usize, depth: f64, inverted: bool) -> bool {
        if self.row_count >= MAX_MODULATION_ROWS
            || source >= self.sources
            || target >= self.targets
            || !depth.is_finite()
        {
            return false;
        }
        let Some(row) = self.rows.get_mut(self.row_count) else {
            return false;
        };
        *row = ModulationRow {
            source,
            target,
            depth: depth.abs().clamp(0.0, 1.0),
            inverted,
        };
        self.row_count += 1;
        true
    }

    /// Add a row in builder style; an invalid row is ignored.
    ///
    /// Chain [`rows`](Self::rows) or [`row_count`](Self::row_count) to check what was
    /// accepted, or use [`add_row`](Self::add_row) for a boolean answer.
    #[must_use]
    pub fn with_row(mut self, source: usize, target: usize, depth: f64, inverted: bool) -> Self {
        let _ = self.add_row(source, target, depth, inverted);
        self
    }

    /// The matrix's rows.
    #[must_use]
    pub fn rows(&self) -> &[ModulationRow] {
        &self.rows[..self.row_count]
    }

    /// How many rows the matrix holds.
    #[must_use]
    pub fn row_count(&self) -> usize {
        self.row_count
    }

    /// The matrix's input channel count.
    #[must_use]
    pub fn source_count(&self) -> usize {
        self.sources
    }

    /// The matrix's output channel count.
    #[must_use]
    pub fn target_count(&self) -> usize {
        self.targets
    }
}

impl Processor for ModulationMatrix {
    fn input_channels(&self) -> usize {
        self.sources
    }

    fn output_channels(&self) -> usize {
        self.targets
    }

    fn parameters(&self) -> &'static [ParameterDescriptor] {
        MODULATION_PARAMETERS
    }

    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        let index = parameter.get() as usize;
        if index >= MAX_MODULATION_ROWS {
            return None;
        }
        if index < self.row_count {
            self.rows.get(index).map(|row| row.gain())
        } else {
            Some(0.0)
        }
    }

    fn prepare(&mut self, _context: &PrepareContext) {}

    fn process(
        &mut self,
        _context: &ProcessContext,
        inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[Event],
    ) {
        let sources = self.sources.min(inputs.channels());
        let targets = self.targets.min(outputs.channels());
        if let Some(activity) = &self.activity
            && !activity.is_active()
        {
            for event in events {
                let Event::Parameter { parameter, value, .. } = *event;
                if !value.is_finite() {
                    continue;
                }
                let row = parameter.get() as usize;
                if row < self.row_count
                    && let Some(target_row) = self.rows.get_mut(row)
                {
                    let signed = value.clamp(-1.0, 1.0);
                    target_row.depth = signed.abs();
                    target_row.inverted = signed < 0.0;
                }
            }
            for target in 0..targets {
                if let Some(output) = outputs.channel_mut(target) {
                    output.fill(0.0);
                }
            }
            return;
        }
        let starting_rows = self.rows;
        for target in 0..targets {
            let Some(output) = outputs.channel_mut(target) else {
                continue;
            };
            let mut rows = starting_rows;
            let mut event_index = 0_usize;
            for (frame, slot) in output.iter_mut().enumerate() {
                while let Some(event) = events.get(event_index) {
                    if event.frame() as usize > frame {
                        break;
                    }
                    if let Event::Parameter { parameter, value, .. } = *event
                        && value.is_finite()
                    {
                        let row = parameter.get() as usize;
                        if row < self.row_count
                            && let Some(target_row) = rows.get_mut(row)
                        {
                            let signed = value.clamp(-1.0, 1.0);
                            target_row.depth = signed.abs();
                            target_row.inverted = signed < 0.0;
                        }
                    }
                    event_index += 1;
                }
                let mut sum = 0.0;
                for row in rows.iter().take(self.row_count) {
                    if row.source >= sources || row.target != target {
                        continue;
                    }
                    let Some(input) = inputs.channel(row.source) else {
                        continue;
                    };
                    let sample = input
                        .get(frame)
                        .copied()
                        .filter(|value| value.is_finite())
                        .unwrap_or(0.0);
                    sum += sample * row.gain();
                }
                *slot = sum.clamp(-1.0, 1.0);
            }
            self.rows = rows;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prepared_signal() -> VoiceSignal {
        let mut signal = VoiceSignal::new();
        signal.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block_frames: 8,
        });
        signal
    }

    fn render_all(signal: &mut VoiceSignal, frames: usize, events: &[Event]) -> Vec<Vec<f64>> {
        let mut data = vec![0.0; frames * SIGNAL_PARAMETERS];
        signal.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: frames,
            },
            InputBlock::empty(frames),
            OutputBlock::new(&mut data, SIGNAL_PARAMETERS, frames, frames),
            events,
        );
        (0..SIGNAL_PARAMETERS)
            .map(|channel| data[channel * frames..(channel + 1) * frames].to_vec())
            .collect()
    }

    fn render_signal(
        signal: &mut VoiceSignal,
        frames: usize,
        events: &[Event],
    ) -> (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) {
        let mut data = vec![0.0; frames * 4];
        signal.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: frames,
            },
            InputBlock::empty(frames),
            OutputBlock::new(&mut data, 4, frames, frames),
            events,
        );
        let velocity = data[..frames].to_vec();
        let note = data[frames..frames * 2].to_vec();
        let aftertouch = data[frames * 2..frames * 3].to_vec();
        let gate = data[frames * 3..].to_vec();
        (velocity, note, aftertouch, gate)
    }

    #[test]
    fn the_default_signal_is_velocity_zero_note_sixty_and_closed_gate() {
        let mut signal = prepared_signal();
        let (velocity, note, aftertouch, gate) = render_signal(&mut signal, 4, &[]);
        assert!(velocity.iter().all(|value| *value == 0.0));
        assert!(aftertouch.iter().all(|value| *value == 0.0));
        assert!(gate.iter().all(|value| *value == 0.0));
        assert!(note.iter().all(|value| (*value - 60.0 / 127.0).abs() < 1e-12));
    }

    #[test]
    fn signal_outputs_follow_their_parameters_with_sample_precision() {
        let mut signal = prepared_signal();
        let events = [
            Event::parameter(crate::event::NodeId::new(0), VELOCITY, 0, 0.75),
            Event::parameter(crate::event::NodeId::new(0), NOTE, 0, 69.0),
            Event::parameter(crate::event::NodeId::new(0), AFTERTOUCH, 0, 0.25),
            Event::parameter(crate::event::NodeId::new(0), GATE, 2, 1.0),
        ];
        let (velocity, note, aftertouch, gate) = render_signal(&mut signal, 4, &events);
        assert!(velocity.iter().all(|value| (*value - 0.75).abs() < 1e-12));
        assert!(aftertouch.iter().all(|value| (*value - 0.25).abs() < 1e-12));
        assert_eq!(gate, vec![0.0, 0.0, 1.0, 1.0]);
        assert!(note.iter().all(|value| (*value - 69.0 / 127.0).abs() < 1e-12));
    }

    #[test]
    fn pitch_bend_is_normalized_for_the_frequency_modulation_input() {
        let mut signal = prepared_signal();
        let frames = 4;
        let mut data = vec![0.0; frames * 5];
        let events = [
            Event::parameter(crate::event::NodeId::new(0), PITCH_BEND, 0, 12.0),
            Event::parameter(crate::event::NodeId::new(0), PITCH_BEND, 2, -24.0),
        ];
        signal.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: frames,
            },
            InputBlock::empty(frames),
            OutputBlock::new(&mut data, 5, frames, frames),
            &events,
        );
        let bend = &data[frames * 4..frames * 5];
        assert!((bend[0] - 0.25).abs() < 1e-12);
        assert!((bend[1] - 0.25).abs() < 1e-12);
        assert!((bend[2] + 0.5).abs() < 1e-12);
        assert!((bend[3] + 0.5).abs() < 1e-12);
    }

    #[test]
    fn values_are_clamped_and_bad_events_are_ignored() {
        let mut signal = prepared_signal();
        let events = [
            Event::parameter(crate::event::NodeId::new(0), VELOCITY, 0, 9.0),
            Event::parameter(crate::event::NodeId::new(0), NOTE, 0, 1_000.0),
            Event::parameter(crate::event::NodeId::new(0), AFTERTOUCH, 0, f64::NAN),
            Event::parameter(crate::event::NodeId::new(0), GATE, 0, f64::INFINITY),
        ];
        let (velocity, note, aftertouch, gate) = render_signal(&mut signal, 2, &events);
        assert!(velocity.iter().all(|value| *value == 1.0));
        assert!(note.iter().all(|value| *value == 1.0));
        assert!(aftertouch.iter().all(|value| *value == 0.0));
        assert!(gate.iter().all(|value| *value == 0.0));
    }

    #[test]
    fn mod_wheel_and_raw_pitch_wheel_are_separate_channels() {
        let mut signal = prepared_signal();
        let channels = render_all(
            &mut signal,
            2,
            &[
                Event::parameter(crate::event::NodeId::new(0), MOD_WHEEL, 0, 0.6),
                Event::parameter(crate::event::NodeId::new(0), PITCH_WHEEL, 0, -0.5),
            ],
        );
        assert!(channels[5].iter().all(|value| (*value - 0.6).abs() < 1e-12));
        assert!(channels[6].iter().all(|value| (*value + 0.5).abs() < 1e-12));
        let clamped = render_all(
            &mut signal,
            1,
            &[
                Event::parameter(crate::event::NodeId::new(0), MOD_WHEEL, 0, 9.0),
                Event::parameter(crate::event::NodeId::new(0), PITCH_WHEEL, 0, -9.0),
            ],
        );
        assert_eq!(clamped[5][0], 1.0);
        assert_eq!(clamped[6][0], -1.0);
    }

    #[test]
    fn the_random_source_retriggers_only_on_a_gate_rise() {
        let mut signal = prepared_signal().with_seed(9);
        let readback = ModulationReadback::new(1);
        signal = signal.with_readback(readback.clone(), 0);
        let gate_on = [Event::parameter(crate::event::NodeId::new(0), GATE, 0, 1.0)];
        let gate_off = [Event::parameter(crate::event::NodeId::new(0), GATE, 0, 0.0)];
        let first = render_all(&mut signal, 1, &gate_on)[7][0];
        assert!(first.is_finite() && (-1.0..=1.0).contains(&first) && first != 0.0);
        assert_eq!(readback.value(MODULATION_SOURCE_RANDOM), first);
        let held = render_all(&mut signal, 1, &[])[7][0];
        assert_eq!(held, first);
        let released = render_all(&mut signal, 1, &gate_off)[7][0];
        assert_eq!(released, first);
        let second = render_all(&mut signal, 1, &gate_on)[7][0];
        assert_ne!(second, first);
        assert_eq!(readback.value(MODULATION_SOURCE_RANDOM), second);
    }

    #[test]
    fn a_matrix_sums_rows_and_inverts_them() {
        let mut matrix = ModulationMatrix::new(2, 2);
        assert!(matrix.add_row(0, 0, 0.5, false));
        assert!(matrix.add_row(1, 0, 0.25, false));
        assert!(matrix.add_row(0, 1, 0.5, true));
        assert_eq!(matrix.row_count(), 3);
        let input = [0.8, 0.8, 0.8, 0.8, 0.4, 0.4, 0.4, 0.4];
        let mut data = vec![0.0; 2 * 4];
        matrix.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: 4,
            },
            InputBlock::new(&input, 2, 4, 4),
            OutputBlock::new(&mut data, 2, 4, 4),
            &[],
        );
        for (index, target) in data[..4].iter().enumerate() {
            let expected = 0.8 * 0.5 + 0.4 * 0.25;
            assert!((target - expected).abs() < 1e-12, "{index}");
        }
        assert!(data[4..].iter().all(|sample| (*sample + 0.4).abs() < 1e-12));
    }

    #[test]
    fn a_matrix_refuses_bad_rows_and_clamps_its_output() {
        let mut matrix = ModulationMatrix::new(1, 1);
        assert!(!matrix.add_row(1, 0, 0.5, false));
        assert!(!matrix.add_row(0, 1, 0.5, false));
        assert!(!matrix.add_row(0, 0, f64::NAN, false));
        assert!(matrix.add_row(0, 0, 50.0, false));
        assert_eq!(matrix.rows()[0].depth, 1.0);
        let input = [0.9; 4];
        let mut data = vec![0.0; 4];
        matrix.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: 4,
            },
            InputBlock::new(&input, 1, 4, 4),
            OutputBlock::new(&mut data, 1, 4, 4),
            &[],
        );
        assert!(data.iter().all(|sample| *sample == 0.9));
    }

    #[test]
    fn the_row_budget_is_bounded() {
        let mut matrix = ModulationMatrix::new(1, 1);
        for index in 0..MAX_MODULATION_ROWS {
            assert!(matrix.add_row(0, 0, 0.1, false), "row {index}");
        }
        assert!(!matrix.add_row(0, 0, 0.1, false));
        assert_eq!(matrix.row_count(), MAX_MODULATION_ROWS);
    }

    #[test]
    fn a_matrix_without_rows_writes_silence() {
        let mut matrix = ModulationMatrix::new(1, 2);
        let input = [1.0; 4];
        let mut data = vec![9.0; 2 * 4];
        matrix.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: 4,
            },
            InputBlock::new(&input, 1, 4, 4),
            OutputBlock::new(&mut data, 2, 4, 4),
            &[],
        );
        assert!(data.iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn matrix_declares_one_live_depth_per_row_and_counts_match() {
        let matrix = ModulationMatrix::new(3, 2);
        assert_eq!(matrix.source_count(), 3);
        assert_eq!(matrix.target_count(), 2);
        assert_eq!(matrix.input_channels(), 3);
        assert_eq!(matrix.output_channels(), 2);
        assert_eq!(matrix.parameters().len(), MAX_MODULATION_ROWS);
        assert_eq!(matrix.parameter_value(ParameterId::new(0)), Some(0.0));
        assert_eq!(
            matrix.parameter_value(ParameterId::new(MAX_MODULATION_ROWS as u16)),
            None
        );
        assert_eq!(
            matrix.parameter_value(ParameterId::new(MAX_MODULATION_ROWS as u16 - 1)),
            Some(0.0)
        );
    }

    #[test]
    fn a_row_depth_event_is_live_and_negative_values_invert() {
        let mut matrix = ModulationMatrix::new(1, 1).with_row(0, 0, 0.5, false);
        let input = [1.0; 4];
        let mut data = [0.0; 4];
        let events = [Event::parameter(
            crate::event::NodeId::new(0),
            ParameterId::new(0),
            2,
            -0.25,
        )];
        matrix.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: 4,
            },
            InputBlock::new(&input, 1, 4, 4),
            OutputBlock::new(&mut data, 1, 4, 4),
            &events,
        );
        assert_eq!(&data[..2], &[0.5, 0.5]);
        assert_eq!(&data[2..], &[-0.25, -0.25]);
        assert_eq!(matrix.parameter_value(ParameterId::new(0)), Some(-0.25));
    }

    #[test]
    fn shared_performance_carries_the_mod_and_pitch_wheels() {
        let mut performance = SharedPerformance::new();
        performance.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block_frames: 4,
        });
        let events = [
            Event::parameter(crate::event::NodeId::new(0), PERFORMANCE_MOD_WHEEL, 1, 0.5),
            Event::parameter(crate::event::NodeId::new(0), PERFORMANCE_PITCH_WHEEL, 2, -0.25),
        ];
        let mut data = [0.0; 8];
        performance.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: 4,
            },
            InputBlock::empty(4),
            OutputBlock::new(&mut data, 2, 4, 4),
            &events,
        );
        assert_eq!(&data[..4], &[0.0, 0.5, 0.5, 0.5]);
        assert_eq!(&data[4..], &[0.0, 0.0, -0.25, -0.25]);
        assert_eq!(performance.parameter_value(PERFORMANCE_MOD_WHEEL), Some(0.5));
        assert_eq!(performance.parameter_value(PERFORMANCE_PITCH_WHEEL), Some(-0.25));
    }
}
