//! Small shared arithmetic for the reference processors.

/// The one-pole coefficient for a time constant in seconds.
///
/// A zero or unusable time constant snaps to the target instead of adding an unbounded delay.
#[must_use]
pub(crate) fn coefficient(seconds: f64, sample_rate: f64) -> f64 {
    if !seconds.is_finite() || seconds <= 0.0 || !sample_rate.is_finite() || sample_rate <= 0.0 {
        1.0
    } else {
        1.0 - (-1.0 / (seconds * sample_rate)).exp()
    }
}

/// Convert a gain in decibels to a linear amplitude.
#[must_use]
pub(crate) fn decibels_to_linear(db: f64) -> f64 {
    if db.is_finite() {
        10.0_f64.powf(db / 20.0)
    } else {
        0.0
    }
}

/// The one-pole low-pass coefficient for a cutoff in hertz.
///
/// The bilinear mapping keeps the cutoff monotonic and stable all the way to Nyquist; the
/// caller clamps the frequency below Nyquist. A zero cutoff passes nothing.
#[must_use]
pub(crate) fn low_pass_alpha(cutoff_hz: f64, sample_rate: f64) -> f64 {
    if !cutoff_hz.is_finite() || cutoff_hz <= 0.0 || !sample_rate.is_finite() || sample_rate <= 0.0 {
        return 0.0;
    }
    let g = (std::f64::consts::PI * cutoff_hz / sample_rate).tan();
    if g.is_finite() { g / (1.0 + g) } else { 1.0 }
}

/// The tangent of the normalised cutoff, the input to the state-variable filter's TPT
/// coefficients.
#[must_use]
pub(crate) fn tangent(cutoff_hz: f64, sample_rate: f64) -> f64 {
    if !cutoff_hz.is_finite() || cutoff_hz <= 0.0 || !sample_rate.is_finite() || sample_rate <= 0.0 {
        return 0.0;
    }
    (std::f64::consts::PI * cutoff_hz / sample_rate).tan()
}
