//! Control-side patterns: a tempo-synced step sequencer and a held-note arpeggiator.
//!
//! `StepSequencer` is an ordinary generator node, so its 32-step value can feed the modulation
//! matrix. `Arpeggiator` is a control-side note chooser: it never touches the engine or a
//! device, and the caller owns the clock that schedules its notes. Both are bounded and
//! allocation-free after construction.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::meter::{ModulationReadback, ModulationTap};
use crate::parameter::{
    ParameterChoice, ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale,
};
use crate::processor::{PrepareContext, ProcessContext, Processor};
use crate::smooth;

/// The most steps the sequencer can hold.
pub const MAX_STEPS: usize = 32;
/// The step-value parameters, in step order.
pub const STEP_PARAMETERS: [ParameterId; MAX_STEPS] = [
    ParameterId::new(0),
    ParameterId::new(1),
    ParameterId::new(2),
    ParameterId::new(3),
    ParameterId::new(4),
    ParameterId::new(5),
    ParameterId::new(6),
    ParameterId::new(7),
    ParameterId::new(8),
    ParameterId::new(9),
    ParameterId::new(10),
    ParameterId::new(11),
    ParameterId::new(12),
    ParameterId::new(13),
    ParameterId::new(14),
    ParameterId::new(15),
    ParameterId::new(16),
    ParameterId::new(17),
    ParameterId::new(18),
    ParameterId::new(19),
    ParameterId::new(20),
    ParameterId::new(21),
    ParameterId::new(22),
    ParameterId::new(23),
    ParameterId::new(24),
    ParameterId::new(25),
    ParameterId::new(26),
    ParameterId::new(27),
    ParameterId::new(28),
    ParameterId::new(29),
    ParameterId::new(30),
    ParameterId::new(31),
];
/// The number of active steps, `1..=MAX_STEPS`.
pub const NUM_STEPS: ParameterId = ParameterId::new(32);
/// The transport tempo in beats per minute.
pub const BPM: ParameterId = ParameterId::new(33);
/// How many sequencer steps one beat contains.
pub const STEPS_PER_BEAT: ParameterId = ParameterId::new(34);
/// The smoothing time constant in milliseconds; zero steps immediately.
pub const SMOOTHING_MS: ParameterId = ParameterId::new(35);
/// A trigger-like reset switch: an event at or above `0.5` restarts at step zero.
pub const RESET: ParameterId = ParameterId::new(36);

const PARAM_COUNT: usize = 37;
const DEFAULT_NUM_STEPS: f64 = 8.0;
const DEFAULT_BPM: f64 = 120.0;
const DEFAULT_STEPS_PER_BEAT: f64 = 4.0;
const MIN_BPM: f64 = 5.0;
const MAX_BPM: f64 = 600.0;
const MIN_STEPS_PER_BEAT: f64 = 1.0 / 256.0;
const MAX_STEPS_PER_BEAT: f64 = 24.0;

const RESET_CHOICES: &[ParameterChoice] = &[
    ParameterChoice {
        value: 0.0,
        label: "Run",
    },
    ParameterChoice {
        value: 1.0,
        label: "Reset",
    },
];

/// The parameters [`StepSequencer`] declares.
pub const PARAMETERS: &[ParameterDescriptor] = &[
    ParameterDescriptor {
        id: STEP_PARAMETERS[0],
        name: "Step 1",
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
        id: STEP_PARAMETERS[1],
        name: "Step 2",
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
        id: STEP_PARAMETERS[2],
        name: "Step 3",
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
        id: STEP_PARAMETERS[3],
        name: "Step 4",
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
        id: STEP_PARAMETERS[4],
        name: "Step 5",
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
        id: STEP_PARAMETERS[5],
        name: "Step 6",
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
        id: STEP_PARAMETERS[6],
        name: "Step 7",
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
        id: STEP_PARAMETERS[7],
        name: "Step 8",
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
        id: STEP_PARAMETERS[8],
        name: "Step 9",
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
        id: STEP_PARAMETERS[9],
        name: "Step 10",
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
        id: STEP_PARAMETERS[10],
        name: "Step 11",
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
        id: STEP_PARAMETERS[11],
        name: "Step 12",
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
        id: STEP_PARAMETERS[12],
        name: "Step 13",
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
        id: STEP_PARAMETERS[13],
        name: "Step 14",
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
        id: STEP_PARAMETERS[14],
        name: "Step 15",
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
        id: STEP_PARAMETERS[15],
        name: "Step 16",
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
        id: STEP_PARAMETERS[16],
        name: "Step 17",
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
        id: STEP_PARAMETERS[17],
        name: "Step 18",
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
        id: STEP_PARAMETERS[18],
        name: "Step 19",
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
        id: STEP_PARAMETERS[19],
        name: "Step 20",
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
        id: STEP_PARAMETERS[20],
        name: "Step 21",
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
        id: STEP_PARAMETERS[21],
        name: "Step 22",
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
        id: STEP_PARAMETERS[22],
        name: "Step 23",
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
        id: STEP_PARAMETERS[23],
        name: "Step 24",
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
        id: STEP_PARAMETERS[24],
        name: "Step 25",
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
        id: STEP_PARAMETERS[25],
        name: "Step 26",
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
        id: STEP_PARAMETERS[26],
        name: "Step 27",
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
        id: STEP_PARAMETERS[27],
        name: "Step 28",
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
        id: STEP_PARAMETERS[28],
        name: "Step 29",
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
        id: STEP_PARAMETERS[29],
        name: "Step 30",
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
        id: STEP_PARAMETERS[30],
        name: "Step 31",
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
        id: STEP_PARAMETERS[31],
        name: "Step 32",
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
        id: NUM_STEPS,
        name: "Steps",
        unit: "",
        default: DEFAULT_NUM_STEPS,
        min: 1.0,
        max: MAX_STEPS as f64,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: BPM,
        name: "Tempo",
        unit: "BPM",
        default: DEFAULT_BPM,
        min: MIN_BPM,
        max: MAX_BPM,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: STEPS_PER_BEAT,
        name: "Steps per beat",
        unit: "steps/beat",
        default: DEFAULT_STEPS_PER_BEAT,
        min: MIN_STEPS_PER_BEAT,
        max: MAX_STEPS_PER_BEAT,
        kind: ParameterKind::Number,
        scale: ParameterScale::Logarithmic,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: SMOOTHING_MS,
        name: "Smoothing",
        unit: "ms",
        default: 0.0,
        min: 0.0,
        max: 500.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: RESET,
        name: "Reset",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Switch,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: RESET_CHOICES,
    },
];

/// A readback of the sequencer's current step index.
#[derive(Debug, Clone)]
pub struct StepPositionReadback {
    position: Arc<AtomicU64>,
}

impl StepPositionReadback {
    /// Allocate a zero-initialised position slot.
    #[must_use]
    pub fn new() -> Self {
        Self {
            position: Arc::new(AtomicU64::new(0)),
        }
    }

    /// The latest step index, or `None` for a table written with an impossible index.
    #[must_use]
    pub fn position(&self) -> Option<usize> {
        let index = self.position.load(Ordering::Relaxed);
        (index < MAX_STEPS as u64).then_some(index as usize)
    }

    pub(crate) fn write(&self, index: usize) {
        if index < MAX_STEPS {
            self.position.store(index as u64, Ordering::Relaxed);
        }
    }
}

impl Default for StepPositionReadback {
    fn default() -> Self {
        Self::new()
    }
}

/// A tempo-synced 32-step generator.
#[derive(Debug)]
pub struct StepSequencer {
    steps: [f64; MAX_STEPS],
    num_steps: f64,
    bpm: f64,
    steps_per_beat: f64,
    smoothing_ms: f64,
    sample_rate: f64,
    smoothing_coefficient: f64,
    phase: f64,
    current_step: usize,
    value: f64,
    readback: Option<ModulationTap>,
    position_readback: Option<StepPositionReadback>,
}

impl StepSequencer {
    /// The parameters this node declares.
    pub const PARAMETERS: &'static [ParameterDescriptor] = PARAMETERS;

    /// A sequencer with eight steps, 120 BPM, four steps per beat and a zero pattern.
    #[must_use]
    pub fn new() -> Self {
        Self {
            steps: [0.0; MAX_STEPS],
            num_steps: DEFAULT_NUM_STEPS,
            bpm: DEFAULT_BPM,
            steps_per_beat: DEFAULT_STEPS_PER_BEAT,
            smoothing_ms: 0.0,
            sample_rate: 0.0,
            smoothing_coefficient: 1.0,
            phase: 0.0,
            current_step: 0,
            value: 0.0,
            readback: None,
            position_readback: None,
        }
    }

    /// Replace the 32-step pattern before preparation.
    #[must_use]
    pub fn with_pattern(mut self, steps: [f64; MAX_STEPS]) -> Self {
        for (target, step) in self.steps.iter_mut().zip(steps) {
            *target = if step.is_finite() {
                step.clamp(-1.0, 1.0)
            } else {
                0.0
            };
        }
        self.value = self.steps[0];
        self
    }

    /// Publish the smoothed value into `readback` at `voice` and `source`.
    #[must_use]
    pub fn with_readback(mut self, readback: ModulationReadback, voice: usize, source: usize) -> Self {
        self.readback = readback.tap(voice, source);
        self
    }

    /// Publish the current step index into `readback`.
    #[must_use]
    pub fn with_position_readback(mut self, readback: StepPositionReadback) -> Self {
        self.position_readback = Some(readback);
        self
    }

    /// The current step index.
    #[must_use]
    pub fn current_step(&self) -> usize {
        self.current_step
    }

    /// Set a parameter before preparation.
    pub fn set_parameter(&mut self, parameter: ParameterId, value: f64) -> bool {
        let index = parameter.get() as usize;
        if index >= PARAM_COUNT || !value.is_finite() {
            return false;
        }
        self.apply_parameter(parameter, value);
        true
    }

    fn apply_parameter(&mut self, parameter: ParameterId, value: f64) {
        match parameter.get() as usize {
            0..=31 => {
                let index = parameter.get() as usize;
                self.steps[index] = value.clamp(-1.0, 1.0);
            }
            32 => self.num_steps = value.clamp(1.0, MAX_STEPS as f64),
            33 => self.bpm = value.clamp(MIN_BPM, MAX_BPM),
            34 => self.steps_per_beat = value.clamp(MIN_STEPS_PER_BEAT, MAX_STEPS_PER_BEAT),
            35 => self.smoothing_ms = value.clamp(0.0, 500.0),
            36 if value >= 0.5 => {
                self.phase = 0.0;
                self.current_step = 0;
                self.value = self.steps[0];
            }
            _ => {}
        }
    }

    fn clamp_state(&mut self) {
        for step in &mut self.steps {
            *step = if step.is_finite() {
                step.clamp(-1.0, 1.0)
            } else {
                0.0
            };
        }
        self.num_steps = if self.num_steps.is_finite() {
            self.num_steps.clamp(1.0, MAX_STEPS as f64)
        } else {
            DEFAULT_NUM_STEPS
        };
        self.bpm = if self.bpm.is_finite() {
            self.bpm.clamp(MIN_BPM, MAX_BPM)
        } else {
            DEFAULT_BPM
        };
        self.steps_per_beat = if self.steps_per_beat.is_finite() {
            self.steps_per_beat.clamp(MIN_STEPS_PER_BEAT, MAX_STEPS_PER_BEAT)
        } else {
            DEFAULT_STEPS_PER_BEAT
        };
        self.smoothing_ms = if self.smoothing_ms.is_finite() {
            self.smoothing_ms.clamp(0.0, 500.0)
        } else {
            0.0
        };
        let steps = self.num_steps.round() as usize;
        let steps = steps.clamp(1, MAX_STEPS);
        self.num_steps = steps as f64;
        self.current_step %= steps;
    }
}

impl Default for StepSequencer {
    fn default() -> Self {
        Self::new()
    }
}

impl Processor for StepSequencer {
    fn input_channels(&self) -> usize {
        0
    }

    fn output_channels(&self) -> usize {
        1
    }

    fn parameters(&self) -> &'static [ParameterDescriptor] {
        PARAMETERS
    }

    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        match parameter.get() as usize {
            0..=31 => Some(self.steps[parameter.get() as usize]),
            32 => Some(self.num_steps),
            33 => Some(self.bpm),
            34 => Some(self.steps_per_beat),
            35 => Some(self.smoothing_ms),
            36 => Some(0.0),
            _ => None,
        }
    }

    fn prepare(&mut self, context: &PrepareContext) {
        self.sample_rate = if context.sample_rate.is_finite() && context.sample_rate > 0.0 {
            context.sample_rate
        } else {
            0.0
        };
        self.clamp_state();
        self.smoothing_coefficient = smooth::coefficient(self.smoothing_ms / 1_000.0, self.sample_rate);
        self.phase = 0.0;
        self.current_step = 0;
        self.value = self.steps[0];
    }

    fn reset(&mut self) {
        self.phase = 0.0;
        self.current_step = 0;
        self.value = self.steps[0];
    }

    fn process(
        &mut self,
        _context: &ProcessContext,
        _inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[Event],
    ) {
        let Some(output) = outputs.channel_mut(0) else {
            return;
        };
        let mut event_index = 0_usize;
        for (frame, slot) in output.iter_mut().enumerate() {
            while let Some(event) = events.get(event_index) {
                if event.frame() as usize > frame {
                    break;
                }
                if let Event::Parameter { parameter, value, .. } = *event
                    && value.is_finite()
                {
                    self.apply_parameter(parameter, value);
                    if parameter == SMOOTHING_MS {
                        self.smoothing_coefficient =
                            smooth::coefficient(self.smoothing_ms / 1_000.0, self.sample_rate);
                    }
                }
                event_index += 1;
            }
            let num_steps = self.num_steps.round().clamp(1.0, MAX_STEPS as f64) as usize;
            if self.current_step >= num_steps {
                self.current_step %= num_steps;
            }
            if self.sample_rate > 0.0 && self.bpm > 0.0 && self.steps_per_beat > 0.0 {
                let steps_per_second = self.bpm / 60.0 * self.steps_per_beat;
                self.phase += steps_per_second / self.sample_rate;
                if self.phase >= 1.0 {
                    let advance = self.phase.floor() as usize;
                    self.phase -= advance as f64;
                    self.current_step = (self.current_step + advance) % num_steps;
                }
            }
            let target = self.steps[self.current_step];
            self.value += (target - self.value) * self.smoothing_coefficient;
            *slot = self.value;
        }
        if let Some(readback) = &self.readback {
            readback.write(self.value);
        }
        if let Some(readback) = &self.position_readback {
            readback.write(self.current_step);
        }
    }
}

/// The order an [`Arpeggiator`] plays its held notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ArpPattern {
    /// The held notes in ascending order.
    #[default]
    Up,
    /// The held notes in descending order.
    Down,
    /// Up through the notes and octaves, then back down.
    UpDown,
    /// The order the notes were pressed.
    AsPlayed,
    /// A deterministic random choice from the held notes and octaves.
    Random,
}

impl ArpPattern {
    /// Every pattern, in Helm's order.
    pub const ALL: [Self; 5] = [Self::Up, Self::Down, Self::UpDown, Self::AsPlayed, Self::Random];

    /// The numeric value of the pattern.
    #[must_use]
    pub const fn code(self) -> f64 {
        match self {
            Self::Up => 0.0,
            Self::Down => 1.0,
            Self::UpDown => 2.0,
            Self::AsPlayed => 3.0,
            Self::Random => 4.0,
        }
    }

    /// Decode a pattern value; fractions round to the nearest pattern.
    #[must_use]
    pub fn from_code(value: f64) -> Option<Self> {
        if !value.is_finite() {
            return None;
        }
        let index = value.round();
        if !(0.0..=4.0).contains(&index) {
            return None;
        }
        Self::ALL.get(index as usize).copied()
    }
}

/// One note chosen by the arpeggiator.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArpNote {
    /// The MIDI note, clamped to `0..=127`.
    pub note: u8,
    /// The held note's velocity, clamped to `0..=1`.
    pub velocity: f64,
}

/// A bounded held-note arpeggiator.
///
/// The caller feeds note presses and releases and owns the clock: [`next_note`](Self::next_note)
/// returns the next note in the chosen pattern, and the caller schedules its note-on and gate.
#[derive(Debug)]
pub struct Arpeggiator {
    held: [bool; 128],
    velocity: [f64; 128],
    as_played: [u8; 128],
    as_played_len: usize,
    sequence: [u8; 512],
    sequence_velocity: [f64; 512],
    sequence_len: usize,
    cursor: usize,
    pattern: ArpPattern,
    octaves: usize,
    rng_state: u64,
}

impl Arpeggiator {
    /// An empty arpeggiator in up order with one octave.
    #[must_use]
    pub fn new() -> Self {
        Self {
            held: [false; 128],
            velocity: [0.0; 128],
            as_played: [0; 128],
            as_played_len: 0,
            sequence: [0; 512],
            sequence_velocity: [0.0; 512],
            sequence_len: 0,
            cursor: 0,
            pattern: ArpPattern::Up,
            octaves: 1,
            rng_state: 0x4152_5045_4747_4931,
        }
    }

    /// Set the deterministic random seed.
    #[must_use]
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.rng_state = if seed == 0 { 1 } else { seed };
        self
    }

    /// Set the playback pattern.
    pub fn set_pattern(&mut self, pattern: ArpPattern) {
        if self.pattern != pattern {
            self.pattern = pattern;
            self.cursor = 0;
            self.rebuild();
        }
    }

    /// Set the octave count, clamped to `1..=4`.
    pub fn set_octaves(&mut self, octaves: usize) {
        let octaves = octaves.clamp(1, 4);
        if self.octaves != octaves {
            self.octaves = octaves;
            self.cursor = 0;
            self.rebuild();
        }
    }

    /// The current pattern.
    #[must_use]
    pub fn pattern(&self) -> ArpPattern {
        self.pattern
    }

    /// The current octave count.
    #[must_use]
    pub fn octaves(&self) -> usize {
        self.octaves
    }

    /// How many notes are held.
    #[must_use]
    pub fn held_count(&self) -> usize {
        self.held.iter().filter(|held| **held).count()
    }

    /// Whether a note is held.
    #[must_use]
    pub fn is_held(&self, note: u8) -> bool {
        self.held.get(note as usize).copied().unwrap_or(false)
    }

    /// Hold a note. A repeated note-on does not reorder the pattern.
    pub fn note_on(&mut self, note: u8, velocity: f64) -> bool {
        if self.held[note as usize] {
            return false;
        }
        let was_empty = self.held_count() == 0;
        self.held[note as usize] = true;
        self.velocity[note as usize] = if velocity.is_finite() {
            velocity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if self.as_played_len < self.as_played.len() {
            self.as_played[self.as_played_len] = note;
            self.as_played_len += 1;
        }
        if was_empty {
            self.cursor = 0;
        }
        self.rebuild();
        true
    }

    /// Release a held note.
    pub fn note_off(&mut self, note: u8) -> bool {
        if !self.held[note as usize] {
            return false;
        }
        self.held[note as usize] = false;
        self.velocity[note as usize] = 0.0;
        if let Some(position) = self.as_played[..self.as_played_len]
            .iter()
            .position(|held| *held == note)
        {
            for index in position + 1..self.as_played_len {
                self.as_played[index - 1] = self.as_played[index];
            }
            self.as_played_len -= 1;
        }
        if self.held_count() == 0 {
            self.cursor = 0;
            self.sequence_len = 0;
        } else {
            self.rebuild();
        }
        true
    }

    /// Forget every held note.
    pub fn all_off(&mut self) {
        self.held.fill(false);
        self.velocity.fill(0.0);
        self.as_played_len = 0;
        self.sequence_len = 0;
        self.cursor = 0;
    }

    /// The next note in the pattern, or `None` when no notes are held.
    pub fn next_note(&mut self) -> Option<ArpNote> {
        if self.held_count() == 0 {
            return None;
        }
        if self.pattern == ArpPattern::Random {
            let mut active = [0_u8; 128];
            let mut count = 0_usize;
            for (note, held) in self.held.iter().enumerate() {
                if *held && count < active.len() {
                    active[count] = note as u8;
                    count += 1;
                }
            }
            if count == 0 {
                return None;
            }
            let note_index = (self.next_random() as usize) % count;
            let octave = (self.next_random() as usize) % self.octaves;
            let base = active[note_index];
            return Some(ArpNote {
                note: (u16::from(base) + 12 * octave as u16).min(127) as u8,
                velocity: self.velocity[base as usize].clamp(0.0, 1.0),
            });
        }
        if self.sequence_len == 0 {
            return None;
        }
        let index = self.cursor.min(self.sequence_len - 1);
        let note = self.sequence[index];
        let velocity = self.sequence_velocity[index];
        self.cursor = (index + 1) % self.sequence_len;
        Some(ArpNote {
            note,
            velocity: velocity.clamp(0.0, 1.0),
        })
    }

    fn next_random(&mut self) -> u64 {
        let mut value = self.rng_state;
        if value == 0 {
            value = 1;
        }
        value ^= value >> 12;
        value ^= value << 25;
        value ^= value >> 27;
        self.rng_state = value;
        value
    }

    fn push_sequence(&mut self, base: u8, octave: usize) {
        if self.sequence_len < self.sequence.len() {
            self.sequence[self.sequence_len] = (u16::from(base) + 12 * octave as u16).min(127) as u8;
            self.sequence_velocity[self.sequence_len] = self.velocity[base as usize];
            self.sequence_len += 1;
        }
    }

    fn rebuild(&mut self) {
        self.sequence_len = 0;
        if self.held_count() == 0 || self.pattern == ArpPattern::Random {
            return;
        }
        let mut ascending = [0_u8; 128];
        let mut ascending_len = 0_usize;
        for (note, held) in self.held.iter().enumerate() {
            if *held && ascending_len < ascending.len() {
                ascending[ascending_len] = note as u8;
                ascending_len += 1;
            }
        }
        let mut source = [0_u8; 128];
        let mut source_len = 0_usize;
        match self.pattern {
            ArpPattern::Up | ArpPattern::UpDown => {
                source = ascending;
                source_len = ascending_len;
            }
            ArpPattern::Down => {
                for index in 0..ascending_len {
                    source[index] = ascending[ascending_len - 1 - index];
                }
                source_len = ascending_len;
            }
            ArpPattern::AsPlayed => {
                source[..self.as_played_len].copy_from_slice(&self.as_played[..self.as_played_len]);
                source_len = self.as_played_len;
            }
            ArpPattern::Random => {}
        }
        if source_len == 0 {
            return;
        }
        match self.pattern {
            ArpPattern::Up | ArpPattern::AsPlayed => {
                for octave in 0..self.octaves {
                    for base in source.iter().take(source_len) {
                        self.push_sequence(*base, octave);
                    }
                }
            }
            ArpPattern::Down => {
                for octave in (0..self.octaves).rev() {
                    for base in source.iter().take(source_len) {
                        self.push_sequence(*base, octave);
                    }
                }
            }
            ArpPattern::UpDown => {
                for octave in 0..self.octaves {
                    for base in source.iter().take(source_len) {
                        self.push_sequence(*base, octave);
                    }
                }
                let up_len = self.sequence_len;
                for index in (1..up_len.saturating_sub(1)).rev() {
                    let note = self.sequence[index];
                    let velocity = self.sequence_velocity[index];
                    if self.sequence_len < self.sequence.len() {
                        self.sequence[self.sequence_len] = note;
                        self.sequence_velocity[self.sequence_len] = velocity;
                        self.sequence_len += 1;
                    }
                }
            }
            ArpPattern::Random => {}
        }
    }
}

impl Default for Arpeggiator {
    fn default() -> Self {
        Self::new()
    }
}

/// Frames for one pattern step at `bpm` and `steps_per_beat`.
#[must_use]
pub fn step_frames(sample_rate: f64, bpm: f64, steps_per_beat: f64) -> f64 {
    if sample_rate.is_finite()
        && sample_rate > 0.0
        && bpm.is_finite()
        && bpm > 0.0
        && steps_per_beat.is_finite()
        && steps_per_beat > 0.0
    {
        sample_rate * 60.0 / (bpm * steps_per_beat)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(sequencer: &mut StepSequencer, frames: usize, events: &[Event]) -> Vec<f64> {
        let mut output = vec![0.0; frames];
        sequencer.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: frames,
            },
            InputBlock::empty(frames),
            OutputBlock::new(&mut output, 1, frames, frames),
            events,
        );
        output
    }

    fn prepared(sequencer: &mut StepSequencer) {
        sequencer.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block_frames: 64,
        });
    }

    #[test]
    fn steps_advance_at_the_declared_tempo() {
        let mut sequencer = StepSequencer::new();
        assert!(sequencer.set_parameter(STEP_PARAMETERS[0], 0.25));
        assert!(sequencer.set_parameter(STEP_PARAMETERS[1], 0.5));
        assert!(sequencer.set_parameter(NUM_STEPS, 2.0));
        assert!(sequencer.set_parameter(BPM, 120.0));
        assert!(sequencer.set_parameter(STEPS_PER_BEAT, 4.0));
        prepared(&mut sequencer);
        // 120 BPM * 4 steps/beat = 8 steps/s; one step is 6,000 frames at 48 kHz.
        let output = render(&mut sequencer, 12_000, &[]);
        assert!((output[0] - 0.25).abs() < 1e-12);
        assert!((output[5_999] - 0.25).abs() < 1e-12);
        assert!((output[6_000] - 0.5).abs() < 1e-12);
        assert!((output[11_999] - 0.5).abs() < 1e-12);
    }

    #[test]
    fn smoothing_slews_a_step_change() {
        let mut sequencer = StepSequencer::new();
        assert!(sequencer.set_parameter(STEP_PARAMETERS[0], 0.0));
        assert!(sequencer.set_parameter(STEP_PARAMETERS[1], 1.0));
        assert!(sequencer.set_parameter(NUM_STEPS, 2.0));
        assert!(sequencer.set_parameter(STEPS_PER_BEAT, 8.0));
        assert!(sequencer.set_parameter(SMOOTHING_MS, 50.0));
        prepared(&mut sequencer);
        // At 120 BPM and eight steps per beat one step is 3,000 frames.
        let output = render(&mut sequencer, 5_500, &[]);
        assert!(output[3_000] < 0.1, "{}", output[3_000]);
        assert!(output[5_000] > output[3_000]);
        assert!(output[5_000] < 1.0);
    }

    #[test]
    fn position_and_value_are_published() {
        let readback = ModulationReadback::new(1);
        let position = StepPositionReadback::new();
        let mut sequencer = StepSequencer::new()
            .with_readback(readback.clone(), 0, 0)
            .with_position_readback(position.clone());
        assert!(sequencer.set_parameter(STEP_PARAMETERS[0], 0.2));
        assert!(sequencer.set_parameter(STEP_PARAMETERS[1], 0.8));
        assert!(sequencer.set_parameter(NUM_STEPS, 2.0));
        prepared(&mut sequencer);
        let output = render(&mut sequencer, 6_100, &[]);
        assert_eq!(position.position(), Some(1));
        assert!((readback.value(0) - 0.8).abs() < 1e-12);
        assert!((output[6_099] - 0.8).abs() < 1e-12);
    }

    #[test]
    fn the_reset_trigger_returns_to_step_zero_and_wide_rates_are_accepted() {
        let mut sequencer = StepSequencer::new();
        assert!(sequencer.set_parameter(STEP_PARAMETERS[0], 0.2));
        assert!(sequencer.set_parameter(STEP_PARAMETERS[1], 0.8));
        assert!(sequencer.set_parameter(NUM_STEPS, 2.0));
        assert!(sequencer.set_parameter(BPM, 120.0));
        assert!(sequencer.set_parameter(STEPS_PER_BEAT, 4.0));
        assert!(sequencer.set_parameter(STEPS_PER_BEAT, 1.0 / 32.0));
        assert!(sequencer.set_parameter(STEPS_PER_BEAT, 16.0));
        assert_eq!(sequencer.steps_per_beat, 16.0);
        assert!(sequencer.set_parameter(STEPS_PER_BEAT, 4.0));
        prepared(&mut sequencer);
        render(&mut sequencer, 6_100, &[]);
        assert_eq!(sequencer.current_step(), 1);
        let reset = [Event::parameter(crate::event::NodeId::new(0), RESET, 0, 1.0)];
        render(&mut sequencer, 1, &reset);
        assert_eq!(sequencer.current_step(), 0);
    }

    #[test]
    fn an_arpeggiator_cycles_held_notes_and_octaves() {
        let mut arp = Arpeggiator::new();
        arp.note_on(67, 0.7);
        arp.note_on(60, 0.8);
        arp.note_on(64, 0.9);
        arp.set_octaves(2);
        let notes: Vec<u8> = (0..8)
            .filter_map(|_| arp.next_note().map(|note| note.note))
            .collect();
        assert_eq!(notes, [60, 64, 67, 72, 76, 79, 60, 64]);
        arp.set_pattern(ArpPattern::Down);
        let notes: Vec<u8> = (0..4)
            .filter_map(|_| arp.next_note().map(|note| note.note))
            .collect();
        assert_eq!(notes, [79, 76, 72, 67]);
        arp.set_pattern(ArpPattern::Random);
        let random = arp.next_note().expect("a held-note choice");
        assert!(matches!(random.note, 60 | 64 | 67 | 72 | 76 | 79));
    }

    #[test]
    fn note_off_and_all_off_remove_notes() {
        let mut arp = Arpeggiator::new();
        assert!(arp.note_on(60, 0.8));
        assert!(!arp.note_on(60, 0.1));
        assert!(arp.note_off(60));
        assert!(!arp.note_off(60));
        assert_eq!(arp.next_note(), None);
        arp.note_on(62, 0.5);
        arp.all_off();
        assert_eq!(arp.held_count(), 0);
        assert_eq!(arp.next_note(), None);
    }

    #[test]
    fn as_played_down_and_up_down_are_bounded() {
        let mut arp = Arpeggiator::new();
        arp.note_on(64, 0.8);
        arp.note_on(60, 0.8);
        arp.note_on(67, 0.8);
        arp.set_pattern(ArpPattern::AsPlayed);
        let played: Vec<u8> = (0..3)
            .filter_map(|_| arp.next_note().map(|note| note.note))
            .collect();
        assert_eq!(played, [64, 60, 67]);
        arp.set_pattern(ArpPattern::UpDown);
        let up_down: Vec<u8> = (0..6)
            .filter_map(|_| arp.next_note().map(|note| note.note))
            .collect();
        assert_eq!(up_down, [60, 64, 67, 64, 60, 64]);
        assert!(up_down.iter().all(|note| *note <= 127));
    }

    #[test]
    fn step_frames_rejects_bad_rates() {
        assert!((step_frames(48_000.0, 120.0, 4.0) - 6_000.0).abs() < 1e-9);
        assert_eq!(step_frames(0.0, 120.0, 4.0), 0.0);
        assert_eq!(step_frames(48_000.0, f64::NAN, 4.0), 0.0);
        assert_eq!(step_frames(48_000.0, 120.0, 0.0), 0.0);
    }
}
