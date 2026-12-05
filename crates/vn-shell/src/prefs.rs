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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowPrefs {
    /// The slug of the screen that was open.
    pub screen: String,
    /// Whether the window was dark.
    pub dark: bool,
}

impl Default for WindowPrefs {
    /// The suite opens dark.
    ///
    /// The four applications draw a dark window on a new profile, and the reference
    /// application has to be the same first frame they open with: a template that opened
    /// light would make every screenshot and every test of the first frame disagree with
    /// the products. A person who wants light chooses it, and the choice is what is
    /// persisted; this is only the value before any choice exists.
    fn default() -> Self {
        Self {
            screen: String::new(),
            dark: true,
        }
    }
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
    fn a_new_profile_opens_dark() {
        // The first frame is the one a new profile sees, and the suite's four
        // applications and the reference application open it dark. A default of light
        // would make the template the odd one out.
        assert!(WindowPrefs::default().dark);
    }

    #[test]
    fn a_light_choice_survives_a_restart() {
        // The default is dark, so the light case is the one that has to be written and
        // read back rather than assumed from the default.
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("prefs.json");
        let mut prefs = Prefs::load(&path);
        prefs.set(WindowPrefs {
            screen: "log".to_owned(),
            dark: false,
        });
        prefs.save().expect("save");
        let reloaded = Prefs::load(&path);
        assert!(!reloaded.value().dark);
        assert_eq!(reloaded.value().screen, "log");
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
