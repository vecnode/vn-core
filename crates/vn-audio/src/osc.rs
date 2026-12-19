//! A synthesizer oscillator stack: unison, sub, modulation, sync, feedback and saturation.
//!
//! This is the Helm-like oscillator section. It is a generator node with optional frequency and
//! route-driven modulation inputs, one output per requested channel, fixed capacity and no
//! allocation in [`Processor::process`]. The primary bank has a bounded unison count, cents detune and stereo
//! spread; a second oscillator provides cross modulation/FM and hard sync; a half-frequency
//! sub oscillator adds weight; feedback and a soft-clip stage provide the wave shaping.
//!
//! The periodic waveforms are band-limited with the same PolyBLEP/PolyBLAMP kernels as the
//! reference [`crate::Signal`]. Unison uses Helm's gain table (`1 / sqrt(floor(voices / 2) + 1)`),
//! not `1 / voices`, and the stack itself only has a wide safety clamp; the synth graph's
//! [`crate::HardClip`] supplies Helm's `±2.1` master ceiling, so a hot unison patch keeps its
//! peak and RMS instead of being flattened per oscillator.

use std::f64::consts::TAU;

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::parameter::{
    ParameterChoice, ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale,
};
use crate::poly::Portamento;
use crate::processor::{PrepareContext, ProcessContext, Processor};
use crate::signal::{poly_blep, sawtooth, square, triangle};
use crate::smooth;
use crate::voice::VoiceActivity;

/// The primary waveform parameter, a [`OscWaveform::code`].
pub const WAVEFORM: ParameterId = ParameterId::new(0);
/// The base frequency parameter, in hertz.
pub const FREQUENCY: ParameterId = ParameterId::new(1);
/// The unison voice count, clamped to `1..=MAX_UNISON`.
pub const UNISON: ParameterId = ParameterId::new(2);
/// The unison detune spread, in cents, from `-DETUNE` to `+DETUNE`.
pub const DETUNE: ParameterId = ParameterId::new(3);
/// The unison stereo spread, in percent.
pub const SPREAD: ParameterId = ParameterId::new(4);
/// The sub oscillator level, in percent.
pub const SUB_LEVEL: ParameterId = ParameterId::new(5);
/// The sub oscillator waveform, a [`OscWaveform::code`].
pub const SUB_WAVEFORM: ParameterId = ParameterId::new(6);
/// The second oscillator waveform, a [`OscWaveform::code`].
pub const B_WAVEFORM: ParameterId = ParameterId::new(7);
/// The second oscillator's frequency ratio to the base frequency.
pub const B_RATIO: ParameterId = ParameterId::new(8);
/// The second oscillator's output level, in percent.
pub const B_LEVEL: ParameterId = ParameterId::new(9);
/// The bidirectional cross-modulation depth, in percent.
///
/// Each oscillator phase-modulates the other with the sine of its own phase; one hundred
/// percent is the Helm maximum of half a cycle of phase offset. The historical
/// [`FM_AMOUNT`] name is kept as an alias.
pub const FM_AMOUNT: ParameterId = ParameterId::new(10);
/// The current name for the bidirectional cross-modulation parameter.
pub const CROSS_MOD: ParameterId = FM_AMOUNT;
/// Hard-sync the second oscillator to the primary bank's wrap.
pub const SYNC: ParameterId = ParameterId::new(11);
/// The Helm-style output feedback amount, in percent; negative values invert the loop.
pub const FEEDBACK: ParameterId = ParameterId::new(12);
/// The output soft-clip drive, in percent.
pub const SATURATION: ParameterId = ParameterId::new(13);
/// The pulse width for [`OscWaveform::Pulse`], in percent.
pub const PULSE_WIDTH: ParameterId = ParameterId::new(14);
/// The frequency glide time, in milliseconds.
pub const PORTAMENTO_MS: ParameterId = ParameterId::new(15);
/// The sub oscillator's phase-shuffle warp, in percent.
pub const SUB_SHUFFLE: ParameterId = ParameterId::new(16);
/// The white-noise source level mixed into the stack, in percent.
pub const NOISE_LEVEL: ParameterId = ParameterId::new(17);
/// The sub oscillator's octave choice: `0` is one octave down, `1` is two octaves down.
pub const SUB_OCTAVE: ParameterId = ParameterId::new(18);
/// The second oscillator's unison voice count, clamped to `1..=MAX_UNISON`.
pub const B_UNISON: ParameterId = ParameterId::new(19);
/// The second oscillator's unison detune spread, in cents.
pub const B_DETUNE: ParameterId = ParameterId::new(20);
/// The second oscillator's unison stereo spread, in percent.
pub const B_SPREAD: ParameterId = ParameterId::new(21);
/// The primary oscillator's transpose in semitones.
pub const TRANSPOSE: ParameterId = ParameterId::new(22);
/// The primary oscillator's fine tune in cents.
pub const TUNE: ParameterId = ParameterId::new(23);
/// Whether the primary oscillator's unison voices are harmonic multiples.
pub const HARMONIZE: ParameterId = ParameterId::new(24);
/// The primary oscillator's level in percent.
pub const LEVEL: ParameterId = ParameterId::new(25);
/// The second oscillator's transpose in semitones.
pub const B_TRANSPOSE: ParameterId = ParameterId::new(26);
/// The second oscillator's fine tune in cents.
pub const B_TUNE: ParameterId = ParameterId::new(27);
/// Whether the second oscillator's unison voices are harmonic multiples.
pub const B_HARMONIZE: ParameterId = ParameterId::new(28);
/// The feedback oscillator's transpose in semitones, around the played note.
pub const FEEDBACK_TRANSPOSE: ParameterId = ParameterId::new(29);
/// The feedback oscillator's fine tune in cents.
pub const FEEDBACK_TUNE: ParameterId = ParameterId::new(30);

/// The most unison voices one stack can render.
pub const MAX_UNISON: usize = 15;
/// The wide safety ceiling on one oscillator stack's output.
///
/// A single band-limited voice stays near full scale and a 15-voice bank stays below this;
/// the Helm-style master clip is applied later by the voice graph, not per oscillator.
const OSC_SAFETY_LIMIT: f64 = 16.0;
const PARAM_COUNT: usize = 31;
const DEFAULT_FREQUENCY: f64 = 440.0;
const MAX_FREQUENCY: f64 = 20_000.0;
const SMOOTHING_SECONDS: f64 = 0.005;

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
        label: "Saw down",
    },
    ParameterChoice {
        value: 5.0,
        label: "Pulse",
    },
    ParameterChoice {
        value: 6.0,
        label: "Three step",
    },
    ParameterChoice {
        value: 7.0,
        label: "Four step",
    },
    ParameterChoice {
        value: 8.0,
        label: "Eight step",
    },
    ParameterChoice {
        value: 9.0,
        label: "Three pyramid",
    },
    ParameterChoice {
        value: 10.0,
        label: "Five pyramid",
    },
    ParameterChoice {
        value: 11.0,
        label: "Nine pyramid",
    },
];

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

const SUB_OCTAVE_CHOICES: &[ParameterChoice] = &[
    ParameterChoice {
        value: 0.0,
        label: "One octave down",
    },
    ParameterChoice {
        value: 1.0,
        label: "Two octaves down",
    },
];

const DEFAULT_NOISE_SEED: u64 = 0x4F53_435F_4E4F_4953;

const DEFAULT_TARGETS: [f64; PARAM_COUNT] = [
    0.0,
    DEFAULT_FREQUENCY,
    1.0,
    0.0,
    0.0,
    0.0,
    0.0,
    0.0,
    1.0,
    0.0,
    0.0,
    0.0,
    0.0,
    0.0,
    50.0,
    0.0,
    0.0,
    0.0,
    0.0,
    1.0,
    0.0,
    0.0,
    0.0,
    0.0,
    0.0,
    100.0,
    0.0,
    0.0,
    0.0,
    0.0,
    0.0,
];

/// The parameters this node declares.
pub const PARAMETERS: &[ParameterDescriptor] = &[
    ParameterDescriptor {
        id: WAVEFORM,
        name: "Waveform",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 11.0,
        kind: ParameterKind::Choice,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: WAVEFORM_CHOICES,
    },
    ParameterDescriptor {
        id: FREQUENCY,
        name: "Frequency",
        unit: "Hz",
        default: DEFAULT_FREQUENCY,
        min: 20.0,
        max: MAX_FREQUENCY,
        kind: ParameterKind::Number,
        scale: ParameterScale::Logarithmic,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: UNISON,
        name: "Unison",
        unit: "voices",
        default: 1.0,
        min: 1.0,
        max: MAX_UNISON as f64,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: DETUNE,
        name: "Detune",
        unit: "cents",
        default: 0.0,
        min: 0.0,
        max: 100.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 1,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: SPREAD,
        name: "Stereo spread",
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
        id: SUB_LEVEL,
        name: "Sub level",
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
        id: SUB_WAVEFORM,
        name: "Sub waveform",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 11.0,
        kind: ParameterKind::Choice,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: WAVEFORM_CHOICES,
    },
    ParameterDescriptor {
        id: B_WAVEFORM,
        name: "B waveform",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 11.0,
        kind: ParameterKind::Choice,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: WAVEFORM_CHOICES,
    },
    ParameterDescriptor {
        id: B_RATIO,
        name: "B ratio",
        unit: "×",
        default: 1.0,
        min: 0.25,
        max: 8.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Logarithmic,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: B_LEVEL,
        name: "B level",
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
        id: FM_AMOUNT,
        name: "Cross mod",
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
        id: SYNC,
        name: "Sync",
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
        id: FEEDBACK,
        name: "Feedback",
        unit: "%",
        default: 0.0,
        min: -100.0,
        max: 100.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: SATURATION,
        name: "Saturation",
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
        id: PULSE_WIDTH,
        name: "Pulse width",
        unit: "%",
        default: 50.0,
        min: 10.0,
        max: 90.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: PORTAMENTO_MS,
        name: "Portamento",
        unit: "ms",
        default: 0.0,
        min: 0.0,
        max: 2_000.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: SUB_SHUFFLE,
        name: "Sub shuffle",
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
        id: NOISE_LEVEL,
        name: "Noise level",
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
        id: SUB_OCTAVE,
        name: "Sub octave",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Choice,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: SUB_OCTAVE_CHOICES,
    },
    ParameterDescriptor {
        id: B_UNISON,
        name: "B unison",
        unit: "voices",
        default: 1.0,
        min: 1.0,
        max: MAX_UNISON as f64,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: B_DETUNE,
        name: "B detune",
        unit: "cents",
        default: 0.0,
        min: 0.0,
        max: 100.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 1,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: B_SPREAD,
        name: "B stereo spread",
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
        id: TRANSPOSE,
        name: "Transpose",
        unit: "semitones",
        default: 0.0,
        min: -48.0,
        max: 48.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: TUNE,
        name: "Tune",
        unit: "cents",
        default: 0.0,
        min: -100.0,
        max: 100.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: HARMONIZE,
        name: "Harmonize",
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
        id: LEVEL,
        name: "Level",
        unit: "%",
        default: 100.0,
        min: 0.0,
        max: 100.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: B_TRANSPOSE,
        name: "B transpose",
        unit: "semitones",
        default: 0.0,
        min: -48.0,
        max: 48.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: B_TUNE,
        name: "B tune",
        unit: "cents",
        default: 0.0,
        min: -100.0,
        max: 100.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: B_HARMONIZE,
        name: "B harmonize",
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
        id: FEEDBACK_TRANSPOSE,
        name: "Feedback transpose",
        unit: "semitones",
        default: 0.0,
        min: -24.0,
        max: 24.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: FEEDBACK_TUNE,
        name: "Feedback tune",
        unit: "cents",
        default: 0.0,
        min: -100.0,
        max: 100.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
];

/// The periodic waveforms the stack can generate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum OscWaveform {
    /// A sine from `-1` to `+1`.
    #[default]
    Sine,
    /// A band-limited triangle.
    Triangle,
    /// A band-limited square with a 50% duty cycle.
    Square,
    /// A rising band-limited sawtooth.
    Sawtooth,
    /// A falling band-limited sawtooth.
    SawDown,
    /// A band-limited pulse with the width given by [`PULSE_WIDTH`].
    Pulse,
    /// A rising three-level staircase.
    ThreeStep,
    /// A rising four-level staircase.
    FourStep,
    /// A rising eight-level staircase.
    EightStep,
    /// A three-level pyramid, built from band-limited squares.
    ThreePyramid,
    /// A five-level pyramid, built from band-limited squares.
    FivePyramid,
    /// A nine-level pyramid, built from band-limited squares.
    NinePyramid,
}

impl OscWaveform {
    /// Every waveform, in the order of its [`code`](Self::code).
    pub const ALL: [Self; 12] = [
        Self::Sine,
        Self::Triangle,
        Self::Square,
        Self::Sawtooth,
        Self::SawDown,
        Self::Pulse,
        Self::ThreeStep,
        Self::FourStep,
        Self::EightStep,
        Self::ThreePyramid,
        Self::FivePyramid,
        Self::NinePyramid,
    ];

    /// The numeric value a waveform parameter uses for this shape.
    #[must_use]
    pub const fn code(self) -> f64 {
        match self {
            Self::Sine => 0.0,
            Self::Triangle => 1.0,
            Self::Square => 2.0,
            Self::Sawtooth => 3.0,
            Self::SawDown => 4.0,
            Self::Pulse => 5.0,
            Self::ThreeStep => 6.0,
            Self::FourStep => 7.0,
            Self::EightStep => 8.0,
            Self::ThreePyramid => 9.0,
            Self::FivePyramid => 10.0,
            Self::NinePyramid => 11.0,
        }
    }

    /// Decode a waveform parameter value; fractions round to the nearest shape.
    ///
    /// A non-finite value or a value outside the declared range is refused, so a bad event
    /// leaves the current shape alone.
    #[must_use]
    pub fn from_code(value: f64) -> Option<Self> {
        if !value.is_finite() {
            return None;
        }
        let index = value.round();
        if !(0.0..=11.0).contains(&index) {
            return None;
        }
        Self::ALL.get(index as usize).copied()
    }

    /// A cheap, non-band-limited sample of one cycle for drawing.
    ///
    /// The preview has no phase increment and no PolyBLEP correction, so a square, step or
    /// saw edge is drawn as the naive step the shape describes. A non-finite phase previews
    /// as zero. The pulse width is clamped exactly as it is in the render path.
    #[must_use]
    pub fn preview(self, phase: f64, pulse_width: f64) -> f64 {
        if !phase.is_finite() {
            return 0.0;
        }
        sample_waveform(self, phase.rem_euclid(1.0), 0.0, pulse_width)
    }
}

/// An oscillator parameter that a routed modulation input can drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OscModulationTarget {
    /// Primary oscillator transpose, in semitones.
    Transpose,
    /// Primary oscillator fine tune, in cents.
    Tune,
    /// Second oscillator transpose, in semitones.
    BTranspose,
    /// Second oscillator fine tune, in cents.
    BTune,
    /// Feedback oscillator transpose, in semitones.
    FeedbackTranspose,
    /// Feedback oscillator fine tune, in cents.
    FeedbackTune,
    /// Primary oscillator level.
    Level,
    /// Second oscillator level.
    BLevel,
    /// Sub oscillator level.
    SubLevel,
    /// Noise level.
    NoiseLevel,
    /// Bidirectional cross modulation.
    CrossModulation,
    /// Output feedback amount.
    Feedback,
    /// Output saturation.
    Saturation,
    /// Pulse width.
    PulseWidth,
    /// Sub oscillator phase shuffle.
    SubShuffle,
    /// Primary unison detune.
    Detune,
    /// Second unison detune.
    BDetune,
}

impl OscModulationTarget {
    /// Every oscillator modulation target, in input order.
    pub const ALL: [Self; 17] = [
        Self::Transpose,
        Self::Tune,
        Self::BTranspose,
        Self::BTune,
        Self::FeedbackTranspose,
        Self::FeedbackTune,
        Self::Level,
        Self::BLevel,
        Self::SubLevel,
        Self::NoiseLevel,
        Self::CrossModulation,
        Self::Feedback,
        Self::Saturation,
        Self::PulseWidth,
        Self::SubShuffle,
        Self::Detune,
        Self::BDetune,
    ];

    /// The stable position in the input order.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// The oscillator modulation inputs enabled on one node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OscModulationInputs {
    mask: u32,
}

impl OscModulationInputs {
    /// No modulation inputs.
    #[must_use]
    pub const fn none() -> Self {
        Self { mask: 0 }
    }

    /// Enable one target.
    #[must_use]
    pub const fn with(mut self, target: OscModulationTarget) -> Self {
        self.mask |= 1 << target.index();
        self
    }

    /// Whether a target is enabled.
    #[must_use]
    pub const fn contains(self, target: OscModulationTarget) -> bool {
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

    /// The input channel of an enabled target, after the optional frequency-modulation input.
    #[must_use]
    pub fn input_index(self, frequency_modulation: bool, target: OscModulationTarget) -> Option<usize> {
        if !self.contains(target) {
            return None;
        }
        let mut index = usize::from(frequency_modulation);
        for candidate in OscModulationTarget::ALL {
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

/// A synthesizer oscillator stack with a bounded unison bank, second oscillator, sub oscillator,
/// sync, feedback and saturation.
#[derive(Debug)]
pub struct OscStack {
    channels: usize,
    frequency_modulation: bool,
    modulation: OscModulationInputs,
    targets: [f64; PARAM_COUNT],
    currents: [f64; PARAM_COUNT],
    phases: [f64; MAX_UNISON],
    b_phases: [f64; MAX_UNISON],
    sub_phase: f64,
    feedback_buffers: Vec<Vec<f64>>,
    feedback_write: Vec<usize>,
    sample_rate: f64,
    maximum_frequency: f64,
    smoothing_coefficient: f64,
    portamento: Portamento,
    noise_seed: u64,
    noise_state: Vec<u64>,
    activity: Option<VoiceActivity>,
}

impl OscStack {
    /// The parameters this node declares.
    pub const PARAMETERS: &'static [ParameterDescriptor] = PARAMETERS;

    /// A stack over `channels` channels (at least one), silent on its sub and second oscillator.
    #[must_use]
    pub fn new(channels: usize) -> Self {
        Self {
            channels: channels.max(1),
            frequency_modulation: false,
            modulation: OscModulationInputs::none(),
            targets: DEFAULT_TARGETS,
            currents: DEFAULT_TARGETS,
            phases: [0.0; MAX_UNISON],
            b_phases: [0.0; MAX_UNISON],
            sub_phase: 0.0,
            feedback_buffers: Vec::new(),
            feedback_write: Vec::new(),
            sample_rate: 0.0,
            maximum_frequency: 0.0,
            smoothing_coefficient: 1.0,
            portamento: Portamento::new(0.0, 0.0, DEFAULT_FREQUENCY),
            noise_seed: DEFAULT_NOISE_SEED,
            noise_state: Vec::new(),
            activity: None,
        }
    }

    /// Gate this stack with the built-in voice chain's activity flag.
    ///
    /// While the flag is down the stack writes silence and only applies parameter events, so an
    /// idle voice does not pay for its oscillators. The flag is raised before this node runs on
    /// a gate-on and lowered after the amplitude envelope's release, so it never cuts a note.
    pub(crate) fn with_activity(mut self, activity: VoiceActivity) -> Self {
        self.activity = Some(activity);
        self
    }

    /// Apply all parameter events without generating samples, for an inactive stack.
    fn absorb_parameter_events(&mut self, events: &[Event]) {
        for event in events {
            let Event::Parameter { parameter, value, .. } = *event;
            if !value.is_finite() {
                continue;
            }
            let index = parameter.get() as usize;
            if index >= PARAM_COUNT {
                continue;
            }
            let value = clamp_parameter(index, value);
            self.targets[index] = value;
            match index {
                FREQUENCY_INDEX => {
                    let frequency = value.min(self.maximum_frequency).max(0.0);
                    self.targets[index] = frequency;
                    self.portamento.set_target(frequency);
                }
                PORTAMENTO_MS_INDEX => {
                    self.currents[index] = value;
                    self.portamento.set_seconds(value / 1_000.0);
                }
                WAVEFORM_INDEX | UNISON_INDEX | SUB_WAVEFORM_INDEX | B_WAVEFORM_INDEX | SYNC_INDEX
                | SUB_OCTAVE_INDEX | B_UNISON_INDEX | HARMONIZE_INDEX | B_HARMONIZE_INDEX => {
                    self.currents[index] = value;
                }
                _ => {}
            }
        }
    }

    /// Set the deterministic seed for the noise source.
    #[must_use]
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.noise_seed = seed;
        self
    }

    fn seed_noise(&mut self) {
        self.noise_state.clear();
        for channel in 0..self.channels {
            let mut state = self
                .noise_seed
                .wrapping_add((channel as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            if state == 0 {
                state = 1;
            }
            self.noise_state.push(state);
        }
    }

    /// Add an audio-rate frequency modulation input before the output channels.
    ///
    /// The modulation channel is normalised to `-1..=1` and multiplies the base frequency by
    /// `2^(modulation * FREQUENCY_MODULATION_OCTAVES)`. The base frequency still comes from the
    /// [`FREQUENCY`] parameter or event.
    #[must_use]
    pub fn with_frequency_modulation(mut self) -> Self {
        self.frequency_modulation = true;
        self
    }

    /// Enable one route-driven modulation input.
    ///
    /// The input is added after the optional frequency-modulation input and before the output
    /// channels. The order of enabled targets follows [`OscModulationTarget::ALL`].
    #[must_use]
    pub fn with_modulation(mut self, target: OscModulationTarget) -> Self {
        self.modulation = self.modulation.with(target);
        self
    }

    /// Enable a prepared set of route-driven modulation inputs.
    #[must_use]
    pub fn with_modulation_inputs(mut self, inputs: OscModulationInputs) -> Self {
        self.modulation = inputs;
        self
    }

    /// Set a parameter target before the graph is prepared.
    ///
    /// This is the builder-side convenience for a fixed voice; a live change should use a
    /// [`FREQUENCY`]/[`WAVEFORM`]/... event through the engine. Returns `false` for an unknown
    /// parameter id.
    pub fn set_parameter(&mut self, parameter: ParameterId, value: f64) -> bool {
        let index = parameter.get() as usize;
        if index >= PARAM_COUNT {
            return false;
        }
        self.targets[index] = clamp_parameter(index, value);
        self.currents[index] = self.targets[index];
        if index == FREQUENCY_INDEX && self.maximum_frequency > 0.0 {
            self.targets[index] = self.targets[index].min(self.maximum_frequency);
            self.currents[index] = self.targets[index];
        }
        if index == FREQUENCY_INDEX {
            self.portamento.set_target(self.targets[index]);
        }
        if index == PORTAMENTO_MS_INDEX {
            self.portamento.set_seconds(self.targets[index] / 1_000.0);
        }
        true
    }

    fn wave(&self, waveform: OscWaveform, phase: f64, dt: f64, pulse_width: f64) -> f64 {
        sample_waveform(waveform, phase, dt, pulse_width)
    }
}

/// The frequency modulation input's range, in octaves around the base frequency.
pub const FREQUENCY_MODULATION_OCTAVES: f64 = 4.0;
/// The primary and second oscillator transpose modulation range, in semitones.
pub const TRANSPOSE_MODULATION_SEMITONES: f64 = 48.0;
/// The oscillator fine-tune modulation range, in cents.
pub const TUNE_MODULATION_CENTS: f64 = 100.0;
/// The feedback oscillator transpose modulation range, in semitones.
pub const FEEDBACK_TRANSPOSE_MODULATION_SEMITONES: f64 = 24.0;
/// The feedback oscillator fine-tune modulation range, in cents.
pub const FEEDBACK_TUNE_MODULATION_CENTS: f64 = 100.0;
/// The unison-detune modulation range, in cents.
pub const DETUNE_MODULATION_CENTS: f64 = 100.0;
/// The percentage-point range shared by the level, cross-modulation, feedback, saturation,
/// pulse-width and sub-shuffle modulation targets.
pub const OSCILLATOR_MODULATION_PERCENT: f64 = 100.0;

impl Processor for OscStack {
    fn input_channels(&self) -> usize {
        usize::from(self.frequency_modulation) + self.modulation.count()
    }

    fn output_channels(&self) -> usize {
        self.channels
    }

    fn parameters(&self) -> &'static [ParameterDescriptor] {
        PARAMETERS
    }

    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        let index = parameter.get() as usize;
        if index < PARAM_COUNT {
            Some(self.targets[index])
        } else {
            None
        }
    }

    fn prepare(&mut self, context: &PrepareContext) {
        self.sample_rate = if context.sample_rate.is_finite() && context.sample_rate > 0.0 {
            context.sample_rate
        } else {
            0.0
        };
        self.maximum_frequency = if self.sample_rate > 0.0 {
            (self.sample_rate * 0.45).min(MAX_FREQUENCY)
        } else {
            0.0
        };
        self.smoothing_coefficient = smooth::coefficient(SMOOTHING_SECONDS, self.sample_rate);
        for (index, target) in self.targets.iter_mut().enumerate() {
            *target = clamp_parameter(index, *target);
        }
        self.targets[FREQUENCY.get() as usize] =
            self.targets[FREQUENCY.get() as usize].min(self.maximum_frequency);
        self.currents = self.targets;
        self.portamento.set_sample_rate(self.sample_rate);
        self.portamento
            .set_seconds(self.targets[PORTAMENTO_MS.get() as usize] / 1_000.0);
        self.portamento.reset(self.targets[FREQUENCY.get() as usize]);
        self.phases = [0.0; MAX_UNISON];
        self.b_phases = [0.0; MAX_UNISON];
        self.sub_phase = 0.0;
        self.feedback_buffers = vec![vec![0.0; feedback_buffer_frames(self.sample_rate)]; self.channels];
        self.feedback_write = vec![0; self.channels];
        self.seed_noise();
    }

    fn reset(&mut self) {
        self.currents = self.targets;
        self.portamento
            .set_seconds(self.targets[PORTAMENTO_MS.get() as usize] / 1_000.0);
        self.portamento.reset(self.targets[FREQUENCY.get() as usize]);
        self.phases = [0.0; MAX_UNISON];
        self.b_phases = [0.0; MAX_UNISON];
        self.sub_phase = 0.0;
        for buffer in &mut self.feedback_buffers {
            buffer.fill(0.0);
        }
        self.feedback_write.fill(0);
        self.seed_noise();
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
        let frequency_modulation = if self.frequency_modulation {
            inputs.channel(0)
        } else {
            None
        };
        let mut modulation_channels = [None; OscModulationTarget::ALL.len()];
        if !self.modulation.is_empty() {
            let mut input = usize::from(self.frequency_modulation);
            for target in OscModulationTarget::ALL {
                if self.modulation.contains(target) {
                    modulation_channels[target.index()] = inputs.channel(input);
                    input += 1;
                }
            }
        }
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
        let starting_targets = self.targets;
        let starting_currents = self.currents;
        let starting_phases = self.phases;
        let starting_b_phases = self.b_phases;
        let starting_sub_phase = self.sub_phase;
        let starting_portamento = self.portamento;
        for channel in 0..channels {
            let Some(output) = outputs.channel_mut(channel) else {
                continue;
            };
            let mut targets = starting_targets;
            let mut currents = starting_currents;
            let mut phases = starting_phases;
            let mut b_phases = starting_b_phases;
            let mut sub_phase = starting_sub_phase;
            let mut portamento = starting_portamento;
            let mut noise_state = self.noise_state.get(channel).copied().unwrap_or(1);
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
                        if index < PARAM_COUNT {
                            let value = clamp_parameter(index, value);
                            targets[index] = value;
                            match index {
                                FREQUENCY_INDEX => {
                                    let frequency = value.min(self.maximum_frequency).max(0.0);
                                    targets[index] = frequency;
                                    portamento.set_target(frequency);
                                }
                                PORTAMENTO_MS_INDEX => {
                                    currents[index] = value;
                                    portamento.set_seconds(value / 1_000.0);
                                }
                                WAVEFORM_INDEX | UNISON_INDEX | SUB_WAVEFORM_INDEX | B_WAVEFORM_INDEX
                                | SYNC_INDEX | SUB_OCTAVE_INDEX | B_UNISON_INDEX | HARMONIZE_INDEX
                                | B_HARMONIZE_INDEX => {
                                    currents[index] = value;
                                }
                                _ => {}
                            }
                        }
                    }
                    event_index += 1;
                }
                for index in SMOOTHED {
                    currents[index] += (targets[index] - currents[index]) * self.smoothing_coefficient;
                }
                let base_frequency = portamento.advance();
                let modulation = if self.modulation.is_empty() {
                    [0.0; OscModulationTarget::ALL.len()]
                } else {
                    std::array::from_fn(|index| modulation_sample(modulation_channels[index], frame))
                };
                let pitch_bend = frequency_modulation
                    .and_then(|channel| channel.get(frame).copied())
                    .filter(|value| value.is_finite())
                    .unwrap_or(0.0)
                    .clamp(-1.0, 1.0);
                let frequency = (base_frequency * 2.0_f64.powf(pitch_bend * FREQUENCY_MODULATION_OCTAVES))
                    .clamp(0.0, self.maximum_frequency);
                let unison = (currents[UNISON_INDEX].round() as usize).clamp(1, MAX_UNISON);
                let detune = (currents[DETUNE_INDEX]
                    + modulation[OscModulationTarget::Detune.index()] * DETUNE_MODULATION_CENTS)
                    .clamp(0.0, 100.0);
                let spread = currents[SPREAD_INDEX] / 100.0;
                let pulse_width = ((currents[PULSE_WIDTH_INDEX]
                    + modulation[OscModulationTarget::PulseWidth.index()] * OSCILLATOR_MODULATION_PERCENT)
                    / 100.0)
                    .clamp(0.05, 0.95);
                let waveform = OscWaveform::from_code(currents[WAVEFORM_INDEX]).unwrap_or_default();
                let sub_waveform = OscWaveform::from_code(currents[SUB_WAVEFORM_INDEX]).unwrap_or_default();
                let b_waveform = OscWaveform::from_code(currents[B_WAVEFORM_INDEX]).unwrap_or_default();
                let sub_level = ((currents[SUB_LEVEL_INDEX]
                    + modulation[OscModulationTarget::SubLevel.index()] * OSCILLATOR_MODULATION_PERCENT)
                    .clamp(0.0, 100.0))
                    / 100.0;
                let sub_shuffle = (((currents[SUB_SHUFFLE_INDEX]
                    + modulation[OscModulationTarget::SubShuffle.index()] * OSCILLATOR_MODULATION_PERCENT)
                    .clamp(0.0, 100.0))
                    / 100.0)
                    .clamp(0.0, 1.0)
                    * 0.9;
                let noise_level = ((currents[NOISE_LEVEL_INDEX]
                    + modulation[OscModulationTarget::NoiseLevel.index()] * OSCILLATOR_MODULATION_PERCENT)
                    .clamp(0.0, 100.0))
                    / 100.0;
                let sub_ratio = if currents[SUB_OCTAVE_INDEX] >= 0.5 {
                    0.25
                } else {
                    0.5
                };
                let a_transpose = currents[TRANSPOSE_INDEX]
                    + modulation[OscModulationTarget::Transpose.index()] * TRANSPOSE_MODULATION_SEMITONES;
                let a_tune = currents[TUNE_INDEX]
                    + modulation[OscModulationTarget::Tune.index()] * TUNE_MODULATION_CENTS;
                let a_harmonize = currents[HARMONIZE_INDEX] >= 0.5;
                let a_level = ((currents[LEVEL_INDEX]
                    + modulation[OscModulationTarget::Level.index()] * OSCILLATOR_MODULATION_PERCENT)
                    .clamp(0.0, 100.0))
                    / 100.0;
                let b_transpose = currents[B_TRANSPOSE_INDEX]
                    + modulation[OscModulationTarget::BTranspose.index()] * TRANSPOSE_MODULATION_SEMITONES;
                let b_tune = currents[B_TUNE_INDEX]
                    + modulation[OscModulationTarget::BTune.index()] * TUNE_MODULATION_CENTS;
                let b_harmonize = currents[B_HARMONIZE_INDEX] >= 0.5;
                let a_frequency = (frequency * 2.0_f64.powf((a_transpose + a_tune / 100.0) / 12.0))
                    .clamp(0.0, self.maximum_frequency);
                let b_frequency = (frequency
                    * currents[B_RATIO_INDEX]
                    * 2.0_f64.powf((b_transpose + b_tune / 100.0) / 12.0))
                .clamp(0.0, self.maximum_frequency);
                let b_unison = (currents[B_UNISON_INDEX].round() as usize).clamp(1, MAX_UNISON);
                let b_detune = (currents[B_DETUNE_INDEX]
                    + modulation[OscModulationTarget::BDetune.index()] * DETUNE_MODULATION_CENTS)
                    .clamp(0.0, 100.0);
                let b_spread = currents[B_SPREAD_INDEX] / 100.0;
                let b_level = ((currents[B_LEVEL_INDEX]
                    + modulation[OscModulationTarget::BLevel.index()] * OSCILLATOR_MODULATION_PERCENT)
                    .clamp(0.0, 100.0))
                    / 100.0;
                let cross_amount = ((currents[FM_AMOUNT_INDEX]
                    + modulation[OscModulationTarget::CrossModulation.index()]
                        * OSCILLATOR_MODULATION_PERCENT)
                    .clamp(0.0, 100.0))
                    / 200.0;
                let feedback = ((currents[FEEDBACK_INDEX]
                    + modulation[OscModulationTarget::Feedback.index()] * OSCILLATOR_MODULATION_PERCENT)
                    .clamp(-100.0, 100.0))
                    / 100.0;
                let feedback_transpose = currents[FEEDBACK_TRANSPOSE_INDEX]
                    + modulation[OscModulationTarget::FeedbackTranspose.index()]
                        * FEEDBACK_TRANSPOSE_MODULATION_SEMITONES;
                let feedback_tune = currents[FEEDBACK_TUNE_INDEX]
                    + modulation[OscModulationTarget::FeedbackTune.index()] * FEEDBACK_TUNE_MODULATION_CENTS;
                let feedback_frequency = (base_frequency
                    * 2.0_f64.powf((feedback_transpose + feedback_tune / 100.0) / 12.0))
                .clamp(0.0, self.maximum_frequency);
                let feedback_delay = if feedback_frequency > 0.0 {
                    self.sample_rate / feedback_frequency
                } else {
                    1.0
                };
                let saturation = ((currents[SATURATION_INDEX]
                    + modulation[OscModulationTarget::Saturation.index()] * OSCILLATOR_MODULATION_PERCENT)
                    .clamp(0.0, 100.0))
                    / 100.0;
                let sync = currents[SYNC_INDEX] >= 0.5;
                let base_dt = (a_frequency / context.sample_rate).clamp(0.0, 0.45);
                let mut detune_ratios = [1.0; MAX_UNISON];
                let mut pans = [0.0; MAX_UNISON];
                for index in 0..unison {
                    let factor = if unison > 1 {
                        2.0 * index as f64 / (unison - 1) as f64 - 1.0
                    } else {
                        0.0
                    };
                    detune_ratios[index] = unison_ratio(index, unison, detune, a_harmonize);
                    pans[index] = spread * factor;
                }
                let mut master_wrap = false;
                for index in 0..unison {
                    let dt = (base_dt * detune_ratios[index]).clamp(0.0, 0.45);
                    let advanced = phases[index] + dt;
                    if index == 0 && advanced >= 1.0 {
                        master_wrap = true;
                    }
                    phases[index] = advanced - advanced.floor();
                }
                if sync && master_wrap {
                    b_phases = [0.0; MAX_UNISON];
                }
                let cross_from_primary = (TAU * phases[0]).sin() * cross_amount;
                let mut b_channel = 0.0;
                let b_unison_gain = helm_unison_gain(b_unison);
                for (index, phase) in b_phases.iter_mut().enumerate().take(b_unison) {
                    let factor = if b_unison > 1 {
                        2.0 * index as f64 / (b_unison - 1) as f64 - 1.0
                    } else {
                        0.0
                    };
                    let ratio = unison_ratio(index, b_unison, b_detune, b_harmonize);
                    let dt = (b_frequency * ratio / context.sample_rate).clamp(0.0, 0.45);
                    *phase = (*phase + dt).fract();
                    let shape_phase = (*phase + cross_from_primary).fract();
                    let sample = self.wave(b_waveform, shape_phase, dt, pulse_width);
                    b_channel += sample * b_unison_gain * pan_gain(b_spread * factor, channel, channels);
                }
                let sub_dt = (frequency * sub_ratio / context.sample_rate).clamp(0.0, 0.45);
                sub_phase = (sub_phase + sub_dt).fract();
                let (sub_shape_phase, sub_slope) = if sub_phase < 0.5 {
                    (sub_phase * (1.0 - sub_shuffle), 1.0 - sub_shuffle)
                } else {
                    (
                        0.5 * (1.0 - sub_shuffle) + (sub_phase - 0.5) * (1.0 + sub_shuffle),
                        1.0 + sub_shuffle,
                    )
                };
                let sub_sample = self.wave(sub_waveform, sub_shape_phase, sub_dt * sub_slope, pulse_width);
                let noise_sample = noise_level * next_noise(&mut noise_state);
                let cross_from_b = (TAU * b_phases[0]).sin() * cross_amount;
                let unison_gain = helm_unison_gain(unison);
                let mut channel_sum = 0.0;
                for index in 0..unison {
                    let dt = (base_dt * detune_ratios[index]).clamp(0.0, 0.45);
                    let shape_phase = (phases[index] + cross_from_b).fract();
                    let sample = self.wave(waveform, shape_phase, dt, pulse_width);
                    channel_sum += sample * unison_gain * a_level * pan_gain(pans[index], channel, channels);
                }
                channel_sum += b_level * b_channel + sub_level * sub_sample + noise_sample;
                let dry = saturate(channel_sum, saturation).clamp(-OSC_SAFETY_LIMIT, OSC_SAFETY_LIMIT);
                let delayed = if let Some(buffer) = self.feedback_buffers.get(channel) {
                    let capacity = buffer.len();
                    let write = self.feedback_write.get(channel).copied().unwrap_or(0);
                    if capacity > 2 {
                        let delay = feedback_delay.clamp(1.0, (capacity - 2) as f64);
                        let read = (write as f64 + capacity as f64 - delay) % capacity as f64;
                        let index = read.floor() as usize % capacity;
                        let next = (index + 1) % capacity;
                        let fraction = read - read.floor();
                        buffer[index] * (1.0 - fraction) + buffer[next] * fraction
                    } else {
                        0.0
                    }
                } else {
                    0.0
                };
                let output_sample = (dry + delayed * feedback).clamp(-OSC_SAFETY_LIMIT, OSC_SAFETY_LIMIT);
                if let Some(buffer) = self.feedback_buffers.get_mut(channel) {
                    let capacity = buffer.len();
                    if capacity > 2 {
                        let write = self.feedback_write.get(channel).copied().unwrap_or(0) % capacity;
                        buffer[write] = output_sample;
                        if let Some(slot) = self.feedback_write.get_mut(channel) {
                            *slot = (write + 1) % capacity;
                        }
                    }
                }
                *slot = output_sample;
            }
            self.targets = targets;
            self.currents = currents;
            self.phases = phases;
            self.b_phases = b_phases;
            self.sub_phase = sub_phase;
            self.portamento = portamento;
            if let Some(state) = self.noise_state.get_mut(channel) {
                *state = noise_state;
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

const WAVEFORM_INDEX: usize = 0;
const FREQUENCY_INDEX: usize = 1;
const UNISON_INDEX: usize = 2;
const DETUNE_INDEX: usize = 3;
const SPREAD_INDEX: usize = 4;
const SUB_LEVEL_INDEX: usize = 5;
const SUB_WAVEFORM_INDEX: usize = 6;
const B_WAVEFORM_INDEX: usize = 7;
const B_RATIO_INDEX: usize = 8;
const B_LEVEL_INDEX: usize = 9;
const FM_AMOUNT_INDEX: usize = 10;
const SYNC_INDEX: usize = 11;
const FEEDBACK_INDEX: usize = 12;
const SATURATION_INDEX: usize = 13;
const PULSE_WIDTH_INDEX: usize = 14;
const PORTAMENTO_MS_INDEX: usize = 15;
const SUB_SHUFFLE_INDEX: usize = 16;
const NOISE_LEVEL_INDEX: usize = 17;
const SUB_OCTAVE_INDEX: usize = 18;
const B_UNISON_INDEX: usize = 19;
const B_DETUNE_INDEX: usize = 20;
const B_SPREAD_INDEX: usize = 21;
const TRANSPOSE_INDEX: usize = 22;
const TUNE_INDEX: usize = 23;
const HARMONIZE_INDEX: usize = 24;
const LEVEL_INDEX: usize = 25;
const B_TRANSPOSE_INDEX: usize = 26;
const B_TUNE_INDEX: usize = 27;
const B_HARMONIZE_INDEX: usize = 28;
const FEEDBACK_TRANSPOSE_INDEX: usize = 29;
const FEEDBACK_TUNE_INDEX: usize = 30;

const SMOOTHED: [usize; 20] = [
    DETUNE_INDEX,
    SPREAD_INDEX,
    SUB_LEVEL_INDEX,
    B_RATIO_INDEX,
    B_LEVEL_INDEX,
    B_DETUNE_INDEX,
    B_SPREAD_INDEX,
    TRANSPOSE_INDEX,
    TUNE_INDEX,
    LEVEL_INDEX,
    B_TRANSPOSE_INDEX,
    B_TUNE_INDEX,
    FM_AMOUNT_INDEX,
    FEEDBACK_INDEX,
    SATURATION_INDEX,
    PULSE_WIDTH_INDEX,
    SUB_SHUFFLE_INDEX,
    NOISE_LEVEL_INDEX,
    FEEDBACK_TRANSPOSE_INDEX,
    FEEDBACK_TUNE_INDEX,
];

/// The longest feedback delay any supported note and feedback tuning can request.
///
/// The base frequency's declared minimum is 20 Hz and the feedback tuning reaches 25 semitones
/// below it, so a four-hertz line is a safe lower bound for the one-period delay.
fn feedback_buffer_frames(sample_rate: f64) -> usize {
    if sample_rate.is_finite() && sample_rate > 0.0 {
        (sample_rate / 4.0).ceil() as usize + 2
    } else {
        2
    }
}

/// Helm's unison output gain for a voice count.
///
/// Helm's table is `scales[voices] = 1 / sqrt(floor(voices / 2) + 1)`: one and two voices are
/// unity, three and four are `1 / sqrt(2)`, five and six are `1 / sqrt(3)`, and so on. The
/// pairs mean the five-voice saw fixture is about 9 dB louder than a `1 / voices` sum, which
/// is the Helm unison parity target.
fn helm_unison_gain(voices: usize) -> f64 {
    let voices = voices.clamp(1, MAX_UNISON);
    1.0 / (((voices / 2) + 1) as f64).sqrt()
}

/// Helm's unison frequency ratio for one voice.
///
/// The detune amount is paired around the centre with alternating signs, then the optional
/// harmonize switch adds the voice index so the bank plays the harmonic series. Zero detune
/// and harmonize off gives exactly `1.0` for every voice.
fn unison_ratio(index: usize, voices: usize, detune_cents: f64, harmonize: bool) -> f64 {
    let denominator = voices.div_ceil(2).max(1) as f64;
    let slot = index.div_ceil(2) as f64 / denominator;
    let signed = if index % 2 == 1 { -1.0 } else { 1.0 };
    let amount = (detune_cents * slot * signed).clamp(-100.0, 100.0);
    let detune_ratio = 2.0_f64.powf(amount / 1_200.0);
    detune_ratio + if harmonize { index as f64 } else { 0.0 }
}

fn clamp_parameter(index: usize, value: f64) -> f64 {
    let Some(descriptor) = PARAMETERS.get(index) else {
        return 0.0;
    };
    if value.is_finite() {
        value.clamp(descriptor.min, descriptor.max)
    } else {
        descriptor.default
    }
}

fn sample_waveform(waveform: OscWaveform, phase: f64, dt: f64, pulse_width: f64) -> f64 {
    match waveform {
        OscWaveform::Sine => (TAU * phase).sin(),
        OscWaveform::Triangle => triangle(phase, dt),
        OscWaveform::Square => square(phase, dt),
        OscWaveform::Sawtooth => sawtooth(phase, dt),
        OscWaveform::SawDown => -sawtooth(phase, dt),
        OscWaveform::Pulse => {
            let width = pulse_width.clamp(0.05, 0.95);
            let naive = if phase < width { 1.0 } else { -1.0 };
            let shifted = (phase - width).rem_euclid(1.0);
            naive + poly_blep(phase, dt) - poly_blep(shifted, dt)
        }
        OscWaveform::ThreeStep => step_wave(phase, dt, 3),
        OscWaveform::FourStep => step_wave(phase, dt, 4),
        OscWaveform::EightStep => step_wave(phase, dt, 8),
        OscWaveform::ThreePyramid => pyramid_wave(phase, dt, 3),
        OscWaveform::FivePyramid => pyramid_wave(phase, dt, 5),
        OscWaveform::NinePyramid => pyramid_wave(phase, dt, 9),
    }
}

fn step_wave(phase: f64, dt: f64, steps: usize) -> f64 {
    let steps = steps.max(2);
    let level = (phase * steps as f64).floor().clamp(0.0, (steps - 1) as f64);
    let naive = -1.0 + 2.0 * level / (steps - 1) as f64;
    // The wrap is a falling edge from +1 to -1; the internal edges rise by 2/(steps-1).
    let mut sample = naive - poly_blep(phase, dt);
    let correction = 1.0 / (steps - 1) as f64;
    for edge in 1..steps {
        let offset = edge as f64 / steps as f64;
        sample += correction * poly_blep((phase - offset).rem_euclid(1.0), dt);
    }
    sample
}

fn pyramid_wave(phase: f64, dt: f64, steps: usize) -> f64 {
    let squares = steps.saturating_sub(1).max(1);
    let mut sum = 0.0;
    for index in 0..squares {
        let offset = index as f64 / (2.0 * squares as f64);
        sum += square((phase + 0.75 + offset).rem_euclid(1.0), dt);
    }
    sum / squares as f64
}

fn pan_gain(pan: f64, channel: usize, channels: usize) -> f64 {
    if channels != 2 {
        return 1.0;
    }
    let pan = pan.clamp(-1.0, 1.0);
    if channel == 0 {
        if pan > 0.0 { 1.0 - pan } else { 1.0 }
    } else if pan < 0.0 {
        1.0 + pan
    } else {
        1.0
    }
}

fn saturate(sample: f64, amount: f64) -> f64 {
    if amount <= 0.0 {
        return sample;
    }
    let drive = 1.0 + amount * 9.0;
    (sample * drive).tanh() / drive.tanh()
}

/// Deterministic white noise in `-1..=1`; each channel keeps its own xorshift state.
fn next_noise(state: &mut u64) -> f64 {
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

    fn prepared(channels: usize) -> OscStack {
        let mut stack = OscStack::new(channels);
        stack.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block_frames: 256,
        });
        stack
    }

    fn render(stack: &mut OscStack, output: &mut [f64], events: &[Event]) {
        let frames = output.len();
        stack.process(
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

    fn render_stereo(stack: &mut OscStack, frames: usize, events: &[Event]) -> (Vec<f64>, Vec<f64>) {
        let mut data = vec![0.0; frames * 2];
        stack.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: frames,
            },
            InputBlock::empty(frames),
            OutputBlock::new(&mut data, 2, frames, frames),
            events,
        );
        let left = data[..frames].to_vec();
        let right = data[frames..].to_vec();
        (left, right)
    }

    #[test]
    fn a_single_voice_is_finite_and_bounded() {
        let mut stack = prepared(1);
        let mut output = [0.0; 4_096];
        render(&mut stack, &mut output, &[]);
        assert!(output.iter().all(|sample| sample.is_finite()));
        assert!(output.iter().all(|sample| sample.abs() <= OSC_SAFETY_LIMIT));
    }

    #[test]
    fn every_waveform_stays_finite_and_bounded() {
        for waveform in OscWaveform::ALL {
            let mut stack = prepared(1);
            let event = Event::parameter(NodeId::new(0), WAVEFORM, 0, waveform.code());
            let mut output = [0.0; 1_024];
            render(&mut stack, &mut output, &[event]);
            assert!(output.iter().all(|sample| sample.is_finite()));
            assert!(output.iter().all(|sample| sample.abs() <= OSC_SAFETY_LIMIT));
        }
    }

    #[test]
    fn unison_uses_helms_gain_table() {
        let mut single = prepared(1);
        let mut many = prepared(1);
        let event = Event::parameter(NodeId::new(0), UNISON, 0, 15.0);
        let mut a = [0.0; 512];
        let mut b = [0.0; 512];
        render(&mut single, &mut a, &[]);
        render(&mut many, &mut b, &[event]);
        let ratio = 15.0 * helm_unison_gain(15);
        for (left, right) in a.iter().zip(b.iter()) {
            assert!(
                (left * ratio - right).abs() < 1e-9,
                "15 coherent voices should scale by {ratio}: {left} -> {right}"
            );
        }
        // Five voices are the Helm fixture's 1/sqrt(3) case, not 1/5.
        assert!((helm_unison_gain(5) - 1.0 / 3.0_f64.sqrt()).abs() < 1e-12);
        assert!((helm_unison_gain(1) - 1.0).abs() < 1e-12);
        assert!((helm_unison_gain(2) - 1.0 / 2.0_f64.sqrt()).abs() < 1e-12);
    }

    #[test]
    fn detune_and_spread_separate_the_stereo_channels() {
        let mut stack = prepared(2);
        let events = [
            Event::parameter(NodeId::new(0), UNISON, 0, 2.0),
            Event::parameter(NodeId::new(0), DETUNE, 0, 50.0),
            Event::parameter(NodeId::new(0), SPREAD, 0, 100.0),
        ];
        let (left, right) = render_stereo(&mut stack, 1_024, &events);
        assert!(left.iter().any(|sample| sample.is_finite()));
        assert!(
            left != right,
            "the detuned unison did not spread across the channels"
        );
    }

    #[test]
    fn fm_and_feedback_change_the_output() {
        let mut plain = prepared(1);
        let mut modulated = prepared(1);
        let mut a = [0.0; 256];
        let mut b = [0.0; 256];
        render(&mut plain, &mut a, &[]);
        let events = [
            Event::parameter(NodeId::new(0), B_LEVEL, 0, 50.0),
            Event::parameter(NodeId::new(0), FM_AMOUNT, 0, 50.0),
            Event::parameter(NodeId::new(0), FEEDBACK, 0, 50.0),
            Event::parameter(NodeId::new(0), SATURATION, 0, 50.0),
        ];
        render(&mut modulated, &mut b, &events);
        assert_ne!(a, b);
        assert!(b.iter().all(|sample| sample.is_finite()));
    }

    #[test]
    fn sub_and_sync_are_finite_under_extreme_settings() {
        let mut stack = prepared(1);
        let events = [
            Event::parameter(NodeId::new(0), WAVEFORM, 0, OscWaveform::Sawtooth.code()),
            Event::parameter(NodeId::new(0), UNISON, 0, 15.0),
            Event::parameter(NodeId::new(0), DETUNE, 0, 100.0),
            Event::parameter(NodeId::new(0), SPREAD, 0, 100.0),
            Event::parameter(NodeId::new(0), SUB_LEVEL, 0, 100.0),
            Event::parameter(NodeId::new(0), B_WAVEFORM, 0, OscWaveform::Pulse.code()),
            Event::parameter(NodeId::new(0), B_RATIO, 0, 8.0),
            Event::parameter(NodeId::new(0), B_LEVEL, 0, 100.0),
            Event::parameter(NodeId::new(0), FM_AMOUNT, 0, 100.0),
            Event::parameter(NodeId::new(0), SYNC, 0, 1.0),
            Event::parameter(NodeId::new(0), FEEDBACK, 0, 100.0),
            Event::parameter(NodeId::new(0), SATURATION, 0, 100.0),
            Event::parameter(NodeId::new(0), PULSE_WIDTH, 0, 90.0),
        ];
        let mut output = [0.0; 4_096];
        render(&mut stack, &mut output, &events);
        assert!(output.iter().all(|sample| sample.is_finite()));
        assert!(output.iter().all(|sample| sample.abs() <= OSC_SAFETY_LIMIT));
    }

    #[test]
    fn portamento_changes_the_glide_not_the_target_readback() {
        let mut stack = prepared(1);
        let events = [
            Event::parameter(NodeId::new(0), PORTAMENTO_MS, 0, 100.0),
            Event::parameter(NodeId::new(0), FREQUENCY, 0, 880.0),
        ];
        let mut output = [0.0; 256];
        render(&mut stack, &mut output, &events);
        assert_eq!(stack.parameter_value(FREQUENCY), Some(880.0));
        assert_eq!(stack.parameter_value(PORTAMENTO_MS), Some(100.0));
        assert!(output.iter().all(|sample| sample.is_finite()));
    }

    #[test]
    fn reset_repeats_the_first_block() {
        let mut stack = prepared(1);
        let mut first = [0.0; 128];
        let mut second = [0.0; 128];
        render(&mut stack, &mut first, &[]);
        stack.reset();
        render(&mut stack, &mut second, &[]);
        assert_eq!(first, second);
    }

    #[test]
    fn parameter_ids_are_contiguous_and_read_back() {
        for (index, descriptor) in PARAMETERS.iter().enumerate() {
            assert_eq!(descriptor.id.get() as usize, index);
        }
        let stack = prepared(1);
        assert_eq!(stack.parameter_value(WAVEFORM), Some(0.0));
        assert_eq!(stack.parameter_value(UNISON), Some(1.0));
        assert_eq!(stack.parameter_value(ParameterId::new(99)), None);
    }

    #[test]
    fn waveform_codes_round_trip_and_reject_unknown_values() {
        for waveform in OscWaveform::ALL {
            assert_eq!(OscWaveform::from_code(waveform.code()), Some(waveform));
        }
        assert_eq!(OscWaveform::from_code(f64::NAN), None);
        assert_eq!(OscWaveform::from_code(-1.0), None);
        assert_eq!(OscWaveform::from_code(12.0), None);
    }

    #[test]
    fn the_step_waves_have_their_declared_levels() {
        assert_eq!(sample_waveform(OscWaveform::ThreeStep, 0.1, 0.0, 0.5), -1.0);
        assert_eq!(sample_waveform(OscWaveform::ThreeStep, 0.4, 0.0, 0.5), 0.0);
        assert_eq!(sample_waveform(OscWaveform::ThreeStep, 0.8, 0.0, 0.5), 1.0);
        assert_eq!(sample_waveform(OscWaveform::FourStep, 0.1, 0.0, 0.5), -1.0);
        assert!((sample_waveform(OscWaveform::FourStep, 0.3, 0.0, 0.5) + 1.0 / 3.0).abs() < 1e-12);
        assert!((sample_waveform(OscWaveform::FourStep, 0.6, 0.0, 0.5) - 1.0 / 3.0).abs() < 1e-12);
        assert_eq!(sample_waveform(OscWaveform::FourStep, 0.9, 0.0, 0.5), 1.0);
    }

    #[test]
    fn the_sub_shuffle_warp_changes_the_sub_output() {
        let render = |shuffle: f64| {
            let mut stack = OscStack::new(1);
            assert!(stack.set_parameter(SUB_LEVEL, 100.0));
            assert!(stack.set_parameter(SUB_SHUFFLE, shuffle));
            stack.prepare(&PrepareContext {
                sample_rate: 48_000.0,
                max_block_frames: 256,
            });
            let mut output = [0.0; 256];
            render(&mut stack, &mut output, &[]);
            output
        };
        let dry = render(0.0);
        let wet = render(60.0);
        assert_ne!(dry, wet);
        assert!(wet.iter().all(|sample| sample.is_finite()));
        assert!(wet.iter().all(|sample| sample.abs() <= OSC_SAFETY_LIMIT));
    }

    #[test]
    fn the_noise_source_is_seeded_deterministic_and_bounded() {
        let render = |seed: u64, noise: f64| {
            let mut stack = OscStack::new(1).with_seed(seed);
            assert!(stack.set_parameter(NOISE_LEVEL, noise));
            stack.prepare(&PrepareContext {
                sample_rate: 48_000.0,
                max_block_frames: 1_024,
            });
            let mut output = [0.0; 1_024];
            render(&mut stack, &mut output, &[]);
            output
        };
        let first = render(7, 100.0);
        let same = render(7, 100.0);
        let other = render(8, 100.0);
        let dry = render(7, 0.0);
        assert_eq!(first, same);
        assert_ne!(first, other);
        assert_ne!(first, dry);
        assert!(first.iter().all(|sample| sample.is_finite()));
        assert!(first.iter().all(|sample| sample.abs() <= OSC_SAFETY_LIMIT));
        assert_eq!(
            prepared(1).parameter_value(NOISE_LEVEL),
            Some(0.0),
            "the noise level starts at its descriptor default"
        );
    }

    #[test]
    fn the_sub_octave_choice_halves_the_sub_frequency() {
        let sub_only = |octave: f64| {
            let render_with = |level: f64| {
                let mut stack = OscStack::new(1).with_seed(1);
                assert!(stack.set_parameter(SUB_LEVEL, level));
                assert!(stack.set_parameter(SUB_WAVEFORM, OscWaveform::Sine.code()));
                assert!(stack.set_parameter(SUB_OCTAVE, octave));
                stack.prepare(&PrepareContext {
                    sample_rate: 48_000.0,
                    max_block_frames: 4_096,
                });
                let mut output = [0.0; 4_096];
                render(&mut stack, &mut output, &[]);
                output
            };
            let wet = render_with(100.0);
            let dry = render_with(0.0);
            let crossings = wet.iter().zip(dry.iter()).map(|(wet, dry)| wet - dry).fold(
                (0_usize, None::<f64>),
                |(count, previous), sample| {
                    let crossed = previous.is_some_and(|last| (last > 0.0) != (sample > 0.0));
                    (count + usize::from(crossed), Some(sample))
                },
            );
            crossings.0
        };
        let one_octave = sub_only(0.0);
        let two_octaves = sub_only(1.0);
        assert!(one_octave > 0 && two_octaves > 0);
        let ratio = one_octave as f64 / two_octaves as f64;
        assert!(
            (ratio - 2.0).abs() < 0.2,
            "one octave down had {one_octave} crossings, two had {two_octaves}"
        );
    }

    #[test]
    fn the_second_oscillator_has_its_own_unison_bank() {
        let render = |unison: f64, detune: f64, spread: f64| {
            let mut stack = OscStack::new(2);
            assert!(stack.set_parameter(B_LEVEL, 100.0));
            assert!(stack.set_parameter(B_WAVEFORM, OscWaveform::Sawtooth.code()));
            assert!(stack.set_parameter(B_UNISON, unison));
            assert!(stack.set_parameter(B_DETUNE, detune));
            assert!(stack.set_parameter(B_SPREAD, spread));
            stack.prepare(&PrepareContext {
                sample_rate: 48_000.0,
                max_block_frames: 512,
            });
            render_stereo(&mut stack, 512, &[])
        };
        let (left, right) = render(4.0, 20.0, 100.0);
        assert_ne!(left, right, "the second bank's spread must reach the stereo pair");
        assert!(left.iter().all(|sample| sample.is_finite()));
        assert!(right.iter().all(|sample| sample.is_finite()));
        assert!(left.iter().all(|sample| sample.abs() <= OSC_SAFETY_LIMIT));
        assert!(right.iter().all(|sample| sample.abs() <= OSC_SAFETY_LIMIT));
        let (solo, _) = render(1.0, 0.0, 0.0);
        assert_ne!(solo, left, "the B unison count must change the output");
    }

    fn magnitude(samples: &[f64], rate: f64, frequency: f64) -> f64 {
        let mut sine = 0.0;
        let mut cosine = 0.0;
        for (index, sample) in samples.iter().enumerate() {
            let phase = TAU * frequency * index as f64 / rate;
            sine += sample * phase.sin();
            cosine += sample * phase.cos();
        }
        2.0 * (sine * sine + cosine * cosine).sqrt() / samples.len() as f64
    }

    fn render_at(waveform: OscWaveform, rate: f64) -> Vec<f64> {
        let frames = rate as usize;
        let mut stack = OscStack::new(1);
        assert!(stack.set_parameter(FREQUENCY, 1_000.0));
        assert!(stack.set_parameter(WAVEFORM, waveform.code()));
        stack.prepare(&PrepareContext {
            sample_rate: rate,
            max_block_frames: frames,
        });
        let mut output = vec![0.0; frames];
        stack.process(
            &ProcessContext {
                sample_rate: rate,
                frame: 0,
                block_frames: frames,
            },
            InputBlock::empty(frames),
            OutputBlock::new(&mut output, 1, frames, frames),
            &[],
        );
        output
    }

    fn render_configured(rate: f64, frames: usize, configure: impl FnOnce(&mut OscStack)) -> Vec<f64> {
        let mut stack = OscStack::new(1);
        configure(&mut stack);
        stack.prepare(&PrepareContext {
            sample_rate: rate,
            max_block_frames: frames,
        });
        let mut output = vec![0.0; frames];
        stack.process(
            &ProcessContext {
                sample_rate: rate,
                frame: 0,
                block_frames: frames,
            },
            InputBlock::empty(frames),
            OutputBlock::new(&mut output, 1, frames, frames),
            &[],
        );
        output
    }

    #[test]
    fn harmonize_turns_the_unison_bank_into_the_harmonic_series() {
        let rate = 48_000.0;
        let frames = 48_000;
        let plain = render_configured(rate, frames, |stack| {
            assert!(stack.set_parameter(FREQUENCY, 1_000.0));
            assert!(stack.set_parameter(UNISON, 4.0));
        });
        let harmonized = render_configured(rate, frames, |stack| {
            assert!(stack.set_parameter(FREQUENCY, 1_000.0));
            assert!(stack.set_parameter(UNISON, 4.0));
            assert!(stack.set_parameter(HARMONIZE, 1.0));
        });
        assert!(magnitude(&plain, rate, 2_000.0) < 0.01);
        for (harmonic, frequency) in [(1, 1_000.0), (2, 2_000.0), (3, 3_000.0), (4, 4_000.0)] {
            let amplitude = magnitude(&harmonized, rate, frequency);
            let expected = helm_unison_gain(4);
            assert!(
                (amplitude - expected).abs() < 0.05,
                "harmonic {harmonic} amplitude {amplitude}, expected {expected}"
            );
        }
    }

    #[test]
    fn each_oscillator_has_its_own_transpose_tune_and_level() {
        let rate = 48_000.0;
        let frames = 48_000;
        let primary = render_configured(rate, frames, |stack| {
            assert!(stack.set_parameter(FREQUENCY, 1_000.0));
            assert!(stack.set_parameter(TRANSPOSE, 12.0));
        });
        assert!(magnitude(&primary, rate, 2_000.0) > 0.5);
        assert!(magnitude(&primary, rate, 1_000.0) < 0.05);
        let primary_detuned = render_configured(rate, frames, |stack| {
            assert!(stack.set_parameter(FREQUENCY, 1_000.0));
            assert!(stack.set_parameter(TUNE, 100.0));
        });
        let primary_plain = render_configured(rate, frames, |stack| {
            assert!(stack.set_parameter(FREQUENCY, 1_000.0));
        });
        assert_ne!(primary_detuned, primary_plain);

        let second = render_configured(rate, frames, |stack| {
            assert!(stack.set_parameter(FREQUENCY, 1_000.0));
            assert!(stack.set_parameter(LEVEL, 0.0));
            assert!(stack.set_parameter(B_LEVEL, 100.0));
            assert!(stack.set_parameter(B_WAVEFORM, OscWaveform::Sine.code()));
            assert!(stack.set_parameter(B_TRANSPOSE, 12.0));
        });
        assert!(magnitude(&second, rate, 2_000.0) > 0.5);
        assert!(magnitude(&second, rate, 1_000.0) < 0.05);

        let muted = render_configured(rate, frames, |stack| {
            assert!(stack.set_parameter(FREQUENCY, 1_000.0));
            assert!(stack.set_parameter(LEVEL, 0.0));
        });
        assert!(muted.iter().all(|sample| sample.abs() < 1e-12));
    }

    #[test]
    fn cross_modulation_phase_modulates_both_oscillators() {
        let rate = 48_000.0;
        let frames = 4_096;
        let dry_primary = render_configured(rate, frames, |stack| {
            assert!(stack.set_parameter(FREQUENCY, 1_000.0));
            assert!(stack.set_parameter(B_LEVEL, 0.0));
        });
        let wet_primary = render_configured(rate, frames, |stack| {
            assert!(stack.set_parameter(FREQUENCY, 1_000.0));
            assert!(stack.set_parameter(B_LEVEL, 0.0));
            assert!(stack.set_parameter(FM_AMOUNT, 100.0));
        });
        assert_ne!(dry_primary, wet_primary);
        let dry_second = render_configured(rate, frames, |stack| {
            assert!(stack.set_parameter(FREQUENCY, 1_000.0));
            assert!(stack.set_parameter(LEVEL, 0.0));
            assert!(stack.set_parameter(B_LEVEL, 100.0));
        });
        let wet_second = render_configured(rate, frames, |stack| {
            assert!(stack.set_parameter(FREQUENCY, 1_000.0));
            assert!(stack.set_parameter(LEVEL, 0.0));
            assert!(stack.set_parameter(B_LEVEL, 100.0));
            assert!(stack.set_parameter(FM_AMOUNT, 100.0));
        });
        assert_ne!(dry_second, wet_second);
        assert!(wet_primary.iter().all(|sample| sample.is_finite()));
        assert!(wet_second.iter().all(|sample| sample.is_finite()));
    }

    #[test]
    fn the_periodic_waveforms_keep_their_harmonic_profile_at_44_48_and_96_khz() {
        for rate in [44_100.0, 48_000.0, 96_000.0] {
            let sine = render_at(OscWaveform::Sine, rate);
            let fundamental = magnitude(&sine, rate, 1_000.0);
            assert!(fundamental > 0.9, "sine fundamental at {rate}: {fundamental}");
            assert!(magnitude(&sine, rate, 2_000.0) < 0.01);
            assert!(magnitude(&sine, rate, 3_000.0) < 0.01);
            assert!(magnitude(&sine, rate, 1_234.0) < 0.01, "sine alias at {rate}");

            let saw = render_at(OscWaveform::Sawtooth, rate);
            let saw_fundamental = magnitude(&saw, rate, 1_000.0);
            let saw_second = magnitude(&saw, rate, 2_000.0) / saw_fundamental;
            let saw_third = magnitude(&saw, rate, 3_000.0) / saw_fundamental;
            assert!(saw_fundamental > 0.3, "saw fundamental at {rate}");
            assert!((saw_second - 0.5).abs() < 0.08, "saw h2 at {rate}: {saw_second}");
            assert!(
                (saw_third - 1.0 / 3.0).abs() < 0.08,
                "saw h3 at {rate}: {saw_third}"
            );
            assert!(magnitude(&saw, rate, 1_234.0) / saw_fundamental < 0.08);

            let square = render_at(OscWaveform::Square, rate);
            let square_fundamental = magnitude(&square, rate, 1_000.0);
            assert!(square_fundamental > 0.5, "square fundamental at {rate}");
            assert!(
                magnitude(&square, rate, 2_000.0) / square_fundamental < 0.08,
                "square h2 at {rate}"
            );
            let square_third = magnitude(&square, rate, 3_000.0) / square_fundamental;
            assert!(
                (square_third - 1.0 / 3.0).abs() < 0.08,
                "square h3 at {rate}: {square_third}"
            );

            let triangle = render_at(OscWaveform::Triangle, rate);
            let triangle_fundamental = magnitude(&triangle, rate, 1_000.0);
            assert!(triangle_fundamental > 0.5, "triangle fundamental at {rate}");
            assert!(
                magnitude(&triangle, rate, 2_000.0) / triangle_fundamental < 0.08,
                "triangle h2 at {rate}"
            );
            let triangle_third = magnitude(&triangle, rate, 3_000.0) / triangle_fundamental;
            assert!(
                (triangle_third - 1.0 / 9.0).abs() < 0.05,
                "triangle h3 at {rate}: {triangle_third}"
            );
        }
    }

    #[test]
    fn every_oscillator_waveform_has_a_finite_bounded_preview() {
        for waveform in OscWaveform::ALL {
            for step in 0..128 {
                let value = waveform.preview(step as f64 / 128.0, 35.0);
                assert!(value.is_finite(), "{waveform:?} at step {step}");
                assert!(value.abs() <= 1.0 + 1e-12, "{waveform:?} at step {step}: {value}");
            }
            assert!(waveform.preview(f64::NAN, 35.0).is_finite());
            assert_eq!(waveform.preview(2.25, 35.0), waveform.preview(0.25, 35.0));
        }
    }

    fn render_with_osc_modulation(
        target: OscModulationTarget,
        value: f64,
        frames: usize,
        configure: impl FnOnce(&mut OscStack),
    ) -> Vec<f64> {
        let mut stack = OscStack::new(1).with_modulation(target);
        configure(&mut stack);
        stack.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block_frames: frames,
        });
        let input = vec![value; frames];
        let mut output = vec![0.0; frames];
        let channels = stack.input_channels();
        stack.process(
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

    fn configure_osc_modulation_target(stack: &mut OscStack, target: OscModulationTarget) {
        assert!(stack.set_parameter(FREQUENCY, 220.0));
        assert!(stack.set_parameter(WAVEFORM, OscWaveform::Sine.code()));
        match target {
            OscModulationTarget::Transpose | OscModulationTarget::Tune => {}
            OscModulationTarget::BTranspose | OscModulationTarget::BTune => {
                assert!(stack.set_parameter(LEVEL, 0.0));
                assert!(stack.set_parameter(B_LEVEL, 100.0));
                assert!(stack.set_parameter(B_WAVEFORM, OscWaveform::Sine.code()));
                assert!(stack.set_parameter(B_RATIO, 1.0));
            }
            OscModulationTarget::FeedbackTranspose | OscModulationTarget::FeedbackTune => {
                assert!(stack.set_parameter(FEEDBACK, 80.0));
            }
            OscModulationTarget::Level => {
                assert!(stack.set_parameter(LEVEL, 0.0));
            }
            OscModulationTarget::BLevel => {
                assert!(stack.set_parameter(LEVEL, 0.0));
                assert!(stack.set_parameter(B_LEVEL, 0.0));
                assert!(stack.set_parameter(B_WAVEFORM, OscWaveform::Sine.code()));
                assert!(stack.set_parameter(B_RATIO, 1.0));
            }
            OscModulationTarget::SubLevel => {
                assert!(stack.set_parameter(LEVEL, 0.0));
                assert!(stack.set_parameter(SUB_LEVEL, 0.0));
            }
            OscModulationTarget::NoiseLevel => {
                assert!(stack.set_parameter(LEVEL, 0.0));
                assert!(stack.set_parameter(NOISE_LEVEL, 0.0));
            }
            OscModulationTarget::CrossModulation => {
                assert!(stack.set_parameter(B_LEVEL, 100.0));
                assert!(stack.set_parameter(B_WAVEFORM, OscWaveform::Sine.code()));
                assert!(stack.set_parameter(B_RATIO, 2.0));
            }
            OscModulationTarget::Feedback => {
                assert!(stack.set_parameter(FEEDBACK, 0.0));
            }
            OscModulationTarget::Saturation => {
                assert!(stack.set_parameter(SATURATION, 0.0));
            }
            OscModulationTarget::PulseWidth => {
                assert!(stack.set_parameter(WAVEFORM, OscWaveform::Pulse.code()));
                assert!(stack.set_parameter(PULSE_WIDTH, 50.0));
            }
            OscModulationTarget::SubShuffle => {
                assert!(stack.set_parameter(LEVEL, 0.0));
                assert!(stack.set_parameter(SUB_LEVEL, 100.0));
                assert!(stack.set_parameter(SUB_SHUFFLE, 0.0));
            }
            OscModulationTarget::Detune => {
                assert!(stack.set_parameter(UNISON, 4.0));
                assert!(stack.set_parameter(DETUNE, 0.0));
            }
            OscModulationTarget::BDetune => {
                assert!(stack.set_parameter(LEVEL, 0.0));
                assert!(stack.set_parameter(B_LEVEL, 100.0));
                assert!(stack.set_parameter(B_UNISON, 4.0));
                assert!(stack.set_parameter(B_DETUNE, 0.0));
                assert!(stack.set_parameter(B_WAVEFORM, OscWaveform::Sine.code()));
            }
        }
    }

    fn modulation_for_target(target: OscModulationTarget) -> f64 {
        match target {
            OscModulationTarget::Transpose
            | OscModulationTarget::BTranspose
            | OscModulationTarget::FeedbackTranspose => 0.25,
            OscModulationTarget::Tune
            | OscModulationTarget::BTune
            | OscModulationTarget::FeedbackTune
            | OscModulationTarget::SubShuffle
            | OscModulationTarget::Detune
            | OscModulationTarget::BDetune => 0.5,
            OscModulationTarget::PulseWidth => 0.4,
            _ => 1.0,
        }
    }

    #[test]
    fn modulation_input_indexes_follow_the_enabled_order() {
        let inputs = OscModulationInputs::none()
            .with(OscModulationTarget::Transpose)
            .with(OscModulationTarget::PulseWidth)
            .with(OscModulationTarget::BDetune);
        assert_eq!(inputs.count(), 3);
        assert_eq!(inputs.input_index(false, OscModulationTarget::Transpose), Some(0));
        assert_eq!(
            inputs.input_index(false, OscModulationTarget::PulseWidth),
            Some(1)
        );
        assert_eq!(inputs.input_index(false, OscModulationTarget::BDetune), Some(2));
        assert_eq!(inputs.input_index(true, OscModulationTarget::Transpose), Some(1));
        assert_eq!(inputs.input_index(false, OscModulationTarget::Feedback), None);
    }

    #[test]
    fn every_oscillator_modulation_target_changes_the_output() {
        for target in OscModulationTarget::ALL {
            let baseline = render_with_osc_modulation(target, 0.0, 4_096, |stack| {
                configure_osc_modulation_target(stack, target);
            });
            let modulated =
                render_with_osc_modulation(target, modulation_for_target(target), 4_096, |stack| {
                    configure_osc_modulation_target(stack, target);
                });
            assert!(
                baseline
                    .iter()
                    .zip(&modulated)
                    .any(|(left, right)| left.to_bits() != right.to_bits()),
                "{target:?} should change the oscillator output"
            );
        }
    }
}
