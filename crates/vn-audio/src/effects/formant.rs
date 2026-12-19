//! The formant effect: the vowel tables, the four gain-compensated band-pass bands, the tuner
//! metadata and the stereo processor that morphs between vowels.

use std::f64::consts::TAU;

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::parameter::{ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale};
use crate::processor::{PrepareContext, ProcessContext, Processor, Tail};
use crate::smooth;

use super::{
    EffectModulationInputs, EffectModulationTarget, EffectNode, SWITCH_CHOICES, enabled_goal, finite_or,
    modulation_sample, switch_value,
};

/// The formant X modulation range.
pub const FORMANT_X_MODULATION: f64 = 1.0;
/// The formant Y modulation range.
pub const FORMANT_Y_MODULATION: f64 = 1.0;
/// The formant bypass switch.
pub const FORMANT_ENABLED: ParameterId = ParameterId::new(0);
/// The horizontal vowel position in `0..=1`.
pub const FORMANT_X: ParameterId = ParameterId::new(1);
/// The vertical vowel position in `0..=1`.
pub const FORMANT_Y: ParameterId = ParameterId::new(2);

/// How many parallel formant bands the node carries.
pub const FORMANT_BAND_COUNT: usize = 4;

/// The four-band tuner: each band's semitone offset from the X/Y vowel target.
///
/// The offset is applied to the vowel frequency after the morph, so the default `0` keeps the
/// Helm vowel family unchanged. Bands are addressed by index in the same order as
/// [`FORMANT_BAND_COUNT`].
pub const FORMANT_BAND_TUNE: [ParameterId; FORMANT_BAND_COUNT] = [
    ParameterId::new(3),
    ParameterId::new(6),
    ParameterId::new(9),
    ParameterId::new(12),
];

/// The four-band tuner: each band's resonance as a percentage of the vowel target.
///
/// `100` keeps the vowel's own Q; lower values widen the band and higher values narrow it.
pub const FORMANT_BAND_RESONANCE: [ParameterId; FORMANT_BAND_COUNT] = [
    ParameterId::new(4),
    ParameterId::new(7),
    ParameterId::new(10),
    ParameterId::new(13),
];

/// The four-band tuner: each band's level offset in decibels from the vowel target.
///
/// `0` keeps the vowel's own band gain; negative values attenuate and positive values lift it.
pub const FORMANT_BAND_LEVEL: [ParameterId; FORMANT_BAND_COUNT] = [
    ParameterId::new(5),
    ParameterId::new(8),
    ParameterId::new(11),
    ParameterId::new(14),
];

const FORMANT_BAND_TUNE_DEFAULT: [f64; FORMANT_BAND_COUNT] = [0.0; FORMANT_BAND_COUNT];
const FORMANT_BAND_RESONANCE_DEFAULT: [f64; FORMANT_BAND_COUNT] = [100.0; FORMANT_BAND_COUNT];
const FORMANT_BAND_LEVEL_DEFAULT: [f64; FORMANT_BAND_COUNT] = [0.0; FORMANT_BAND_COUNT];
const FORMANT_BAND_TUNE_MIN: f64 = -24.0;
const FORMANT_BAND_TUNE_MAX: f64 = 24.0;
const FORMANT_BAND_RESONANCE_MIN: f64 = 25.0;
const FORMANT_BAND_RESONANCE_MAX: f64 = 400.0;
const FORMANT_BAND_LEVEL_MIN: f64 = -48.0;
const FORMANT_BAND_LEVEL_MAX: f64 = 12.0;

/// The parameters [`Formant`] declares.
///
/// The X/Y vowel pair is followed by the four-band tuner in band order, each band carrying a
/// tune, resonance and level descriptor.
pub const FORMANT_PARAMETERS: &[ParameterDescriptor] = &[
    ParameterDescriptor {
        id: FORMANT_ENABLED,
        name: "Formant",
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
    ParameterDescriptor {
        id: FORMANT_X,
        name: "Vowel X",
        unit: "",
        default: 0.5,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_Y,
        name: "Vowel Y",
        unit: "",
        default: 0.5,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_TUNE[0],
        name: "Band 1 tune",
        unit: "st",
        default: 0.0,
        min: FORMANT_BAND_TUNE_MIN,
        max: FORMANT_BAND_TUNE_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 1,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_TUNE[1],
        name: "Band 2 tune",
        unit: "st",
        default: 0.0,
        min: FORMANT_BAND_TUNE_MIN,
        max: FORMANT_BAND_TUNE_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 1,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_TUNE[2],
        name: "Band 3 tune",
        unit: "st",
        default: 0.0,
        min: FORMANT_BAND_TUNE_MIN,
        max: FORMANT_BAND_TUNE_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 1,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_TUNE[3],
        name: "Band 4 tune",
        unit: "st",
        default: 0.0,
        min: FORMANT_BAND_TUNE_MIN,
        max: FORMANT_BAND_TUNE_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 1,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_RESONANCE[0],
        name: "Band 1 resonance",
        unit: "%",
        default: 100.0,
        min: FORMANT_BAND_RESONANCE_MIN,
        max: FORMANT_BAND_RESONANCE_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_RESONANCE[1],
        name: "Band 2 resonance",
        unit: "%",
        default: 100.0,
        min: FORMANT_BAND_RESONANCE_MIN,
        max: FORMANT_BAND_RESONANCE_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_RESONANCE[2],
        name: "Band 3 resonance",
        unit: "%",
        default: 100.0,
        min: FORMANT_BAND_RESONANCE_MIN,
        max: FORMANT_BAND_RESONANCE_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_RESONANCE[3],
        name: "Band 4 resonance",
        unit: "%",
        default: 100.0,
        min: FORMANT_BAND_RESONANCE_MIN,
        max: FORMANT_BAND_RESONANCE_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_LEVEL[0],
        name: "Band 1 level",
        unit: "dB",
        default: 0.0,
        min: FORMANT_BAND_LEVEL_MIN,
        max: FORMANT_BAND_LEVEL_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 1,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_LEVEL[1],
        name: "Band 2 level",
        unit: "dB",
        default: 0.0,
        min: FORMANT_BAND_LEVEL_MIN,
        max: FORMANT_BAND_LEVEL_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 1,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_LEVEL[2],
        name: "Band 3 level",
        unit: "dB",
        default: 0.0,
        min: FORMANT_BAND_LEVEL_MIN,
        max: FORMANT_BAND_LEVEL_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 1,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FORMANT_BAND_LEVEL[3],
        name: "Band 4 level",
        unit: "dB",
        default: 0.0,
        min: FORMANT_BAND_LEVEL_MIN,
        max: FORMANT_BAND_LEVEL_MAX,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 1,
        format: ParameterFormat::Plain,
        choices: &[],
    },
];

#[derive(Debug, Clone, Copy)]
struct Vowel {
    /// The four band centres on the MIDI note scale, as Helm stores them.
    midi: [f64; FORMANT_BAND_COUNT],
    q: [f64; FORMANT_BAND_COUNT],
    /// The four band gains in decibels before the magnitude conversion.
    gain_db: [f64; FORMANT_BAND_COUNT],
    /// The vowel's overall output gain in decibels.
    decibels: f64,
}

// Helm's vowel tables: the filter centres are MIDI note values (converted by MidiScale), the
// gain column is in decibels (converted by MagnitudeScale) and the last value is the vowel's
// total output gain in decibels. These are behaviour constants measured from the Helm
// reference, not copied assets or source text.
const VOWEL_A: Vowel = Vowel {
    midi: [
        75.755_234_332_7,
        84.545_470_602_3,
        100.085_003_17,
        101.645_729_657,
    ],
    q: [10.0, 12.0, 16.0, 16.0],
    gain_db: [24.0, 18.0, 17.0, 16.0],
    decibels: -4.0,
};
const VOWEL_E: Vowel = Vowel {
    midi: [67.349_957_715, 92.399_511_81, 99.755_234_332_7, 103.349_957_715],
    q: [10.0, 12.0, 16.0, 16.0],
    gain_db: [24.0, 10.0, 12.0, 10.0],
    decibels: -2.0,
};
const VOWEL_I: Vowel = Vowel {
    midi: [61.782_592_517_9, 94.049_554_095, 101.038_216_78, 103.618_371_471],
    q: [13.0, 12.0, 16.0, 16.0],
    gain_db: [24.0, 9.0, 6.0, 4.0],
    decibels: -2.0,
};
const VOWEL_O: Vowel = Vowel {
    midi: [67.349_957_715, 79.349_957_715, 99.755_234_332_7, 101.038_216_78],
    q: [11.0, 12.0, 16.0, 16.0],
    gain_db: [24.0, 14.0, 12.0, 12.0],
    decibels: -4.0,
};

#[derive(Debug, Clone, Copy, Default)]
struct BiquadState {
    z1: f64,
    z2: f64,
}

impl BiquadState {
    fn clear(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    fn bandpass(&mut self, input: f64, frequency: f64, q: f64, sample_rate: f64) -> f64 {
        let nyquist = sample_rate * 0.5;
        if nyquist <= 0.0 {
            return 0.0;
        }
        let frequency = frequency.clamp(1.0, nyquist * 0.95);
        let q = q.clamp(0.1, 64.0);
        let omega = TAU * frequency / sample_rate;
        let alpha = omega.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        let b0 = alpha / a0;
        let b2 = -alpha / a0;
        let a1 = -2.0 * omega.cos() / a0;
        let a2 = (1.0 - alpha) / a0;
        let output = b0 * input + self.z1;
        self.z1 = self.z2 - a1 * output;
        self.z2 = b2 * input - a2 * output;
        output
    }
}

#[derive(Debug, Clone, Copy)]
struct FormantChannel {
    bands: [BiquadState; FORMANT_BAND_COUNT],
}

impl FormantChannel {
    const fn new() -> Self {
        Self {
            bands: [BiquadState { z1: 0.0, z2: 0.0 }; FORMANT_BAND_COUNT],
        }
    }

    fn clear(&mut self) {
        for band in &mut self.bands {
            band.clear();
        }
    }
}

fn blend_row(left: f64, right: f64, x: f64) -> f64 {
    left + (right - left) * x
}

fn blend_vowels(left: Vowel, right: Vowel, x: f64) -> Vowel {
    let mut vowel = Vowel {
        midi: [0.0; FORMANT_BAND_COUNT],
        q: [0.0; FORMANT_BAND_COUNT],
        gain_db: [0.0; FORMANT_BAND_COUNT],
        decibels: 0.0,
    };
    for index in 0..FORMANT_BAND_COUNT {
        // Helm interpolates the MIDI note (a logarithmic frequency) and the decibel gain
        // linearly, then converts both at the end.
        vowel.midi[index] = blend_row(left.midi[index], right.midi[index], x);
        vowel.q[index] = blend_row(left.q[index], right.q[index], x);
        vowel.gain_db[index] = blend_row(left.gain_db[index], right.gain_db[index], x);
    }
    vowel.decibels = blend_row(left.decibels, right.decibels, x);
    vowel
}

fn midi_to_hz(note: f64) -> f64 {
    440.0 * 2.0_f64.powf((note - 69.0) / 12.0)
}

fn formant_magnitude(decibels: f64) -> f64 {
    // Helm's MagnitudeScale clamps its lookup to -60..60 dB.
    10.0_f64.powf(decibels.clamp(-60.0, 60.0) / 20.0)
}

fn formant_vowel(x: f64, y: f64) -> Vowel {
    // Helm's corners: A top-left, O top-right, I bottom-left, E bottom-right.
    let top = blend_vowels(VOWEL_A, VOWEL_O, x);
    let bottom = blend_vowels(VOWEL_I, VOWEL_E, x);
    blend_vowels(bottom, top, y)
}

/// One formant band after the vowel morph and the per-band tuner are applied.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormantBand {
    /// The band-pass centre frequency in hertz.
    pub frequency_hz: f64,
    /// The band-pass quality factor.
    pub q: f64,
    /// The linear band gain summed into the wet signal.
    pub gain: f64,
}

/// The per-band tuner offsets applied on top of the X/Y vowel morph.
///
/// A neutral tuning (all zero decibels and semitones, all resonance at 100%) reproduces the
/// original vowel morph exactly. The offsets are clamped to the descriptor ranges so a
/// control-side response drawing and the audio node agree on the same band values.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormantTuning {
    /// Each band's semitone offset from the morphed vowel frequency.
    pub tune_semitones: [f64; FORMANT_BAND_COUNT],
    /// Each band's resonance as a percentage of the morphed vowel Q.
    pub resonance_percent: [f64; FORMANT_BAND_COUNT],
    /// Each band's decibel offset from the morphed vowel gain.
    pub level_db: [f64; FORMANT_BAND_COUNT],
}

impl Default for FormantTuning {
    fn default() -> Self {
        Self {
            tune_semitones: FORMANT_BAND_TUNE_DEFAULT,
            resonance_percent: FORMANT_BAND_RESONANCE_DEFAULT,
            level_db: FORMANT_BAND_LEVEL_DEFAULT,
        }
    }
}

fn tuner_band(
    midi: [f64; FORMANT_BAND_COUNT],
    q: [f64; FORMANT_BAND_COUNT],
    gain_db: [f64; FORMANT_BAND_COUNT],
    tuning: &FormantTuning,
) -> [FormantBand; FORMANT_BAND_COUNT] {
    let mut bands = [FormantBand {
        frequency_hz: 1.0,
        q: 0.1,
        gain: 0.0,
    }; FORMANT_BAND_COUNT];
    for (index, band) in bands.iter_mut().enumerate() {
        let tune =
            finite_or(tuning.tune_semitones[index], 0.0).clamp(FORMANT_BAND_TUNE_MIN, FORMANT_BAND_TUNE_MAX);
        let resonance = finite_or(tuning.resonance_percent[index], 100.0)
            .clamp(FORMANT_BAND_RESONANCE_MIN, FORMANT_BAND_RESONANCE_MAX);
        let level =
            finite_or(tuning.level_db[index], 0.0).clamp(FORMANT_BAND_LEVEL_MIN, FORMANT_BAND_LEVEL_MAX);
        band.frequency_hz = midi_to_hz(midi[index]) * 2.0_f64.powf(tune / 12.0);
        band.q = (q[index] * resonance / 100.0).clamp(0.1, 64.0);
        band.gain = formant_magnitude(gain_db[index] + level);
    }
    bands
}

/// The four effective formant bands for an X/Y position and a per-band tuner.
///
/// This is the same equation the audio node runs per sample, so a response view or a band
/// readout cannot drift from the rendered filter. Non-finite positions fall back to the
/// centre of the vowel plane; out-of-range positions and tuning offsets are clamped.
#[must_use]
pub fn formant_bands(x: f64, y: f64, tuning: &FormantTuning) -> [FormantBand; FORMANT_BAND_COUNT] {
    let x = finite_or(x, 0.5).clamp(0.0, 1.0);
    let y = finite_or(y, 0.5).clamp(0.0, 1.0);
    let vowel = formant_vowel(x, y);
    tuner_band(vowel.midi, vowel.q, vowel.gain_db, tuning)
}

/// The vowel's overall output gain in decibels at an X/Y position.
fn formant_total_gain_db(x: f64, y: f64) -> f64 {
    let x = finite_or(x, 0.5).clamp(0.0, 1.0);
    let y = finite_or(y, 0.5).clamp(0.0, 1.0);
    formant_vowel(x, y).decibels
}

/// The magnitude of the parallel formant response at one frequency, in decibels.
///
/// The sum is complex, exactly like the parallel biquads the node renders, so two bands whose
/// tails overlap can cancel instead of merely adding magnitudes. A non-positive sample rate
/// or a zero magnitude returns `-inf`, matching [`filter_response_db`](crate::filter_response_db).
#[must_use]
pub fn formant_response_db(
    x: f64,
    y: f64,
    tuning: &FormantTuning,
    frequency_hz: f64,
    sample_rate: f64,
) -> f64 {
    if !sample_rate.is_finite() || sample_rate <= 0.0 {
        return f64::NEG_INFINITY;
    }
    let nyquist = sample_rate * 0.5;
    let frequency = if frequency_hz.is_finite() {
        frequency_hz.clamp(0.0, nyquist)
    } else {
        0.0
    };
    let omega = std::f64::consts::TAU * frequency / sample_rate;
    let z1_re = omega.cos();
    let z1_im = -omega.sin();
    let z2_re = (2.0 * omega).cos();
    let z2_im = -(2.0 * omega).sin();
    let mut wet_re = 0.0;
    let mut wet_im = 0.0;
    for band in formant_bands(x, y, tuning) {
        let frequency = band.frequency_hz.clamp(1.0, nyquist * 0.95);
        if nyquist <= 0.0 {
            continue;
        }
        let omega = std::f64::consts::TAU * frequency / sample_rate;
        let alpha = omega.sin() / (2.0 * band.q.max(0.1));
        let a0 = 1.0 + alpha;
        let b0 = alpha / a0;
        let b2 = -alpha / a0;
        let a1 = -2.0 * omega.cos() / a0;
        let a2 = (1.0 - alpha) / a0;
        // H(z) = (b0 + b2 z^-2) / (1 + a1 z^-1 + a2 z^-2), z^-1 = e^(-j omega).
        let numerator_re = b0 + b2 * z2_re;
        let numerator_im = b2 * z2_im;
        let denominator_re = 1.0 + a1 * z1_re + a2 * z2_re;
        let denominator_im = a1 * z1_im + a2 * z2_im;
        let denominator = denominator_re * denominator_re + denominator_im * denominator_im;
        if denominator <= 0.0 {
            continue;
        }
        let response_re = (numerator_re * denominator_re + numerator_im * denominator_im) / denominator;
        let response_im = (numerator_im * denominator_re - numerator_re * denominator_im) / denominator;
        wet_re += band.gain * response_re;
        wet_im += band.gain * response_im;
    }
    let magnitude = (wet_re * wet_re + wet_im * wet_im).sqrt();
    if magnitude > 0.0 {
        20.0 * magnitude.log10() + formant_total_gain_db(x, y)
    } else {
        f64::NEG_INFINITY
    }
}

/// A four-band parallel formant filter with a two-axis vowel morph, a per-band tuner and a
/// smoothed bypass. The bands are Helm's gained band-pass biquads driven by Helm's vowel
/// tables, and their sum is scaled by the vowel's total output gain.
#[derive(Debug)]
pub struct Formant {
    channels: usize,
    enabled_target: bool,
    enabled_mix: f64,
    x_target: f64,
    x_current: f64,
    y_target: f64,
    y_current: f64,
    band_tune_target: [f64; FORMANT_BAND_COUNT],
    band_resonance_target: [f64; FORMANT_BAND_COUNT],
    band_level_target: [f64; FORMANT_BAND_COUNT],
    band_frequency_scale_target: [f64; FORMANT_BAND_COUNT],
    band_frequency_scale_current: [f64; FORMANT_BAND_COUNT],
    band_q_scale_target: [f64; FORMANT_BAND_COUNT],
    band_q_scale_current: [f64; FORMANT_BAND_COUNT],
    band_gain_scale_target: [f64; FORMANT_BAND_COUNT],
    band_gain_scale_current: [f64; FORMANT_BAND_COUNT],
    sample_rate: f64,
    smoothing_seconds: f64,
    coefficient: f64,
    modulation: EffectModulationInputs,
    states: Vec<FormantChannel>,
}

impl Formant {
    /// The parameters this node declares.
    pub const PARAMETERS: &'static [ParameterDescriptor] = FORMANT_PARAMETERS;

    /// A bypassed formant filter over `channels` channels (at least one).
    #[must_use]
    pub fn new(channels: usize) -> Self {
        Self {
            channels: channels.max(1),
            enabled_target: false,
            enabled_mix: 0.0,
            x_target: 0.5,
            x_current: 0.5,
            y_target: 0.5,
            y_current: 0.5,
            band_tune_target: FORMANT_BAND_TUNE_DEFAULT,
            band_resonance_target: FORMANT_BAND_RESONANCE_DEFAULT,
            band_level_target: FORMANT_BAND_LEVEL_DEFAULT,
            band_frequency_scale_target: [1.0; FORMANT_BAND_COUNT],
            band_frequency_scale_current: [1.0; FORMANT_BAND_COUNT],
            band_q_scale_target: [1.0; FORMANT_BAND_COUNT],
            band_q_scale_current: [1.0; FORMANT_BAND_COUNT],
            band_gain_scale_target: [1.0; FORMANT_BAND_COUNT],
            band_gain_scale_current: [1.0; FORMANT_BAND_COUNT],
            sample_rate: 0.0,
            smoothing_seconds: 0.01,
            coefficient: 1.0,
            modulation: EffectModulationInputs::none(),
            states: Vec::new(),
        }
    }

    /// Set the parameter smoother's time constant in seconds.
    #[must_use]
    pub fn with_smoothing_seconds(mut self, seconds: f64) -> Self {
        self.smoothing_seconds = finite_or(seconds, 0.01).max(0.0);
        self
    }

    /// Add the enabled routed modulation inputs after the audio channels.
    #[must_use]
    pub fn with_modulation_inputs(mut self, modulation: EffectModulationInputs) -> Self {
        self.modulation = modulation;
        self
    }
}

impl Processor for Formant {
    fn input_channels(&self) -> usize {
        self.channels + self.modulation.count_for(EffectNode::Formant)
    }

    fn output_channels(&self) -> usize {
        self.channels
    }

    fn parameters(&self) -> &'static [ParameterDescriptor] {
        FORMANT_PARAMETERS
    }

    fn tail(&self) -> Tail {
        Tail::Unbounded
    }

    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        match parameter {
            FORMANT_ENABLED => Some(enabled_goal(self.enabled_target)),
            FORMANT_X => Some(self.x_target),
            FORMANT_Y => Some(self.y_target),
            _ => {
                for index in 0..FORMANT_BAND_COUNT {
                    if parameter == FORMANT_BAND_TUNE[index] {
                        return Some(self.band_tune_target[index]);
                    }
                    if parameter == FORMANT_BAND_RESONANCE[index] {
                        return Some(self.band_resonance_target[index]);
                    }
                    if parameter == FORMANT_BAND_LEVEL[index] {
                        return Some(self.band_level_target[index]);
                    }
                }
                None
            }
        }
    }

    fn prepare(&mut self, context: &PrepareContext) {
        self.sample_rate = if context.sample_rate.is_finite() && context.sample_rate > 0.0 {
            context.sample_rate
        } else {
            0.0
        };
        self.coefficient = smooth::coefficient(self.smoothing_seconds, self.sample_rate);
        self.enabled_mix = enabled_goal(self.enabled_target);
        self.x_current = self.x_target;
        self.y_current = self.y_target;
        self.band_frequency_scale_current = self.band_frequency_scale_target;
        self.band_q_scale_current = self.band_q_scale_target;
        self.band_gain_scale_current = self.band_gain_scale_target;
        self.states = vec![FormantChannel::new(); self.channels];
    }

    fn reset(&mut self) {
        for state in &mut self.states {
            state.clear();
        }
        self.enabled_mix = enabled_goal(self.enabled_target);
        self.x_current = self.x_target;
        self.y_current = self.y_target;
        self.band_frequency_scale_current = self.band_frequency_scale_target;
        self.band_q_scale_current = self.band_q_scale_target;
        self.band_gain_scale_current = self.band_gain_scale_target;
    }

    fn process(
        &mut self,
        _context: &ProcessContext,
        inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[Event],
    ) {
        let channels = self.channels.min(inputs.channels()).min(outputs.channels());
        let x_modulation = self
            .modulation
            .input_index_for(EffectNode::Formant, EffectModulationTarget::FormantX)
            .and_then(|index| inputs.channel(self.channels + index));
        let y_modulation = self
            .modulation
            .input_index_for(EffectNode::Formant, EffectModulationTarget::FormantY)
            .and_then(|index| inputs.channel(self.channels + index));
        let starting_enabled = self.enabled_target;
        let starting_enabled_mix = self.enabled_mix;
        let starting_x_target = self.x_target;
        let starting_x = self.x_current;
        let starting_y_target = self.y_target;
        let starting_y = self.y_current;
        let starting_tune_target = self.band_tune_target;
        let starting_resonance_target = self.band_resonance_target;
        let starting_level_target = self.band_level_target;
        let starting_frequency_scale_target = self.band_frequency_scale_target;
        let starting_frequency_scale = self.band_frequency_scale_current;
        let starting_q_scale_target = self.band_q_scale_target;
        let starting_q_scale = self.band_q_scale_current;
        let starting_gain_scale_target = self.band_gain_scale_target;
        let starting_gain_scale = self.band_gain_scale_current;
        for channel in 0..channels {
            let Some(output) = outputs.channel_mut(channel) else {
                continue;
            };
            let input = inputs.channel(channel);
            let Some(state) = self.states.get_mut(channel) else {
                continue;
            };
            let mut enabled = starting_enabled;
            let mut enabled_mix = starting_enabled_mix;
            let mut x_target = starting_x_target;
            let mut x = starting_x;
            let mut y_target = starting_y_target;
            let mut y = starting_y;
            let mut tune_target = starting_tune_target;
            let mut resonance_target = starting_resonance_target;
            let mut level_target = starting_level_target;
            let mut frequency_scale_target = starting_frequency_scale_target;
            let mut frequency_scale = starting_frequency_scale;
            let mut q_scale_target = starting_q_scale_target;
            let mut q_scale = starting_q_scale;
            let mut gain_scale_target = starting_gain_scale_target;
            let mut gain_scale = starting_gain_scale;
            let mut event_index = 0_usize;
            for (frame, slot) in output.iter_mut().enumerate() {
                while let Some(event) = events.get(event_index) {
                    if event.frame() as usize > frame {
                        break;
                    }
                    if let Event::Parameter { parameter, value, .. } = *event
                        && value.is_finite()
                    {
                        match parameter {
                            FORMANT_ENABLED => enabled = switch_value(value),
                            FORMANT_X => x_target = value.clamp(0.0, 1.0),
                            FORMANT_Y => y_target = value.clamp(0.0, 1.0),
                            _ => {
                                for index in 0..FORMANT_BAND_COUNT {
                                    if parameter == FORMANT_BAND_TUNE[index] {
                                        let semitones =
                                            value.clamp(FORMANT_BAND_TUNE_MIN, FORMANT_BAND_TUNE_MAX);
                                        tune_target[index] = semitones;
                                        frequency_scale_target[index] = 2.0_f64.powf(semitones / 12.0);
                                    } else if parameter == FORMANT_BAND_RESONANCE[index] {
                                        let percent = value
                                            .clamp(FORMANT_BAND_RESONANCE_MIN, FORMANT_BAND_RESONANCE_MAX);
                                        resonance_target[index] = percent;
                                        q_scale_target[index] = percent / 100.0;
                                    } else if parameter == FORMANT_BAND_LEVEL[index] {
                                        let decibels =
                                            value.clamp(FORMANT_BAND_LEVEL_MIN, FORMANT_BAND_LEVEL_MAX);
                                        level_target[index] = decibels;
                                        gain_scale_target[index] = 10.0_f64.powf(decibels / 20.0);
                                    }
                                }
                            }
                        }
                    }
                    event_index += 1;
                }
                enabled_mix += (enabled_goal(enabled) - enabled_mix) * self.coefficient;
                x += (x_target - x) * self.coefficient;
                y += (y_target - y) * self.coefficient;
                for index in 0..FORMANT_BAND_COUNT {
                    frequency_scale[index] +=
                        (frequency_scale_target[index] - frequency_scale[index]) * self.coefficient;
                    q_scale[index] += (q_scale_target[index] - q_scale[index]) * self.coefficient;
                    gain_scale[index] += (gain_scale_target[index] - gain_scale[index]) * self.coefficient;
                }
                let effective_x =
                    (x + modulation_sample(x_modulation, frame) * FORMANT_X_MODULATION).clamp(0.0, 1.0);
                let effective_y =
                    (y + modulation_sample(y_modulation, frame) * FORMANT_Y_MODULATION).clamp(0.0, 1.0);
                let vowel = formant_vowel(effective_x, effective_y);
                let dry = input.and_then(|source| source.get(frame)).copied().unwrap_or(0.0);
                let mut wet = 0.0;
                for (index, band) in state.bands.iter_mut().enumerate() {
                    let frequency = midi_to_hz(vowel.midi[index]) * frequency_scale[index];
                    let q = (vowel.q[index] * q_scale[index]).clamp(0.1, 64.0);
                    let gain = formant_magnitude(vowel.gain_db[index]) * gain_scale[index];
                    wet += band.bandpass(dry, frequency, q, self.sample_rate) * gain;
                }
                wet *= formant_magnitude(vowel.decibels);
                *slot = dry + (wet - dry) * enabled_mix;
            }
            self.enabled_target = enabled;
            self.enabled_mix = enabled_mix;
            self.x_target = x_target;
            self.x_current = x;
            self.y_target = y_target;
            self.y_current = y;
            self.band_tune_target = tune_target;
            self.band_resonance_target = resonance_target;
            self.band_level_target = level_target;
            self.band_frequency_scale_target = frequency_scale_target;
            self.band_frequency_scale_current = frequency_scale;
            self.band_q_scale_target = q_scale_target;
            self.band_q_scale_current = q_scale;
            self.band_gain_scale_target = gain_scale_target;
            self.band_gain_scale_current = gain_scale;
        }
    }
}
