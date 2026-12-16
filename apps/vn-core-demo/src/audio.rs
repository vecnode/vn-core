//! The reference application's tiny audio rig.
//!
//! Two source voices feed a strip each, then a mixer, a DC blocker and a filter. This is not a
//! product; it is the smallest graph that proves the engine, the device layer and the UI can
//! share one live parameter path. A real application replaces [`test_signal_engine`] with its
//! own modules and keeps the same `Engine` / `OutputHandle` arrangement.

use std::time::Instant;

use vn_audio::{
    ATTACK, CUTOFF, ChannelStrip, DECAY, DcBlocker, ENABLED, Engine, EngineBuilder, Envelope, FILTER_FORM,
    FILTER_TYPE, FREQUENCY, Filter, GAIN_DB, GATE, GraphPlan, InstallOptions, MASTER_GAIN_DB, Mixer, NodeId,
    NodeKey, PAN, ParameterDescriptor, ParameterId, Q, RELEASE, SUSTAIN, Signal, Source, Tail, WAVEFORM,
    Waveform,
};
use vn_audio_analysis::{DEFAULT_WINDOW_FRAMES, SpectrumAnalyzer, SpectrumPeak};
use vn_audio_io::{OutputDevice, OutputHandle, OutputTapHandle};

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

/// The reference fade length for a prepared graph, in milliseconds.
pub const FADE_MS: f64 = 20.0;

/// Frames per channel held by the device output tap.
pub const SPECTRUM_TAP_FRAMES: usize = 8_192;

/// Frames kept for the control-side oscilloscope.
pub const SCOPE_FRAMES: usize = 1_024;

/// Frames the UI drains from the tap in one frame. This keeps analysis bounded while still
/// covering the worst supported rate at a normal repaint cadence.
pub const SPECTRUM_DRAIN_FRAMES: usize = 4_096;

/// Which view of the Audio page is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AudioTab {
    /// The Helm-shaped instrument surface over the live graph.
    #[default]
    Synth,
    /// The existing signal, mixer, filter and meter page.
    Signal,
    /// The compact spectrum and essential engineering view.
    Analysis,
}

/// Which analyzed channel the second tab displays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpectrumChannel {
    /// The left engine output channel.
    #[default]
    Left,
    /// The right engine output channel.
    Right,
}

/// The selectable analysis window lengths, in frames.
pub const SPECTRUM_WINDOWS: [usize; 4] = [512, 1_024, 2_048, 4_096];
/// The selectable smoothing percentages; zero is no smoothing.
pub const SPECTRUM_SMOOTHING: [usize; 4] = [0, 50, 75, 90];

/// One node's compiled timing, copied from the engine for the signal-flow lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeTiming {
    /// The node's stable key.
    pub key: NodeKey,
    /// The node's own declared latency.
    pub latency_frames: usize,
    /// The node's own declared tail.
    pub tail: Tail,
    /// The compiled path latency to this node's output.
    pub path_latency_frames: usize,
    /// The compiled path tail to this node's output.
    pub path_tail: Tail,
}

/// The compiled graph summary the page can show without touching the callback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphSummary {
    /// The nodes in compiled order.
    pub nodes: Vec<NodeTiming>,
    /// The compiled graph path latency.
    pub latency_frames: usize,
    /// The compiled graph tail.
    pub tail: Tail,
}

impl Default for GraphSummary {
    fn default() -> Self {
        Self {
            nodes: Vec::new(),
            latency_frames: 0,
            tail: Tail::Frames(0),
        }
    }
}

impl GraphSummary {
    /// Copy the timing of a prepared plan.
    #[must_use]
    pub fn of_plan(plan: &GraphPlan) -> Self {
        Self {
            nodes: plan
                .node_infos()
                .map(|info| NodeTiming {
                    key: info.key,
                    latency_frames: info.latency_frames,
                    tail: info.tail,
                    path_latency_frames: info.path_latency_frames,
                    path_tail: info.path_tail,
                })
                .collect(),
            latency_frames: plan.latency_frames(),
            tail: plan.tail(),
        }
    }

    /// Copy the timing of an engine's active plan.
    #[must_use]
    pub fn of_engine(engine: &Engine) -> Self {
        Self {
            nodes: engine
                .node_infos()
                .map(|info| NodeTiming {
                    key: info.key,
                    latency_frames: info.latency_frames,
                    tail: info.tail,
                    path_latency_frames: info.path_latency_frames,
                    path_tail: info.path_tail,
                })
                .collect(),
            latency_frames: engine.latency_frames(),
            tail: engine.tail(),
        }
    }

    /// One node's timing by stable key.
    #[must_use]
    pub fn node(&self, key: NodeKey) -> Option<NodeTiming> {
        self.nodes.iter().copied().find(|node| node.key == key)
    }
}

/// The filter node settings of a replacement plan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilterSettings {
    /// The stable key the filter node will have in the replacement.
    pub node: NodeKey,
    /// The filter response code.
    pub filter_type: f64,
    /// The filter form: `0` one pole, `1` biquad.
    pub form: f64,
    /// The cutoff in hertz.
    pub cutoff: f64,
    /// The quality factor.
    pub q: f64,
}

impl Default for FilterSettings {
    fn default() -> Self {
        Self {
            node: FILTER_KEY,
            filter_type: default_of(Filter::PARAMETERS, FILTER_TYPE),
            form: default_of(Filter::PARAMETERS, FILTER_FORM),
            cutoff: default_of(Filter::PARAMETERS, CUTOFF),
            q: default_of(Filter::PARAMETERS, Q),
        }
    }
}

/// How a prepared graph replaces the running one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GraphTransition {
    /// A cut that keeps the state of every node whose key and contract survive.
    CutRetain,
    /// A cut that starts every node fresh.
    CutFresh,
    /// An equal-gain linear fade over [`FADE_MS`], with fresh nodes.
    #[default]
    Fade,
}

impl GraphTransition {
    /// The install options for a stream at `sample_rate`.
    #[must_use]
    pub fn options(self, sample_rate: u32) -> InstallOptions {
        match self {
            Self::CutRetain => InstallOptions::cut(),
            Self::CutFresh => InstallOptions::cut_fresh(),
            Self::Fade => {
                let frames = ((FADE_MS * f64::from(sample_rate)) / 1_000.0).round() as usize;
                InstallOptions::fade(frames.max(1))
            }
        }
    }
}

/// The graph summary and handles a worker sends when a stream opens.
#[derive(Debug)]
pub struct AudioReady {
    /// The live stream handle.
    pub handle: OutputHandle,
    /// The prepared graph's timing metadata.
    pub graph: GraphSummary,
    /// The bounded engine-output tap, when the stream was opened with one.
    pub tap: Option<OutputTapHandle>,
}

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

/// Build the stereo test-signal graph for `sample_rate` with the reference filter settings.
pub fn test_signal_engine(sample_rate: u32) -> Result<Engine, String> {
    let plan = test_signal_plan(sample_rate, FilterSettings::default())?;
    Ok(Engine::new(plan))
}

/// Build the stereo test-signal graph for `sample_rate` and one filter node.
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
pub fn test_signal_plan(sample_rate: u32, filter: FilterSettings) -> Result<GraphPlan, String> {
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
        filter.node,
        Box::new(
            Filter::new(2)
                .with_type(filter.filter_type)
                .with_form(filter.form)
                .with_cutoff(filter.cutoff)
                .with_q(filter.q),
        ),
    );
    connect_stereo(&mut builder, filter, dc)?;

    for channel in 0..2 {
        builder
            .connect_output(channel, Source::node(filter, channel))
            .map_err(|error| error.to_string())?;
    }
    builder.build_plan().map_err(|error| error.to_string())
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
    /// The filter form of the active filter node: `0` is one pole, `1` is biquad.
    pub filter_form: f64,
    /// The filter form of the prepared replacement node.
    pub prepared_filter_form: f64,
    /// The active filter node's stable key; a form change replaces the node with a new key.
    pub filter_key: NodeKey,
    /// How the prepared graph will replace the running one.
    pub transition: GraphTransition,
    /// The last control-side publication failure for a prepared graph.
    pub prepared_error: Option<String>,
    /// The compiled timing the signal-flow lane shows.
    pub graph: GraphSummary,
    /// The filter cutoff in hertz.
    pub filter_cutoff_hz: f64,
    /// The filter quality factor.
    pub filter_q: f64,
    /// Whether the page's explicit signal control is sounding. The stream can be open while
    /// this is false; then both voice gates are closed.
    pub signal_on: bool,
    /// The live stream handle; `None` while stopped.
    pub handle: Option<OutputHandle>,
    /// The selected Audio-page tab.
    pub tab: AudioTab,
    /// The displayed analysis channel.
    pub spectrum_channel: SpectrumChannel,
    /// The analysis window length, in frames.
    pub spectrum_window_frames: usize,
    /// The per-window smoothing percentage; zero is no smoothing.
    pub spectrum_smoothing_percent: usize,
    tap: Option<OutputTapHandle>,
    analyzers: Vec<SpectrumAnalyzer>,
    tap_buffers: Vec<Vec<f64>>,
    scope: Vec<f64>,
    hold_left: f64,
    hold_right: f64,
    clip_mark: u64,
    clip_latched: bool,
    meter_updated: Option<Instant>,
}

impl Default for AudioUi {
    fn default() -> Self {
        let filter_form = default_of(Filter::PARAMETERS, FILTER_FORM);
        let graph = test_signal_plan(48_000, FilterSettings::default())
            .map(|plan| GraphSummary::of_plan(&plan))
            .unwrap_or_default();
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
            filter_form,
            prepared_filter_form: filter_form,
            filter_key: FILTER_KEY,
            transition: GraphTransition::Fade,
            prepared_error: None,
            graph,
            filter_cutoff_hz: default_of(Filter::PARAMETERS, CUTOFF),
            filter_q: default_of(Filter::PARAMETERS, Q),
            signal_on: false,
            handle: None,
            tab: AudioTab::Synth,
            spectrum_channel: SpectrumChannel::Left,
            spectrum_window_frames: DEFAULT_WINDOW_FRAMES,
            spectrum_smoothing_percent: 0,
            tap: None,
            analyzers: Vec::new(),
            tap_buffers: Vec::new(),
            scope: Vec::new(),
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
    pub fn set_handle(&mut self, ready: Option<AudioReady>) {
        self.starting = false;
        let (handle, graph, tap) = match ready {
            Some(ready) => (Some(ready.handle), Some(ready.graph), ready.tap),
            None => (None, None, None),
        };
        if handle.is_none() {
            self.signal_on = false;
        }
        if let Some(graph) = graph {
            self.graph = graph;
        }
        self.hold_left = 0.0;
        self.hold_right = 0.0;
        self.clip_mark = 0;
        self.clip_latched = false;
        self.meter_updated = None;
        self.handle = handle;
        self.tap = tap;
        self.reset_spectrum();
        self.push_parameters();
    }

    fn selected_analyzer(&self) -> Option<&SpectrumAnalyzer> {
        match self.spectrum_channel {
            SpectrumChannel::Left => self.analyzers.first(),
            SpectrumChannel::Right => self.analyzers.get(1).or_else(|| self.analyzers.first()),
        }
    }

    /// How many channels the configured analysis has.
    #[must_use]
    pub fn spectrum_channels(&self) -> usize {
        self.analyzers.len()
    }

    /// The latest spectrum bins for the selected channel.
    #[must_use]
    pub fn spectrum_bins(&self) -> Option<&[f64]> {
        self.selected_analyzer().map(SpectrumAnalyzer::magnitudes_db)
    }

    /// The most recent left-channel frames drained from the output tap.
    #[must_use]
    pub fn scope_samples(&self) -> &[f64] {
        &self.scope
    }

    /// The selected channel's spectrum bin width, in hertz.
    #[must_use]
    pub fn spectrum_bin_hz(&self) -> Option<f64> {
        self.selected_analyzer().map(SpectrumAnalyzer::bin_hz)
    }

    /// The strongest bin of the selected channel's latest completed window.
    #[must_use]
    pub fn spectrum_peak(&self) -> Option<SpectrumPeak> {
        self.selected_analyzer().and_then(SpectrumAnalyzer::peak)
    }

    /// How many complete analysis windows the selected channel has computed.
    #[must_use]
    pub fn spectrum_windows(&self) -> u64 {
        self.selected_analyzer().map_or(0, SpectrumAnalyzer::windows)
    }

    /// Frames the callback could not enqueue because the analysis tap was full.
    #[must_use]
    pub fn spectrum_dropped_frames(&self) -> u64 {
        self.tap.as_ref().map_or(0, OutputTapHandle::dropped_frames)
    }

    /// Reconfigure the analysis window and smoothing from the current controls.
    ///
    /// This is a control-side reset: both channel analyzers are rebuilt and their partial
    /// windows are dropped. The window and smoothing values are owned by the page and usually
    /// changed through the dropdowns on the analysis tab.
    pub fn rebuild_spectrum(&mut self) {
        self.reset_spectrum();
    }

    /// Drain the bounded output tap and feed every channel's control-side analyzer.
    ///
    /// This is called on the UI thread. It never runs in the audio callback; each call is
    /// bounded by [`SPECTRUM_DRAIN_FRAMES`]. Both engine output channels are analyzed, and the
    /// selector decides which one the chart shows without re-reading history.
    pub fn pump_spectrum(&mut self) {
        let Some(tap) = self.tap.as_mut() else {
            return;
        };
        let channels = tap.channels();
        if channels == 0
            || self.analyzers.len() != channels
            || self.tap_buffers.len() != channels
            || self
                .tap_buffers
                .iter()
                .any(|buffer| buffer.len() < SPECTRUM_DRAIN_FRAMES)
        {
            return;
        }
        let ready = tap.ready_frames();
        if ready == 0 {
            return;
        }
        let frames = ready.min(SPECTRUM_DRAIN_FRAMES);
        let mut slices: Vec<&mut [f64]> = self
            .tap_buffers
            .iter_mut()
            .map(|buffer| &mut buffer[..frames])
            .collect();
        if let Ok(read) = tap.read_planar(&mut slices, frames)
            && read > 0
        {
            for (analyzer, buffer) in self.analyzers.iter_mut().zip(&self.tap_buffers) {
                let _ = analyzer.push(&buffer[..read]);
            }
            if let Some(left) = self.tap_buffers.first() {
                self.scope.extend_from_slice(&left[..read]);
                if self.scope.len() > SCOPE_FRAMES {
                    let excess = self.scope.len() - SCOPE_FRAMES;
                    self.scope.drain(..excess);
                }
            }
        }
    }

    fn reset_spectrum(&mut self) {
        self.tap_buffers = Vec::new();
        self.analyzers = Vec::new();
        self.scope.clear();
        let Some(handle) = &self.handle else {
            return;
        };
        let Some(tap) = &self.tap else {
            return;
        };
        let channels = tap.channels();
        if channels == 0 {
            return;
        }
        let smoothing = self.spectrum_smoothing_percent as f64 / 100.0;
        let mut analyzers = Vec::with_capacity(channels);
        for _ in 0..channels {
            let Ok(mut analyzer) =
                SpectrumAnalyzer::new(handle.info().sample_rate, self.spectrum_window_frames)
            else {
                return;
            };
            if analyzer.set_smoothing(smoothing).is_err() {
                return;
            }
            analyzers.push(analyzer);
        }
        self.tap_buffers = (0..channels).map(|_| vec![0.0; SPECTRUM_DRAIN_FRAMES]).collect();
        self.analyzers = analyzers;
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

    /// Whether the page has a filter form change waiting for a plan.
    #[must_use]
    pub fn prepared_changed(&self) -> bool {
        (self.prepared_filter_form - self.filter_form).abs() > 1e-9
    }

    /// How many of the current nodes a cut would keep after the prepared replacement.
    ///
    /// A form change replaces the filter node under a new key, so the other eight survive a
    /// cut that retains state. A cut fresh or a fade starts every node fresh.
    #[must_use]
    pub fn prepared_preserved_nodes(&self) -> usize {
        if self.transition == GraphTransition::CutRetain {
            self.graph.nodes.len().saturating_sub(1)
        } else {
            0
        }
    }

    /// Publish the prepared filter replacement to the running stream.
    ///
    /// The new plan gives the filter a fresh stable key and starts that node from the form the
    /// page prepared; the other nodes keep their keys. The publication is control-side. The
    /// plan is built here, off the audio thread, and the returned failure is shown on the card.
    ///
    /// # Errors
    ///
    /// Returns a message when no stream is open, the plan cannot be built, or the adapter
    /// refuses the publication. A refused plan is dropped on this control thread.
    pub fn apply_prepared_graph(&mut self) -> Result<(), String> {
        let Some(handle) = self.handle.clone() else {
            return Err("there is no open output to receive the graph".to_owned());
        };
        if !self.prepared_changed() {
            return Ok(());
        }
        let Some(node) = self.filter_key.get().checked_add(1) else {
            return Err("the filter's stable key ran out of counter space".to_owned());
        };
        let settings = FilterSettings {
            node: NodeKey::new(node),
            filter_type: self.filter_type,
            form: self.prepared_filter_form,
            cutoff: self.filter_cutoff_hz,
            q: self.filter_q,
        };
        let plan = match test_signal_plan(self.sample_rate, settings) {
            Ok(plan) => plan,
            Err(error) => {
                self.prepared_error = Some(error.clone());
                return Err(error);
            }
        };
        let graph = GraphSummary::of_plan(&plan);
        let options = self.transition.options(self.sample_rate);
        match handle.install_plan(plan, options) {
            Ok(()) => {
                self.filter_key = NodeKey::new(node);
                self.filter_form = self.prepared_filter_form;
                self.graph = graph;
                self.prepared_error = None;
                self.push_parameters();
                Ok(())
            }
            Err((plan, error)) => {
                drop(plan);
                let message = error.to_string();
                self.prepared_error = Some(message.clone());
                Err(message)
            }
        }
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
        self.send_parameter(self.filter_key, FILTER_TYPE, self.filter_type);
        self.send_parameter(self.filter_key, CUTOFF, self.filter_cutoff_hz);
        self.send_parameter(self.filter_key, Q, self.filter_q);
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
    use vn_audio::{InputBlock, OutputBlock, ScheduledEvent, StateTransfer, Transition};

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
        assert_eq!(audio.prepared_filter_form, audio.filter_form);
        assert_eq!(audio.filter_key, FILTER_KEY);
    }

    #[test]
    fn the_reference_graph_reports_nine_nodes_and_a_timing_summary() {
        let audio = AudioUi::default();
        assert_eq!(audio.graph.nodes.len(), 9);
        assert_eq!(audio.graph.latency_frames, 0);
        assert_eq!(audio.graph.tail, Tail::Unbounded);
        let filter = audio.graph.node(FILTER_KEY).expect("the filter node");
        assert_eq!(filter.key, FILTER_KEY);
        assert_eq!(filter.latency_frames, 0);
        assert_eq!(filter.tail, Tail::Unbounded);
    }

    #[test]
    fn the_prepared_graph_replaces_the_filter_and_reports_the_transition() {
        let mut audio = AudioUi::default();
        assert!(!audio.prepared_changed());
        audio.prepared_filter_form = if audio.filter_form == 0.0 { 1.0 } else { 0.0 };
        assert!(audio.prepared_changed());
        audio.transition = GraphTransition::CutRetain;
        assert_eq!(audio.prepared_preserved_nodes(), 8);
        audio.transition = GraphTransition::CutFresh;
        assert_eq!(audio.prepared_preserved_nodes(), 0);
        audio.transition = GraphTransition::Fade;
        assert_eq!(audio.prepared_preserved_nodes(), 0);
        assert!(audio.apply_prepared_graph().is_err());

        let replacement = test_signal_plan(
            48_000,
            FilterSettings {
                node: NodeKey::new(10),
                form: 1.0,
                ..FilterSettings::default()
            },
        )
        .expect("the replacement plan");
        assert_eq!(replacement.node_count(), 9);
        assert!(replacement.node_id(FILTER_KEY).is_none());
        assert_eq!(replacement.node_id(NodeKey::new(10)).map(NodeId::get), Some(8));
        let summary = GraphSummary::of_plan(&replacement);
        assert_eq!(summary.nodes.len(), 9);
        assert!(summary.node(NodeKey::new(10)).is_some());
    }

    fn sine(rate: u32, window: usize, bin: usize, amplitude: f64) -> Vec<f64> {
        let frequency = bin as f64 * f64::from(rate) / window as f64;
        (0..window)
            .map(|index| {
                amplitude * (std::f64::consts::TAU * frequency * index as f64 / f64::from(rate)).sin()
            })
            .collect()
    }

    #[test]
    fn the_spectrum_channel_selector_switches_between_left_and_right() {
        let mut audio = AudioUi::default();
        let mut left = SpectrumAnalyzer::new(48_000, 1_024).unwrap();
        let mut right = SpectrumAnalyzer::new(48_000, 1_024).unwrap();
        left.push(&sine(48_000, 1_024, 20, 0.5));
        right.push(&sine(48_000, 1_024, 40, 0.5));
        audio.analyzers = vec![left, right];
        assert_eq!(audio.spectrum_channels(), 2);

        audio.spectrum_channel = SpectrumChannel::Left;
        assert_eq!(audio.spectrum_peak().unwrap().bin, 20);
        audio.spectrum_channel = SpectrumChannel::Right;
        assert_eq!(audio.spectrum_peak().unwrap().bin, 40);
    }

    #[test]
    fn the_analysis_controls_start_at_a_known_window_and_no_smoothing() {
        let audio = AudioUi::default();
        assert_eq!(audio.spectrum_channel, SpectrumChannel::Left);
        assert_eq!(audio.spectrum_window_frames, DEFAULT_WINDOW_FRAMES);
        assert_eq!(audio.spectrum_smoothing_percent, 0);
        assert!(SPECTRUM_WINDOWS.contains(&audio.spectrum_window_frames));
        assert!(SPECTRUM_SMOOTHING.contains(&audio.spectrum_smoothing_percent));
    }

    #[test]
    fn the_transition_choice_maps_to_the_install_options() {
        let fade = GraphTransition::Fade.options(48_000);
        assert_eq!(fade.transition, Transition::Fade { frames: 960 });
        assert_eq!(fade.state, StateTransfer::Fresh);
        let cut = GraphTransition::CutRetain.options(48_000);
        assert_eq!(cut.transition, Transition::Cut);
        assert_eq!(cut.state, StateTransfer::Retain);
        let fresh = GraphTransition::CutFresh.options(48_000);
        assert_eq!(fresh.state, StateTransfer::Fresh);
    }
}
