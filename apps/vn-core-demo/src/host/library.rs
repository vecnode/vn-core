//! Reading `library/` and its sidecar, without touching either.

use std::path::Path;

use crate::domain::library::{Portal, derive_title, norm_tags};
use crate::domain::state::{LibraryDoc, LibraryState};

use crate::host::paths::Paths;

/// The largest PDF whose page count is read while scanning.
///
/// Counting a page needs the page tree, and a very large file would make every refresh read
/// hundreds of megabytes to fill one column. Above this the table says `—`, which is honest;
/// opening the document still shows the real count.
#[cfg(feature = "pdf")]
const MAX_COUNT_BYTES: u64 = 16 * 1024 * 1024;

/// Scan the library.
#[must_use]
pub fn scan(paths: &Paths) -> LibraryState {
    let Some(folder) = paths.library_dir.as_ref() else {
        return LibraryState {
            docs: Vec::new(),
            folder: None,
            problem: Some("No repository was found, so there is no library/ folder to read.".to_owned()),
        };
    };
    if !folder.is_dir() {
        return LibraryState {
            docs: Vec::new(),
            folder: Some(folder.display().to_string()),
            problem: Some(
                "The library folder does not exist yet. Open the Library app to create it.".to_owned(),
            ),
        };
    }
    let portal = read_portal(folder);
    let mut docs = Vec::new();
    walk(folder, folder, &portal, &mut docs, 0);
    docs.sort_by(|left, right| {
        right
            .year
            .cmp(&left.year)
            .then_with(|| left.title.to_lowercase().cmp(&right.title.to_lowercase()))
    });
    LibraryState {
        docs,
        folder: Some(folder.display().to_string()),
        problem: None,
    }
}

fn read_portal(folder: &Path) -> Portal {
    let path = folder.join(".portal").join("portal.json");
    let Ok(text) = std::fs::read_to_string(path) else {
        return Portal::default();
    };
    let text = text.trim_start_matches('\u{feff}');
    serde_json::from_str(text).unwrap_or_default()
}

fn walk(root: &Path, folder: &Path, portal: &Portal, docs: &mut Vec<LibraryDoc>, depth: usize) {
    if depth > 6 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            walk(root, &path, portal, docs, depth + 1);
            continue;
        }
        if !name.to_ascii_lowercase().ends_with(".pdf") {
            continue;
        }
        let Ok(relative) = path.strip_prefix(root) else {
            continue;
        };
        let relative = relative.to_string_lossy().replace('\\', "/");
        let stem = name.trim_end_matches(".pdf").trim_end_matches(".PDF");
        let (year, author, title) = derive_title(stem);
        let override_entry = portal.get(&relative);
        let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
        #[cfg(feature = "pdf")]
        let pages = count_pages(&path, size);
        #[cfg(not(feature = "pdf"))]
        let pages = None;
        let folder_name = relative
            .rsplit_once('/')
            .map_or_else(String::new, |(folder, _)| folder.to_owned());
        docs.push(LibraryDoc {
            rel: relative.clone(),
            title: override_entry
                .and_then(|entry| entry.title.clone())
                .filter(|value| !value.trim().is_empty())
                .unwrap_or(title),
            author: override_entry
                .and_then(|entry| entry.author.clone())
                .filter(|value| !value.trim().is_empty())
                .unwrap_or(author),
            year: override_entry
                .and_then(|entry| entry.year.clone())
                .filter(|value| !value.trim().is_empty())
                .unwrap_or(year),
            size,
            pages,
            tags: override_entry
                .map(|entry| norm_tags(entry.tags.iter().map(String::as_str)))
                .unwrap_or_default(),
            folder: folder_name,
        });
    }
}

/// How many pages a PDF has, without extracting its text.
///
/// `vn-pdf` walks the page tree and, with the text budget at zero, does not collect a word
/// of it. A file that is too large, or that the reader refuses, has no count to show.
#[cfg(feature = "pdf")]
fn count_pages(path: &Path, size: u64) -> Option<u32> {
    if size == 0 || size > MAX_COUNT_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let limits = vn_pdf::Limits {
        max_text_bytes: 0,
        max_inflate_bytes: 32 * 1024 * 1024,
        ..vn_pdf::Limits::default()
    };
    let document = vn_pdf::load(&bytes, &limits).ok()?;
    u32::try_from(document.pages.len()).ok()
}

#[cfg(all(test, feature = "pdf"))]
mod tests {
    use super::*;

    fn a_folder() -> tempfile::TempDir {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        std::fs::create_dir_all(&root).expect("the workspace's temporary folder");
        tempfile::Builder::new()
            .prefix("vn-personal-pages-")
            .tempdir_in(&root)
            .expect("a temporary folder")
    }

    #[test]
    fn a_file_too_large_to_count_says_so_without_reading_it() {
        let folder = a_folder();
        let file = folder.path().join("big.pdf");
        std::fs::write(&file, b"%PDF-1.7\n").expect("the file");
        assert_eq!(count_pages(&file, MAX_COUNT_BYTES + 1), None);
    }
}
