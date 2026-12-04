//! A file that may be absent, valid, or present and wrong.
//!
//! Every settings-like file in the suite has the same three outcomes, and the third one
//! is the important one: a corrupt file is *reported*, then replaced in memory by
//! defaults, so the window opens and the person can fix it. Treating corruption as a
//! fatal error would lock someone out of their own application over one bad byte.

/// How a value was obtained.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadState {
    /// The file did not exist; this is the default.
    Missing,
    /// The file was read and parsed.
    Loaded,
    /// The file existed but could not be read or parsed; the value is the default and
    /// the sentence says what was wrong.
    Invalid(String),
}

/// A value together with how it was obtained.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Load<T> {
    /// The value itself — the parsed file, or the default when there was none.
    pub value: T,
    /// How the value was obtained.
    pub state: LoadState,
}

impl<T> Load<T> {
    /// The default, because there was no file.
    #[must_use]
    pub fn missing(default: T) -> Self {
        Self {
            value: default,
            state: LoadState::Missing,
        }
    }

    /// The value read from the file.
    #[must_use]
    pub fn loaded(value: T) -> Self {
        Self {
            value,
            state: LoadState::Loaded,
        }
    }

    /// The default, because the file could not be used.
    #[must_use]
    pub fn invalid(why: impl Into<String>, default: T) -> Self {
        Self {
            value: default,
            state: LoadState::Invalid(why.into()),
        }
    }

    /// Whether the file was read as it stands.
    #[must_use]
    pub fn is_loaded(&self) -> bool {
        matches!(self.state, LoadState::Loaded)
    }

    /// Whether the file existed and could not be used.
    #[must_use]
    pub fn is_invalid(&self) -> bool {
        matches!(self.state, LoadState::Invalid(_))
    }

    /// The sentence a window shows, when there is one to show.
    #[must_use]
    pub fn warning(&self) -> Option<&str> {
        match &self.state {
            LoadState::Invalid(why) => Some(why.as_str()),
            LoadState::Missing | LoadState::Loaded => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_is_the_default_and_says_nothing() {
        let load = Load::missing(7_u32);
        assert_eq!(load.value, 7);
        assert!(!load.is_loaded());
        assert!(!load.is_invalid());
        assert_eq!(load.warning(), None);
    }

    #[test]
    fn a_corrupt_file_is_reported_and_still_usable() {
        let load = Load::invalid("expected a table", 7_u32);
        assert_eq!(load.value, 7);
        assert!(load.is_invalid());
        assert_eq!(load.warning(), Some("expected a table"));
    }
}
