//! Opening a URL or a folder: the platform's opener, plus this application's browser
//! preference.
//!
//! [`vn_platform::open`] owns the platform invocations, the window-less spawn and the URL
//! allow-list that keeps a string from reaching a shell. What stays here is the one policy
//! the Settings page offers: Chrome when the person asked for it and it is installed, the
//! operating system's default otherwise. A folder goes through the same opener, and a
//! path that does not exist is a sentence rather than an operating-system error.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::domain::settings::BrowserPreference;

/// Open a URL.
///
/// Chrome is preferred when the person asked for it and it is installed; the OS default
/// is the fallback. A missing browser is a sentence, not a panic.
///
/// # Errors
///
/// The URL is not one this application opens, or no browser could be started.
pub fn open_url(url: &str, preference: BrowserPreference) -> anyhow::Result<()> {
    vn_platform::open::validate_url(url).map_err(anyhow::Error::from)?;
    if preference == BrowserPreference::Chrome
        && let Some(chrome) = chrome_path()
    {
        spawn(&chrome, &[url])?;
        return Ok(());
    }
    vn_platform::open::open_url(url).map_err(anyhow::Error::from)
}

/// Open a file or a folder with the OS handler.
///
/// # Errors
///
/// The path does not exist, or no handler could be started.
pub fn open_path(path: &Path) -> anyhow::Result<()> {
    if !path.exists() {
        anyhow::bail!("Could not find {}.", path.display());
    }
    vn_platform::open::open_path(path).map_err(anyhow::Error::from)
}

/// Reveal a file in the OS file manager.
///
/// # Errors
///
/// No file manager could be started.
pub fn reveal(path: &Path) -> anyhow::Result<()> {
    vn_platform::open::reveal(path).map_err(anyhow::Error::from)
}

/// The Chrome executable, when it is installed.
#[must_use]
pub fn chrome_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let candidates = [
            std::env::var("ProgramFiles").ok().map(|root| {
                PathBuf::from(root)
                    .join("Google")
                    .join("Chrome")
                    .join("Application")
                    .join("chrome.exe")
            }),
            std::env::var("ProgramFiles(x86)").ok().map(|root| {
                PathBuf::from(root)
                    .join("Google")
                    .join("Chrome")
                    .join("Application")
                    .join("chrome.exe")
            }),
            std::env::var("LOCALAPPDATA").ok().map(|root| {
                PathBuf::from(root)
                    .join("Google")
                    .join("Chrome")
                    .join("Application")
                    .join("chrome.exe")
            }),
        ];
        candidates.into_iter().flatten().find(|path| path.exists())
    }
    #[cfg(target_os = "linux")]
    {
        for candidate in [
            "google-chrome",
            "google-chrome-stable",
            "chromium",
            "chromium-browser",
        ] {
            if which(candidate) {
                return Some(PathBuf::from(candidate));
            }
        }
        None
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        None
    }
}

/// Start the chosen browser with an argument vector, never through a shell.
fn spawn(program: &Path, args: &[&str]) -> anyhow::Result<()> {
    let program_text = program.display().to_string();
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    crate::host::runner::hide_console(&mut command);
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| anyhow::anyhow!("could not start {program_text}: {error}"))
}

#[cfg(target_os = "linux")]
fn which(program: &str) -> bool {
    Command::new("which")
        .arg(program)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}
