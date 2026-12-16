//! Audio-rate modulation routing: a bounded matrix and a per-voice control source.
//!
//! The matrix is an ordinary graph node. Its inputs are normalised source signals and its
//! outputs are normalised target signals: each row multiplies one input channel by a depth and
//! adds it to one output channel. Inversion is a negative contribution with the same bounded
//! magnitude. Outputs are clamped to `-1..=1`, so a row cannot drive a target past the range
//! its processor accepts.
//!
//! [`VoiceSignal`] is the source side for values that are not already an audio waveform:
//! velocity, key, aftertouch and gate. LFOs, envelopes fed with a DC signal, and any other
//! audio-rate control signal can feed the matrix directly.

use crate::block::{InputBlock, OutputBlock};
use crate::event::{Event, ParameterId};
use crate::parameter::{
    ParameterChoice, ParameterDescriptor, ParameterFormat, ParameterKind, ParameterScale,
};
use crate::processor::{PrepareContext, ProcessContext, Processor};

/// The voice-signal velocity parameter, in `0..=1`.
pub const VELOCITY: ParameterId = ParameterId::new(0);
/// The voice-signal MIDI note parameter, in `0..=127`.
pub const NOTE: ParameterId = ParameterId::new(1);
/// The voice-signal aftertouch parameter, in `0..=1`.
pub const AFTERTOUCH: ParameterId = ParameterId::new(2);
/// The voice-signal gate parameter.
pub const GATE: ParameterId = ParameterId::new(3);

const VELOCITY_INDEX: usize = 0;
const NOTE_INDEX: usize = 1;
const AFTERTOUCH_INDEX: usize = 2;
const GATE_INDEX: usize = 3;
const SIGNAL_PARAMETERS: usize = 4;

const GATE_CHOICES: &[ParameterChoice] = &[
    ParameterChoice {
        value: 0.0,
        label: "Closed",
    },
    ParameterChoice {
        value: 1.0,
        label: "Open",
    },
];

/// The parameters [`VoiceSignal`] declares.
pub const VOICE_SIGNAL_PARAMETERS: &[ParameterDescriptor] = &[
    ParameterDescriptor {
        id: VELOCITY,
        name: "Velocity",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: NOTE,
        name: "Note",
        unit: "",
        default: 60.0,
        min: 0.0,
        max: 127.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: AFTERTOUCH,
        name: "Aftertouch",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Number,
        scale: ParameterScale::Linear,
        precision: 2,
        format: ParameterFormat::Plain,
        choices: &[],
    },
    ParameterDescriptor {
        id: GATE,
        name: "Gate",
        unit: "",
        default: 0.0,
        min: 0.0,
        max: 1.0,
        kind: ParameterKind::Switch,
        scale: ParameterScale::Linear,
        precision: 0,
        format: ParameterFormat::Plain,
        choices: GATE_CHOICES,
    },
];

const DEFAULT_SIGNAL: [f64; SIGNAL_PARAMETERS] = [0.0, 60.0, 0.0, 0.0];

/// The per-voice control source: velocity, key, aftertouch and gate as four audio-rate
/// channels.
///
/// Channel `0` is velocity (`0..=1`), channel `1` is the key (`note / 127`), channel `2` is
/// aftertouch (`0..=1`) and channel `3` is gate (`0` or `1`). A matrix can connect any of
/// these channels to a target without going through a parameter event at audio rate.
#[derive(Debug)]
pub struct VoiceSignal {
    targets: [f64; SIGNAL_PARAMETERS],
}

impl VoiceSignal {
    /// A voice signal with closed gate, zero velocity, note 60 and zero aftertouch.
    #[must_use]
    pub fn new() -> Self {
        Self {
            targets: DEFAULT_SIGNAL,
        }
    }

    /// Set one control value before the graph is prepared.
    ///
    /// Returns `false` for an unknown parameter or a non-finite value.
    pub fn set_parameter(&mut self, parameter: ParameterId, value: f64) -> bool {
        let index = parameter.get() as usize;
        if index >= SIGNAL_PARAMETERS || !value.is_finite() {
            return false;
        }
        self.targets[index] = clamp_signal(index, value);
        true
    }
}

impl Default for VoiceSignal {
    fn default() -> Self {
        Self::new()
    }
}

impl Processor for VoiceSignal {
    fn input_channels(&self) -> usize {
        0
    }

    fn output_channels(&self) -> usize {
        SIGNAL_PARAMETERS
    }

    fn parameters(&self) -> &'static [ParameterDescriptor] {
        VOICE_SIGNAL_PARAMETERS
    }

    fn parameter_value(&self, parameter: ParameterId) -> Option<f64> {
        let index = parameter.get() as usize;
        if index < SIGNAL_PARAMETERS {
            Some(self.targets[index])
        } else {
            None
        }
    }

    fn prepare(&mut self, _context: &PrepareContext) {
        for (index, value) in self.targets.iter_mut().enumerate() {
            *value = clamp_signal(index, *value);
        }
    }

    fn process(
        &mut self,
        _context: &ProcessContext,
        _inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        events: &[Event],
    ) {
        let channels = outputs.channels().min(SIGNAL_PARAMETERS);
        let starting = self.targets;
        for channel in 0..channels {
            let Some(output) = outputs.channel_mut(channel) else {
                continue;
            };
            let mut targets = starting;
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
                        if index < SIGNAL_PARAMETERS {
                            targets[index] = clamp_signal(index, value);
                        }
                    }
                    event_index += 1;
                }
                *slot = signal_value(channel, &targets);
            }
            self.targets = targets;
        }
    }
}

fn clamp_signal(index: usize, value: f64) -> f64 {
    let Some(descriptor) = VOICE_SIGNAL_PARAMETERS.get(index) else {
        return 0.0;
    };
    if value.is_finite() {
        value.clamp(descriptor.min, descriptor.max)
    } else {
        descriptor.default
    }
}

fn signal_value(channel: usize, targets: &[f64; SIGNAL_PARAMETERS]) -> f64 {
    match channel {
        VELOCITY_INDEX => targets[VELOCITY_INDEX],
        NOTE_INDEX => targets[NOTE_INDEX] / 127.0,
        AFTERTOUCH_INDEX => targets[AFTERTOUCH_INDEX],
        GATE_INDEX if targets[GATE_INDEX] >= 0.5 => 1.0,
        GATE_INDEX => 0.0,
        _ => 0.0,
    }
}

/// The most rows one matrix can hold.
pub const MAX_MODULATION_ROWS: usize = 64;

/// One bounded modulation row: one source channel into one target channel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModulationRow {
    /// The input channel of the matrix.
    pub source: usize,
    /// The output channel of the matrix.
    pub target: usize,
    /// The magnitude in `0..=1`.
    pub depth: f64,
    /// Whether the contribution is negated.
    pub inverted: bool,
}

impl ModulationRow {
    /// The signed contribution this row applies.
    #[must_use]
    pub fn gain(self) -> f64 {
        if self.inverted { -self.depth } else { self.depth }
    }
}

/// A bounded, allocation-free modulation matrix node.
///
/// Rows are fixed at construction, after which the node only reads its input channels and
/// writes its output channels; there is no allocation in [`Processor::process`]. An input
/// source or target outside the declared channels is ignored. A non-finite input sample is
/// treated as silence, and every output is clamped to `-1..=1`.
#[derive(Debug)]
pub struct ModulationMatrix {
    sources: usize,
    targets: usize,
    rows: [ModulationRow; MAX_MODULATION_ROWS],
    row_count: usize,
}

impl ModulationMatrix {
    /// A matrix over `sources` input channels and `targets` output channels with no rows.
    #[must_use]
    pub fn new(sources: usize, targets: usize) -> Self {
        Self {
            sources,
            targets,
            rows: [ModulationRow {
                source: 0,
                target: 0,
                depth: 0.0,
                inverted: false,
            }; MAX_MODULATION_ROWS],
            row_count: 0,
        }
    }

    /// Add a row and return `true` when it fit and its depth was finite.
    ///
    /// The source and target are checked against the declared channel counts; the magnitude
    /// is clamped to `0..=1`. A full matrix or an out-of-range row is refused rather than
    /// silently wrapping.
    pub fn add_row(&mut self, source: usize, target: usize, depth: f64, inverted: bool) -> bool {
        if self.row_count >= MAX_MODULATION_ROWS
            || source >= self.sources
            || target >= self.targets
            || !depth.is_finite()
        {
            return false;
        }
        let Some(row) = self.rows.get_mut(self.row_count) else {
            return false;
        };
        *row = ModulationRow {
            source,
            target,
            depth: depth.abs().clamp(0.0, 1.0),
            inverted,
        };
        self.row_count += 1;
        true
    }

    /// Add a row in builder style; an invalid row is ignored.
    ///
    /// Chain [`rows`](Self::rows) or [`row_count`](Self::row_count) to check what was
    /// accepted, or use [`add_row`](Self::add_row) for a boolean answer.
    #[must_use]
    pub fn with_row(mut self, source: usize, target: usize, depth: f64, inverted: bool) -> Self {
        let _ = self.add_row(source, target, depth, inverted);
        self
    }

    /// The matrix's rows.
    #[must_use]
    pub fn rows(&self) -> &[ModulationRow] {
        &self.rows[..self.row_count]
    }

    /// How many rows the matrix holds.
    #[must_use]
    pub fn row_count(&self) -> usize {
        self.row_count
    }

    /// The matrix's input channel count.
    #[must_use]
    pub fn source_count(&self) -> usize {
        self.sources
    }

    /// The matrix's output channel count.
    #[must_use]
    pub fn target_count(&self) -> usize {
        self.targets
    }
}

impl Processor for ModulationMatrix {
    fn input_channels(&self) -> usize {
        self.sources
    }

    fn output_channels(&self) -> usize {
        self.targets
    }

    fn prepare(&mut self, _context: &PrepareContext) {}

    fn process(
        &mut self,
        _context: &ProcessContext,
        inputs: InputBlock<'_>,
        mut outputs: OutputBlock<'_>,
        _events: &[Event],
    ) {
        let sources = self.sources.min(inputs.channels());
        let targets = self.targets.min(outputs.channels());
        for target in 0..targets {
            if let Some(output) = outputs.channel_mut(target) {
                output.fill(0.0);
            }
        }
        for row in self.rows() {
            if row.source >= sources || row.target >= targets {
                continue;
            }
            let Some(input) = inputs.channel(row.source) else {
                continue;
            };
            let Some(output) = outputs.channel_mut(row.target) else {
                continue;
            };
            let gain = row.gain();
            for (frame, slot) in output.iter_mut().enumerate() {
                let sample = input
                    .get(frame)
                    .copied()
                    .filter(|value| value.is_finite())
                    .unwrap_or(0.0);
                *slot += sample * gain;
            }
        }
        for target in 0..targets {
            if let Some(output) = outputs.channel_mut(target) {
                for sample in output {
                    *sample = sample.clamp(-1.0, 1.0);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prepared_signal() -> VoiceSignal {
        let mut signal = VoiceSignal::new();
        signal.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block_frames: 8,
        });
        signal
    }

    fn render_signal(
        signal: &mut VoiceSignal,
        frames: usize,
        events: &[Event],
    ) -> (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) {
        let mut data = vec![0.0; frames * 4];
        signal.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: frames,
            },
            InputBlock::empty(frames),
            OutputBlock::new(&mut data, 4, frames, frames),
            events,
        );
        let velocity = data[..frames].to_vec();
        let note = data[frames..frames * 2].to_vec();
        let aftertouch = data[frames * 2..frames * 3].to_vec();
        let gate = data[frames * 3..].to_vec();
        (velocity, note, aftertouch, gate)
    }

    #[test]
    fn the_default_signal_is_velocity_zero_note_sixty_and_closed_gate() {
        let mut signal = prepared_signal();
        let (velocity, note, aftertouch, gate) = render_signal(&mut signal, 4, &[]);
        assert!(velocity.iter().all(|value| *value == 0.0));
        assert!(aftertouch.iter().all(|value| *value == 0.0));
        assert!(gate.iter().all(|value| *value == 0.0));
        assert!(note.iter().all(|value| (*value - 60.0 / 127.0).abs() < 1e-12));
    }

    #[test]
    fn signal_outputs_follow_their_parameters_with_sample_precision() {
        let mut signal = prepared_signal();
        let events = [
            Event::parameter(crate::event::NodeId::new(0), VELOCITY, 0, 0.75),
            Event::parameter(crate::event::NodeId::new(0), NOTE, 0, 69.0),
            Event::parameter(crate::event::NodeId::new(0), AFTERTOUCH, 0, 0.25),
            Event::parameter(crate::event::NodeId::new(0), GATE, 2, 1.0),
        ];
        let (velocity, note, aftertouch, gate) = render_signal(&mut signal, 4, &events);
        assert!(velocity.iter().all(|value| (*value - 0.75).abs() < 1e-12));
        assert!(aftertouch.iter().all(|value| (*value - 0.25).abs() < 1e-12));
        assert_eq!(gate, vec![0.0, 0.0, 1.0, 1.0]);
        assert!(note.iter().all(|value| (*value - 69.0 / 127.0).abs() < 1e-12));
    }

    #[test]
    fn values_are_clamped_and_bad_events_are_ignored() {
        let mut signal = prepared_signal();
        let events = [
            Event::parameter(crate::event::NodeId::new(0), VELOCITY, 0, 9.0),
            Event::parameter(crate::event::NodeId::new(0), NOTE, 0, 1_000.0),
            Event::parameter(crate::event::NodeId::new(0), AFTERTOUCH, 0, f64::NAN),
            Event::parameter(crate::event::NodeId::new(0), GATE, 0, f64::INFINITY),
        ];
        let (velocity, note, aftertouch, gate) = render_signal(&mut signal, 2, &events);
        assert!(velocity.iter().all(|value| *value == 1.0));
        assert!(note.iter().all(|value| *value == 1.0));
        assert!(aftertouch.iter().all(|value| *value == 0.0));
        assert!(gate.iter().all(|value| *value == 0.0));
    }

    #[test]
    fn a_matrix_sums_rows_and_inverts_them() {
        let mut matrix = ModulationMatrix::new(2, 2);
        assert!(matrix.add_row(0, 0, 0.5, false));
        assert!(matrix.add_row(1, 0, 0.25, false));
        assert!(matrix.add_row(0, 1, 0.5, true));
        assert_eq!(matrix.row_count(), 3);
        let input = [0.8, 0.8, 0.8, 0.8, 0.4, 0.4, 0.4, 0.4];
        let mut data = vec![0.0; 2 * 4];
        matrix.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: 4,
            },
            InputBlock::new(&input, 2, 4, 4),
            OutputBlock::new(&mut data, 2, 4, 4),
            &[],
        );
        for (index, target) in data[..4].iter().enumerate() {
            let expected = 0.8 * 0.5 + 0.4 * 0.25;
            assert!((target - expected).abs() < 1e-12, "{index}");
        }
        assert!(data[4..].iter().all(|sample| (*sample + 0.4).abs() < 1e-12));
    }

    #[test]
    fn a_matrix_refuses_bad_rows_and_clamps_its_output() {
        let mut matrix = ModulationMatrix::new(1, 1);
        assert!(!matrix.add_row(1, 0, 0.5, false));
        assert!(!matrix.add_row(0, 1, 0.5, false));
        assert!(!matrix.add_row(0, 0, f64::NAN, false));
        assert!(matrix.add_row(0, 0, 50.0, false));
        assert_eq!(matrix.rows()[0].depth, 1.0);
        let input = [0.9; 4];
        let mut data = vec![0.0; 4];
        matrix.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: 4,
            },
            InputBlock::new(&input, 1, 4, 4),
            OutputBlock::new(&mut data, 1, 4, 4),
            &[],
        );
        assert!(data.iter().all(|sample| *sample == 0.9));
    }

    #[test]
    fn the_row_budget_is_bounded() {
        let mut matrix = ModulationMatrix::new(1, 1);
        for index in 0..MAX_MODULATION_ROWS {
            assert!(matrix.add_row(0, 0, 0.1, false), "row {index}");
        }
        assert!(!matrix.add_row(0, 0, 0.1, false));
        assert_eq!(matrix.row_count(), MAX_MODULATION_ROWS);
    }

    #[test]
    fn a_matrix_without_rows_writes_silence() {
        let mut matrix = ModulationMatrix::new(1, 2);
        let input = [1.0; 4];
        let mut data = vec![9.0; 2 * 4];
        matrix.process(
            &ProcessContext {
                sample_rate: 48_000.0,
                frame: 0,
                block_frames: 4,
            },
            InputBlock::new(&input, 1, 4, 4),
            OutputBlock::new(&mut data, 2, 4, 4),
            &[],
        );
        assert!(data.iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn matrix_parameters_are_absent_and_counts_match() {
        let matrix = ModulationMatrix::new(3, 2);
        assert_eq!(matrix.source_count(), 3);
        assert_eq!(matrix.target_count(), 2);
        assert_eq!(matrix.input_channels(), 3);
        assert_eq!(matrix.output_channels(), 2);
        assert!(matrix.parameters().is_empty());
    }
}
