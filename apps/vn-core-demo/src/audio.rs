//! The reference application's tiny audio rig.
//!
//! One sine feeds one stereo gain and the graph exposes two output channels. This is not a
//! product; it is the smallest graph that proves the engine, the device layer and the UI can
//! share one live parameter path. A real application replaces [`test_tone_engine`] with its
//! own modules and keeps the same `Engine` / `OutputHandle` arrangement.

use vn_audio::{Engine, EngineBuilder, Event, FREQUENCY, GAIN, Gain, NodeId, Sine, Source};
use vn_audio_io::{OutputDevice, OutputHandle};

/// The sine node's id: it is added first.
pub const SINE_NODE: NodeId = NodeId::new(0);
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

/// Build the stereo test-tone graph for `sample_rate`.
///
/// # Errors
///
/// The graph builder refuses an invalid rate or a channel budget it cannot carry; the message
/// is for the window's notice, not for a log in the callback.
pub fn test_tone_engine(sample_rate: u32) -> Result<Engine, String> {
    let mut builder = EngineBuilder::new(f64::from(sample_rate), MAX_BLOCK_FRAMES, 0, 2)
        .map_err(|error| error.to_string())?;
    let sine = builder.add(Box::new(Sine::new(2, DEFAULT_FREQUENCY)));
    let gain = builder.add(Box::new(Gain::new(2, DEFAULT_GAIN)));
    builder
        .connect(gain, 0, Source::node(sine, 0))
        .map_err(|error| error.to_string())?;
    builder
        .connect(gain, 1, Source::node(sine, 1))
        .map_err(|error| error.to_string())?;
    builder
        .connect_output(0, Source::node(gain, 0))
        .map_err(|error| error.to_string())?;
    builder
        .connect_output(1, Source::node(gain, 1))
        .map_err(|error| error.to_string())?;
    builder.build().map_err(|error| error.to_string())
}

/// What the Audio page controls and shows.
///
/// The engine state lives in the worker and the audio callback; this struct holds only the
/// controls and the handle that publishes their changes. A render test can build its default
/// without opening a device.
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
    /// The sine frequency sent to the engine on the next change.
    pub frequency: f64,
    /// The linear gain sent to the engine on the next change.
    pub gain: f64,
    /// The live stream handle; `None` while stopped.
    pub handle: Option<OutputHandle>,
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
            gain: DEFAULT_GAIN,
            handle: None,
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
    pub fn set_handle(&mut self, handle: Option<OutputHandle>) {
        self.starting = false;
        self.handle = handle;
        self.push_parameters();
    }

    /// Send both current control values if a stream is running.
    pub fn push_parameters(&self) {
        if let Some(handle) = &self.handle {
            let _ = handle.send_event(Event::parameter(GAIN_NODE, GAIN, 0, self.gain));
            let _ = handle.send_event(Event::parameter(SINE_NODE, FREQUENCY, 0, self.frequency));
        }
    }

    /// Send only the gain, for a slider drag.
    pub fn push_gain(&self) {
        if let Some(handle) = &self.handle {
            let _ = handle.send_event(Event::parameter(GAIN_NODE, GAIN, 0, self.gain));
        }
    }

    /// Send only the frequency, for a slider drag.
    pub fn push_frequency(&self) {
        if let Some(handle) = &self.handle {
            let _ = handle.send_event(Event::parameter(SINE_NODE, FREQUENCY, 0, self.frequency));
        }
    }
}
