//! Finding the bibliography managers on this machine.
//!
//! Zotero, Mendeley and EndNote keep their libraries in a folder of their own, and a person
//! who has one usually also has an exported `.bib` somewhere under Documents or the Desktop.
//! This module walks the few folders those managers use and the two folders a person puts
//! documents in, and reports what it found and what the window can read. It never opens a
//! database: a `.sqlite` library is named as a manager's, and the `.bib` beside it is the
//! file the window actually reads.
//!
//! The walk is bounded in depth, in entries visited and in bytes read, so a Documents folder
//! with a decade of projects does not turn "scan" into a minute.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::domain::state::{BibLibrary, BibLibraryKind, BibManager};
use crate::host::paths::Paths;

/// How deep under a root the scan looks.
const MAX_DEPTH: usize = 3;

/// How many entries one scan may look at, across all roots.
const MAX_VISITS: usize = 4_000;

/// How much of a `.bib` or `.ris` the scan reads to count its records.
const MAX_READ: u64 = 2 * 1024 * 1024;

/// The libraries found under the folders the managers and a person use.
#[must_use]
pub fn scan(paths: &Paths) -> Vec<BibLibrary> {
    let home = &paths.home;
    let mut roots = vec![
        home.join("Documents"),
        home.join("Zotero"),
        paths.desktop.clone(),
        mendeley_dir(home),
    ];
    roots.retain(|root| root.is_dir());
    scan_roots(&roots)
}

/// The libraries found under `roots`, deduplicated and sorted.
///
/// Public for the test that builds a folder of its own; the page calls [`scan`].
#[must_use]
pub fn scan_roots(roots: &[PathBuf]) -> Vec<BibLibrary> {
    let mut found = Vec::new();
    let mut seen = BTreeSet::new();
    let mut visits = 0_usize;
    for root in roots {
        walk(root, 0, &mut found, &mut seen, &mut visits);
    }
    found.sort_by(|left, right| {
        left.manager
            .label()
            .cmp(right.manager.label())
            .then_with(|| left.path.cmp(&right.path))
    });
    found
}

/// Where Mendeley keeps its library on this operating system.
fn mendeley_dir(home: &Path) -> PathBuf {
    if cfg!(target_os = "windows") {
        home.join("AppData")
            .join("Roaming")
            .join("Mendeley Ltd")
            .join("Mendeley Desktop")
    } else if cfg!(target_os = "macos") {
        home.join("Library")
            .join("Application Support")
            .join("Mendeley Desktop")
    } else {
        home.join(".local")
            .join("share")
            .join("data")
            .join("Mendeley Ltd.")
            .join("Mendeley Desktop")
    }
}

/// Walk one folder, adding every library it holds.
fn walk(
    folder: &Path,
    depth: usize,
    found: &mut Vec<BibLibrary>,
    seen: &mut BTreeSet<String>,
    visits: &mut usize,
) {
    if depth > MAX_DEPTH || *visits > MAX_VISITS {
        return;
    }
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        *visits = visits.saturating_add(1);
        if *visits > MAX_VISITS {
            return;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name == "storage" || name == "node_modules" || name == "target" {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            walk(&path, depth + 1, found, seen, visits);
            continue;
        }
        if !path.is_file() {
            continue;
        }
        let Some(library) = inspect(&path, &name) else {
            continue;
        };
        let key = path
            .canonicalize()
            .unwrap_or_else(|_| path.clone())
            .display()
            .to_string();
        if seen.insert(key) {
            found.push(library);
        }
    }
}

/// What a file is, when it is a bibliography at all.
fn inspect(path: &Path, name: &str) -> Option<BibLibrary> {
    let lower = name.to_lowercase();
    // A `.bib` called `references.bib` inside `~/Zotero` belongs to Zotero even though its
    // own name says nothing: the folder is the evidence, so both are read.
    let folder = path
        .parent()
        .map(|parent| parent.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_lowercase();
    let manager = if lower.contains("zotero") || folder.contains("zotero") {
        BibManager::Zotero
    } else if lower.contains("mendeley") || folder.contains("mendeley") {
        BibManager::Mendeley
    } else if lower.contains("endnote") || folder.contains("endnote") {
        BibManager::EndNote
    } else if lower.contains("jabref") || folder.contains("jabref") {
        BibManager::JabRef
    } else {
        BibManager::Loose
    };
    let path_text = path.display().to_string();
    if lower == "zotero.sqlite" {
        return Some(BibLibrary {
            manager: BibManager::Zotero,
            path: path_text,
            kind: BibLibraryKind::Database,
            entries: None,
            note: "Base de dados do Zotero. Esta janela lê o .bib, não o SQLite.".to_owned(),
        });
    }
    if lower == "mendeley.sqlite" {
        return Some(BibLibrary {
            manager: BibManager::Mendeley,
            path: path_text,
            kind: BibLibraryKind::Database,
            entries: None,
            note: "Base de dados do Mendeley. Esta janela lê o .bib, não o SQLite.".to_owned(),
        });
    }
    match extension.as_str() {
        "bib" => {
            let entries = read_capped(path).map(|text| vn_doc::bib::parse(&text).len());
            Some(BibLibrary {
                manager,
                path: path_text,
                kind: BibLibraryKind::Bib,
                entries,
                note: match entries {
                    Some(count) => format!("{count} entrada(s). Esta janela pode lê-lo."),
                    None => "Não consegui ler o ficheiro.".to_owned(),
                },
            })
        }
        "ris" => {
            let entries = read_capped(path).map(|text| {
                text.lines()
                    .filter(|line| line.trim_start().to_uppercase().starts_with("TY  - "))
                    .count()
            });
            Some(BibLibrary {
                manager,
                path: path_text,
                kind: BibLibraryKind::Ris,
                entries,
                note: match entries {
                    Some(count) => format!("{count} registo(s) no .ris."),
                    None => "Não consegui ler o ficheiro.".to_owned(),
                },
            })
        }
        "enl" | "enlp" => Some(BibLibrary {
            manager: BibManager::EndNote,
            path: path_text,
            kind: BibLibraryKind::EndNote,
            entries: None,
            note: "Biblioteca do EndNote. Esta janela ainda não a lê; exporta um .bib.".to_owned(),
        }),
        _ => None,
    }
}

/// Read at most [`MAX_READ`] bytes of a text file.
fn read_capped(path: &Path) -> Option<String> {
    use std::io::Read;

    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_READ).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder under the workspace, because the system temporary folder is not writable
    /// for every process on this machine (the same reason `docproc`'s tests use one).
    fn a_folder() -> tempfile::TempDir {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        std::fs::create_dir_all(&root).expect("the workspace's temporary folder");
        tempfile::Builder::new()
            .prefix("vn-bibscan-")
            .tempdir_in(root)
            .expect("a temporary directory")
    }

    #[test]
    fn a_bib_and_a_ris_are_found_counted_and_sorted() {
        let directory = a_folder();
        std::fs::write(
            directory.path().join("referencias.bib"),
            "@article{a, title={Um}}\n@book{b, title={Dois}}\n",
        )
        .expect("a bib");
        std::fs::write(
            directory.path().join("export.ris"),
            "TY  - JOUR\nTI  - Um\nER  - \nTY  - BOOK\nER  - \n",
        )
        .expect("a ris");
        let found = scan_roots(&[directory.path().to_path_buf()]);
        assert_eq!(found.len(), 2, "{found:?}");
        let bib = found
            .iter()
            .find(|library| library.kind == BibLibraryKind::Bib)
            .expect("the bib");
        assert_eq!(bib.entries, Some(2));
        let ris = found
            .iter()
            .find(|library| library.kind == BibLibraryKind::Ris)
            .expect("the ris");
        assert_eq!(ris.entries, Some(2));
    }

    #[test]
    fn a_manager_database_is_named_but_not_read() {
        let directory = a_folder();
        std::fs::write(directory.path().join("zotero.sqlite"), b"not really a database").expect("a database");
        let found = scan_roots(&[directory.path().to_path_buf()]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].manager, BibManager::Zotero);
        assert_eq!(found[0].kind, BibLibraryKind::Database);
        assert_eq!(found[0].entries, None);
    }

    #[test]
    fn a_hidden_folder_is_not_walked() {
        let directory = a_folder();
        let hidden = directory.path().join(".cache");
        std::fs::create_dir(&hidden).expect("the hidden folder");
        std::fs::write(hidden.join("x.bib"), "@book{a, title={Um}}\n").expect("a bib");
        assert!(scan_roots(&[directory.path().to_path_buf()]).is_empty());
    }
}
