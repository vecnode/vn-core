//! The worker's audio and MIDI side: opening and closing the output, listing and opening
//! MIDI inputs, polling/reconciling them and writing the audio side's WAV files.

use std::sync::mpsc;

use crate::domain::state::Tone;
#[cfg(feature = "audio")]
use midir::{Ignore, MidiInput, MidiInputConnection};
#[cfg(feature = "audio")]
use vn_audio_io::Output;
use vn_core::output::LogEntry;

use super::*;

impl State {
    #[cfg(feature = "audio")]
    pub(crate) fn refresh_audio_devices(&self) {
        let devices = match vn_audio_io::output_devices() {
            Ok(devices) => devices,
            Err(error) => {
                self.notice(format!("Could not list the audio devices: {error}"), Tone::Danger);
                Vec::new()
            }
        };
        let _ = self.events.send(Event::AudioDevices(devices));
    }

    #[cfg(feature = "audio")]
    pub(crate) fn refresh_midi_devices(&mut self) {
        match list_midi_ports() {
            Ok(devices) => {
                self.midi_devices = devices.clone();
                let _ = self.events.send(Event::AudioMidiDevices(devices));
                self.reconcile_midi();
            }
            Err(error) => {
                self.notice(format!("Could not list MIDI inputs: {error}"), Tone::Warn);
                self.midi_devices.clear();
                let _ = self.events.send(Event::AudioMidiDevices(Vec::new()));
            }
        }
    }

    #[cfg(feature = "audio")]
    pub(crate) fn start_midi(&mut self, ports: Vec<String>) {
        let mut wanted = Vec::new();
        for name in ports {
            let name = name.trim().to_owned();
            if !name.is_empty() && !wanted.contains(&name) {
                wanted.push(name);
            }
        }
        self.midi_wanted = wanted;
        self.midi.clear();
        self.reconcile_midi();
    }

    #[cfg(feature = "audio")]
    pub(crate) fn stop_midi(&mut self) {
        self.midi.clear();
        self.midi_wanted.clear();
        self.publish_midi_status(Vec::new(), None);
    }

    /// Refresh the available inputs and re-open any selected input that came back.
    #[cfg(feature = "audio")]
    pub(crate) fn poll_midi(&mut self) {
        if let Ok(devices) = list_midi_ports()
            && devices != self.midi_devices
        {
            self.midi_devices = devices.clone();
            let _ = self.events.send(Event::AudioMidiDevices(devices));
        }
        if !self.midi_wanted.is_empty() || !self.midi.is_empty() {
            self.reconcile_midi();
        }
    }

    /// Match the open connections to the selected names and the currently listed ports.
    ///
    /// A missing selected input is not an error: it stays in the wanted list so the next
    /// reconciliation after a hot-plug opens it without any user action. An open refusal is
    /// reported once, then retried on later ticks.
    #[cfg(feature = "audio")]
    pub(crate) fn reconcile_midi(&mut self) {
        let ports = match list_midi_ports() {
            Ok(ports) => ports,
            Err(error) => {
                self.publish_midi_status(self.midi_connected_names(), Some(error));
                return;
            }
        };
        self.midi
            .retain(|(name, _)| self.midi_wanted.contains(name) && ports.contains(name));
        let mut error = None;
        for name in self.midi_wanted.clone() {
            if self.midi.iter().any(|(open, _)| open == &name) || !ports.contains(&name) {
                continue;
            }
            match open_midi_port(self.events.clone(), &name) {
                Ok(connection) => self.midi.push((name, connection)),
                Err(refusal) => error = Some(refusal),
            }
        }
        self.publish_midi_status(self.midi_connected_names(), error);
    }

    #[cfg(feature = "audio")]
    pub(crate) fn midi_connected_names(&self) -> Vec<String> {
        self.midi.iter().map(|(name, _)| name.clone()).collect()
    }

    /// Send the connection answer only when the open set or the error changed.
    #[cfg(feature = "audio")]
    pub(crate) fn publish_midi_status(&mut self, connected: Vec<String>, error: Option<String>) {
        if connected != self.midi_last_connected || error != self.midi_last_error {
            self.midi_last_connected = connected.clone();
            self.midi_last_error = error.clone();
            let _ = self.events.send(Event::AudioMidiStatus { connected, error });
        }
    }

    #[cfg(feature = "audio")]
    pub(crate) fn stop_audio(&mut self) {
        self.audio = None;
        let _ = self.events.send(Event::AudioReady(None));
    }

    #[cfg(feature = "audio")]
    pub(crate) fn start_audio(
        &mut self,
        device: Option<String>,
        sample_rate: u32,
        buffer_frames: Option<u32>,
    ) {
        // A start replaces the old stream. Dropping it stops the device callback before the
        // new engine is even built, so two streams never hold the device at once.
        self.audio = None;
        let _ = self.events.send(Event::AudioReady(None));
        let engine = match crate::audio::test_signal_engine(sample_rate) {
            Ok(engine) => engine,
            Err(error) => {
                self.notice(format!("Could not build the audio engine: {error}"), Tone::Danger);
                return;
            }
        };
        let request = vn_audio_io::Request {
            device: device.into(),
            sample_rate,
            buffer_frames,
        };
        let graph = crate::audio::GraphSummary::of_engine(&engine);
        match Output::start_with_tap(request, engine, Some(crate::audio::SPECTRUM_TAP_FRAMES)) {
            Ok((output, tap)) => {
                let handle = output.handle();
                let info = handle.info().clone();
                let tap_attached = tap.is_some();
                self.audio = Some(output);
                let _ = self.events.send(Event::AudioReady(Some(crate::audio::AudioReady {
                    handle,
                    graph,
                    tap,
                })));
                self.line(LogEntry::Info(format!(
                    "[AUDIO] {} · {} Hz · {} channel(s) · {} · analysis {}",
                    info.device,
                    info.sample_rate,
                    info.channels,
                    info.sample_format,
                    if tap_attached { "on" } else { "no tap" }
                )));
            }
            Err(error) => {
                self.notice(format!("Could not start the audio: {error}"), Tone::Danger);
            }
        }
    }

    #[cfg(feature = "audio")]
    pub(crate) fn save_test_tone_wav(&self, requested: &str) {
        match crate::audio::render_test_tone_wav() {
            Ok(bytes) => self.write_wav(requested, &bytes),
            Err(error) => self.notice(format!("The test tone was not rendered: {error}"), Tone::Danger),
        }
    }

    #[cfg(feature = "audio")]
    pub(crate) fn save_patch_wav(&self, requested: &str, patch_json: &str) {
        let patch = match serde_json::from_str::<crate::audio::SynthPatch>(patch_json) {
            Ok(patch) => patch,
            Err(error) => {
                self.notice(
                    format!("The patch document was not readable: {error}"),
                    Tone::Danger,
                );
                return;
            }
        };
        match crate::audio::render_patch_wav(&patch) {
            Ok(bytes) => self.write_wav(requested, &bytes),
            Err(error) => self.notice(format!("The patch was not rendered: {error}"), Tone::Danger),
        }
    }

    #[cfg(feature = "audio")]
    pub(crate) fn write_wav(&self, requested: &str, bytes: &[u8]) {
        let relative = std::path::Path::new(requested);
        let path = if relative.is_absolute() {
            relative.to_path_buf()
        } else {
            self.paths.home.join(relative)
        };
        if let Some(parent) = path.parent()
            && let Err(error) = std::fs::create_dir_all(parent)
        {
            self.notice(
                format!("Could not create {}: {error}", parent.display()),
                Tone::Danger,
            );
            return;
        }
        match std::fs::write(&path, bytes) {
            Ok(()) => {
                self.line(LogEntry::Info(format!("[AUDIO] saved WAV {}", path.display())));
                self.notice(format!("Saved WAV: {}.", path.display()), Tone::Ok);
            }
            Err(error) => self.notice(
                format!("Could not write {}: {error}", path.display()),
                Tone::Danger,
            ),
        }
    }
}

/// The input ports the machine currently lists.
#[cfg(feature = "audio")]
pub(crate) fn list_midi_ports() -> Result<Vec<String>, String> {
    let input = MidiInput::new("vn-core-demo MIDI input")
        .map_err(|error| format!("could not open MIDI support: {error}"))?;
    let mut names = Vec::new();
    for port in input.ports() {
        match input.port_name(&port) {
            Ok(name) => names.push(name),
            Err(error) => names.push(format!("unreadable MIDI port: {error}")),
        }
    }
    Ok(names)
}

/// Open one named port; each port owns its connection so several can stay active together.
#[cfg(feature = "audio")]
pub(crate) fn open_midi_port(
    events: mpsc::Sender<Event>,
    name: &str,
) -> Result<MidiInputConnection<()>, String> {
    let mut input = MidiInput::new("vn-core-demo MIDI input")
        .map_err(|error| format!("could not open MIDI support: {error}"))?;
    input.ignore(Ignore::None);
    let port = input
        .ports()
        .into_iter()
        .find(|port| input.port_name(port).is_ok_and(|candidate| candidate == name))
        .ok_or_else(|| format!("MIDI input {name:?} is no longer available"))?;
    let sender = events.clone();
    input
        .connect(
            &port,
            "vn-core-demo input",
            move |_timestamp, message, _| {
                let _ = sender.send(Event::AudioMidiBytes(message.to_vec()));
            },
            (),
        )
        .map_err(|error| format!("could not open MIDI input {name:?}: {error}"))
}
