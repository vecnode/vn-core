//! A multi-waveform, noise and calibration signal generator.

use std::f64::consts::TAU;

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::parameter::{
    ParameterChoice, ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale,
};
use crate::processor::{PrepareContext, ProcessContext, Processor};
use crate::sine::FREQUENCY;
use crate::smooth;

/// The source parameter. Its value is a [`Waveform::code`].
pub const WAVEFORM: ParameterId = ParameterId::new(1);

const WAVEFORM_COUNT: usize = 10;
const DEFAULT_NOISE_SEED: u64 = 0x5EED_A11D_C0DE_1234;
/// The low end of the repeating calibration sweep, in hertz.
pub const SWEEP_START_HZ: f64 = 20.0;
/// The nominal high end of the repeating calibration sweep, in hertz. It is clamped below
/// Nyquist at prepare time.
pub const SWEEP_END_HZ: f64 = 20_000.0;
/// The duration of one calibration sweep, in seconds.
pub const SWEEP_SECONDS: f64 = 5.0;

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
        label: "Sawtooth",
    },
    ParameterChoice {
        value: 4.0,
        label: "White noise",
    },
    ParameterChoice {
        value: 5.0,
        label: "Pink noise",
    },
    ParameterChoice {
        value: 6.0,
        label: "Brown noise",
    },
    ParameterChoice {
        value: 7.0,
        label: "DC",
    },
    ParameterChoice {
        value: 8.0,
        label: "Impulse",
    },
    ParameterChoice {
        value: 9.0,
        label: "Sweep",
    },
];

/// The parameters this node declares.
pub const PARAMETERS: &[ParameterDescriptor] = &[
    ParameterDescriptor {
        id: FREQUENCY,
        name: "Frequency",
        unit: "Hz",
        default: 440.0,
        min: 55.0,
        max: 2_000.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: WAVEFORM,
        name: "Source",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 9.0,
        kind: ParameterKind::Choice,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: WAVEFORM_CHOICES,
    },
];

/// The shapes a [`Signal`] can generate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Waveform {
    /// A sine: the first harmonic only.
    #[default]
    Sine,
    /// A triangle with peaks at ±1, band-limited with a two-point PolyBLAMP correction.
    /// The correction is inward and adds no output latency; high frequencies are slightly
    /// rounded, which is the expected B-spline droop of the method.
    Triangle,
    /// A square with a step at each half cycle, band-limited with PolyBLEP.
    Square,
    /// A rising sawtooth with a step at the phase wrap, band-limited with PolyBLEP.
    Sawtooth,
    /// Deterministic white noise, independent per channel. Frequency sets the cutoff of a
    /// one-pole low-pass after the noise source; a cutoff of zero silences it.
    Noise,
    /// Deterministic pink noise, independent per channel, with the same frequency-controlled
    /// one-pole low-pass as [`Waveform::Noise`].
    Pink,
    /// Deterministic brown noise, independent per channel, with the same frequency-controlled
    /// one-pole low-pass as [`Waveform::Noise`].
    Brown,
    /// A constant +1.0. Frequency is ignored.
    Dc,
    /// A one-sample +1.0 impulse at every cycle of the frequency parameter. Frequency is the
    /// impulse rate in impulses per second.
    Impulse,
    /// A repeating logarithmic sine sweep. Frequency is ignored; the sweep is bounded by
    /// [`SWEEP_START_HZ`], [`SWEEP_END_HZ`], and [`SWEEP_SECONDS`].
    Sweep,
}

impl Waveform {
    /// Every waveform, in the order of its [`code`](Self::code).
    pub const ALL: [Self; WAVEFORM_COUNT] = [
        Self::Sine,
        Self::Triangle,
        Self::Square,
        Self::Sawtooth,
        Self::Noise,
        Self::Pink,
        Self::Brown,
        Self::Dc,
        Self::Impulse,
        Self::Sweep,
    ];

    /// The numeric value a [`WAVEFORM`] event uses for this shape.
    #[must_use]
    pub const fn code(self) -> f64 {
        match self {
            Self::Sine => 0.0,
            Self::Triangle => 1.0,
            Self::Square => 2.0,
            Self::Sawtooth => 3.0,
            Self::Noise => 4.0,
            Self::Pink => 5.0,
            Self::Brown => 6.0,
            Self::Dc => 7.0,
            Self::Impulse => 8.0,
            Self::Sweep => 9.0,
        }
    }

    /// Whether this shape is one of the noise colors.
    #[must_use]
    pub const fn is_noise(self) -> bool {
        matches!(self, Self::Noise | Self::Pink | Self::Brown)
    }

    /// Whether the frequency parameter affects this shape.
    #[must_use]
    pub const fn uses_frequency(self) -> bool {
        !matches!(self, Self::Dc | Self::Sweep)
    }

    /// Decode a [`WAVEFORM`] event value; fractions round to the nearest shape.
    ///
    /// A non-finite value or a value outside the range of [`Waveform::ALL`] is refused, so an
    /// invalid event leaves the current shape alone instead of snapping to a fallback.
    #[must_use]
    pub fn from_code(value: f64) -> Option<Self> {
        if !value.is_finite() {
            return None;
        }
        match value.round() as i64 {
            0 => Some(Self::Sine),
            1 => Some(Self::Triangle),
            2 => Some(Self::Square),
            3 => Some(Self::Sawtooth),
            4 => Some(Self::Noise),
            5 => Some(Self::Pink),
            6 => Some(Self::Brown),
            7 => Some(Self::Dc),
            8 => Some(Self::Impulse),
            9 => Some(Self::Sweep),
            _ => None,
        }
    }

    /// A cheap, non-band-limited sample for drawing one cycle.
    ///
    /// This is a control-side preview, not the audio path: it has no phase increment, no
    /// PolyBLEP/PolyBLAMP correction and no noise state. `phase` above one wraps and a
    /// non-finite phase previews as zero. The noise colours use a deterministic hash of the
    /// phase, so the same shape paints the same; it is not the generator's seeded stream.
    /// The impulse is drawn as a narrow spike so it survives the preview's sampling.
    #[must_use]
    pub fn preview(self, phase: f64) -> f64 {
        if !phase.is_finite() {
            return 0.0;
        }
        let phase = phase.rem_euclid(1.0);
        match self {
            Self::Sine => (TAU * phase).sin(),
            Self::Triangle => triangle(phase, 0.0),
            Self::Square => square(phase, 0.0),
            Self::Sawtooth => sawtooth(phase, 0.0),
            Self::Noise => preview_hash((phase * 64.0).floor() as u32, 0x9E37_79B9),
            Self::Pink => {
                let low = preview_hash((phase * 16.0).floor() as u32, 0x51ED_270B);
                let mid = preview_hash((phase * 64.0).floor() as u32, 0x7F4A_7C15);
                let high = preview_hash((phase * 256.0).floor() as u32, 0x2545_F491);
                (low + mid + high) / 3.0
            }
            Self::Brown => {
                let position = phase * 16.0;
                let index = position.floor() as u32;
                let mix = position - position.floor();
                let first = preview_hash(index, 0x9E37_79B9);
                let second = preview_hash(index.wrapping_add(1), 0x9E37_79B9);
                first + (second - first) * mix
            }
            Self::Dc => 1.0,
            Self::Impulse => {
                if phase < 1.0 / 64.0 {
                    1.0
                } else {
                    0.0
                }
            }
            Self::Sweep => (TAU * phase * phase).sin(),
        }
    }

    const fn index(self) -> usize {
        match self {
            Self::Sine => 0,
            Self::Triangle => 1,
            Self::Square => 2,
            Self::Sawtooth => 3,
            Self::Noise => 4,
            Self::Pink => 5,
            Self::Brown => 6,
            Self::Dc => 7,
            Self::Impulse => 8,
            Self::Sweep => 9,
        }
    }
}

/// A signal generator that copies the same waveform to every output channel.
///
/// Sine, triangle, square and sawtooth share a phase accumulator, a smoothed frequency and
/// the same Nyquist clamp as [`crate::Sine`]. Square and sawtooth use PolyBLEP; the triangle
/// uses a two-point PolyBLAMP correction. White, pink and brown noise are deterministic and
/// independent per channel.
/// The frequency controls a one-pole low-pass on each noise color, so it has a real effect
/// for noise rather than being ignored. An impulse repeats at the frequency rate; `DC` and
/// the fixed logarithmic sweep ignore it. The sweep is baked into the node with a
/// phase-continuous repeat so it is a usable latency and filter test source.
///
/// A [`WAVEFORM`] event changes the shape through a short one-pole crossfade so a live switch
/// does not click. The crossfade lives on the node's own state; no allocation happens while
/// rendering.
#[derive(Debug)]
pub struct Signal {
    channels: usize,
    target: f64,
    current: f64,
    phase: f64,
    smoothing_seconds: f64,
    coefficient: f64,
    maximum_frequency: f64,
    waveform: Waveform,
    mix: [f64; WAVEFORM_COUNT],
    waveform_fade_seconds: f64,
    waveform_coefficient: f64,
    noise_seed: u64,
    noise: Vec<u64>,
    pink_state: Vec<[f64; 3]>,
    brown_state: Vec<f64>,
    noise_low: Vec<[f64; 3]>,
    sweep_start: f64,
    sweep_ratio: f64,
    sweep_samples: u64,
    sweep_phase: f64,
    sweep_frequency: f64,
    sweep_remaining: u64,
    initial_sweep_start: f64,
    initial_sweep_ratio: f64,
    initial_sweep_samples: u64,
}

impl Signal {
    /// The parameters this node declares.
    pub const PARAMETERS: &'static [ParameterDescriptor] = PARAMETERS;

    /// A signal over `channels` channels (at least one), starting with `waveform`.
    ///
    /// A non-finite or negative frequency is held at zero; a later frequency event can still
    /// change it. The waveform starts with an immediate mix, not a fade from something else.
    #[must_use]
    pub fn new(channels: usize, frequency_hz: f64, waveform: Waveform) -> Self {
        let frequency = if frequency_hz.is_finite() {
            frequency_hz.max(0.0)
        } else {
            0.0
        };
        let channels = channels.max(1);
        let mut mix = [0.0; WAVEFORM_COUNT];
        mix[waveform.index()] = 1.0;
        let mut signal = Self {
            channels,
            target: frequency,
            current: frequency,
            phase: 0.0,
            smoothing_seconds: 0.005,
            coefficient: 1.0,
            maximum_frequency: 0.0,
            waveform,
            mix,
            waveform_fade_seconds: 0.005,
            waveform_coefficient: 1.0,
            noise_seed: DEFAULT_NOISE_SEED,
            noise: Vec::new(),
            pink_state: Vec::new(),
            brown_state: Vec::new(),
            noise_low: Vec::new(),
            sweep_start: SWEEP_START_HZ,
            sweep_ratio: 1.0,
            sweep_samples: 1,
            sweep_phase: 0.0,
            sweep_frequency: SWEEP_START_HZ,
            sweep_remaining: 1,
            initial_sweep_start: SWEEP_START_HZ,
            initial_sweep_ratio: 1.0,
            initial_sweep_samples: 1,
        };
        signal.reset_noise();
        signal
    }

    /// Set the frequency smoother's time constant in seconds. Zero disables smoothing.
    #[must_use]
    pub fn with_smoothing_seconds(mut self, seconds: f64) -> Self {
        self.smoothing_seconds = seconds.max(0.0);
        self
    }

    /// Set the waveform crossfade's one-pole time constant in seconds. Zero switches on the
    /// next sample.
    #[must_use]
    pub fn with_waveform_fade_seconds(mut self, seconds: f64) -> Self {
        self.waveform_fade_seconds = seconds.max(0.0);
        self
    }

    /// Set the noise seed used by the noise waveforms.
    #[must_use]
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.noise_seed = seed;
        self.reset_noise();
        self
    }

    /// The shape the next [`WAVEFORM`] target reaches.
    #[must_use]
    pub fn waveform(&self) -> Waveform {
        self.waveform
    }

    fn snap_waveform(&mut self) {
        self.mix = [0.0; WAVEFORM_COUNT];
        self.mix[self.waveform.index()] = 1.0;
    }

    fn reset_noise(&mut self) {
        self.noise.resize(self.channels, 0);
        for (channel, state) in self.noise.iter_mut().enumerate() {
            *state = channel_seed(self.noise_seed, channel);
        }
        self.pink_state.resize(self.channels, [0.0; 3]);
        self.pink_state.fill([0.0; 3]);
        self.brown_state.resize(self.channels, 0.0);
        self.brown_state.fill(0.0);
        self.noise_low.resize(self.channels, [0.0; 3]);
        self.noise_low.fill([0.0; 3]);
    }

    fn reset_sweep(&mut self) {
        self.sweep_start = self.initial_sweep_start;
        self.sweep_ratio = self.initial_sweep_ratio;
        self.sweep_samples = self.initial_sweep_samples;
        self.sweep_phase = 0.0;
        self.sweep_frequency = self.sweep_start;
        self.sweep_remaining = self.sweep_samples;
    }
}

impl Processor for Signal {
    fn input_channels(&self) -> usize {
        0
    }

    fn output_channels(&self) -> usize {
        self.channels
    }

    fn parameters(&self) -> &'static [ParameterDescriptor] {
        PARAMETERS
    }

    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        match parameter {
            FREQUENCY => Some(self.target),
            WAVEFORM => Some(self.waveform.code()),
            _ => None,
        }
    }

    fn prepare(&mut self, context: &PrepareContext) {
        self.coefficient = smooth::coefficient(self.smoothing_seconds, context.sample_rate);
        self.waveform_coefficient = smooth::coefficient(self.waveform_fade_seconds, context.sample_rate);
        self.maximum_frequency = if context.sample_rate.is_finite() && context.sample_rate > 0.0 {
            context.sample_rate * 0.45
        } else {
            0.0
        };
        self.target = self.target.clamp(0.0, self.maximum_frequency);
        self.current = self.target;
        self.phase = 0.0;
        let sweep_start = SWEEP_START_HZ.min(self.maximum_frequency);
        let sweep_end = SWEEP_END_HZ.min(self.maximum_frequency).max(sweep_start);
        let sweep_samples = if context.sample_rate.is_finite() && context.sample_rate > 0.0 {
            (SWEEP_SECONDS * context.sample_rate).round().max(1.0) as u64
        } else {
            1
        };
        self.initial_sweep_start = sweep_start;
        self.initial_sweep_samples = sweep_samples;
        self.initial_sweep_ratio = if sweep_start > 0.0 {
            (sweep_end / sweep_start).powf(1.0 / sweep_samples as f64)
        } else {
            1.0
        };
        self.reset_sweep();
        self.snap_waveform();
        self.reset_noise();
    }

    fn reset(&mut self) {
        self.current = self.target;
        self.phase = 0.0;
        self.snap_waveform();
        self.reset_noise();
        self.reset_sweep();
    }

    fn process(
        &mut self,
        context: &ProcessContext,
        inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[Event],
    ) {
        if inputs.channels() != 0 || !context.sample_rate.is_finite() || context.sample_rate <= 0.0 {
            return;
        }
        let channels = self.channels.min(outputs.channels());
        let starting_phase = self.phase;
        let starting_current = self.current;
        let starting_target = self.target;
        let starting_waveform = self.waveform;
        let starting_mix = self.mix;
        let starting_sweep_phase = self.sweep_phase;
        let starting_sweep_frequency = self.sweep_frequency;
        let starting_sweep_remaining = self.sweep_remaining;
        for channel in 0..channels {
            let Some(output) = outputs.channel_mut(channel) else {
                continue;
            };
            let mut phase = starting_phase;
            let mut current = starting_current;
            let mut target = starting_target;
            let mut target_waveform = starting_waveform;
            let mut mix = starting_mix;
            let mut noise_state = self
                .noise
                .get(channel)
                .copied()
                .unwrap_or_else(|| channel_seed(self.noise_seed, channel));
            let mut pink = self.pink_state.get(channel).copied().unwrap_or([0.0; 3]);
            let mut brown = self.brown_state.get(channel).copied().unwrap_or(0.0);
            let mut noise_low = self.noise_low.get(channel).copied().unwrap_or([0.0; 3]);
            let mut sweep_phase = starting_sweep_phase;
            let mut sweep_frequency = starting_sweep_frequency;
            let mut sweep_remaining = starting_sweep_remaining;
            let mut event_index = 0_usize;
            for (frame, slot) in output.iter_mut().enumerate() {
                while let Some(event) = events.get(event_index) {
                    if event.frame() as usize > frame {
                        break;
                    }
                    match *event {
                        Event::Parameter { parameter, value, .. } => {
                            if parameter == FREQUENCY {
                                if value.is_finite() {
                                    target = value.clamp(0.0, self.maximum_frequency);
                                    if self.coefficient >= 1.0 {
                                        current = target;
                                    }
                                }
                            } else if parameter == WAVEFORM
                                && let Some(waveform) = Waveform::from_code(value)
                            {
                                target_waveform = waveform;
                            }
                        }
                    }
                    event_index += 1;
                }
                current += (target - current) * self.coefficient;
                let dt = current / context.sample_rate;
                phase += dt;
                let wrapped = phase >= 1.0;
                phase -= phase.floor();

                sweep_phase += sweep_frequency / context.sample_rate;
                sweep_phase -= sweep_phase.floor();
                sweep_remaining = sweep_remaining.saturating_sub(1);
                if sweep_remaining == 0 {
                    sweep_frequency = self.sweep_start;
                    sweep_remaining = self.sweep_samples;
                } else {
                    sweep_frequency *= self.sweep_ratio;
                }

                let target_index = target_waveform.index();
                for (index, weight) in mix.iter_mut().enumerate() {
                    let goal = if index == target_index { 1.0 } else { 0.0 };
                    *weight += (goal - *weight) * self.waveform_coefficient;
                    if (*weight - goal).abs() < 1e-12 {
                        *weight = goal;
                    }
                }

                let noise_needed = target_waveform.is_noise() || mix[4] > 0.0 || mix[5] > 0.0 || mix[6] > 0.0;
                let mut noise_values = [0.0; 3];
                if noise_needed {
                    let white = next_noise(&mut noise_state);
                    let pink_raw = pink_noise(&mut pink, white);
                    let brown_raw = brown_noise(&mut brown, white);
                    let alpha = smooth::low_pass_alpha(current, context.sample_rate);
                    noise_low[0] += alpha * (white - noise_low[0]);
                    noise_low[1] += alpha * (pink_raw - noise_low[1]);
                    noise_low[2] += alpha * (brown_raw - noise_low[2]);
                    noise_values = noise_low;
                }

                let mut value = 0.0;
                for (index, weight) in mix.iter().enumerate() {
                    if *weight == 0.0 {
                        continue;
                    }
                    let shape = match Waveform::ALL[index] {
                        Waveform::Sine => (TAU * phase).sin(),
                        Waveform::Triangle => triangle(phase, dt),
                        Waveform::Square => square(phase, dt),
                        Waveform::Sawtooth => sawtooth(phase, dt),
                        Waveform::Noise => noise_values[0],
                        Waveform::Pink => noise_values[1],
                        Waveform::Brown => noise_values[2],
                        Waveform::Dc => 1.0,
                        Waveform::Impulse => {
                            if wrapped {
                                1.0
                            } else {
                                0.0
                            }
                        }
                        Waveform::Sweep => (TAU * sweep_phase).sin(),
                    };
                    value += *weight * shape;
                }
                *slot = value;
            }
            self.phase = phase;
            self.current = current;
            self.target = target;
            self.waveform = target_waveform;
            self.mix = mix;
            self.sweep_phase = sweep_phase;
            self.sweep_frequency = sweep_frequency;
            self.sweep_remaining = sweep_remaining;
            if let Some(state) = self.noise.get_mut(channel) {
                *state = noise_state;
            }
            if let Some(state) = self.pink_state.get_mut(channel) {
                *state = pink;
            }
            if let Some(state) = self.brown_state.get_mut(channel) {
                *state = brown;
            }
            if let Some(state) = self.noise_low.get_mut(channel) {
                *state = noise_low;
            }
        }
    }
}

fn preview_hash(index: u32, seed: u32) -> f64 {
    let mut hash = index.wrapping_mul(0x9E37_79B9) ^ seed;
    hash ^= hash >> 16;
    hash = hash.wrapping_mul(0x7FEB_352D);
    hash ^= hash >> 15;
    hash = hash.wrapping_mul(0x846C_A68B);
    hash ^= hash >> 16;
    f64::from(hash & 0xFFFF) / 32_767.5 - 1.0
}

pub(crate) fn triangle(phase: f64, dt: f64) -> f64 {
    let naive = if phase < 0.5 {
        4.0 * phase - 1.0
    } else {
        3.0 - 4.0 * phase
    };
    if dt <= 0.0 || !dt.is_finite() {
        return naive;
    }
    // Two-point PolyBLAMP: integrate the PolyBLEP step correction once. The two cubic
    // pieces meet at 1/6 at a corner and vanish one sample from it, so the correction is
    // inward and needs no delay line. The slope changes by +8dt at the trough (phase 0)
    // and -8dt at the peak (phase 0.5).
    let trough = if phase < dt {
        let x = phase / dt;
        (1.0 - x).powi(3) / 6.0
    } else if phase > 1.0 - dt {
        let x = (phase + dt - 1.0) / dt;
        x.powi(3) / 6.0
    } else {
        0.0
    };
    let peak = if (0.5..0.5 + dt).contains(&phase) {
        let x = (phase - 0.5) / dt;
        (1.0 - x).powi(3) / 6.0
    } else if (0.5 - dt..0.5).contains(&phase) {
        let x = (phase + dt - 0.5) / dt;
        x.powi(3) / 6.0
    } else {
        0.0
    };
    naive + 8.0 * dt * trough - 8.0 * dt * peak
}

pub(crate) fn square(phase: f64, dt: f64) -> f64 {
    let naive = if phase < 0.5 { 1.0 } else { -1.0 };
    let shifted = if phase >= 0.5 { phase - 0.5 } else { phase + 0.5 };
    naive + poly_blep(phase, dt) - poly_blep(shifted, dt)
}

pub(crate) fn sawtooth(phase: f64, dt: f64) -> f64 {
    2.0 * phase - 1.0 - poly_blep(phase, dt)
}

/// The one-step correction for a unit step discontinuity over `dt` of a cycle.
///
/// This is the usual PolyBLEP kernel: it replaces the instantaneous jump with a short
/// two-sample curve. `dt` is the phase increment per sample, so a zero-frequency oscillator
/// has no discontinuity to correct.
pub(crate) fn poly_blep(phase: f64, dt: f64) -> f64 {
    if dt <= 0.0 || !dt.is_finite() {
        return 0.0;
    }
    if phase < dt {
        let t = phase / dt;
        t + t - t * t - 1.0
    } else if phase > 1.0 - dt {
        let t = (phase - 1.0) / dt;
        t * t + t + t + 1.0
    } else {
        0.0
    }
}

fn pink_noise(state: &mut [f64; 3], white: f64) -> f64 {
    state[0] = 0.99765 * state[0] + white * 0.099_046;
    state[1] = 0.96300 * state[1] + white * 0.296_516_4;
    state[2] = 0.57000 * state[2] + white * 1.052_691_3;
    ((state[0] + state[1] + state[2] + white * 0.1848) * 0.2).clamp(-1.0, 1.0)
}

fn brown_noise(state: &mut f64, white: f64) -> f64 {
    *state = 0.999 * *state + 0.02 * white;
    (*state).clamp(-1.0, 1.0)
}

/// The first XorShift64* value for one channel. A zero state would stay zero, so it is
/// replaced by one; two channels of one generator get different streams.
fn channel_seed(seed: u64, channel: usize) -> u64 {
    let state = splitmix(seed.wrapping_add(channel as u64));
    if state == 0 { 1 } else { state }
}

fn splitmix(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}

fn next_noise(state: &mut u64) -> f64 {
    let mut value = *state;
    value ^= value >> 12;
    value ^= value << 25;
    value ^= value >> 27;
    *state = value;
    let random = value.wrapping_mul(0x2545_F491_4F6C_DD1D);
    // The top 53 bits are a uniform integer; map it to [-1, 1).
    ((random >> 11) as f64) * (2.0 / 9_007_199_254_740_992.0) - 1.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NodeId, Sine};

    fn prepared(waveform: Waveform, frequency: f64) -> Signal {
        let mut signal = Signal::new(1, frequency, waveform)
            .with_smoothing_seconds(0.0)
            .with_waveform_fade_seconds(0.0);
        signal.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block_frames: 64,
        });
        signal
    }

    #[test]
    fn the_sine_waveform_matches_the_sine_node() {
        let mut sine = Sine::new(1, 1_000.0).with_smoothing_seconds(0.0);
        sine.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block_frames: 16,
        });
        let mut signal = prepared(Waveform::Sine, 1_000.0);
        let mut expected = [0.0; 16];
        let mut actual = [0.0; 16];
        sine.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: 16,
            },
            InputBlock::empty(16),
            OutputBlock::new(&mut expected, 1, 16, 16),
            &[],
        );
        signal.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: 16,
            },
            InputBlock::empty(16),
            OutputBlock::new(&mut actual, 1, 16, 16),
            &[],
        );
        assert_eq!(expected, actual);
    }

    #[test]
    fn every_waveform_is_finite_and_stays_bounded() {
        for frequency in [1_000.0, 20_000.0] {
            for waveform in Waveform::ALL {
                let mut signal = prepared(waveform, frequency);
                let mut output = [0.0; 2_048];
                signal.process(
                    &ProcessContext {
                        sample_rate: 48_000.0,
                        frame: 0,
                        block_frames: 2_048,
                    },
                    InputBlock::empty(2_048),
                    OutputBlock::new(&mut output, 1, 2_048, 2_048),
                    &[],
                );
                assert!(
                    output.iter().all(|sample| sample.is_finite()),
                    "a non-finite sample in {waveform:?} at {frequency} Hz"
                );
                assert!(
                    output.iter().all(|sample| sample.abs() <= 1.0 + 1e-9),
                    "a sample outside the bound in {waveform:?} at {frequency} Hz"
                );
            }
        }
    }

    #[test]
    fn a_waveform_event_changes_the_shape_at_its_frame() {
        let mut signal = prepared(Waveform::Sine, 1_000.0);
        let mut output = [0.0; 4];
        let event = Event::parameter(NodeId::new(0), WAVEFORM, 2, Waveform::Square.code());
        signal.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: 4,
            },
            InputBlock::empty(4),
            OutputBlock::new(&mut output, 1, 4, 4),
            &[event],
        );
        let dt = 1_000.0 / 48_000.0;
        for (frame, sample) in output.iter().enumerate() {
            let phase = ((frame + 1) as f64 * dt) % 1.0;
            let expected = if frame < 2 {
                (TAU * phase).sin()
            } else {
                square(phase, dt)
            };
            assert!((sample - expected).abs() < 1e-12, "frame {frame}");
        }
    }

    #[test]
    fn a_waveform_change_crossfades_when_fade_is_nonzero() {
        let mut immediate = Signal::new(1, 1_000.0, Waveform::Sine)
            .with_smoothing_seconds(0.0)
            .with_waveform_fade_seconds(0.0);
        let mut faded = Signal::new(1, 1_000.0, Waveform::Sine)
            .with_smoothing_seconds(0.0)
            .with_waveform_fade_seconds(0.005);
        for signal in [&mut immediate, &mut faded] {
            signal.prepare(&PrepareContext {
                sample_rate: 48_000.0,
                max_block_frames: 8,
            });
        }
        let event = Event::parameter(NodeId::new(0), WAVEFORM, 0, Waveform::Square.code());
        let mut a = [0.0; 1];
        let mut b = [0.0; 1];
        for (signal, output) in [(&mut immediate, &mut a), (&mut faded, &mut b)] {
            signal.process(
                &ProcessContext {
                    sample_rate: 48_000.0,
                    frame: 0,
                    block_frames: 1,
                },
                InputBlock::empty(1),
                OutputBlock::new(output, 1, 1, 1),
                &[event],
            );
        }
        let dt = 1_000.0 / 48_000.0;
        let expected = square(dt, dt);
        assert!((a[0] - expected).abs() < 1e-12);
        assert!((b[0] - expected).abs() > 1e-3);
        assert_eq!(immediate.waveform(), Waveform::Square);
        assert_eq!(faded.waveform(), Waveform::Square);
    }

    #[test]
    fn noise_is_deterministic_and_independent_per_channel() {
        let mut first = Signal::new(2, 2_000.0, Waveform::Noise)
            .with_waveform_fade_seconds(0.0)
            .with_seed(0x1234);
        let mut second = Signal::new(2, 2_000.0, Waveform::Noise)
            .with_waveform_fade_seconds(0.0)
            .with_seed(0x1234);
        for signal in [&mut first, &mut second] {
            signal.prepare(&PrepareContext {
                sample_rate: 48_000.0,
                max_block_frames: 16,
            });
        }
        let mut a = [0.0; 32];
        let mut b = [0.0; 32];
        first.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: 16,
            },
            InputBlock::empty(16),
            OutputBlock::new(&mut a, 2, 16, 16),
            &[],
        );
        second.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: 16,
            },
            InputBlock::empty(16),
            OutputBlock::new(&mut b, 2, 16, 16),
            &[],
        );
        assert_eq!(a, b);
        assert_ne!(&a[0..16], &a[16..32]);
        assert!(a.iter().all(|sample| sample.is_finite()));
    }

    #[test]
    fn a_bad_frequency_or_waveform_event_cannot_poison_the_signal() {
        let mut signal = prepared(Waveform::Sawtooth, 1_000.0);
        let mut output = [0.0; 8];
        let node = NodeId::new(0);
        let events = [
            Event::parameter(node, FREQUENCY, 0, f64::NAN),
            Event::parameter(node, FREQUENCY, 1, 100_000.0),
            Event::parameter(node, WAVEFORM, 2, f64::NAN),
            Event::parameter(node, WAVEFORM, 3, 99.0),
        ];
        signal.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: 8,
            },
            InputBlock::empty(8),
            OutputBlock::new(&mut output, 1, 8, 8),
            &events,
        );
        assert!(output.iter().all(|sample| sample.is_finite()));
        assert_eq!(signal.waveform(), Waveform::Sawtooth);
        assert!(signal.maximum_frequency < 100_000.0);
    }

    #[test]
    fn waveform_codes_round_trip_and_reject_unknown_values() {
        for waveform in Waveform::ALL {
            assert_eq!(Waveform::from_code(waveform.code()), Some(waveform));
        }
        assert_eq!(Waveform::from_code(2.4), Some(Waveform::Square));
        assert_eq!(Waveform::from_code(f64::NAN), None);
        assert_eq!(Waveform::from_code(-1.0), None);
        assert_eq!(Waveform::from_code(10.0), None);
    }

    #[test]
    fn every_waveform_has_a_finite_bounded_preview() {
        for waveform in Waveform::ALL {
            for step in 0..128 {
                let value = waveform.preview(step as f64 / 128.0);
                assert!(value.is_finite(), "{waveform:?} at step {step}");
                assert!(value.abs() <= 1.0 + 1e-12, "{waveform:?} at step {step}: {value}");
            }
            assert!(waveform.preview(f64::NAN).is_finite());
            assert_eq!(waveform.preview(2.25), waveform.preview(0.25));
        }
    }
}
