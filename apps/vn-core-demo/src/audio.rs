//! The reference application's tiny audio rig.
//!
//! One signal generator feeds one stereo gain and the graph exposes two output channels. This
//! is not a product; it is the smallest graph that proves the engine, the device layer and the
//! UI can share one live parameter path. A real application replaces [`test_signal_engine`]
//! with its own modules and keeps the same `Engine` / `OutputHandle` arrangement.

use std::time::Instant;

use vn_audio::{
    Engine, EngineBuilder, Event, FREQUENCY, GAIN, Gain, NodeId, Signal, Source, WAVEFORM, Waveform,
};
use vn_audio_io::{OutputDevice, OutputHandle};

/// How fast the meter's peak-hold mark falls, in dB per second.
const HOLD_DECAY_DB_PER_SECOND: f64 = 20.0;

/// The signal-generator node's id: it is added first.
pub const SIGNAL_NODE: NodeId = NodeId::new(0);
/// The gain node's id: it is added second.
pub const GAIN_NODE: NodeId = NodeId::new(1);

/// The frequency the engine starts with until the window sends its controls.
pub const DEFAULT_FREQUENCY: f64 = 440.0;
/// A deliberately modest starting level; the page can raise it.
pub const DEFAULT_GAIN: f64 = 0.08;
/// The largest block the engine is prepared for. cpal may hand the callback more than this;
/// the device layer chunks it, so this is not a device-buffer setting.
pub const MAX_BLOCK_FRAMES: usize = 256;

/// The rates the page offers. A device that cannot open one says so instead of resampling.
pub const SAMPLE_RATES: [u32; 4] = [44_100, 48_000, 96_000, 192_000];
/// The fixed buffer choices; `None` is the host's own default.
pub const BUFFER_FRAMES: [Option<u32>; 5] = [None, Some(64), Some(128), Some(256), Some(512)];

/// Build the stereo test-signal graph for `sample_rate`.
///
/// The graph starts with a sine; the page can send a [`WAVEFORM`] event after the stream opens
/// and the node crossfades to the selected shape. The stream itself opens silent.
///
/// # Errors
///
/// The graph builder refuses an invalid rate or a channel budget it cannot carry; the message
/// is for the window's notice, not for a log in the callback.
pub fn test_signal_engine(sample_rate: u32) -> Result<Engine, String> {
    let mut builder = EngineBuilder::new(f64::from(sample_rate), MAX_BLOCK_FRAMES, 0, 2)
        .map_err(|error| error.to_string())?;
    let signal = builder.add(Box::new(Signal::new(2, DEFAULT_FREQUENCY, Waveform::Sine)));
    // The stream opens silent. The Audio page sends the gain only when its signal control is
    // started, so opening the device never starts a signal by itself.
    let gain = builder.add(Box::new(Gain::new(2, 0.0)));
    builder
        .connect(gain, 0, Source::node(signal, 0))
        .map_err(|error| error.to_string())?;
    builder
        .connect(gain, 1, Source::node(signal, 1))
        .map_err(|error| error.to_string())?;
    builder
        .connect_output(0, Source::node(gain, 0))
        .map_err(|error| error.to_string())?;
    builder
        .connect_output(1, Source::node(gain, 1))
        .map_err(|error| error.to_string())?;
    builder.build().map_err(|error| error.to_string())
}

/// One reading of the meter, already smoothed for display.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeterReading {
    /// The left channel's peak in the most recent callback.
    pub left: f64,
    /// The right channel's peak in the most recent callback.
    pub right: f64,
    /// The left channel's held peak, falling at 20 dB per second.
    pub hold_left: f64,
    /// The right channel's held peak, falling at 20 dB per second.
    pub hold_right: f64,
    /// Samples above full scale since the clip latch was last cleared.
    pub clipped: u64,
    /// Whether a clip has happened since the latch was last cleared.
    pub clip_latched: bool,
}

/// What the Audio page controls and shows.
///
/// The engine state lives in the worker and the audio callback; this struct holds only the
/// controls, the handle that publishes their changes, and the meter's UI-side hold/clip
/// state. A render test can build its default without opening a device.
pub struct AudioUi {
    /// Output devices the worker last listed.
    pub devices: Vec<OutputDevice>,
    /// The selected device name; `None` means the host's current default.
    pub device: Option<String>,
    /// Whether the page has asked the worker for the device list.
    pub devices_requested: bool,
    /// Whether a device query is in flight.
    pub refreshing: bool,
    /// A start was asked for and the ready/failure event has not arrived.
    pub starting: bool,
    /// The requested sample rate.
    pub sample_rate: u32,
    /// The requested fixed buffer, or the host's default.
    pub buffer_frames: Option<u32>,
    /// The signal-generator frequency sent to the engine on the next change.
    pub frequency: f64,
    /// The shape the signal generator produces; changing it while playing crossfades.
    pub waveform: Waveform,
    /// The linear gain sent to the engine on the next change.
    pub gain: f64,
    /// Whether the page's explicit signal control is sounding. The stream can be open while
    /// this is false; then the engine's gain target is zero.
    pub signal_on: bool,
    /// The live stream handle; `None` while stopped.
    pub handle: Option<OutputHandle>,
    hold_left: f64,
    hold_right: f64,
    clip_mark: u64,
    clip_latched: bool,
    meter_updated: Option<Instant>,
}

impl Default for AudioUi {
    fn default() -> Self {
        Self {
            devices: Vec::new(),
            device: None,
            devices_requested: false,
            refreshing: false,
            starting: false,
            sample_rate: 48_000,
            buffer_frames: None,
            frequency: DEFAULT_FREQUENCY,
            waveform: Waveform::Sine,
            gain: DEFAULT_GAIN,
            signal_on: false,
            handle: None,
            hold_left: 0.0,
            hold_right: 0.0,
            clip_mark: 0,
            clip_latched: false,
            meter_updated: None,
        }
    }
}

impl AudioUi {
    /// Whether there is a running stream to draw live counters for.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.handle.is_some()
    }

    /// Whether the page should keep repainting for a starting or running stream.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.handle.is_some() || self.starting
    }

    /// Remember the device list and drop a selection the list no longer contains.
    pub fn set_devices(&mut self, devices: Vec<OutputDevice>) {
        self.devices = devices;
        self.refreshing = false;
        if let Some(device) = &self.device
            && !self.devices.iter().any(|candidate| &candidate.name == device)
        {
            self.device = None;
        }
    }

    /// Take the stream the worker opened (or its absence) and push the current controls.
    ///
    /// A stopped or replaced stream forgets a signal that was sounding; the next stream also
    /// opens silent and waits for the page's signal control.
    pub fn set_handle(&mut self, handle: Option<OutputHandle>) {
        self.starting = false;
        if handle.is_none() {
            self.signal_on = false;
        }
        self.hold_left = 0.0;
        self.hold_right = 0.0;
        self.clip_mark = 0;
        self.clip_latched = false;
        self.meter_updated = None;
        self.handle = handle;
        self.push_parameters();
    }

    /// Read the meter's current peaks, held peaks and clip latch.
    ///
    /// The per-channel peaks come from the callback's `OutputStatus`; the hold and the clip
    /// latch are UI-side. The hold falls at 20 dB per second between draws, so it is computed
    /// from the elapsed time rather than from an assumed frame rate. Returns `None` when no
    /// stream is open.
    pub fn meter_reading(&mut self) -> Option<MeterReading> {
        let (left, right, total_clipped) = {
            let handle = self.handle.as_ref()?;
            let status = handle.status();
            (status.peak_left(), status.peak_right(), status.clipped())
        };
        let now = Instant::now();
        let elapsed = self
            .meter_updated
            .map_or(0.0, |then| now.duration_since(then).as_secs_f64());
        self.meter_updated = Some(now);
        let decay = 10_f64.powf(-HOLD_DECAY_DB_PER_SECOND * elapsed / 20.0);
        self.hold_left = (self.hold_left * decay).max(left);
        self.hold_right = (self.hold_right * decay).max(right);
        if total_clipped > self.clip_mark {
            self.clip_latched = true;
        }
        Some(MeterReading {
            left,
            right,
            hold_left: self.hold_left,
            hold_right: self.hold_right,
            clipped: total_clipped.saturating_sub(self.clip_mark),
            clip_latched: self.clip_latched,
        })
    }

    /// Clear the clip latch without changing the stream or the cumulative clip counter.
    pub fn clear_clip(&mut self) {
        if let Some(handle) = &self.handle {
            self.clip_mark = handle.status().clipped();
            self.clip_latched = false;
        }
    }

    /// Start or stop the signal without closing the stream.
    ///
    /// The signal can only sound while a stream is open; calling this with no handle leaves
    /// the page silent and does nothing else.
    pub fn set_signal(&mut self, on: bool) {
        self.signal_on = on && self.handle.is_some();
        self.push_gain();
    }

    /// Send the current control values if a stream is running.
    pub fn push_parameters(&self) {
        if let Some(handle) = &self.handle {
            let gain = if self.signal_on { self.gain } else { 0.0 };
            let _ = handle.send_event(Event::parameter(SIGNAL_NODE, FREQUENCY, 0, self.frequency));
            let _ = handle.send_event(Event::parameter(SIGNAL_NODE, WAVEFORM, 0, self.waveform.code()));
            let _ = handle.send_event(Event::parameter(GAIN_NODE, GAIN, 0, gain));
        }
    }

    /// Send the gain (or silence), for a slider drag or the signal control.
    pub fn push_gain(&self) {
        if let Some(handle) = &self.handle {
            let gain = if self.signal_on { self.gain } else { 0.0 };
            let _ = handle.send_event(Event::parameter(GAIN_NODE, GAIN, 0, gain));
        }
    }

    /// Send only the frequency, for a slider drag.
    pub fn push_frequency(&self) {
        if let Some(handle) = &self.handle {
            let _ = handle.send_event(Event::parameter(SIGNAL_NODE, FREQUENCY, 0, self.frequency));
        }
    }

    /// Send only the waveform, for a live shape change.
    pub fn push_waveform(&self) {
        if let Some(handle) = &self.handle {
            let _ = handle.send_event(Event::parameter(SIGNAL_NODE, WAVEFORM, 0, self.waveform.code()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vn_audio::{InputBlock, OutputBlock};

    #[test]
    fn the_opened_stream_starts_silent() {
        let mut engine = test_signal_engine(48_000).expect("the test graph");
        let mut output = [0.0; 2 * 64];
        engine
            .process(
                InputBlock::empty(64),
                OutputBlock::new(&mut output, 2, 64, 64),
                &[],
            )
            .expect("a prepared block");
        assert!(output.iter().all(|sample| sample.abs() < 1e-12));
    }

    #[test]
    fn the_signal_cannot_sound_without_an_open_stream() {
        let mut audio = AudioUi::default();
        audio.set_signal(true);
        assert!(!audio.signal_on);
    }
}
