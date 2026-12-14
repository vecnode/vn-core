//! A multi-waveform signal generator with a smoothed frequency and a crossfaded waveform.

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::processor::{PrepareContext, ProcessContext, Processor};
use crate::sine::FREQUENCY;

/// The waveform parameter. Its value is a [`Waveform::code`].
pub const WAVEFORM: ParameterId = ParameterId::new(1);

const WAVEFORM_COUNT: usize = 5;
const DEFAULT_NOISE_SEED: u64 = 0x5EED_A11D_C0DE_1234;

/// The shapes a [`Signal`] can generate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Waveform {
    /// A sine: the first harmonic only.
    #[default]
    Sine,
    /// A triangle with peaks at ±1 and no step discontinuity.
    Triangle,
    /// A square with a step at each half cycle, band-limited with PolyBLEP.
    Square,
    /// A rising sawtooth with a step at the phase wrap, band-limited with PolyBLEP.
    Sawtooth,
    /// Deterministic white noise, independent per channel. Frequency does not affect it.
    Noise,
}

impl Waveform {
    /// Every waveform, in the order of its [`code`](Self::code).
    pub const ALL: [Self; WAVEFORM_COUNT] = [
        Self::Sine,
        Self::Triangle,
        Self::Square,
        Self::Sawtooth,
        Self::Noise,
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
        }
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
            _ => None,
        }
    }

    const fn index(self) -> usize {
        match self {
            Self::Sine => 0,
            Self::Triangle => 1,
            Self::Square => 2,
            Self::Sawtooth => 3,
            Self::Noise => 4,
        }
    }
}

/// A signal generator that copies the same tonal waveform to every output channel.
///
/// Sine, triangle, square and sawtooth share one phase accumulator, a smoothed frequency and
/// the same Nyquist clamp as [`crate::Sine`]. Square and sawtooth correct their step
/// discontinuities with PolyBLEP; the triangle is the continuous phase-domain shape, with no
/// PolyBLAMP correction. Noise is deterministic white noise, independent per channel, and
/// ignores the frequency parameter.
///
/// A [`WAVEFORM`] event changes the shape through a short one-pole crossfade so a live switch
/// does not click. The crossfade lives on the node's own state; no allocation happens while
/// rendering. The phase is a `f64` cycle accumulator and frequency smoothing is per sample,
/// matching [`crate::Sine`].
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
}

impl Signal {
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
        let noise = (0..channels)
            .map(|channel| channel_seed(DEFAULT_NOISE_SEED, channel))
            .collect();
        Self {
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
            noise,
        }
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

    /// Set the white-noise seed used by [`Waveform::Noise`].
    #[must_use]
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.noise_seed = seed;
        self.noise = (0..self.channels)
            .map(|channel| channel_seed(seed, channel))
            .collect();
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
    }
}

impl Processor for Signal {
    fn input_channels(&self) -> usize {
        0
    }

    fn output_channels(&self) -> usize {
        self.channels
    }

    fn prepare(&mut self, context: &PrepareContext) {
        self.coefficient = smoothing_coefficient(self.smoothing_seconds, context.sample_rate);
        self.waveform_coefficient = smoothing_coefficient(self.waveform_fade_seconds, context.sample_rate);
        self.maximum_frequency = context.sample_rate * 0.45;
        self.target = self.target.clamp(0.0, self.maximum_frequency);
        self.current = self.target;
        self.phase = 0.0;
        self.snap_waveform();
        self.reset_noise();
    }

    fn reset(&mut self) {
        self.current = self.target;
        self.phase = 0.0;
        self.snap_waveform();
        self.reset_noise();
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
                phase += current / context.sample_rate;
                phase -= phase.floor();
                let target_index = target_waveform.index();
                for (index, weight) in mix.iter_mut().enumerate() {
                    let goal = if index == target_index { 1.0 } else { 0.0 };
                    *weight += (goal - *weight) * self.waveform_coefficient;
                    if (*weight - goal).abs() < 1e-12 {
                        *weight = goal;
                    }
                }
                let dt = current / context.sample_rate;
                let noise = next_noise(&mut noise_state);
                let mut value = 0.0;
                for (index, weight) in mix.iter().enumerate() {
                    if *weight == 0.0 {
                        continue;
                    }
                    value += *weight * shape(Waveform::ALL[index], phase, dt, noise);
                }
                *slot = value;
            }
            self.phase = phase;
            self.current = current;
            self.target = target;
            self.waveform = target_waveform;
            self.mix = mix;
            if let Some(state) = self.noise.get_mut(channel) {
                *state = noise_state;
            }
        }
    }
}

fn smoothing_coefficient(seconds: f64, sample_rate: f64) -> f64 {
    if !seconds.is_finite() || seconds <= 0.0 || !sample_rate.is_finite() || sample_rate <= 0.0 {
        1.0
    } else {
        1.0 - (-1.0 / (seconds * sample_rate)).exp()
    }
}

fn shape(waveform: Waveform, phase: f64, dt: f64, noise: f64) -> f64 {
    match waveform {
        Waveform::Sine => (std::f64::consts::TAU * phase).sin(),
        Waveform::Triangle => 4.0 * (phase - 0.5).abs() - 1.0,
        Waveform::Square => square(phase, dt),
        Waveform::Sawtooth => sawtooth(phase, dt),
        Waveform::Noise => noise,
    }
}

fn square(phase: f64, dt: f64) -> f64 {
    let naive = if phase < 0.5 { 1.0 } else { -1.0 };
    let shifted = if phase >= 0.5 { phase - 0.5 } else { phase + 0.5 };
    naive + poly_blep(phase, dt) - poly_blep(shifted, dt)
}

fn sawtooth(phase: f64, dt: f64) -> f64 {
    2.0 * phase - 1.0 - poly_blep(phase, dt)
}

/// The one-step correction for a unit step discontinuity over `dt` of a cycle.
///
/// This is the usual PolyBLEP kernel: it replaces the instantaneous jump with a short
/// two-sample curve. `dt` is the phase increment per sample, so a zero-frequency oscillator
/// has no discontinuity to correct.
fn poly_blep(phase: f64, dt: f64) -> f64 {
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
    use std::f64::consts::TAU;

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
    fn every_waveform_is_finite_and_stays_in_range() {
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
                    "a sample outside ±1 in {waveform:?} at {frequency} Hz"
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
        let mut first = Signal::new(2, 0.0, Waveform::Noise)
            .with_waveform_fade_seconds(0.0)
            .with_seed(0x1234);
        let mut second = Signal::new(2, 0.0, Waveform::Noise)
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
        assert_eq!(Waveform::from_code(5.0), None);
    }
}
