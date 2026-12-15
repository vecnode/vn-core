//! The reference application's tiny audio rig.
//!
//! Two source voices feed a strip each, then a mixer, a DC blocker and a filter. This is not a
//! product; it is the smallest graph that proves the engine, the device layer and the UI can
//! share one live parameter path. A real application replaces [`test_signal_engine`] with its
//! own modules and keeps the same `Engine` / `OutputHandle` arrangement.

use std::time::Instant;

use vn_audio::{
    ATTACK, CUTOFF, ChannelStrip, DECAY, DcBlocker, ENABLED, Engine, EngineBuilder, Envelope, FILTER_FORM,
    FILTER_TYPE, FREQUENCY, Filter, GAIN_DB, GATE, MASTER_GAIN_DB, Mixer, NodeId, NodeKey, PAN,
    ParameterDescriptor, ParameterId, Q, RELEASE, SUSTAIN, Signal, Source, WAVEFORM, Waveform,
};
use vn_audio_io::{OutputDevice, OutputHandle};

/// How fast the meter's peak-hold mark falls, in dB per second.
const HOLD_DECAY_DB_PER_SECOND: f64 = 20.0;

/// The stable key of source A.
pub const SIGNAL_A_KEY: NodeKey = NodeKey::new(1);
/// The stable key of source B.
pub const SIGNAL_B_KEY: NodeKey = NodeKey::new(2);
/// The stable key of the voice A envelope.
pub const ENVELOPE_A_KEY: NodeKey = NodeKey::new(3);
/// The stable key of the voice B envelope.
pub const ENVELOPE_B_KEY: NodeKey = NodeKey::new(4);
/// The stable key of the channel A strip.
pub const STRIP_A_KEY: NodeKey = NodeKey::new(5);
/// The stable key of the channel B strip.
pub const STRIP_B_KEY: NodeKey = NodeKey::new(6);
/// The stable key of the mixer sum.
pub const MIXER_KEY: NodeKey = NodeKey::new(7);
/// The stable key of the DC blocker.
pub const DC_KEY: NodeKey = NodeKey::new(8);
/// The stable key of the master filter.
pub const FILTER_KEY: NodeKey = NodeKey::new(9);

/// The largest block the engine is prepared for. cpal may hand the callback more than this;
/// the device layer chunks it, so this is not a device-buffer setting.
pub const MAX_BLOCK_FRAMES: usize = 256;

/// The rates the page offers. A device that cannot open one says so instead of resampling.
pub const SAMPLE_RATES: [u32; 4] = [44_100, 48_000, 96_000, 192_000];
/// The fixed buffer choices; `None` is the host's own default.
pub const BUFFER_FRAMES: [Option<u32>; 5] = [None, Some(64), Some(128), Some(256), Some(512)];

fn default_of(parameters: &'static [ParameterDescriptor], id: ParameterId) -> f64 {
    parameters
        .iter()
        .find(|parameter| parameter.id == id)
        .map_or(0.0, |parameter| parameter.default)
}

fn connect_stereo(builder: &mut EngineBuilder, target: NodeId, source: NodeId) -> Result<(), String> {
    for channel in 0..2 {
        builder
            .connect(target, channel, Source::node(source, channel))
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// Build the stereo test-signal graph for `sample_rate`.
///
/// Source A and source B each pass through an ADSR voice and a gain/pan strip, are summed by
/// the mixer, then pass the DC blocker and the master filter. The two voice gates start
/// closed, so the device opens silent; the page opens the gates with its signal control. All
/// other controls start at the value their parameter descriptor declares.
///
/// # Errors
///
/// The graph builder refuses an invalid rate or a channel budget it cannot carry; the message
/// is for the window's notice, not for a log in the callback.
pub fn test_signal_engine(sample_rate: u32) -> Result<Engine, String> {
    let mut builder = EngineBuilder::new(f64::from(sample_rate), MAX_BLOCK_FRAMES, 0, 2)
        .map_err(|error| error.to_string())?;

    let frequency = default_of(Signal::PARAMETERS, FREQUENCY);
    let waveform = Waveform::from_code(default_of(Signal::PARAMETERS, WAVEFORM)).unwrap_or(Waveform::Sine);
    let signal_a = builder.add(SIGNAL_A_KEY, Box::new(Signal::new(2, frequency, waveform)));
    let signal_b = builder.add(SIGNAL_B_KEY, Box::new(Signal::new(2, frequency, waveform)));

    let envelope_a = builder.add(ENVELOPE_A_KEY, Box::new(Envelope::new(2)));
    let envelope_b = builder.add(ENVELOPE_B_KEY, Box::new(Envelope::new(2)));
    connect_stereo(&mut builder, envelope_a, signal_a)?;
    connect_stereo(&mut builder, envelope_b, signal_b)?;

    let gain_db = default_of(ChannelStrip::PARAMETERS, GAIN_DB);
    let pan = default_of(ChannelStrip::PARAMETERS, PAN);
    let strip_a = builder.add(STRIP_A_KEY, Box::new(ChannelStrip::new(gain_db, pan)));
    let strip_b = builder.add(STRIP_B_KEY, Box::new(ChannelStrip::new(gain_db, pan)));
    connect_stereo(&mut builder, strip_a, envelope_a)?;
    connect_stereo(&mut builder, strip_b, envelope_b)?;

    let mixer = builder.add(
        MIXER_KEY,
        Box::new(Mixer::new(2, default_of(Mixer::PARAMETERS, MASTER_GAIN_DB))),
    );
    for (input, (node, channel)) in [(strip_a, 0), (strip_a, 1), (strip_b, 0), (strip_b, 1)]
        .into_iter()
        .enumerate()
    {
        builder
            .connect(mixer, input, Source::node(node, channel))
            .map_err(|error| error.to_string())?;
    }

    let dc = builder.add(DC_KEY, Box::new(DcBlocker::new(2)));
    connect_stereo(&mut builder, dc, mixer)?;
    let filter = builder.add(
        FILTER_KEY,
        Box::new(
            Filter::new(2)
                .with_type(default_of(Filter::PARAMETERS, FILTER_TYPE))
                .with_form(default_of(Filter::PARAMETERS, FILTER_FORM))
                .with_cutoff(default_of(Filter::PARAMETERS, CUTOFF))
                .with_q(default_of(Filter::PARAMETERS, Q)),
        ),
    );
    connect_stereo(&mut builder, filter, dc)?;

    for channel in 0..2 {
        builder
            .connect_output(channel, Source::node(filter, channel))
            .map_err(|error| error.to_string())?;
    }
    builder.build().map_err(|error| error.to_string())
}

/// The controls for one source/mixer channel.
///
/// Every value is in the unit its parameter descriptor declares: the waveform is a
/// [`WAVEFORM`] code, attack, decay and release are milliseconds, sustain is a percentage,
/// gain is decibels and pan is a stereo-balance percentage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChannelUi {
    /// The selected source shape (`WAVEFORM` value).
    pub waveform: f64,
    /// The oscillator, noise-filter or impulse-rate frequency in hertz.
    pub frequency: f64,
    /// The ADSR attack time in milliseconds.
    pub attack_ms: f64,
    /// The ADSR decay time in milliseconds.
    pub decay_ms: f64,
    /// The ADSR sustain level in percent.
    pub sustain_percent: f64,
    /// The ADSR release time in milliseconds.
    pub release_ms: f64,
    /// The channel gain in decibels.
    pub gain_db: f64,
    /// The channel balance in percent: -100 is hard left, +100 hard right.
    pub pan_percent: f64,
}

impl Default for ChannelUi {
    fn default() -> Self {
        Self {
            waveform: default_of(Signal::PARAMETERS, WAVEFORM),
            frequency: default_of(Signal::PARAMETERS, FREQUENCY),
            attack_ms: default_of(Envelope::PARAMETERS, ATTACK),
            decay_ms: default_of(Envelope::PARAMETERS, DECAY),
            sustain_percent: default_of(Envelope::PARAMETERS, SUSTAIN),
            release_ms: default_of(Envelope::PARAMETERS, RELEASE),
            gain_db: default_of(ChannelStrip::PARAMETERS, GAIN_DB),
            pan_percent: default_of(ChannelStrip::PARAMETERS, PAN),
        }
    }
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
    /// Channel A's source, voice and strip controls.
    pub channel_a: ChannelUi,
    /// Channel B's source, voice and strip controls.
    pub channel_b: ChannelUi,
    /// The mixer's master gain in decibels.
    pub master_gain_db: f64,
    /// Whether the DC blocker is engaged.
    pub dc_enabled: bool,
    /// The filter response code from the engine's `TYPE_CHOICES`.
    pub filter_type: f64,
    /// The filter form: `0` is one pole, `1` is biquad.
    pub filter_form: f64,
    /// The filter cutoff in hertz.
    pub filter_cutoff_hz: f64,
    /// The filter quality factor.
    pub filter_q: f64,
    /// Whether the page's explicit signal control is sounding. The stream can be open while
    /// this is false; then both voice gates are closed.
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
            channel_a: ChannelUi::default(),
            channel_b: ChannelUi::default(),
            master_gain_db: default_of(Mixer::PARAMETERS, MASTER_GAIN_DB),
            dc_enabled: default_of(DcBlocker::PARAMETERS, ENABLED) >= 0.5,
            filter_type: default_of(Filter::PARAMETERS, FILTER_TYPE),
            filter_form: default_of(Filter::PARAMETERS, FILTER_FORM),
            filter_cutoff_hz: default_of(Filter::PARAMETERS, CUTOFF),
            filter_q: default_of(Filter::PARAMETERS, Q),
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
        let gate = if self.signal_on { 1.0 } else { 0.0 };
        self.send_parameter(ENVELOPE_A_KEY, GATE, gate);
        self.send_parameter(ENVELOPE_B_KEY, GATE, gate);
    }

    /// Release any retired graph plans the callback has returned to the control side.
    pub fn reclaim_retired(&mut self) -> usize {
        self.handle.as_ref().map_or(0, OutputHandle::reclaim_retired)
    }

    /// Publish one parameter target for the next block, if a stream is open.
    pub fn send_parameter(&self, node: NodeKey, parameter: ParameterId, value: f64) {
        if let Some(handle) = &self.handle {
            let _ = handle.set_parameter(node, parameter, value);
        }
    }

    /// Send the current control values if a stream is running.
    pub fn push_parameters(&self) {
        self.push_channel(SIGNAL_A_KEY, ENVELOPE_A_KEY, STRIP_A_KEY, &self.channel_a);
        self.push_channel(SIGNAL_B_KEY, ENVELOPE_B_KEY, STRIP_B_KEY, &self.channel_b);
        self.send_parameter(MIXER_KEY, MASTER_GAIN_DB, self.master_gain_db);
        self.send_parameter(DC_KEY, ENABLED, if self.dc_enabled { 1.0 } else { 0.0 });
        self.send_parameter(FILTER_KEY, FILTER_TYPE, self.filter_type);
        self.send_parameter(FILTER_KEY, FILTER_FORM, self.filter_form);
        self.send_parameter(FILTER_KEY, CUTOFF, self.filter_cutoff_hz);
        self.send_parameter(FILTER_KEY, Q, self.filter_q);
    }

    fn push_channel(&self, signal: NodeKey, envelope: NodeKey, strip: NodeKey, channel: &ChannelUi) {
        self.send_parameter(signal, FREQUENCY, channel.frequency);
        self.send_parameter(signal, WAVEFORM, channel.waveform);
        let gate = if self.signal_on { 1.0 } else { 0.0 };
        self.send_parameter(envelope, GATE, gate);
        self.send_parameter(envelope, ATTACK, channel.attack_ms);
        self.send_parameter(envelope, DECAY, channel.decay_ms);
        self.send_parameter(envelope, SUSTAIN, channel.sustain_percent);
        self.send_parameter(envelope, RELEASE, channel.release_ms);
        self.send_parameter(strip, GAIN_DB, channel.gain_db);
        self.send_parameter(strip, PAN, channel.pan_percent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vn_audio::{InputBlock, OutputBlock, ScheduledEvent};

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

    #[test]
    fn the_test_graph_sounds_after_both_gates_open() {
        let mut engine = test_signal_engine(48_000).expect("the test graph");
        let mut output = [0.0; 2 * 64];
        let events = [
            ScheduledEvent::new(ENVELOPE_A_KEY, GATE, 0, 1.0),
            ScheduledEvent::new(ENVELOPE_B_KEY, GATE, 0, 1.0),
        ];
        let mut peak = 0.0_f64;
        for block in 0..200 {
            let events = if block == 0 { &events[..] } else { &[] };
            engine
                .process(
                    InputBlock::empty(64),
                    OutputBlock::new(&mut output, 2, 64, 64),
                    events,
                )
                .expect("a prepared block");
            peak = peak.max(output.iter().fold(0.0, |peak, sample| peak.max(sample.abs())));
        }
        assert!(peak > 1e-4, "the full graph stayed silent: peak {peak}");
    }

    #[test]
    fn the_graph_has_the_expected_nodes_and_stable_keys() {
        let engine = test_signal_engine(48_000).expect("the test graph");
        assert_eq!(engine.node_count(), 9);
        assert_eq!(engine.node_id(SIGNAL_A_KEY).map(NodeId::get), Some(0));
        assert_eq!(engine.node_id(ENVELOPE_A_KEY).map(NodeId::get), Some(2));
        assert_eq!(engine.node_id(STRIP_A_KEY).map(NodeId::get), Some(4));
        assert_eq!(engine.node_id(FILTER_KEY).map(NodeId::get), Some(8));
    }

    #[test]
    fn the_page_defaults_come_from_the_parameter_descriptors() {
        let audio = AudioUi::default();
        assert_eq!(
            audio.channel_a.frequency,
            default_of(Signal::PARAMETERS, FREQUENCY)
        );
        assert_eq!(
            audio.channel_a.gain_db,
            default_of(ChannelStrip::PARAMETERS, GAIN_DB)
        );
        assert_eq!(
            audio.channel_a.attack_ms,
            default_of(Envelope::PARAMETERS, ATTACK)
        );
        assert_eq!(
            audio.master_gain_db,
            default_of(Mixer::PARAMETERS, MASTER_GAIN_DB)
        );
        assert_eq!(audio.filter_cutoff_hz, default_of(Filter::PARAMETERS, CUTOFF));
    }
}
