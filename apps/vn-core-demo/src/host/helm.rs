//! The Helm patch and bank exchange.
//!
//! The public file entry points stay here; the route/patch conversion lives in `convert`, its
//! name and waveform vocabulary in `mapping`, and the ZIP bank reader/writer in `bank`. The
//! public names are re-exported so the host API does not move.

use std::path::{Path, PathBuf};

use vn_platform::paths::Paths;

use crate::audio::SynthPatch;

use super::patches;

mod bank;
mod convert;
mod mapping;

pub use bank::{export_bank_file, import_bank_file};
pub use convert::{patch_from_helm, patch_to_helm};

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

#[cfg(test)]
mod tests {

    use super::*;
    use std::fs::File;
    use std::io::Write;
    use std::path::Path;

    use serde_json::Value;
    use vn_audio::VoiceMode;
    use vn_platform::paths::Paths;
    use zip::write::SimpleFileOptions;
    use zip::{ZipArchive, ZipWriter};

    use super::patches;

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
