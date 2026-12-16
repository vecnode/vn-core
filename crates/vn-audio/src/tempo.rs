//! Tempo-sync arithmetic shared by the control side and the tests.
//!
//! The nodes keep their plain physical units (hertz, milliseconds or a BPM/step pair). The
//! control side chooses a synced division and maps it to those units before sending a target.
//! Nothing here reads a clock, allocates or runs on the audio callback.

/// Helm's twelve synced divisions, longest first.
pub const SYNC_DIVISION_LABELS: [&str; 12] = [
    "32/1", "16/1", "8/1", "4/1", "2/1", "1/1", "1/2", "1/4", "1/8", "1/16", "1/32", "1/64",
];
/// The ratios that pair with [`SYNC_DIVISION_LABELS`]: a label's frequency is one quarter note.
pub const SYNC_DIVISION_RATIOS: [f64; 12] = [
    1.0 / 128.0,
    1.0 / 64.0,
    1.0 / 32.0,
    1.0 / 16.0,
    1.0 / 8.0,
    1.0 / 4.0,
    1.0 / 2.0,
    1.0,
    2.0,
    4.0,
    8.0,
    16.0,
];

/// How a timed control follows the tempo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TempoSync {
    /// Use the control's own free rate.
    #[default]
    Seconds,
    /// One cycle per the chosen division.
    Tempo,
    /// A dotted division: the frequency is two thirds of the plain division.
    TempoDotted,
    /// A triplet division: the frequency is three halves of the plain division.
    TempoTriplet,
}

impl TempoSync {
    /// Every sync style, in Helm's order.
    pub const ALL: [Self; 4] = [Self::Seconds, Self::Tempo, Self::TempoDotted, Self::TempoTriplet];

    /// The parameter code; fractions round to the nearest style.
    #[must_use]
    pub fn from_code(value: f64) -> Option<Self> {
        if !value.is_finite() {
            return None;
        }
        let index = value.round();
        if !(0.0..=3.0).contains(&index) {
            return None;
        }
        Self::ALL.get(index as usize).copied()
    }

    /// The parameter code.
    #[must_use]
    pub const fn code(self) -> f64 {
        match self {
            Self::Seconds => 0.0,
            Self::Tempo => 1.0,
            Self::TempoDotted => 2.0,
            Self::TempoTriplet => 3.0,
        }
    }

    /// The human label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Seconds => "Seconds",
            Self::Tempo => "Tempo",
            Self::TempoDotted => "Tempo dotted",
            Self::TempoTriplet => "Tempo triplets",
        }
    }

    /// Whether this style reads the transport tempo.
    #[must_use]
    pub const fn is_synced(self) -> bool {
        !matches!(self, Self::Seconds)
    }

    /// The duration modifier applied to the division's frequency.
    #[must_use]
    pub const fn modifier(self) -> f64 {
        match self {
            Self::Seconds | Self::Tempo => 1.0,
            Self::TempoDotted => 2.0 / 3.0,
            Self::TempoTriplet => 3.0 / 2.0,
        }
    }
}

/// The frequency ratio of one synced division, or zero for an unknown index.
#[must_use]
pub fn sync_division_ratio(index: usize) -> f64 {
    SYNC_DIVISION_RATIOS.get(index).copied().unwrap_or(0.0)
}

/// The label of one synced division, or an empty string for an unknown index.
#[must_use]
pub fn sync_division_label(index: usize) -> &'static str {
    SYNC_DIVISION_LABELS.get(index).copied().unwrap_or("")
}

/// The rate in hertz for a synced division at `bpm`.
///
/// A non-finite or non-positive tempo, an unknown division or [`TempoSync::Seconds`] returns
/// `0.0`; the caller uses its own free rate for the unsynced style.
#[must_use]
pub fn synced_hz(bpm: f64, division: usize, sync: TempoSync) -> f64 {
    if !sync.is_synced() || !bpm.is_finite() || bpm <= 0.0 {
        return 0.0;
    }
    let ratio = sync_division_ratio(division);
    if ratio <= 0.0 {
        return 0.0;
    }
    bpm / 60.0 * ratio * sync.modifier()
}

/// The period in milliseconds for a synced division, or `0.0` when unsynced.
#[must_use]
pub fn synced_ms(bpm: f64, division: usize, sync: TempoSync) -> f64 {
    let hz = synced_hz(bpm, division, sync);
    if hz > 0.0 { 1_000.0 / hz } else { 0.0 }
}

/// The effective BPM and steps-per-beat pair for a step clock.
///
/// `Seconds` maps a free steps-per-second rate to the node's BPM pair using four steps per
/// beat, so a free rate of `8` steps/second becomes `120 BPM` and `4` steps/beat. A synced
/// style uses the transport BPM and the division's ratio directly. The caller should clamp
/// the pair to its node's ranges; the step node itself accepts the extended ranges it declares.
#[must_use]
pub fn step_timing(bpm: f64, sync: TempoSync, division: usize, free_hz: f64) -> (f64, f64) {
    if sync.is_synced() {
        let bpm = if bpm.is_finite() && bpm > 0.0 { bpm } else { 120.0 };
        (bpm, sync_division_ratio(division) * sync.modifier())
    } else if free_hz.is_finite() && free_hz > 0.0 {
        (free_hz * 15.0, 4.0)
    } else {
        (120.0, 4.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_twelve_divisions_cover_the_helm_table() {
        assert_eq!(SYNC_DIVISION_LABELS.len(), SYNC_DIVISION_RATIOS.len());
        assert_eq!(sync_division_label(0), "32/1");
        assert_eq!(sync_division_ratio(0), 1.0 / 128.0);
        assert_eq!(sync_division_label(7), "1/4");
        assert_eq!(sync_division_ratio(7), 1.0);
        assert_eq!(sync_division_label(11), "1/64");
        assert_eq!(sync_division_ratio(11), 16.0);
        assert_eq!(sync_division_ratio(12), 0.0);
    }

    #[test]
    fn a_synced_rate_is_the_tempo_times_the_division_with_its_modifier() {
        assert_eq!(synced_hz(120.0, 7, TempoSync::Tempo), 2.0);
        assert_eq!(synced_hz(120.0, 9, TempoSync::Tempo), 8.0);
        assert!((synced_hz(120.0, 7, TempoSync::TempoDotted) - 4.0 / 3.0).abs() < 1e-12);
        assert_eq!(synced_hz(120.0, 7, TempoSync::TempoTriplet), 3.0);
        assert_eq!(synced_hz(120.0, 7, TempoSync::Seconds), 0.0);
        assert_eq!(synced_hz(f64::NAN, 7, TempoSync::Tempo), 0.0);
        assert_eq!(synced_hz(120.0, 99, TempoSync::Tempo), 0.0);
    }

    #[test]
    fn a_synced_period_is_the_reciprocal_of_the_rate() {
        assert_eq!(synced_ms(120.0, 7, TempoSync::Tempo), 500.0);
        assert_eq!(synced_ms(120.0, 7, TempoSync::Seconds), 0.0);
    }

    #[test]
    fn free_step_timing_keeps_four_steps_per_beat_and_the_same_step_rate() {
        let (bpm, steps) = step_timing(120.0, TempoSync::Seconds, 7, 8.0);
        assert_eq!((bpm, steps), (120.0, 4.0));
        let (bpm, steps) = step_timing(120.0, TempoSync::Tempo, 9, 8.0);
        assert_eq!((bpm, steps), (120.0, 4.0));
        let (bpm, steps) = step_timing(140.0, TempoSync::TempoDotted, 7, 8.0);
        assert_eq!(bpm, 140.0);
        assert!((steps - 2.0 / 3.0).abs() < 1e-12);
    }
}
