//! The Synth patch bank on disk and the embedded factory bank.
//!
//! The user bank is one JSON file under the application's data folder. A save reads the bank
//! first, updates one named patch and writes the whole file atomically; a damaged bank is
//! reported and left alone rather than overwritten. The embedded factory bank is read-only: the
//! browser lists its names beside the user's patches, and a user patch with the same name
//! shadows the factory version. The page never touches these files: it sends an
//! [`Action`](crate::action::Action) and the shell calls here.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use vn_platform::paths::Paths;

use crate::audio::{PatchEntry, SynthPatch};

/// The bank file format version.
pub const BANK_VERSION: u32 = 1;

/// The original factory patches shipped with the reference application.
///
/// The file is the source of truth for the presets; embedding it keeps the browser usable
/// from any working directory and without an installation step.
const FACTORY_BANK_JSON: &str = include_str!("../../../../presets/factory.json");

/// The factory patches' attribution when the embedded document does not record one.
const FACTORY_AUTHOR: &str = "vecnode";
/// The licence the embedded factory bank ships under.
const FACTORY_LICENSE: &str = "AGPL-3.0-only";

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

    #[cfg(test)]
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

fn read_factory() -> Result<PatchBank, String> {
    let mut bank: PatchBank = serde_json::from_str(FACTORY_BANK_JSON)
        .map_err(|error| format!("the embedded factory bank is not valid: {error}"))?;
    if !bank.valid_version() {
        return Err(format!(
            "the embedded factory bank is version {}; this build reads up to version {BANK_VERSION}",
            bank.version
        ));
    }
    for patch in &mut bank.patches {
        patch.upgrade();
        if patch.author.trim().is_empty() {
            patch.author = FACTORY_AUTHOR.to_owned();
        }
        if patch.license.trim().is_empty() {
            patch.license = FACTORY_LICENSE.to_owned();
        }
    }
    Ok(bank)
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
    let mut bank: PatchBank =
        serde_json::from_str(&text).map_err(|error| format!("not a patch bank: {error}"))?;
    if !bank.valid_version() {
        return Err(format!(
            "this bank is version {}; this build reads up to version {BANK_VERSION}",
            bank.version
        ));
    }
    for patch in &mut bank.patches {
        patch.upgrade();
    }
    Ok(bank)
}

/// The patch catalogue: every available name with its bank membership, sorted by name.
///
/// The embedded factory patches and the user bank are merged into one entry per name; a user
/// patch that shares a factory name marks both banks. A missing or damaged user bank still
/// leaves the factory names visible so the browser opens; a later save reports the damaged file
/// instead of replacing it.
#[must_use]
pub fn catalogue(paths: &Paths) -> Vec<PatchEntry> {
    let mut entries: BTreeMap<String, PatchEntry> = BTreeMap::new();
    if let Ok(factory) = read_factory() {
        for patch in factory.patches {
            let name = patch.name.trim().to_owned();
            if name.is_empty() {
                continue;
            }
            let folder = patch.folder;
            let entry = entries.entry(name.clone()).or_insert_with(|| PatchEntry {
                name,
                factory: false,
                user: false,
                folder: folder.clone(),
            });
            entry.factory = true;
            if entry.folder.is_empty() {
                entry.folder = folder;
            }
        }
    }
    if let Ok(user) = read_bank(paths) {
        for patch in user.patches {
            let name = patch.name.trim().to_owned();
            if name.is_empty() {
                continue;
            }
            let folder = patch.folder.trim().to_owned();
            let entry = entries.entry(name.clone()).or_insert_with(|| PatchEntry {
                name,
                factory: false,
                user: false,
                folder: folder.clone(),
            });
            entry.user = true;
            entry.folder = folder;
        }
    }
    entries.into_values().collect()
}

/// The patch names currently available, sorted and without duplicates.
///
/// The embedded factory patches and the user bank are merged. A missing or damaged user bank
/// still leaves the factory names visible so the browser opens; a later save reports the damaged
/// file instead of replacing it. The application now reads [`catalogue`] instead; this name-only
/// view remains for the bank tests.
#[cfg(test)]
#[must_use]
pub fn list(paths: &Paths) -> Vec<String> {
    catalogue(paths).into_iter().map(|entry| entry.name).collect()
}

fn check_version(patch: &SynthPatch) -> Result<(), String> {
    if patch.version > crate::audio::PATCH_VERSION {
        return Err(format!(
            "this patch is version {}; this build reads up to version {}",
            patch.version,
            crate::audio::PATCH_VERSION
        ));
    }
    Ok(())
}

/// Read one named patch, preferring the user bank over the factory bank.
///
/// # Errors
///
/// Returns a sentence when the user bank is damaged, the patch is absent from both banks, or
/// the document is newer than this build.
pub fn load(paths: &Paths, name: &str) -> Result<SynthPatch, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("the patch name is empty".to_owned());
    }
    let user = read_bank(paths);
    if let Ok(bank) = &user
        && let Some(patch) = bank.patches.iter().find(|patch| patch.name.trim() == name)
    {
        check_version(patch)?;
        let mut patch = patch.clone();
        patch.upgrade();
        return Ok(patch);
    }
    let factory = read_factory()?;
    if let Some(patch) = factory.patches.iter().find(|patch| patch.name.trim() == name) {
        check_version(patch)?;
        let mut patch = patch.clone();
        patch.upgrade();
        return Ok(patch);
    }
    user?;
    Err(format!("no patch named {name:?}"))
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
    patch.upgrade();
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

/// Merge a group of patches into the user bank in one atomic write.
///
/// Later documents with the same name replace earlier ones. Empty names are skipped, and the
/// returned count is how many documents were written.
///
/// # Errors
///
/// Returns a sentence when the bank is damaged, the folder cannot be created, or the file
/// cannot be written.
pub fn merge(paths: &Paths, patches: Vec<SynthPatch>) -> Result<usize, String> {
    let mut bank = read_bank(paths)?;
    bank.version = BANK_VERSION;
    let mut written = 0;
    for mut patch in patches {
        let name = patch.name.trim().to_owned();
        if name.is_empty() {
            continue;
        }
        patch.name = name.clone();
        patch.upgrade();
        if let Some(existing) = bank
            .patches
            .iter_mut()
            .find(|existing| existing.name.trim() == name)
        {
            *existing = patch;
        } else {
            bank.patches.push(patch);
        }
        written += 1;
    }
    if written == 0 {
        return Ok(0);
    }
    bank.patches.sort_by(|left, right| left.name.cmp(&right.name));
    let json = serde_json::to_string_pretty(&bank)
        .map_err(|error| format!("could not write the patch bank: {error}"))?;
    std::fs::create_dir_all(dir(paths))
        .map_err(|error| format!("could not make the patches folder: {error}"))?;
    vn_platform::store::write_atomic(&bank_path(paths), json.as_bytes())
        .map_err(|error| format!("could not write the patch bank: {error}"))?;
    Ok(written)
}

/// Every patch in the user's on-disk bank, or an empty list when no bank exists yet.
///
/// # Errors
///
/// Returns a sentence when the user bank is damaged or unreadable.
pub fn user_patches(paths: &Paths) -> Result<Vec<SynthPatch>, String> {
    Ok(read_bank(paths)?.patches)
}

/// Delete one user patch by name.
///
/// Factory patches are read-only, so deleting one of their names is refused even when no user
/// patch shadows it. The user bank is rewritten atomically only after the patch is found.
///
/// # Errors
///
/// Returns a sentence when the name is empty, the patch is absent, the name belongs to the
/// factory bank, the bank is damaged or the file cannot be written.
pub fn delete(paths: &Paths, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("the patch name is empty".to_owned());
    }
    let mut bank = read_bank(paths)?;
    let before = bank.patches.len();
    bank.patches.retain(|patch| patch.name.trim() != name);
    if bank.patches.len() == before {
        let factory_has = read_factory()
            .map(|bank| bank.patches.iter().any(|patch| patch.name.trim() == name))
            .unwrap_or(false);
        if factory_has {
            return Err(format!(
                "{name:?} is a factory patch; the factory bank is read-only."
            ));
        }
        return Err(format!("no saved patch named {name:?}."));
    }
    bank.version = BANK_VERSION;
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
    fn a_missing_bank_lists_the_factory_patches_and_a_saved_patch_survives_a_round_trip() {
        let root = a_folder();
        let paths = paths_in(root.path());
        assert!(list(&paths).len() >= 20);
        let patch = SynthPatch {
            name: "Warm pad".to_owned(),
            filter_cutoff_hz: 432.0,
            ..SynthPatch::default()
        };
        save(&paths, patch.clone()).expect("the patch saves");
        let names = list(&paths);
        assert!(names.contains(&"Warm pad".to_owned()));
        assert_eq!(load(&paths, "Warm pad").expect("the patch loads"), patch);
    }

    #[test]
    fn the_catalogue_marks_factory_and_user_membership() {
        let root = a_folder();
        let paths = paths_in(root.path());
        let factory = read_factory()
            .expect("the factory bank")
            .names()
            .into_iter()
            .next()
            .expect("a factory patch");
        let entry = catalogue(&paths)
            .into_iter()
            .find(|entry| entry.name == factory)
            .expect("the factory name is catalogued");
        assert!(entry.factory && !entry.user, "factory-only entry: {entry:?}");

        let user = SynthPatch {
            name: "Warm pad".to_owned(),
            ..SynthPatch::default()
        };
        save(&paths, user).expect("the user patch saves");
        let entry = catalogue(&paths)
            .into_iter()
            .find(|entry| entry.name == "Warm pad")
            .expect("the user name is catalogued");
        assert!(entry.user && !entry.factory, "user-only entry: {entry:?}");

        let shadow = SynthPatch {
            name: factory.clone(),
            ..SynthPatch::default()
        };
        save(&paths, shadow).expect("the shadowing patch saves");
        let entry = catalogue(&paths)
            .into_iter()
            .find(|entry| entry.name == factory)
            .expect("the shadowed name is catalogued once");
        assert!(
            entry.factory && entry.user,
            "both banks own the shadowed name: {entry:?}"
        );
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
        let names = list(&paths);
        assert!(names.windows(2).all(|pair| pair[0] <= pair[1]));
        assert!(names.contains(&"Alpha".to_owned()));
        assert!(names.contains(&"Zed".to_owned()));
        assert_eq!(
            load(&paths, "Zed").expect("the replacement").filter_cutoff_hz,
            900.0
        );
    }

    #[test]
    fn deleting_a_user_patch_removes_it_and_factory_patches_are_refused() {
        let root = a_folder();
        let paths = paths_in(root.path());
        let factory_name = read_factory()
            .expect("the factory bank")
            .names()
            .into_iter()
            .next()
            .expect("at least one factory patch");
        let patch = SynthPatch {
            name: "Warm pad".to_owned(),
            ..SynthPatch::default()
        };
        save(&paths, patch).expect("the user patch saves");
        assert!(list(&paths).contains(&"Warm pad".to_owned()));
        delete(&paths, "Warm pad").expect("the user patch deletes");
        assert!(!list(&paths).contains(&"Warm pad".to_owned()));
        let error = delete(&paths, &factory_name).expect_err("a factory name is refused");
        assert!(error.contains("factory"), "unexpected refusal: {error}");
        assert!(delete(&paths, "Missing").is_err());
    }

    #[test]
    fn a_damaged_bank_is_reported_and_left_alone() {
        let root = a_folder();
        let paths = paths_in(root.path());
        fs::create_dir_all(dir(&paths)).expect("the patches folder");
        fs::write(bank_path(&paths), b"{not json").expect("the damaged bank");
        let factory = read_factory().expect("the factory bank");
        assert_eq!(list(&paths), factory.names());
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

    #[test]
    fn an_old_user_bank_is_upgraded_before_a_later_save_writes_it() {
        let root = a_folder();
        let paths = paths_in(root.path());
        fs::create_dir_all(dir(&paths)).expect("the patches folder");
        let mut depths = vec![0.0; 19];
        depths[0] = 1.0;
        depths[4] = 0.5;
        let bank = serde_json::json!({
            "version": BANK_VERSION,
            "patches": [{
                "name": "Old rows",
                "version": 2,
                "matrix_depths": depths,
            }],
        });
        fs::write(
            bank_path(&paths),
            serde_json::to_vec(&bank).expect("the old bank serializes"),
        )
        .expect("the old bank is written");
        let loaded = load(&paths, "Old rows").expect("the old patch loads");
        assert_eq!(loaded.version, crate::audio::PATCH_VERSION);
        assert_eq!(loaded.routes.len(), 2);
        assert_eq!(loaded.routes[0].source, "velocity");
        assert_eq!(loaded.routes[0].target, "amp_gain");
        assert_eq!(loaded.routes[0].depth, 1.0);
        assert_eq!(loaded.routes[1].source, "filter_envelope");
        assert_eq!(loaded.routes[1].target, "cutoff");
        assert_eq!(loaded.routes[1].depth, 0.5);

        save(
            &paths,
            SynthPatch {
                name: "New rows".to_owned(),
                ..SynthPatch::default()
            },
        )
        .expect("a later save rewrites the bank");
        let reloaded = load(&paths, "Old rows").expect("the upgraded patch still loads");
        assert_eq!(reloaded.routes, loaded.routes);
        assert_eq!(reloaded.version, crate::audio::PATCH_VERSION);
    }

    #[test]
    fn every_factory_patch_can_audibly_respond_to_a_velocity_note() {
        let bank = read_factory().expect("the embedded factory bank");
        assert!(bank.patches.len() >= 20);
        for patch in &bank.patches {
            assert!(
                patch
                    .routes
                    .iter()
                    .any(|route| route.source == "velocity" && route.target == "amp_gain"),
                "{} has no velocity-to-amp route and would be silent",
                patch.name
            );
            let routes = patch
                .engine_routes()
                .unwrap_or_else(|error| panic!("{} has invalid routes: {error}", patch.name));
            crate::audio::synth_graph_with_routes(48_000, &routes)
                .unwrap_or_else(|error| panic!("{} cannot build a Synth graph: {error}", patch.name));
        }
    }

    #[test]
    fn the_factory_bank_has_at_least_twenty_named_patches() {
        let bank = read_factory().expect("the factory bank");
        assert!(bank.patches.len() >= 20, "{}", bank.patches.len());
        let names = bank.names();
        assert_eq!(
            names.len(),
            bank.patches.len(),
            "factory patch names must be unique and non-empty"
        );
        let features = vn_audio::RouteFeatures {
            shared_lfos: crate::audio::SYNTH_SHARED_LFOS,
            filter_envelope: true,
            mod_envelope: true,
            poly_lfo: true,
            step_sequencer: true,
            effects: true,
        };
        for patch in &bank.patches {
            assert_eq!(patch.version, crate::audio::PATCH_VERSION);
            assert!(
                patch.routes.iter().any(|route| route.target == "amp_gain"),
                "{} needs an amplitude route",
                patch.name
            );
            assert!(patch.filter_cutoff_hz.is_finite());
            assert!(patch.filter_cutoff_hz >= 20.0 && patch.filter_cutoff_hz <= 20_000.0);
            assert!(patch.envelope.attack_ms.is_finite());
            assert!(patch.master_gain_db.is_finite());
            let routes = patch.engine_routes().expect("factory route keys resolve");
            vn_audio::validate_voice_routes(&routes, features).expect("the factory route list is valid");
        }
    }

    #[test]
    fn factory_patches_load_and_a_saved_patch_shadows_one() {
        let root = a_folder();
        let paths = paths_in(root.path());
        let bank = read_factory().expect("the factory bank");
        let name = bank.names().first().cloned().expect("a factory name");
        let factory = load(&paths, &name).expect("the factory patch loads");
        save(
            &paths,
            SynthPatch {
                name: name.clone(),
                filter_cutoff_hz: 1234.0,
                ..factory
            },
        )
        .expect("a user patch with the same name saves");
        assert_eq!(
            load(&paths, &name)
                .expect("the user patch shadows the factory one")
                .filter_cutoff_hz,
            1234.0
        );
    }

    #[test]
    fn factory_patches_carry_attribution_and_a_saved_patch_keeps_its_metadata() {
        let bank = read_factory().expect("the embedded factory bank");
        for patch in &bank.patches {
            assert_eq!(patch.author, FACTORY_AUTHOR, "{}", patch.name);
            assert_eq!(patch.license, FACTORY_LICENSE, "{}", patch.name);
        }

        let root = a_folder();
        let paths = paths_in(root.path());
        let mut patch = SynthPatch {
            name: "Metadata Round Trip".to_owned(),
            author: "A Composer".to_owned(),
            license: "CC BY 4.0".to_owned(),
            ..SynthPatch::default()
        };
        patch.filter_cutoff_hz = 1234.0;
        save(&paths, patch).expect("the saved patch");
        let loaded = load(&paths, "Metadata Round Trip").expect("the loaded patch");
        assert_eq!(loaded.author, "A Composer");
        assert_eq!(loaded.license, "CC BY 4.0");
        assert_eq!(loaded.filter_cutoff_hz, 1234.0);
    }
}
