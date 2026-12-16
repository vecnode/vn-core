//! The files the media downloader leaves in `downloads/` beside the executable.

use std::collections::BTreeMap;
use std::path::Path;

use crate::domain::downloads::{extension_of, is_media};
use crate::domain::state::{DownloadFile, DownloadsState};
use vn_core::time::format_unix;

use crate::host::paths::Paths;
use crate::host::store;

/// The sidecar that remembers where each file came from.
///
/// A file called `aula-07.m3u8.mp4` on disk does not say which host served it, and the
/// downloader is the only thing that knew. The map is name → host, kept beside the files so
/// it travels with a copied folder and is deleted with it.
const ORIGINS_FILE: &str = ".origins.json";

/// The most names the sidecar keeps; older entries fall off the front.
const MAX_ORIGINS: usize = 500;

/// Scan the downloader's folder for its outputs.
///
/// A folder that does not exist is empty, not broken: nothing has been downloaded yet, and
/// the page says that rather than showing a fault. A folder that exists and cannot be read
/// is a problem, and the sentence names it.
#[must_use]
pub fn scan(paths: &Paths) -> DownloadsState {
    let folder = &paths.downloads_dir;
    let origins = read_origins(folder);
    let mut problem = None;
    let mut files = Vec::new();
    match std::fs::read_dir(folder) {
        Ok(entries) => {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().to_string();
                if !is_media(&name) {
                    continue;
                }
                let metadata = entry.metadata().ok();
                let size = metadata.as_ref().map_or(0, std::fs::Metadata::len);
                let modified = metadata
                    .and_then(|meta| meta.modified().ok())
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or_else(String::new, |elapsed| format_unix(elapsed.as_secs() as i64));
                files.push(DownloadFile {
                    name: name.clone(),
                    size,
                    modified,
                    extension: extension_of(&name),
                    source: origins.get(&name).cloned().unwrap_or_default(),
                });
            }
        }
        Err(error) => {
            if folder.is_dir() {
                problem = Some(format!("Could not read {}: {error}", folder.display()));
            }
        }
    }
    files.sort_by(|left, right| right.modified.cmp(&left.modified));
    files.truncate(100);
    DownloadsState {
        files,
        folder: Some(folder.display().to_string()),
        problem,
    }
}

/// The folder's origin map, empty when there is none or it is unreadable.
fn read_origins(folder: &Path) -> BTreeMap<String, String> {
    std::fs::read_to_string(folder.join(ORIGINS_FILE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Record the host a finished download came from.
///
/// The name is the file's own, so a renamed file loses its origin rather than claiming
/// somebody else's. Writing is atomic and failure is not fatal: the file downloaded, and a
/// missing origin is a `—` in one column, not a broken download.
pub fn remember_origin(paths: &Paths, file: &Path, url: &str) {
    let Some(name) = file.file_name().and_then(|name| name.to_str()) else {
        return;
    };
    let Ok(parsed) = url::Url::parse(url) else {
        return;
    };
    let Some(host) = parsed.host_str() else {
        return;
    };
    let host = parsed
        .port()
        .map_or_else(|| host.to_owned(), |port| format!("{host}:{port}"));
    let folder = &paths.downloads_dir;
    let mut origins = read_origins(folder);
    origins.insert(name.to_owned(), host);
    while origins.len() > MAX_ORIGINS {
        let Some(first) = origins.keys().next().cloned() else {
            break;
        };
        origins.remove(&first);
    }
    let Ok(text) = serde_json::to_vec_pretty(&origins) else {
        return;
    };
    let _ = std::fs::create_dir_all(folder);
    let _ = store::write_atomic(&folder.join(ORIGINS_FILE), &text);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_folder() -> tempfile::TempDir {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        std::fs::create_dir_all(&root).expect("the workspace's temporary folder");
        tempfile::Builder::new()
            .prefix("vn-personal-downloads-")
            .tempdir_in(&root)
            .expect("a temporary folder")
    }

    #[test]
    fn a_recorded_origin_is_shown_on_the_scan() {
        let mut paths = Paths::resolve(None, None);
        let folder = a_folder();
        paths.downloads_dir = folder.path().to_path_buf();
        let file = folder.path().join("lecture.mp4");
        std::fs::write(&file, b"video").expect("the file");

        remember_origin(&paths, &file, "https://cdn.example.com/media/lecture.mp4");

        let state = scan(&paths);
        assert_eq!(state.files.len(), 1);
        assert_eq!(state.files[0].source, "cdn.example.com");
        assert!(folder.path().join(ORIGINS_FILE).is_file());
    }

    #[test]
    fn a_file_with_no_recorded_origin_says_nothing() {
        let mut paths = Paths::resolve(None, None);
        let folder = a_folder();
        paths.downloads_dir = folder.path().to_path_buf();
        std::fs::write(folder.path().join("lecture.mp4"), b"video").expect("the file");

        let state = scan(&paths);
        assert_eq!(state.files[0].source, "");
    }

    #[test]
    fn the_origin_of_a_url_with_a_port_keeps_the_port() {
        let mut paths = Paths::resolve(None, None);
        let folder = a_folder();
        paths.downloads_dir = folder.path().to_path_buf();
        let file = folder.path().join("x.mp4");
        std::fs::write(&file, b"x").expect("the file");

        remember_origin(&paths, &file, "https://example.com:8443/x.mp4");

        assert_eq!(scan(&paths).files[0].source, "example.com:8443");
    }
}
