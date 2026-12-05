//! The words the chrome draws.
//!
//! The shell owns the frame, and a frame has copy: the theme switch, the privacy line,
//! the dismiss chip. That copy is English here, because the reference application is;
//! an application whose window speaks another language supplies a [`Labels`] value and
//! keeps its own words. Nothing else in the chrome is hard-coded.

/// The sentences and words a window's chrome draws.
///
/// A value, not a translation system: every field is a `&'static str`, so a theme cannot
/// allocate, a label cannot change at runtime, and an application that wants Portuguese
/// writes six strings rather than forking the chrome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Labels {
    /// The theme switch, when the window is dark and the switch offers light.
    pub theme_light: &'static str,
    /// The theme switch, when the window is light and the switch offers dark.
    pub theme_dark: &'static str,
    /// The chip that closes a notice.
    pub dismiss: &'static str,
    /// The chip that closes a modal.
    pub close: &'static str,
    /// The rail foot's promise: where the data stays.
    pub privacy: &'static str,
    /// The second rail-foot line: the version and the no-telemetry promise.
    pub telemetry: &'static str,
}

impl Labels {
    /// The suite's own words.
    pub const ENGLISH: Self = Self {
        theme_light: "light",
        theme_dark: "dark",
        dismiss: "dismiss",
        close: "close",
        privacy: "Data stays on this computer",
        telemetry: "local only, no telemetry",
    };
}

impl Default for Labels {
    fn default() -> Self {
        Self::ENGLISH
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_label_says_something() {
        // An empty label is an invisible control: the chip still takes the click, and
        // nothing on screen says what it does.
        for label in [
            Labels::ENGLISH.theme_light,
            Labels::ENGLISH.theme_dark,
            Labels::ENGLISH.dismiss,
            Labels::ENGLISH.close,
            Labels::ENGLISH.privacy,
            Labels::ENGLISH.telemetry,
        ] {
            assert!(!label.trim().is_empty());
        }
    }

    #[test]
    fn the_default_is_the_suite_s_english() {
        assert_eq!(Labels::default(), Labels::ENGLISH);
    }
}
