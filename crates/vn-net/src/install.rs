//! The install path: download an archive, verify it, unpack it, and leave nothing behind.
//!
//! The three primitives exist separately — [`crate::download::download`] fetches and checks a file,
//! [`vn_platform::archive`] refuses a hostile archive — and every application that installs
//! something would otherwise glue them together with the same three mistakes: unpacking the
//! archive into the destination before checking it, forgetting to remove the downloaded
//! copy, and leaving a half-installed folder when the unpack refuses an entry.
//!
//! This module is that glue, once. The archive is downloaded to a uniquely named file
//! beside the destination, verified by digest, unpacked into a staging folder and renamed
//! into place by [`vn_platform::archive::unpack_zip`], and the downloaded archive is
//! removed whatever happens. The destination is either the complete application or absent.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use vn_platform::archive::{ArchiveError, ArchiveLimits, Unpacked, unpack_zip};

use crate::download::{DownloadError, Request, download};
use crate::http::Client;

/// Why an install did not happen.
#[derive(Debug)]
pub enum InstallError {
    /// The archive could not be fetched, or its digest did not match.
    Download(DownloadError),
    /// The archive arrived intact and was still refused.
    Archive(ArchiveError),
}

impl From<DownloadError> for InstallError {
    fn from(error: DownloadError) -> Self {
        Self::Download(error)
    }
}

impl From<ArchiveError> for InstallError {
    fn from(error: ArchiveError) -> Self {
        Self::Archive(error)
    }
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Download(error) => write!(formatter, "download failed: {error}"),
            Self::Archive(error) => write!(formatter, "unpack failed: {error}"),
        }
    }
}

impl std::error::Error for InstallError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Download(error) => Some(error),
            Self::Archive(error) => Some(error),
        }
    }
}

/// Download the zip `request` names, verify it, and unpack it into its destination.
///
/// The destination is a folder and must not exist yet; the archive is removed afterwards.
/// `progress` reports the download only, because unpacking has no meaningful fraction: an
/// archive can be mostly one large file or ten thousand small ones.
///
/// # Errors
///
/// The archive cannot be fetched or verified, it is not a readable zip, an entry is
/// refused, a budget is exceeded, the destination exists, or the caller cancelled.
pub fn install_zip(
    client: &Client,
    request: &Request<'_>,
    limits: &ArchiveLimits,
    cancel: &AtomicBool,
    progress: impl FnMut(u64, Option<u64>),
) -> Result<Unpacked, InstallError> {
    let destination = request.destination;
    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(|source| DownloadError::Io {
        path: parent.to_path_buf(),
        action: "create",
        source,
    })?;

    let archive = temporary_archive(parent, destination);
    // Whatever happens below, the downloaded copy does not outlive this call.
    let _cleanup = Cleanup(archive.clone());

    let download_request = Request {
        url: request.url,
        destination: &archive,
        expected_sha256: request.expected_sha256,
        // The name is unique to this call, so an existing file can only be a leftover of
        // a crashed run with the same name; replacing it is the point of the unique name.
        overwrite: true,
        max_bytes: request.max_bytes,
    };
    download(client, &download_request, cancel, progress)?;

    let unpacked = unpack_zip(&archive, destination, limits, cancel)?;
    Ok(unpacked)
}

/// A name for the downloaded archive, unique within the process and the folder.
fn temporary_archive(parent: &Path, destination: &Path) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let name = destination
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or("install");
    let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(".{name}.{}.{counter}.zip", std::process::id()))
}

/// Removes the downloaded archive when the install ends, successfully or not.
struct Cleanup(PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_server::Server;
    use std::io::Write;

    fn zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, bytes) in entries {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .expect("start an entry");
            writer.write_all(bytes).expect("write an entry");
        }
        writer.finish().expect("finish the archive").into_inner()
    }

    fn leftovers(folder: &Path) -> Vec<String> {
        std::fs::read_dir(folder)
            .expect("read the folder")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".zip") || name.ends_with(".part"))
            .collect()
    }

    #[test]
    fn an_install_downloads_verifies_and_unpacks() {
        let archive = zip_bytes(&[("app/readme.txt", b"installed")]);
        let digest = vn_platform::hash::sha256_bytes(&archive);
        let server = Server::serve("200 OK", archive);
        let directory = tempfile::tempdir().expect("a temporary directory");
        let destination = directory.path().join("app");
        let request = Request::new(&server.url, &destination).expecting_sha256(&digest);

        let unpacked = install_zip(
            &Client::new("vn-core-tests/0.1.0"),
            &request,
            &ArchiveLimits::default(),
            &AtomicBool::new(false),
            |_written, _total| {},
        )
        .expect("install");

        server.finish();
        assert_eq!(unpacked.files, 1);
        assert_eq!(
            std::fs::read(destination.join("app/readme.txt")).expect("read"),
            b"installed"
        );
        assert!(leftovers(directory.path()).is_empty());
    }

    #[test]
    fn a_bad_digest_installs_nothing() {
        let server = Server::serve("200 OK", zip_bytes(&[("a.txt", b"a")]));
        let directory = tempfile::tempdir().expect("a temporary directory");
        let destination = directory.path().join("app");
        let request = Request::new(&server.url, &destination)
            .expecting_sha256("0000000000000000000000000000000000000000000000000000000000000000");

        let error = install_zip(
            &Client::new("vn-core-tests/0.1.0"),
            &request,
            &ArchiveLimits::default(),
            &AtomicBool::new(false),
            |_written, _total| {},
        )
        .expect_err("a refusal");

        server.finish();
        assert!(matches!(
            error,
            InstallError::Download(DownloadError::Checksum { .. })
        ));
        assert!(!destination.exists());
        assert!(leftovers(directory.path()).is_empty());
    }

    #[test]
    fn a_hostile_archive_installs_nothing() {
        let server = Server::serve(
            "200 OK",
            zip_bytes(&[("ok.txt", b"fine"), ("../escape.txt", b"bad")]),
        );
        let directory = tempfile::tempdir().expect("a temporary directory");
        let destination = directory.path().join("app");
        let request = Request::new(&server.url, &destination);

        let error = install_zip(
            &Client::new("vn-core-tests/0.1.0"),
            &request,
            &ArchiveLimits::default(),
            &AtomicBool::new(false),
            |_written, _total| {},
        )
        .expect_err("a refusal");

        server.finish();
        assert!(matches!(error, InstallError::Archive(ArchiveError::Entry { .. })));
        assert!(!destination.exists());
        assert!(!directory.path().join("escape.txt").exists());
        assert!(leftovers(directory.path()).is_empty());
    }
}
