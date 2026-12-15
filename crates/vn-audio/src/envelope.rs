//! A sample-accurate ADSR envelope applied to every channel of a signal.

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::parameter::{
    ParameterChoice, ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale,
};
use crate::processor::{PrepareContext, ProcessContext, Processor};
use crate::smooth;

/// The envelope gate: values at or above `0.5` open it and lower values close it.
pub const GATE: ParameterId = ParameterId::new(0);
/// The attack time in milliseconds.
pub const ATTACK: ParameterId = ParameterId::new(1);
/// The decay time in milliseconds.
pub const DECAY: ParameterId = ParameterId::new(2);
/// The sustain level in percent of full scale.
pub const SUSTAIN: ParameterId = ParameterId::new(3);
/// The release time in milliseconds.
pub const RELEASE: ParameterId = ParameterId::new(4);

const DEFAULT_ATTACK_MS: f64 = 5.0;
const DEFAULT_DECAY_MS: f64 = 200.0;
const DEFAULT_SUSTAIN_PERCENT: f64 = 100.0;
const DEFAULT_RELEASE_MS: f64 = 100.0;

const GATE_CHOICES: &[ParameterChoice] = &[
    ParameterChoice {
        value: 0.0,
        label: "Fechada",
    },
    ParameterChoice {
        value: 1.0,
        label: "Aberta",
    },
];

/// The parameters this node declares.
pub const PARAMETERS: &[ParameterDescriptor] = &[
    ParameterDescriptor {
        id: GATE,
        name: "Porta",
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
        id: ATTACK,
        name: "Ataque",
        unit: "ms",
        default: DEFAULT_ATTACK_MS,
        min: 0.0,
        max: 5_000.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: DECAY,
        name: "Decaimento",
        unit: "ms",
        default: DEFAULT_DECAY_MS,
        min: 0.0,
        max: 5_000.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: SUSTAIN,
        name: "Sustentação",
        unit: "%",
        default: DEFAULT_SUSTAIN_PERCENT,
        min: 0.0,
        max: 100.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: RELEASE,
        name: "Release",
        unit: "ms",
        default: DEFAULT_RELEASE_MS,
        min: 0.0,
        max: 5_000.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

#[derive(Debug, Clone, Copy)]
struct Rates {
    attack: f64,
    decay: f64,
    release: f64,
    sustain: f64,
}

/// A linear ADSR envelope over the audio signal itself.
///
/// The envelope follows the gate at the frame a [`GATE`] event arrives. Attack rises at a
/// rate that would take the level from 0 to 1 in its stated time; decay falls at a rate that
/// would take it from 1 to the sustain level; release falls at a rate that would take it
/// from 1 to 0. Starting a segment from a lower level therefore finishes proportionally
/// sooner. A gate change during a segment retriggers attack or starts release from the
/// current level, so there is no step in the envelope. The sustain level is smoothed so a
/// live sustain change glides instead of jumping.
#[derive(Debug)]
pub struct Envelope {
    channels: usize,
    attack_ms: f64,
    decay_ms: f64,
    sustain_percent: f64,
    release_ms: f64,
    sample_rate: f64,
    sustain_coefficient: f64,
    stage: Stage,
    level: f64,
    gate: bool,
}

impl Envelope {
    /// The parameters this node declares.
    pub const PARAMETERS: &'static [ParameterDescriptor] = PARAMETERS;

    /// An envelope over `channels` channels (at least one), with its gate closed and the
    /// declared defaults.
    #[must_use]
    pub fn new(channels: usize) -> Self {
        Self {
            channels: channels.max(1),
            attack_ms: DEFAULT_ATTACK_MS,
            decay_ms: DEFAULT_DECAY_MS,
            sustain_percent: DEFAULT_SUSTAIN_PERCENT,
            release_ms: DEFAULT_RELEASE_MS,
            sample_rate: 0.0,
            sustain_coefficient: 1.0,
            stage: Stage::Idle,
            level: 0.0,
            gate: false,
        }
    }

    /// Start with an attack time in milliseconds.
    #[must_use]
    pub fn with_attack_ms(mut self, milliseconds: f64) -> Self {
        self.attack_ms = clamp_time(milliseconds, DEFAULT_ATTACK_MS);
        self
    }

    /// Start with a decay time in milliseconds.
    #[must_use]
    pub fn with_decay_ms(mut self, milliseconds: f64) -> Self {
        self.decay_ms = clamp_time(milliseconds, DEFAULT_DECAY_MS);
        self
    }

    /// Start with a sustain level in percent.
    #[must_use]
    pub fn with_sustain_percent(mut self, percent: f64) -> Self {
        self.sustain_percent = if percent.is_finite() {
            percent.clamp(0.0, 100.0)
        } else {
            DEFAULT_SUSTAIN_PERCENT
        };
        self
    }

    /// Start with a release time in milliseconds.
    #[must_use]
    pub fn with_release_ms(mut self, milliseconds: f64) -> Self {
        self.release_ms = clamp_time(milliseconds, DEFAULT_RELEASE_MS);
        self
    }

    /// The current envelope level, for diagnostics and tests.
    #[must_use]
    pub fn level(&self) -> f64 {
        self.level
    }

    /// Whether the gate is currently open.
    #[must_use]
    pub fn gate(&self) -> bool {
        self.gate
    }
}

impl Processor for Envelope {
    fn input_channels(&self) -> usize {
        self.channels
    }

    fn output_channels(&self) -> usize {
        self.channels
    }

    fn parameters(&self) -> &'static [ParameterDescriptor] {
        PARAMETERS
    }

    fn tail(&self) -> crate::processor::Tail {
        crate::processor::Tail::Unbounded
    }

    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        match parameter {
            GATE => Some(if self.gate { 1.0 } else { 0.0 }),
            ATTACK => Some(self.attack_ms),
            DECAY => Some(self.decay_ms),
            SUSTAIN => Some(self.sustain_percent),
            RELEASE => Some(self.release_ms),
            _ => None,
        }
    }

    fn prepare(&mut self, context: &PrepareContext) {
        self.sample_rate = if context.sample_rate.is_finite() && context.sample_rate > 0.0 {
            context.sample_rate
        } else {
            0.0
        };
        self.sustain_coefficient = smooth::coefficient(0.005, self.sample_rate);
        self.stage = Stage::Idle;
        self.level = 0.0;
        self.gate = false;
    }

    fn reset(&mut self) {
        self.stage = Stage::Idle;
        self.level = 0.0;
        // The gate is a parameter target. Keeping an open gate lets the next block start a
        // fresh attack; reset clears the envelope's history, not the owner's control value.
    }

    fn process(
        &mut self,
        _context: &ProcessContext,
        inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[Event],
    ) {
        let channels = self.channels.min(inputs.channels()).min(outputs.channels());
        let starting_stage = if self.gate && matches!(self.stage, Stage::Idle) {
            Stage::Attack
        } else {
            self.stage
        };
        let starting_level = self.level;
        let starting_gate = self.gate;
        let starting_attack_ms = self.attack_ms;
        let starting_decay_ms = self.decay_ms;
        let starting_sustain = self.sustain_percent;
        let starting_release_ms = self.release_ms;
        let starting_rates = envelope_rates(
            starting_attack_ms,
            starting_decay_ms,
            starting_sustain,
            starting_release_ms,
            self.sample_rate,
        );

        for channel in 0..channels {
            let Some(input) = inputs.channel(channel) else {
                continue;
            };
            let Some(output) = outputs.channel_mut(channel) else {
                continue;
            };
            let mut stage = starting_stage;
            let mut level = starting_level;
            let mut gate = starting_gate;
            let mut attack_ms = starting_attack_ms;
            let mut decay_ms = starting_decay_ms;
            let mut sustain_percent = starting_sustain;
            let mut release_ms = starting_release_ms;
            let mut rates = starting_rates;
            let mut event_index = 0_usize;
            for (frame, slot) in output.iter_mut().enumerate() {
                while let Some(event) = events.get(event_index) {
                    if event.frame() as usize > frame {
                        break;
                    }
                    match *event {
                        Event::Parameter { parameter, value, .. } if value.is_finite() => {
                            if parameter == GATE {
                                if value >= 0.5 {
                                    if !gate {
                                        gate = true;
                                        if matches!(stage, Stage::Idle | Stage::Release) {
                                            stage = Stage::Attack;
                                        }
                                    }
                                } else if gate {
                                    gate = false;
                                    if stage != Stage::Idle {
                                        stage = Stage::Release;
                                    }
                                }
                            } else if parameter == ATTACK {
                                attack_ms = clamp_time(value, attack_ms);
                            } else if parameter == DECAY {
                                decay_ms = clamp_time(value, decay_ms);
                            } else if parameter == SUSTAIN {
                                sustain_percent = value.clamp(0.0, 100.0);
                            } else if parameter == RELEASE {
                                release_ms = clamp_time(value, release_ms);
                            }
                            if parameter != GATE {
                                rates = envelope_rates(
                                    attack_ms,
                                    decay_ms,
                                    sustain_percent,
                                    release_ms,
                                    self.sample_rate,
                                );
                            }
                        }
                        _ => {}
                    }
                    event_index += 1;
                }

                (stage, level) = advance(stage, level, rates, self.sustain_coefficient);
                let sample = input.get(frame).copied().unwrap_or(0.0);
                *slot = sample * level;
            }
            self.attack_ms = attack_ms;
            self.decay_ms = decay_ms;
            self.sustain_percent = sustain_percent;
            self.release_ms = release_ms;
            self.stage = stage;
            self.level = level;
            self.gate = gate;
        }
    }
}

fn clamp_time(milliseconds: f64, fallback: f64) -> f64 {
    if milliseconds.is_finite() {
        milliseconds.clamp(0.0, 60_000.0)
    } else {
        fallback
    }
}

fn envelope_rates(
    attack_ms: f64,
    decay_ms: f64,
    sustain_percent: f64,
    release_ms: f64,
    sample_rate: f64,
) -> Rates {
    let sustain = (sustain_percent / 100.0).clamp(0.0, 1.0);
    if sample_rate <= 0.0 || !sample_rate.is_finite() {
        return Rates {
            attack: 1.0,
            decay: 1.0,
            release: 1.0,
            sustain,
        };
    }
    let attack_samples = attack_ms * 0.001 * sample_rate;
    let decay_samples = decay_ms * 0.001 * sample_rate;
    let release_samples = release_ms * 0.001 * sample_rate;
    Rates {
        attack: if attack_samples <= 0.0 {
            1.0
        } else {
            1.0 / attack_samples
        },
        decay: if decay_samples <= 0.0 {
            1.0
        } else {
            (1.0 - sustain) / decay_samples
        },
        release: if release_samples <= 0.0 {
            1.0
        } else {
            1.0 / release_samples
        },
        sustain,
    }
}

fn advance(stage: Stage, level: f64, rates: Rates, sustain_coefficient: f64) -> (Stage, f64) {
    match stage {
        Stage::Idle => (Stage::Idle, 0.0),
        Stage::Attack => {
            let level = level + rates.attack;
            if level >= 1.0 {
                (Stage::Decay, 1.0)
            } else {
                (Stage::Attack, level)
            }
        }
        Stage::Decay => {
            if level <= rates.sustain {
                (Stage::Sustain, rates.sustain)
            } else {
                let level = level - rates.decay;
                if level <= rates.sustain {
                    (Stage::Sustain, rates.sustain)
                } else {
                    (Stage::Decay, level)
                }
            }
        }
        Stage::Sustain => {
            let level = level + (rates.sustain - level) * sustain_coefficient;
            if (level - rates.sustain).abs() < 1e-12 {
                (Stage::Sustain, rates.sustain)
            } else {
                (Stage::Sustain, level)
            }
        }
        Stage::Release => {
            let level = level - rates.release;
            if level <= 0.0 {
                (Stage::Idle, 0.0)
            } else {
                (Stage::Release, level)
            }
        }
    }
}
