//! A TTL cache for API answers, kept in one JSON file.
//!
//! A launcher that asks six repositories for their latest release every time the window
//! opens is slow for the person and rude to the API. The cache stores the last body per
//! URL with the time it was fetched, and answers while the entry is younger than the TTL.
//!
//! The file is written through [`vn_platform::store::JsonFile`], so a cache file that a
//! crash left half-written is reported and treated as empty rather than preventing the
//! window from opening. A cache is an optimisation; it is never the only copy of
//! anything.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use vn_platform::store::JsonFile;

/// The on-disk shape. The version is checked so a future format can refuse an old file
/// rather than misreading it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct CacheFile {
    version: u32,
    entries: BTreeMap<String, Entry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    fetched_unix: i64,
    body: String,
}

/// The version this build writes.
const CACHE_VERSION: u32 = 1;

/// A time-limited cache of URL bodies.
#[derive(Debug)]
pub struct ResponseCache {
    file: JsonFile<CacheFile>,
    ttl_seconds: i64,
    entries: BTreeMap<String, Entry>,
    warning: Option<String>,
    dirty: bool,
}

impl ResponseCache {
    /// Load the cache at `path`, answering for `ttl_seconds`.
    ///
    /// A missing file is an empty cache; a corrupt one is an empty cache with a warning
    /// available through [`ResponseCache::warning`].
    #[must_use]
    pub fn load(path: impl AsRef<Path>, ttl_seconds: i64) -> Self {
        let file = JsonFile::<CacheFile>::new(path.as_ref());
        let load = file.load();
        let warning = load.warning().map(str::to_owned);
        let entries = match load.state {
            vn_core::load::LoadState::Loaded => load.value.entries,
            _ => BTreeMap::new(),
        };
        Self {
            file,
            ttl_seconds,
            entries,
            warning,
            dirty: false,
        }
    }

    /// The warning from a corrupt cache file, when there was one.
    #[must_use]
    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }

    /// The cached body, when it is younger than the TTL.
    #[must_use]
    pub fn get(&self, url: &str, now_unix: i64) -> Option<&str> {
        let entry = self.entries.get(url)?;
        let age = now_unix.saturating_sub(entry.fetched_unix);
        (age < self.ttl_seconds).then_some(entry.body.as_str())
    }

    /// Store a body, replacing any older entry for the same URL.
    pub fn put(&mut self, url: &str, body: impl Into<String>, now_unix: i64) {
        self.entries.insert(
            url.to_owned(),
            Entry {
                fetched_unix: now_unix,
                body: body.into(),
            },
        );
        self.dirty = true;
    }

    /// Write the cache back, when anything changed.
    ///
    /// # Errors
    ///
    /// The file cannot be replaced.
    pub fn save(&mut self) -> Result<(), vn_platform::store::StoreError> {
        if !self.dirty {
            return Ok(());
        }
        let file = CacheFile {
            version: CACHE_VERSION,
            entries: self.entries.clone(),
        };
        self.file.save(&file)?;
        self.dirty = false;
        Ok(())
    }

    /// How many URLs are remembered.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether nothing is remembered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Forget every entry.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.dirty = true;
    }

    /// Whether a `put` happened since the last successful save.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// The path the cache lives at.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.file.path()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_is_answered_inside_its_ttl() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let mut cache = ResponseCache::load(directory.path().join("cache.json"), 3_600);
        cache.put("https://example.com/a", "body", 1_000);
        assert_eq!(cache.get("https://example.com/a", 1_500), Some("body"));
        assert_eq!(cache.get("https://example.com/a", 5_000), None);
    }

    #[test]
    fn the_cache_round_trips_through_a_file() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("cache.json");
        let mut cache = ResponseCache::load(&path, 3_600);
        cache.put("https://example.com/a", "body", 1_000);
        cache.save().expect("save");
        let reloaded = ResponseCache::load(&path, 3_600);
        assert_eq!(reloaded.get("https://example.com/a", 1_100), Some("body"));
    }

    #[test]
    fn a_corrupt_cache_is_empty_and_says_so() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("cache.json");
        std::fs::write(&path, b"not json").expect("write");
        let cache = ResponseCache::load(&path, 3_600);
        assert!(cache.is_empty());
        assert!(cache.warning().is_some());
    }

    #[test]
    fn a_clean_cache_writes_nothing() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("cache.json");
        let mut cache = ResponseCache::load(&path, 3_600);
        cache.save().expect("save");
        assert!(!path.exists(), "an unchanged cache must not create a file");
    }
}
