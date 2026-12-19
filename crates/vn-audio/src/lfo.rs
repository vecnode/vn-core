//! A low-frequency oscillator for modulation.
//!
//! The LFO has optional audio-rate rate and depth inputs, one output per requested channel, the
//! same waveform on every channel, and a bounded, allocation-free render path. A modulation
//! matrix can route its output to a target parameter at a sample-accurate application point.
//!
//! The output is bipolar `-1..=1`, scaled by the depth percentage. The rate and depth move
//! through short one-pole smoothers, and a waveform change crossfades over the same kind of
//! short one-pole window as [`crate::Signal`]. Sample-and-hold is deterministic per node and
//! per channel, seeded by [`Lfo::with_seed`], so a rendered block is repeatable and no clock or
//! random device is read.

use std::f64::consts::{PI, TAU};

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::meter::{ModulationReadback, ModulationTap};
use crate::osc::OscWaveform;
use crate::parameter::{
    ParameterChoice, ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale,
};
use crate::processor::{PrepareContext, ProcessContext, Processor};
use crate::smooth;
use crate::voice::VoiceActivity;

/// The waveform parameter. Its value is a [`LfoWaveform::code`].
pub const WAVEFORM: ParameterId = ParameterId::new(0);
/// The rate parameter, in hertz.
pub const RATE: ParameterId = ParameterId::new(1);
/// The depth parameter, in percent of full scale.
pub const DEPTH: ParameterId = ParameterId::new(2);
/// The initial phase offset, in percent of a cycle.
pub const PHASE: ParameterId = ParameterId::new(3);
/// A trigger-like reset switch: an event at or above `0.5` restarts the phase and random state.
pub const RESET: ParameterId = ParameterId::new(4);

/// The rate modulation input's range, in octaves around the base rate.
pub const RATE_MODULATION_OCTAVES: f64 = 4.0;
/// The depth modulation input's range, in percentage points.
pub const DEPTH_MODULATION_PERCENT: f64 = 100.0;

/// An LFO parameter that a routed modulation input can drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LfoModulationTarget {
    /// The LFO rate.
    Frequency,
    /// The LFO depth (amplitude).
    Amplitude,
}

impl LfoModulationTarget {
    /// Every LFO modulation target, in input order.
    pub const ALL: [Self; 2] = [Self::Frequency, Self::Amplitude];

    /// The stable position in the input order.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// The LFO modulation inputs enabled on one node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LfoModulationInputs {
    mask: u32,
}

impl LfoModulationInputs {
    /// No modulation inputs.
    #[must_use]
    pub const fn none() -> Self {
        Self { mask: 0 }
    }

    /// Enable one target.
    #[must_use]
    pub const fn with(mut self, target: LfoModulationTarget) -> Self {
        self.mask |= 1 << target.index();
        self
    }

    /// Whether a target is enabled.
    #[must_use]
    pub const fn contains(self, target: LfoModulationTarget) -> bool {
        self.mask & (1 << target.index()) != 0
    }

    /// How many inputs are enabled.
    #[must_use]
    pub const fn count(self) -> usize {
        self.mask.count_ones() as usize
    }

    /// Whether no input is enabled.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.mask == 0
    }

    /// The input channel of an enabled target, in catalogue order.
    #[must_use]
    pub fn input_index(self, target: LfoModulationTarget) -> Option<usize> {
        if !self.contains(target) {
            return None;
        }
        let mut index = 0;
        for candidate in LfoModulationTarget::ALL {
            if self.contains(candidate) {
                if candidate == target {
                    return Some(index);
                }
                index += 1;
            }
        }
        None
    }
}

const WAVEFORM_COUNT: usize = 13;
const DEFAULT_RATE_HZ: f64 = 1.0;
const MIN_RATE_HZ: f64 = 0.01;
const MAX_RATE_HZ: f64 = 20.0;
const DEFAULT_DEPTH_PERCENT: f64 = 100.0;
const DEFAULT_SEED: u64 = 0x4C46_4F31_5EED_1234;

const WAVEFORM_CHOICES: &[ParameterChoice] = &[
    ParameterChoice {
        value: 0.0,
        label: "Sine",
    },
    ParameterChoice {
        value: 1.0,
        label: "Triangle",
    },
    ParameterChoice {
        value: 2.0,
        label: "Square",
    },
    ParameterChoice {
        value: 3.0,
        label: "Saw down",
    },
    ParameterChoice {
        value: 4.0,
        label: "Sawtooth",
    },
    ParameterChoice {
        value: 5.0,
        label: "Three step",
    },
    ParameterChoice {
        value: 6.0,
        label: "Four step",
    },
    ParameterChoice {
        value: 7.0,
        label: "Eight step",
    },
    ParameterChoice {
        value: 8.0,
        label: "Three pyramid",
    },
    ParameterChoice {
        value: 9.0,
        label: "Five pyramid",
    },
    ParameterChoice {
        value: 10.0,
        label: "Nine pyramid",
    },
    ParameterChoice {
        value: 11.0,
        label: "Sample and hold",
    },
    ParameterChoice {
        value: 12.0,
        label: "Smooth random",
    },
];

const RESET_CHOICES: &[ParameterChoice] = &[
    ParameterChoice {
        value: 0.0,
        label: "Off",
    },
    ParameterChoice {
        value: 1.0,
        label: "On",
    },
];

/// The parameters this node declares.
pub const PARAMETERS: &[ParameterDescriptor] = &[
    ParameterDescriptor {
        id: WAVEFORM,
        name: "Waveform",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 12.0,
        kind: ParameterKind::Choice,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: WAVEFORM_CHOICES,
    },
    ParameterDescriptor {
        id: RATE,
        name: "Rate",
        unit: "Hz",
        default: DEFAULT_RATE_HZ,
        min: MIN_RATE_HZ,
        max: MAX_RATE_HZ,
        kind: ParameterKind::Number,
        scale: ParameterScale::Logarithmic,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: DEPTH,
        name: "Depth",
        unit: "%",
        default: DEFAULT_DEPTH_PERCENT,
        min: 0.0,
        max: 100.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: PHASE,
        name: "Phase",
        unit: "%",
        default: 0.0,
        min: 0.0,
        max: 100.0,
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

/// The shapes an [`Lfo`] can generate, in Helm's waveform order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LfoWaveform {
    /// A sine from `-1` to `+1`.
    #[default]
    Sine,
    /// A triangle from `-1` at phase zero to `+1` at half a cycle.
    Triangle,
    /// A square with a step at each half cycle.
    Square,
    /// A falling sawtooth from `+1` to `-1`.
    SawDown,
    /// A rising sawtooth from `-1` to `+1`.
    Sawtooth,
    /// A three-level staircase.
    ThreeStep,
    /// A four-level staircase.
    FourStep,
    /// An eight-level staircase.
    EightStep,
    /// A three-peak pyramid.
    ThreePyramid,
    /// A five-peak pyramid.
    FivePyramid,
    /// A nine-peak pyramid.
    NinePyramid,
    /// A deterministic value held for one cycle and replaced at the wrap.
    SampleAndHold,
    /// A deterministic value that eases from the previous hold to the next over the cycle.
    SmoothRandom,
}

impl LfoWaveform {
    /// Every waveform, in the order of its [`code`](Self::code).
    pub const ALL: [Self; WAVEFORM_COUNT] = [
        Self::Sine,
        Self::Triangle,
        Self::Square,
        Self::SawDown,
        Self::Sawtooth,
        Self::ThreeStep,
        Self::FourStep,
        Self::EightStep,
        Self::ThreePyramid,
        Self::FivePyramid,
        Self::NinePyramid,
        Self::SampleAndHold,
        Self::SmoothRandom,
    ];

    /// The numeric value a [`WAVEFORM`] event uses for this shape.
    #[must_use]
    pub const fn code(self) -> f64 {
        self as usize as f64
    }

    fn index(self) -> usize {
        self as usize
    }

    /// Decode a [`WAVEFORM`] event value; fractions round to the nearest shape.
    ///
    /// A non-finite value or a value outside the declared range is refused, so a bad event
    /// leaves the current shape alone.
    #[must_use]
    pub fn from_code(value: f64) -> Option<Self> {
        if !value.is_finite() {
            return None;
        }
        let index = value.round();
        if !(0.0..=(WAVEFORM_COUNT.saturating_sub(1) as f64)).contains(&index) {
            return None;
        }
        Self::ALL.get(index as usize).copied()
    }

    /// The shape at one wrapped phase with the current and previous hold values.
    fn value(self, phase: f64, hold: f64, previous: f64) -> f64 {
        match self {
            Self::Sine => (TAU * phase).sin(),
            Self::Triangle => 1.0 - 4.0 * (phase - 0.5).abs(),
            Self::Square => {
                if phase < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            Self::SawDown => 1.0 - 2.0 * phase,
            Self::Sawtooth => 2.0 * phase - 1.0,
            Self::ThreeStep => OscWaveform::ThreeStep.preview(phase, 0.5),
            Self::FourStep => OscWaveform::FourStep.preview(phase, 0.5),
            Self::EightStep => OscWaveform::EightStep.preview(phase, 0.5),
            Self::ThreePyramid => OscWaveform::ThreePyramid.preview(phase, 0.5),
            Self::FivePyramid => OscWaveform::FivePyramid.preview(phase, 0.5),
            Self::NinePyramid => OscWaveform::NinePyramid.preview(phase, 0.5),
            Self::SampleAndHold => hold,
            Self::SmoothRandom => {
                let t = (1.0 - (PI * phase).cos()) * 0.5;
                previous + (hold - previous) * t
            }
        }
    }

    /// A cheap shape sample for drawing; `phase` is measured in cycles, not wrapped.
    ///
    /// The preview has no depth, rate or smooth state. Periodic shapes repeat every cycle;
    /// the two random shapes use a deterministic hash per cycle so a view that draws several
    /// cycles shows the steps or the easing between them. A non-finite phase previews as zero.
    #[must_use]
    pub fn preview(self, phase: f64) -> f64 {
        if !phase.is_finite() {
            return 0.0;
        }
        let cycle = phase.floor();
        let within = phase - cycle;
        let index = (cycle as i64).rem_euclid(256) as u32;
        let previous_index = ((cycle as i64) - 1).rem_euclid(256) as u32;
        self.value(within, preview_hold(index), preview_hold(previous_index))
    }
}

fn preview_hold(index: u32) -> f64 {
    let mut hash = index.wrapping_mul(0x9E37_79B9) ^ 0x4C46_4F31;
    hash ^= hash >> 16;
    hash = hash.wrapping_mul(0x7FEB_352D);
    hash ^= hash >> 15;
    hash = hash.wrapping_mul(0x846C_A68B);
    hash ^= hash >> 16;
    f64::from(hash & 0xFFFF) / 32_767.5 - 1.0
}

/// A low-frequency oscillator that copies the same waveform to every output channel.
#[derive(Debug)]
pub struct Lfo {
    channels: usize,
    rate_target: f64,
    rate_current: f64,
    depth_target: f64,
    depth_current: f64,
    phase_offset_target: f64,
    phase_offset_current: f64,
    rate_modulation: bool,
    depth_modulation: bool,
    waveform: LfoWaveform,
    mix: [f64; WAVEFORM_COUNT],
    phase: f64,
    smoothing_seconds: f64,
    smoothing_coefficient: f64,
    waveform_fade_seconds: f64,
    waveform_coefficient: f64,
    maximum_rate: f64,
    seed: u64,
    rng: Vec<u64>,
    sample_hold: Vec<f64>,
    previous_hold: Vec<f64>,
    readback: Option<ModulationTap>,
    activity: Option<VoiceActivity>,
}

impl Lfo {
    /// The parameters this node declares.
    pub const PARAMETERS: &'static [ParameterDescriptor] = PARAMETERS;

    /// An LFO over `channels` channels (at least one), starting with `waveform`.
    #[must_use]
    pub fn new(channels: usize, waveform: LfoWaveform) -> Self {
        let mut mix = [0.0; WAVEFORM_COUNT];
        mix[waveform.index()] = 1.0;
        Self {
            channels: channels.max(1),
            rate_target: DEFAULT_RATE_HZ,
            rate_current: DEFAULT_RATE_HZ,
            depth_target: DEFAULT_DEPTH_PERCENT,
            depth_current: DEFAULT_DEPTH_PERCENT,
            phase_offset_target: 0.0,
            phase_offset_current: 0.0,
            rate_modulation: false,
            depth_modulation: false,
            waveform,
            mix,
            phase: 0.0,
            smoothing_seconds: 0.005,
            smoothing_coefficient: 1.0,
            waveform_fade_seconds: 0.005,
            waveform_coefficient: 1.0,
            maximum_rate: MAX_RATE_HZ,
            seed: DEFAULT_SEED,
            rng: Vec::new(),
            sample_hold: Vec::new(),
            previous_hold: Vec::new(),
            readback: None,
            activity: None,
        }
    }

    /// Stop rendering while the built-in voice chain is idle.
    ///
    /// A per-voice LFO costs one node per voice even when no note is sounding; this flag lets
    /// it write silence and apply its parameter events without advancing its phase. The
    /// shared mono LFOs never get this flag.
    pub(crate) fn with_activity(mut self, activity: VoiceActivity) -> Self {
        self.activity = Some(activity);
        self
    }

    fn absorb_parameter_events(&mut self, events: &[Event]) {
        for event in events {
            let Event::Parameter { parameter, value, .. } = *event;
            if !value.is_finite() {
                continue;
            }
            match parameter {
                WAVEFORM => {
                    if let Some(waveform) = LfoWaveform::from_code(value) {
                        self.waveform = waveform;
                        self.snap_waveform();
                    }
                }
                RATE => {
                    self.rate_target = value.clamp(MIN_RATE_HZ, self.maximum_rate);
                    self.rate_current = self.rate_target;
                }
                DEPTH => {
                    self.depth_target = value.clamp(0.0, 100.0);
                    self.depth_current = self.depth_target;
                }
                PHASE => {
                    self.phase_offset_target = value.clamp(0.0, 100.0);
                    self.phase_offset_current = self.phase_offset_target;
                }
                RESET if value >= 0.5 => {
                    self.phase = 0.0;
                    self.seed_random();
                }
                _ => {}
            }
        }
    }

    /// Publish this LFO's latest block value into `readback` at `voice` and `source`.
    ///
    /// A `source` at or beyond [`MODULATION_SOURCE_COUNT`](crate::MODULATION_SOURCE_COUNT)
    /// disables the write. The write is an atomic store and allocates nothing.
    #[must_use]
    pub fn with_readback(mut self, readback: ModulationReadback, voice: usize, source: usize) -> Self {
        self.readback = readback.tap(voice, source);
        self
    }

    /// Set the rate/depth/phase smoother's time constant in seconds. Zero disables smoothing.
    #[must_use]
    pub fn with_smoothing_seconds(mut self, seconds: f64) -> Self {
        self.smoothing_seconds = seconds.max(0.0);
        self
    }

    /// Set the waveform crossfade's time constant in seconds. Zero switches on the next sample.
    #[must_use]
    pub fn with_waveform_fade_seconds(mut self, seconds: f64) -> Self {
        self.waveform_fade_seconds = seconds.max(0.0);
        self
    }

    /// Set the deterministic seed used by sample-and-hold.
    #[must_use]
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.seed = seed;
        self.seed_random();
        self
    }

    /// Add an audio-rate rate modulation input before the output channels.
    ///
    /// The input is normalised to `-1..=1` and multiplies the base rate by
    /// `2^(modulation * RATE_MODULATION_OCTAVES)`.
    #[must_use]
    pub fn with_rate_modulation(mut self) -> Self {
        self.rate_modulation = true;
        self
    }

    /// Add an audio-rate depth modulation input after the optional rate input.
    ///
    /// The input is normalised to `-1..=1` and adds
    /// [`DEPTH_MODULATION_PERCENT`] percentage points to the base depth.
    #[must_use]
    pub fn with_depth_modulation(mut self) -> Self {
        self.depth_modulation = true;
        self
    }

    /// The waveform the next [`WAVEFORM`] target reaches.
    #[must_use]
    pub fn waveform(&self) -> LfoWaveform {
        self.waveform
    }

    fn snap_waveform(&mut self) {
        self.mix = [0.0; WAVEFORM_COUNT];
        self.mix[self.waveform.index()] = 1.0;
    }

    fn seed_random(&mut self) {
        let channels = self
            .rng
            .len()
            .min(self.sample_hold.len())
            .min(self.previous_hold.len());
        for channel in 0..channels {
            let mut state = self.seed ^ (channel as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            if state == 0 {
                state = 1;
            }
            let value = next_random(&mut state);
            self.sample_hold[channel] = value;
            self.previous_hold[channel] = value;
            self.rng[channel] = state;
        }
    }
}

impl Processor for Lfo {
    fn input_channels(&self) -> usize {
        usize::from(self.rate_modulation) + usize::from(self.depth_modulation)
    }

    fn output_channels(&self) -> usize {
        self.channels
    }

    fn parameters(&self) -> &'static [ParameterDescriptor] {
        PARAMETERS
    }

    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        match parameter {
            WAVEFORM => Some(self.waveform.code()),
            RATE => Some(self.rate_target),
            DEPTH => Some(self.depth_target),
            PHASE => Some(self.phase_offset_target),
            RESET => Some(0.0),
            _ => None,
        }
    }

    fn prepare(&mut self, context: &PrepareContext) {
        self.smoothing_coefficient = smooth::coefficient(self.smoothing_seconds, context.sample_rate);
        self.waveform_coefficient = smooth::coefficient(self.waveform_fade_seconds, context.sample_rate);
        self.maximum_rate = if context.sample_rate.is_finite() && context.sample_rate > 0.0 {
            (context.sample_rate * 0.45).clamp(MIN_RATE_HZ, MAX_RATE_HZ)
        } else {
            MAX_RATE_HZ
        };
        self.rate_target = self.rate_target.clamp(MIN_RATE_HZ, self.maximum_rate);
        self.rate_current = self.rate_target;
        self.depth_target = self.depth_target.clamp(0.0, 100.0);
        self.depth_current = self.depth_target;
        self.phase_offset_target = self.phase_offset_target.clamp(0.0, 100.0);
        self.phase_offset_current = self.phase_offset_target;
        self.phase = 0.0;
        self.rng.resize(self.channels, 0);
        self.sample_hold.resize(self.channels, 0.0);
        self.previous_hold.resize(self.channels, 0.0);
        self.seed_random();
    }

    fn reset(&mut self) {
        self.rate_current = self.rate_target;
        self.depth_current = self.depth_target;
        self.phase_offset_current = self.phase_offset_target;
        self.phase = 0.0;
        self.snap_waveform();
        self.seed_random();
    }

    fn process(
        &mut self,
        context: &ProcessContext,
        inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[Event],
    ) {
        if !context.sample_rate.is_finite() || context.sample_rate <= 0.0 {
            return;
        }
        let rate_modulation = if self.rate_modulation {
            inputs.channel(0)
        } else {
            None
        };
        let depth_channel = usize::from(self.rate_modulation);
        let depth_modulation = if self.depth_modulation {
            inputs.channel(depth_channel)
        } else {
            None
        };
        let channels = self.channels.min(outputs.channels());
        if let Some(activity) = &self.activity
            && !activity.is_active()
        {
            self.absorb_parameter_events(events);
            for channel in 0..channels {
                if let Some(output) = outputs.channel_mut(channel) {
                    output.fill(0.0);
                }
            }
            return;
        }
        let starting_phase = self.phase;
        let starting_rate = self.rate_current;
        let starting_rate_target = self.rate_target;
        let starting_depth = self.depth_current;
        let starting_depth_target = self.depth_target;
        let starting_offset = self.phase_offset_current;
        let starting_offset_target = self.phase_offset_target;
        let starting_waveform = self.waveform;
        let starting_mix = self.mix;
        for channel in 0..channels {
            let Some(output) = outputs.channel_mut(channel) else {
                continue;
            };
            let mut phase = starting_phase;
            let mut rate = starting_rate;
            let mut rate_target = starting_rate_target;
            let mut depth = starting_depth;
            let mut depth_target = starting_depth_target;
            let mut offset = starting_offset;
            let mut offset_target = starting_offset_target;
            let mut target_waveform = starting_waveform;
            let mut mix = starting_mix;
            let mut rng_state = self.rng.get(channel).copied().unwrap_or(1);
            let mut sample_hold = self.sample_hold.get(channel).copied().unwrap_or(0.0);
            let mut previous_hold = self.previous_hold.get(channel).copied().unwrap_or(0.0);
            let mut last_value = 0.0;
            let mut event_index = 0_usize;
            for (frame, slot) in output.iter_mut().enumerate() {
                while let Some(event) = events.get(event_index) {
                    if event.frame() as usize > frame {
                        break;
                    }
                    match *event {
                        Event::Parameter { parameter, value, .. } if value.is_finite() => match parameter {
                            WAVEFORM => {
                                if let Some(waveform) = LfoWaveform::from_code(value) {
                                    target_waveform = waveform;
                                }
                            }
                            RATE => {
                                rate_target = value.clamp(MIN_RATE_HZ, self.maximum_rate);
                            }
                            DEPTH => {
                                depth_target = value.clamp(0.0, 100.0);
                            }
                            PHASE => {
                                offset_target = value.clamp(0.0, 100.0);
                            }
                            RESET if value >= 0.5 => {
                                phase = 0.0;
                                previous_hold = sample_hold;
                                sample_hold = next_random(&mut rng_state);
                            }
                            _ => {}
                        },
                        _ => {}
                    }
                    event_index += 1;
                }
                rate += (rate_target - rate) * self.smoothing_coefficient;
                depth += (depth_target - depth) * self.smoothing_coefficient;
                offset += (offset_target - offset) * self.smoothing_coefficient;
                let effective_rate = (rate
                    * 2.0_f64.powf(modulation_sample(rate_modulation, frame) * RATE_MODULATION_OCTAVES))
                .clamp(MIN_RATE_HZ, self.maximum_rate);
                let effective_depth = (depth
                    + modulation_sample(depth_modulation, frame) * DEPTH_MODULATION_PERCENT)
                    .clamp(0.0, 100.0);
                let advanced = phase + effective_rate / context.sample_rate;
                let wrapped = advanced >= 1.0;
                phase = advanced - advanced.floor();
                if wrapped {
                    previous_hold = sample_hold;
                    sample_hold = next_random(&mut rng_state);
                }
                let target_index = target_waveform.index();
                for (index, weight) in mix.iter_mut().enumerate() {
                    let goal = if index == target_index { 1.0 } else { 0.0 };
                    *weight += (goal - *weight) * self.waveform_coefficient;
                    if (*weight - goal).abs() < 1e-12 {
                        *weight = goal;
                    }
                }
                let shape_phase = (phase + offset / 100.0).fract();
                let mut value = 0.0;
                for (index, weight) in mix.iter().enumerate() {
                    let shape = LfoWaveform::ALL[index].value(shape_phase, sample_hold, previous_hold);
                    value += *weight * shape;
                }
                last_value = value * (effective_depth / 100.0);
                *slot = last_value;
            }
            if channel == 0
                && let Some(readback) = &self.readback
            {
                readback.write(last_value);
            }
            self.phase = phase;
            self.rate_current = rate;
            self.rate_target = rate_target;
            self.depth_current = depth;
            self.depth_target = depth_target;
            self.phase_offset_current = offset;
            self.phase_offset_target = offset_target;
            self.waveform = target_waveform;
            self.mix = mix;
            if let Some(state) = self.rng.get_mut(channel) {
                *state = rng_state;
            }
            if let Some(hold) = self.sample_hold.get_mut(channel) {
                *hold = sample_hold;
            }
            if let Some(hold) = self.previous_hold.get_mut(channel) {
                *hold = previous_hold;
            }
        }
    }
}

fn modulation_sample(signal: Option<&[f64]>, frame: usize) -> f64 {
    signal
        .and_then(|channel| channel.get(frame).copied())
        .filter(|value| value.is_finite())
        .unwrap_or(0.0)
        .clamp(-1.0, 1.0)
}

fn next_random(state: &mut u64) -> f64 {
    let mut value = *state;
    if value == 0 {
        value = 1;
    }
    value ^= value >> 12;
    value ^= value << 25;
    value ^= value >> 27;
    *state = value;
    let bits = value.wrapping_mul(0x2545_F491_4F6C_DD1D);
    let unit = (bits >> 11) as f64 / (1_u64 << 53) as f64;
    unit * 2.0 - 1.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::NodeId;

    fn prepared(waveform: LfoWaveform, rate: f64) -> Lfo {
        let mut lfo = Lfo::new(1, waveform)
            .with_smoothing_seconds(0.0)
            .with_waveform_fade_seconds(0.0);
        lfo.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block_frames: 64,
        });
        lfo.rate_target = rate;
        lfo.rate_current = rate;
        lfo
    }

    fn render(lfo: &mut Lfo, output: &mut [f64], events: &[Event]) {
        let frames = output.len();
        lfo.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: frames,
            },
            InputBlock::empty(frames),
            OutputBlock::new(output, 1, frames, frames),
            events,
        );
    }

    #[test]
    fn the_sine_lfo_matches_the_declared_rate() {
        let mut lfo = prepared(LfoWaveform::Sine, 10.0);
        lfo.depth_target = 100.0;
        lfo.depth_current = 100.0;
        let mut output = [0.0; 1_000];
        render(&mut lfo, &mut output, &[]);
        for (index, sample) in output.iter().enumerate() {
            let expected = (TAU * 10.0 * (index as f64 + 1.0) / 48_000.0).sin();
            assert!(
                (*sample - expected).abs() < 1e-9,
                "sample {index}: {sample} != {expected}"
            );
        }
    }

    #[test]
    fn depth_scales_the_output() {
        let mut lfo = prepared(LfoWaveform::Sine, 10.0);
        let event = Event::parameter(NodeId::new(0), DEPTH, 0, 50.0);
        let mut output = [0.0; 8];
        render(&mut lfo, &mut output, &[event]);
        let expected = (TAU * 10.0 / 48_000.0).sin() * 0.5;
        assert!((output[0] - expected).abs() < 1e-9);
    }

    #[test]
    fn the_phase_parameter_offsets_the_shape() {
        let mut lfo = prepared(LfoWaveform::Sine, 0.01);
        let event = Event::parameter(NodeId::new(0), PHASE, 0, 25.0);
        let mut output = [0.0; 1];
        render(&mut lfo, &mut output, &[event]);
        let expected = (TAU * (0.25 + 0.01 / 48_000.0)).sin();
        assert!((output[0] - expected).abs() < 1e-9);
    }

    #[test]
    fn all_waveforms_stay_finite_and_bounded() {
        for waveform in LfoWaveform::ALL {
            let mut lfo = prepared(waveform, 20.0);
            let mut output = [0.0; 4_096];
            render(&mut lfo, &mut output, &[]);
            assert!(output.iter().all(|sample| sample.is_finite()));
            assert!(output.iter().all(|sample| sample.abs() <= 1.0 + 1e-9));
        }
    }

    #[test]
    fn a_waveform_event_changes_the_shape() {
        let mut lfo = prepared(LfoWaveform::Sine, 0.01);
        let event = Event::parameter(NodeId::new(0), WAVEFORM, 0, LfoWaveform::Square.code());
        let mut output = [0.0; 1];
        render(&mut lfo, &mut output, &[event]);
        assert_eq!(lfo.waveform(), LfoWaveform::Square);
        assert!((output[0] - 1.0).abs() < 1e-9);
    }

    #[test]
    fn sample_and_hold_is_deterministic_per_seed() {
        let mut first = Lfo::new(1, LfoWaveform::SampleAndHold)
            .with_smoothing_seconds(0.0)
            .with_waveform_fade_seconds(0.0)
            .with_seed(42);
        let mut second = Lfo::new(1, LfoWaveform::SampleAndHold)
            .with_smoothing_seconds(0.0)
            .with_waveform_fade_seconds(0.0)
            .with_seed(42);
        for lfo in [&mut first, &mut second] {
            lfo.prepare(&PrepareContext {
                sample_rate: 48_000.0,
                max_block_frames: 64,
            });
        }
        let mut a = [0.0; 512];
        let mut b = [0.0; 512];
        render(&mut first, &mut a, &[]);
        render(&mut second, &mut b, &[]);
        assert_eq!(a, b);
        assert!(a.iter().all(|sample| sample.is_finite()));
    }

    #[test]
    fn reset_repeats_the_first_sample() {
        let mut lfo = prepared(LfoWaveform::Sine, 20.0);
        let mut first = [0.0; 4];
        render(&mut lfo, &mut first, &[]);
        lfo.reset();
        let mut second = [0.0; 4];
        render(&mut lfo, &mut second, &[]);
        assert_eq!(first, second);
    }

    #[test]
    fn bad_events_do_not_poison_the_lfo() {
        let mut lfo = prepared(LfoWaveform::Sawtooth, 1.0);
        let node = NodeId::new(0);
        let events = [
            Event::parameter(node, RATE, 0, f64::NAN),
            Event::parameter(node, DEPTH, 1, 1_000.0),
            Event::parameter(node, PHASE, 2, f64::NAN),
            Event::parameter(node, WAVEFORM, 3, 99.0),
        ];
        let mut output = [0.0; 16];
        render(&mut lfo, &mut output, &events);
        assert!(output.iter().all(|sample| sample.is_finite()));
        assert_eq!(lfo.waveform(), LfoWaveform::Sawtooth);
    }

    #[test]
    fn waveform_codes_round_trip_and_reject_unknown_values() {
        for waveform in LfoWaveform::ALL {
            assert_eq!(LfoWaveform::from_code(waveform.code()), Some(waveform));
        }
        assert_eq!(LfoWaveform::from_code(f64::NAN), None);
        assert_eq!(LfoWaveform::from_code(-1.0), None);
        assert_eq!(LfoWaveform::from_code(13.0), None);
        assert_eq!(LfoWaveform::from_code(5.0), Some(LfoWaveform::ThreeStep));
    }

    #[test]
    fn the_reset_trigger_restarts_the_phase_and_random_state() {
        let mut lfo = Lfo::new(1, LfoWaveform::Sine)
            .with_smoothing_seconds(0.0)
            .with_waveform_fade_seconds(0.0);
        lfo.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block_frames: 64,
        });
        lfo.rate_target = 1.0;
        lfo.rate_current = 1.0;
        let mut first = [0.0; 16];
        render(&mut lfo, &mut first, &[]);
        assert!(first[15] != 0.0);
        let reset = Event::parameter(NodeId::new(0), RESET, 0, 1.0);
        let mut second = [0.0; 16];
        render(&mut lfo, &mut second, &[reset]);
        let expected = (TAU * 1.0 / 48_000.0).sin();
        assert!((second[0] - expected).abs() < 1e-9);
    }

    #[test]
    fn parameters_read_back_their_targets() {
        let lfo = Lfo::new(1, LfoWaveform::Triangle);
        assert_eq!(lfo.parameter_value(WAVEFORM), Some(1.0));
        assert_eq!(lfo.parameter_value(RATE), Some(1.0));
        assert_eq!(lfo.parameter_value(DEPTH), Some(100.0));
        assert_eq!(lfo.parameter_value(PHASE), Some(0.0));
        assert_eq!(lfo.parameter_value(RESET), Some(0.0));
        assert_eq!(lfo.parameter_value(ParameterId::new(99)), None);
    }

    #[test]
    fn every_lfo_waveform_has_a_finite_bounded_preview() {
        for waveform in LfoWaveform::ALL {
            for step in 0..128 {
                let value = waveform.preview(step as f64 / 32.0);
                assert!(value.is_finite(), "{waveform:?} at step {step}");
                assert!(value.abs() <= 1.0 + 1e-12, "{waveform:?} at step {step}: {value}");
            }
            assert!(waveform.preview(f64::NAN).is_finite());
        }
        assert_eq!(LfoWaveform::Sine.preview(2.25), LfoWaveform::Sine.preview(0.25));
        assert_eq!(
            LfoWaveform::SampleAndHold.preview(0.2),
            LfoWaveform::SampleAndHold.preview(0.9)
        );
        assert_ne!(
            LfoWaveform::SampleAndHold.preview(0.2),
            LfoWaveform::SampleAndHold.preview(1.2)
        );
    }

    #[test]
    fn lfo_modulation_input_indexes_follow_the_enabled_order() {
        let inputs = LfoModulationInputs::none()
            .with(LfoModulationTarget::Amplitude)
            .with(LfoModulationTarget::Frequency);
        assert_eq!(inputs.count(), 2);
        assert_eq!(inputs.input_index(LfoModulationTarget::Frequency), Some(0));
        assert_eq!(inputs.input_index(LfoModulationTarget::Amplitude), Some(1));
        let only_amplitude = LfoModulationInputs::none().with(LfoModulationTarget::Amplitude);
        assert_eq!(
            only_amplitude.input_index(LfoModulationTarget::Amplitude),
            Some(0)
        );
        assert_eq!(only_amplitude.input_index(LfoModulationTarget::Frequency), None);
    }

    fn render_lfo_modulation(
        target: LfoModulationTarget,
        value: f64,
        base_rate: f64,
        base_depth: f64,
    ) -> Vec<f64> {
        let frames = 4_096;
        let mut lfo = Lfo::new(1, LfoWaveform::Sine)
            .with_smoothing_seconds(0.0)
            .with_waveform_fade_seconds(0.0);
        lfo = match target {
            LfoModulationTarget::Frequency => lfo.with_rate_modulation(),
            LfoModulationTarget::Amplitude => lfo.with_depth_modulation(),
        };
        lfo.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block_frames: frames,
        });
        lfo.rate_target = base_rate;
        lfo.rate_current = base_rate;
        lfo.depth_target = base_depth;
        lfo.depth_current = base_depth;
        let input = vec![value; frames];
        let channels = lfo.input_channels();
        let mut output = vec![0.0; frames];
        lfo.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: frames,
            },
            InputBlock::new(&input, channels, frames, frames),
            OutputBlock::new(&mut output, 1, frames, frames),
            &[],
        );
        output
    }

    #[test]
    fn every_lfo_modulation_target_changes_the_output() {
        let cases = [
            (LfoModulationTarget::Frequency, 0.25, 5.0, 100.0),
            (LfoModulationTarget::Amplitude, 0.5, 5.0, 0.0),
        ];
        for (target, value, base_rate, base_depth) in cases {
            let baseline = render_lfo_modulation(target, 0.0, base_rate, base_depth);
            let modulated = render_lfo_modulation(target, value, base_rate, base_depth);
            assert!(
                baseline
                    .iter()
                    .zip(&modulated)
                    .any(|(left, right)| left.to_bits() != right.to_bits()),
                "{target:?} should change the LFO output"
            );
        }
    }
}
