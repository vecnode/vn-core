//! The suite's application shell, on eframe.
//!
//! `vn-ui` draws; this crate owns the window. It is the only crate in the workspace that
//! depends on `eframe`, and it is deliberately generic over an application's own screen
//! enum and action type: the shell decides *where* the chrome goes, the application
//! decides *what* a screen means.
//!
//! An application built on this crate supplies:
//!
//! - an [`meta::AppMeta`] (the brand, the version, the application id);
//! - an enum implementing [`screen::Screen`];
//! - a page callback that draws one screen and returns the actions it wants performed.
//!
//! It does not reimplement the top bar, the rail, the page header, the notice, the theme
//! switch, the title-bar repair, the keyboard map or the scroll reset.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod chrome;
pub mod geometry;
pub mod jobs;
pub mod launch;
pub mod logs;
pub mod meta;
pub mod prefs;

/// Navigation as data — re-exported from `vn-ui`, where an application can implement it.
pub use vn_ui::screen;

pub use chrome::{Chrome, FrameOutput, ShellEvent, View};
pub use jobs::Jobs;
pub use launch::{AppMeta, native_options};
pub use logs::Logs;
pub use prefs::{Prefs, WindowPrefs};
pub use vn_ui::screen::Screen;
