//! The one sentence a window shows about what just happened.
//!
//! A notice is not a dialog: it does not block, it does not require an answer, and it
//! disappears. What it does carry is a *tone*, because "saved" and "the disk is full"
//! are not the same kind of sentence and should not be drawn in the same colour.

/// What a notice is telling the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    /// Good news: it worked.
    Ok,
    /// Something to look at, later.
    Warn,
    /// Something is wrong.
    Danger,
    /// Unremarkable information.
    #[default]
    Slate,
    /// Not applicable, or not yet known.
    Na,
    /// A link, a selection, a primary action.
    Accent,
}

impl Tone {
    /// The tone of a failure, which is the one every caller gets right by construction.
    #[must_use]
    pub fn of(error: &dyn std::fmt::Display) -> Self {
        let _ = error;
        Self::Danger
    }
}

/// A sentence about something that has just happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// The sentence itself, in the person's language.
    pub text: String,
    /// How it should read.
    pub tone: Tone,
}

impl Notice {
    /// An informational notice.
    #[must_use]
    pub fn info(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: Tone::Slate,
        }
    }

    /// A notice that says something worked.
    #[must_use]
    pub fn ok(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: Tone::Ok,
        }
    }

    /// A notice that says something needs attention.
    #[must_use]
    pub fn warn(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: Tone::Warn,
        }
    }

    /// A notice that says something failed.
    #[must_use]
    pub fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: Tone::Danger,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_carries_its_tone() {
        assert_eq!(Notice::error("no disk").tone, Tone::Danger);
        assert_eq!(Notice::ok("saved").tone, Tone::Ok);
        assert_eq!(Notice::info("ready").tone, Tone::Slate);
    }

    #[test]
    fn the_default_tone_is_the_quiet_one() {
        assert_eq!(Tone::default(), Tone::Slate);
    }
}
