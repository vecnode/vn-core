//! A sample-accurate ADSR envelope applied to every channel of a signal.

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::meter::{ModulationReadback, ModulationTap};
use crate::parameter::{
    ParameterChoice, ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale,
};
use crate::processor::{PrepareContext, ProcessContext, Processor};
use crate::smooth;
use crate::voice::VoiceActivity;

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
/// The delay before the attack starts, in milliseconds.
pub const DELAY: ParameterId = ParameterId::new(5);
/// The hold at full level after the attack and before the decay, in milliseconds.
pub const HOLD: ParameterId = ParameterId::new(6);
/// The curve amount, in percent: zero is linear and one hundred is the strongest curve.
pub const CURVE: ParameterId = ParameterId::new(7);

/// The number of modulation inputs an envelope with [`Envelope::with_modulation`] adds after
/// its audio channels.
pub const MODULATION_INPUT_COUNT: usize = 7;
/// The modulation input order: attack, decay, sustain, release, delay, hold, curve.
pub const MODULATION_PARAMETERS: [ParameterId; MODULATION_INPUT_COUNT] =
    [ATTACK, DECAY, SUSTAIN, RELEASE, DELAY, HOLD, CURVE];

const DEFAULT_ATTACK_MS: f64 = 5.0;
const DEFAULT_DECAY_MS: f64 = 200.0;
const DEFAULT_SUSTAIN_PERCENT: f64 = 100.0;
const DEFAULT_RELEASE_MS: f64 = 100.0;
const DEFAULT_DELAY_MS: f64 = 0.0;
const DEFAULT_HOLD_MS: f64 = 0.0;
const DEFAULT_CURVE_PERCENT: f64 = 0.0;
const TIME_MODULATION_MS: f64 = 5_000.0;
const MAX_TIME_MS: f64 = 60_000.0;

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

/// The parameters this node declares.
pub const PARAMETERS: &[ParameterDescriptor] = &[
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
        id: ATTACK,
        name: "Attack",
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
        name: "Decay",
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
        name: "Sustain",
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
    ParameterDescriptor {
        id: DELAY,
        name: "Delay",
        unit: "ms",
        default: DEFAULT_DELAY_MS,
        min: 0.0,
        max: 5_000.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: HOLD,
        name: "Hold",
        unit: "ms",
        default: DEFAULT_HOLD_MS,
        min: 0.0,
        max: 5_000.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: CURVE,
        name: "Curve",
        unit: "%",
        default: DEFAULT_CURVE_PERCENT,
        min: 0.0,
        max: 100.0,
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
    Delay,
    Attack,
    Hold,
    Decay,
    Sustain,
    Release,
}

#[derive(Debug, Clone, Copy)]
struct Rates {
    attack: f64,
    decay_coefficient: f64,
    release_coefficient: f64,
    sustain: f64,
    delay_ms: f64,
    hold_ms: f64,
    gamma: f64,
}

/// How close the decay stage must get to its target before the sustain stage takes over.
///
/// Helm's envelope stays in decay and keeps approaching the sustain asymptotically; this
/// threshold is two orders of magnitude below full scale, so the hand-off cannot be heard.
const DECAY_EPSILON: f64 = 1e-9;
/// The level at which the release stage has reached silence.
///
/// Helm keeps releasing asymptotically and kills a voice when its amplitude is within
/// `1e-16`; the same threshold ends the stage here so a voice can be recycled.
const RELEASE_EPSILON: f64 = 1e-16;
/// Helm's `CLOSE_ENOUGH` decay target: after the stated decay or release time the distance
/// to the target has shrunk to this fraction; the curve continues beyond it.
const CLOSE_ENOUGH: f64 = 1.0 / 256.0;

/// An ADSR envelope over the audio signal itself, with Helm's decay and release law.
///
/// The envelope follows the gate at the frame a [`GATE`] event arrives. Attack is linear and
/// reaches full level in its stated time, as in Helm. Decay and release are exponential: over
/// the stated time the distance to sustain (or to zero, for release) shrinks to `1/256` of its
/// starting value, so `200 ms` of decay and `150 ms` of release give the same shape as
/// Helm rather than a straight ramp. Decay stops at the sustain level and release stops at
/// silence (`1e-16`). Starting a segment from a lower level therefore finishes proportionally
/// sooner. A gate change during a segment retriggers attack or starts release from the
/// current level, so there is no step in the envelope. The optional [`CURVE`] parameter
/// shapes the output level; it is not part of Helm's envelope and defaults to linear. The
/// sustain level is smoothed so a live sustain change glides instead of jumping.
#[derive(Debug)]
pub struct Envelope {
    channels: usize,
    attack_ms: f64,
    decay_ms: f64,
    sustain_percent: f64,
    release_ms: f64,
    delay_ms: f64,
    hold_ms: f64,
    curve_percent: f64,
    sample_rate: f64,
    sustain_coefficient: f64,
    stage: Stage,
    stage_elapsed_ms: f64,
    level: f64,
    gate: bool,
    modulation_inputs: bool,
    readback: Option<ModulationTap>,
    activity: Option<VoiceActivity>,
    activity_sets: bool,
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
            delay_ms: DEFAULT_DELAY_MS,
            hold_ms: DEFAULT_HOLD_MS,
            curve_percent: DEFAULT_CURVE_PERCENT,
            sample_rate: 0.0,
            sustain_coefficient: 1.0,
            stage: Stage::Idle,
            stage_elapsed_ms: 0.0,
            level: 0.0,
            gate: false,
            modulation_inputs: false,
            readback: None,
            activity: None,
            activity_sets: true,
        }
    }

    /// Publish this envelope's latest block level into `readback` at `voice` and `source`.
    ///
    /// The published value is the shaped `0..=1` envelope level, before it multiplies the audio
    /// input. The source is a matrix-source slot such as
    /// [`MODULATION_SOURCE_FILTER_ENVELOPE`](crate::MODULATION_SOURCE_FILTER_ENVELOPE). A bad
    /// index disables the write. The write is an atomic store and allocates nothing.
    #[must_use]
    pub fn with_readback(mut self, readback: ModulationReadback, voice: usize, source: usize) -> Self {
        self.readback = readback.tap(voice, source);
        self
    }

    /// Publish this envelope's activity to the built-in voice chain's oscillator gate.
    ///
    /// The flag is true while the envelope is outside its idle stage, so an amplitude envelope
    /// that has finished its release wakes no oscillator until the next gate. A custom voice
    /// template is not given this handle; only the default templates wire it.
    pub(crate) fn with_activity(mut self, activity: VoiceActivity) -> Self {
        self.activity = Some(activity);
        self.activity_sets = true;
        self
    }

    /// Follow the built-in voice chain's activity without ever setting it.
    ///
    /// The filter and modulation envelopes stop rendering while the voice is idle but leave the
    /// flag's state to the amplitude envelope, so a longer modulation release cannot keep the
    /// voice awake after the amplitude has gone silent.
    pub(crate) fn with_follower_activity(mut self, activity: VoiceActivity) -> Self {
        self.activity = Some(activity);
        self.activity_sets = false;
        self
    }

    /// Add seven audio-rate modulation inputs after the audio channels.
    ///
    /// The inputs follow [`MODULATION_PARAMETERS`]: attack, decay, sustain, release, delay,
    /// hold and curve. A value is clamped to `-1..=1` and added as a fraction of the
    /// parameter's declared range (5000 ms for the time controls, 100 percentage points for
    /// sustain and curve), then the effective values are clamped to their normal ranges. The
    /// inputs are read per sample, so the envelope can follow the modulation matrix without a
    /// control-rate block delay.
    #[must_use]
    pub fn with_modulation(mut self) -> Self {
        self.modulation_inputs = true;
        self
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

    /// Start with a pre-attack delay in milliseconds.
    #[must_use]
    pub fn with_delay_ms(mut self, milliseconds: f64) -> Self {
        self.delay_ms = clamp_time(milliseconds, DEFAULT_DELAY_MS);
        self
    }

    /// Start with a hold at full level after the attack, in milliseconds.
    #[must_use]
    pub fn with_hold_ms(mut self, milliseconds: f64) -> Self {
        self.hold_ms = clamp_time(milliseconds, DEFAULT_HOLD_MS);
        self
    }

    /// Start with a curve amount in percent: zero is linear.
    #[must_use]
    pub fn with_curve_percent(mut self, percent: f64) -> Self {
        self.curve_percent = if percent.is_finite() {
            percent.clamp(0.0, 100.0)
        } else {
            DEFAULT_CURVE_PERCENT
        };
        self
    }

    /// The current envelope level, after the curve shaping, for diagnostics and tests.
    #[must_use]
    pub fn level(&self) -> f64 {
        shape_level(self.level, curve_gamma(self.curve_percent))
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
            + if self.modulation_inputs {
                MODULATION_INPUT_COUNT
            } else {
                0
            }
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
            DELAY => Some(self.delay_ms),
            HOLD => Some(self.hold_ms),
            CURVE => Some(self.curve_percent),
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
        self.stage_elapsed_ms = 0.0;
        self.level = 0.0;
        self.gate = false;
        if let Some(activity) = &self.activity {
            activity.set(false);
        }
    }

    fn reset(&mut self) {
        self.stage = Stage::Idle;
        self.stage_elapsed_ms = 0.0;
        self.level = 0.0;
        if let Some(activity) = &self.activity {
            activity.set(false);
        }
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
        if let Some(activity) = &self.activity
            && !activity.is_active()
            && matches!(self.stage, Stage::Idle)
            && !self.gate
        {
            let opening = events.iter().any(|event| {
                let Event::Parameter { parameter, value, .. } = *event;
                parameter == GATE && value.is_finite() && value >= 0.5
            });
            if opening && self.activity_sets {
                activity.set(true);
            } else {
                for event in events {
                    let Event::Parameter { parameter, value, .. } = *event;
                    if !value.is_finite() {
                        continue;
                    }
                    if parameter == ATTACK {
                        self.attack_ms = clamp_time(value, self.attack_ms);
                    } else if parameter == DECAY {
                        self.decay_ms = clamp_time(value, self.decay_ms);
                    } else if parameter == SUSTAIN {
                        self.sustain_percent = value.clamp(0.0, 100.0);
                    } else if parameter == RELEASE {
                        self.release_ms = clamp_time(value, self.release_ms);
                    } else if parameter == DELAY {
                        self.delay_ms = clamp_time(value, self.delay_ms);
                    } else if parameter == HOLD {
                        self.hold_ms = clamp_time(value, self.hold_ms);
                    } else if parameter == CURVE {
                        self.curve_percent = value.clamp(0.0, 100.0);
                    }
                }
                for channel in 0..channels {
                    if let Some(output) = outputs.channel_mut(channel) {
                        output.fill(0.0);
                    }
                }
                return;
            }
        }
        let starting_stage = if self.gate && matches!(self.stage, Stage::Idle) {
            if self.delay_ms > 0.0 {
                Stage::Delay
            } else {
                Stage::Attack
            }
        } else {
            self.stage
        };
        let starting_level = self.level;
        let starting_elapsed_ms = self.stage_elapsed_ms;
        let starting_gate = self.gate;
        let starting_attack_ms = self.attack_ms;
        let starting_decay_ms = self.decay_ms;
        let starting_sustain = self.sustain_percent;
        let starting_release_ms = self.release_ms;
        let starting_delay_ms = self.delay_ms;
        let starting_hold_ms = self.hold_ms;
        let starting_curve = self.curve_percent;
        let starting_rates = envelope_rates(
            starting_attack_ms,
            starting_decay_ms,
            starting_sustain,
            starting_release_ms,
            starting_delay_ms,
            starting_hold_ms,
            starting_curve,
            self.sample_rate,
        );
        let delta_ms = if self.sample_rate > 0.0 {
            1_000.0 / self.sample_rate
        } else {
            0.0
        };
        let modulation_attack = modulation_channel(inputs, self.channels, 0, self.modulation_inputs);
        let modulation_decay = modulation_channel(inputs, self.channels, 1, self.modulation_inputs);
        let modulation_sustain = modulation_channel(inputs, self.channels, 2, self.modulation_inputs);
        let modulation_release = modulation_channel(inputs, self.channels, 3, self.modulation_inputs);
        let modulation_delay = modulation_channel(inputs, self.channels, 4, self.modulation_inputs);
        let modulation_hold = modulation_channel(inputs, self.channels, 5, self.modulation_inputs);
        let modulation_curve = modulation_channel(inputs, self.channels, 6, self.modulation_inputs);

        for channel in 0..channels {
            let Some(input) = inputs.channel(channel) else {
                continue;
            };
            let Some(output) = outputs.channel_mut(channel) else {
                continue;
            };
            let mut stage = starting_stage;
            let mut level = starting_level;
            let mut elapsed_ms = starting_elapsed_ms;
            let mut gate = starting_gate;
            let mut attack_ms = starting_attack_ms;
            let mut decay_ms = starting_decay_ms;
            let mut sustain_percent = starting_sustain;
            let mut release_ms = starting_release_ms;
            let mut delay_ms = starting_delay_ms;
            let mut hold_ms = starting_hold_ms;
            let mut curve_percent = starting_curve;
            let mut rates = starting_rates;
            let mut last_attack_ms = starting_attack_ms;
            let mut last_decay_ms = starting_decay_ms;
            let mut last_sustain = starting_sustain;
            let mut last_release_ms = starting_release_ms;
            let mut last_delay_ms = starting_delay_ms;
            let mut last_hold_ms = starting_hold_ms;
            let mut last_curve = starting_curve;
            let mut last_level = 0.0;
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
                                            stage = if delay_ms > 0.0 {
                                                Stage::Delay
                                            } else {
                                                Stage::Attack
                                            };
                                            elapsed_ms = 0.0;
                                        }
                                    }
                                } else if gate {
                                    gate = false;
                                    if stage != Stage::Idle {
                                        stage = Stage::Release;
                                        elapsed_ms = 0.0;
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
                            } else if parameter == DELAY {
                                delay_ms = clamp_time(value, delay_ms);
                            } else if parameter == HOLD {
                                hold_ms = clamp_time(value, hold_ms);
                            } else if parameter == CURVE {
                                curve_percent = value.clamp(0.0, 100.0);
                            }
                        }
                        _ => {}
                    }
                    event_index += 1;
                }

                let effective_attack_ms = (attack_ms
                    + modulation_value(modulation_attack, frame) * TIME_MODULATION_MS)
                    .clamp(0.0, MAX_TIME_MS);
                let effective_decay_ms = (decay_ms
                    + modulation_value(modulation_decay, frame) * TIME_MODULATION_MS)
                    .clamp(0.0, MAX_TIME_MS);
                let effective_sustain =
                    (sustain_percent + modulation_value(modulation_sustain, frame) * 100.0).clamp(0.0, 100.0);
                let effective_release_ms = (release_ms
                    + modulation_value(modulation_release, frame) * TIME_MODULATION_MS)
                    .clamp(0.0, MAX_TIME_MS);
                let effective_delay_ms = (delay_ms
                    + modulation_value(modulation_delay, frame) * TIME_MODULATION_MS)
                    .clamp(0.0, MAX_TIME_MS);
                let effective_hold_ms = (hold_ms
                    + modulation_value(modulation_hold, frame) * TIME_MODULATION_MS)
                    .clamp(0.0, MAX_TIME_MS);
                let effective_curve =
                    (curve_percent + modulation_value(modulation_curve, frame) * 100.0).clamp(0.0, 100.0);
                let changed = (effective_attack_ms - last_attack_ms).abs() > 1e-12
                    || (effective_decay_ms - last_decay_ms).abs() > 1e-12
                    || (effective_sustain - last_sustain).abs() > 1e-12
                    || (effective_release_ms - last_release_ms).abs() > 1e-12
                    || (effective_delay_ms - last_delay_ms).abs() > 1e-12
                    || (effective_hold_ms - last_hold_ms).abs() > 1e-12
                    || (effective_curve - last_curve).abs() > 1e-12;
                if changed {
                    rates = envelope_rates(
                        effective_attack_ms,
                        effective_decay_ms,
                        effective_sustain,
                        effective_release_ms,
                        effective_delay_ms,
                        effective_hold_ms,
                        effective_curve,
                        self.sample_rate,
                    );
                    last_attack_ms = effective_attack_ms;
                    last_decay_ms = effective_decay_ms;
                    last_sustain = effective_sustain;
                    last_release_ms = effective_release_ms;
                    last_delay_ms = effective_delay_ms;
                    last_hold_ms = effective_hold_ms;
                    last_curve = effective_curve;
                }

                (stage, level, elapsed_ms) = advance(
                    stage,
                    level,
                    rates,
                    self.sustain_coefficient,
                    elapsed_ms,
                    delta_ms,
                );
                let sample = input.get(frame).copied().unwrap_or(0.0);
                last_level = shape_level(level, rates.gamma);
                *slot = sample * last_level;
            }
            if channel == 0
                && let Some(readback) = &self.readback
            {
                readback.write(last_level);
            }
            self.attack_ms = attack_ms;
            self.decay_ms = decay_ms;
            self.sustain_percent = sustain_percent;
            self.release_ms = release_ms;
            self.delay_ms = delay_ms;
            self.hold_ms = hold_ms;
            self.curve_percent = curve_percent;
            self.stage = stage;
            self.stage_elapsed_ms = elapsed_ms;
            self.level = level;
            self.gate = gate;
        }
        if self.activity_sets
            && let Some(activity) = &self.activity
        {
            activity.set(!matches!(self.stage, Stage::Idle));
        }
    }
}

fn clamp_time(milliseconds: f64, fallback: f64) -> f64 {
    if milliseconds.is_finite() {
        milliseconds.clamp(0.0, MAX_TIME_MS)
    } else {
        fallback
    }
}

fn modulation_channel(inputs: InputBlock<'_>, base: usize, index: usize, enabled: bool) -> Option<&[f64]> {
    if enabled {
        inputs.channel(base + index)
    } else {
        None
    }
}

fn modulation_value(signal: Option<&[f64]>, frame: usize) -> f64 {
    signal
        .and_then(|channel| channel.get(frame).copied())
        .filter(|value| value.is_finite())
        .unwrap_or(0.0)
        .clamp(-1.0, 1.0)
}

fn envelope_rates(
    attack_ms: f64,
    decay_ms: f64,
    sustain_percent: f64,
    release_ms: f64,
    delay_ms: f64,
    hold_ms: f64,
    curve_percent: f64,
    sample_rate: f64,
) -> Rates {
    let gamma = curve_gamma(curve_percent);
    // The state is linear progress; the curve shapes the output. Solving the inverse at the
    // sustain target keeps the sustain level exact for every curve.
    let sustain = (sustain_percent / 100.0).clamp(0.0, 1.0).powf(1.0 / gamma);
    if sample_rate <= 0.0 || !sample_rate.is_finite() {
        return Rates {
            attack: 1.0,
            decay_coefficient: 0.0,
            release_coefficient: 0.0,
            sustain,
            delay_ms,
            hold_ms,
            gamma,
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
        decay_coefficient: decay_coefficient(decay_samples),
        release_coefficient: decay_coefficient(release_samples),
        sustain,
        delay_ms,
        hold_ms,
        gamma,
    }
}

/// Helm's per-sample decay multiplier: `CLOSE_ENOUGH^(1 / samples)`.
///
/// A segment no longer than one sample snaps to its target, which is what Helm's
/// `SampleDecayLookup::sampleDecayLookup` returns for a sample length at or below one.
fn decay_coefficient(samples: f64) -> f64 {
    if !samples.is_finite() || samples <= 1.0 {
        0.0
    } else {
        CLOSE_ENOUGH.powf(1.0 / samples)
    }
}

fn curve_gamma(percent: f64) -> f64 {
    let percent = if percent.is_finite() {
        percent.clamp(0.0, 100.0)
    } else {
        DEFAULT_CURVE_PERCENT
    };
    1.0 + 3.0 * (percent / 100.0)
}

fn shape_level(level: f64, gamma: f64) -> f64 {
    if !level.is_finite() || level <= 0.0 {
        0.0
    } else {
        level.clamp(0.0, 1.0).powf(gamma)
    }
}

fn advance(
    stage: Stage,
    level: f64,
    rates: Rates,
    sustain_coefficient: f64,
    elapsed_ms: f64,
    delta_ms: f64,
) -> (Stage, f64, f64) {
    match stage {
        Stage::Idle => (Stage::Idle, 0.0, 0.0),
        Stage::Delay => {
            let elapsed = elapsed_ms + delta_ms;
            if elapsed >= rates.delay_ms {
                (Stage::Attack, level, 0.0)
            } else {
                (Stage::Delay, level, elapsed)
            }
        }
        Stage::Attack => {
            let level = level + rates.attack;
            if level >= 1.0 {
                if rates.hold_ms > 0.0 {
                    (Stage::Hold, 1.0, 0.0)
                } else {
                    (Stage::Decay, 1.0, 0.0)
                }
            } else {
                (Stage::Attack, level, 0.0)
            }
        }
        Stage::Hold => {
            let elapsed = elapsed_ms + delta_ms;
            if elapsed >= rates.hold_ms {
                (Stage::Decay, level, 0.0)
            } else {
                (Stage::Hold, level, elapsed)
            }
        }
        Stage::Decay => {
            let level = rates.sustain + (level - rates.sustain) * rates.decay_coefficient;
            if level <= rates.sustain + DECAY_EPSILON {
                (Stage::Sustain, rates.sustain, 0.0)
            } else {
                (Stage::Decay, level, 0.0)
            }
        }
        Stage::Sustain => {
            let level = level + (rates.sustain - level) * sustain_coefficient;
            if (level - rates.sustain).abs() < 1e-12 {
                (Stage::Sustain, rates.sustain, 0.0)
            } else {
                (Stage::Sustain, level, 0.0)
            }
        }
        Stage::Release => {
            let level = level * rates.release_coefficient;
            if level <= RELEASE_EPSILON {
                (Stage::Idle, 0.0, 0.0)
            } else {
                (Stage::Release, level, 0.0)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::NodeId;

    fn render(envelope: &mut Envelope, frames: usize, events: &[Event]) -> Vec<f64> {
        let input = vec![1.0; frames];
        let mut output = vec![0.0; frames];
        envelope.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: frames,
            },
            InputBlock::new(&input, 1, frames, frames),
            OutputBlock::new(&mut output, 1, frames, frames),
            events,
        );
        output
    }

    fn prepared(envelope: Envelope) -> Envelope {
        let mut envelope = envelope;
        envelope.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block_frames: 4_096,
        });
        envelope
    }

    #[test]
    fn delay_holds_silence_before_the_attack_starts() {
        let mut envelope = prepared(
            Envelope::new(1)
                .with_attack_ms(0.0)
                .with_decay_ms(0.0)
                .with_release_ms(0.0)
                .with_delay_ms(10.0),
        );
        let gate = Event::parameter(NodeId::new(0), GATE, 0, 1.0);
        let output = render(&mut envelope, 600, &[gate]);
        // 10 ms at 48 kHz is 480 frames.
        assert!(output[..479].iter().all(|sample| *sample == 0.0));
        assert!((output[488] - 1.0).abs() < 1e-9, "late attack: {}", output[488]);
        assert!((output[599] - 1.0).abs() < 1e-9);
    }

    #[test]
    fn hold_keeps_full_level_between_attack_and_decay() {
        let mut envelope = prepared(
            Envelope::new(1)
                .with_attack_ms(0.0)
                .with_hold_ms(10.0)
                .with_decay_ms(10.0)
                .with_sustain_percent(0.0)
                .with_release_ms(0.0),
        );
        let gate = Event::parameter(NodeId::new(0), GATE, 0, 1.0);
        let output = render(&mut envelope, 1_200, &[gate]);
        // The attack finishes immediately; the hold lasts about 480 frames.
        assert!((output[1] - 1.0).abs() < 1e-9);
        assert!((output[400] - 1.0).abs() < 1e-9);
        // Helm's exponential decay has shrunk to 1/sqrt(256) of its starting distance at
        // half the stated decay time, not to half the level.
        let midpoint = output[480 + 240];
        assert!(
            (midpoint - 256.0_f64.powf(-0.5)).abs() < 1e-3,
            "decay midpoint {midpoint}"
        );
        // 1.5 decay times after the hold, the exponential has reached 1/4096 of full scale.
        assert!(output[1_199].abs() < 1e-3, "late decay: {}", output[1_199]);
    }

    #[test]
    fn decay_and_release_follow_helms_exponential_law() {
        let mut envelope = prepared(
            Envelope::new(1)
                .with_attack_ms(0.0)
                .with_decay_ms(200.0)
                .with_sustain_percent(50.0)
                .with_release_ms(150.0),
        );
        let frames = 24_000;
        let gate_on = Event::parameter(NodeId::new(0), GATE, 0, 1.0);
        let gate_off = Event::parameter(NodeId::new(0), GATE, 9_600, 0.0);
        let output = render(&mut envelope, frames, &[gate_on, gate_off]);
        // The level is under attack immediately; decay then approaches sustain exponentially.
        assert!((output[0] - 1.0).abs() < 1e-12);
        // 200 ms of decay reaches 1/256 of the distance to the 50% sustain level.
        let decay_time_sample = output[9_599];
        assert!(
            (decay_time_sample - (0.5 + 0.5 / 256.0)).abs() < 1e-3,
            "level after the stated decay time: {decay_time_sample}"
        );
        // Decay reaches +1 dB of the sustain level in about 75.9 ms at 48 kHz.
        let plus_one_db = 0.5 * 10.0_f64.powf(1.0 / 20.0);
        let decay_to_plus_one = output[..9_600]
            .iter()
            .position(|level| *level <= plus_one_db)
            .expect("the decay reaches +1 dB of sustain");
        let decay_ratio = (plus_one_db - 0.5) / (1.0 - 0.5);
        let expected_decay = (-decay_ratio.ln() / 256.0_f64.ln() * 9_600.0).round() as usize;
        assert!(
            decay_to_plus_one.abs_diff(expected_decay) <= 50,
            "decay to +1 dB at sample {decay_to_plus_one}, expected about {expected_decay}"
        );
        // Release from sustain reaches -40 dB of sustain in 0.8305 release times
        // (124.6 ms for a 150 ms release), not in the 74.3 ms a linear ramp would take.
        let minus_forty_db = 0.5 * 10.0_f64.powf(-40.0 / 20.0);
        let release_to_minus_forty = output[9_600..]
            .iter()
            .position(|level| *level <= minus_forty_db)
            .map(|offset| offset + 9_600)
            .expect("the release reaches -40 dB of sustain");
        let release_ratio = minus_forty_db / 0.5;
        let expected_release = 9_600 + (-release_ratio.ln() / 256.0_f64.ln() * 7_200.0).round() as usize;
        assert!(
            release_to_minus_forty.abs_diff(expected_release) <= 100,
            "release to -40 dB at sample {release_to_minus_forty}, expected about {expected_release}"
        );
    }

    #[test]
    fn a_modulation_input_adds_the_declared_parameter_range() {
        let mut envelope = prepared(Envelope::new(1).with_attack_ms(100.0).with_modulation());
        let frames = 4_096;
        let mut data = vec![1.0; frames];
        data.extend(std::iter::repeat_n(0.5, frames));
        for _ in 0..6 {
            data.extend(std::iter::repeat_n(0.0, frames));
        }
        let mut output = vec![0.0; frames];
        envelope.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: frames,
            },
            InputBlock::new(&data, 8, frames, frames),
            OutputBlock::new(&mut output, 1, frames, frames),
            &[Event::parameter(NodeId::new(0), GATE, 0, 1.0)],
        );
        // A +0.5 attack input adds 2500 ms to the base 100 ms; at 85 ms the linear ramp is low.
        assert!(
            output[frames - 1] < 0.1,
            "modulated attack: {}",
            output[frames - 1]
        );
        assert!(output.iter().all(|sample| sample.is_finite()));
    }

    #[test]
    fn the_readback_is_the_control_level_not_the_audio_output() {
        let readback = ModulationReadback::new(1);
        let mut envelope = prepared(
            Envelope::new(1)
                .with_attack_ms(0.0)
                .with_decay_ms(0.0)
                .with_sustain_percent(100.0)
                .with_release_ms(0.0)
                .with_readback(readback.clone(), 0, crate::MODULATION_SOURCE_AMPLITUDE_ENVELOPE),
        );
        let frames = 16;
        let input = vec![0.25; frames];
        let mut output = vec![0.0; frames];
        envelope.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: frames,
            },
            InputBlock::new(&input, 1, frames, frames),
            OutputBlock::new(&mut output, 1, frames, frames),
            &[Event::parameter(NodeId::new(0), GATE, 0, 1.0)],
        );
        assert!(output.iter().all(|sample| (*sample - 0.25).abs() < 1e-12));
        assert!(
            (readback.value(crate::MODULATION_SOURCE_AMPLITUDE_ENVELOPE) - 1.0).abs() < 1e-12,
            "the readback must publish the level, not the audio-scaled output"
        );
    }

    #[test]
    fn curve_shapes_the_output_but_preserves_the_sustain_level() {
        let mut envelope = prepared(
            Envelope::new(1)
                .with_attack_ms(100.0)
                .with_decay_ms(0.0)
                .with_sustain_percent(50.0)
                .with_release_ms(0.0)
                .with_curve_percent(100.0),
        );
        let gate = Event::parameter(NodeId::new(0), GATE, 0, 1.0);
        let output = render(&mut envelope, 4_820, &[gate]);
        // At half the attack time the raw progress is 0.5 and the curve gamma is 4.
        let half = 2_400;
        assert!(
            (output[half] - 0.5_f64.powi(4)).abs() < 0.002,
            "half-attack curve sample {}",
            output[half]
        );
        assert!((output[4_819] - 0.5).abs() < 1e-6, "sustain {}", output[4_819]);
    }
}
