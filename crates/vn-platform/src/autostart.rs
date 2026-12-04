//! Starting an application when the person signs in.
//!
//! The three operating systems disagree about the mechanism and agree about the shape: one
//! small file that names the program, written idempotently and removed by name.
//!
//! - **macOS**: a LaunchAgent property list in `~/Library/LaunchAgents`;
//! - **Linux**: a `.desktop` entry in `~/.config/autostart`;
//! - **Windows**: a `.cmd` in the per-user Startup folder.
//!
//! The Windows choice is deliberate: the registry's `Run` key needs either a wrapper crate
//! or `unsafe` FFI, and a shortcut needs COM. A batch file in the Startup folder is the one
//! mechanism that is a file, needs no privilege and no `unsafe`, and can be removed by
//! deleting it.
//!
//! The **text is built without I/O** and every builder is public, so all three formats are
//! tested on every platform. The writer takes the home folder as a parameter: an
//! application owns its path policy, and a test can use a temporary directory.

use std::fmt;
use std::path::{Path, PathBuf};

use crate::store::write_atomic;

/// Where an entry lives on the current platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Folder {
    /// `~/Library/LaunchAgents` on macOS.
    LaunchAgents,
    /// `~/.config/autostart` on Linux.
    Autostart,
    /// The per-user Startup folder on Windows.
    Startup,
}

impl Folder {
    /// The folder for a home directory, without creating it.
    #[must_use]
    pub fn path(self, home: &Path) -> PathBuf {
        match self {
            Self::LaunchAgents => home.join("Library").join("LaunchAgents"),
            Self::Autostart => home.join(".config").join("autostart"),
            Self::Startup => home
                .join("AppData")
                .join("Roaming")
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("Startup"),
        }
    }
}

/// One startup entry: the file it is written as, and what it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The file name inside the folder.
    pub file_name: String,
    /// The file's whole contents.
    pub contents: String,
    /// Which folder it belongs in.
    pub folder: Folder,
}

/// Why an entry could not be built or written.
#[derive(Debug)]
pub enum AutostartError {
    /// The application name is not a safe file-name stem.
    InvalidName(String),
    /// A file operation failed.
    Io {
        /// The path being used.
        path: PathBuf,
        /// What was being attempted.
        action: &'static str,
        /// The operating system's error.
        source: std::io::Error,
    },
}

impl fmt::Display for AutostartError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName(name) => {
                write!(formatter, "{name:?} is not a valid application name")
            }
            Self::Io { path, action, source } => {
                write!(formatter, "could not {action} {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for AutostartError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::InvalidName(_) => None,
        }
    }
}

/// The entry for the current platform.
///
/// # Errors
///
/// The application name is not a safe file-name stem.
pub fn entry(app: &str, program: &Path, args: &[String]) -> Result<Entry, AutostartError> {
    validate(app)?;
    #[cfg(target_os = "macos")]
    {
        Ok(Entry {
            file_name: format!("{app}.plist"),
            contents: macos_agent(app, program, args),
            folder: Folder::LaunchAgents,
        })
    }
    #[cfg(target_os = "windows")]
    {
        Ok(Entry {
            file_name: format!("{app}.cmd"),
            contents: windows_startup(program, args),
            folder: Folder::Startup,
        })
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        Ok(Entry {
            file_name: format!("{app}.desktop"),
            contents: linux_desktop(app, program, args),
            folder: Folder::Autostart,
        })
    }
}

/// The folder of the current platform, for a home directory.
#[must_use]
pub fn folder(home: &Path) -> PathBuf {
    #[cfg(target_os = "macos")]
    let folder = Folder::LaunchAgents;
    #[cfg(target_os = "windows")]
    let folder = Folder::Startup;
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    let folder = Folder::Autostart;
    folder.path(home)
}

/// Write the entry, replacing any previous one atomically.
///
/// # Errors
///
/// The folder cannot be created, or the file cannot be written.
pub fn install(home: &Path, entry: &Entry) -> Result<PathBuf, AutostartError> {
    let folder = entry.folder.path(home);
    std::fs::create_dir_all(&folder).map_err(|source| AutostartError::Io {
        path: folder.clone(),
        action: "create",
        source,
    })?;
    let path = folder.join(&entry.file_name);
    write_atomic(&path, entry.contents.as_bytes()).map_err(|error| AutostartError::Io {
        path: path.clone(),
        action: "write",
        source: std::io::Error::other(error.to_string()),
    })?;
    Ok(path)
}

/// Remove the entry for `app`; `Ok(true)` when there was one.
///
/// # Errors
///
/// The name is not safe, or the file exists and cannot be removed.
pub fn remove(home: &Path, app: &str) -> Result<bool, AutostartError> {
    validate(app)?;
    let path = folder(home).join(entry_name(app));
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(source) => Err(AutostartError::Io {
            path,
            action: "remove",
            source,
        }),
    }
}

/// Whether an entry for `app` exists.
///
/// # Errors
///
/// The name is not safe.
pub fn installed(home: &Path, app: &str) -> Result<bool, AutostartError> {
    validate(app)?;
    Ok(folder(home).join(entry_name(app)).is_file())
}

fn entry_name(app: &str) -> String {
    #[cfg(target_os = "macos")]
    let name = format!("{app}.plist");
    #[cfg(target_os = "windows")]
    let name = format!("{app}.cmd");
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    let name = format!("{app}.desktop");
    name
}

fn validate(app: &str) -> Result<(), AutostartError> {
    let valid = !app.is_empty()
        && app.len() <= 64
        && !app.starts_with('.')
        && app
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.'));
    if valid {
        Ok(())
    } else {
        Err(AutostartError::InvalidName(app.to_owned()))
    }
}

/// A macOS LaunchAgent property list.
#[must_use]
pub fn macos_agent(app: &str, program: &Path, args: &[String]) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" ");
    out.push_str("\"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n");
    out.push_str("<plist version=\"1.0\">\n<dict>\n");
    out.push_str("  <key>Label</key>\n");
    out.push_str(&format!("  <string>{}</string>\n", xml(app)));
    out.push_str("  <key>ProgramArguments</key>\n  <array>\n");
    out.push_str(&format!(
        "    <string>{}</string>\n",
        xml(&program.display().to_string())
    ));
    for arg in args {
        out.push_str(&format!("    <string>{}</string>\n", xml(arg)));
    }
    out.push_str("  </array>\n");
    out.push_str("  <key>RunAtLoad</key>\n  <true/>\n");
    out.push_str("  <key>KeepAlive</key>\n  <false/>\n");
    out.push_str("</dict>\n</plist>\n");
    out
}

/// A Linux `.desktop` autostart entry.
#[must_use]
pub fn linux_desktop(app: &str, program: &Path, args: &[String]) -> String {
    let mut exec = desktop_quote(&program.display().to_string());
    for arg in args {
        exec.push(' ');
        exec.push_str(&desktop_quote(arg));
    }
    format!(
        "[Desktop Entry]\nType=Application\nName={app}\nExec={exec}\nX-GNOME-Autostart-enabled=true\nNoDisplay=false\n"
    )
}

/// A Windows `.cmd` in the Startup folder.
///
/// `start ""` gives the program an empty window title; without it, a quoted program path
/// would be read as the title and the program would not start.
#[must_use]
pub fn windows_startup(program: &Path, args: &[String]) -> String {
    let mut command = format!("start \"\" \"{}\"", batch(&program.display().to_string()));
    for arg in args {
        command.push_str(&format!(" \"{}\"", batch(arg)));
    }
    format!("@echo off\r\n{command}\r\n")
}

/// XML text content escaping.
fn xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

/// A `.desktop` `Exec` argument: quoted, with the characters the spec reserves escaped.
fn desktop_quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for character in value.chars() {
        match character {
            '\\' | '"' | '`' | '$' => {
                out.push('\\');
                out.push(character);
            }
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// A batch-file argument: `%` is doubled so the shell does not expand it.
fn batch(value: &str) -> String {
    value.replace('%', "%%")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_macos_agent_names_the_program_and_escapes_it() {
        let plist = macos_agent(
            "vn-finance",
            Path::new("/Applications/A & Co/vn-finance.app/Contents/MacOS/vn-finance"),
            &["--minimised".to_owned()],
        );
        assert!(plist.contains("<key>Label</key>\n  <string>vn-finance</string>"));
        assert!(plist.contains("/Applications/A &amp; Co/"));
        assert!(plist.contains("<string>--minimised</string>"));
        assert!(plist.contains("<key>RunAtLoad</key>\n  <true/>"));
    }

    #[test]
    fn a_linux_entry_quotes_every_argument() {
        let entry = linux_desktop(
            "vn-finance",
            Path::new("/opt/My App/vn-finance"),
            &["--minimised".to_owned(), "a b".to_owned()],
        );
        assert!(entry.contains("Exec=\"/opt/My App/vn-finance\" \"--minimised\" \"a b\""));
        assert!(entry.contains("X-GNOME-Autostart-enabled=true"));
    }

    #[test]
    fn a_desktop_argument_escapes_the_reserved_characters() {
        assert_eq!(desktop_quote("a$b`c\\d\"e"), "\"a\\$b\\`c\\\\d\\\"e\"");
    }

    #[test]
    fn a_windows_command_doubles_the_percent_sign() {
        let command = windows_startup(
            Path::new("C:\\Program Files\\100% App\\app.exe"),
            &["--minimised".to_owned()],
        );
        assert!(command.starts_with("@echo off\r\nstart \"\" \""));
        assert!(command.contains("100%% App"));
        assert!(command.contains("\"--minimised\""));
    }

    #[test]
    fn an_application_name_must_be_a_safe_stem() {
        assert!(validate("vn-finance").is_ok());
        assert!(validate("vn_finance.2").is_ok());
        assert!(validate("").is_err());
        assert!(validate("../evil").is_err());
        assert!(validate(".hidden").is_err());
        assert!(validate("a b").is_err());
        assert!(validate(&"a".repeat(65)).is_err());
    }

    #[test]
    fn the_entry_for_this_platform_has_its_own_name() {
        let entry = entry("vn-core-demo", Path::new("/tmp/app"), &[]).expect("an entry");
        #[cfg(target_os = "macos")]
        assert!(entry.file_name.ends_with(".plist"));
        #[cfg(target_os = "windows")]
        assert!(entry.file_name.ends_with(".cmd"));
        #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
        assert!(entry.file_name.ends_with(".desktop"));
        assert!(entry.contents.contains("vn-core-demo") || entry.file_name.contains("vn-core-demo"));
    }

    #[test]
    fn an_entry_installs_and_removes_idempotently() {
        let home = tempfile::tempdir().expect("a temporary home");
        let entry = entry("vn-core-demo", Path::new("/tmp/app"), &[]).expect("an entry");
        assert!(!installed(home.path(), "vn-core-demo").expect("a check"));

        let path = install(home.path(), &entry).expect("install");
        assert!(path.is_file());
        assert!(installed(home.path(), "vn-core-demo").expect("a check"));
        assert_eq!(std::fs::read_to_string(&path).expect("read"), entry.contents);

        assert!(remove(home.path(), "vn-core-demo").expect("remove"));
        assert!(!remove(home.path(), "vn-core-demo").expect("remove twice"));
        assert!(!installed(home.path(), "vn-core-demo").expect("a check"));
    }

    #[test]
    fn the_folder_is_below_the_home_on_every_platform() {
        let home = Path::new("/home/person");
        let folder = folder(home);
        assert!(folder.starts_with(home));
        assert!(
            folder.ends_with("autostart") || folder.ends_with("LaunchAgents") || folder.ends_with("Startup")
        );
    }
}
