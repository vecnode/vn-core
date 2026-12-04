//! Opening a URL, a file or a folder in the operating system's own handler.
//!
//! This is a small module with a security rule at its centre. A URL that reaches a shell
//! must be checked first: `start` on Windows and `xdg-open` on Linux both interpret
//! enough syntax that a URL built from an untrusted string could run a command. The
//! rule here is an allow-list of schemes and a refusal of every character a shell gives
//! meaning to. A URL that fails the check is an error the caller can show, not a command
//! that runs.

use std::path::Path;

/// Why something could not be opened.
#[derive(Debug)]
pub enum OpenError {
    /// The URL's scheme is not one this application opens.
    Scheme(String),
    /// The URL contains a character a shell would interpret.
    Unsafe(String),
    /// The program that opens the target could not be started.
    Spawn(std::io::Error),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Scheme(scheme) => write!(formatter, "{scheme:?} is not a scheme this app opens"),
            Self::Unsafe(reason) => write!(formatter, "the link is not safe to open: {reason}"),
            Self::Spawn(error) => write!(formatter, "could not open it: {error}"),
        }
    }
}

impl std::error::Error for OpenError {}

/// The schemes an application of this suite is allowed to hand to the operating system.
const SCHEMES: [&str; 3] = ["http://", "https://", "mailto:"];

/// Check a URL before it is handed to the operating system.
///
/// The opener is invoked with an argument vector, not through a shell, so a query string
/// with `&` or `=` is safe and is allowed. What is refused is the set that would become
/// dangerous the moment someone "fixed" the opener by putting it through a shell —
/// quotes, backslashes, control characters, whitespace and the operator characters — plus
/// any scheme that is not on the allow-list.
///
/// # Errors
///
/// The scheme is not allowed, or the text carries a forbidden character.
pub fn validate_url(url: &str) -> Result<(), OpenError> {
    if url.len() > 2_048 {
        return Err(OpenError::Unsafe("longer than 2048 characters".to_owned()));
    }
    let lower = url.to_ascii_lowercase();
    if !SCHEMES.iter().any(|scheme| lower.starts_with(scheme)) {
        let scheme = lower.split(':').next().unwrap_or("").to_owned();
        return Err(OpenError::Scheme(scheme));
    }
    for forbidden in ['|', ';', '<', '>', '"', '\'', '`', '\\', '\n', '\r', '\0'] {
        if url.contains(forbidden) {
            return Err(OpenError::Unsafe(format!("it contains {forbidden:?}")));
        }
    }
    if url.chars().any(char::is_whitespace) {
        return Err(OpenError::Unsafe("it contains a space".to_owned()));
    }
    Ok(())
}

/// Open a URL in the person's browser.
///
/// # Errors
///
/// The URL fails [`validate_url`], or the opener cannot be started.
pub fn open_url(url: &str) -> Result<(), OpenError> {
    validate_url(url)?;
    spawn(&platform_open_url(url))
}

/// Open a file or folder with its associated application.
///
/// # Errors
///
/// The opener cannot be started.
pub fn open_path(path: &Path) -> Result<(), OpenError> {
    spawn(&platform_open_path(path))
}

/// Show a file in the platform's file manager, selected where that is supported.
///
/// # Errors
///
/// The file manager cannot be started.
pub fn reveal(path: &Path) -> Result<(), OpenError> {
    spawn(&platform_reveal(path))
}

/// A command and its arguments, ready to run.
struct Invocation {
    program: &'static str,
    args: Vec<std::ffi::OsString>,
}

fn spawn(invocation: &Invocation) -> Result<(), OpenError> {
    let mut command = std::process::Command::new(invocation.program);
    command.args(&invocation.args);
    crate::runner::hide_console(&mut command);
    command.spawn().map(|_| ()).map_err(OpenError::Spawn)
}

#[cfg(target_os = "windows")]
fn platform_open_url(url: &str) -> Invocation {
    Invocation {
        program: "rundll32",
        args: vec!["url.dll,FileProtocolHandler".into(), url.into()],
    }
}

#[cfg(target_os = "windows")]
fn platform_open_path(path: &Path) -> Invocation {
    Invocation {
        program: "explorer",
        args: vec![path.as_os_str().to_os_string()],
    }
}

#[cfg(target_os = "windows")]
fn platform_reveal(path: &Path) -> Invocation {
    Invocation {
        program: "explorer",
        args: vec![format!("/select,{}", path.display()).into()],
    }
}

#[cfg(target_os = "macos")]
fn platform_open_url(url: &str) -> Invocation {
    Invocation {
        program: "open",
        args: vec![url.into()],
    }
}

#[cfg(target_os = "macos")]
fn platform_open_path(path: &Path) -> Invocation {
    Invocation {
        program: "open",
        args: vec![path.as_os_str().to_os_string()],
    }
}

#[cfg(target_os = "macos")]
fn platform_reveal(path: &Path) -> Invocation {
    Invocation {
        program: "open",
        args: vec!["-R".into(), path.as_os_str().to_os_string()],
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_open_url(url: &str) -> Invocation {
    Invocation {
        program: "xdg-open",
        args: vec![url.into()],
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_open_path(path: &Path) -> Invocation {
    Invocation {
        program: "xdg-open",
        args: vec![path.as_os_str().to_os_string()],
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_reveal(path: &Path) -> Invocation {
    // xdg-open has no "select this file" mode; opening the parent is the portable
    // approximation and is what the file manager will show.
    let parent = path.parent().unwrap_or(path);
    Invocation {
        program: "xdg-open",
        args: vec![parent.as_os_str().to_os_string()],
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos", unix)))]
fn platform_open_url(_url: &str) -> Invocation {
    Invocation {
        program: "false",
        args: Vec::new(),
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos", unix)))]
fn platform_open_path(_path: &Path) -> Invocation {
    Invocation {
        program: "false",
        args: Vec::new(),
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos", unix)))]
fn platform_reveal(_path: &Path) -> Invocation {
    Invocation {
        program: "false",
        args: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_https_url_is_accepted() {
        assert!(validate_url("https://github.com/vecnode/vn-core/releases").is_ok());
    }

    #[test]
    fn a_command_scheme_is_refused() {
        assert!(matches!(
            validate_url("file:///etc/passwd"),
            Err(OpenError::Scheme(_))
        ));
        assert!(matches!(
            validate_url("javascript:alert(1)"),
            Err(OpenError::Scheme(_))
        ));
    }

    #[test]
    fn a_query_string_is_accepted() {
        // The opener receives an argument vector; `&` is data, not a command separator.
        assert!(validate_url("https://example.com/search?q=rust&page=2").is_ok());
    }

    #[test]
    fn a_shell_operator_is_refused() {
        assert!(matches!(
            validate_url("https://example.com/a;rm -rf /"),
            Err(OpenError::Unsafe(_))
        ));
        assert!(matches!(
            validate_url("https://example.com/`cmd`"),
            Err(OpenError::Unsafe(_))
        ));
    }

    #[test]
    fn a_space_is_refused() {
        assert!(matches!(
            validate_url("https://example.com/a b"),
            Err(OpenError::Unsafe(_))
        ));
    }
}
