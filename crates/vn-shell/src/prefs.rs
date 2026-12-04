//! What the window remembers between runs.
//!
//! Two values, and they are the two a person notices: which page was open, and whether
//! the window was dark. The file is a [`JsonFile`], so it is written atomically and a
//! corrupt one is reported and replaced by the defaults rather than preventing the window
//! from opening.

use std::path::Path;

use serde::{Deserialize, Serialize};
use vn_platform::store::{JsonFile, StoreError};

/// The preferences a window persists.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowPrefs {
    /// The slug of the screen that was open.
    pub screen: String,
    /// Whether the window was dark.
    pub dark: bool,
}

/// The preferences file and its current value.
#[derive(Debug)]
pub struct Prefs {
    file: JsonFile<WindowPrefs>,
    value: WindowPrefs,
    warning: Option<String>,
}

impl Prefs {
    /// Read the preferences at `path`.
    #[must_use]
    pub fn load(path: impl AsRef<Path>) -> Self {
        let file = JsonFile::<WindowPrefs>::new(path.as_ref());
        let load = file.load();
        Self {
            warning: load.warning().map(str::to_owned),
            value: load.value,
            file,
        }
    }

    /// The value in force.
    #[must_use]
    pub fn value(&self) -> &WindowPrefs {
        &self.value
    }

    /// The sentence to show when the file could not be used, if it could not.
    #[must_use]
    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }

    /// Replace the value in memory.
    pub fn set(&mut self, value: WindowPrefs) {
        self.value = value;
    }

    /// Write the value back.
    ///
    /// # Errors
    ///
    /// The file cannot be replaced.
    pub fn save(&self) -> Result<(), StoreError> {
        self.file.save(&self.value)
    }

    /// The path this file lives at.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.file.path()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_is_the_default() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let prefs = Prefs::load(directory.path().join("prefs.json"));
        assert_eq!(prefs.value(), &WindowPrefs::default());
        assert_eq!(prefs.warning(), None);
    }

    #[test]
    fn a_value_round_trips() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("prefs.json");
        let mut prefs = Prefs::load(&path);
        prefs.set(WindowPrefs {
            screen: "ledger".to_owned(),
            dark: true,
        });
        prefs.save().expect("save");
        let reloaded = Prefs::load(&path);
        assert_eq!(reloaded.value().screen, "ledger");
        assert!(reloaded.value().dark);
    }

    #[test]
    fn a_corrupt_file_is_reported() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("prefs.json");
        std::fs::write(&path, b"[[[").expect("write");
        let prefs = Prefs::load(&path);
        assert!(prefs.warning().is_some());
        assert_eq!(prefs.value(), &WindowPrefs::default());
    }
}
