//! Measuring an external loopback without confusing it with a declared latency.
//!
//! The measurement is a cross-correlation between a known stimulus and one or more captured
//! recordings. The caller supplies the external path length it recorded with its instrument; the
//! report keeps the measured round trip, that external path and the resulting device path as
//! separate numbers. It never infers a clock relation from two unrelated stream instants.

use crate::duplex::ClockRelation;

/// A measured round-trip result and the external path that was recorded with it.
///
/// `device_path_frames` is the measured round trip minus `external_path_frames`; a measurement
/// whose round trip is shorter than the recorded external path is refused rather than clamped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LatencyReport {
    /// The sample rate the capture ran at.
    pub sample_rate: u32,
    /// The measured round trip from the stimulus start to the captured response, in frames.
    pub round_trip_frames: u32,
    /// The external loopback path length recorded with the instrument, in frames.
    pub external_path_frames: u32,
    /// The round trip minus the recorded external path, in frames.
    pub device_path_frames: u32,
    /// The largest minus the smallest measured round trip across the captures, in frames.
    pub spread_frames: u32,
    /// The clock relation supplied by the caller; never inferred from these captures.
    pub clock_relation: ClockRelation,
    /// How many captures contributed to the median and spread.
    pub captures: usize,
}

/// Measure a round-trip delay from a known stimulus and captured loopback recordings.
///
/// Each capture is searched for the stimulus at lags from zero up to the longest lag its length
/// allows. The result's round trip is the upper median of the per-capture lags (the larger of
/// the two middle values when there are an even number of captures); the spread is the largest
/// minus the smallest. `external_path_frames` is the path the caller measured with its
/// instrument and is subtracted with a checked result. The report keeps `clock_relation` exactly
/// as supplied.
///
/// Returns `None` when the sample rate is zero, the stimulus or captures are empty, the stimulus
/// has no energy, no lag correlates with non-zero captured energy, or the round trip is shorter
/// than the recorded external path.
#[must_use]
pub fn measure_round_trip(
    stimulus: &[f64],
    captures: &[&[f64]],
    sample_rate: u32,
    external_path_frames: u32,
    clock_relation: ClockRelation,
) -> Option<LatencyReport> {
    if sample_rate == 0 || stimulus.is_empty() || captures.is_empty() {
        return None;
    }
    let max_lag = captures
        .iter()
        .map(|capture| capture.len().saturating_sub(stimulus.len()))
        .max()?;
    let mut lags = Vec::with_capacity(captures.len());
    for capture in captures {
        lags.push(measure_delay(stimulus, capture, max_lag)?);
    }
    lags.sort_unstable();
    let round_trip_frames = *lags.get(lags.len() / 2)?;
    let spread_frames = lags.last()?.saturating_sub(*lags.first()?);
    let device_path_frames = round_trip_frames.checked_sub(external_path_frames)?;
    Some(LatencyReport {
        sample_rate,
        round_trip_frames,
        external_path_frames,
        device_path_frames,
        spread_frames,
        clock_relation,
        captures: lags.len(),
    })
}

fn measure_delay(stimulus: &[f64], captured: &[f64], max_lag: usize) -> Option<u32> {
    let stimulus_energy: f64 = stimulus.iter().map(|sample| sample * sample).sum();
    if stimulus_energy <= 0.0 {
        return None;
    }
    let mut best_lag = None;
    let mut best_score = f64::NEG_INFINITY;
    for lag in 0..=max_lag {
        let Some(window) = captured.get(lag..lag.checked_add(stimulus.len())?) else {
            break;
        };
        let captured_energy: f64 = window.iter().map(|sample| sample * sample).sum();
        if captured_energy <= 0.0 {
            continue;
        }
        let dot: f64 = stimulus
            .iter()
            .zip(window)
            .map(|(stimulus, captured)| stimulus * captured)
            .sum();
        let score = dot.abs() / (stimulus_energy * captured_energy).sqrt();
        if score > best_score {
            best_score = score;
            best_lag = Some(lag);
        }
    }
    best_lag.and_then(|lag| u32::try_from(lag).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stimulus(frames: usize) -> Vec<f64> {
        let mut state = 0x1234_5678_9abc_def0_u64;
        (0..frames)
            .map(|_| {
                state = state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                let unit = (state >> 40) as f64 / f64::from(1_u32 << 24);
                unit * 2.0 - 1.0
            })
            .collect()
    }

    fn capture(stimulus: &[f64], delay: usize) -> Vec<f64> {
        let mut captured = vec![0.0; delay];
        captured.extend_from_slice(stimulus);
        captured
    }

    #[test]
    fn a_known_loopback_delay_is_measured_at_every_rate() {
        let signal = stimulus(2_048);
        for (rate, delay) in [(44_100_u32, 0_usize), (48_000, 37), (48_000, 257), (96_000, 512)] {
            let captured = capture(&signal, delay);
            let report = measure_round_trip(
                &signal,
                &[captured.as_slice()],
                rate,
                0,
                ClockRelation::Unmeasured,
            )
            .expect("a delayed stimulus must be measurable");
            assert_eq!(report.round_trip_frames, delay as u32);
            assert_eq!(report.external_path_frames, 0);
            assert_eq!(report.device_path_frames, delay as u32);
            assert_eq!(report.spread_frames, 0);
            assert_eq!(report.captures, 1);
            assert_eq!(report.clock_relation, ClockRelation::Unmeasured);
        }
    }

    #[test]
    fn the_report_takes_the_median_and_keeps_the_external_path_separate() {
        let signal = stimulus(1_024);
        let first = capture(&signal, 30);
        let second = capture(&signal, 32);
        let third = capture(&signal, 34);
        let report = measure_round_trip(
            &signal,
            &[first.as_slice(), second.as_slice(), third.as_slice()],
            48_000,
            10,
            ClockRelation::Unmeasured,
        )
        .expect("three captures must produce a report");
        assert_eq!(report.round_trip_frames, 32);
        assert_eq!(report.external_path_frames, 10);
        assert_eq!(report.device_path_frames, 22);
        assert_eq!(report.spread_frames, 4);
        assert_eq!(report.captures, 3);
    }

    #[test]
    fn invalid_measurements_are_refused_rather_than_guessed() {
        let signal = stimulus(256);
        let captured = capture(&signal, 4);
        assert_eq!(
            measure_round_trip(&signal, &[captured.as_slice()], 0, 0, ClockRelation::Unmeasured),
            None
        );
        assert_eq!(
            measure_round_trip(&[], &[captured.as_slice()], 48_000, 0, ClockRelation::Unmeasured),
            None
        );
        assert_eq!(
            measure_round_trip(&signal, &[], 48_000, 0, ClockRelation::Unmeasured),
            None
        );
        assert_eq!(
            measure_round_trip(
                &signal,
                &[captured.as_slice()],
                48_000,
                5,
                ClockRelation::Unmeasured
            ),
            None,
            "a round trip shorter than the recorded external path is refused"
        );
        assert_eq!(
            measure_round_trip(
                &vec![0.0; 256],
                &[vec![0.0; 260].as_slice()],
                48_000,
                0,
                ClockRelation::Unmeasured
            ),
            None
        );
        assert_eq!(
            measure_round_trip(
                &signal,
                &[vec![0.0; 260].as_slice()],
                48_000,
                0,
                ClockRelation::Unmeasured
            ),
            None,
            "a zero capture has no correlation to offer"
        );
    }
}
