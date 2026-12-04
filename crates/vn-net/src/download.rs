//! A download that is a file or nothing, verified while it is written.
//!
//! A download has four steps that must happen in this order, and every application in the
//! suite had written them slightly differently:
//!
//! 1. **Write to a part file**, never to the destination. A window that closes mid-transfer
//!    must not leave a half-download where a complete one is expected.
//! 2. **Hash the bytes as they arrive.** Reading the file back to verify it would double
//!    the disk traffic, so the digest is computed by the writer itself.
//! 3. **Verify before the rename.** A digest mismatch removes the part file and reports the
//!    two digests; it never replaces a working file with a corrupt one.
//! 4. **Rename, then sync the folder.** The rename is what makes the destination appear;
//!    the directory sync is what makes the rename survive a power cut.
//!
//! The byte cap is enforced while reading, `cancel` is checked between chunks, and progress
//! is reported as `(written, total)` — the shape [`crate::http::Client::get_to_writer`]
//! already uses. The download is synchronous, so a UI runs it on a job thread.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use vn_platform::hash::Hasher;

use crate::http::{Client, HttpError};

/// The largest download this module will attempt unless the caller says otherwise.
///
/// Two gigabytes is far above any installer in the suite and far below "fill the disk
/// because a URL was wrong"; a caller that needs more says so explicitly.
pub const MAX_DOWNLOAD_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// One download, described as data so it can be built and tested without a socket.
#[derive(Debug, Clone)]
pub struct Request<'a> {
    /// The URL to fetch.
    pub url: &'a str,
    /// Where the finished file goes.
    pub destination: &'a Path,
    /// The digest the finished file must have, if one is known.
    pub expected_sha256: Option<&'a str>,
    /// Replace an existing destination. Off by default.
    pub overwrite: bool,
    /// The byte cap for this transfer.
    pub max_bytes: u64,
}

impl<'a> Request<'a> {
    /// A request that refuses to overwrite and accepts at most [`MAX_DOWNLOAD_BYTES`].
    #[must_use]
    pub fn new(url: &'a str, destination: &'a Path) -> Self {
        Self {
            url,
            destination,
            expected_sha256: None,
            overwrite: false,
            max_bytes: MAX_DOWNLOAD_BYTES,
        }
    }

    /// Require the finished file to have this SHA-256, compared without case.
    #[must_use]
    pub fn expecting_sha256(mut self, digest: &'a str) -> Self {
        self.expected_sha256 = Some(digest);
        self
    }

    /// Replace an existing destination.
    #[must_use]
    pub fn overwriting(mut self) -> Self {
        self.overwrite = true;
        self
    }

    /// Lower or raise this transfer's byte cap.
    #[must_use]
    pub fn capped_at(mut self, max_bytes: u64) -> Self {
        self.max_bytes = max_bytes;
        self
    }
}

/// What a successful download left on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Downloaded {
    /// The finished file.
    pub path: PathBuf,
    /// How many bytes were written.
    pub bytes: u64,
    /// The SHA-256 of the bytes that were written, lower-case hexadecimal.
    pub sha256: String,
}

/// Why a download did not produce a file.
#[derive(Debug)]
pub enum DownloadError {
    /// The destination exists and the request did not allow replacing it.
    Exists(PathBuf),
    /// The destination has no parent folder to write beside.
    NoParent(PathBuf),
    /// The transfer failed, was refused, or exceeded the cap.
    Http(HttpError),
    /// The digest is not the one the caller required.
    Checksum {
        /// What was required.
        expected: String,
        /// What arrived.
        actual: String,
    },
    /// The part file could not be written, synced or renamed.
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

impl From<HttpError> for DownloadError {
    fn from(error: HttpError) -> Self {
        match error {
            HttpError::Cancelled => Self::Cancelled,
            other => Self::Http(other),
        }
    }
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Exists(path) => write!(formatter, "{} already exists", path.display()),
            Self::NoParent(path) => write!(formatter, "{} has no parent folder", path.display()),
            Self::Http(error) => write!(formatter, "{error}"),
            Self::Checksum { expected, actual } => {
                write!(formatter, "the file has SHA-256 {actual}, not {expected}")
            }
            Self::Io { path, action, source } => {
                write!(formatter, "could not {action} {}: {source}", path.display())
            }
            Self::Cancelled => formatter.write_str("the download was cancelled"),
        }
    }
}

impl std::error::Error for DownloadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Http(error) => Some(error),
            Self::Io { source, .. } => Some(source),
            Self::Exists(_) | Self::NoParent(_) | Self::Checksum { .. } | Self::Cancelled => None,
        }
    }
}

/// Download `request` to its destination.
///
/// The bytes are written to a uniquely named `.part` file beside the destination, hashed
/// while they are written, checked against the required digest when one was given, and
/// only then renamed into place. On any failure — a bad status, a cap, a mismatch, a
/// cancellation — the part file is removed and the destination is untouched.
///
/// The "does it exist" check is a courtesy to the caller, not a lock: two processes racing
/// for one path can still both pass it, and the rename replaces. Serialising installs is
/// the caller's business — [`vn_platform::instance::InstanceGuard`] is the suite's answer.
///
/// # Errors
///
/// The destination exists without `overwrite`, the transfer fails or exceeds its cap, the
/// digest does not match, a file cannot be written, or the caller cancelled.
pub fn download(
    client: &Client,
    request: &Request<'_>,
    cancel: &AtomicBool,
    progress: impl FnMut(u64, Option<u64>),
) -> Result<Downloaded, DownloadError> {
    let destination = request.destination;
    if !request.overwrite && std::fs::symlink_metadata(destination).is_ok() {
        return Err(DownloadError::Exists(destination.to_path_buf()));
    }
    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| DownloadError::NoParent(destination.to_path_buf()))?;
    std::fs::create_dir_all(parent).map_err(|source| DownloadError::Io {
        path: parent.to_path_buf(),
        action: "create",
        source,
    })?;

    let (mut part, file) = PartFile::beside(parent, destination)?;
    let mut writer = PartWriter {
        file,
        hasher: Hasher::new(),
        written: 0,
    };

    // The client's own cap is for JSON answers; a transfer has its own, larger budget.
    let client = client.clone().with_max_bytes(request.max_bytes);
    client
        .get_to_writer(request.url, &mut writer, cancel, progress)
        .map_err(DownloadError::from)?;

    let PartWriter {
        file,
        hasher,
        written,
    } = writer;
    file.sync_all().map_err(|source| DownloadError::Io {
        path: part.path.clone(),
        action: "sync",
        source,
    })?;
    let actual = hasher.finish();

    if let Some(expected) = request.expected_sha256
        && !actual.eq_ignore_ascii_case(expected.trim())
    {
        return Err(DownloadError::Checksum {
            expected: expected.trim().to_owned(),
            actual,
        });
    }

    std::fs::rename(&part.path, destination).map_err(|source| DownloadError::Io {
        path: destination.to_path_buf(),
        action: "rename the download to",
        source,
    })?;
    part.committed = true;
    // Close the part file before the rename's durability step, so the bytes are flushed
    // and no handle outlives the name it wrote.
    drop(file);

    // The rename is durable only once the directory is synced; not every platform allows
    // opening a directory, and where it does not the rename is still the best guarantee.
    if let Ok(directory) = std::fs::File::open(parent) {
        let _ = directory.sync_all();
    }

    Ok(Downloaded {
        path: destination.to_path_buf(),
        bytes: written,
        sha256: actual,
    })
}

/// A writer that hashes what it writes, so verification never re-reads the file.
struct PartWriter {
    file: std::fs::File,
    hasher: Hasher,
    written: u64,
}

impl Write for PartWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let written = self.file.write(bytes)?;
        self.hasher.update(&bytes[..written]);
        self.written = self.written.saturating_add(written as u64);
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

/// The part file, removed unless the download was committed.
struct PartFile {
    path: PathBuf,
    committed: bool,
}

impl PartFile {
    fn beside(parent: &Path, destination: &Path) -> Result<(Self, std::fs::File), DownloadError> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let name = destination
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            .unwrap_or("download");
        for _ in 0..64 {
            let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(".{name}.{}.{counter}.part", std::process::id()));
            // Create-exclusive: a leftover from a crashed run is a reason to pick the next
            // name, never a reason to append to somebody else's bytes.
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(file) => {
                    return Ok((
                        Self {
                            path,
                            committed: false,
                        },
                        file,
                    ));
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(source) => {
                    return Err(DownloadError::Io {
                        path,
                        action: "create",
                        source,
                    });
                }
            }
        }
        Err(DownloadError::Io {
            path: parent.to_path_buf(),
            action: "create a part file in",
            source: std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "every candidate part name was taken",
            ),
        })
    }
}

impl Drop for PartFile {
    fn drop(&mut self) {
        if !self.committed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_server::Server;

    fn client() -> Client {
        Client::new("vn-core-tests/0.1.0")
    }

    fn part_leftovers(folder: &Path) -> Vec<String> {
        std::fs::read_dir(folder)
            .expect("read the folder")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".part"))
            .collect()
    }

    #[test]
    fn a_download_lands_with_the_digest_its_url_promised() {
        let server = Server::serve("200 OK", b"hello".to_vec());
        let directory = tempfile::tempdir().expect("a temporary directory");
        let destination = directory.path().join("file.txt");
        let expected = vn_platform::hash::sha256_bytes(b"hello");
        let request = Request::new(&server.url, &destination).expecting_sha256(&expected);

        let downloaded = download(
            &client(),
            &request,
            &AtomicBool::new(false),
            |_written, _total| {},
        )
        .expect("download");

        server.finish();
        assert_eq!(downloaded.bytes, 5);
        assert_eq!(downloaded.sha256, expected);
        assert_eq!(std::fs::read(&destination).expect("read"), b"hello");
        assert!(part_leftovers(directory.path()).is_empty());
    }

    #[test]
    fn a_digest_mismatch_leaves_no_file() {
        let server = Server::serve("200 OK", b"tampered".to_vec());
        let directory = tempfile::tempdir().expect("a temporary directory");
        let destination = directory.path().join("file.txt");
        let request = Request::new(&server.url, &destination)
            .expecting_sha256("0000000000000000000000000000000000000000000000000000000000000000");

        let error = download(
            &client(),
            &request,
            &AtomicBool::new(false),
            |_written, _total| {},
        )
        .expect_err("a refusal");

        server.finish();
        assert!(matches!(error, DownloadError::Checksum { .. }));
        assert!(!destination.exists());
        assert!(part_leftovers(directory.path()).is_empty());
    }

    #[test]
    fn an_existing_file_is_not_replaced_unless_asked() {
        let server = Server::serve("200 OK", b"new".to_vec());
        let directory = tempfile::tempdir().expect("a temporary directory");
        let destination = directory.path().join("file.txt");
        std::fs::write(&destination, b"old").expect("the existing file");

        let error = download(
            &client(),
            &Request::new(&server.url, &destination),
            &AtomicBool::new(false),
            |_written, _total| {},
        )
        .expect_err("a refusal");

        // The refusal happens before any request is made, so the server never accepts a
        // connection; joining it here would wait for a request that must not exist.
        drop(server);
        assert!(matches!(error, DownloadError::Exists(_)));
        assert_eq!(std::fs::read(&destination).expect("read"), b"old");
    }

    #[test]
    fn overwriting_is_explicit_and_works() {
        let server = Server::serve("200 OK", b"new".to_vec());
        let directory = tempfile::tempdir().expect("a temporary directory");
        let destination = directory.path().join("file.txt");
        std::fs::write(&destination, b"old").expect("the existing file");
        let request = Request::new(&server.url, &destination).overwriting();

        let downloaded = download(
            &client(),
            &request,
            &AtomicBool::new(false),
            |_written, _total| {},
        )
        .expect("download");

        server.finish();
        assert_eq!(downloaded.bytes, 3);
        assert_eq!(std::fs::read(&destination).expect("read"), b"new");
    }

    #[test]
    fn a_status_outside_success_is_an_error() {
        let server = Server::serve("404 Not Found", b"missing".to_vec());
        let directory = tempfile::tempdir().expect("a temporary directory");
        let destination = directory.path().join("file.txt");

        let error = download(
            &client(),
            &Request::new(&server.url, &destination),
            &AtomicBool::new(false),
            |_written, _total| {},
        )
        .expect_err("a refusal");

        server.finish();
        assert!(matches!(
            error,
            DownloadError::Http(HttpError::Status { status: 404, .. })
        ));
        assert!(!destination.exists());
        assert!(part_leftovers(directory.path()).is_empty());
    }

    #[test]
    fn a_transfer_can_be_cancelled_after_the_first_chunk() {
        let server = Server::serve("200 OK", b"0123456789".to_vec());
        let directory = tempfile::tempdir().expect("a temporary directory");
        let destination = directory.path().join("file.txt");
        let cancel = AtomicBool::new(false);

        let error = download(
            &client(),
            &Request::new(&server.url, &destination),
            &cancel,
            |_written, _| {
                cancel.store(true, Ordering::Relaxed);
            },
        )
        .expect_err("a cancellation");

        server.finish();
        assert!(matches!(error, DownloadError::Cancelled));
        assert!(!destination.exists());
        assert!(part_leftovers(directory.path()).is_empty());
    }

    #[test]
    fn a_cap_stops_a_body_that_is_too_large() {
        let server = Server::serve("200 OK", b"0123456789".to_vec());
        let directory = tempfile::tempdir().expect("a temporary directory");
        let destination = directory.path().join("file.txt");
        let request = Request::new(&server.url, &destination).capped_at(4);

        let error = download(
            &client(),
            &request,
            &AtomicBool::new(false),
            |_written, _total| {},
        )
        .expect_err("a refusal");

        server.finish();
        assert!(matches!(
            error,
            DownloadError::Http(HttpError::TooLarge { limit: 4, .. })
        ));
        assert!(!destination.exists());
    }
}
