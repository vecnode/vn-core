//! A stereo filter with one-pole and state-variable (biquad) forms.

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::parameter::{
    ParameterChoice, ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale,
};
use crate::processor::{PrepareContext, ProcessContext, Processor};
use crate::smooth;

/// The filter response parameter: 0 off, 1 low-pass, 2 high-pass, 3 band-pass, 4 notch.
pub const FILTER_TYPE: ParameterId = ParameterId::new(0);
/// The filter form parameter: `0` is one pole and `1` is biquad.
pub const FILTER_FORM: ParameterId = ParameterId::new(1);
/// The cutoff parameter, in hertz.
pub const CUTOFF: ParameterId = ParameterId::new(2);
/// The quality-factor parameter, used only by the biquad form.
pub const Q: ParameterId = ParameterId::new(3);

const DEFAULT_TYPE: usize = 1;
const DEFAULT_FORM: f64 = 1.0;
const DEFAULT_CUTOFF: f64 = 800.0;
const DEFAULT_Q: f64 = 0.71;
const MIN_Q: f64 = 0.1;
const MAX_Q: f64 = 100.0;
/// The cutoff modulation input's range, in octaves around the base cutoff.
pub const CUTOFF_MODULATION_OCTAVES: f64 = 5.0;
/// The Q modulation input's range, in octaves around the base Q.
pub const Q_MODULATION_OCTAVES: f64 = 2.0;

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
        max: 4.0,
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
];

/// A stereo filter with a selectable response and a selectable one-pole or biquad form.
///
/// The biquad is a topology-preserving state-variable filter, so the cutoff and Q can be
/// changed while it runs without the coefficient instability a direct-form biquad would have.
/// The one-pole form is a topology-preserving bilinear one-pole low-pass, with its high-pass
/// output taken as `x - low`; the one-pole form is three decibels down at the cutoff, and the
/// biquad is when Q is `1 / sqrt(2)`. Band-pass and notch always use the biquad; the form
/// choice is ignored for them.
/// Cutoff, Q, form and response all move through short one-pole crossfades, and both filter
/// structures run all the time so a form change has warm state rather than a silent reset.
#[derive(Debug)]
pub struct Filter {
    channels: usize,
    cutoff_target: f64,
    current_cutoff: f64,
    q_target: f64,
    current_q: f64,
    type_target: usize,
    type_weights: [f64; 5],
    form_parameter: f64,
    current_form: f64,
    maximum_cutoff: f64,
    cutoff_modulation: bool,
    q_modulation: bool,
    smoothing_seconds: f64,
    coefficient: f64,
    one_pole_state: Vec<f64>,
    biquad_ic1: Vec<f64>,
    biquad_ic2: Vec<f64>,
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
            type_target: DEFAULT_TYPE,
            type_weights: type_weights(DEFAULT_TYPE),
            form_parameter: DEFAULT_FORM,
            current_form: DEFAULT_FORM,
            maximum_cutoff: 20_000.0,
            cutoff_modulation: false,
            q_modulation: false,
            smoothing_seconds: 0.010,
            coefficient: 1.0,
            one_pole_state: vec![0.0; channels],
            biquad_ic1: vec![0.0; channels],
            biquad_ic2: vec![0.0; channels],
        }
    }

    /// Set the smoother's time constant in seconds. Zero makes a change immediate.
    #[must_use]
    pub fn with_smoothing_seconds(mut self, seconds: f64) -> Self {
        self.smoothing_seconds = seconds.max(0.0);
        self
    }

    /// Start with a response code: 0 off, 1 low-pass, 2 high-pass, 3 band-pass, 4 notch.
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

    /// How many modulation inputs follow the audio channels: cutoff first, then Q.
    #[must_use]
    pub fn modulation_channel_count(&self) -> usize {
        usize::from(self.cutoff_modulation) + usize::from(self.q_modulation)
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
        self.type_weights = type_weights(self.type_target);
        self.current_form = self.form_target();
        self.one_pole_state.resize(self.channels, 0.0);
        self.one_pole_state.fill(0.0);
        self.biquad_ic1.resize(self.channels, 0.0);
        self.biquad_ic1.fill(0.0);
        self.biquad_ic2.resize(self.channels, 0.0);
        self.biquad_ic2.fill(0.0);
    }

    fn reset(&mut self) {
        self.current_cutoff = self.cutoff_target;
        self.current_q = self.q_target;
        self.type_weights = type_weights(self.type_target);
        self.current_form = self.form_target();
        self.one_pole_state.fill(0.0);
        self.biquad_ic1.fill(0.0);
        self.biquad_ic2.fill(0.0);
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
        let starting_cutoff = self.current_cutoff;
        let starting_cutoff_target = self.cutoff_target;
        let starting_q = self.current_q;
        let starting_q_target = self.q_target;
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
            let mut current_cutoff = starting_cutoff;
            let mut cutoff_target = starting_cutoff_target;
            let mut current_q = starting_q;
            let mut q_target = starting_q_target;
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
                            }
                        }
                    }
                    event_index += 1;
                }

                current_cutoff += (cutoff_target - current_cutoff) * self.coefficient;
                let base_cutoff = current_cutoff.clamp(0.0, self.maximum_cutoff);
                let cutoff_modulation = modulation_sample(cutoff_mod, frame) * CUTOFF_MODULATION_OCTAVES;
                let cutoff = (base_cutoff * 2.0_f64.powf(cutoff_modulation)).clamp(0.0, self.maximum_cutoff);
                current_q += (q_target - current_q) * self.coefficient;
                let base_q = current_q.clamp(MIN_Q, MAX_Q);
                let q_modulation = modulation_sample(q_mod, frame) * Q_MODULATION_OCTAVES;
                let q = (base_q * 2.0_f64.powf(q_modulation)).clamp(MIN_Q, MAX_Q);
                let form_goal = if type_target >= 3 { 1.0 } else { form_parameter };
                current_form += (form_goal - current_form) * self.coefficient;
                if (current_form - form_goal).abs() < 1e-12 {
                    current_form = form_goal;
                }
                let target_index = type_target.min(4);
                for (index, weight) in weights.iter_mut().enumerate() {
                    let goal = if index == target_index { 1.0 } else { 0.0 };
                    *weight += (goal - *weight) * self.coefficient;
                    if (*weight - goal).abs() < 1e-12 {
                        *weight = goal;
                    }
                }

                let x = input.get(frame).copied().unwrap_or(0.0);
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

                let low = one_pole_low + (biquad_low - one_pole_low) * current_form;
                let high = one_pole_high + (biquad_high - one_pole_high) * current_form;
                let mut value = 0.0;
                value += weights[0] * x;
                value += weights[1] * low;
                value += weights[2] * high;
                value += weights[3] * biquad_band;
                value += weights[4] * biquad_notch;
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
            self.current_cutoff = current_cutoff;
            self.cutoff_target = cutoff_target;
            self.current_q = current_q;
            self.q_target = q_target;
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

fn modulation_sample(signal: Option<&[f64]>, frame: usize) -> f64 {
    signal
        .and_then(|channel| channel.get(frame).copied())
        .filter(|value| value.is_finite())
        .unwrap_or(0.0)
        .clamp(-1.0, 1.0)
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
    let g = smooth::tangent(cutoff, sample_rate);
    let alpha = g / (1.0 + g);
    let angle = std::f64::consts::TAU * frequency / sample_rate;
    let z = Complex::exp(angle);
    let one_pole_state = Complex::new(2.0 * alpha, 0.0) / (z - Complex::new(1.0 - 2.0 * alpha, 0.0));
    let one_pole_low = Complex::new(alpha, 0.0) + Complex::new(1.0 - alpha, 0.0) * one_pole_state;
    let one_pole_high = Complex::new(1.0, 0.0) - one_pole_low;

    let k = 1.0 / q;
    let a1 = 1.0 / (1.0 + g * (g + k));
    let a2 = g * a1;
    let a3 = g * a2;
    let half_z = (z + Complex::new(1.0, 0.0)) * Complex::new(0.5, 0.0);
    let b1 = half_z - Complex::new(a1, 0.0);
    let b2 = half_z - Complex::new(1.0 - a3, 0.0);
    let determinant = b1 * b2 + Complex::new(a2 * a2, 0.0);
    let ic1 = Complex::new(a2, 0.0) * (b2 - Complex::new(a3, 0.0)) / determinant;
    let ic2 = (Complex::new(a3, 0.0) * b1 + Complex::new(a2 * a2, 0.0)) / determinant;
    let v1 = half_z * ic1;
    let v2 = half_z * ic2;
    let low = v2;
    let high = Complex::new(1.0, 0.0) - Complex::new(k, 0.0) * v1 - v2;
    let band = v1;
    let notch = Complex::new(1.0, 0.0) - Complex::new(k, 0.0) * v1;

    let gain = match response {
        1 => one_pole_low * Complex::new(1.0 - form, 0.0) + low * Complex::new(form, 0.0),
        2 => one_pole_high * Complex::new(1.0 - form, 0.0) + high * Complex::new(form, 0.0),
        3 => band,
        _ => notch,
    };
    let magnitude = gain.re.hypot(gain.im);
    if magnitude > 0.0 {
        20.0 * magnitude.log10()
    } else {
        f64::NEG_INFINITY
    }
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
    usize::try_from(code).ok().filter(|code| *code <= 4)
}

fn type_weights(target: usize) -> [f64; 5] {
    let mut weights = [0.0; 5];
    if let Some(weight) = weights.get_mut(target.min(4)) {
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
    fn a_hostile_query_still_returns_a_finite_number() {
        for value in [
            filter_response_db(f64::NAN, RATE, 1.0, 1.0, 1_000.0, 0.71),
            filter_response_db(1_000.0, 0.0, 1.0, 1.0, 1_000.0, 0.71),
            filter_response_db(1_000.0, RATE, 1.0, f64::NAN, f64::NAN, f64::NAN),
        ] {
            assert!(value.is_finite() || value == f64::NEG_INFINITY);
        }
    }
}
