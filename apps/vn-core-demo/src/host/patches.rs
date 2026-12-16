//! The Synth patch bank on disk.
//!
//! The bank is one JSON file under the application's data folder. A save reads the bank first,
//! updates one named patch and writes the whole file atomically; a damaged bank is reported and
//! left alone rather than overwritten. The page never touches this file: it sends an
//! [`Action`](crate::action::Action) and the shell calls here.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use vn_platform::paths::Paths;

use crate::audio::SynthPatch;

/// The bank file format version.
pub const BANK_VERSION: u32 = 1;

/// One on-disk bank.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct PatchBank {
    version: u32,
    patches: Vec<SynthPatch>,
}

impl PatchBank {
    fn valid_version(&self) -> bool {
        self.version <= BANK_VERSION
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .patches
            .iter()
            .map(|patch| patch.name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .collect();
        names.sort();
        names.dedup();
        names
    }
}

/// The folder the bank lives in.
#[must_use]
pub fn dir(paths: &Paths) -> PathBuf {
    paths.data_dir.join("patches")
}

/// The bank file.
#[must_use]
pub fn bank_path(paths: &Paths) -> PathBuf {
    dir(paths).join("bank.json")
}

fn read_bank(paths: &Paths) -> Result<PatchBank, String> {
    let path = bank_path(paths);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(PatchBank {
                version: BANK_VERSION,
                patches: Vec::new(),
            });
        }
        Err(error) => return Err(format!("could not read {}: {error}", path.display())),
    };
    let bank: PatchBank =
        serde_json::from_str(&text).map_err(|error| format!("not a patch bank: {error}"))?;
    if !bank.valid_version() {
        return Err(format!(
            "this bank is version {}; this build reads up to version {BANK_VERSION}",
            bank.version
        ));
    }
    Ok(bank)
}

/// The patch names currently in the bank, sorted.
///
/// A missing or damaged bank reads as empty so the browser still opens; a later save reports
/// the damaged file instead of replacing it.
#[must_use]
pub fn list(paths: &Paths) -> Vec<String> {
    read_bank(paths).map(|bank| bank.names()).unwrap_or_default()
}

/// Read one named patch.
///
/// # Errors
///
/// Returns a sentence when the bank cannot be read, the patch is absent, or the document is
/// newer than this build.
pub fn load(paths: &Paths, name: &str) -> Result<SynthPatch, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("the patch name is empty".to_owned());
    }
    let bank = read_bank(paths)?;
    let Some(patch) = bank
        .patches
        .iter()
        .find(|patch| patch.name.trim() == name)
        .cloned()
    else {
        return Err(format!("no patch named {name:?}"));
    };
    if patch.version > crate::audio::PATCH_VERSION {
        return Err(format!(
            "this patch is version {}; this build reads up to version {}",
            patch.version,
            crate::audio::PATCH_VERSION
        ));
    }
    Ok(patch)
}

/// Save one patch by name, replacing an existing patch with the same name.
///
/// # Errors
///
/// Returns a sentence when the name is empty, the bank is damaged or unreadable, the folder
/// cannot be created, or the file cannot be written.
pub fn save(paths: &Paths, mut patch: SynthPatch) -> Result<(), String> {
    let name = patch.name.trim().to_owned();
    if name.is_empty() {
        return Err("the patch name is empty".to_owned());
    }
    patch.name = name.clone();
    let mut bank = read_bank(paths)?;
    bank.version = BANK_VERSION;
    if let Some(existing) = bank
        .patches
        .iter_mut()
        .find(|existing| existing.name.trim() == name)
    {
        *existing = patch;
    } else {
        bank.patches.push(patch);
    }
    bank.patches.sort_by(|left, right| left.name.cmp(&right.name));
    let json = serde_json::to_string_pretty(&bank)
        .map_err(|error| format!("could not write the patch bank: {error}"))?;
    std::fs::create_dir_all(dir(paths))
        .map_err(|error| format!("could not make the patches folder: {error}"))?;
    vn_platform::store::write_atomic(&bank_path(paths), json.as_bytes())
        .map_err(|error| format!("could not write the patch bank: {error}"))
}

/// The version stamped on a saved Synth patch is checked by [`load`] and
/// [`crate::audio::PATCH_VERSION`]; see the tests below.
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;

    fn paths_in(folder: &Path) -> Paths {
        Paths::under("vn-core-demo", folder)
    }

    /// A temporary folder under the workspace target, like the other host tests, so a
    /// machine with a restricted system temp folder still runs the bank tests.
    fn a_folder() -> tempfile::TempDir {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        fs::create_dir_all(&root).expect("the workspace's temporary folder");
        tempfile::Builder::new()
            .prefix("vn-patches-")
            .tempdir_in(root)
            .expect("a temporary directory")
    }

    #[test]
    fn a_missing_bank_lists_nothing_and_a_saved_patch_survives_a_round_trip() {
        let root = a_folder();
        let paths = paths_in(root.path());
        assert!(list(&paths).is_empty());
        let patch = SynthPatch {
            name: "Warm pad".to_owned(),
            filter_cutoff_hz: 432.0,
            ..SynthPatch::default()
        };
        save(&paths, patch.clone()).expect("the patch saves");
        assert_eq!(list(&paths), ["Warm pad"]);
        assert_eq!(load(&paths, "Warm pad").expect("the patch loads"), patch);
    }

    #[test]
    fn saving_the_same_name_replaces_it_and_sorting_is_stable() {
        let root = a_folder();
        let paths = paths_in(root.path());
        let first = SynthPatch {
            name: "Zed".to_owned(),
            ..SynthPatch::default()
        };
        save(&paths, first).expect("the first patch");
        let second = SynthPatch {
            name: "Alpha".to_owned(),
            ..SynthPatch::default()
        };
        save(&paths, second).expect("the second patch");
        let replaced = SynthPatch {
            name: "Zed".to_owned(),
            filter_cutoff_hz: 900.0,
            ..SynthPatch::default()
        };
        save(&paths, replaced).expect("the replacement");
        assert_eq!(list(&paths), ["Alpha", "Zed"]);
        assert_eq!(
            load(&paths, "Zed").expect("the replacement").filter_cutoff_hz,
            900.0
        );
    }

    #[test]
    fn a_damaged_bank_is_reported_and_left_alone() {
        let root = a_folder();
        let paths = paths_in(root.path());
        fs::create_dir_all(dir(&paths)).expect("the patches folder");
        fs::write(bank_path(&paths), b"{not json").expect("the damaged bank");
        assert!(list(&paths).is_empty());
        let patch = SynthPatch {
            name: "Safe".to_owned(),
            ..SynthPatch::default()
        };
        assert!(save(&paths, patch).is_err());
        assert_eq!(
            fs::read_to_string(bank_path(&paths)).expect("the damaged bank"),
            "{not json"
        );
    }

    #[test]
    fn a_document_newer_than_the_build_is_refused() {
        let root = a_folder();
        let paths = paths_in(root.path());
        let patch = SynthPatch {
            name: "Future".to_owned(),
            version: crate::audio::PATCH_VERSION + 1,
            ..SynthPatch::default()
        };
        assert!(save(&paths, patch).is_ok());
        assert!(load(&paths, "Future").is_err());
    }
}
