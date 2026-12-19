//! A stereo filter with one-pole and state-variable (biquad) forms.

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::parameter::{
    ParameterChoice, ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale,
};
use crate::processor::{PrepareContext, ProcessContext, Processor};
use crate::smooth;
use crate::voice::VoiceActivity;

/// The filter response parameter: 0 off, 1 low-pass, 2 high-pass, 3 band-pass, 4 notch, 5
/// low-pass 24 dB, 6 high-pass 24 dB, 7 band-pass 24 dB, 8 12 dB pass blend, 9 24 dB pass
/// blend, 10 low shelf, 11 band shelf, 12 high shelf.
pub const FILTER_TYPE: ParameterId = ParameterId::new(0);
/// The filter form parameter: `0` is one pole and `1` is biquad.
pub const FILTER_FORM: ParameterId = ParameterId::new(1);
/// The cutoff parameter, in hertz.
pub const CUTOFF: ParameterId = ParameterId::new(2);
/// The quality-factor parameter, used only by the biquad form.
pub const Q: ParameterId = ParameterId::new(3);
/// The input drive, in percent; zero is unity and one hundred is the strongest saturation.
pub const DRIVE: ParameterId = ParameterId::new(4);
/// Keyboard tracking in percent: one hundred tracks one octave of cutoff per octave of note.
pub const KEYTRACK: ParameterId = ParameterId::new(5);
/// The pass blend for response codes 8 and 9: 0 low-pass, 1 band-pass, 2 high-pass.
pub const BLEND: ParameterId = ParameterId::new(6);
/// The shelf gain in decibels for response codes 10, 11 and 12.
pub const SHELF_GAIN: ParameterId = ParameterId::new(7);
/// The filter-envelope depth in semitones: the envelope input adds this many semitones at its peak.
pub const ENV_DEPTH: ParameterId = ParameterId::new(8);

const DEFAULT_TYPE: usize = 1;
const DEFAULT_FORM: f64 = 1.0;
const DEFAULT_CUTOFF: f64 = 800.0;
const DEFAULT_Q: f64 = 0.71;
const DEFAULT_DRIVE: f64 = 0.0;
const DEFAULT_KEYTRACK: f64 = 0.0;
const DEFAULT_BLEND: f64 = 0.0;
const DEFAULT_SHELF_GAIN: f64 = 0.0;
const DEFAULT_ENV_DEPTH: f64 = 0.0;
const MIN_Q: f64 = 0.1;
const MAX_Q: f64 = 100.0;
/// The cutoff modulation input's range, in octaves around the base cutoff.
pub const CUTOFF_MODULATION_OCTAVES: f64 = 5.0;
/// The Q modulation input's range, in octaves around the base Q.
pub const Q_MODULATION_OCTAVES: f64 = 2.0;
/// The filter blend modulation range, in blend units.
pub const BLEND_MODULATION_RANGE: f64 = 1.0;
/// The filter drive modulation range, in percentage points.
pub const DRIVE_MODULATION_PERCENT: f64 = 100.0;
/// The keytrack-amount modulation range, in percentage points.
pub const KEYTRACK_MODULATION_PERCENT: f64 = 100.0;
/// The filter-envelope-depth modulation range, in semitones.
pub const ENV_DEPTH_MODULATION_SEMITONES: f64 = 128.0;

/// A filter parameter that a routed modulation input can drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FilterModulationTarget {
    /// Resonance (the Q parameter).
    Resonance,
    /// The pass blend.
    Blend,
    /// The input drive.
    Drive,
    /// The keytrack amount (distinct from the note input the filter already receives).
    Keytrack,
    /// The filter-envelope depth in semitones.
    EnvDepth,
}

impl FilterModulationTarget {
    /// Every filter modulation target, in input order.
    pub const ALL: [Self; 5] = [
        Self::Resonance,
        Self::Blend,
        Self::Drive,
        Self::Keytrack,
        Self::EnvDepth,
    ];

    /// The stable position in the input order.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// The filter modulation inputs enabled on one node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FilterModulationInputs {
    mask: u32,
}

impl FilterModulationInputs {
    /// No target inputs.
    #[must_use]
    pub const fn none() -> Self {
        Self { mask: 0 }
    }

    /// Enable one target.
    #[must_use]
    pub const fn with(mut self, target: FilterModulationTarget) -> Self {
        self.mask |= 1 << target.index();
        self
    }

    /// Whether a target is enabled.
    #[must_use]
    pub const fn contains(self, target: FilterModulationTarget) -> bool {
        self.mask & (1 << target.index()) != 0
    }

    /// How many target inputs are enabled.
    #[must_use]
    pub const fn count(self) -> usize {
        self.mask.count_ones() as usize
    }

    /// Whether no target input is enabled.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.mask == 0
    }
}
const TYPE_COUNT: usize = 13;

const TYPE_CHOICES: &[ParameterChoice] = &[
    ParameterChoice {
        value: 0.0,
        label: "Off",
    },
    ParameterChoice {
        value: 1.0,
        label: "Low-pass",
    },
    ParameterChoice {
        value: 2.0,
        label: "High-pass",
    },
    ParameterChoice {
        value: 3.0,
        label: "Band-pass",
    },
    ParameterChoice {
        value: 4.0,
        label: "Notch",
    },
    ParameterChoice {
        value: 5.0,
        label: "Low-pass 24 dB",
    },
    ParameterChoice {
        value: 6.0,
        label: "High-pass 24 dB",
    },
    ParameterChoice {
        value: 7.0,
        label: "Band-pass 24 dB",
    },
    ParameterChoice {
        value: 8.0,
        label: "Low-band-high blend 12 dB",
    },
    ParameterChoice {
        value: 9.0,
        label: "Low-band-high blend 24 dB",
    },
    ParameterChoice {
        value: 10.0,
        label: "Low shelf",
    },
    ParameterChoice {
        value: 11.0,
        label: "Band shelf",
    },
    ParameterChoice {
        value: 12.0,
        label: "High shelf",
    },
];

const FORM_CHOICES: &[ParameterChoice] = &[
    ParameterChoice {
        value: 0.0,
        label: "1-pole",
    },
    ParameterChoice {
        value: 1.0,
        label: "Biquad",
    },
];

/// The parameters this node declares.
pub const PARAMETERS: &[ParameterDescriptor] = &[
    ParameterDescriptor {
        id: FILTER_TYPE,
        name: "Type",
        unit: "",
        default: 1.0,
        min: 0.0,
        max: 12.0,
        kind: ParameterKind::Choice,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: TYPE_CHOICES,
    },
    ParameterDescriptor {
        id: FILTER_FORM,
        name: "Form",
        unit: "",
        default: 1.0,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Choice,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: FORM_CHOICES,
    },
    ParameterDescriptor {
        id: CUTOFF,
        name: "Cutoff",
        unit: "Hz",
        default: 800.0,
        min: 20.0,
        max: 20_000.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Logarithmic,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: Q,
        name: "Q",
        unit: "",
        default: 0.71,
        min: 0.5,
        max: 10.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: DRIVE,
        name: "Drive",
        unit: "%",
        default: DEFAULT_DRIVE,
        min: 0.0,
        max: 100.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: KEYTRACK,
        name: "Keytrack",
        unit: "%",
        default: DEFAULT_KEYTRACK,
        min: -100.0,
        max: 100.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: BLEND,
        name: "Blend",
        unit: "",
        default: DEFAULT_BLEND,
        min: 0.0,
        max: 2.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: SHELF_GAIN,
        name: "Shelf gain",
        unit: "dB",
        default: DEFAULT_SHELF_GAIN,
        min: -24.0,
        max: 24.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 1,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: ENV_DEPTH,
        name: "Env depth",
        unit: "semitones",
        default: DEFAULT_ENV_DEPTH,
        min: -128.0,
        max: 128.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
];

/// A stereo filter with a selectable response and a selectable one-pole or biquad form.
///
/// The biquad is a topology-preserving state-variable filter, so the cutoff and Q can be
/// changed while it runs without the coefficient instability a direct-form biquad would have.
/// The one-pole form is a topology-preserving bilinear one-pole low-pass, with its high-pass
/// output taken as `x - low`; the one-pole form is three decibels down at the cutoff, and the
/// biquad is when Q is `1 / sqrt(2)`. Band-pass and notch always use the biquad; the form
/// choice is ignored for them. The 24 dB responses follow Helm's two-stage state-variable
/// law: each stage uses `1 / sqrt(Q)` and a soft clip joins the stages, which is what makes
/// the response keep falling above the cutoff instead of flattening to this crate's older
/// cascade.
/// Cutoff, Q, form and response all move through short one-pole crossfades, and both filter
/// structures run all the time so a form change has warm state rather than a silent reset.
#[derive(Debug)]
pub struct Filter {
    channels: usize,
    cutoff_target: f64,
    current_cutoff: f64,
    q_target: f64,
    current_q: f64,
    drive_target: f64,
    current_drive: f64,
    keytrack_target: f64,
    current_keytrack: f64,
    blend_target: f64,
    current_blend: f64,
    shelf_gain_target: f64,
    current_shelf_gain: f64,
    env_depth_target: f64,
    current_env_depth: f64,
    type_target: usize,
    type_weights: [f64; TYPE_COUNT],
    form_parameter: f64,
    current_form: f64,
    maximum_cutoff: f64,
    cutoff_modulation: bool,
    q_modulation: bool,
    keytrack_modulation: bool,
    envelope_modulation: bool,
    blend_modulation: bool,
    drive_modulation: bool,
    keytrack_amount_modulation: bool,
    env_depth_modulation: bool,
    smoothing_seconds: f64,
    coefficient: f64,
    one_pole_state: Vec<f64>,
    biquad_ic1: Vec<f64>,
    biquad_ic2: Vec<f64>,
    helm24_ic1: Vec<f64>,
    helm24_ic2: Vec<f64>,
    helm24_ic1_b: Vec<f64>,
    helm24_ic2_b: Vec<f64>,
    helm24_lp_ic1: Vec<f64>,
    helm24_lp_ic2: Vec<f64>,
    helm24_hp_ic1: Vec<f64>,
    helm24_hp_ic2: Vec<f64>,
    helm24_bp_ic1: Vec<f64>,
    helm24_bp_ic2: Vec<f64>,
    low_shelf_ic1: Vec<f64>,
    low_shelf_ic2: Vec<f64>,
    band_shelf_ic1: Vec<f64>,
    band_shelf_ic2: Vec<f64>,
    high_shelf_ic1: Vec<f64>,
    high_shelf_ic2: Vec<f64>,
    activity: Option<VoiceActivity>,
}

impl Filter {
    /// The parameters this node declares.
    pub const PARAMETERS: &'static [ParameterDescriptor] = PARAMETERS;

    /// A stereo filter over `channels` channels (at least one), prepared with the declared
    /// defaults: a low-pass biquad at 800 Hz and Q 0.71.
    #[must_use]
    pub fn new(channels: usize) -> Self {
        let channels = channels.max(1);
        Self {
            channels,
            cutoff_target: DEFAULT_CUTOFF,
            current_cutoff: DEFAULT_CUTOFF,
            q_target: DEFAULT_Q,
            current_q: DEFAULT_Q,
            drive_target: DEFAULT_DRIVE,
            current_drive: DEFAULT_DRIVE,
            keytrack_target: DEFAULT_KEYTRACK,
            current_keytrack: DEFAULT_KEYTRACK,
            blend_target: DEFAULT_BLEND,
            current_blend: DEFAULT_BLEND,
            shelf_gain_target: DEFAULT_SHELF_GAIN,
            current_shelf_gain: DEFAULT_SHELF_GAIN,
            env_depth_target: DEFAULT_ENV_DEPTH,
            current_env_depth: DEFAULT_ENV_DEPTH,
            type_target: DEFAULT_TYPE,
            type_weights: type_weights(DEFAULT_TYPE),
            form_parameter: DEFAULT_FORM,
            current_form: DEFAULT_FORM,
            maximum_cutoff: 20_000.0,
            cutoff_modulation: false,
            q_modulation: false,
            keytrack_modulation: false,
            envelope_modulation: false,
            blend_modulation: false,
            drive_modulation: false,
            keytrack_amount_modulation: false,
            env_depth_modulation: false,
            smoothing_seconds: 0.010,
            coefficient: 1.0,
            one_pole_state: vec![0.0; channels],
            biquad_ic1: vec![0.0; channels],
            biquad_ic2: vec![0.0; channels],
            helm24_ic1: vec![0.0; channels],
            helm24_ic2: vec![0.0; channels],
            helm24_ic1_b: vec![0.0; channels],
            helm24_ic2_b: vec![0.0; channels],
            helm24_lp_ic1: vec![0.0; channels],
            helm24_lp_ic2: vec![0.0; channels],
            helm24_hp_ic1: vec![0.0; channels],
            helm24_hp_ic2: vec![0.0; channels],
            helm24_bp_ic1: vec![0.0; channels],
            helm24_bp_ic2: vec![0.0; channels],
            low_shelf_ic1: vec![0.0; channels],
            low_shelf_ic2: vec![0.0; channels],
            band_shelf_ic1: vec![0.0; channels],
            band_shelf_ic2: vec![0.0; channels],
            high_shelf_ic1: vec![0.0; channels],
            high_shelf_ic2: vec![0.0; channels],
            activity: None,
        }
    }

    /// Write silence and keep the parameter state while the built-in voice is idle.
    ///
    /// The filter's several state-variable forms all run every sample for a warm form change;
    /// a sleeping voice does not need any of them. Parameter events are still applied so a
    /// knob change made before the next note is not lost.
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
            if parameter == FILTER_TYPE {
                if let Some(target) = type_code(value) {
                    self.type_target = target;
                    self.type_weights = type_weights(target);
                }
            } else if parameter == FILTER_FORM {
                self.form_parameter = if value >= 0.5 { 1.0 } else { 0.0 };
                self.current_form = self.form_parameter;
            } else if parameter == CUTOFF {
                self.cutoff_target = value.clamp(0.0, self.maximum_cutoff);
                self.current_cutoff = self.cutoff_target;
            } else if parameter == Q {
                self.q_target = value.clamp(MIN_Q, MAX_Q);
                self.current_q = self.q_target;
            } else if parameter == DRIVE {
                self.drive_target = value.clamp(0.0, 100.0);
                self.current_drive = self.drive_target;
            } else if parameter == KEYTRACK {
                self.keytrack_target = value.clamp(-100.0, 100.0);
                self.current_keytrack = self.keytrack_target;
            } else if parameter == BLEND {
                self.blend_target = value.clamp(0.0, 2.0);
                self.current_blend = self.blend_target;
            } else if parameter == SHELF_GAIN {
                self.shelf_gain_target = value.clamp(-24.0, 24.0);
                self.current_shelf_gain = self.shelf_gain_target;
            } else if parameter == ENV_DEPTH {
                self.env_depth_target = value.clamp(-128.0, 128.0);
                self.current_env_depth = self.env_depth_target;
            }
        }
    }

    /// Set the smoother's time constant in seconds. Zero makes a change immediate.
    #[must_use]
    pub fn with_smoothing_seconds(mut self, seconds: f64) -> Self {
        self.smoothing_seconds = seconds.max(0.0);
        self
    }

    /// Start with a response code: 0 off, 1 low-pass, 2 high-pass, 3 band-pass, 4 notch,
    /// 5/6/7 the 24 dB low-pass, high-pass and band-pass responses, 8/9 the blended 12/24 dB
    /// pass responses and 10/11/12 the low, band and high shelves.
    #[must_use]
    pub fn with_type(mut self, code: f64) -> Self {
        if let Some(target) = type_code(code) {
            self.type_target = target;
            self.type_weights = type_weights(target);
        }
        self
    }

    /// Start with a form code: `0` for one pole, `1` for biquad.
    #[must_use]
    pub fn with_form(mut self, code: f64) -> Self {
        if code.is_finite() {
            self.form_parameter = if code >= 0.5 { 1.0 } else { 0.0 };
            self.current_form = self.form_parameter;
        }
        self
    }

    /// Start with a cutoff in hertz.
    #[must_use]
    pub fn with_cutoff(mut self, cutoff_hz: f64) -> Self {
        if cutoff_hz.is_finite() {
            let cutoff = cutoff_hz.clamp(0.0, self.maximum_cutoff);
            self.cutoff_target = cutoff;
            self.current_cutoff = cutoff;
        }
        self
    }

    /// Start with a quality factor.
    #[must_use]
    pub fn with_q(mut self, q: f64) -> Self {
        if q.is_finite() {
            let q = q.clamp(MIN_Q, MAX_Q);
            self.q_target = q;
            self.current_q = q;
        }
        self
    }

    /// Start with an input drive in percent: zero is unity.
    #[must_use]
    pub fn with_drive(mut self, percent: f64) -> Self {
        if percent.is_finite() {
            let drive = percent.clamp(0.0, 100.0);
            self.drive_target = drive;
            self.current_drive = drive;
        }
        self
    }

    /// Start with keyboard tracking in percent: one hundred tracks an octave per octave.
    #[must_use]
    pub fn with_keytrack(mut self, percent: f64) -> Self {
        if percent.is_finite() {
            let keytrack = percent.clamp(-100.0, 100.0);
            self.keytrack_target = keytrack;
            self.current_keytrack = keytrack;
        }
        self
    }

    /// Start with the pass blend: 0 low-pass, 1 band-pass, 2 high-pass.
    #[must_use]
    pub fn with_blend(mut self, blend: f64) -> Self {
        if blend.is_finite() {
            let blend = blend.clamp(0.0, 2.0);
            self.blend_target = blend;
            self.current_blend = blend;
        }
        self
    }

    /// Start with the shelf gain in decibels.
    #[must_use]
    pub fn with_shelf_gain(mut self, decibels: f64) -> Self {
        if decibels.is_finite() {
            let gain = decibels.clamp(-24.0, 24.0);
            self.shelf_gain_target = gain;
            self.current_shelf_gain = gain;
        }
        self
    }

    /// Start with the filter-envelope depth in semitones.
    #[must_use]
    pub fn with_env_depth(mut self, semitones: f64) -> Self {
        if semitones.is_finite() {
            let depth = semitones.clamp(-128.0, 128.0);
            self.env_depth_target = depth;
            self.current_env_depth = depth;
        }
        self
    }

    /// Add an audio-rate filter-envelope input after the other modulation inputs.
    ///
    /// The input is expected to be `0..=1`; at its peak it shifts the cutoff by the
    /// [`ENV_DEPTH`] semitones, exactly as Helm's filter envelope depth does. Negative depths
    /// lower the cutoff.
    #[must_use]
    pub fn with_envelope_modulation(mut self) -> Self {
        self.envelope_modulation = true;
        self
    }

    /// Add an audio-rate cutoff modulation input after the audio channels.
    ///
    /// The modulation channel is normalised to `-1..=1` and multiplies the base cutoff by
    /// `2^(modulation * CUTOFF_MODULATION_OCTAVES)`. The base cutoff still comes from the
    /// [`CUTOFF`] parameter or event.
    #[must_use]
    pub fn with_cutoff_modulation(mut self) -> Self {
        self.cutoff_modulation = true;
        self
    }

    /// Add an audio-rate Q modulation input after the audio and cutoff channels.
    ///
    /// The modulation channel is normalised to `-1..=1` and multiplies the base Q by
    /// `2^(modulation * Q_MODULATION_OCTAVES)`. The base Q still comes from the [`Q`]
    /// parameter or event.
    #[must_use]
    pub fn with_q_modulation(mut self) -> Self {
        self.q_modulation = true;
        self
    }

    /// Add a keyboard-tracking input after the audio and modulation channels.
    ///
    /// The input carries a MIDI note number normalised to `0..=1` by `127` (the voice signal's
    /// note channel); the filter converts it back to a note and offsets the cutoff by
    /// `(note - 60) / 12 * KEYTRACK / 100` octaves. At one hundred percent the cutoff follows
    /// the keyboard one-for-one, and at zero it is unchanged.
    #[must_use]
    pub fn with_keytrack_modulation(mut self) -> Self {
        self.keytrack_modulation = true;
        self
    }

    /// Add an audio-rate blend modulation input after the existing modulation channels.
    ///
    /// The modulation channel is normalised to `-1..=1`; its full-scale offset is
    /// [`BLEND_MODULATION_RANGE`] blend units.
    #[must_use]
    pub fn with_blend_modulation(mut self) -> Self {
        self.blend_modulation = true;
        self
    }

    /// Add an audio-rate drive modulation input after the other modulation channels.
    ///
    /// The modulation channel is normalised to `-1..=1`; its full-scale offset is
    /// [`DRIVE_MODULATION_PERCENT`] percentage points, clamped to the drive parameter range.
    #[must_use]
    pub fn with_drive_modulation(mut self) -> Self {
        self.drive_modulation = true;
        self
    }

    /// Add an audio-rate keytrack-amount modulation input after the other modulation channels.
    ///
    /// This input changes the keytrack amount; the separate
    /// [`with_keytrack_modulation`](Self::with_keytrack_modulation) input still carries the
    /// played note.
    #[must_use]
    pub fn with_keytrack_amount_modulation(mut self) -> Self {
        self.keytrack_amount_modulation = true;
        self
    }

    /// Add an audio-rate filter-envelope-depth modulation input after the other modulation
    /// channels.
    ///
    /// The modulation channel is normalised to `-1..=1`; its full-scale offset is
    /// [`ENV_DEPTH_MODULATION_SEMITONES`] semitones, clamped to the envelope-depth range.
    #[must_use]
    pub fn with_env_depth_modulation(mut self) -> Self {
        self.env_depth_modulation = true;
        self
    }

    /// The input channel of an enabled filter target, when that target is enabled.
    #[must_use]
    pub fn modulation_input_index(&self, target: FilterModulationTarget) -> Option<usize> {
        let mut index = self.channels;
        if self.cutoff_modulation {
            index += 1;
        }
        if self.q_modulation {
            if target == FilterModulationTarget::Resonance {
                return Some(index);
            }
            index += 1;
        }
        if self.keytrack_modulation {
            index += 1;
        }
        if self.envelope_modulation {
            index += 1;
        }
        if self.blend_modulation {
            if target == FilterModulationTarget::Blend {
                return Some(index);
            }
            index += 1;
        }
        if self.drive_modulation {
            if target == FilterModulationTarget::Drive {
                return Some(index);
            }
            index += 1;
        }
        if self.keytrack_amount_modulation {
            if target == FilterModulationTarget::Keytrack {
                return Some(index);
            }
            index += 1;
        }
        if self.env_depth_modulation && target == FilterModulationTarget::EnvDepth {
            return Some(index);
        }
        None
    }

    /// How many modulation inputs follow the audio channels: cutoff, Q, keytrack, envelope and
    /// the routed target inputs.
    #[must_use]
    pub fn modulation_channel_count(&self) -> usize {
        usize::from(self.cutoff_modulation)
            + usize::from(self.q_modulation)
            + usize::from(self.keytrack_modulation)
            + usize::from(self.envelope_modulation)
            + usize::from(self.blend_modulation)
            + usize::from(self.drive_modulation)
            + usize::from(self.keytrack_amount_modulation)
            + usize::from(self.env_depth_modulation)
    }
}

impl Processor for Filter {
    fn input_channels(&self) -> usize {
        self.channels + self.modulation_channel_count()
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
            FILTER_TYPE => Some(self.type_target as f64),
            FILTER_FORM => Some(self.form_parameter),
            CUTOFF => Some(self.cutoff_target),
            Q => Some(self.q_target),
            DRIVE => Some(self.drive_target),
            KEYTRACK => Some(self.keytrack_target),
            BLEND => Some(self.blend_target),
            SHELF_GAIN => Some(self.shelf_gain_target),
            ENV_DEPTH => Some(self.env_depth_target),
            _ => None,
        }
    }

    fn prepare(&mut self, context: &PrepareContext) {
        self.coefficient = smooth::coefficient(self.smoothing_seconds, context.sample_rate);
        self.maximum_cutoff = if context.sample_rate.is_finite() && context.sample_rate > 0.0 {
            context.sample_rate * 0.45
        } else {
            20_000.0
        };
        self.cutoff_target = self.cutoff_target.clamp(0.0, self.maximum_cutoff);
        self.current_cutoff = self.cutoff_target;
        self.q_target = self.q_target.clamp(MIN_Q, MAX_Q);
        self.current_q = self.q_target;
        self.drive_target = self.drive_target.clamp(0.0, 100.0);
        self.current_drive = self.drive_target;
        self.keytrack_target = self.keytrack_target.clamp(-100.0, 100.0);
        self.current_keytrack = self.keytrack_target;
        self.blend_target = self.blend_target.clamp(0.0, 2.0);
        self.current_blend = self.blend_target;
        self.shelf_gain_target = self.shelf_gain_target.clamp(-24.0, 24.0);
        self.current_shelf_gain = self.shelf_gain_target;
        self.env_depth_target = self.env_depth_target.clamp(-128.0, 128.0);
        self.current_env_depth = self.env_depth_target;
        self.type_weights = type_weights(self.type_target);
        self.current_form = self.form_target();
        self.one_pole_state.resize(self.channels, 0.0);
        self.one_pole_state.fill(0.0);
        self.biquad_ic1.resize(self.channels, 0.0);
        self.biquad_ic1.fill(0.0);
        self.biquad_ic2.resize(self.channels, 0.0);
        self.biquad_ic2.fill(0.0);
        self.helm24_ic1.resize(self.channels, 0.0);
        self.helm24_ic1.fill(0.0);
        self.helm24_ic2.resize(self.channels, 0.0);
        self.helm24_ic2.fill(0.0);
        self.helm24_ic1_b.resize(self.channels, 0.0);
        self.helm24_ic1_b.fill(0.0);
        self.helm24_ic2_b.resize(self.channels, 0.0);
        self.helm24_ic2_b.fill(0.0);
        for state in [
            &mut self.helm24_lp_ic1,
            &mut self.helm24_lp_ic2,
            &mut self.helm24_hp_ic1,
            &mut self.helm24_hp_ic2,
            &mut self.helm24_bp_ic1,
            &mut self.helm24_bp_ic2,
        ] {
            state.resize(self.channels, 0.0);
            state.fill(0.0);
        }
        self.low_shelf_ic1.resize(self.channels, 0.0);
        self.low_shelf_ic1.fill(0.0);
        self.low_shelf_ic2.resize(self.channels, 0.0);
        self.low_shelf_ic2.fill(0.0);
        self.band_shelf_ic1.resize(self.channels, 0.0);
        self.band_shelf_ic1.fill(0.0);
        self.band_shelf_ic2.resize(self.channels, 0.0);
        self.band_shelf_ic2.fill(0.0);
        self.high_shelf_ic1.resize(self.channels, 0.0);
        self.high_shelf_ic1.fill(0.0);
        self.high_shelf_ic2.resize(self.channels, 0.0);
        self.high_shelf_ic2.fill(0.0);
    }

    fn reset(&mut self) {
        self.current_cutoff = self.cutoff_target;
        self.current_q = self.q_target;
        self.current_drive = self.drive_target;
        self.current_keytrack = self.keytrack_target;
        self.current_blend = self.blend_target;
        self.current_shelf_gain = self.shelf_gain_target;
        self.current_env_depth = self.env_depth_target;
        self.type_weights = type_weights(self.type_target);
        self.current_form = self.form_target();
        self.one_pole_state.fill(0.0);
        self.biquad_ic1.fill(0.0);
        self.biquad_ic2.fill(0.0);
        self.helm24_ic1.fill(0.0);
        self.helm24_ic2.fill(0.0);
        self.helm24_ic1_b.fill(0.0);
        self.helm24_ic2_b.fill(0.0);
        self.helm24_lp_ic1.fill(0.0);
        self.helm24_lp_ic2.fill(0.0);
        self.helm24_hp_ic1.fill(0.0);
        self.helm24_hp_ic2.fill(0.0);
        self.helm24_bp_ic1.fill(0.0);
        self.helm24_bp_ic2.fill(0.0);
        self.low_shelf_ic1.fill(0.0);
        self.low_shelf_ic2.fill(0.0);
        self.band_shelf_ic1.fill(0.0);
        self.band_shelf_ic2.fill(0.0);
        self.high_shelf_ic1.fill(0.0);
        self.high_shelf_ic2.fill(0.0);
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
        let channels = self.channels.min(inputs.channels()).min(outputs.channels());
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
        let cutoff_mod = if self.cutoff_modulation {
            inputs.channel(self.channels)
        } else {
            None
        };
        let q_channel = self.channels + usize::from(self.cutoff_modulation);
        let q_mod = if self.q_modulation {
            inputs.channel(q_channel)
        } else {
            None
        };
        let keytrack_channel = q_channel + usize::from(self.q_modulation);
        let keytrack_mod = if self.keytrack_modulation {
            inputs.channel(keytrack_channel)
        } else {
            None
        };
        let envelope_channel = keytrack_channel + usize::from(self.keytrack_modulation);
        let envelope_mod = if self.envelope_modulation {
            inputs.channel(envelope_channel)
        } else {
            None
        };
        let blend_channel = envelope_channel + usize::from(self.envelope_modulation);
        let blend_mod = if self.blend_modulation {
            inputs.channel(blend_channel)
        } else {
            None
        };
        let drive_channel = blend_channel + usize::from(self.blend_modulation);
        let drive_mod = if self.drive_modulation {
            inputs.channel(drive_channel)
        } else {
            None
        };
        let keytrack_amount_channel = drive_channel + usize::from(self.drive_modulation);
        let keytrack_amount_mod = if self.keytrack_amount_modulation {
            inputs.channel(keytrack_amount_channel)
        } else {
            None
        };
        let env_depth_channel = keytrack_amount_channel + usize::from(self.keytrack_amount_modulation);
        let env_depth_mod = if self.env_depth_modulation {
            inputs.channel(env_depth_channel)
        } else {
            None
        };
        let starting_cutoff = self.current_cutoff;
        let starting_cutoff_target = self.cutoff_target;
        let starting_q = self.current_q;
        let starting_q_target = self.q_target;
        let starting_drive = self.current_drive;
        let starting_drive_target = self.drive_target;
        let starting_keytrack = self.current_keytrack;
        let starting_keytrack_target = self.keytrack_target;
        let starting_blend = self.current_blend;
        let starting_blend_target = self.blend_target;
        let starting_shelf_gain = self.current_shelf_gain;
        let starting_shelf_gain_target = self.shelf_gain_target;
        let starting_env_depth = self.current_env_depth;
        let starting_env_depth_target = self.env_depth_target;
        let starting_type_target = self.type_target;
        let starting_weights = self.type_weights;
        let starting_form_parameter = self.form_parameter;
        let starting_form = self.current_form;

        for channel in 0..channels {
            let Some(input) = inputs.channel(channel) else {
                continue;
            };
            let Some(output) = outputs.channel_mut(channel) else {
                continue;
            };
            let mut one_pole_state = self.one_pole_state.get(channel).copied().unwrap_or(0.0);
            let mut ic1 = self.biquad_ic1.get(channel).copied().unwrap_or(0.0);
            let mut ic2 = self.biquad_ic2.get(channel).copied().unwrap_or(0.0);
            let mut helm24_a1 = self.helm24_ic1.get(channel).copied().unwrap_or(0.0);
            let mut helm24_a2 = self.helm24_ic2.get(channel).copied().unwrap_or(0.0);
            let mut helm24_b1 = self.helm24_ic1_b.get(channel).copied().unwrap_or(0.0);
            let mut helm24_b2 = self.helm24_ic2_b.get(channel).copied().unwrap_or(0.0);
            let mut helm24_lp1 = self.helm24_lp_ic1.get(channel).copied().unwrap_or(0.0);
            let mut helm24_lp2 = self.helm24_lp_ic2.get(channel).copied().unwrap_or(0.0);
            let mut helm24_hp1 = self.helm24_hp_ic1.get(channel).copied().unwrap_or(0.0);
            let mut helm24_hp2 = self.helm24_hp_ic2.get(channel).copied().unwrap_or(0.0);
            let mut helm24_bp1 = self.helm24_bp_ic1.get(channel).copied().unwrap_or(0.0);
            let mut helm24_bp2 = self.helm24_bp_ic2.get(channel).copied().unwrap_or(0.0);
            let mut low_shelf_1 = self.low_shelf_ic1.get(channel).copied().unwrap_or(0.0);
            let mut low_shelf_2 = self.low_shelf_ic2.get(channel).copied().unwrap_or(0.0);
            let mut band_shelf_1 = self.band_shelf_ic1.get(channel).copied().unwrap_or(0.0);
            let mut band_shelf_2 = self.band_shelf_ic2.get(channel).copied().unwrap_or(0.0);
            let mut high_shelf_1 = self.high_shelf_ic1.get(channel).copied().unwrap_or(0.0);
            let mut high_shelf_2 = self.high_shelf_ic2.get(channel).copied().unwrap_or(0.0);
            let mut current_cutoff = starting_cutoff;
            let mut cutoff_target = starting_cutoff_target;
            let mut current_q = starting_q;
            let mut q_target = starting_q_target;
            let mut current_drive = starting_drive;
            let mut drive_target = starting_drive_target;
            let mut current_keytrack = starting_keytrack;
            let mut keytrack_target = starting_keytrack_target;
            let mut current_blend = starting_blend;
            let mut blend_target = starting_blend_target;
            let mut current_shelf_gain = starting_shelf_gain;
            let mut shelf_gain_target = starting_shelf_gain_target;
            let mut current_env_depth = starting_env_depth;
            let mut env_depth_target = starting_env_depth_target;
            let mut type_target = starting_type_target;
            let mut weights = starting_weights;
            let mut form_parameter = starting_form_parameter;
            let mut current_form = starting_form;
            let mut event_index = 0_usize;

            for (frame, slot) in output.iter_mut().enumerate() {
                while let Some(event) = events.get(event_index) {
                    if event.frame() as usize > frame {
                        break;
                    }
                    match *event {
                        Event::Parameter { parameter, value, .. } => {
                            if parameter == FILTER_TYPE {
                                if let Some(target) = type_code(value) {
                                    type_target = target;
                                }
                            } else if parameter == FILTER_FORM && value.is_finite() {
                                form_parameter = if value >= 0.5 { 1.0 } else { 0.0 };
                            } else if parameter == CUTOFF && value.is_finite() {
                                cutoff_target = value.clamp(0.0, self.maximum_cutoff);
                                if self.coefficient >= 1.0 {
                                    current_cutoff = cutoff_target;
                                }
                            } else if parameter == Q && value.is_finite() {
                                q_target = value.clamp(MIN_Q, MAX_Q);
                                if self.coefficient >= 1.0 {
                                    current_q = q_target;
                                }
                            } else if parameter == DRIVE && value.is_finite() {
                                drive_target = value.clamp(0.0, 100.0);
                                if self.coefficient >= 1.0 {
                                    current_drive = drive_target;
                                }
                            } else if parameter == KEYTRACK && value.is_finite() {
                                keytrack_target = value.clamp(-100.0, 100.0);
                                if self.coefficient >= 1.0 {
                                    current_keytrack = keytrack_target;
                                }
                            } else if parameter == BLEND && value.is_finite() {
                                blend_target = value.clamp(0.0, 2.0);
                                if self.coefficient >= 1.0 {
                                    current_blend = blend_target;
                                }
                            } else if parameter == SHELF_GAIN && value.is_finite() {
                                shelf_gain_target = value.clamp(-24.0, 24.0);
                                if self.coefficient >= 1.0 {
                                    current_shelf_gain = shelf_gain_target;
                                }
                            } else if parameter == ENV_DEPTH && value.is_finite() {
                                env_depth_target = value.clamp(-128.0, 128.0);
                                if self.coefficient >= 1.0 {
                                    current_env_depth = env_depth_target;
                                }
                            }
                        }
                    }
                    event_index += 1;
                }

                current_cutoff += (cutoff_target - current_cutoff) * self.coefficient;
                let base_cutoff = current_cutoff.clamp(0.0, self.maximum_cutoff);
                current_keytrack += (keytrack_target - current_keytrack) * self.coefficient;
                let keytrack_amount = (current_keytrack
                    + modulation_sample(keytrack_amount_mod, frame) * KEYTRACK_MODULATION_PERCENT)
                    .clamp(-100.0, 100.0);
                let keytrack = keytrack_octaves(keytrack_mod, frame, keytrack_amount);
                current_env_depth += (env_depth_target - current_env_depth) * self.coefficient;
                let env_depth = (current_env_depth
                    + modulation_sample(env_depth_mod, frame) * ENV_DEPTH_MODULATION_SEMITONES)
                    .clamp(-128.0, 128.0);
                let envelope = modulation_sample(envelope_mod, frame).clamp(0.0, 1.0) * env_depth / 12.0;
                let cutoff_modulation = modulation_sample(cutoff_mod, frame) * CUTOFF_MODULATION_OCTAVES;
                let cutoff = (base_cutoff * 2.0_f64.powf(keytrack + cutoff_modulation + envelope))
                    .clamp(0.0, self.maximum_cutoff);
                current_q += (q_target - current_q) * self.coefficient;
                let base_q = current_q.clamp(MIN_Q, MAX_Q);
                let q_modulation = modulation_sample(q_mod, frame) * Q_MODULATION_OCTAVES;
                let q = (base_q * 2.0_f64.powf(q_modulation)).clamp(MIN_Q, MAX_Q);
                current_drive += (drive_target - current_drive) * self.coefficient;
                let drive = ((current_drive
                    + modulation_sample(drive_mod, frame) * DRIVE_MODULATION_PERCENT)
                    .clamp(0.0, 100.0))
                    / 100.0;
                current_blend += (blend_target - current_blend) * self.coefficient;
                let blend = (current_blend + modulation_sample(blend_mod, frame) * BLEND_MODULATION_RANGE)
                    .clamp(0.0, 2.0);
                current_shelf_gain += (shelf_gain_target - current_shelf_gain) * self.coefficient;
                let shelf_gain_db = current_shelf_gain.clamp(-24.0, 24.0);
                let form_goal = if type_target >= 3 { 1.0 } else { form_parameter };
                current_form += (form_goal - current_form) * self.coefficient;
                if (current_form - form_goal).abs() < 1e-12 {
                    current_form = form_goal;
                }
                let target_index = type_target.min(TYPE_COUNT - 1);
                for (index, weight) in weights.iter_mut().enumerate() {
                    let goal = if index == target_index { 1.0 } else { 0.0 };
                    *weight += (goal - *weight) * self.coefficient;
                    if (*weight - goal).abs() < 1e-12 {
                        *weight = goal;
                    }
                }

                let input_sample = input.get(frame).copied().unwrap_or(0.0);
                let x = saturate(input_sample, drive);
                let g = smooth::tangent(cutoff, context.sample_rate);
                let one_pole_alpha = g / (1.0 + g);
                let one_pole_step = (x - one_pole_state) * one_pole_alpha;
                let one_pole_low = one_pole_step + one_pole_state;
                one_pole_state = one_pole_low + one_pole_step;
                let one_pole_high = x - one_pole_low;

                let k = 1.0 / q;
                let a1 = 1.0 / (1.0 + g * (g + k));
                let a2 = g * a1;
                let a3 = g * a2;
                let v3 = x - ic2;
                let v1 = a1 * ic1 + a2 * v3;
                let v2 = ic2 + a2 * ic1 + a3 * v3;
                ic1 = 2.0 * v1 - ic1;
                ic2 = 2.0 * v2 - ic2;
                let biquad_low = v2;
                let biquad_high = x - k * v1 - v2;
                let biquad_band = v1;
                let biquad_notch = x - k * v1;
                let low_amount = (1.0 - blend).clamp(0.0, 1.0).sqrt();
                let band_amount = (1.0 - (blend - 1.0).abs()).clamp(0.0, 1.0).sqrt();
                let high_amount = (blend - 1.0).clamp(0.0, 1.0).sqrt();
                let blend12 = low_amount * biquad_low + band_amount * biquad_band + high_amount * biquad_high;
                // Helm's 24 dB mode is a two-stage state-variable chain: the resonance is
                // square-rooted (halving the effective Q per stage), and a soft clip joins
                // the stages. The 24 dB low, high, band and blend responses each keep their
                // own second-stage state so a response crossfade stays aligned.
                let k24 = 1.0 / q.sqrt();
                let a1_24 = 1.0 / (1.0 + g * (g + k24));
                let a2_24 = g * a1_24;
                let a3_24 = g * a2_24;
                let helm24_v3 = x - helm24_a2;
                let helm24_v1 = a1_24 * helm24_a1 + a2_24 * helm24_v3;
                let helm24_v2 = helm24_a2 + a2_24 * helm24_a1 + a3_24 * helm24_v3;
                helm24_a1 = 2.0 * helm24_v1 - helm24_a1;
                helm24_a2 = 2.0 * helm24_v2 - helm24_a2;
                let helm24 = helm24_stage(
                    x,
                    helm24_v1,
                    helm24_v2,
                    k24,
                    a1_24,
                    a2_24,
                    a3_24,
                    low_amount,
                    band_amount,
                    high_amount,
                    &mut helm24_b1,
                    &mut helm24_b2,
                );
                let helm24_lp = helm24_stage(
                    x,
                    helm24_v1,
                    helm24_v2,
                    k24,
                    a1_24,
                    a2_24,
                    a3_24,
                    1.0,
                    0.0,
                    0.0,
                    &mut helm24_lp1,
                    &mut helm24_lp2,
                );
                let helm24_hp = helm24_stage(
                    x,
                    helm24_v1,
                    helm24_v2,
                    k24,
                    a1_24,
                    a2_24,
                    a3_24,
                    0.0,
                    0.0,
                    1.0,
                    &mut helm24_hp1,
                    &mut helm24_hp2,
                );
                let helm24_bp = helm24_stage(
                    x,
                    helm24_v1,
                    helm24_v2,
                    k24,
                    a1_24,
                    a2_24,
                    a3_24,
                    0.0,
                    1.0,
                    0.0,
                    &mut helm24_bp1,
                    &mut helm24_bp2,
                );

                let low_shelf = {
                    let (a1_s, a2_s, a3_s, m0, m1, m2) =
                        shelf_coefficients(0, cutoff, shelf_gain_db, context.sample_rate);
                    svf_output(
                        x,
                        a1_s,
                        a2_s,
                        a3_s,
                        m0,
                        m1,
                        m2,
                        &mut low_shelf_1,
                        &mut low_shelf_2,
                    )
                };
                let band_shelf = {
                    let (a1_s, a2_s, a3_s, m0, m1, m2) =
                        shelf_coefficients(1, cutoff, shelf_gain_db, context.sample_rate);
                    svf_output(
                        x,
                        a1_s,
                        a2_s,
                        a3_s,
                        m0,
                        m1,
                        m2,
                        &mut band_shelf_1,
                        &mut band_shelf_2,
                    )
                };
                let high_shelf = {
                    let (a1_s, a2_s, a3_s, m0, m1, m2) =
                        shelf_coefficients(2, cutoff, shelf_gain_db, context.sample_rate);
                    svf_output(
                        x,
                        a1_s,
                        a2_s,
                        a3_s,
                        m0,
                        m1,
                        m2,
                        &mut high_shelf_1,
                        &mut high_shelf_2,
                    )
                };

                let low = one_pole_low + (biquad_low - one_pole_low) * current_form;
                let high = one_pole_high + (biquad_high - one_pole_high) * current_form;
                let mut value = 0.0;
                value += weights[0] * x;
                value += weights[1] * low;
                value += weights[2] * high;
                value += weights[3] * biquad_band;
                value += weights[4] * biquad_notch;
                value += weights[5] * helm24_lp;
                value += weights[6] * helm24_hp;
                value += weights[7] * helm24_bp;
                value += weights[8] * blend12;
                value += weights[9] * helm24;
                value += weights[10] * low_shelf;
                value += weights[11] * band_shelf;
                value += weights[12] * high_shelf;
                *slot = value;
            }

            if let Some(state) = self.one_pole_state.get_mut(channel) {
                *state = one_pole_state;
            }
            if let Some(state) = self.biquad_ic1.get_mut(channel) {
                *state = ic1;
            }
            if let Some(state) = self.biquad_ic2.get_mut(channel) {
                *state = ic2;
            }
            if let Some(state) = self.helm24_ic1.get_mut(channel) {
                *state = helm24_a1;
            }
            if let Some(state) = self.helm24_ic2.get_mut(channel) {
                *state = helm24_a2;
            }
            if let Some(state) = self.helm24_ic1_b.get_mut(channel) {
                *state = helm24_b1;
            }
            if let Some(state) = self.helm24_ic2_b.get_mut(channel) {
                *state = helm24_b2;
            }
            if let Some(state) = self.helm24_lp_ic1.get_mut(channel) {
                *state = helm24_lp1;
            }
            if let Some(state) = self.helm24_lp_ic2.get_mut(channel) {
                *state = helm24_lp2;
            }
            if let Some(state) = self.helm24_hp_ic1.get_mut(channel) {
                *state = helm24_hp1;
            }
            if let Some(state) = self.helm24_hp_ic2.get_mut(channel) {
                *state = helm24_hp2;
            }
            if let Some(state) = self.helm24_bp_ic1.get_mut(channel) {
                *state = helm24_bp1;
            }
            if let Some(state) = self.helm24_bp_ic2.get_mut(channel) {
                *state = helm24_bp2;
            }
            if let Some(state) = self.low_shelf_ic1.get_mut(channel) {
                *state = low_shelf_1;
            }
            if let Some(state) = self.low_shelf_ic2.get_mut(channel) {
                *state = low_shelf_2;
            }
            if let Some(state) = self.band_shelf_ic1.get_mut(channel) {
                *state = band_shelf_1;
            }
            if let Some(state) = self.band_shelf_ic2.get_mut(channel) {
                *state = band_shelf_2;
            }
            if let Some(state) = self.high_shelf_ic1.get_mut(channel) {
                *state = high_shelf_1;
            }
            if let Some(state) = self.high_shelf_ic2.get_mut(channel) {
                *state = high_shelf_2;
            }
            self.current_cutoff = current_cutoff;
            self.cutoff_target = cutoff_target;
            self.current_q = current_q;
            self.q_target = q_target;
            self.current_drive = current_drive;
            self.drive_target = drive_target;
            self.current_keytrack = current_keytrack;
            self.keytrack_target = keytrack_target;
            self.current_blend = current_blend;
            self.blend_target = blend_target;
            self.current_shelf_gain = current_shelf_gain;
            self.shelf_gain_target = shelf_gain_target;
            self.current_env_depth = current_env_depth;
            self.env_depth_target = env_depth_target;
            self.type_target = type_target;
            self.type_weights = weights;
            self.form_parameter = form_parameter;
            self.current_form = current_form;
        }
    }
}

impl Filter {
    fn form_target(&self) -> f64 {
        if self.type_target >= 3 {
            1.0
        } else {
            self.form_parameter
        }
    }
}

fn svf_output(
    x: f64,
    a1: f64,
    a2: f64,
    a3: f64,
    m0: f64,
    m1: f64,
    m2: f64,
    ic1: &mut f64,
    ic2: &mut f64,
) -> f64 {
    let v3 = x - *ic2;
    let v1 = a1 * *ic1 + a2 * v3;
    let v2 = *ic2 + a2 * *ic1 + a3 * v3;
    *ic1 = 2.0 * v1 - *ic1;
    *ic2 = 2.0 * v2 - *ic2;
    m0 * x + m1 * v1 + m2 * v2
}

/// One output of Helm's two-stage 24 dB state-variable filter.
///
/// The first stage's state is shared by every response and already advanced; this computes
/// the response's first-stage output, soft-clips it, runs the second stage, and returns the
/// same response from the second stage. `ic1`/`ic2` are this response's own second-stage
/// state. Helm uses `sqrt(resonance)` (so `k = 1 / sqrt(q)`) and `tanh` between the stages.
// The arguments are the first stage's coefficients, its three response amounts and the
// response's own second-stage state; a tuple would hide which value is which at the call.
#[allow(clippy::too_many_arguments)]
fn helm24_stage(
    x: f64,
    v1: f64,
    v2: f64,
    k24: f64,
    a1: f64,
    a2: f64,
    a3: f64,
    low_amount: f64,
    band_amount: f64,
    high_amount: f64,
    ic1: &mut f64,
    ic2: &mut f64,
) -> f64 {
    let m0 = high_amount;
    let m1 = band_amount - k24 * high_amount;
    let m2 = low_amount - high_amount;
    let first_stage = m0 * x + m1 * v1 + m2 * v2;
    let distorted = first_stage.tanh();
    let v3 = distorted - *ic2;
    let v1_b = a1 * *ic1 + a2 * v3;
    let v2_b = *ic2 + a2 * *ic1 + a3 * v3;
    *ic1 = 2.0 * v1_b - *ic1;
    *ic2 = 2.0 * v2_b - *ic2;
    m0 * distorted + m1 * v1_b + m2 * v2_b
}

/// Helm's state-variable shelf coefficients for the low, band and high shelf choices.
fn shelf_coefficients(
    choice: usize,
    cutoff: f64,
    gain_db: f64,
    sample_rate: f64,
) -> (f64, f64, f64, f64, f64, f64) {
    let linear = 10.0_f64.powf(gain_db.clamp(-24.0, 24.0) / 20.0).max(1e-6);
    let gain = linear.sqrt();
    let mut g = smooth::tangent(cutoff, sample_rate);
    let (k, m0, m1, m2) = match choice {
        0 => {
            g /= gain.sqrt();
            (1.0, 1.0, gain - 1.0, gain * gain - 1.0)
        }
        1 => {
            let k = 1.0 / gain;
            (k, 1.0, k * (gain * gain - 1.0), 0.0)
        }
        _ => {
            g *= gain.sqrt();
            (1.0, gain * gain, gain * (1.0 - gain), 1.0 - gain * gain)
        }
    };
    let a1 = 1.0 / (1.0 + g * (g + k));
    let a2 = g * a1;
    let a3 = g * a2;
    (a1, a2, a3, m0, m1, m2)
}

fn modulation_sample(signal: Option<&[f64]>, frame: usize) -> f64 {
    signal
        .and_then(|channel| channel.get(frame).copied())
        .filter(|value| value.is_finite())
        .unwrap_or(0.0)
        .clamp(-1.0, 1.0)
}

fn keytrack_octaves(signal: Option<&[f64]>, frame: usize, percent: f64) -> f64 {
    let note = match signal.and_then(|channel| channel.get(frame).copied()) {
        Some(value) if value.is_finite() => value.clamp(0.0, 1.0) * 127.0,
        _ => 60.0,
    };
    (note - 60.0) / 12.0 * (percent / 100.0).clamp(-1.0, 1.0)
}

fn saturate(sample: f64, amount: f64) -> f64 {
    if amount <= 0.0 || !amount.is_finite() {
        return sample;
    }
    let drive = 1.0 + amount.clamp(0.0, 1.0) * 9.0;
    (sample * drive).tanh() / drive.tanh()
}

/// The magnitude response of the filter's target settings at one frequency, in decibels.
///
/// This is a control-side calculation for a response curve. It evaluates the same one-pole
/// and topology-preserving biquad equations the render path uses, with the target cutoff, Q,
/// form and response. It is pure, allocates nothing and does not touch a [`Filter`]. A
/// non-finite query, an off filter or an invalid response returns `0 dB`.
///
/// The render path smooths every parameter; this reports the settings the filter is heading
/// toward, which is what a response view should draw.
#[must_use]
pub fn filter_response_db(
    frequency_hz: f64,
    sample_rate: f64,
    filter_type: f64,
    form: f64,
    cutoff_hz: f64,
    q: f64,
) -> f64 {
    filter_response_db_with(
        frequency_hz,
        sample_rate,
        filter_type,
        form,
        cutoff_hz,
        q,
        0.0,
        0.0,
    )
}

/// The magnitude response with the pass blend and shelf gain included.
///
/// The 24 dB responses use Helm's square-root-resonance two-stage state-variable chain. The
/// render path also applies a soft clip between the stages, so this is the small-signal curve;
/// the rendered response rolls off a little faster above the cutoff than this linear estimate.
/// The response does not include drive, keytrack or envelope depth because those are runtime
/// inputs.
#[must_use]
pub fn filter_response_db_with(
    frequency_hz: f64,
    sample_rate: f64,
    filter_type: f64,
    form: f64,
    cutoff_hz: f64,
    q: f64,
    blend: f64,
    shelf_gain_db: f64,
) -> f64 {
    if !frequency_hz.is_finite() || !sample_rate.is_finite() || sample_rate <= 0.0 {
        return 0.0;
    }
    let response = type_code(filter_type).unwrap_or(0);
    if response == 0 {
        return 0.0;
    }
    let frequency = frequency_hz.abs().clamp(0.0, sample_rate * 0.499_999);
    let maximum_cutoff = sample_rate * 0.45;
    let cutoff = if cutoff_hz.is_finite() {
        cutoff_hz.clamp(0.0, maximum_cutoff)
    } else {
        DEFAULT_CUTOFF.clamp(0.0, maximum_cutoff)
    };
    let q = if q.is_finite() {
        q.clamp(MIN_Q, MAX_Q)
    } else {
        DEFAULT_Q
    };
    let form = if form.is_finite() && form >= 0.5 { 1.0 } else { 0.0 };
    let blend = if blend.is_finite() {
        blend.clamp(0.0, 2.0)
    } else {
        DEFAULT_BLEND
    };
    let shelf_gain_db = if shelf_gain_db.is_finite() {
        shelf_gain_db.clamp(-24.0, 24.0)
    } else {
        DEFAULT_SHELF_GAIN
    };
    let g = smooth::tangent(cutoff, sample_rate);
    let alpha = g / (1.0 + g);
    let angle = std::f64::consts::TAU * frequency / sample_rate;
    let z = Complex::exp(angle);
    let one_pole_state = Complex::new(2.0 * alpha, 0.0) / (z - Complex::new(1.0 - 2.0 * alpha, 0.0));
    let one_pole_low = Complex::new(alpha, 0.0) + Complex::new(1.0 - alpha, 0.0) * one_pole_state;
    let one_pole_high = Complex::new(1.0, 0.0) - one_pole_low;

    let k = 1.0 / q;
    let (a1, a2, a3) = svf_coefficients(g, k);
    let half_z = (z + Complex::new(1.0, 0.0)) * Complex::new(0.5, 0.0);
    let (v1, v2) = svf_transfer(a1, a2, a3, half_z);
    let low = v2;
    let high = Complex::new(1.0, 0.0) - Complex::new(k, 0.0) * v1 - v2;
    let band = v1;
    let notch = Complex::new(1.0, 0.0) - Complex::new(k, 0.0) * v1;
    let low_amount = (1.0 - blend).clamp(0.0, 1.0).sqrt();
    let band_amount = (1.0 - (blend - 1.0).abs()).clamp(0.0, 1.0).sqrt();
    let high_amount = (blend - 1.0).clamp(0.0, 1.0).sqrt();
    let k24 = 1.0 / q.sqrt();
    let (a1_24, a2_24, a3_24) = svf_coefficients(g, k24);
    let (v1_24, v2_24) = svf_transfer(a1_24, a2_24, a3_24, half_z);
    let low_24 = v2_24;
    let high_24 = Complex::new(1.0, 0.0) - Complex::new(k24, 0.0) * v1_24 - v2_24;
    let band_24 = v1_24;
    let stage_24 = low_24 * Complex::new(low_amount, 0.0)
        + band_24 * Complex::new(band_amount, 0.0)
        + high_24 * Complex::new(high_amount, 0.0);

    let gain = match response {
        1 => one_pole_low * Complex::new(1.0 - form, 0.0) + low * Complex::new(form, 0.0),
        2 => one_pole_high * Complex::new(1.0 - form, 0.0) + high * Complex::new(form, 0.0),
        3 => band,
        4 => notch,
        5 => low_24 * low_24,
        6 => high_24 * high_24,
        7 => band_24 * band_24,
        8 => {
            low * Complex::new(low_amount, 0.0)
                + band * Complex::new(band_amount, 0.0)
                + high * Complex::new(high_amount, 0.0)
        }
        9 => stage_24 * stage_24,
        10..=12 => {
            let (a1_s, a2_s, a3_s, m0, m1, m2) =
                shelf_coefficients(response - 10, cutoff, shelf_gain_db, sample_rate);
            let (v1_s, v2_s) = svf_transfer(a1_s, a2_s, a3_s, half_z);
            Complex::new(m0, 0.0) + Complex::new(m1, 0.0) * v1_s + Complex::new(m2, 0.0) * v2_s
        }
        _ => band * band,
    };
    let magnitude = gain.re.hypot(gain.im);
    if magnitude > 0.0 {
        20.0 * magnitude.log10()
    } else {
        f64::NEG_INFINITY
    }
}

fn svf_coefficients(g: f64, k: f64) -> (f64, f64, f64) {
    let a1 = 1.0 / (1.0 + g * (g + k));
    let a2 = g * a1;
    let a3 = g * a2;
    (a1, a2, a3)
}

fn svf_transfer(a1: f64, a2: f64, a3: f64, half_z: Complex) -> (Complex, Complex) {
    let b1 = half_z - Complex::new(a1, 0.0);
    let b2 = half_z - Complex::new(1.0 - a3, 0.0);
    let determinant = b1 * b2 + Complex::new(a2 * a2, 0.0);
    let ic1 = Complex::new(a2, 0.0) * (b2 - Complex::new(a3, 0.0)) / determinant;
    let ic2 = (Complex::new(a3, 0.0) * b1 + Complex::new(a2 * a2, 0.0)) / determinant;
    (half_z * ic1, half_z * ic2)
}

#[derive(Clone, Copy)]
struct Complex {
    re: f64,
    im: f64,
}

impl Complex {
    const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    fn exp(angle: f64) -> Self {
        Self {
            re: angle.cos(),
            im: angle.sin(),
        }
    }
}

impl std::ops::Add for Complex {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self::new(self.re + other.re, self.im + other.im)
    }
}

impl std::ops::Sub for Complex {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self::new(self.re - other.re, self.im - other.im)
    }
}

impl std::ops::Mul for Complex {
    type Output = Self;

    fn mul(self, other: Self) -> Self {
        Self::new(
            self.re * other.re - self.im * other.im,
            self.re * other.im + self.im * other.re,
        )
    }
}

impl std::ops::Div for Complex {
    type Output = Self;

    fn div(self, other: Self) -> Self {
        let norm = other.re * other.re + other.im * other.im;
        if norm > 0.0 {
            Self::new(
                (self.re * other.re + self.im * other.im) / norm,
                (self.im * other.re - self.re * other.im) / norm,
            )
        } else {
            Self::new(0.0, 0.0)
        }
    }
}

fn type_code(value: f64) -> Option<usize> {
    if !value.is_finite() {
        return None;
    }
    let code = value.round() as i64;
    usize::try_from(code).ok().filter(|code| *code < TYPE_COUNT)
}

fn type_weights(target: usize) -> [f64; TYPE_COUNT] {
    let mut weights = [0.0; TYPE_COUNT];
    if let Some(weight) = weights.get_mut(target.min(TYPE_COUNT - 1)) {
        *weight = 1.0;
    }
    weights
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;

    #[test]
    fn the_off_filter_has_a_flat_response() {
        assert_eq!(filter_response_db(100.0, RATE, 0.0, 1.0, 1_000.0, 0.71), 0.0);
        assert_eq!(filter_response_db(10_000.0, RATE, 0.0, 1.0, 1_000.0, 0.71), 0.0);
    }

    #[test]
    fn the_low_pass_keeps_the_low_end_and_removes_the_high_end() {
        let low = filter_response_db(100.0, RATE, 1.0, 1.0, 1_000.0, 0.71);
        let high = filter_response_db(10_000.0, RATE, 1.0, 1.0, 1_000.0, 0.71);
        assert!(low > -1.0, "low end: {low}");
        assert!(high < -30.0, "high end: {high}");
        let one_pole_high = filter_response_db(10_000.0, RATE, 1.0, 0.0, 1_000.0, 0.71);
        assert!(one_pole_high > high, "one pole is gentler than the biquad");
    }

    #[test]
    fn the_high_pass_keeps_the_high_end_and_removes_the_low_end() {
        let low = filter_response_db(100.0, RATE, 2.0, 1.0, 1_000.0, 0.71);
        let high = filter_response_db(10_000.0, RATE, 2.0, 1.0, 1_000.0, 0.71);
        assert!(low < -30.0, "low end: {low}");
        assert!(high > -1.0, "high end: {high}");
    }

    #[test]
    fn the_band_pass_peaks_near_the_cutoff_and_the_notch_falls_there() {
        let band_peak = filter_response_db(1_000.0, RATE, 3.0, 1.0, 1_000.0, 0.71);
        let band_far = filter_response_db(100.0, RATE, 3.0, 1.0, 1_000.0, 0.71);
        assert!(band_peak > -3.0, "band peak: {band_peak}");
        assert!(band_far < -20.0, "band far: {band_far}");
        let notch = filter_response_db(1_000.0, RATE, 4.0, 1.0, 1_000.0, 0.71);
        assert!(notch < -30.0, "notch: {notch}");
    }

    #[test]
    fn the_24_db_responses_are_steeper_than_the_12_db_ones() {
        let low_12 = filter_response_db(4_000.0, RATE, 1.0, 1.0, 1_000.0, 0.71);
        let low_24 = filter_response_db(4_000.0, RATE, 5.0, 1.0, 1_000.0, 0.71);
        assert!(low_24 < low_12 - 10.0, "low-pass: {low_24} vs {low_12}");
        let high_12 = filter_response_db(250.0, RATE, 2.0, 1.0, 1_000.0, 0.71);
        let high_24 = filter_response_db(250.0, RATE, 6.0, 1.0, 1_000.0, 0.71);
        assert!(high_24 < high_12 - 10.0, "high-pass: {high_24} vs {high_12}");
        let band_12 = filter_response_db(100.0, RATE, 3.0, 1.0, 1_000.0, 0.71);
        let band_24 = filter_response_db(100.0, RATE, 7.0, 1.0, 1_000.0, 0.71);
        assert!(band_24 < band_12 - 10.0, "band-pass: {band_24} vs {band_12}");
    }

    #[test]
    fn the_pass_blend_and_24_db_blend_are_steeper_and_move_between_responses() {
        let low_at_low = filter_response_db_with(100.0, RATE, 8.0, 1.0, 1_000.0, 0.71, 0.0, 0.0);
        let high_at_low = filter_response_db_with(100.0, RATE, 8.0, 1.0, 1_000.0, 0.71, 2.0, 0.0);
        assert!(low_at_low > high_at_low + 20.0);
        let low_at_high = filter_response_db_with(10_000.0, RATE, 8.0, 1.0, 1_000.0, 0.71, 0.0, 0.0);
        let high_at_high = filter_response_db_with(10_000.0, RATE, 8.0, 1.0, 1_000.0, 0.71, 2.0, 0.0);
        assert!(high_at_high > low_at_high + 20.0);
        let band_peak = filter_response_db_with(1_000.0, RATE, 8.0, 1.0, 1_000.0, 0.71, 1.0, 0.0);
        let band_low = filter_response_db_with(100.0, RATE, 8.0, 1.0, 1_000.0, 0.71, 1.0, 0.0);
        assert!(
            band_peak > band_low + 15.0,
            "band peak {band_peak}, band low {band_low}"
        );
        let low_12 = filter_response_db_with(4_000.0, RATE, 8.0, 1.0, 1_000.0, 0.71, 0.0, 0.0);
        let low_24 = filter_response_db_with(4_000.0, RATE, 9.0, 1.0, 1_000.0, 0.71, 0.0, 0.0);
        assert!(low_24 < low_12 - 10.0);
    }

    #[test]
    fn the_shelves_boost_or_cut_their_band() {
        let low_boost = filter_response_db_with(100.0, RATE, 10.0, 1.0, 1_000.0, 0.71, 0.0, 12.0);
        let low_flat = filter_response_db_with(100.0, RATE, 10.0, 1.0, 1_000.0, 0.71, 0.0, 0.0);
        let low_cut = filter_response_db_with(100.0, RATE, 10.0, 1.0, 1_000.0, 0.71, 0.0, -12.0);
        assert!(low_boost > low_flat + 8.0);
        assert!(low_cut < low_flat - 8.0);
        let low_at_high = filter_response_db_with(10_000.0, RATE, 10.0, 1.0, 1_000.0, 0.71, 0.0, 12.0);
        assert!(
            (low_at_high - filter_response_db_with(10_000.0, RATE, 10.0, 1.0, 1_000.0, 0.71, 0.0, 0.0)).abs()
                < 2.0
        );
        let high_boost = filter_response_db_with(10_000.0, RATE, 12.0, 1.0, 1_000.0, 0.71, 0.0, 12.0);
        let high_flat = filter_response_db_with(10_000.0, RATE, 12.0, 1.0, 1_000.0, 0.71, 0.0, 0.0);
        assert!(high_boost > high_flat + 8.0);
        let band_boost = filter_response_db_with(1_000.0, RATE, 11.0, 1.0, 1_000.0, 0.71, 0.0, 12.0);
        let band_flat = filter_response_db_with(1_000.0, RATE, 11.0, 1.0, 1_000.0, 0.71, 0.0, 0.0);
        assert!(band_boost > band_flat + 8.0);
    }

    #[test]
    fn the_filter_envelope_input_shifts_the_cutoff_by_its_depth() {
        let frames = 512;
        let tone: Vec<f64> = (0..frames)
            .map(|index| (std::f64::consts::TAU * 2_000.0 * index as f64 / RATE).sin())
            .collect();
        let render = |envelope: f64| -> f64 {
            let envelope = vec![envelope; frames];
            let mut data = tone.clone();
            data.extend_from_slice(&envelope);
            let output = render_filter(
                &mut Filter::new(1)
                    .with_type(1.0)
                    .with_cutoff(1_000.0)
                    .with_q(0.71)
                    .with_env_depth(12.0)
                    .with_envelope_modulation()
                    .with_smoothing_seconds(0.0),
                &data,
                2,
                frames,
            );
            let energy = output.iter().map(|sample| sample * sample).sum::<f64>();
            (energy / frames as f64).sqrt()
        };
        let closed = render(0.0);
        let open = render(1.0);
        assert!(
            open > closed * 2.0,
            "envelope did not open the cutoff: {open} vs {closed}"
        );
    }

    fn render_filter(filter: &mut Filter, data: &[f64], channels: usize, frames: usize) -> Vec<f64> {
        filter.prepare(&PrepareContext {
            sample_rate: RATE,
            max_block_frames: frames,
        });
        let mut output = vec![0.0; frames];
        filter.process(
            &ProcessContext {
                sample_rate: RATE,
                frame: 0,
                block_frames: frames,
            },
            InputBlock::new(data, channels, frames, frames),
            OutputBlock::new(&mut output, 1, frames, frames),
            &[],
        );
        output
    }

    #[test]
    fn drive_saturates_the_input_and_keytrack_moves_the_cutoff() {
        let frames = 512;
        let tone = |frequency: f64| -> Vec<f64> {
            (0..frames)
                .map(|index| (std::f64::consts::TAU * frequency * index as f64 / RATE).sin())
                .collect()
        };
        let audio = tone(440.0);
        let dry = render_filter(
            &mut Filter::new(1)
                .with_type(1.0)
                .with_cutoff(20_000.0)
                .with_q(0.71)
                .with_smoothing_seconds(0.0),
            &audio,
            1,
            frames,
        );
        let driven = render_filter(
            &mut Filter::new(1)
                .with_type(1.0)
                .with_cutoff(20_000.0)
                .with_q(0.71)
                .with_drive(100.0)
                .with_smoothing_seconds(0.0),
            &audio,
            1,
            frames,
        );
        assert_ne!(dry, driven);
        assert!(driven.iter().all(|sample| sample.is_finite()));

        let high_tone = tone(2_000.0);
        let render_note = |note: f64| -> f64 {
            let key = vec![note / 127.0; frames];
            let mut data = high_tone.clone();
            data.extend_from_slice(&key);
            let output = render_filter(
                &mut Filter::new(1)
                    .with_type(1.0)
                    .with_form(1.0)
                    .with_cutoff(1_000.0)
                    .with_q(0.71)
                    .with_keytrack(100.0)
                    .with_keytrack_modulation()
                    .with_smoothing_seconds(0.0),
                &data,
                2,
                frames,
            );
            let energy = output.iter().map(|sample| sample * sample).sum::<f64>();
            (energy / frames as f64).sqrt()
        };
        let middle_c = render_note(60.0);
        let octave_up = render_note(72.0);
        assert!(
            octave_up > middle_c * 1.5,
            "keytrack did not open the cutoff: {octave_up} vs {middle_c}"
        );
    }

    #[test]
    fn a_hostile_query_still_returns_a_finite_number() {
        for value in [
            filter_response_db(f64::NAN, RATE, 1.0, 1.0, 1_000.0, 0.71),
            filter_response_db(1_000.0, 0.0, 1.0, 1.0, 1_000.0, 0.71),
            filter_response_db(1_000.0, RATE, 1.0, f64::NAN, f64::NAN, f64::NAN),
        ] {
            assert!(value.is_finite() || value == f64::NEG_INFINITY);
        }
    }

    #[test]
    fn filter_modulation_input_indexes_follow_the_enabled_order() {
        let filter = Filter::new(1)
            .with_cutoff_modulation()
            .with_q_modulation()
            .with_keytrack_modulation()
            .with_envelope_modulation()
            .with_blend_modulation()
            .with_drive_modulation()
            .with_keytrack_amount_modulation()
            .with_env_depth_modulation();
        assert_eq!(filter.modulation_channel_count(), 8);
        assert_eq!(
            filter.modulation_input_index(FilterModulationTarget::Resonance),
            Some(2)
        );
        assert_eq!(
            filter.modulation_input_index(FilterModulationTarget::Blend),
            Some(5)
        );
        assert_eq!(
            filter.modulation_input_index(FilterModulationTarget::Drive),
            Some(6)
        );
        assert_eq!(
            filter.modulation_input_index(FilterModulationTarget::Keytrack),
            Some(7)
        );
        assert_eq!(
            filter.modulation_input_index(FilterModulationTarget::EnvDepth),
            Some(8)
        );
    }

    fn render_filter_modulation_target(target: FilterModulationTarget, value: f64) -> Vec<f64> {
        let frames = 4_096;
        let tone: Vec<f64> = (0..frames)
            .map(|index| 0.5 * (std::f64::consts::TAU * 1_000.0 * index as f64 / RATE).sin())
            .collect();
        let mut filter = match target {
            FilterModulationTarget::Resonance => Filter::new(1)
                .with_type(1.0)
                .with_form(1.0)
                .with_cutoff(1_000.0)
                .with_q(0.71)
                .with_q_modulation(),
            FilterModulationTarget::Blend => Filter::new(1)
                .with_type(8.0)
                .with_form(1.0)
                .with_cutoff(1_000.0)
                .with_blend(0.0)
                .with_blend_modulation(),
            FilterModulationTarget::Drive => Filter::new(1)
                .with_type(1.0)
                .with_form(1.0)
                .with_cutoff(2_000.0)
                .with_drive(0.0)
                .with_drive_modulation(),
            FilterModulationTarget::Keytrack => Filter::new(1)
                .with_type(1.0)
                .with_form(1.0)
                .with_cutoff(1_000.0)
                .with_keytrack(0.0)
                .with_keytrack_modulation()
                .with_keytrack_amount_modulation(),
            FilterModulationTarget::EnvDepth => Filter::new(1)
                .with_type(1.0)
                .with_form(1.0)
                .with_cutoff(1_000.0)
                .with_env_depth(0.0)
                .with_envelope_modulation()
                .with_env_depth_modulation(),
        }
        .with_smoothing_seconds(0.0);
        let channels = filter.input_channels();
        let mut data = vec![0.0; channels * frames];
        data[..frames].copy_from_slice(&tone);
        let modulation_channel = filter
            .modulation_input_index(target)
            .expect("the requested target input is enabled");
        data[modulation_channel * frames..(modulation_channel + 1) * frames].fill(value);
        match target {
            FilterModulationTarget::Keytrack | FilterModulationTarget::EnvDepth => {
                let carrier = modulation_channel - 1;
                data[carrier * frames..(carrier + 1) * frames].fill(1.0);
            }
            FilterModulationTarget::Resonance
            | FilterModulationTarget::Blend
            | FilterModulationTarget::Drive => {}
        }
        render_filter(&mut filter, &data, channels, frames)
    }

    #[test]
    fn every_filter_modulation_target_changes_the_output() {
        for target in FilterModulationTarget::ALL {
            let baseline = render_filter_modulation_target(target, 0.0);
            let modulated = render_filter_modulation_target(target, 1.0);
            assert!(
                baseline
                    .iter()
                    .zip(&modulated)
                    .any(|(left, right)| left.to_bits() != right.to_bits()),
                "{target:?} should change the filter output"
            );
        }
    }
}
