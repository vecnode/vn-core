//! Navigation as data.
//!
//! An application's screens are an enum. Implementing this trait is what turns that enum
//! into a rail: the shell iterates [`Screen::ALL`], groups by [`Screen::group`], paints
//! [`Screen::icon`], persists [`Screen::slug`] and binds `Ctrl/Cmd+1..9` to the order.
//!
//! The trait lives in `vn-ui`, not `vn-shell`, because it names no window: an icon, three
//! strings and `Copy + Eq`. That is also what lets a downstream crate implement it for
//! its own enum — Rust's orphan rule refuses an impl of a foreign trait for a foreign
//! type, and every application's screen enum is defined in the application, not here.
//!
//! The slug is the only value with a contract outside the process: it is written to the
//! preferences file, so it must stay stable and must not be translated.

use crate::icons::Icon;

/// One page of an application.
pub trait Screen: Copy + Eq + 'static {
    /// Every screen, in the order the rail shows them (and the keyboard numbers them).
    const ALL: &'static [Self];

    /// The stable, untranslated identifier persisted in the preferences file.
    fn slug(self) -> &'static str;

    /// The rail label.
    fn label(self) -> &'static str;

    /// The sentence under the page heading.
    fn subtitle(self) -> &'static str;

    /// The rail section this screen belongs to; an empty string means no heading.
    fn group(self) -> &'static str {
        ""
    }

    /// The line icon the rail draws.
    fn icon(self) -> Icon {
        Icon::Dashboard
    }

    /// Whether the shell draws the page heading above this screen.
    ///
    /// A screen that is its own surface — a conversation, a canvas, a full-window editor —
    /// says `false` and starts at the top of the page instead of under a title that repeats
    /// what the rail already says.
    fn shows_header(self) -> bool {
        true
    }

    /// Whether this screen may use the whole content width rather than the reading measure.
    ///
    /// The measure is right for prose. A conversation, a table and a canvas are not prose,
    /// and a page that is centred at eight hundred points on a wide screen looks like a
    /// document someone forgot to finish.
    fn fills_width(self) -> bool {
        false
    }

    /// The screen a saved slug names, when it still exists.
    ///
    /// A slug that no longer matches any screen is not an error: a page was removed and
    /// the window opens on its first screen.
    fn from_slug(slug: &str) -> Option<Self>
    where
        Self: Sized,
    {
        Self::ALL.iter().copied().find(|screen| screen.slug() == slug)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum TestScreen {
        One,
        Two,
    }

    impl Screen for TestScreen {
        const ALL: &'static [Self] = &[Self::One, Self::Two];

        fn slug(self) -> &'static str {
            match self {
                Self::One => "one",
                Self::Two => "two",
            }
        }

        fn label(self) -> &'static str {
            match self {
                Self::One => "One",
                Self::Two => "Two",
            }
        }

        fn subtitle(self) -> &'static str {
            ""
        }
    }

    #[test]
    fn a_saved_slug_resolves() {
        assert_eq!(TestScreen::from_slug("two"), Some(TestScreen::Two));
        assert_eq!(TestScreen::from_slug("gone"), None);
    }

    #[test]
    fn every_screen_has_a_unique_slug() {
        for (index, screen) in TestScreen::ALL.iter().enumerate() {
            assert!(
                !TestScreen::ALL[..index]
                    .iter()
                    .any(|other| other.slug() == screen.slug()),
                "duplicate slug {}",
                screen.slug()
            );
        }
    }
}
