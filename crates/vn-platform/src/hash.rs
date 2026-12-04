//! Streaming SHA-256, with a size cap and a cache for a scan.
//!
//! Hashing is what lets an application say "this file is the one I recorded" without
//! keeping the file. Reading it whole into memory would make a 4 GiB image a 4 GiB
//! allocation, so the digest is computed in chunks; and hashing the same unchanged file
//! twice in one scan is wasted work, so a cache keyed by size and modification time
//! remembers the answer.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use sha2::{Digest, Sha256};

/// The largest file this module will hash unless the caller raises the cap.
pub const DEFAULT_CAP: u64 = 64 * 1024 * 1024;

/// Why a file could not be hashed.
#[derive(Debug)]
pub enum HashError {
    /// The file is larger than the cap.
    TooLarge {
        /// The file.
        path: PathBuf,
        /// Its size.
        size: u64,
        /// The cap that refused it.
        cap: u64,
    },
    /// The file could not be opened or read.
    Io {
        /// The file.
        path: PathBuf,
        /// The operating system's error.
        source: std::io::Error,
    },
}

impl std::fmt::Display for HashError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge { path, size, cap } => write!(
                formatter,
                "{} is {size} bytes, above the {cap}-byte cap",
                path.display()
            ),
            Self::Io { path, source } => {
                write!(formatter, "could not read {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for HashError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::TooLarge { .. } => None,
        }
    }
}

/// The lower-case hexadecimal SHA-256 of a byte slice.
#[must_use]
pub fn sha256_bytes(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    to_hex(&digest)
}

/// A SHA-256 computed from bytes the caller produces, one chunk at a time.
///
/// [`sha256_bytes`] and [`sha256_file`] answer "what is the digest of this?"; this type
/// answers "what is the digest of what I am writing?", which is the question a download
/// asks. Hashing the finished file again would read every byte twice, and a download that
/// verified its own output by re-reading it would double the disk traffic for nothing.
#[derive(Debug)]
pub struct Hasher {
    inner: Sha256,
}

impl Hasher {
    /// A hasher with nothing fed to it yet.
    #[must_use]
    pub fn new() -> Self {
        Self { inner: Sha256::new() }
    }

    /// Feed the next chunk.
    pub fn update(&mut self, bytes: &[u8]) {
        self.inner.update(bytes);
    }

    /// Finish and return the lower-case hexadecimal digest.
    #[must_use]
    pub fn finish(self) -> String {
        to_hex(&self.inner.finalize())
    }
}

impl Default for Hasher {
    fn default() -> Self {
        Self::new()
    }
}

/// The lower-case hexadecimal SHA-256 of a file, refusing one above `cap`.
///
/// # Errors
///
/// The file is above the cap, or cannot be read.
pub fn sha256_file(path: &Path, cap: u64) -> Result<String, HashError> {
    let metadata = std::fs::metadata(path).map_err(|source| HashError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    if metadata.len() > cap {
        return Err(HashError::TooLarge {
            path: path.to_path_buf(),
            size: metadata.len(),
            cap,
        });
    }
    let mut file = std::fs::File::open(path).map_err(|source| HashError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|source| HashError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(to_hex(&hasher.finalize()))
}

/// A per-run cache of file digests.
///
/// The key is the path; the value remembers the size and modification time it was
/// computed for. A file that changed since is hashed again — the cache can be stale in
/// the direction of doing more work, never in the direction of reporting a wrong digest.
#[derive(Debug, Default)]
pub struct HashCache {
    entries: Mutex<HashMap<PathBuf, Entry>>,
}

#[derive(Debug, Clone)]
struct Entry {
    size: u64,
    modified: Option<std::time::SystemTime>,
    digest: String,
}

impl HashCache {
    /// An empty cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The digest of a file, computing it only when the cached one is out of date.
    ///
    /// # Errors
    ///
    /// The file is above the cap, or cannot be read.
    pub fn sha256_file(&self, path: &Path, cap: u64) -> Result<String, HashError> {
        let metadata = std::fs::metadata(path).map_err(|source| HashError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let size = metadata.len();
        let modified = metadata.modified().ok();

        if let Ok(entries) = self.entries.lock()
            && let Some(entry) = entries.get(path)
            && entry.size == size
            && entry.modified == modified
        {
            return Ok(entry.digest.clone());
        }

        let digest = sha256_file(path, cap)?;
        if let Ok(mut entries) = self.entries.lock() {
            entries.insert(
                path.to_path_buf(),
                Entry {
                    size,
                    modified,
                    digest: digest.clone(),
                },
            );
        }
        Ok(digest)
    }

    /// How many files the cache remembers.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.lock().map(|entries| entries.len()).unwrap_or(0)
    }

    /// Whether the cache is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Forget every entry.
    pub fn clear(&self) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.clear();
        }
    }
}

fn to_hex(bytes: &[u8]) -> String {
    /// The hexadecimal digits, as bytes so the loop stays allocation-light.
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_empty_digest_is_the_known_one() {
        assert_eq!(
            sha256_bytes(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn a_file_hashes_to_the_same_value_as_its_bytes() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("input.txt");
        std::fs::write(&path, b"hello").expect("write");
        assert_eq!(
            sha256_file(&path, DEFAULT_CAP).expect("hash"),
            sha256_bytes(b"hello")
        );
    }

    #[test]
    fn a_file_above_the_cap_is_refused() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("large.bin");
        std::fs::write(&path, b"0123456789").expect("write");
        assert!(matches!(sha256_file(&path, 4), Err(HashError::TooLarge { .. })));
    }

    #[test]
    fn a_streamed_digest_matches_the_one_shot_digest() {
        let mut hasher = Hasher::new();
        hasher.update(b"hel");
        hasher.update(b"lo");
        assert_eq!(hasher.finish(), sha256_bytes(b"hello"));
    }

    #[test]
    fn the_cache_answers_without_reading_again() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("input.txt");
        std::fs::write(&path, b"hello").expect("write");
        let cache = HashCache::new();
        let first = cache.sha256_file(&path, DEFAULT_CAP).expect("hash");
        let second = cache.sha256_file(&path, DEFAULT_CAP).expect("cached");
        assert_eq!(first, second);
        assert_eq!(cache.len(), 1);
    }
}
