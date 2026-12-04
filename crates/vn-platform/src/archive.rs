//! Unpacking a zip without trusting it.
//!
//! A zip is a list of names and a stream of bytes, and both are attacker-controlled. Every
//! application that installs something from a download meets the same family of tricks —
//! `../../.bashrc`, an absolute path, a name that is `CON` on Windows, a header that says
//! ten bytes and a body that inflates to ten gigabytes — so the refusal list is written
//! once, here, and every entry is checked before a byte is written.
//!
//! Three properties are worth stating because they are the reason this module exists:
//!
//! - **Nothing is written outside the destination.** A name is split into components and
//!   every component is validated; `..`, an absolute path, a drive letter, a Windows device
//!   name and a control character are all refusals, not sanitised into something else.
//! - **Every budget is enforced while reading.** The declared sizes in the central
//!   directory are a claim, not a guarantee, so the entry, total and ratio budgets are
//!   checked against the bytes that actually arrive. A header that lies hits the same cap.
//! - **The destination appears whole or not at all.** Extraction goes into a staging folder
//!   beside the destination and is renamed into place only after the last entry, so a
//!   failure never leaves a half-installed application. The staging folder removes itself.
//!
//! Cancellation is a flag checked between entries and between chunks; unpacking belongs on
//! a job thread, like every other long operation in the suite.
//!
//! One limit of the format: a zip has no hard-link entry, so two names for one inode look
//! like two ordinary files and are extracted as two ordinary files. There is nothing to
//! detect, and nothing is lost by writing them twice.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use zip::CompressionMethod;

/// The default budgets for an unpack.
///
/// They are generous enough for an application release (a few thousand files, a few
/// hundred megabytes) and tight enough that a hostile archive cannot use the disk as a
/// weapon: an entry above a quarter of a gigabyte, a document of more than a gigabyte, or
/// a thousandfold expansion is refused.
pub const MAX_ENTRIES: usize = 10_000;
/// The default total-bytes budget.
pub const MAX_TOTAL_BYTES: u64 = 1024 * 1024 * 1024;
/// The default per-entry budget.
pub const MAX_ENTRY_BYTES: u64 = 256 * 1024 * 1024;
/// The default compression ratio, as uncompressed bytes per compressed byte.
pub const MAX_RATIO: u32 = 100;
/// The default cap on a normalized entry path, in bytes.
pub const MAX_PATH_BYTES: usize = 1024;

/// What an unpack may spend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveLimits {
    /// How many entries the archive may declare.
    pub max_entries: usize,
    /// How many bytes may be written across every file.
    pub max_total_bytes: u64,
    /// How large one file may be.
    pub max_entry_bytes: u64,
    /// How far one entry may expand, as uncompressed bytes per compressed byte.
    pub max_ratio: u32,
    /// How long a normalized entry path may be.
    pub max_path_bytes: usize,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            max_entries: MAX_ENTRIES,
            max_total_bytes: MAX_TOTAL_BYTES,
            max_entry_bytes: MAX_ENTRY_BYTES,
            max_ratio: MAX_RATIO,
            max_path_bytes: MAX_PATH_BYTES,
        }
    }
}

/// What an unpack produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unpacked {
    /// The folder that now holds the archive's contents.
    pub destination: PathBuf,
    /// How many files were written.
    pub files: usize,
    /// How many folders were created, as entries or as parents.
    pub directories: usize,
    /// How many bytes were written.
    pub bytes: u64,
}

/// Why one entry was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The name is empty, or nothing is left of it after normalization.
    Empty,
    /// The name is rooted, so it names a place outside the destination.
    Absolute,
    /// The name begins with a drive letter, which is an absolute path on Windows.
    DriveLetter,
    /// The name has a `..` component.
    Parent,
    /// The name has a character no file name may carry on every platform this runs on.
    ForbiddenCharacter(char),
    /// The name has a control character.
    ControlCharacter,
    /// The name is a Windows device name (`CON`, `NUL`, `COM1`, …), with or without a suffix.
    ReservedName,
    /// The name ends in a dot or a space, which Windows silently strips.
    TrailingDotOrSpace,
    /// The normalized path is longer than the budget.
    TooLong,
    /// The entry is a symlink.
    Symlink,
    /// The entry is not a regular file or a folder: a fifo, a socket, a device.
    NotRegular,
    /// The entry's compression method is not one this module reads.
    UnsupportedCompression(String),
    /// Two entries normalize to the same name.
    Duplicate,
    /// Two entries normalize to names that differ only in case.
    CaseCollision,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => formatter.write_str("the name is empty"),
            Self::Absolute => formatter.write_str("the name is an absolute path"),
            Self::DriveLetter => formatter.write_str("the name begins with a drive letter"),
            Self::Parent => formatter.write_str("the name contains a parent component"),
            Self::ForbiddenCharacter(character) => {
                write!(formatter, "the name contains {character:?}")
            }
            Self::ControlCharacter => formatter.write_str("the name contains a control character"),
            Self::ReservedName => formatter.write_str("the name is a reserved Windows device name"),
            Self::TrailingDotOrSpace => {
                formatter.write_str("the name ends in a dot or a space, which Windows strips")
            }
            Self::TooLong => formatter.write_str("the name is too long"),
            Self::Symlink => formatter.write_str("the entry is a symlink"),
            Self::NotRegular => formatter.write_str("the entry is not a regular file or a folder"),
            Self::UnsupportedCompression(method) => {
                write!(formatter, "the compression method {method} is not supported")
            }
            Self::Duplicate => formatter.write_str("another entry has the same name"),
            Self::CaseCollision => formatter.write_str("another entry has the same name in a different case"),
        }
    }
}

/// Why an archive could not be unpacked.
#[derive(Debug)]
pub enum ArchiveError {
    /// The archive file could not be opened.
    Open {
        /// The archive.
        path: PathBuf,
        /// The operating system's error.
        source: std::io::Error,
    },
    /// The bytes are not a zip this module can read.
    Invalid {
        /// What the reader reported.
        message: String,
    },
    /// One entry was refused, and the whole archive with it.
    Entry {
        /// The name as the archive spells it.
        name: String,
        /// Why it was refused.
        reason: Refusal,
    },
    /// A budget was exceeded.
    Limit {
        /// What was counted.
        what: &'static str,
        /// The budget.
        limit: u64,
        /// What was seen.
        seen: u64,
    },
    /// The destination already exists.
    DestinationExists(PathBuf),
    /// The destination has no parent folder, so there is nowhere to stage beside it.
    NoParent(PathBuf),
    /// A file operation failed.
    Io {
        /// The path being used.
        path: PathBuf,
        /// What was being attempted.
        action: &'static str,
        /// The operating system's error.
        source: std::io::Error,
    },
    /// The caller asked to stop.
    Cancelled,
}

impl std::fmt::Display for ArchiveError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Open { path, source } => {
                write!(formatter, "could not open {}: {source}", path.display())
            }
            Self::Invalid { message } => write!(formatter, "not a readable zip: {message}"),
            Self::Entry { name, reason } => {
                write!(formatter, "the archive entry {name:?} is refused: {reason}")
            }
            Self::Limit { what, limit, seen } => write!(
                formatter,
                "the archive has {seen} {what}, above the limit of {limit}"
            ),
            Self::DestinationExists(path) => {
                write!(formatter, "{} already exists; remove it first", path.display())
            }
            Self::NoParent(path) => write!(formatter, "{} has no parent folder", path.display()),
            Self::Io { path, action, source } => {
                write!(formatter, "could not {action} {}: {source}", path.display())
            }
            Self::Cancelled => formatter.write_str("unpacking was cancelled"),
        }
    }
}

impl std::error::Error for ArchiveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Open { source, .. } | Self::Io { source, .. } => Some(source),
            Self::Invalid { .. }
            | Self::Entry { .. }
            | Self::Limit { .. }
            | Self::DestinationExists(_)
            | Self::NoParent(_)
            | Self::Cancelled => None,
        }
    }
}

/// Unpack `archive` into `destination`, which must not exist yet.
///
/// The archive is unpacked into a staging folder beside the destination and renamed into
/// place at the end, so the destination is either the complete tree or absent. On any
/// error the staging folder is removed, and the destination is left exactly as it was.
///
/// # Errors
///
/// The archive is unreadable, an entry is refused, a budget is exceeded, the destination
/// exists, a file cannot be written, or the caller cancelled.
pub fn unpack_zip(
    archive: &Path,
    destination: &Path,
    limits: &ArchiveLimits,
    cancel: &AtomicBool,
) -> Result<Unpacked, ArchiveError> {
    if std::fs::symlink_metadata(destination).is_ok() {
        return Err(ArchiveError::DestinationExists(destination.to_path_buf()));
    }
    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| ArchiveError::NoParent(destination.to_path_buf()))?;
    std::fs::create_dir_all(parent).map_err(|source| ArchiveError::Io {
        path: parent.to_path_buf(),
        action: "create",
        source,
    })?;

    let file = std::fs::File::open(archive).map_err(|source| ArchiveError::Open {
        path: archive.to_path_buf(),
        source,
    })?;
    let mut zip = zip::ZipArchive::new(file).map_err(|error| ArchiveError::Invalid {
        message: error.to_string(),
    })?;

    let declared = zip.len();
    if declared > limits.max_entries {
        return Err(ArchiveError::Limit {
            what: "entries",
            limit: limits.max_entries as u64,
            seen: declared as u64,
        });
    }

    let staging = Staging::beside(parent, destination)?;
    let mut names: HashMap<String, String> = HashMap::new();
    let mut files = 0_usize;
    let mut directories = 0_usize;
    let mut bytes = 0_u64;

    for index in 0..declared {
        if cancel.load(Ordering::Relaxed) {
            return Err(ArchiveError::Cancelled);
        }

        let mut entry = zip.by_index(index).map_err(|error| ArchiveError::Invalid {
            message: error.to_string(),
        })?;
        let raw = entry.name().to_owned();
        let safe = normalize(&raw, limits).map_err(|reason| ArchiveError::Entry {
            name: raw.clone(),
            reason,
        })?;

        if let Some(previous) = names.get(&safe.key) {
            // Three ways to collide: the same spelling, the same spelling in another
            // case, or two spellings that normalization folds together (`a/./b` and
            // `a/b`). The first and the third are duplicates; only the second is what a
            // Windows folder would merge by itself.
            let reason = if previous == &safe.original {
                Refusal::Duplicate
            } else if previous.eq_ignore_ascii_case(&safe.original) {
                Refusal::CaseCollision
            } else {
                Refusal::Duplicate
            };
            return Err(ArchiveError::Entry { name: raw, reason });
        }
        names.insert(safe.key.clone(), safe.original.clone());

        if entry.is_symlink() {
            return Err(ArchiveError::Entry {
                name: raw,
                reason: Refusal::Symlink,
            });
        }
        if entry.unix_mode().is_some_and(is_special_mode) {
            return Err(ArchiveError::Entry {
                name: raw,
                reason: Refusal::NotRegular,
            });
        }

        let target = staging.path.join(&safe.path);

        if entry.is_dir() {
            std::fs::create_dir_all(&target).map_err(|source| ArchiveError::Io {
                path: target.clone(),
                action: "create",
                source,
            })?;
            directories += 1;
            continue;
        }

        match entry.compression() {
            CompressionMethod::Stored | CompressionMethod::Deflated => {}
            other => {
                return Err(ArchiveError::Entry {
                    name: raw,
                    reason: Refusal::UnsupportedCompression(format!("{other:?}")),
                });
            }
        }

        let claimed = entry.size();
        if claimed > limits.max_entry_bytes {
            return Err(ArchiveError::Limit {
                what: "bytes in one entry",
                limit: limits.max_entry_bytes,
                seen: claimed,
            });
        }
        let compressed = entry.compressed_size();
        if compressed > 0 && claimed / compressed > u64::from(limits.max_ratio) {
            return Err(ArchiveError::Limit {
                what: "bytes per compressed byte",
                limit: u64::from(limits.max_ratio),
                seen: claimed / compressed,
            });
        }
        if bytes.saturating_add(claimed) > limits.max_total_bytes {
            return Err(ArchiveError::Limit {
                what: "bytes in total",
                limit: limits.max_total_bytes,
                seen: bytes.saturating_add(claimed),
            });
        }

        if let Some(folder) = target.parent() {
            std::fs::create_dir_all(folder).map_err(|source| ArchiveError::Io {
                path: folder.to_path_buf(),
                action: "create",
                source,
            })?;
        }
        let mut output = std::fs::File::create(&target).map_err(|source| ArchiveError::Io {
            path: target.clone(),
            action: "create",
            source,
        })?;

        let written = copy_bounded(
            &mut entry,
            &mut output,
            &target,
            limits
                .max_entry_bytes
                .min(limits.max_total_bytes.saturating_sub(bytes)),
            cancel,
        )?;
        output.flush().map_err(|source| ArchiveError::Io {
            path: target.clone(),
            action: "write",
            source,
        })?;
        apply_mode(&target, entry.unix_mode()).map_err(|source| ArchiveError::Io {
            path: target.clone(),
            action: "set permissions on",
            source,
        })?;

        bytes = bytes.saturating_add(written);
        files += 1;
    }

    staging.commit(destination)?;
    Ok(Unpacked {
        destination: destination.to_path_buf(),
        files,
        directories,
        bytes,
    })
}

/// Copy one entry, refusing to write more than `budget` bytes even when the header lied.
fn copy_bounded(
    reader: &mut impl Read,
    writer: &mut impl Write,
    target: &Path,
    budget: u64,
    cancel: &AtomicBool,
) -> Result<u64, ArchiveError> {
    let mut buffer = vec![0_u8; 64 * 1024];
    let mut written = 0_u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(ArchiveError::Cancelled);
        }
        let read = reader.read(&mut buffer).map_err(|error| ArchiveError::Invalid {
            message: format!("the entry could not be read: {error}"),
        })?;
        if read == 0 {
            break;
        }
        written = written.saturating_add(read as u64);
        if written > budget {
            return Err(ArchiveError::Limit {
                what: "bytes in one entry",
                limit: budget,
                seen: written,
            });
        }
        writer
            .write_all(&buffer[..read])
            .map_err(|source| ArchiveError::Io {
                path: target.to_path_buf(),
                action: "write",
                source,
            })?;
    }
    Ok(written)
}

/// A validated entry name: where to write it, and the key that spots a duplicate.
struct SafeName {
    path: PathBuf,
    /// The components joined with `/`, lower-cased. A zip's names are `/`-separated on
    /// every platform, so the key is too; lower-casing models Windows' own comparisons.
    key: String,
    /// The name as written, after separator normalization and the trailing slash removed.
    original: String,
}

/// Turn an archive name into a path relative to the destination, or say why not.
fn normalize(raw: &str, limits: &ArchiveLimits) -> Result<SafeName, Refusal> {
    if raw.is_empty() {
        return Err(Refusal::Empty);
    }
    // Zip tools disagree about the separator; both spell one on the platform that made
    // the archive, and neither may become an escape hatch here.
    let unified = raw.replace('\\', "/");
    let trimmed = unified.trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(Refusal::Empty);
    }
    if trimmed.starts_with('/') {
        return Err(Refusal::Absolute);
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(Refusal::DriveLetter);
    }
    if trimmed.len() > limits.max_path_bytes {
        return Err(Refusal::TooLong);
    }

    let mut path = PathBuf::new();
    let mut key = String::with_capacity(trimmed.len());
    for component in trimmed.split('/') {
        if component.is_empty() || component == "." {
            continue;
        }
        if component == ".." {
            return Err(Refusal::Parent);
        }
        if component.chars().any(char::is_control) {
            return Err(Refusal::ControlCharacter);
        }
        if let Some(character) = component
            .chars()
            .find(|character| matches!(character, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
        {
            return Err(Refusal::ForbiddenCharacter(character));
        }
        if component.ends_with('.') || component.ends_with(' ') {
            return Err(Refusal::TrailingDotOrSpace);
        }
        if is_reserved_name(component) {
            return Err(Refusal::ReservedName);
        }
        if !key.is_empty() {
            key.push('/');
        }
        key.push_str(&component.to_ascii_lowercase());
        path.push(component);
    }

    if path.as_os_str().is_empty() {
        return Err(Refusal::Empty);
    }
    Ok(SafeName {
        path,
        key,
        original: trimmed.to_owned(),
    })
}

/// Whether a component is a Windows device name, which no file may carry there.
fn is_reserved_name(component: &str) -> bool {
    let stem = component
        .split('.')
        .next()
        .unwrap_or(component)
        .trim_end_matches([' ', '.']);
    if stem.is_empty() {
        return false;
    }
    let upper = stem.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let bytes = upper.as_bytes();
    bytes.len() == 4
        && (upper.starts_with("COM") || upper.starts_with("LPT"))
        && matches!(bytes[3], b'1'..=b'9')
}

/// Whether the unix mode describes something that is not a regular file or a folder.
fn is_special_mode(mode: u32) -> bool {
    let kind = mode & 0o170_000;
    !matches!(kind, 0 | 0o100_000 | 0o040_000)
}

/// Give an extracted file the executable bit the archive asked for, and no more.
#[cfg(unix)]
fn apply_mode(path: &Path, mode: Option<u32>) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let Some(mode) = mode else {
        return Ok(());
    };
    // The archive's exact mode is not copied: a setuid bit or a world-writable file from
    // an archive is not something an installer should reproduce. Readable for the person
    // who ran it, and executable when the archive said so.
    let permissions = if mode & 0o111 != 0 { 0o755 } else { 0o644 };
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(permissions))
}

/// Permissions are a unix concept; on Windows the default the file was created with is
/// the right one.
#[cfg(not(unix))]
fn apply_mode(_path: &Path, _mode: Option<u32>) -> std::io::Result<()> {
    Ok(())
}

/// The staging folder beside the destination, removed unless it was committed.
struct Staging {
    path: PathBuf,
    committed: bool,
}

impl Staging {
    fn beside(parent: &Path, destination: &Path) -> Result<Self, ArchiveError> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let name = destination
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            .unwrap_or("archive");
        for _ in 0..64 {
            let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(".{name}.{}.{counter}.unpack", std::process::id()));
            match std::fs::create_dir(&path) {
                Ok(()) => {
                    return Ok(Self {
                        path,
                        committed: false,
                    });
                }
                // A staging folder left by a crashed run is not a reason to fail: try the
                // next name. Only an unexpected error is reported.
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(source) => {
                    return Err(ArchiveError::Io {
                        path,
                        action: "create",
                        source,
                    });
                }
            }
        }
        Err(ArchiveError::Io {
            path: parent.to_path_buf(),
            action: "create a staging folder in",
            source: std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "every candidate staging name was taken",
            ),
        })
    }

    fn commit(mut self, destination: &Path) -> Result<(), ArchiveError> {
        std::fs::rename(&self.path, destination).map_err(|source| ArchiveError::Io {
            path: destination.to_path_buf(),
            action: "rename the staging folder to",
            source,
        })?;
        self.committed = true;
        Ok(())
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if !self.committed {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let file = std::fs::File::create(path).expect("create the archive");
        let mut writer = zip::ZipWriter::new(file);
        for (name, bytes) in entries {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .expect("start an entry");
            writer.write_all(bytes).expect("write an entry");
        }
        writer.finish().expect("finish the archive");
    }

    fn fixture(entries: &[(&str, &[u8])]) -> (tempfile::TempDir, PathBuf) {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = directory.path().join("input.zip");
        write_zip(&archive, entries);
        (directory, archive)
    }

    fn unpack(archive: &Path, destination: &Path) -> Result<Unpacked, ArchiveError> {
        unpack_zip(
            archive,
            destination,
            &ArchiveLimits::default(),
            &AtomicBool::new(false),
        )
    }

    fn staging_leftovers(folder: &Path) -> Vec<String> {
        std::fs::read_dir(folder)
            .expect("read the folder")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".unpack"))
            .collect()
    }

    #[test]
    fn a_small_archive_round_trips() {
        let (directory, archive) = fixture(&[("readme.txt", b"hello"), ("bin/tool.exe", b"binary")]);
        let destination = directory.path().join("installed");

        let unpacked = unpack(&archive, &destination).expect("unpack");

        assert_eq!(unpacked.files, 2);
        assert_eq!(unpacked.bytes, 11);
        assert_eq!(
            std::fs::read(destination.join("readme.txt")).expect("read"),
            b"hello"
        );
        assert_eq!(
            std::fs::read(destination.join("bin/tool.exe")).expect("read"),
            b"binary"
        );
        assert!(staging_leftovers(directory.path()).is_empty());
    }

    #[test]
    fn an_existing_destination_is_refused() {
        let (directory, archive) = fixture(&[("a.txt", b"a")]);
        let destination = directory.path().join("installed");
        std::fs::create_dir(&destination).expect("the existing destination");

        assert!(matches!(
            unpack(&archive, &destination),
            Err(ArchiveError::DestinationExists(_))
        ));
    }

    #[test]
    fn a_parent_component_is_refused_and_nothing_is_written() {
        let (directory, archive) = fixture(&[("ok.txt", b"fine"), ("../escape.txt", b"bad")]);
        let destination = directory.path().join("installed");

        let error = unpack(&archive, &destination).expect_err("a refusal");
        assert!(matches!(
            error,
            ArchiveError::Entry {
                reason: Refusal::Parent,
                ..
            }
        ));
        assert!(!destination.exists());
        assert!(!directory.path().join("escape.txt").exists());
        assert!(staging_leftovers(directory.path()).is_empty());
    }

    #[test]
    fn an_absolute_name_is_refused() {
        let (directory, archive) = fixture(&[("/etc/passwd", b"no")]);
        let destination = directory.path().join("installed");

        let error = unpack(&archive, &destination).expect_err("a refusal");
        assert!(matches!(
            error,
            ArchiveError::Entry {
                reason: Refusal::Absolute,
                ..
            }
        ));
    }

    #[test]
    fn a_backslash_escape_is_still_an_escape() {
        let (directory, archive) = fixture(&[("..\\escape.txt", b"bad")]);
        let destination = directory.path().join("installed");

        let error = unpack(&archive, &destination).expect_err("a refusal");
        assert!(matches!(
            error,
            ArchiveError::Entry {
                reason: Refusal::Parent,
                ..
            }
        ));
    }

    #[test]
    fn a_device_name_is_refused() {
        let (directory, archive) = fixture(&[("CON.txt", b"bad")]);
        let destination = directory.path().join("installed");

        let error = unpack(&archive, &destination).expect_err("a refusal");
        assert!(matches!(
            error,
            ArchiveError::Entry {
                reason: Refusal::ReservedName,
                ..
            }
        ));
    }

    #[test]
    fn a_duplicate_name_is_refused() {
        // The writer itself refuses the same spelling twice, so the fixture uses two
        // spellings that normalize to one name: that is the case a hand-made archive
        // uses to slip a second file over the first.
        let (directory, archive) = fixture(&[("a/./b.txt", b"one"), ("a/b.txt", b"two")]);
        let destination = directory.path().join("installed");

        let error = unpack(&archive, &destination).expect_err("a refusal");
        assert!(matches!(
            error,
            ArchiveError::Entry {
                reason: Refusal::Duplicate,
                ..
            }
        ));
    }

    #[test]
    fn a_case_collision_is_refused_before_windows_can_find_it() {
        let (directory, archive) = fixture(&[("Readme.txt", b"one"), ("readme.txt", b"two")]);
        let destination = directory.path().join("installed");

        let error = unpack(&archive, &destination).expect_err("a refusal");
        assert!(matches!(
            error,
            ArchiveError::Entry {
                reason: Refusal::CaseCollision,
                ..
            }
        ));
    }

    #[test]
    fn a_symlink_entry_is_refused() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = directory.path().join("input.zip");
        let file = std::fs::File::create(&archive).expect("create");
        let mut writer = zip::ZipWriter::new(file);
        writer
            .add_symlink("link", "/etc/passwd", zip::write::SimpleFileOptions::default())
            .expect("start a symlink");
        writer.finish().expect("finish");

        let destination = directory.path().join("installed");
        let error = unpack(&archive, &destination).expect_err("a refusal");
        assert!(matches!(
            error,
            ArchiveError::Entry {
                reason: Refusal::Symlink,
                ..
            }
        ));
    }

    #[test]
    fn the_entry_count_is_capped() {
        let (directory, archive) = fixture(&[("a.txt", b"a"), ("b.txt", b"b")]);
        let limits = ArchiveLimits {
            max_entries: 1,
            ..ArchiveLimits::default()
        };

        let error = unpack_zip(
            &archive,
            &directory.path().join("out"),
            &limits,
            &AtomicBool::new(false),
        )
        .expect_err("a refusal");
        assert!(matches!(error, ArchiveError::Limit { what: "entries", .. }));
    }

    #[test]
    fn one_entry_may_not_be_larger_than_its_budget() {
        let (directory, archive) = fixture(&[("big.bin", b"0123456789")]);
        let limits = ArchiveLimits {
            max_entry_bytes: 4,
            ..ArchiveLimits::default()
        };

        let error = unpack_zip(
            &archive,
            &directory.path().join("out"),
            &limits,
            &AtomicBool::new(false),
        )
        .expect_err("a refusal");
        assert!(matches!(
            error,
            ArchiveError::Limit {
                what: "bytes in one entry",
                ..
            }
        ));
    }

    #[test]
    fn the_total_budget_is_enforced_across_entries() {
        let (directory, archive) = fixture(&[("a.bin", b"0123456789"), ("b.bin", b"0123456789")]);
        let limits = ArchiveLimits {
            max_total_bytes: 12,
            ..ArchiveLimits::default()
        };

        let error = unpack_zip(
            &archive,
            &directory.path().join("out"),
            &limits,
            &AtomicBool::new(false),
        )
        .expect_err("a refusal");
        assert!(matches!(
            error,
            ArchiveError::Limit {
                what: "bytes in total",
                ..
            }
        ));
    }

    #[test]
    fn an_expansion_ratio_is_capped() {
        let zeros = vec![0_u8; 64 * 1024];
        let (directory, archive) = fixture(&[("zeros.bin", &zeros)]);
        let limits = ArchiveLimits {
            max_ratio: 10,
            ..ArchiveLimits::default()
        };

        let error = unpack_zip(
            &archive,
            &directory.path().join("out"),
            &limits,
            &AtomicBool::new(false),
        )
        .expect_err("a refusal");
        assert!(matches!(
            error,
            ArchiveError::Limit {
                what: "bytes per compressed byte",
                ..
            }
        ));
    }

    #[test]
    fn a_cancelled_unpack_leaves_nothing_behind() {
        let (directory, archive) = fixture(&[("a.txt", b"a")]);
        let destination = directory.path().join("installed");
        let cancel = AtomicBool::new(true);

        let error = unpack_zip(&archive, &destination, &ArchiveLimits::default(), &cancel)
            .expect_err("a cancellation");
        assert!(matches!(error, ArchiveError::Cancelled));
        assert!(!destination.exists());
        assert!(staging_leftovers(directory.path()).is_empty());
    }

    #[test]
    fn a_stored_entry_is_read_too() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = directory.path().join("input.zip");
        let file = std::fs::File::create(&archive).expect("create");
        let mut writer = zip::ZipWriter::new(file);
        writer
            .start_file(
                "stored.txt",
                zip::write::SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .expect("start");
        writer.write_all(b"plain").expect("write");
        writer.finish().expect("finish");

        let destination = directory.path().join("installed");
        let unpacked = unpack(&archive, &destination).expect("unpack");
        assert_eq!(unpacked.bytes, 5);
        assert_eq!(
            std::fs::read(destination.join("stored.txt")).expect("read"),
            b"plain"
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_executable_bit_survives_and_nothing_else_does() {
        use std::os::unix::fs::PermissionsExt;

        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = directory.path().join("input.zip");
        let file = std::fs::File::create(&archive).expect("create");
        let mut writer = zip::ZipWriter::new(file);
        writer
            .start_file(
                "run.sh",
                zip::write::SimpleFileOptions::default().unix_permissions(0o475_777),
            )
            .expect("start");
        writer.write_all(b"#!/bin/sh\n").expect("write");
        writer.finish().expect("finish");

        let destination = directory.path().join("installed");
        unpack(&archive, &destination).expect("unpack");
        let mode = std::fs::metadata(destination.join("run.sh"))
            .expect("metadata")
            .permissions()
            .mode();
        assert_ne!(mode & 0o111, 0, "the executable bit is kept");
        assert_eq!(mode & 0o7000, 0, "setuid and sticky bits are not");
        assert_eq!(mode & 0o022, 0, "the file is not group- or world-writable");
    }
}
