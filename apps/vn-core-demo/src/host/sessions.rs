//! The conversations file on disk: load it tolerantly, write it atomically.
//!
//! The file is one JSON document beside the configuration. A missing file is an empty book,
//! and a damaged one is an empty book with the old one left where it is: losing the window's
//! first minute to a parse error would be worse than starting a new conversation, and the
//! reader never deletes what it could not read.

use std::path::PathBuf;

use crate::domain::session::SessionFile;
use crate::host::paths::Paths;
use crate::host::store;

/// Where the conversations are kept.
#[must_use]
pub fn path(paths: &Paths) -> PathBuf {
    paths.sessions_dir.join("conversations.json")
}

/// Read the book; an absent or damaged file is an empty one.
#[must_use]
pub fn load(paths: &Paths) -> SessionFile {
    let Ok(text) = std::fs::read_to_string(path(paths)) else {
        return SessionFile::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

/// Write the book atomically, so a crash mid-write leaves the previous one intact.
///
/// # Errors
///
/// The data folder refuses the write, or the book cannot be serialised.
pub fn save(paths: &Paths, file: &SessionFile) -> anyhow::Result<()> {
    std::fs::create_dir_all(&paths.sessions_dir)
        .map_err(|error| anyhow::anyhow!("could not make the sessions folder: {error}"))?;
    let bytes = serde_json::to_vec_pretty(file)
        .map_err(|error| anyhow::anyhow!("could not write the conversations: {error}"))?;
    store::write_atomic(&path(paths), &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_folder() -> tempfile::TempDir {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        std::fs::create_dir_all(&root).expect("the workspace's temporary folder");
        tempfile::Builder::new()
            .prefix("vn-sessions-")
            .tempdir_in(root)
            .expect("a temporary directory")
    }

    fn paths_in(folder: &std::path::Path) -> Paths {
        let mut paths = Paths::resolve(None, None);
        paths.sessions_dir = folder.to_path_buf();
        paths
    }

    #[test]
    fn a_missing_book_is_empty_and_a_written_one_comes_back() {
        let folder = a_folder();
        let paths = paths_in(folder.path());
        let mut book = load(&paths);
        assert!(book.sessions.is_empty());
        book.new_session("s1", "2026-12-10T22:00:00Z");
        save(&paths, &book).expect("the book is written");
        let back = load(&paths);
        assert_eq!(back.summaries(), book.summaries());
    }

    #[test]
    fn a_damaged_book_is_empty_and_the_file_is_left_alone() {
        let folder = a_folder();
        let paths = paths_in(folder.path());
        std::fs::write(path(&paths), b"{not json").expect("the damaged file");
        assert!(load(&paths).sessions.is_empty());
        assert!(path(&paths).exists(), "the reader must not delete it");
    }
}
