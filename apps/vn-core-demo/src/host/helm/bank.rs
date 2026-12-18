//! Helm bank files: the ZIP archive reader/writer and the archive path helpers it uses.
//! A bank is a folder of `.helm` patches; the imports are bounded by count and byte size.

use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

use vn_platform::paths::Paths;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::patches;

use super::*;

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

/// A single safe ZIP path component: no separators, control characters or dot-only names.
pub(crate) fn archive_component(text: &str, fallback: &str) -> String {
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

pub(crate) fn folder_from_entry(entry: &str) -> String {
    let path = Path::new(entry);
    path.parent()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty() && name != ".")
        .unwrap_or_default()
}

pub(crate) fn stem_from_entry(entry: &str) -> String {
    Path::new(entry)
        .file_stem()
        .and_then(|name| name.to_str())
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Imported Helm patch".to_owned())
}
