//! Runtime state and the control-side lifecycle: the UI state struct, the stream/graph
//! handshake, the spectrum and meter pumps, parameter publication and patch/route application.

use std::time::Instant;

use vn_audio::{
    ARP_AFTERTOUCH, ARP_ENABLED, ARP_GATE_PERCENT, ARP_LFO_RETRIGGER, ARP_MOD_WHEEL, ARP_MODE, ARP_OCTAVES,
    ARP_PATTERN, ARP_PITCH_BEND, ARP_PITCH_WHEEL, ARP_POLYPHONY, ARP_PORTAMENTO_MS, ARP_PORTAMENTO_TYPE,
    ARP_RATE_HZ, ARP_RETRIGGER, ARP_STEP_RETRIGGER, ARP_TIMBRE, ARP_VELOCITY_TRACK, ATTACK, ArpReadback,
    CURVE, CUTOFF, ChannelStrip, DECAY, DELAY, DELAY_ENABLED, DELAY_FEEDBACK, DELAY_MIX, DELAY_TIME_MS,
    DISTORTION_DRIVE, DISTORTION_ENABLED, DISTORTION_MIX, DISTORTION_TYPE, DcBlocker, ENABLED, Envelope,
    FILTER_BLEND, FILTER_DRIVE, FILTER_ENV_DEPTH, FILTER_FORM, FILTER_KEYTRACK, FILTER_SHELF_GAIN,
    FILTER_TYPE, FORMANT_BAND_COUNT, FORMANT_BAND_LEVEL, FORMANT_BAND_RESONANCE, FORMANT_BAND_TUNE,
    FORMANT_ENABLED, FORMANT_X, FORMANT_Y, FREQUENCY, Filter, GAIN_DB, GATE, HOLD, InstallOptions, LFO_DEPTH,
    LFO_PHASE, LFO_RATE, LFO_WAVEFORM, MASTER_GAIN_DB, MODULATION_SOURCE_AMPLITUDE_ENVELOPE,
    MODULATION_SOURCE_FILTER_ENVELOPE, MODULATION_SOURCE_MODULATION_ENVELOPE, MODULATION_SOURCE_POLY_LFO,
    MidiParser, Mixer, ModulationTarget, ModulationTargetKind, NUM_STEPS as STEP_NUM_STEPS, NodeKey,
    OSC_B_DETUNE, OSC_B_HARMONIZE, OSC_B_LEVEL, OSC_B_RATIO, OSC_B_SPREAD, OSC_B_TRANSPOSE, OSC_B_TUNE,
    OSC_B_UNISON, OSC_B_WAVEFORM, OSC_DETUNE, OSC_FEEDBACK, OSC_FEEDBACK_TRANSPOSE, OSC_FEEDBACK_TUNE,
    OSC_FM_AMOUNT, OSC_HARMONIZE, OSC_LEVEL, OSC_NOISE_LEVEL, OSC_PORTAMENTO_MS, OSC_PULSE_WIDTH,
    OSC_SATURATION, OSC_SPREAD, OSC_SUB_LEVEL, OSC_SUB_OCTAVE, OSC_SUB_SHUFFLE, OSC_SUB_WAVEFORM, OSC_SYNC,
    OSC_TRANSPOSE, OSC_TUNE, OSC_UNISON, OSC_WAVEFORM, PAN, PATTERN_BPM, PERFORMANCE_MOD_WHEEL,
    PERFORMANCE_PITCH_WHEEL, ParameterId, ParameterTarget, Q, RELEASE, REVERB_DAMPING, REVERB_ENABLED,
    REVERB_FEEDBACK, REVERB_MIX, STEP_PARAMETERS, STEP_SMOOTHING_MS, STEPS_PER_BEAT, STUTTER_ENABLED,
    STUTTER_RATE, STUTTER_RESAMPLE_RATE, STUTTER_SOFTNESS, SUSTAIN, Signal, VoiceMode, WAVEFORM,
};
use vn_audio_analysis::{DEFAULT_WINDOW_FRAMES, SpectrumAnalyzer, SpectrumPeak};
use vn_audio_io::{OutputDevice, OutputHandle, OutputTapHandle};

use super::model::*;
use super::render::*;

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
    /// Whether the page has made its one automatic attempt to open the default output.
    pub auto_open_attempted: bool,
    /// The requested sample rate.
    pub sample_rate: u32,
    /// The requested fixed buffer, or the host's default.
    pub buffer_frames: Option<u32>,
    /// Whether the live Synth readbacks and meters animate; off keeps the last drawn frame.
    pub animate_graphics: bool,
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
    /// The filter input drive in percent.
    pub filter_drive: f64,
    /// The per-voice filter keyboard tracking in percent.
    pub filter_keytrack: f64,
    /// The pass blend for the blended filter responses.
    pub filter_blend: f64,
    /// The shelf gain in decibels for the shelf filter responses.
    pub filter_shelf_gain: f64,
    /// The filter-envelope depth in semitones.
    pub filter_env_depth: f64,
    /// The filter response the power toggle restores when it turns the filter back on.
    pub filter_power_previous: f64,
    /// Whether the page's explicit signal control is sounding. The stream can be open while
    /// this is false; then both voice gates are closed.
    pub signal_on: bool,
    /// The live stream handle; `None` while stopped.
    pub handle: Option<OutputHandle>,
    /// The Synth surface's controls, allocator and active graph addresses.
    pub synth: SynthUi,
    /// Which Synth surface is showing: the Helm board or a secondary view.
    pub synth_view: SynthView,
    /// The Audio page's presentation skin.
    pub synth_skin: SynthSkin,
    /// Whether the Synth focus mode hides the shell rail and top bar.
    pub synth_focus_mode: bool,
    /// Which prepared graph the running stream carries; `None` while stopped.
    pub active_graph: Option<ActiveGraph>,
    /// The last control-side refusal while preparing or installing the Synth graph.
    pub synth_error: Option<String>,
    /// The name the Synth page saves a patch under.
    pub patch_name: String,
    /// The author saved with the current patch, editable in the patch browser.
    pub patch_author: String,
    /// The licence saved with the current patch, editable in the patch browser.
    pub patch_license: String,
    /// The folder saved with the current patch, editable in the patch browser.
    pub patch_folder: String,
    /// The patch names found in the bank.
    pub patch_names: Vec<String>,
    /// The patch catalogue with its bank membership.
    pub patch_entries: Vec<PatchEntry>,
    /// The bank selected in the patch browser.
    pub patch_bank: PatchBank,
    /// The folders selected in the patch browser; empty selects every folder in the bank.
    pub patch_folders: Vec<String>,
    /// The text filtering the patch-browser list.
    pub patch_search: String,
    /// The last patch save/load message.
    pub patch_notice: Option<String>,
    /// Whether the Synth page's patch browser popup is open.
    pub patch_browser_open: bool,
    /// Whether the Synth page's Info panel is open.
    pub info_open: bool,
    /// Raw bytes typed into the page's MIDI/MPE field.
    pub midi_hex: String,
    /// The last MIDI/MPE message.
    pub midi_notice: Option<String>,
    /// The MIDI input ports the worker last listed.
    pub midi_devices: Vec<String>,
    /// The MIDI input names the user selected; several may be active together.
    pub midi_selected: Vec<String>,
    /// The open MIDI input names, when connections are open.
    pub midi_connected: Vec<String>,
    /// The control waiting for the next MIDI controller while learn is armed.
    pub midi_learn_target: Option<ModulationTarget>,
    /// The session's learned controller-to-control assignments.
    pub midi_learn_bindings: Vec<MidiLearnBinding>,
    /// The open Helm patch or bank file modal.
    pub helm_io: Option<HelmIo>,
    /// The folder new Helm file paths start in, filled from the suite's Downloads view.
    pub helm_io_dir: String,
    /// Whether the page has asked the worker for the port list.
    pub midi_devices_requested: bool,
    /// The running MIDI byte parser.
    pub(crate) midi_parser: MidiParser,
    /// The note each MIDI channel currently holds, for MPE per-note expression.
    pub(crate) midi_channel_notes: [Option<u8>; 16],
    /// The latest pitch bend on each MIDI channel, normalized to `-1..=1`.
    pub(crate) midi_channel_bend: [f64; 16],
    /// The latest mod wheel on each MIDI channel, normalized to `0..=1`.
    pub(crate) midi_channel_mod_wheel: [f64; 16],
    /// The latest channel pressure on each MIDI channel.
    pub(crate) midi_channel_pressure: [f64; 16],
    /// The latest MPE timbre (CC 74) on each MIDI channel.
    pub(crate) midi_channel_timbre: [f64; 16],
    /// How many member channels the lower MPE zone owns; zero disables the zone.
    pub mpe_lower_members: u8,
    /// How many member channels the upper MPE zone owns; zero disables the zone.
    pub mpe_upper_members: u8,
    /// Every complete MIDI message routed since the page opened, including the hex field.
    pub midi_messages: u64,
    /// The selected Audio-page tab.
    pub tab: AudioTab,
    /// The displayed analysis channel.
    pub spectrum_channel: SpectrumChannel,
    /// The analysis window length, in frames.
    pub spectrum_window_frames: usize,
    /// The per-window smoothing percentage; zero is no smoothing.
    pub spectrum_smoothing_percent: usize,
    pub(crate) tap: Option<OutputTapHandle>,
    pub(crate) analyzers: Vec<SpectrumAnalyzer>,
    pub(crate) tap_buffers: Vec<Vec<f64>>,
    pub(crate) scope: Vec<f64>,
    pub(crate) hold_left: f64,
    pub(crate) hold_right: f64,
    pub(crate) clip_mark: u64,
    pub(crate) clip_latched: bool,
    pub(crate) meter_updated: Option<Instant>,
}

impl Default for AudioUi {
    fn default() -> Self {
        let filter_form = default_of(Filter::PARAMETERS, FILTER_FORM);
        let graph = test_signal_plan(48_000, FilterSettings::default())
            .map(|plan| GraphSummary::of_plan(&plan))
            .unwrap_or_default();
        let synth = SynthUi {
            layout: synth_layout(48_000).ok(),
            ..SynthUi::default()
        };
        Self {
            devices: Vec::new(),
            device: None,
            devices_requested: false,
            refreshing: false,
            starting: false,
            auto_open_attempted: false,
            sample_rate: 48_000,
            buffer_frames: None,
            animate_graphics: true,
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
            filter_drive: default_of(Filter::PARAMETERS, FILTER_DRIVE),
            filter_keytrack: default_of(Filter::PARAMETERS, FILTER_KEYTRACK),
            filter_blend: default_of(Filter::PARAMETERS, FILTER_BLEND),
            filter_shelf_gain: default_of(Filter::PARAMETERS, FILTER_SHELF_GAIN),
            filter_env_depth: default_of(Filter::PARAMETERS, FILTER_ENV_DEPTH),
            filter_power_previous: default_of(Filter::PARAMETERS, FILTER_TYPE),
            signal_on: false,
            handle: None,
            synth,
            synth_view: SynthView::Board,
            synth_skin: SynthSkin::VnCore,
            synth_focus_mode: false,
            active_graph: None,
            synth_error: None,
            patch_name: "Init".to_owned(),
            patch_author: String::new(),
            patch_license: String::new(),
            patch_folder: String::new(),
            patch_names: Vec::new(),
            patch_entries: Vec::new(),
            patch_bank: PatchBank::Factory,
            patch_folders: Vec::new(),
            patch_search: String::new(),
            patch_notice: None,
            patch_browser_open: false,
            info_open: false,
            midi_hex: String::new(),
            midi_notice: None,
            midi_devices: Vec::new(),
            midi_selected: Vec::new(),
            midi_connected: Vec::new(),
            midi_learn_target: None,
            midi_learn_bindings: Vec::new(),
            helm_io: None,
            helm_io_dir: String::new(),
            midi_devices_requested: false,
            midi_parser: MidiParser::new(),
            midi_channel_notes: [None; 16],
            midi_channel_bend: [0.0; 16],
            midi_channel_mod_wheel: [0.0; 16],
            midi_channel_pressure: [0.0; 16],
            midi_channel_timbre: [0.0; 16],
            mpe_lower_members: 0,
            mpe_upper_members: 0,
            midi_messages: 0,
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

pub(crate) fn emit_envelope_controls(
    emit: &mut impl FnMut(NodeKey, ParameterId, f64),
    node: NodeKey,
    controls: &EnvelopeControls,
) {
    emit(node, ATTACK, controls.attack_ms);
    emit(node, DECAY, controls.decay_ms);
    emit(node, SUSTAIN, controls.sustain_percent);
    emit(node, RELEASE, controls.release_ms);
    emit(node, DELAY, controls.delay_ms);
    emit(node, HOLD, controls.hold_ms);
    emit(node, CURVE, controls.curve_percent);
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

    /// Whether the live Synth meters and readbacks should animate this frame.
    ///
    /// A stream that is open still runs when this is false; the page simply keeps its last
    /// drawn trace and the shell returns to its quiet repaint cadence.
    #[must_use]
    pub fn wants_animation(&self) -> bool {
        self.is_active() && self.animate_graphics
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
            self.synth.allocator.reset();
            self.synth.pressed.fill(false);
            self.synth.sustain = false;
            self.synth.modulation = None;
            self.synth.voice_trace = None;
            self.synth.step_position = None;
            self.synth.arp_readback = None;
        }
        if let Some(graph) = graph {
            self.graph = graph;
        }
        self.hold_left = 0.0;
        self.hold_right = 0.0;
        self.clip_mark = 0;
        self.clip_latched = false;
        self.meter_updated = None;
        self.active_graph = handle.as_ref().map(|_| ActiveGraph::Signal);
        self.handle = handle;
        self.tap = tap;
        self.reset_spectrum();
        self.push_parameters();
        self.ensure_graph_for_tab();
    }

    /// Move the Audio page to one of its views and install that view's prepared graph.
    ///
    /// The test bench and the analysis view are reachable from the Info panel; moving back to
    /// Synth reinstalls the Helm-shaped graph before the page draws its controls.
    pub fn set_tab(&mut self, tab: AudioTab) {
        if self.tab == tab {
            return;
        }
        self.tab = tab;
        self.ensure_graph_for_tab();
        self.push_parameters();
    }

    pub(crate) fn ensure_graph_for_tab(&mut self) {
        let wanted = match self.tab {
            AudioTab::Synth => Some(ActiveGraph::Synth),
            AudioTab::Signal => Some(ActiveGraph::Signal),
            AudioTab::Analysis => None,
        };
        let Some(wanted) = wanted else {
            return;
        };
        if self.handle.is_none() || self.active_graph == Some(wanted) {
            return;
        }
        let result = match wanted {
            ActiveGraph::Signal => self.install_signal_graph(),
            ActiveGraph::Synth => self.install_synth_graph(),
        };
        if let Err(error) = result {
            self.synth_error = Some(error);
        }
    }

    pub(crate) fn reset_synth_runtime(&mut self) {
        self.synth.allocator.reset();
        self.synth.pressed.fill(false);
        self.synth.sustain = false;
        self.synth.last_note = None;
        self.synth.arp_readback = None;
        self.midi_channel_notes = [None; 16];
        self.signal_on = false;
    }

    pub(crate) fn install_synth_graph(&mut self) -> Result<(), String> {
        let Some(handle) = self.handle.clone() else {
            return Err("there is no open output to receive the synth graph".to_owned());
        };
        let sample_rate = handle.info().sample_rate;
        let routes = self
            .synth
            .routes
            .iter()
            .map(SynthRoute::engine_route)
            .collect::<Result<Vec<_>, _>>()?;
        let graph = synth_graph_with_routes(sample_rate, &routes)?;
        let summary = GraphSummary::of_plan(&graph.plan);
        let layout = graph.atlas.clone();
        let modulation = graph.modulation.clone();
        let voice_trace = graph.voice_trace.clone();
        let step_position = graph.step_position.clone();
        let arpeggiator = graph.arpeggiator.clone();
        match handle.install_plan(graph.plan, InstallOptions::cut_fresh()) {
            Ok(()) => {
                self.active_graph = Some(ActiveGraph::Synth);
                self.graph = summary;
                self.synth.layout = Some(layout);
                self.synth.modulation = modulation;
                self.synth.voice_trace = voice_trace;
                self.synth.step_position = step_position;
                self.reset_synth_runtime();
                self.synth.arp_readback = arpeggiator;
                self.synth_error = None;
                self.push_parameters();
                Ok(())
            }
            Err((plan, error)) => {
                drop(plan);
                Err(error.to_string())
            }
        }
    }

    pub(crate) fn install_signal_graph(&mut self) -> Result<(), String> {
        let Some(handle) = self.handle.clone() else {
            return Err("there is no open output to receive the signal graph".to_owned());
        };
        let sample_rate = handle.info().sample_rate;
        let settings = FilterSettings {
            node: self.filter_key,
            filter_type: self.filter_type,
            form: self.filter_form,
            cutoff: self.filter_cutoff_hz,
            q: self.filter_q,
            blend: self.filter_blend,
            shelf_gain: self.filter_shelf_gain,
        };
        let plan = test_signal_plan(sample_rate, settings)?;
        let summary = GraphSummary::of_plan(&plan);
        match handle.install_plan(plan, InstallOptions::cut_fresh()) {
            Ok(()) => {
                self.active_graph = Some(ActiveGraph::Signal);
                self.graph = summary;
                self.synth.layout = None;
                self.synth.modulation = None;
                self.synth.voice_trace = None;
                self.synth.step_position = None;
                self.synth.arp_readback = None;
                self.synth.allocator.reset();
                self.synth.pressed.fill(false);
                self.synth.sustain = false;
                self.synth.last_note = None;
                self.midi_channel_notes = [None; 16];
                self.signal_on = false;
                self.synth_error = None;
                self.push_parameters();
                Ok(())
            }
            Err((plan, error)) => {
                drop(plan);
                Err(error.to_string())
            }
        }
    }

    pub(crate) fn selected_analyzer(&self) -> Option<&SpectrumAnalyzer> {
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

    pub(crate) fn reset_spectrum(&mut self) {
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
        self.signal_on = on && self.handle.is_some() && self.active_graph == Some(ActiveGraph::Signal);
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
        if self.active_graph != Some(ActiveGraph::Signal) {
            return Err(
                "the prepared filter applies to the Signal graph; open Signal & mixer first".to_owned(),
            );
        }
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
            blend: self.filter_blend,
            shelf_gain: self.filter_shelf_gain,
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

    /// Whether the polyphonic Synth graph is the active prepared graph.
    #[must_use]
    pub fn synth_active(&self) -> bool {
        self.active_graph == Some(ActiveGraph::Synth) && self.handle.is_some()
    }

    /// How many voices the allocator currently considers active.
    #[must_use]
    pub fn synth_active_voices(&self) -> usize {
        if self.synth.arp.enabled {
            return self
                .synth
                .arp_readback
                .as_ref()
                .map_or(0, ArpReadback::active_voices);
        }
        self.synth.allocator.active_voices()
    }

    /// Rebuild and install the Synth plan for a new route list.
    ///
    /// The route list is validated and prepared before the page state changes. When the Synth
    /// graph is the running graph the new plan is installed at the next block boundary with a
    /// fresh cut; otherwise the layout is updated for the next Synth start. Depths inside a row
    /// stay live parameters; this method is for a changed source/target set.
    ///
    /// # Errors
    ///
    /// Returns a route or graph refusal as a message and leaves the current routes in place.
    pub fn apply_synth_routes(&mut self, routes: Vec<SynthRoute>) -> Result<(), String> {
        let engine_routes = routes
            .iter()
            .map(SynthRoute::engine_route)
            .collect::<Result<Vec<_>, _>>()?;
        let sample_rate = self
            .handle
            .as_ref()
            .map_or(self.sample_rate, |handle| handle.info().sample_rate);
        let graph = synth_graph_with_routes(sample_rate, &engine_routes)?;
        let summary = GraphSummary::of_plan(&graph.plan);
        let layout = graph.atlas.clone();
        let modulation = graph.modulation.clone();
        let voice_trace = graph.voice_trace.clone();
        let step_position = graph.step_position.clone();
        let installing = self.active_graph == Some(ActiveGraph::Synth) && self.handle.is_some();
        if installing {
            let Some(handle) = self.handle.clone() else {
                return Err("there is no open output to receive the synth graph".to_owned());
            };
            match handle.install_plan(graph.plan, InstallOptions::cut_fresh()) {
                Ok(()) => {
                    self.active_graph = Some(ActiveGraph::Synth);
                    self.graph = summary;
                    self.reset_synth_runtime();
                }
                Err((plan, error)) => {
                    drop(plan);
                    return Err(error.to_string());
                }
            }
        } else {
            drop(graph.plan);
        }
        self.synth.routes = routes;
        self.synth.layout = Some(layout);
        self.synth.modulation = modulation;
        self.synth.voice_trace = voice_trace;
        self.synth.step_position = step_position;
        self.synth_error = None;
        self.push_parameters();
        Ok(())
    }

    /// Capture the Synth controls as a versioned patch document.
    #[must_use]
    pub fn synth_patch(&self) -> SynthPatch {
        SynthPatch {
            version: PATCH_VERSION,
            name: self.patch_name.trim().to_owned(),
            author: self.patch_author.clone(),
            license: self.patch_license.clone(),
            folder: self.patch_folder.clone(),
            voice_mode: self.synth.mode.code(),
            osc: self.synth.osc,
            envelope: self.synth.envelope,
            filter_envelope: self.synth.filter_envelope,
            mod_envelope: self.synth.mod_envelope,
            lfos: self.synth.lfos,
            routes: self.synth.routes.clone(),
            matrix_depths: default_legacy_depths(),
            effects: self.synth.effects,
            tempo_bpm: self.synth.tempo_bpm,
            step: self.synth.step,
            arp: self.synth.arp,
            polyphony: self.synth.polyphony,
            velocity_track: self.synth.velocity_track,
            portamento_type: self.synth.portamento_type,
            master_gain_db: self.master_gain_db,
            dc_enabled: self.dc_enabled,
            filter_type: self.filter_type,
            filter_form: self.filter_form,
            filter_cutoff_hz: self.filter_cutoff_hz,
            filter_q: self.filter_q,
            filter_drive: self.filter_drive,
            filter_keytrack: self.filter_keytrack,
            filter_blend: self.filter_blend,
            filter_shelf_gain: self.filter_shelf_gain,
            filter_env_depth: self.filter_env_depth,
            pitch_bend_range: self.synth.pitch_bend_range,
        }
    }

    /// Apply a patch to the page's controls and live targets.
    ///
    /// A version-2 patch is migrated first. A changed route set is prepared before the rest of
    /// the patch is applied, so a route refusal leaves the current patch untouched. A depth-only
    /// route change stays on the live parameter rail.
    ///
    /// # Errors
    ///
    /// Returns a route or graph refusal, or the newer-version sentence, as a message.
    pub fn apply_synth_patch(&mut self, patch: &SynthPatch) -> Result<(), String> {
        if patch.version > PATCH_VERSION {
            return Err(format!(
                "this patch is version {}; this build reads up to version {}",
                patch.version, PATCH_VERSION
            ));
        }
        let mut patch = patch.clone();
        patch.upgrade();
        let _ = patch.engine_routes()?;
        if !same_route_shape(&self.synth.routes, &patch.routes) {
            self.apply_synth_routes(patch.routes.clone())?;
        } else {
            if patch.routes.iter().any(|route| !route.depth.is_finite()) {
                return Err("a modulation route has a non-finite depth".to_owned());
            }
            self.synth.routes = patch.routes.clone();
        }
        if self.synth.arp.enabled != patch.arp.enabled {
            self.set_synth_arp(patch.arp.enabled);
        }
        self.set_synth_polyphony(patch.polyphony);
        self.set_synth_mode(VoiceMode::from_code(patch.voice_mode).unwrap_or(VoiceMode::Poly));
        self.synth.osc = patch.osc;
        self.synth.envelope = patch.envelope;
        self.synth.filter_envelope = patch.filter_envelope;
        self.synth.mod_envelope = patch.mod_envelope;
        self.synth.lfos = patch.lfos;
        self.synth.effects = patch.effects;
        self.synth.tempo_bpm = patch.tempo_bpm;
        self.synth.step = patch.step;
        self.synth.arp = patch.arp;
        self.synth.velocity_track = patch.velocity_track;
        self.synth.portamento_type = patch.portamento_type;
        self.master_gain_db = patch.master_gain_db;
        self.dc_enabled = patch.dc_enabled;
        self.filter_type = patch.filter_type;
        self.filter_power_previous = if patch.filter_type > 0.0 {
            patch.filter_type
        } else {
            default_of(Filter::PARAMETERS, FILTER_TYPE)
        };
        self.filter_form = patch.filter_form;
        self.filter_cutoff_hz = patch.filter_cutoff_hz;
        self.filter_q = patch.filter_q;
        self.filter_drive = patch.filter_drive;
        self.filter_keytrack = patch.filter_keytrack;
        self.filter_blend = patch.filter_blend;
        self.filter_shelf_gain = patch.filter_shelf_gain;
        self.filter_env_depth = patch.filter_env_depth;
        self.synth.pitch_bend_range = patch.pitch_bend_range;
        self.patch_name = patch.name.clone();
        self.patch_author = patch.author.clone();
        self.patch_license = patch.license.clone();
        self.patch_folder = patch.folder.clone();
        self.push_parameters();
        Ok(())
    }

    /// Replace every control with the Init patch, including its name.
    ///
    /// The mini patch browser's Init shortcut uses this rather than a file load: it is the
    /// in-memory default the app starts from, so a saved patch named "Init" cannot shadow it.
    ///
    /// # Errors
    ///
    /// Returns the same route/version error an ordinary patch apply can return.
    pub fn load_init_patch(&mut self) -> Result<(), String> {
        self.apply_synth_patch(&SynthPatch::default())
    }

    /// Turn the filter module off or restore the response it had before.
    ///
    /// The engine's response code zero is the filter's bypass, so the power toggle uses that
    /// code and remembers the last non-zero response for the next power-on. Returns whether the
    /// response changed.
    pub fn toggle_filter_power(&mut self) -> bool {
        if self.filter_type != 0.0 {
            if self.filter_type > 0.0 {
                self.filter_power_previous = self.filter_type;
            }
            self.filter_type = 0.0;
        } else {
            self.filter_type = if self.filter_power_previous > 0.0 {
                self.filter_power_previous
            } else {
                default_of(Filter::PARAMETERS, FILTER_TYPE)
            };
        }
        true
    }

    /// Replace the browser's patch names with a catalogue that marks each bank.
    ///
    /// The derived name list keeps the existing patch-bar count and save/delete paths reading
    /// the same ordered set the browser shows.
    pub fn set_patch_entries(&mut self, entries: Vec<PatchEntry>) {
        self.patch_names = entries.iter().map(|entry| entry.name.clone()).collect();
        self.patch_entries = entries;
    }

    /// Sample the selected voice's envelope readback for the control-side trace.
    ///
    /// The page calls this once per frame. The trace is block-rate, bounded and read with
    /// atomics; a closed stream pushes zero so an old trace decays away.
    pub fn pump_synth_analysis(&mut self) {
        let voice = self.synth.selected_voice.min(SYNTH_VOICES.saturating_sub(1));
        let (amplitude, filter, modulation) = if self.synth_active() {
            self.synth
                .modulation
                .as_ref()
                .map_or((0.0, 0.0, 0.0), |readback| {
                    (
                        readback
                            .voice_value(voice, MODULATION_SOURCE_AMPLITUDE_ENVELOPE)
                            .unwrap_or(0.0),
                        readback
                            .voice_value(voice, MODULATION_SOURCE_FILTER_ENVELOPE)
                            .unwrap_or(0.0),
                        readback
                            .voice_value(voice, MODULATION_SOURCE_MODULATION_ENVELOPE)
                            .unwrap_or(0.0),
                    )
                })
        } else {
            (0.0, 0.0, 0.0)
        };
        self.synth.voice_envelopes.push(amplitude, filter, modulation);
        let lfo = if self.synth_active() {
            self.synth
                .modulation
                .as_ref()
                .and_then(|readback| readback.voice_value(voice, MODULATION_SOURCE_POLY_LFO))
                .unwrap_or(0.0)
        } else {
            0.0
        };
        self.synth.voice_lfo.push(lfo);
    }

    /// Send the current control values if a stream is running.
    pub fn push_parameters(&self) {
        match self.active_graph {
            Some(ActiveGraph::Signal) => {
                self.push_channel(SIGNAL_A_KEY, ENVELOPE_A_KEY, STRIP_A_KEY, &self.channel_a);
                self.push_channel(SIGNAL_B_KEY, ENVELOPE_B_KEY, STRIP_B_KEY, &self.channel_b);
                self.send_parameter(MIXER_KEY, MASTER_GAIN_DB, self.master_gain_db);
                self.send_parameter(DC_KEY, ENABLED, if self.dc_enabled { 1.0 } else { 0.0 });
                self.send_parameter(self.filter_key, FILTER_TYPE, self.filter_type);
                self.send_parameter(self.filter_key, CUTOFF, self.filter_cutoff_hz);
                self.send_parameter(self.filter_key, Q, self.filter_q);
                self.send_parameter(self.filter_key, FILTER_DRIVE, self.filter_drive);
                self.send_parameter(self.filter_key, FILTER_KEYTRACK, self.filter_keytrack);
                self.send_parameter(self.filter_key, FILTER_BLEND, self.filter_blend);
                self.send_parameter(self.filter_key, FILTER_SHELF_GAIN, self.filter_shelf_gain);
                self.send_parameter(self.filter_key, FILTER_ENV_DEPTH, self.filter_env_depth);
            }
            Some(ActiveGraph::Synth) => self.push_synth_parameters(),
            None => {}
        }
    }

    pub(crate) fn push_synth_parameters(&self) {
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        self.visit_synth_parameters(|node, parameter, value| {
            let _ = handle.set_parameter(node, parameter, value);
        });
    }

    /// Every Synth control as a target the engine can consume.
    ///
    /// The live stream pushes these through the output target table; an offline WAV render feeds
    /// the same list to the engine, so a saved render uses exactly the controls the page shows.
    pub(crate) fn synth_parameter_targets(&self) -> Vec<ParameterTarget> {
        let mut targets = Vec::new();
        self.visit_synth_parameters(|node, parameter, value| {
            targets.push(ParameterTarget::new(node, parameter, value));
        });
        targets
    }

    pub(crate) fn visit_synth_parameters(&self, mut emit: impl FnMut(NodeKey, ParameterId, f64)) {
        let Some(layout) = self.synth.layout.as_ref() else {
            return;
        };
        for voice in 0..layout.voice_count() {
            let Some(nodes) = layout.voice(voice) else {
                continue;
            };
            let oscillator = nodes.oscillator;
            emit(oscillator, OSC_WAVEFORM, self.synth.osc.waveform);
            emit(oscillator, OSC_UNISON, self.synth.osc.unison);
            emit(oscillator, OSC_DETUNE, self.synth.osc.detune);
            emit(oscillator, OSC_SPREAD, self.synth.osc.spread);
            emit(oscillator, OSC_SUB_LEVEL, self.synth.osc.sub_level);
            emit(oscillator, OSC_SUB_WAVEFORM, self.synth.osc.sub_waveform);
            emit(oscillator, OSC_SUB_SHUFFLE, self.synth.osc.sub_shuffle);
            emit(oscillator, OSC_SUB_OCTAVE, self.synth.osc.sub_octave);
            emit(oscillator, OSC_NOISE_LEVEL, self.synth.osc.noise_level);
            emit(oscillator, OSC_B_WAVEFORM, self.synth.osc.b_waveform);
            emit(oscillator, OSC_B_RATIO, self.synth.osc.b_ratio);
            emit(oscillator, OSC_B_LEVEL, self.synth.osc.b_level);
            emit(oscillator, OSC_B_UNISON, self.synth.osc.b_unison);
            emit(oscillator, OSC_B_DETUNE, self.synth.osc.b_detune);
            emit(oscillator, OSC_B_SPREAD, self.synth.osc.b_spread);
            emit(oscillator, OSC_TRANSPOSE, self.synth.osc.a_transpose);
            emit(oscillator, OSC_TUNE, self.synth.osc.a_tune);
            emit(
                oscillator,
                OSC_HARMONIZE,
                if self.synth.osc.a_harmonize { 1.0 } else { 0.0 },
            );
            emit(oscillator, OSC_LEVEL, self.synth.osc.level);
            emit(oscillator, OSC_B_TRANSPOSE, self.synth.osc.b_transpose);
            emit(oscillator, OSC_B_TUNE, self.synth.osc.b_tune);
            emit(
                oscillator,
                OSC_B_HARMONIZE,
                if self.synth.osc.b_harmonize { 1.0 } else { 0.0 },
            );
            emit(oscillator, OSC_FM_AMOUNT, self.synth.osc.fm_amount);
            emit(oscillator, OSC_SYNC, if self.synth.osc.sync { 1.0 } else { 0.0 });
            emit(oscillator, OSC_FEEDBACK, self.synth.osc.feedback);
            emit(
                oscillator,
                OSC_FEEDBACK_TRANSPOSE,
                self.synth.osc.feedback_transpose,
            );
            emit(oscillator, OSC_FEEDBACK_TUNE, self.synth.osc.feedback_tune);
            emit(oscillator, OSC_SATURATION, self.synth.osc.saturation);
            emit(oscillator, OSC_PULSE_WIDTH, self.synth.osc.pulse_width);
            emit(oscillator, OSC_PORTAMENTO_MS, self.synth.osc.portamento_ms);
            emit_envelope_controls(&mut emit, nodes.envelope, &self.synth.envelope);
            if let Some(filter_envelope) = nodes.filter_envelope {
                emit_envelope_controls(&mut emit, filter_envelope, &self.synth.filter_envelope);
            }
            if let Some(mod_envelope) = nodes.mod_envelope {
                emit_envelope_controls(&mut emit, mod_envelope, &self.synth.mod_envelope);
            }
            if let Some(filter) = nodes.filter {
                emit(filter, FILTER_TYPE, self.filter_type);
                emit(filter, FILTER_FORM, self.filter_form);
                emit(filter, CUTOFF, self.filter_cutoff_hz);
                emit(filter, Q, self.filter_q);
                emit(filter, FILTER_DRIVE, self.filter_drive);
                emit(filter, FILTER_KEYTRACK, self.filter_keytrack);
                emit(filter, FILTER_BLEND, self.filter_blend);
                emit(filter, FILTER_SHELF_GAIN, self.filter_shelf_gain);
                emit(filter, FILTER_ENV_DEPTH, self.filter_env_depth);
            }
            if let Some(matrix) = nodes.matrix {
                let mut row = 0_usize;
                for route in &self.synth.routes {
                    if route
                        .target_enum()
                        .is_some_and(|target| target.kind() == ModulationTargetKind::Voice)
                    {
                        emit(matrix, ParameterId::new(row as u16), route.depth);
                        row += 1;
                    }
                }
            }
        }
        if let Some(matrix) = layout.shared_matrix() {
            let mut row = 0_usize;
            for route in &self.synth.routes {
                if route
                    .target_enum()
                    .is_some_and(|target| target.kind() == ModulationTargetKind::Shared)
                {
                    emit(matrix, ParameterId::new(row as u16), route.depth);
                    row += 1;
                }
            }
        }
        if let Some(performance) = layout.shared_performance() {
            emit(performance, PERFORMANCE_MOD_WHEEL, self.synth.mod_wheel);
            emit(performance, PERFORMANCE_PITCH_WHEEL, self.synth.pitch_bend);
        }
        for (index, lfo_key) in layout.shared_lfos().iter().enumerate() {
            let Some(lfo) = self.synth.lfos.get(index) else {
                continue;
            };
            emit(*lfo_key, LFO_WAVEFORM, lfo.waveform);
            emit(*lfo_key, LFO_RATE, self.lfo_effective_rate(lfo));
            emit(*lfo_key, LFO_DEPTH, lfo.depth_percent);
            emit(*lfo_key, LFO_PHASE, lfo.phase_percent);
        }
        if let Some(poly_lfo_settings) = self.synth.lfos.get(SYNTH_SHARED_LFOS) {
            for voice in 0..layout.voice_count() {
                let Some(poly_lfo) = layout.voice(voice).and_then(|nodes| nodes.poly_lfo) else {
                    continue;
                };
                emit(poly_lfo, LFO_WAVEFORM, poly_lfo_settings.waveform);
                emit(poly_lfo, LFO_RATE, self.lfo_effective_rate(poly_lfo_settings));
                emit(poly_lfo, LFO_DEPTH, poly_lfo_settings.depth_percent);
                emit(poly_lfo, LFO_PHASE, poly_lfo_settings.phase_percent);
            }
        }
        emit(layout.mixer(), MASTER_GAIN_DB, self.master_gain_db);
        emit(layout.dc(), ENABLED, if self.dc_enabled { 1.0 } else { 0.0 });
        if let Some(step) = layout.step_sequencer() {
            let (bpm, steps_per_beat) = self.step_effective_timing();
            emit(step, PATTERN_BPM, bpm);
            emit(step, STEP_NUM_STEPS, self.synth.step.num_steps);
            emit(step, STEPS_PER_BEAT, steps_per_beat);
            emit(step, STEP_SMOOTHING_MS, self.synth.step.smoothing_ms);
            for (index, value) in self.synth.step.pattern.iter().enumerate() {
                emit(step, STEP_PARAMETERS[index], *value);
            }
        }
        if let Some(effects) = layout.effects() {
            let controls = &self.synth.effects;
            emit(
                effects.distortion,
                DISTORTION_ENABLED,
                if controls.distortion_enabled { 1.0 } else { 0.0 },
            );
            emit(effects.distortion, DISTORTION_TYPE, controls.distortion_type);
            emit(effects.distortion, DISTORTION_DRIVE, controls.distortion_drive);
            emit(effects.distortion, DISTORTION_MIX, controls.distortion_mix);
            emit(
                effects.delay,
                DELAY_ENABLED,
                if controls.delay_enabled { 1.0 } else { 0.0 },
            );
            emit(effects.delay, DELAY_TIME_MS, self.delay_effective_ms());
            emit(effects.delay, DELAY_FEEDBACK, controls.delay_feedback);
            emit(effects.delay, DELAY_MIX, controls.delay_mix);
            emit(
                effects.reverb,
                REVERB_ENABLED,
                if controls.reverb_enabled { 1.0 } else { 0.0 },
            );
            emit(effects.reverb, REVERB_DAMPING, controls.reverb_damping);
            emit(effects.reverb, REVERB_FEEDBACK, controls.reverb_feedback);
            emit(effects.reverb, REVERB_MIX, controls.reverb_mix);
            emit(
                effects.formant,
                FORMANT_ENABLED,
                if controls.formant_enabled { 1.0 } else { 0.0 },
            );
            emit(effects.formant, FORMANT_X, controls.formant_x);
            emit(effects.formant, FORMANT_Y, controls.formant_y);
            for band in 0..FORMANT_BAND_COUNT {
                emit(
                    effects.formant,
                    FORMANT_BAND_TUNE[band],
                    controls.formant_band_tune[band],
                );
                emit(
                    effects.formant,
                    FORMANT_BAND_RESONANCE[band],
                    controls.formant_band_resonance[band],
                );
                emit(
                    effects.formant,
                    FORMANT_BAND_LEVEL[band],
                    controls.formant_band_level[band],
                );
            }
            emit(
                effects.stutter,
                STUTTER_ENABLED,
                if controls.stutter_enabled { 1.0 } else { 0.0 },
            );
            emit(effects.stutter, STUTTER_RATE, self.stutter_effective_hz());
            emit(
                effects.stutter,
                STUTTER_RESAMPLE_RATE,
                self.stutter_resample_effective_hz(),
            );
            emit(effects.stutter, STUTTER_SOFTNESS, controls.stutter_softness);
        }
        if let Some(arp) = layout.arpeggiator() {
            emit(arp, ARP_ENABLED, if self.synth.arp.enabled { 1.0 } else { 0.0 });
            emit(arp, ARP_RATE_HZ, self.arp_effective_hz());
            emit(arp, ARP_PATTERN, self.synth.arp.pattern);
            emit(arp, ARP_OCTAVES, self.synth.arp.octaves);
            emit(arp, ARP_GATE_PERCENT, self.synth.arp.gate_percent);
            emit(arp, ARP_RETRIGGER, self.synth.arp.retrigger);
            emit(arp, ARP_MODE, self.synth.mode.code());
            emit(arp, ARP_POLYPHONY, self.synth.polyphony);
            emit(arp, ARP_VELOCITY_TRACK, self.synth.velocity_track);
            emit(arp, ARP_PORTAMENTO_TYPE, self.synth.portamento_type);
            emit(arp, ARP_PORTAMENTO_MS, self.synth.osc.portamento_ms);
            emit(arp, ARP_AFTERTOUCH, self.synth.aftertouch);
            emit(
                arp,
                ARP_PITCH_BEND,
                self.synth.pitch_bend * self.synth.pitch_bend_range,
            );
            emit(arp, ARP_PITCH_WHEEL, self.synth.pitch_bend);
            emit(arp, ARP_MOD_WHEEL, self.synth.mod_wheel);
            emit(arp, ARP_TIMBRE, self.synth.timbre);
            for (index, parameter) in ARP_LFO_RETRIGGER.iter().enumerate() {
                let value = self.synth.lfos.get(index).map_or(0.0, |lfo| lfo.retrigger);
                emit(arp, *parameter, value);
            }
            emit(arp, ARP_STEP_RETRIGGER, self.synth.step.retrigger);
        }
    }

    pub(crate) fn push_channel(
        &self,
        signal: NodeKey,
        envelope: NodeKey,
        strip: NodeKey,
        channel: &ChannelUi,
    ) {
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
