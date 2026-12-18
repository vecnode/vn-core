//! Helm patch and bank exchange.
//!
//! Helm's `.helm` document is a JSON object whose `settings` map uses the engine's Helm control
//! names. A `.helmbank` is a ZIP whose entries are those documents under bank and folder paths.
//! This module owns the conversion between that public format and the application's own
//! [`SynthPatch`] document: Helm's raw values are converted to the units its MIDI and UI layer
//! displays, and its modulation amounts are converted to this engine's normalized route depth.
//!
//! The conversion is deliberately control-side. It is called by the shell while acting on a
//! page action, never by the audio callback.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use vn_audio::{ModulationSource, ModulationTarget, VoiceMode};
use vn_platform::paths::Paths;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::audio::{PATCH_VERSION, SYNTH_ROUTE_LIMIT, SYNTH_VOICES, SynthPatch, SynthRoute};

use super::patches;

/// The Helm version whose settings names this writer emits.
const HELM_SYNTH_VERSION: &str = "0.9.0";
/// The largest `.helm` document this reader accepts.
const MAX_PATCH_BYTES: u64 = 4 * 1024 * 1024;
/// The largest `.helmbank` archive this reader accepts.
const MAX_BANK_BYTES: u64 = 64 * 1024 * 1024;
/// The most patches one archive may carry.
const MAX_BANK_PATCHES: usize = 512;

/// Resolve a path typed in the page. Relative names resolve under the user's home folder.
///
/// # Errors
///
/// Returns a sentence when the text is empty.
pub fn resolve_path(paths: &Paths, text: &str) -> Result<PathBuf, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Enter a file path.".to_owned());
    }
    let path = Path::new(text);
    Ok(if path.is_absolute() {
        path.to_path_buf()
    } else {
        paths.home.join(path)
    })
}

/// Read one Helm patch file.
///
/// # Errors
///
/// Returns a sentence when the file cannot be read, is too large, or is not a Helm patch.
pub fn read_patch_file(path: &Path) -> Result<SynthPatch, String> {
    let metadata =
        std::fs::metadata(path).map_err(|error| format!("could not read {}: {error}", path.display()))?;
    if metadata.len() > MAX_PATCH_BYTES {
        return Err(format!(
            "{} is larger than the {} MiB Helm patch limit.",
            path.display(),
            MAX_PATCH_BYTES / (1024 * 1024)
        ));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("could not read {}: {error}", path.display()))?;
    patch_from_helm(&text)
}

/// Write one Helm patch file, replacing an existing file at that path.
///
/// # Errors
///
/// Returns a sentence when the document cannot be serialized or the file cannot be written.
pub fn write_patch_file(path: &Path, patch: &SynthPatch) -> Result<(), String> {
    let text = patch_to_helm(patch)?;
    let parent = path.parent().filter(|parent| !parent.as_os_str().is_empty());
    if let Some(parent) = parent {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("could not make {}: {error}", parent.display()))?;
    }
    std::fs::write(path, text).map_err(|error| format!("could not write {}: {error}", path.display()))
}

/// Import every `.helm` document from a bank ZIP into the user bank.
///
/// The folder is taken from the entry's path (the last directory before the file) and falls back
/// to the document's own `folder_name`. Every document is parsed before the bank is written.
///
/// # Errors
///
/// Returns a sentence when the archive cannot be read, is too large, carries too many patches,
/// or has a document that is not a Helm patch. A damaged archive changes no bank.
pub fn import_bank_file(path: &Path, paths: &Paths) -> Result<usize, String> {
    let metadata =
        std::fs::metadata(path).map_err(|error| format!("could not read {}: {error}", path.display()))?;
    if metadata.len() > MAX_BANK_BYTES {
        return Err(format!(
            "{} is larger than the {} MiB Helm bank limit.",
            path.display(),
            MAX_BANK_BYTES / (1024 * 1024)
        ));
    }
    let file = File::open(path).map_err(|error| format!("could not read {}: {error}", path.display()))?;
    let mut archive = ZipArchive::new(file).map_err(|error| format!("not a Helm bank archive: {error}"))?;
    if archive.len() > MAX_BANK_PATCHES {
        return Err(format!(
            "that bank has more than {MAX_BANK_PATCHES} entries; it was not imported."
        ));
    }
    let mut patches_to_import = Vec::new();
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("could not read the bank archive: {error}"))?;
        if !entry.is_file() {
            continue;
        }
        let name = entry.name().to_owned();
        if !name.to_ascii_lowercase().ends_with(".helm") {
            continue;
        }
        if entry.size() > MAX_PATCH_BYTES {
            return Err(format!(
                "{name} is larger than the {} MiB Helm patch limit.",
                MAX_PATCH_BYTES / (1024 * 1024)
            ));
        }
        let mut text = String::new();
        entry
            .read_to_string(&mut text)
            .map_err(|error| format!("could not read {name} from the bank: {error}"))?;
        let mut patch = patch_from_helm(&text).map_err(|error| format!("{name}: {error}"))?;
        let folder = folder_from_entry(&name);
        if !folder.is_empty() {
            patch.folder = folder;
        }
        if patch.name.trim().is_empty() {
            patch.name = stem_from_entry(&name);
        }
        patches_to_import.push(patch);
    }
    if patches_to_import.is_empty() {
        return Err("that archive contains no Helm patches.".to_owned());
    }
    patches::merge(paths, patches_to_import)
}

/// Export the user bank as a Helm bank ZIP.
///
/// Every patch is placed at `User Patches/<folder>/<name>.helm`, the hierarchy Helm's own bank
/// export uses. Nothing is written when the user bank has no patches.
///
/// # Errors
///
/// Returns a sentence when the bank is damaged, has no patches, or the archive cannot be
/// written.
pub fn export_bank_file(path: &Path, paths: &Paths) -> Result<usize, String> {
    let bank = patches::user_patches(paths)?;
    if bank.is_empty() {
        return Err("the user bank has no patches to export.".to_owned());
    }
    let parent = path.parent().filter(|parent| !parent.as_os_str().is_empty());
    if let Some(parent) = parent {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("could not make {}: {error}", parent.display()))?;
    }
    let file = File::create(path).map_err(|error| format!("could not write {}: {error}", path.display()))?;
    let mut writer = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut written = 0;
    for patch in bank {
        let name = archive_component(&patch.name, "patch");
        let folder = if patch.folder.trim().is_empty() {
            "Saved".to_owned()
        } else {
            archive_component(&patch.folder, "Saved")
        };
        let entry = format!("User Patches/{folder}/{name}.helm");
        let text = patch_to_helm(&patch)?;
        writer
            .start_file(entry, options)
            .map_err(|error| format!("could not write the bank archive: {error}"))?;
        writer
            .write_all(text.as_bytes())
            .map_err(|error| format!("could not write the bank archive: {error}"))?;
        written += 1;
    }
    writer
        .finish()
        .map_err(|error| format!("could not finish the bank archive: {error}"))?;
    if written == 0 {
        return Err("the user bank has no named patches to export.".to_owned());
    }
    Ok(written)
}

/// Read a Helm patch JSON document into this application's patch model.
///
/// # Errors
///
/// Returns a sentence when the document is not a JSON object with a `settings` object.
pub fn patch_from_helm(text: &str) -> Result<SynthPatch, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| format!("not a Helm patch: {error}"))?;
    let root = value
        .as_object()
        .ok_or_else(|| "not a Helm patch: the document is not an object.".to_owned())?;
    let settings = root
        .get("settings")
        .and_then(Value::as_object)
        .ok_or_else(|| "not a Helm patch: the document has no settings object.".to_owned())?;

    let mut patch = SynthPatch {
        version: PATCH_VERSION,
        name: string_value(root, "patch_name"),
        author: string_value(root, "author"),
        license: string_value(root, "license"),
        folder: string_value(root, "folder_name"),
        routes: Vec::new(),
        ..SynthPatch::default()
    };
    if patch.name.trim().is_empty() {
        patch.name = "Imported Helm patch".to_owned();
    }

    apply_envelopes(&mut patch, settings);
    apply_oscillators(&mut patch, settings);
    apply_filter(&mut patch, settings);
    apply_lfos(&mut patch, settings);
    apply_step_sequencer(&mut patch, settings);
    apply_arpeggiator(&mut patch, settings);
    apply_effects(&mut patch, settings);
    apply_globals(&mut patch, settings);
    apply_modulations(&mut patch, settings);
    Ok(patch)
}

/// Convert this application's patch to a Helm patch JSON document.
///
/// Helm controls this engine does not model are left out, so Helm supplies its own defaults for
/// them. A modulation route whose source or target has no Helm name is omitted from the
/// exported `modulations` list.
///
/// # Errors
///
/// Returns a sentence when JSON serialization fails.
pub fn patch_to_helm(patch: &SynthPatch) -> Result<String, String> {
    let mut settings = Map::new();
    put_envelopes(&mut settings, patch);
    put_oscillators(&mut settings, patch);
    put_filter(&mut settings, patch);
    put_lfos(&mut settings, patch);
    put_step_sequencer(&mut settings, patch);
    put_arpeggiator(&mut settings, patch);
    put_effects(&mut settings, patch);
    put_globals(&mut settings, patch);
    put_modulations(&mut settings, patch);

    let mut root = Map::new();
    root.insert("license".to_owned(), Value::String(patch.license.clone()));
    root.insert(
        "synth_version".to_owned(),
        Value::String(HELM_SYNTH_VERSION.to_owned()),
    );
    root.insert("patch_name".to_owned(), Value::String(patch.name.clone()));
    root.insert(
        "folder_name".to_owned(),
        Value::String(if patch.folder.trim().is_empty() {
            "Saved".to_owned()
        } else {
            patch.folder.trim().to_owned()
        }),
    );
    root.insert("author".to_owned(), Value::String(patch.author.clone()));
    root.insert("settings".to_owned(), Value::Object(settings));
    serde_json::to_string_pretty(&Value::Object(root))
        .map_err(|error| format!("could not write the Helm patch: {error}"))
}

fn string_value(object: &Map<String, Value>, key: &str) -> String {
    object
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn number(settings: &Map<String, Value>, key: &str) -> Option<f64> {
    settings
        .get(key)
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite())
}

fn number_or(settings: &Map<String, Value>, key: &str, fallback: f64) -> f64 {
    number(settings, key).unwrap_or(fallback)
}

fn put(settings: &mut Map<String, Value>, key: &str, value: f64) {
    if value.is_finite() {
        settings.insert(key.to_owned(), Value::from(value));
    }
}

fn put_flag(settings: &mut Map<String, Value>, key: &str, value: bool) {
    settings.insert(key.to_owned(), Value::from(if value { 1.0 } else { 0.0 }));
}

fn helm_osc_waveform_to_ours(raw: f64) -> f64 {
    match raw.round() as i32 {
        0 => 0.0,
        1 => 1.0,
        2 => 2.0,
        3 => 4.0,
        4 => 3.0,
        5 => 6.0,
        6 => 7.0,
        7 => 8.0,
        8 => 9.0,
        9 => 10.0,
        10 => 11.0,
        _ => 0.0,
    }
}

fn our_osc_waveform_to_helm(code: f64) -> f64 {
    match code.round() as i32 {
        0 => 0.0,
        1 => 1.0,
        2 => 2.0,
        3 => 4.0,
        4 => 3.0,
        5 => 2.0,
        6 => 5.0,
        7 => 6.0,
        8 => 7.0,
        9 => 8.0,
        10 => 9.0,
        11 => 10.0,
        _ => 0.0,
    }
}

fn sub_waveform_to_ours(raw: f64) -> f64 {
    if raw.round() > 4.0 {
        0.0
    } else {
        helm_osc_waveform_to_ours(raw)
    }
}

fn our_sub_waveform_to_helm(code: f64) -> f64 {
    match code.round() as i32 {
        0 => 0.0,
        1 => 1.0,
        2 => 2.0,
        3 => 4.0,
        4 => 3.0,
        5 => 2.0,
        _ => 0.0,
    }
}

fn lfo_waveform_to_ours(raw: f64) -> f64 {
    raw.round().clamp(0.0, 10.0)
}

fn apply_envelopes(patch: &mut SynthPatch, settings: &Map<String, Value>) {
    if let Some(value) = number(settings, "amp_attack") {
        patch.envelope.attack_ms = (value * 1000.0).clamp(0.0, 60_000.0);
    }
    if let Some(value) = number(settings, "amp_decay") {
        patch.envelope.decay_ms = (value * 1000.0).clamp(0.0, 60_000.0);
    }
    if let Some(value) = number(settings, "amp_sustain") {
        patch.envelope.sustain_percent = (value * 100.0).clamp(0.0, 100.0);
    }
    if let Some(value) = number(settings, "amp_release") {
        patch.envelope.release_ms = (value * 1000.0).clamp(0.0, 60_000.0);
    }
    if let Some(value) = number(settings, "fil_attack") {
        patch.filter_envelope.attack_ms = (value * 1000.0).clamp(0.0, 60_000.0);
    }
    if let Some(value) = number(settings, "fil_decay") {
        patch.filter_envelope.decay_ms = (value * 1000.0).clamp(0.0, 60_000.0);
    }
    if let Some(value) = number(settings, "fil_sustain") {
        patch.filter_envelope.sustain_percent = (value * 100.0).clamp(0.0, 100.0);
    }
    if let Some(value) = number(settings, "fil_release") {
        patch.filter_envelope.release_ms = (value * 1000.0).clamp(0.0, 60_000.0);
    }
    if let Some(value) = number(settings, "mod_attack") {
        patch.mod_envelope.attack_ms = (value * 1000.0).clamp(0.0, 60_000.0);
    }
    if let Some(value) = number(settings, "mod_decay") {
        patch.mod_envelope.decay_ms = (value * 1000.0).clamp(0.0, 60_000.0);
    }
    if let Some(value) = number(settings, "mod_sustain") {
        patch.mod_envelope.sustain_percent = (value * 100.0).clamp(0.0, 100.0);
    }
    if let Some(value) = number(settings, "mod_release") {
        patch.mod_envelope.release_ms = (value * 1000.0).clamp(0.0, 60_000.0);
    }
}

fn put_envelopes(settings: &mut Map<String, Value>, patch: &SynthPatch) {
    put(
        settings,
        "amp_attack",
        (patch.envelope.attack_ms / 1000.0).clamp(0.0, 4.0),
    );
    put(
        settings,
        "amp_decay",
        (patch.envelope.decay_ms / 1000.0).clamp(0.0, 4.0),
    );
    put(
        settings,
        "amp_sustain",
        (patch.envelope.sustain_percent / 100.0).clamp(0.0, 1.0),
    );
    put(
        settings,
        "amp_release",
        (patch.envelope.release_ms / 1000.0).clamp(0.0, 4.0),
    );
    put(
        settings,
        "fil_attack",
        (patch.filter_envelope.attack_ms / 1000.0).clamp(0.0, 4.0),
    );
    put(
        settings,
        "fil_decay",
        (patch.filter_envelope.decay_ms / 1000.0).clamp(0.0, 4.0),
    );
    put(
        settings,
        "fil_sustain",
        (patch.filter_envelope.sustain_percent / 100.0).clamp(0.0, 1.0),
    );
    put(
        settings,
        "fil_release",
        (patch.filter_envelope.release_ms / 1000.0).clamp(0.0, 4.0),
    );
    put(
        settings,
        "mod_attack",
        (patch.mod_envelope.attack_ms / 1000.0).clamp(0.0, 4.0),
    );
    put(
        settings,
        "mod_decay",
        (patch.mod_envelope.decay_ms / 1000.0).clamp(0.0, 4.0),
    );
    put(
        settings,
        "mod_sustain",
        (patch.mod_envelope.sustain_percent / 100.0).clamp(0.0, 1.0),
    );
    put(
        settings,
        "mod_release",
        (patch.mod_envelope.release_ms / 1000.0).clamp(0.0, 4.0),
    );
}

fn apply_oscillators(patch: &mut SynthPatch, settings: &Map<String, Value>) {
    if let Some(value) = number(settings, "osc_1_waveform") {
        patch.osc.waveform = helm_osc_waveform_to_ours(value);
    }
    if let Some(value) = number(settings, "osc_1_unison_voices") {
        patch.osc.unison = value.round().clamp(1.0, 15.0);
    }
    if let Some(value) = number(settings, "osc_1_unison_detune") {
        patch.osc.detune = value.clamp(0.0, 100.0);
    }
    if let Some(value) = number(settings, "osc_1_transpose") {
        patch.osc.a_transpose = value.clamp(-48.0, 48.0);
    }
    if let Some(value) = number(settings, "osc_1_tune") {
        patch.osc.a_tune = (value.clamp(-1.0, 1.0) * 100.0).clamp(-100.0, 100.0);
    }
    if let Some(value) = number(settings, "unison_1_harmonize") {
        patch.osc.a_harmonize = value >= 0.5;
    }
    if let Some(value) = number(settings, "osc_1_volume") {
        patch.osc.level = value.clamp(0.0, 1.0).powi(2) * 100.0;
    }
    if let Some(value) = number(settings, "osc_2_waveform") {
        patch.osc.b_waveform = helm_osc_waveform_to_ours(value);
    }
    if let Some(value) = number(settings, "osc_2_unison_voices") {
        patch.osc.b_unison = value.round().clamp(1.0, 15.0);
    }
    if let Some(value) = number(settings, "osc_2_unison_detune") {
        patch.osc.b_detune = value.clamp(0.0, 100.0);
    }
    if let Some(value) = number(settings, "osc_2_transpose") {
        patch.osc.b_transpose = value.clamp(-48.0, 48.0);
    }
    if let Some(value) = number(settings, "osc_2_tune") {
        patch.osc.b_tune = (value.clamp(-1.0, 1.0) * 100.0).clamp(-100.0, 100.0);
    }
    if let Some(value) = number(settings, "unison_2_harmonize") {
        patch.osc.b_harmonize = value >= 0.5;
    }
    if let Some(value) = number(settings, "osc_2_volume") {
        patch.osc.b_level = value.clamp(0.0, 1.0).powi(2) * 100.0;
    }
    if let Some(value) = number(settings, "cross_modulation") {
        patch.osc.fm_amount = value.clamp(0.0, 0.5) * 200.0;
    }
    if let Some(value) = number(settings, "osc_feedback_amount") {
        patch.osc.feedback = value.clamp(-1.0, 1.0) * 100.0;
    }
    if let Some(value) = number(settings, "osc_feedback_transpose") {
        patch.osc.feedback_transpose = value.clamp(-48.0, 48.0);
    }
    if let Some(value) = number(settings, "osc_feedback_tune") {
        patch.osc.feedback_tune = (value.clamp(-1.0, 1.0) * 100.0).clamp(-100.0, 100.0);
    }
    if let Some(value) = number(settings, "sub_waveform") {
        patch.osc.sub_waveform = sub_waveform_to_ours(value);
    }
    if let Some(value) = number(settings, "sub_volume") {
        patch.osc.sub_level = value.clamp(0.0, 1.0).powi(2) * 100.0;
    }
    if let Some(value) = number(settings, "sub_shuffle") {
        patch.osc.sub_shuffle = value.clamp(0.0, 1.0) * 100.0;
    }
    if let Some(value) = number(settings, "sub_octave") {
        patch.osc.sub_octave = if value >= 0.5 { 1.0 } else { 0.0 };
    }
    if let Some(value) = number(settings, "noise_volume") {
        patch.osc.noise_level = value.clamp(0.0, 1.0).powi(2) * 100.0;
    }
}

fn put_oscillators(settings: &mut Map<String, Value>, patch: &SynthPatch) {
    put(
        settings,
        "osc_1_waveform",
        our_osc_waveform_to_helm(patch.osc.waveform),
    );
    put(
        settings,
        "osc_1_unison_voices",
        patch.osc.unison.round().clamp(1.0, 15.0),
    );
    put(
        settings,
        "osc_1_unison_detune",
        patch.osc.detune.clamp(0.0, 100.0),
    );
    put(
        settings,
        "osc_1_transpose",
        patch.osc.a_transpose.clamp(-48.0, 48.0),
    );
    put(
        settings,
        "osc_1_tune",
        (patch.osc.a_tune / 100.0).clamp(-1.0, 1.0),
    );
    put_flag(settings, "unison_1_harmonize", patch.osc.a_harmonize);
    put(
        settings,
        "osc_1_volume",
        (patch.osc.level.clamp(0.0, 100.0) / 100.0).sqrt(),
    );
    put(
        settings,
        "osc_2_waveform",
        our_osc_waveform_to_helm(patch.osc.b_waveform),
    );
    put(
        settings,
        "osc_2_unison_voices",
        patch.osc.b_unison.round().clamp(1.0, 15.0),
    );
    put(
        settings,
        "osc_2_unison_detune",
        patch.osc.b_detune.clamp(0.0, 100.0),
    );
    put(
        settings,
        "osc_2_transpose",
        patch.osc.b_transpose.clamp(-48.0, 48.0),
    );
    put(
        settings,
        "osc_2_tune",
        (patch.osc.b_tune / 100.0).clamp(-1.0, 1.0),
    );
    put_flag(settings, "unison_2_harmonize", patch.osc.b_harmonize);
    put(
        settings,
        "osc_2_volume",
        (patch.osc.b_level.clamp(0.0, 100.0) / 100.0).sqrt(),
    );
    put(
        settings,
        "cross_modulation",
        (patch.osc.fm_amount.clamp(0.0, 100.0) / 200.0).clamp(0.0, 0.5),
    );
    put(
        settings,
        "osc_feedback_amount",
        (patch.osc.feedback.clamp(-100.0, 100.0) / 100.0).clamp(-1.0, 1.0),
    );
    put(
        settings,
        "osc_feedback_transpose",
        patch.osc.feedback_transpose.clamp(-48.0, 48.0),
    );
    put(
        settings,
        "osc_feedback_tune",
        (patch.osc.feedback_tune / 100.0).clamp(-1.0, 1.0),
    );
    put(
        settings,
        "sub_waveform",
        our_sub_waveform_to_helm(patch.osc.sub_waveform),
    );
    put(
        settings,
        "sub_volume",
        (patch.osc.sub_level.clamp(0.0, 100.0) / 100.0).sqrt(),
    );
    put(
        settings,
        "sub_shuffle",
        (patch.osc.sub_shuffle.clamp(0.0, 100.0) / 100.0).clamp(0.0, 1.0),
    );
    put(
        settings,
        "sub_octave",
        if patch.osc.sub_octave >= 0.5 { 1.0 } else { 0.0 },
    );
    put(
        settings,
        "noise_volume",
        (patch.osc.noise_level.clamp(0.0, 100.0) / 100.0).sqrt(),
    );
}

fn apply_filter(patch: &mut SynthPatch, settings: &Map<String, Value>) {
    if let Some(value) = number(settings, "cutoff") {
        let note = value.clamp(0.0, 127.0);
        patch.filter_cutoff_hz = (440.0 * 2.0_f64.powf((note - 69.0) / 12.0)).clamp(20.0, 20_000.0);
    }
    let resonance = number(settings, "resonance");
    if let Some(value) = resonance {
        let magnitude = value.clamp(0.0, 1.0);
        patch.filter_q = (2.0_f64.powf(-1.0 + 5.0 * magnitude)).clamp(0.5, 10.0);
    }
    if let Some(value) = number(settings, "filter_drive") {
        let db = value.clamp(-12.0, 20.0);
        let gain = 10.0_f64.powf(db / 20.0);
        patch.filter_drive = (((gain - 1.0) / 9.0) * 100.0).clamp(0.0, 100.0);
    }
    if let Some(value) = number(settings, "keytrack") {
        patch.filter_keytrack = (value.clamp(-1.0, 1.0) * 100.0).clamp(-100.0, 100.0);
    }
    if let Some(value) = number(settings, "filter_blend") {
        patch.filter_blend = value.clamp(0.0, 2.0);
    }
    if let Some(value) = number(settings, "fil_env_depth") {
        patch.filter_env_depth = value.clamp(-128.0, 128.0);
    }
    if let Some(value) = number(settings, "pitch_bend_range") {
        patch.pitch_bend_range = value.clamp(0.0, 24.0);
    }
    let style = number(settings, "filter_style");
    if let Some(style) = style {
        let on = number(settings, "filter_on").is_none_or(|value| value >= 0.5);
        if !on {
            patch.filter_type = 0.0;
        } else {
            match style.round() as i32 {
                0 => {
                    patch.filter_type = 8.0;
                }
                1 => {
                    patch.filter_type = 9.0;
                }
                2 => {
                    patch.filter_type = match number_or(settings, "filter_shelf", 0.0).round() as i32 {
                        1 => 11.0,
                        2 => 12.0,
                        _ => 10.0,
                    };
                    if let Some(value) = resonance {
                        patch.filter_shelf_gain = ((value.clamp(0.0, 1.0) * 48.0) - 24.0).clamp(-24.0, 24.0);
                    }
                }
                _ => {
                    patch.filter_type = 0.0;
                }
            }
        }
    } else if let Some(value) = number(settings, "filter_type") {
        match value.round() as i32 {
            0 => patch.filter_type = 8.0,
            1 => {
                patch.filter_type = 8.0;
                patch.filter_blend = 2.0;
            }
            2 => {
                patch.filter_type = 8.0;
                patch.filter_blend = 1.0;
            }
            3 => patch.filter_type = 10.0,
            4 => patch.filter_type = 12.0,
            5 => patch.filter_type = 11.0,
            _ => patch.filter_type = 0.0,
        }
    }
    if patch.filter_type == 0.0 {
        patch.filter_drive = if let Some(value) = number(settings, "filter_drive") {
            // Keep the stored drive even while bypassed so turning the filter on restores it.
            (((10.0_f64.powf(value.clamp(-12.0, 20.0) / 20.0) - 1.0) / 9.0) * 100.0).clamp(0.0, 100.0)
        } else {
            patch.filter_drive
        };
    }
    patch.filter_form = 1.0;
}

fn put_filter(settings: &mut Map<String, Value>, patch: &SynthPatch) {
    let style = match patch.filter_type.round() as i32 {
        1 => Some((0.0, 0.0)),
        2 => Some((0.0, 2.0)),
        3 => Some((0.0, 1.0)),
        4 => Some((0.0, 1.0)),
        5 => Some((1.0, 0.0)),
        6 => Some((1.0, 2.0)),
        7 => Some((1.0, 1.0)),
        8 => Some((0.0, patch.filter_blend.clamp(0.0, 2.0))),
        9 => Some((1.0, patch.filter_blend.clamp(0.0, 2.0))),
        _ => None,
    };
    let shelf_style = matches!(patch.filter_type.round() as i32, 10..=12);
    let on = if patch.filter_type > 0.0 { 1.0 } else { 0.0 };
    put(settings, "filter_on", on);
    if shelf_style {
        put(settings, "filter_style", 2.0);
        put(
            settings,
            "filter_shelf",
            match patch.filter_type.round() as i32 {
                11 => 1.0,
                12 => 2.0,
                _ => 0.0,
            },
        );
        put(
            settings,
            "resonance",
            (patch.filter_shelf_gain / 48.0 + 0.5).clamp(0.0, 1.0),
        );
        put(settings, "filter_blend", 0.0);
    } else if let Some((style, blend)) = style {
        put(settings, "filter_style", style);
        put(settings, "filter_blend", blend);
        put(settings, "filter_shelf", 0.0);
        put(
            settings,
            "resonance",
            ((patch.filter_q.max(0.5) / 0.5).log2() / 5.0).clamp(0.0, 1.0),
        );
    } else {
        put(settings, "filter_style", 0.0);
        put(settings, "filter_blend", 0.0);
        put(settings, "filter_shelf", 0.0);
        put(settings, "resonance", 0.0);
    }
    let cutoff = if patch.filter_cutoff_hz.is_finite() && patch.filter_cutoff_hz > 0.0 {
        69.0 + 12.0 * (patch.filter_cutoff_hz / 440.0).log2()
    } else {
        80.0
    };
    put(settings, "cutoff", cutoff.clamp(28.0, 127.0));
    let drive_db = if patch.filter_drive <= 0.0 {
        0.0
    } else {
        20.0 * (1.0 + 0.09 * patch.filter_drive.clamp(0.0, 100.0)).log10()
    };
    put(settings, "filter_drive", drive_db.clamp(-12.0, 20.0));
    put(
        settings,
        "keytrack",
        (patch.filter_keytrack / 100.0).clamp(-1.0, 1.0),
    );
    put(
        settings,
        "fil_env_depth",
        patch.filter_env_depth.clamp(-128.0, 128.0),
    );
    put(
        settings,
        "pitch_bend_range",
        patch.pitch_bend_range.clamp(0.0, 24.0),
    );
}

fn apply_lfos(patch: &mut SynthPatch, settings: &Map<String, Value>) {
    apply_lfo(&mut patch.lfos[0], settings, "mono_lfo_1", true);
    apply_lfo(&mut patch.lfos[1], settings, "mono_lfo_2", true);
    apply_lfo(&mut patch.lfos[2], settings, "poly_lfo", false);
}

fn apply_lfo(
    lfo: &mut crate::audio::LfoControls,
    settings: &Map<String, Value>,
    prefix: &str,
    has_retrigger: bool,
) {
    if let Some(value) = number(settings, &format!("{prefix}_waveform")) {
        lfo.waveform = lfo_waveform_to_ours(value);
    }
    if let Some(value) = number(settings, &format!("{prefix}_frequency")) {
        lfo.rate_hz = 2.0_f64.powf(value.clamp(-10.0, 10.0)).clamp(0.01, 20.0);
    }
    if let Some(value) = number(settings, &format!("{prefix}_amplitude")) {
        let amplitude = value.clamp(-1.0, 1.0);
        lfo.depth_percent = amplitude.abs() * 100.0;
        lfo.phase_percent = if amplitude < 0.0 { 50.0 } else { 0.0 };
    }
    if let Some(value) = number(settings, &format!("{prefix}_sync")) {
        lfo.sync = value.round().clamp(0.0, 3.0);
    }
    if let Some(value) = number(settings, &format!("{prefix}_tempo")) {
        lfo.tempo = value.round().clamp(0.0, 11.0);
    }
    if has_retrigger && let Some(value) = number(settings, &format!("{prefix}_retrigger")) {
        lfo.retrigger = value.round().clamp(0.0, 2.0);
    }
}

fn put_lfos(settings: &mut Map<String, Value>, patch: &SynthPatch) {
    put_lfo(settings, patch, 0, "mono_lfo_1", true);
    put_lfo(settings, patch, 1, "mono_lfo_2", true);
    put_lfo(settings, patch, 2, "poly_lfo", false);
}

fn put_lfo(
    settings: &mut Map<String, Value>,
    patch: &SynthPatch,
    index: usize,
    prefix: &str,
    has_retrigger: bool,
) {
    let Some(lfo) = patch.lfos.get(index) else {
        return;
    };
    if lfo.waveform <= 10.0 {
        put(settings, &format!("{prefix}_waveform"), lfo.waveform);
    }
    put(
        settings,
        &format!("{prefix}_frequency"),
        lfo.rate_hz.max(0.01).log2(),
    );
    let amplitude = if lfo.phase_percent >= 50.0 {
        -lfo.depth_percent.clamp(0.0, 100.0) / 100.0
    } else {
        lfo.depth_percent.clamp(0.0, 100.0) / 100.0
    };
    put(settings, &format!("{prefix}_amplitude"), amplitude);
    put(settings, &format!("{prefix}_sync"), lfo.sync);
    put(settings, &format!("{prefix}_tempo"), lfo.tempo);
    if has_retrigger {
        put(settings, &format!("{prefix}_retrigger"), lfo.retrigger);
    }
}

fn apply_step_sequencer(patch: &mut SynthPatch, settings: &Map<String, Value>) {
    if let Some(value) = number(settings, "num_steps") {
        patch.step.num_steps = value.round().clamp(1.0, patch.step.pattern.len() as f64);
    }
    for index in 0..patch.step.pattern.len() {
        if let Some(value) = number(settings, &format!("step_seq_{index:02}")) {
            patch.step.pattern[index] = value.clamp(-1.0, 1.0);
        }
    }
    if let Some(value) = number(settings, "step_frequency") {
        patch.step.free_hz = 2.0_f64.powf(value.clamp(-10.0, 10.0)).clamp(0.01, 64.0);
    }
    if let Some(value) = number(settings, "step_smoothing") {
        patch.step.smoothing_ms = (value.clamp(0.0, 0.5) * 1000.0).clamp(0.0, 500.0);
    }
    if let Some(value) = number(settings, "step_sequencer_sync") {
        patch.step.sync = value.round().clamp(0.0, 3.0);
    }
    if let Some(value) = number(settings, "step_sequencer_tempo") {
        patch.step.tempo = value.round().clamp(0.0, 11.0);
    }
    if let Some(value) = number(settings, "step_sequencer_retrigger") {
        patch.step.retrigger = value.round().clamp(0.0, 2.0);
    }
}

fn put_step_sequencer(settings: &mut Map<String, Value>, patch: &SynthPatch) {
    put(
        settings,
        "num_steps",
        patch.step.num_steps.round().clamp(1.0, 32.0),
    );
    for (index, value) in patch.step.pattern.iter().enumerate() {
        put(settings, &format!("step_seq_{index:02}"), value.clamp(-1.0, 1.0));
    }
    put(settings, "step_frequency", patch.step.free_hz.max(0.01).log2());
    put(
        settings,
        "step_smoothing",
        (patch.step.smoothing_ms / 1000.0).clamp(0.0, 0.5),
    );
    put(settings, "step_sequencer_sync", patch.step.sync);
    put(settings, "step_sequencer_tempo", patch.step.tempo);
    put(settings, "step_sequencer_retrigger", patch.step.retrigger);
}

fn apply_arpeggiator(patch: &mut SynthPatch, settings: &Map<String, Value>) {
    if let Some(value) = number(settings, "arp_on") {
        patch.arp.enabled = value >= 0.5;
    }
    if let Some(value) = number(settings, "arp_pattern") {
        patch.arp.pattern = value.round().clamp(0.0, 4.0);
    }
    if let Some(value) = number(settings, "arp_octaves") {
        patch.arp.octaves = value.round().clamp(1.0, 4.0);
    }
    if let Some(value) = number(settings, "arp_gate") {
        patch.arp.gate_percent = (value.clamp(0.0, 1.0) * 100.0).clamp(0.0, 100.0);
    }
    if let Some(value) = number(settings, "arp_frequency") {
        patch.arp.free_hz = 2.0_f64.powf(value.clamp(-10.0, 10.0)).clamp(0.01, 64.0);
    }
    if let Some(value) = number(settings, "arp_sync") {
        patch.arp.sync = value.round().clamp(0.0, 3.0);
    }
    if let Some(value) = number(settings, "arp_tempo") {
        patch.arp.tempo = value.round().clamp(0.0, 11.0);
    }
}

fn put_arpeggiator(settings: &mut Map<String, Value>, patch: &SynthPatch) {
    put_flag(settings, "arp_on", patch.arp.enabled);
    put(settings, "arp_pattern", patch.arp.pattern.round().clamp(0.0, 4.0));
    put(settings, "arp_octaves", patch.arp.octaves.round().clamp(1.0, 4.0));
    put(
        settings,
        "arp_gate",
        (patch.arp.gate_percent.clamp(0.0, 100.0) / 100.0).clamp(0.0, 1.0),
    );
    put(settings, "arp_frequency", patch.arp.free_hz.max(0.01).log2());
    put(settings, "arp_sync", patch.arp.sync);
    put(settings, "arp_tempo", patch.arp.tempo);
}

fn apply_effects(patch: &mut SynthPatch, settings: &Map<String, Value>) {
    let effects = &mut patch.effects;
    if let Some(value) = number(settings, "distortion_on") {
        effects.distortion_enabled = value >= 0.5;
    }
    if let Some(value) = number(settings, "distortion_type") {
        effects.distortion_type = value.round().clamp(0.0, 3.0);
    }
    if let Some(value) = number(settings, "distortion_drive") {
        effects.distortion_drive = value.clamp(-30.0, 30.0);
    }
    if let Some(value) = number(settings, "distortion_mix") {
        effects.distortion_mix = value.clamp(0.0, 1.0);
    }
    if let Some(value) = number(settings, "delay_on") {
        effects.delay_enabled = value >= 0.5;
    }
    if let Some(value) = number(settings, "delay_frequency") {
        effects.delay_time_ms = (1000.0 / 2.0_f64.powf(value.clamp(-2.0, 5.0))).clamp(1.0, 2000.0);
    }
    if let Some(value) = number(settings, "delay_feedback") {
        effects.delay_feedback = (value.clamp(-1.0, 1.0) * 100.0).clamp(-95.0, 95.0);
    }
    if let Some(value) = number(settings, "delay_dry_wet") {
        effects.delay_mix = value.clamp(0.0, 1.0);
    }
    if let Some(value) = number(settings, "delay_sync") {
        effects.delay_sync = value.round().clamp(0.0, 3.0);
    }
    if let Some(value) = number(settings, "delay_tempo") {
        effects.delay_tempo = value.round().clamp(0.0, 11.0);
    }
    if let Some(value) = number(settings, "reverb_on") {
        effects.reverb_enabled = value >= 0.5;
    }
    if let Some(value) = number(settings, "reverb_damping") {
        effects.reverb_damping = value.clamp(0.0, 1.0);
    }
    if let Some(value) = number(settings, "reverb_feedback") {
        effects.reverb_feedback = value.clamp(0.8, 0.99);
    }
    if let Some(value) = number(settings, "reverb_dry_wet") {
        effects.reverb_mix = value.clamp(0.0, 1.0);
    }
    if let Some(value) = number(settings, "formant_on") {
        effects.formant_enabled = value >= 0.5;
    }
    if let Some(value) = number(settings, "formant_x") {
        effects.formant_x = value.clamp(0.0, 1.0);
    }
    if let Some(value) = number(settings, "formant_y") {
        effects.formant_y = value.clamp(0.0, 1.0);
    }
    if let Some(value) = number(settings, "stutter_on") {
        effects.stutter_enabled = value >= 0.5;
    }
    if let Some(value) = number(settings, "stutter_frequency") {
        effects.stutter_rate = 2.0_f64.powf(value.clamp(-10.0, 10.0)).clamp(1.0, 32.0);
    }
    if let Some(value) = number(settings, "stutter_resample_frequency") {
        effects.stutter_resample_rate = 2.0_f64.powf(value.clamp(-10.0, 10.0)).clamp(0.25, 8.0);
    }
    if let Some(value) = number(settings, "stutter_softness") {
        effects.stutter_softness = (value.clamp(0.0, 1.0) * 100.0).clamp(0.0, 100.0);
    }
    if let Some(value) = number(settings, "stutter_sync") {
        effects.stutter_sync = value.round().clamp(0.0, 3.0);
    }
    if let Some(value) = number(settings, "stutter_tempo") {
        effects.stutter_tempo = value.round().clamp(0.0, 11.0);
    }
    if let Some(value) = number(settings, "stutter_resample_sync") {
        effects.stutter_resample_sync = value.round().clamp(0.0, 3.0);
    }
    if let Some(value) = number(settings, "stutter_resample_tempo") {
        effects.stutter_resample_tempo = value.round().clamp(0.0, 11.0);
    }
}

fn put_effects(settings: &mut Map<String, Value>, patch: &SynthPatch) {
    let effects = &patch.effects;
    put_flag(settings, "distortion_on", effects.distortion_enabled);
    put(
        settings,
        "distortion_type",
        effects.distortion_type.round().clamp(0.0, 3.0),
    );
    put(
        settings,
        "distortion_drive",
        effects.distortion_drive.clamp(-30.0, 30.0),
    );
    put(settings, "distortion_mix", effects.distortion_mix.clamp(0.0, 1.0));
    put_flag(settings, "delay_on", effects.delay_enabled);
    put(
        settings,
        "delay_frequency",
        (1000.0 / effects.delay_time_ms.max(1.0)).log2().clamp(-2.0, 5.0),
    );
    put(
        settings,
        "delay_feedback",
        (effects.delay_feedback.clamp(-95.0, 95.0) / 100.0).clamp(-1.0, 1.0),
    );
    put(settings, "delay_dry_wet", effects.delay_mix.clamp(0.0, 1.0));
    put(settings, "delay_sync", effects.delay_sync);
    put(settings, "delay_tempo", effects.delay_tempo);
    put_flag(settings, "reverb_on", effects.reverb_enabled);
    put(settings, "reverb_damping", effects.reverb_damping.clamp(0.0, 1.0));
    put(
        settings,
        "reverb_feedback",
        effects.reverb_feedback.clamp(0.8, 1.0),
    );
    put(settings, "reverb_dry_wet", effects.reverb_mix.clamp(0.0, 1.0));
    put_flag(settings, "formant_on", effects.formant_enabled);
    put(settings, "formant_x", effects.formant_x.clamp(0.0, 1.0));
    put(settings, "formant_y", effects.formant_y.clamp(0.0, 1.0));
    put_flag(settings, "stutter_on", effects.stutter_enabled);
    put(
        settings,
        "stutter_frequency",
        effects.stutter_rate.max(0.01).log2(),
    );
    put(
        settings,
        "stutter_resample_frequency",
        effects.stutter_resample_rate.max(0.01).log2(),
    );
    put(
        settings,
        "stutter_softness",
        (effects.stutter_softness.clamp(0.0, 100.0) / 100.0).clamp(0.0, 1.0),
    );
    put(settings, "stutter_sync", effects.stutter_sync);
    put(settings, "stutter_tempo", effects.stutter_tempo);
    put(settings, "stutter_resample_sync", effects.stutter_resample_sync);
    put(settings, "stutter_resample_tempo", effects.stutter_resample_tempo);
}

fn apply_globals(patch: &mut SynthPatch, settings: &Map<String, Value>) {
    if let Some(value) = number(settings, "beats_per_minute") {
        patch.tempo_bpm = (value * 60.0).clamp(5.0, 600.0);
    }
    if let Some(value) = number(settings, "polyphony") {
        patch.polyphony = value.round().clamp(1.0, SYNTH_VOICES as f64);
    }
    let legato = number(settings, "legato").is_some_and(|value| value >= 0.5);
    patch.voice_mode = if legato {
        VoiceMode::Legato.code()
    } else if patch.polyphony <= 1.0 {
        VoiceMode::Mono.code()
    } else {
        VoiceMode::Poly.code()
    };
    if let Some(value) = number(settings, "velocity_track") {
        patch.velocity_track = value.clamp(-1.0, 1.0);
    }
    if let Some(value) = number(settings, "portamento_type") {
        patch.portamento_type = value.round().clamp(0.0, 2.0);
    }
    if let Some(value) = number(settings, "portamento") {
        patch.osc.portamento_ms = (2.0_f64.powf(value.clamp(-9.0, -1.0)) * 1000.0).clamp(0.0, 2000.0);
    }
    if let Some(value) = number(settings, "volume") {
        let volume = value.clamp(0.0, std::f64::consts::SQRT_2);
        patch.master_gain_db = if volume <= 1.0e-6 {
            -60.0
        } else {
            (40.0 * volume.log10()).clamp(-60.0, 6.0)
        };
    }
    if let Some(value) = number(settings, "pitch_bend_range") {
        patch.pitch_bend_range = value.clamp(0.0, 24.0);
    }
}

fn put_globals(settings: &mut Map<String, Value>, patch: &SynthPatch) {
    put(
        settings,
        "beats_per_minute",
        patch.tempo_bpm.clamp(5.0, 600.0) / 60.0,
    );
    let monophonic = VoiceMode::from_code(patch.voice_mode) == Some(VoiceMode::Mono);
    put(
        settings,
        "polyphony",
        if monophonic {
            1.0
        } else {
            patch.polyphony.round().clamp(1.0, SYNTH_VOICES as f64)
        },
    );
    put_flag(
        settings,
        "legato",
        VoiceMode::from_code(patch.voice_mode) == Some(VoiceMode::Legato),
    );
    put(settings, "velocity_track", patch.velocity_track.clamp(-1.0, 1.0));
    put(
        settings,
        "portamento_type",
        patch.portamento_type.round().clamp(0.0, 2.0),
    );
    put(
        settings,
        "portamento",
        if patch.osc.portamento_ms <= 0.0 {
            -9.0
        } else {
            (patch.osc.portamento_ms / 1000.0).log2().clamp(-9.0, -1.0)
        },
    );
    put(
        settings,
        "volume",
        if patch.master_gain_db <= -120.0 {
            0.0
        } else {
            10.0_f64.powf(patch.master_gain_db.clamp(-60.0, 6.0) / 40.0)
        },
    );
    put(
        settings,
        "pitch_bend_range",
        patch.pitch_bend_range.clamp(0.0, 24.0),
    );
}

fn apply_modulations(patch: &mut SynthPatch, settings: &Map<String, Value>) {
    let Some(modulations) = settings.get("modulations").and_then(Value::as_array) else {
        return;
    };
    for modulation in modulations {
        let Some(object) = modulation.as_object() else {
            continue;
        };
        let Some(source_name) = object.get("source").and_then(Value::as_str) else {
            continue;
        };
        let Some(destination) = object.get("destination").and_then(Value::as_str) else {
            continue;
        };
        let Some(amount) = object
            .get("amount")
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite())
        else {
            continue;
        };
        let Some(source) = source_from_helm(source_name) else {
            continue;
        };
        let Some((target, factor)) = target_from_helm(destination) else {
            continue;
        };
        let depth = (amount * factor).clamp(-1.0, 1.0);
        if depth.abs() <= f64::EPSILON {
            continue;
        }
        let source_key = source.key().to_owned();
        let target_key = target.key().to_owned();
        if let Some(existing) = patch
            .routes
            .iter_mut()
            .find(|route| route.source == source_key && route.target == target_key)
        {
            existing.depth = (existing.depth + depth).clamp(-1.0, 1.0);
        } else if patch.routes.len() < SYNTH_ROUTE_LIMIT {
            patch.routes.push(SynthRoute::new(source, target, depth));
        }
    }
}

fn put_modulations(settings: &mut Map<String, Value>, patch: &SynthPatch) {
    let mut modulations = Vec::new();
    for route in &patch.routes {
        let Some(source) = route.source_enum() else {
            continue;
        };
        let Some(target) = route.target_enum() else {
            continue;
        };
        let Some(source_name) = source_to_helm(source) else {
            continue;
        };
        let Some((target_name, factor)) = target_to_helm(target) else {
            continue;
        };
        if !factor.is_finite() || factor.abs() <= f64::EPSILON {
            continue;
        }
        let amount = route.depth / factor;
        if !amount.is_finite() {
            continue;
        }
        let mut object = Map::new();
        object.insert("source".to_owned(), Value::String(source_name.to_owned()));
        object.insert("destination".to_owned(), Value::String(target_name.to_owned()));
        object.insert("amount".to_owned(), Value::from(amount));
        modulations.push(Value::Object(object));
    }
    settings.insert("modulations".to_owned(), Value::Array(modulations));
}

const HELM_SOURCES: &[(ModulationSource, &str)] = &[
    (ModulationSource::Velocity, "velocity"),
    (ModulationSource::Note, "note"),
    (ModulationSource::Aftertouch, "aftertouch"),
    (ModulationSource::Random, "random"),
    (ModulationSource::FilterEnvelope, "fil_envelope"),
    (ModulationSource::ModEnvelope, "mod_envelope"),
    (ModulationSource::PolyLfo, "poly_lfo"),
    (ModulationSource::MonoLfo1, "mono_lfo_1"),
    (ModulationSource::MonoLfo2, "mono_lfo_2"),
    (ModulationSource::StepSequencer, "step_sequencer"),
    (ModulationSource::ModWheel, "mod_wheel"),
    (ModulationSource::PitchWheel, "pitch_wheel"),
    (ModulationSource::AmplitudeEnvelope, "amp_envelope"),
];

fn source_to_helm(source: ModulationSource) -> Option<&'static str> {
    HELM_SOURCES
        .iter()
        .find(|(candidate, _)| *candidate == source)
        .map(|(_, name)| *name)
}

fn source_from_helm(name: &str) -> Option<ModulationSource> {
    let aliases: &[(&str, ModulationSource)] = &[
        ("pitch_bend", ModulationSource::PitchBend),
        ("gate", ModulationSource::Gate),
        ("timbre", ModulationSource::Timbre),
    ];
    HELM_SOURCES
        .iter()
        .find(|(_, helm_name)| *helm_name == name)
        .map(|(source, _)| *source)
        .or_else(|| {
            aliases
                .iter()
                .find(|(helm_name, _)| *helm_name == name)
                .map(|(_, source)| *source)
        })
}

// The target table's third field converts a Helm modulation amount to this engine's normalized
// route depth. Helm amounts are in the target control's displayed units; this engine's depth is
// relative to `ModulationTarget::full_scale`, whose units differ per target.
const HELM_TARGETS: &[(ModulationTarget, &str, f64)] = &[
    (ModulationTarget::Cutoff, "cutoff", 1.0 / 60.0),
    (ModulationTarget::AmpAttack, "amp_attack", 0.2),
    (ModulationTarget::AmpDecay, "amp_decay", 0.2),
    (ModulationTarget::AmpSustain, "amp_sustain", 1.0),
    (ModulationTarget::AmpRelease, "amp_release", 0.2),
    (ModulationTarget::FilterAttack, "fil_attack", 0.2),
    (ModulationTarget::FilterDecay, "fil_decay", 0.2),
    (ModulationTarget::FilterSustain, "fil_sustain", 1.0),
    (ModulationTarget::FilterRelease, "fil_release", 0.2),
    (ModulationTarget::ModAttack, "mod_attack", 0.2),
    (ModulationTarget::ModDecay, "mod_decay", 0.2),
    (ModulationTarget::ModSustain, "mod_sustain", 1.0),
    (ModulationTarget::ModRelease, "mod_release", 0.2),
    (ModulationTarget::Osc1Transpose, "osc_1_transpose", 1.0 / 48.0),
    (ModulationTarget::Osc1Tune, "osc_1_tune", 1.0),
    (ModulationTarget::Osc2Transpose, "osc_2_transpose", 1.0 / 48.0),
    (ModulationTarget::Osc2Tune, "osc_2_tune", 1.0),
    (
        ModulationTarget::OscFeedbackTranspose,
        "osc_feedback_transpose",
        1.0 / 24.0,
    ),
    (ModulationTarget::OscFeedbackTune, "osc_feedback_tune", 1.0),
    (ModulationTarget::Osc1Level, "osc_1_volume", 1.0),
    (ModulationTarget::Osc2Level, "osc_2_volume", 1.0),
    (ModulationTarget::SubLevel, "sub_volume", 1.0),
    (ModulationTarget::NoiseLevel, "noise_volume", 1.0),
    (ModulationTarget::CrossModulation, "cross_modulation", 2.0),
    (ModulationTarget::OscFeedbackAmount, "osc_feedback_amount", 1.0),
    (ModulationTarget::SubShuffle, "sub_shuffle", 1.0),
    (ModulationTarget::Osc1UnisonDetune, "osc_1_unison_detune", 0.01),
    (ModulationTarget::Osc2UnisonDetune, "osc_2_unison_detune", 0.01),
    (ModulationTarget::Resonance, "resonance", 2.5),
    (ModulationTarget::FilterBlend, "filter_blend", 1.0),
    (ModulationTarget::FilterDrive, "filter_drive", 0.05),
    (ModulationTarget::Keytrack, "keytrack", 1.0),
    (ModulationTarget::FilterEnvDepth, "fil_env_depth", 1.0 / 128.0),
    (ModulationTarget::PolyLfoFrequency, "poly_lfo_frequency", 0.25),
    (ModulationTarget::PolyLfoAmplitude, "poly_lfo_amplitude", 1.0),
    (ModulationTarget::MonoLfo1Frequency, "mono_lfo_1_frequency", 0.25),
    (ModulationTarget::MonoLfo2Frequency, "mono_lfo_2_frequency", 0.25),
    (ModulationTarget::MonoLfo1Amplitude, "mono_lfo_1_amplitude", 1.0),
    (ModulationTarget::MonoLfo2Amplitude, "mono_lfo_2_amplitude", 1.0),
    (ModulationTarget::DistortionDrive, "distortion_drive", 1.0 / 30.0),
    (ModulationTarget::DistortionMix, "distortion_mix", 1.0),
    (ModulationTarget::DelayFeedback, "delay_feedback", 100.0 / 95.0),
    (ModulationTarget::DelayMix, "delay_dry_wet", 1.0),
    (ModulationTarget::ReverbDamping, "reverb_damping", 1.0),
    (ModulationTarget::ReverbFeedback, "reverb_feedback", 1.0 / 0.19),
    (ModulationTarget::ReverbMix, "reverb_dry_wet", 1.0),
    (ModulationTarget::FormantX, "formant_x", 1.0),
    (ModulationTarget::FormantY, "formant_y", 1.0),
    (ModulationTarget::StutterSoftness, "stutter_softness", 1.0),
];

fn target_to_helm(target: ModulationTarget) -> Option<(&'static str, f64)> {
    HELM_TARGETS
        .iter()
        .find(|(candidate, _, _)| *candidate == target)
        .map(|(_, name, factor)| (*name, *factor))
}

fn target_from_helm(name: &str) -> Option<(ModulationTarget, f64)> {
    HELM_TARGETS
        .iter()
        .find(|(_, helm_name, _)| *helm_name == name)
        .map(|(target, _, factor)| (*target, *factor))
}

/// A single safe ZIP path component: no separators, control characters or dot-only names.
fn archive_component(text: &str, fallback: &str) -> String {
    let component: String = text
        .trim()
        .chars()
        .map(|character| {
            if character == '/' || character == '\\' || character == '\0' || character.is_control() {
                '_'
            } else {
                character
            }
        })
        .collect();
    let component = component.trim();
    if component.is_empty() || component == "." || component == ".." {
        fallback.to_owned()
    } else {
        component.to_owned()
    }
}

fn folder_from_entry(entry: &str) -> String {
    let path = Path::new(entry);
    path.parent()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty() && name != ".")
        .unwrap_or_default()
}

fn stem_from_entry(entry: &str) -> String {
    Path::new(entry)
        .file_stem()
        .and_then(|name| name.to_str())
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Imported Helm patch".to_owned())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    const SAMPLE: &str = r#"{
      "license": "test licence",
      "synth_version": "0.9.0",
      "patch_name": "Sample Lead",
      "folder_name": "Leads",
      "author": "Tester",
      "settings": {
        "amp_attack": 0.25,
        "amp_decay": 0.5,
        "amp_sustain": 0.5,
        "amp_release": 1.0,
        "fil_attack": 0.1,
        "fil_decay": 0.2,
        "fil_sustain": 0.3,
        "fil_release": 0.4,
        "mod_attack": 0.01,
        "mod_decay": 0.02,
        "mod_sustain": 0.03,
        "mod_release": 0.04,
        "osc_1_waveform": 4,
        "osc_1_unison_voices": 3,
        "osc_1_unison_detune": 12,
        "osc_1_transpose": -12,
        "osc_1_tune": 0.5,
        "osc_1_volume": 0.7071067811865476,
        "osc_2_waveform": 3,
        "osc_2_volume": 0.4472135954999579,
        "sub_waveform": 2,
        "sub_volume": 0.31622776601683794,
        "noise_volume": 0.1,
        "sub_shuffle": 0.25,
        "sub_octave": 1,
        "cross_modulation": 0.125,
        "osc_feedback_amount": 0.5,
        "osc_feedback_transpose": 7,
        "osc_feedback_tune": -0.25,
        "unison_1_harmonize": 1,
        "beats_per_minute": 2,
        "cutoff": 69,
        "resonance": 0.5,
        "filter_drive": 12,
        "keytrack": 0.5,
        "filter_blend": 1,
        "filter_style": 1,
        "filter_on": 1,
        "filter_shelf": 0,
        "fil_env_depth": 24,
        "pitch_bend_range": 5,
        "filter_type": 0,
        "polyphony": 4,
        "legato": 1,
        "velocity_track": 0.75,
        "portamento_type": 2,
        "portamento": -3,
        "volume": 0.7071067811865476,
        "mono_lfo_1_waveform": 3,
        "mono_lfo_1_frequency": 1,
        "mono_lfo_1_amplitude": -0.5,
        "mono_lfo_1_sync": 1,
        "mono_lfo_1_tempo": 4,
        "mono_lfo_1_retrigger": 2,
        "mono_lfo_2_frequency": 0,
        "poly_lfo_frequency": 2,
        "poly_lfo_amplitude": 1,
        "num_steps": 8,
        "step_seq_00": 0.25,
        "step_seq_07": -0.5,
        "step_frequency": 1,
        "step_smoothing": 0.025,
        "step_sequencer_retrigger": 1,
        "step_sequencer_sync": 2,
        "step_sequencer_tempo": 7,
        "arp_on": 1,
        "arp_pattern": 3,
        "arp_octaves": 2,
        "arp_gate": 0.75,
        "arp_frequency": 1,
        "arp_sync": 1,
        "arp_tempo": 5,
        "distortion_on": 1,
        "distortion_type": 2,
        "distortion_drive": 10,
        "distortion_mix": 0.5,
        "delay_on": 1,
        "delay_frequency": 1,
        "delay_feedback": 0.25,
        "delay_dry_wet": 0.75,
        "delay_sync": 1,
        "delay_tempo": 7,
        "reverb_on": 1,
        "reverb_damping": 0.25,
        "reverb_feedback": 0.9,
        "reverb_dry_wet": 0.5,
        "formant_on": 1,
        "formant_x": 0.25,
        "formant_y": 0.75,
        "stutter_on": 1,
        "stutter_frequency": 3,
        "stutter_resample_frequency": 1,
        "stutter_softness": 0.25,
        "stutter_sync": 1,
        "stutter_tempo": 7,
        "stutter_resample_sync": 1,
        "stutter_resample_tempo": 7,
        "modulations": [
          {"source": "fil_envelope", "destination": "cutoff", "amount": 60},
          {"source": "mono_lfo_1", "destination": "osc_1_transpose", "amount": 24},
          {"source": "velocity", "destination": "osc_1_volume", "amount": 0.25},
          {"source": "mono_lfo_1", "destination": "mono_lfo_1_tempo", "amount": -1}
        ]
      }
    }"#;

    #[test]
    fn a_helm_patch_maps_its_metadata_and_controls_into_the_patch_model() {
        let patch = patch_from_helm(SAMPLE).expect("the sample patch");
        assert_eq!(patch.name, "Sample Lead");
        assert_eq!(patch.folder, "Leads");
        assert_eq!(patch.author, "Tester");
        assert_eq!(patch.license, "test licence");
        assert!((patch.envelope.attack_ms - 250.0).abs() < 1e-9);
        assert!((patch.envelope.sustain_percent - 50.0).abs() < 1e-9);
        assert_eq!(patch.osc.waveform, 3.0, "Helm's up-saw is our sawtooth");
        assert_eq!(patch.osc.b_waveform, 4.0);
        assert_eq!(patch.osc.sub_waveform, 2.0);
        assert!((patch.osc.level - 50.0).abs() < 1e-9);
        assert!((patch.osc.b_level - 20.0).abs() < 1e-9);
        assert!((patch.osc.sub_level - 10.0).abs() < 1e-9);
        assert!((patch.osc.noise_level - 1.0).abs() < 1e-9);
        assert!((patch.osc.fm_amount - 25.0).abs() < 1e-9);
        assert!((patch.osc.a_tune - 50.0).abs() < 1e-9);
        assert!(patch.osc.a_harmonize);
        assert!((patch.filter_cutoff_hz - 440.0).abs() < 1e-6);
        assert!((patch.filter_q - 0.5 * 2.0_f64.powf(2.5)).abs() < 1e-9);
        assert_eq!(patch.filter_type, 9.0);
        assert!((patch.filter_blend - 1.0).abs() < 1e-9);
        assert!((patch.filter_keytrack - 50.0).abs() < 1e-9);
        assert_eq!(patch.filter_env_depth, 24.0);
        assert!((patch.tempo_bpm - 120.0).abs() < 1e-9);
        assert_eq!(patch.polyphony, 4.0);
        assert_eq!(VoiceMode::from_code(patch.voice_mode), Some(VoiceMode::Legato));
        assert!((patch.velocity_track - 0.75).abs() < 1e-9);
        assert_eq!(patch.portamento_type, 2.0);
        assert!((patch.osc.portamento_ms - 125.0).abs() < 1e-9);
        assert!((patch.master_gain_db + 6.020_599_956_639_812).abs() < 1e-6);
        assert_eq!(patch.lfos[0].waveform, 3.0);
        assert!((patch.lfos[0].rate_hz - 2.0).abs() < 1e-9);
        assert!((patch.lfos[0].depth_percent - 50.0).abs() < 1e-9);
        assert_eq!(patch.lfos[0].phase_percent, 50.0);
        assert_eq!(patch.lfos[0].retrigger, 2.0);
        assert_eq!(patch.lfos[2].rate_hz, 4.0);
        assert_eq!(patch.step.num_steps, 8.0);
        assert_eq!(patch.step.pattern[0], 0.25);
        assert_eq!(patch.step.pattern[7], -0.5);
        assert_eq!(patch.step.free_hz, 2.0);
        assert_eq!(patch.step.smoothing_ms, 25.0);
        assert_eq!(patch.step.retrigger, 1.0);
        assert!(patch.arp.enabled);
        assert_eq!(patch.arp.pattern, 3.0);
        assert_eq!(patch.arp.gate_percent, 75.0);
        assert_eq!(patch.arp.free_hz, 2.0);
        assert!(patch.effects.distortion_enabled);
        assert_eq!(patch.effects.distortion_type, 2.0);
        assert_eq!(patch.effects.distortion_drive, 10.0);
        assert!((patch.effects.delay_time_ms - 500.0).abs() < 1e-9);
        assert_eq!(patch.effects.delay_feedback, 25.0);
        assert_eq!(patch.effects.reverb_feedback, 0.9);
        assert_eq!(patch.effects.formant_x, 0.25);
        assert_eq!(patch.effects.stutter_rate, 8.0);
        assert_eq!(patch.effects.stutter_softness, 25.0);

        assert_eq!(patch.routes.len(), 3, "the unsupported Helm route is skipped");
        assert!(
            patch
                .routes
                .iter()
                .any(|route| route.source == "filter_envelope" && route.target == "cutoff")
        );
        let cutoff = patch
            .routes
            .iter()
            .find(|route| route.target == "cutoff")
            .expect("the cutoff route");
        assert!((cutoff.depth - 1.0).abs() < 1e-9);
        let transpose = patch
            .routes
            .iter()
            .find(|route| route.target == "osc_1_transpose")
            .expect("the transpose route");
        assert!((transpose.depth - 0.5).abs() < 1e-9);
    }

    #[test]
    fn an_exported_patch_round_trips_through_the_helm_document() {
        let patch = patch_from_helm(SAMPLE).expect("the sample patch");
        let text = patch_to_helm(&patch).expect("the Helm document");
        let value: Value = serde_json::from_str(&text).expect("the exported JSON");
        let root = value.as_object().expect("the document object");
        assert_eq!(
            root.get("patch_name").and_then(Value::as_str),
            Some("Sample Lead")
        );
        assert_eq!(root.get("folder_name").and_then(Value::as_str), Some("Leads"));
        assert_eq!(root.get("author").and_then(Value::as_str), Some("Tester"));
        let settings = root
            .get("settings")
            .and_then(Value::as_object)
            .expect("the settings object");
        let modulations = settings
            .get("modulations")
            .and_then(Value::as_array)
            .expect("the modulation list");
        assert_eq!(modulations.len(), 3);
        let again = patch_from_helm(&text).expect("the round-tripped patch");
        assert_eq!(again.name, patch.name);
        assert_eq!(again.folder, patch.folder);
        assert_eq!(again.osc.waveform, patch.osc.waveform);
        assert!((again.filter_cutoff_hz - patch.filter_cutoff_hz).abs() < 1e-6);
        assert!((again.master_gain_db - patch.master_gain_db).abs() < 1e-6);
        assert_eq!(again.lfos, patch.lfos);
        assert_eq!(again.step, patch.step);
        assert_eq!(again.arp, patch.arp);
        assert_eq!(again.routes, patch.routes);
    }

    #[test]
    fn a_helm_file_round_trips_through_the_host_writer() {
        let root = test_folder();
        let path = root.path().join("sample.helm");
        let patch = patch_from_helm(SAMPLE).expect("the sample patch");
        write_patch_file(&path, &patch).expect("the patch file");
        let loaded = read_patch_file(&path).expect("the saved patch");
        assert_eq!(loaded.name, patch.name);
        assert_eq!(loaded.routes, patch.routes);
    }

    #[test]
    fn a_bank_imports_into_user_folders_and_exports_again() {
        let root = test_folder();
        let paths = Paths::under("vn-core-demo", root.path());
        let bank_path = root.path().join("test.helmbank");
        {
            let file = File::create(&bank_path).expect("the bank file");
            let mut writer = ZipWriter::new(file);
            let options = SimpleFileOptions::default();
            writer
                .start_file("User Patches/Leads/First.helm", options)
                .expect("the first entry");
            writer.write_all(SAMPLE.as_bytes()).expect("the first patch");
            writer
                .start_file("User Patches/Bass/Second.helm", options)
                .expect("the second entry");
            writer
                .write_all(SAMPLE.replacen("Sample Lead", "Second", 1).as_bytes())
                .expect("the second patch");
            writer.finish().expect("the archive");
        }
        let imported = import_bank_file(&bank_path, &paths).expect("the import");
        assert_eq!(imported, 2);
        let patches = patches::user_patches(&paths).expect("the user bank");
        assert_eq!(patches.len(), 2);
        let first = patches
            .iter()
            .find(|patch| patch.name == "Sample Lead")
            .expect("the first patch");
        assert_eq!(first.folder, "Leads");
        let second = patches
            .iter()
            .find(|patch| patch.name == "Second")
            .expect("the second patch");
        assert_eq!(second.folder, "Bass");
        let catalogue = patches::catalogue(&paths);
        assert_eq!(
            catalogue
                .iter()
                .find(|entry| entry.name == "Sample Lead")
                .map(|entry| entry.folder.as_str()),
            Some("Leads")
        );

        let out = root.path().join("out.helmbank");
        let exported = export_bank_file(&out, &paths).expect("the export");
        assert_eq!(exported, 2);
        let file = File::open(&out).expect("the exported archive");
        let archive = ZipArchive::new(file).expect("a ZIP archive");
        assert!(
            (0..archive.len()).any(|index| {
                archive
                    .name_for_index(index)
                    .is_some_and(|name| name.contains("User Patches/Leads/"))
            }),
            "the folder is preserved in the exported bank"
        );
    }

    #[test]
    fn an_invalid_document_is_refused_without_changing_a_bank() {
        assert!(patch_from_helm("not json").is_err());
        assert!(patch_from_helm("{}").is_err());
    }

    fn test_folder() -> tempfile::TempDir {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        std::fs::create_dir_all(&root).expect("the workspace's temporary folder");
        tempfile::Builder::new()
            .prefix("vn-helm-")
            .tempdir_in(root)
            .expect("a temporary directory")
    }
}
