//! The bibliography: what the `.bib` holds, and whether the Zotero library is installed.
//!
//! The window reads the file as it is, so a machine with no Zotero still has a bibliography.
//! There is no Zotero SQLite reader here and nothing in this module writes the `.bib`: the
//! report says which of the two was found, and the page shows the file's own text.

use std::io::Read;
use std::path::{Path, PathBuf};

use crate::domain::settings::AppConfig;
use crate::domain::state::{BibEntryView, BibReport, BibState};

use crate::host::paths::Paths;

/// The most of a `.bib` this window reads: 200 KiB is thousands of entries, and a cap keeps a
/// runaway file from becoming the window's memory.
const MAX_SOURCE: u64 = 200 * 1024;

/// One reading of the `.bib`: the entries and the text they came from.
struct BibFile {
    /// The entries, in file order.
    entries: Vec<vn_doc::bib::Entry>,
    /// The text they were read from, capped at [`MAX_SOURCE`].
    text: String,
}

/// Resolve the Zotero data folder.
#[must_use]
pub fn data_dir(config: &AppConfig, paths: &Paths) -> PathBuf {
    config
        .zotero
        .data_dir
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map_or_else(|| paths.home.join("Zotero"), |value| paths.expand_tilde(value))
}

/// Resolve the `.bib` path.
#[must_use]
pub fn bib_path(config: &AppConfig, paths: &Paths) -> PathBuf {
    if let Some(value) = config
        .zotero
        .bib_path
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        return paths.expand_tilde(value);
    }
    paths
        .repo_root
        .clone()
        .unwrap_or_else(|| paths.data_dir.clone())
        .join("zotero")
        .join("references.bib")
}

/// Read and parse the `.bib` at `path`.
///
/// `None` means there is nothing to show: the file is missing, cannot be read, or holds no
/// entry. A file that is not UTF-8 is read lossily rather than refused, because a `.bib`
/// written on another machine is still a bibliography.
fn read(path: &Path) -> Option<BibFile> {
    let mut reader = std::fs::File::open(path).ok()?.take(MAX_SOURCE);
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let entries = vn_doc::bib::parse(&text);
    if entries.is_empty() {
        return None;
    }
    Some(BibFile { entries, text })
}

/// The citation keys pinned in `citekeys.json` beside the `.bib`.
fn citekey_count(path: &Path) -> usize {
    std::fs::read_to_string(path.with_file_name("citekeys.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| value.as_object().map(serde_json::Map::len))
        .unwrap_or(0)
}

/// Report what the `.bib` holds and whether Zotero is installed.
///
/// The file is the source of truth: a machine with no Zotero still has a bibliography, so the
/// state is [`BibState::Ready`] whenever the `.bib` can be read. [`BibState::NoLibrary`] is
/// reserved for the machine with neither, and names both places that were looked at.
#[must_use]
pub fn status(config: &AppConfig, paths: &Paths) -> BibState {
    let data = data_dir(config, paths);
    let has_library = data.join("zotero.sqlite").exists();
    let path = bib_path(config, paths);
    let citekeys = citekey_count(&path);
    let shown = path.display().to_string();
    let Some(file) = read(&path) else {
        if has_library {
            // The library is there and the file is not: there is nothing to draw, but the
            // page can still say which half is missing instead of calling both absent.
            return BibState::Ready(BibReport {
                entries: 0,
                citekeys,
                path: Some(shown),
                note: format!(
                    "O Zotero está presente; não encontrei um .bib com entradas em {}.",
                    path.display()
                ),
                has_library,
                ..BibReport::default()
            });
        }
        return BibState::NoLibrary(format!(
            "Não encontrei um .bib com entradas em {}, nem a biblioteca do Zotero em {}. \
             Aponte [zotero] bib_path ou data_dir para os caminhos certos, ou instale o Zotero.",
            path.display(),
            data.display()
        ));
    };
    let citations = file
        .entries
        .iter()
        .map(|entry| BibEntryView {
            key: entry.key.clone(),
            kind: entry.kind.clone(),
            title: entry.title.clone().unwrap_or_default(),
            authors: entry.authors.join("; "),
            year: entry.year.clone().unwrap_or_default(),
            venue: entry.venue.clone().unwrap_or_default(),
        })
        .collect();
    let note = if has_library {
        "O ficheiro .bib foi lido; o Zotero está presente.".to_owned()
    } else {
        "O ficheiro .bib foi lido; a biblioteca do Zotero não está instalada nesta máquina.".to_owned()
    };
    BibState::Ready(BibReport {
        items: 0,
        entries: file.entries.len(),
        citekeys,
        path: Some(shown),
        note,
        citations,
        has_library,
        source: file.text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `.bib` and a data folder of the test's own, so the real home is never read.
    fn fixture(text: &str) -> tempfile::TempDir {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        std::fs::create_dir_all(&root).expect("the workspace's temporary folder");
        let directory = tempfile::Builder::new()
            .prefix("vn-core-demo-bib-")
            .tempdir_in(&root)
            .expect("a temporary directory");
        std::fs::write(directory.path().join("references.bib"), text).expect("the fixture .bib");
        directory
    }

    /// A configuration that points both halves of the bibliography at `directory`.
    fn config(directory: &Path) -> AppConfig {
        AppConfig {
            zotero: crate::domain::settings::ZoteroConfig {
                bib_path: Some(directory.join("references.bib").display().to_string()),
                data_dir: Some(directory.join("zotero").display().to_string()),
            },
            ..AppConfig::default()
        }
    }

    #[test]
    fn a_bib_is_ready_even_when_zotero_is_not_installed() {
        let directory = fixture(
            "@article{a, title = {Notas sobre o protocolo}, author = {Arandas, Luís}, \
             year = {2026}}",
        );
        let state = status(&config(directory.path()), &Paths::resolve(None, None));
        match state {
            BibState::Ready(report) => {
                assert_eq!(report.entries, 1);
                assert!(!report.has_library);
                assert_eq!(report.citations.len(), 1);
                assert_eq!(report.citations[0].key, "a");
                assert_eq!(report.citations[0].authors, "Arandas, Luís");
                assert!(report.note.contains("não está instalada"));
                assert!(report.source.contains("@article"));
            }
            other => panic!("expected a ready report, got {other:?}"),
        }
    }

    #[test]
    fn neither_a_bib_nor_a_library_is_no_library() {
        let directory = fixture("");
        let state = status(&config(directory.path()), &Paths::resolve(None, None));
        match state {
            BibState::NoLibrary(reason) => {
                assert!(reason.contains("references.bib"), "the reason names the .bib");
                assert!(reason.contains("zotero"), "the reason names the data folder");
            }
            other => panic!("expected the no-library warning, got {other:?}"),
        }
    }

    #[test]
    fn a_library_without_a_bib_is_still_ready() {
        let directory = fixture("");
        std::fs::create_dir_all(directory.path().join("zotero")).expect("the data folder");
        std::fs::write(directory.path().join("zotero/zotero.sqlite"), b"").expect("the database");
        let state = status(&config(directory.path()), &Paths::resolve(None, None));
        match state {
            BibState::Ready(report) => {
                assert!(report.has_library);
                assert_eq!(report.entries, 0);
                assert!(report.note.contains("Zotero está presente"));
            }
            other => panic!("expected a ready report, got {other:?}"),
        }
    }
}
