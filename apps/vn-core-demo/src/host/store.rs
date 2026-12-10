//! The configuration file, and the one line this program appends to its log.
//!
//! The file is `config.json` in the folder the window already proved it can write, and it is
//! read and written through [`JsonFile`]: the atomic replace, the read-only detection and the
//! corrupt-file report all come from `vn-platform`, so there is one implementation of each.
//!
//! The ported product kept its settings at `<config_dir>/vn/config.toml`, because the CLI era
//! put them there. That path belonged to an application this one replaces, and a retired
//! binary's folder is not the place a new one writes: the demo owns its own data folder, and
//! the settings move with it.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use vn_platform::store::JsonFile;

use crate::domain::settings::AppConfig;
use crate::host::paths::Paths;

/// The configuration file and the values that were read from it.
#[derive(Debug, Clone)]
pub struct Loaded {
    /// The file itself, for `--diagnose`.
    pub path: PathBuf,
    /// Its contents: the defaults when there was no file, or when it could not be used.
    pub config: AppConfig,
    /// A sentence when the file could not be read as a configuration.
    pub note: Option<String>,
}

/// Read the configuration, falling back to the defaults with a note.
///
/// A corrupt file is reported and replaced *in memory*, the way every settings-shaped file in
/// the suite is: the window opens, the person can fix it, and the next save writes a good one.
#[must_use]
pub fn load(paths: &Paths) -> Loaded {
    let file: JsonFile<AppConfig> = JsonFile::new(paths.data_file("config.json"));
    let loaded = file.load();
    Loaded {
        path: file.path().to_path_buf(),
        note: loaded.warning().map(str::to_owned),
        config: loaded.value,
    }
}

/// Write the configuration back.
///
/// # Errors
///
/// The file cannot be replaced.
pub fn save(paths: &Paths, config: &AppConfig) -> anyhow::Result<PathBuf> {
    let file: JsonFile<AppConfig> = JsonFile::new(paths.data_file("config.json"));
    file.save(config)
        .map_err(|error| anyhow::anyhow!("could not write {}: {error}", file.path().display()))?;
    Ok(file.path().to_path_buf())
}

/// Replace a file atomically.
///
/// # Errors
///
/// The temporary file cannot be written, synced or renamed into place.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    vn_platform::store::write_atomic(path, bytes)
        .map_err(|error| anyhow::anyhow!("could not replace {}: {error}", path.display()))
}

/// The current Unix time in seconds.
#[must_use]
pub fn now_unix() -> i64 {
    vn_platform::store::now_unix()
}

/// The current time as an ISO-8601 string.
#[must_use]
pub fn now_iso() -> String {
    vn_core::time::format_unix(now_unix())
}

/// Append one line to the activity log, creating the folder and file when needed.
///
/// # Errors
///
/// The folder or the file cannot be opened.
pub fn append_log(paths: &Paths, line: &str) -> anyhow::Result<()> {
    fs::create_dir_all(&paths.log_dir)?;
    let path = paths.log_dir.join("vn-core-demo.log");
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|error| anyhow::anyhow!("could not open {}: {error}", path.display()))?;
    writeln!(file, "{line}")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_configuration_is_the_default_with_no_note() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        let paths = Paths::resolve(None, None).with_data_dir(root.join("cfg"));
        let loaded = load(&paths);
        assert_eq!(loaded.config, AppConfig::default());
        assert!(loaded.note.is_none());
    }

    #[test]
    fn a_saved_configuration_is_read_back() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        let data = root.join("cfg-roundtrip");
        let _ = fs::create_dir_all(&data);
        let paths = Paths::resolve(None, None).with_data_dir(data);
        let mut config = AppConfig::default();
        config.ui.theme = crate::domain::settings::Theme::Dark;
        save(&paths, &config).expect("a saved configuration");
        let loaded = load(&paths);
        assert_eq!(loaded.config.ui.theme, crate::domain::settings::Theme::Dark);
        assert!(loaded.note.is_none());
    }
}
