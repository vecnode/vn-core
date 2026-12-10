//! Markdown to PDF: reading the files, and writing the bytes.
//!
//! The engine is [`vn_doc`]: the Markdown model, the page layout, the bundled faces and the
//! writer. This module owns the part that needs a disk — finding the sources, reading the
//! front matter, decoding the pictures, choosing the output folder and replacing a file
//! atomically — so the decisions a document is made of stay pure and testable in the suite.
//!
//! The sequence is the same for one file and for ten: every source becomes a
//! [`vn_doc::convert::Part`], the parts are composed once, and the book is written once.
//! A folder keeps its old meaning (each `.md` its own PDF); several named inputs are one
//! book, in the order the person listed them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, bail};
use pulldown_cmark::Parser;
use vn_core::output::LogEntry;
use vn_doc::ConvertOptions;
use vn_doc::convert::{Part, compose};
use vn_doc::outline::{Heading, outline, split_frontmatter};
use vn_doc::pdf::{Image, render};

use crate::domain::docproc::{ConvertReport, ConvertedFile, SourcePreview};
use crate::host::paths::Paths;
use crate::host::store;

/// The largest Markdown file that will be read.
const MAX_MARKDOWN_BYTES: u64 = 8 * 1024 * 1024;

/// The largest image that will be handed to the layout engine.
const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;

/// How much of one Markdown file the preview reads.
const PREVIEW_PER_FILE: usize = 256 * 1024;

/// How much Markdown the preview reads in total.
const PREVIEW_TOTAL: usize = 512 * 1024;

/// Read the Markdown a preview is laid out from.
///
/// The same files the conversion would read, in the same order: a folder is walked (and
/// sorted) like a conversion, several named files keep the order given, and a file that is
/// not Markdown is refused rather than silently skipped. The text is capped, because a
/// preview of an eight-megabyte document would spend a frame on a page nobody scrolls to;
/// the note says the cap was reached, and the conversion still reads the whole file.
///
/// # Errors
///
/// An input does not exist, is not Markdown, or cannot be read; or nothing Markdown was
/// found under a folder.
pub fn read_sources(inputs: &[String]) -> anyhow::Result<SourcePreview> {
    if inputs.is_empty() {
        bail!("nothing was handed to the preview");
    }
    let mut sources: Vec<PathBuf> = Vec::new();
    let mut seen = BTreeSet::new();
    for input in inputs {
        let root = std::fs::canonicalize(input).with_context(|| format!("could not find {input}"))?;
        if root.is_dir() {
            for source in collect_markdown(&root)? {
                if seen.insert(source.clone()) {
                    sources.push(source);
                }
            }
        } else if root.is_file() && is_markdown(&root) {
            if seen.insert(root.clone()) {
                sources.push(root);
            }
        } else {
            bail!("{} is not a Markdown file or a folder", root.display());
        }
    }
    if sources.is_empty() {
        bail!("no .md or .markdown file was found in the sequence");
    }

    let mut text = String::new();
    let mut truncated = false;
    let mut note = None;
    for source in &sources {
        let (piece, cut) = read_capped(source, PREVIEW_PER_FILE)
            .with_context(|| format!("could not read {}", source.display()))?;
        truncated |= cut;
        let piece = piece.strip_prefix('\u{feff}').unwrap_or(&piece);
        let separator = if text.is_empty() { "" } else { "\n\n" };
        let room = PREVIEW_TOTAL.saturating_sub(text.len() + separator.len());
        if room == 0 {
            truncated = true;
            break;
        }
        text.push_str(separator);
        if piece.len() > room {
            text.push_str(&piece[..floor_boundary(piece, room)]);
            truncated = true;
            break;
        }
        text.push_str(piece);
    }
    if truncated {
        note = Some(format!(
            "A pré-visualização mostra o início do documento (até {} KiB). A conversão lê-o todo.",
            PREVIEW_TOTAL / 1024
        ));
    }
    Ok(SourcePreview {
        text,
        name: sources
            .first()
            .and_then(|source| source.file_stem())
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Documento".to_owned()),
        files: sources.len(),
        truncated,
        note,
    })
}

/// Read at most `max` bytes of a file as UTF-8, and whether there was more.
fn read_capped(path: &Path, max: usize) -> std::io::Result<(String, bool)> {
    use std::io::Read;

    let file = std::fs::File::open(path)?;
    let mut bytes = Vec::with_capacity(max.min(64 * 1024));
    file.take(max as u64 + 1).read_to_end(&mut bytes)?;
    let truncated = bytes.len() > max;
    bytes.truncate(max);
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    // A cut in the middle of a multi-byte character becomes a replacement character; it is
    // the last one, and dropping it keeps the preview from ending in an invented glyph.
    while text.ends_with('\u{fffd}') {
        text.pop();
    }
    Ok((text, truncated))
}

/// The largest index at or below `max` that is a UTF-8 boundary.
fn floor_boundary(text: &str, max: usize) -> usize {
    let mut end = max.min(text.len());
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    end
}

/// Convert the Markdown the person named.
///
/// One input is one document: a file becomes one PDF, and a folder keeps its old meaning —
/// every `.md` under it becomes its own PDF, mirroring the folder's structure under a
/// timestamped folder in the output root. Several inputs are one book: they are read in the
/// order given, numbered as one outline, and written as a single PDF.
///
/// # Errors
///
/// An input does not exist or is not Markdown, nothing under a folder is Markdown, a file
/// cannot be read, or the PDF engine refuses a document.
pub fn convert(
    _paths: &Paths,
    inputs: &[String],
    output_root: &Path,
    options: &ConvertOptions,
    cancel: &AtomicBool,
    report: &mut dyn FnMut(LogEntry),
) -> anyhow::Result<ConvertReport> {
    if inputs.is_empty() {
        bail!("nothing was handed to the converter");
    }
    let mut roots = Vec::with_capacity(inputs.len());
    for input in inputs {
        roots.push(std::fs::canonicalize(input).with_context(|| format!("could not find {input}"))?);
    }
    let stamp = folder_stamp();
    let folder = output_root.join(format!("pdf-{stamp}"));
    std::fs::create_dir_all(&folder)
        .map_err(|error| anyhow::anyhow!("could not create {}: {error}", folder.display()))?;

    let mut converted = Vec::new();
    let mut warnings = 0_usize;

    if roots.len() == 1 {
        let root = &roots[0];
        let sources = collect_markdown(root)?;
        if sources.is_empty() {
            bail!("no .md or .markdown file was found under {}", root.display());
        }
        let base = if root.is_dir() {
            root.clone()
        } else {
            root.parent().unwrap_or(root).to_path_buf()
        };
        for source in sources {
            if cancel.load(Ordering::Relaxed) {
                bail!("cancelled");
            }
            let relative = source.strip_prefix(&base).unwrap_or(&source);
            let output = folder.join(relative).with_extension("pdf");
            if let Some(parent) = output.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|error| anyhow::anyhow!("could not create {}: {error}", parent.display()))?;
            }
            let outcome = convert_one(&source, &output, options, cancel, report)?;
            warnings += outcome.warnings;
            converted.push(ConvertedFile {
                source: source.display().to_string(),
                output: output.display().to_string(),
                pages: outcome.pages,
            });
            report(LogEntry::Info(format!(
                "[DOC] {} → {} ({} página(s))",
                relative.display(),
                output.display(),
                outcome.pages
            )));
        }
    } else {
        let mut sources: Vec<PathBuf> = Vec::new();
        let mut seen = BTreeSet::new();
        for root in &roots {
            if root.is_dir() {
                for source in collect_markdown(root)? {
                    if seen.insert(source.clone()) {
                        sources.push(source);
                    }
                }
            } else if root.is_file() && is_markdown(root) {
                if seen.insert(root.clone()) {
                    sources.push(root.clone());
                }
            } else {
                bail!("{} is not a Markdown file or a folder", root.display());
            }
        }
        if sources.is_empty() {
            bail!("no .md or .markdown file was found in the sequence");
        }
        let output = folder.join(format!("{}-sequencia.pdf", stem_of(&sources[0])));
        let outcome = convert_sequence(&sources, &output, options, cancel, report)?;
        warnings += outcome.warnings;
        let listed = sources
            .iter()
            .map(|source| source.display().to_string())
            .collect::<Vec<_>>()
            .join(" + ");
        converted.push(ConvertedFile {
            source: listed,
            output: output.display().to_string(),
            pages: outcome.pages,
        });
        report(LogEntry::Info(format!(
            "[DOC] {} documento(s) → {} ({} página(s))",
            sources.len(),
            output.display(),
            outcome.pages
        )));
    }

    Ok(ConvertReport {
        folder: folder.display().to_string(),
        files: converted,
        warnings,
    })
}

/// Create the output folder when it is missing, then ask it to take a file.
///
/// The default output is `output/` beside the executable, which a fresh distribution does
/// not ship; the folder is made once, and the write test then proves it is usable rather
/// than merely present.
///
/// # Errors
///
/// The folder cannot be created, or a file cannot be written in it.
pub fn prepare_output_root(root: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(root)?;
    check_output_root(root)
}

/// Whether a folder can take the PDFs, without leaving anything behind.
///
/// The conversion creates a folder under the root. A root that refuses a single file — a
/// Desktop this process may not write (a low-integrity window, a folder the person does not
/// own, a read-only drive) — refuses the folder too, and it is better to ask where the PDFs
/// should go than to fail after the work.
///
/// # Errors
///
/// The root is not an existing folder, or a file cannot be written in it.
pub fn check_output_root(root: &Path) -> std::io::Result<()> {
    if !root.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("{} is not a folder", root.display()),
        ));
    }
    let probe = root.join(format!(".vn-personal-write-{}", std::process::id()));
    std::fs::write(&probe, b"vn-personal")?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

/// The folders worth offering when the one the person asked for refuses the write.
///
/// Both belong to the application, not to a guess: its own data folder, which survives a
/// restart, and the system's temporary folder, which is the one place a lowered-integrity
/// process can always write. Only the ones that answer a write test are offered.
#[must_use]
pub fn suggested_roots(paths: &Paths) -> Vec<String> {
    [
        paths.data_dir.join("pdf"),
        std::env::temp_dir().join("vn-personal-pdf"),
    ]
    .into_iter()
    .filter(|root| std::fs::create_dir_all(root).is_ok() && check_output_root(root).is_ok())
    .map(|root| root.display().to_string())
    .collect()
}

/// What one document produced.
struct Outcome {
    /// How many warnings the engine reported.
    warnings: usize,
    /// How many pages the PDF has.
    pages: usize,
}

/// One source, read and measured.
struct Prepared {
    /// The part the engine lays out.
    part: Part,
    /// The pictures it names, decoded.
    images: BTreeMap<String, Image>,
}

/// Read one Markdown file without laying it out.
fn prepare(
    source: &Path,
    options: &ConvertOptions,
    first: bool,
    report: &mut dyn FnMut(LogEntry),
) -> anyhow::Result<Prepared> {
    let size = std::fs::metadata(source)
        .with_context(|| format!("could not read {}", source.display()))?
        .len();
    if size > MAX_MARKDOWN_BYTES {
        bail!(
            "{} is larger than the {} MiB limit",
            source.display(),
            MAX_MARKDOWN_BYTES / 1024 / 1024
        );
    }
    let text =
        std::fs::read_to_string(source).with_context(|| format!("could not read {}", source.display()))?;
    let text = text.trim_start_matches('\u{feff}');
    let (mut meta, body) = split_frontmatter(text);
    // The page's title and author are the book's, not the first file's, so they win over
    // the front matter when the person typed one. Later files keep their own.
    if first {
        if !options.title.trim().is_empty() {
            meta.title = Some(options.title.trim().to_owned());
        }
        if !options.author.trim().is_empty() {
            meta.author = Some(options.author.trim().to_owned());
        }
    }
    let images = collect_images(body, source, report)?;
    let headings: Vec<Heading> = outline(body, &options.flow).headings;
    let fallback = source
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("Documento")
        .to_owned();
    Ok(Prepared {
        part: Part {
            meta,
            body: body.to_owned(),
            headings,
            fallback,
        },
        images,
    })
}

/// Lay the prepared documents out with the engine and write the PDF.
fn render_parts(parts: Vec<Prepared>, output: &Path, options: &ConvertOptions) -> anyhow::Result<usize> {
    let mut documents = Vec::with_capacity(parts.len());
    let mut images = BTreeMap::new();
    for prepared in parts {
        documents.push(prepared.part);
        images.extend(prepared.images);
    }
    let book = compose(&documents, images, options).map_err(|error| anyhow::anyhow!("{error}"))?;
    let bytes = render(
        &book.layout,
        &book.frame,
        &book.fonts,
        &book.images,
        &book.metadata,
    );
    if !bytes.starts_with(b"%PDF") {
        bail!("the writer produced no PDF for {}", output.display());
    }
    write_atomic(output, &bytes)?;
    Ok(book.len())
}

/// Decode an image into the RGB the writer embeds.
fn decode_image(bytes: &[u8]) -> Option<Image> {
    let image = image::load_from_memory(bytes).ok()?.to_rgb8();
    let (width, height) = image.dimensions();
    Some(Image {
        width,
        height,
        rgb: image.into_raw(),
    })
}

/// Convert one Markdown file.
fn convert_one(
    source: &Path,
    output: &Path,
    options: &ConvertOptions,
    _cancel: &AtomicBool,
    report: &mut dyn FnMut(LogEntry),
) -> anyhow::Result<Outcome> {
    let prepared = prepare(source, options, true, report)?;
    let pages = render_parts(vec![prepared], output, options)?;
    Ok(Outcome { warnings: 0, pages })
}

/// Convert several Markdown files into one PDF, in the order given.
fn convert_sequence(
    sources: &[PathBuf],
    output: &Path,
    options: &ConvertOptions,
    cancel: &AtomicBool,
    report: &mut dyn FnMut(LogEntry),
) -> anyhow::Result<Outcome> {
    let mut parts = Vec::with_capacity(sources.len());
    for source in sources {
        if cancel.load(Ordering::Relaxed) {
            bail!("cancelled");
        }
        report(LogEntry::Info(format!("[DOC] incluído: {}", source.display())));
        parts.push(prepare(source, options, parts.is_empty(), report)?);
    }
    let pages = render_parts(parts, output, options)?;
    Ok(Outcome { warnings: 0, pages })
}

/// Write a file through a sibling temporary file, then rename it.
fn write_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let parent = path.parent().context("the output has no folder")?;
    let temporary = parent.join(format!(
        ".{}.tmp",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("output")
    ));
    std::fs::write(&temporary, bytes).with_context(|| format!("could not write {}", temporary.display()))?;
    std::fs::rename(&temporary, path)
        .with_context(|| format!("could not move {} into place", path.display()))?;
    Ok(())
}

/// Every Markdown file under a path, sorted so a run is reproducible.
fn collect_markdown(root: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    if root.is_file() {
        if is_markdown(root) {
            found.push(root.to_path_buf());
        }
        return Ok(found);
    }
    walk(root, &mut found, 0)?;
    found.sort();
    Ok(found)
}

fn walk(folder: &Path, found: &mut Vec<PathBuf>, depth: usize) -> anyhow::Result<()> {
    if depth > 6 {
        return Ok(());
    }
    let entries =
        std::fs::read_dir(folder).with_context(|| format!("could not list {}", folder.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            walk(&path, found, depth + 1)?;
        } else if is_markdown(&path) {
            found.push(path);
        }
    }
    Ok(())
}

fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("md") || extension.eq_ignore_ascii_case("markdown")
        })
}

/// Read every local image a document names, by the name the Markdown uses.
///
/// A remote address is left to the writer to skip: the converter never fetches a picture,
/// so a document that points at the internet cannot make this process open a socket.
fn collect_images(
    markdown: &str,
    source: &Path,
    report: &mut dyn FnMut(LogEntry),
) -> anyhow::Result<BTreeMap<String, Image>> {
    let mut images = BTreeMap::new();
    let base = source.parent().unwrap_or(source);
    let parser = Parser::new_ext(markdown, vn_doc::model::options()).filter_map(|event| {
        if let pulldown_cmark::Event::Start(pulldown_cmark::Tag::Image { dest_url, .. }) = event {
            Some(dest_url.to_string())
        } else {
            None
        }
    });
    for destination in parser {
        if destination.starts_with("http://")
            || destination.starts_with("https://")
            || destination.starts_with("data:")
        {
            continue;
        }
        let relative = Path::new(&destination);
        if relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
        {
            report(LogEntry::Info(format!(
                "[DOC] ignoring image outside the folder: {destination}"
            )));
            continue;
        }
        let path = base.join(relative);
        let Ok(metadata) = std::fs::metadata(&path) else {
            report(LogEntry::Info(format!(
                "[DOC] image not found: {}",
                path.display()
            )));
            continue;
        };
        if metadata.len() > MAX_IMAGE_BYTES {
            report(LogEntry::Info(format!(
                "[DOC] image is too large: {}",
                path.display()
            )));
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if let Some(image) = decode_image(&bytes) {
            images.insert(destination, image);
        } else {
            report(LogEntry::Info(format!(
                "[DOC] image could not be read: {}",
                path.display()
            )));
        }
    }
    Ok(images)
}

/// The name a sequence takes from its first document.
fn stem_of(path: &Path) -> String {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.trim().is_empty())
        .unwrap_or("documento")
        .to_owned()
}

/// A folder-safe timestamp for the output folder.
fn folder_stamp() -> String {
    let raw = vn_core::time::format_unix(store::now_unix());
    raw.chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '-'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vn_doc::Template;

    fn a_folder() -> tempfile::TempDir {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        std::fs::create_dir_all(&root).expect("the workspace's temporary folder");
        tempfile::Builder::new()
            .prefix("vn-personal-docproc-")
            .tempdir_in(&root)
            .expect("a temporary directory")
    }

    #[test]
    fn the_output_folder_is_created_and_then_must_take_a_file() {
        let directory = a_folder();
        let output = directory.path().join("output");
        assert!(!output.exists());
        assert!(prepare_output_root(&output).is_ok());
        assert!(output.is_dir(), "the folder is made on the first run");

        let file = directory.path().join("not-a-folder");
        std::fs::write(&file, b"x").expect("a file");
        assert!(
            prepare_output_root(&file).is_err(),
            "a file cannot become the output folder"
        );
    }

    #[test]
    fn the_write_test_names_a_folder_that_cannot_take_a_file() {
        let directory = a_folder();
        assert!(check_output_root(directory.path()).is_ok());

        let file = directory.path().join("a-file");
        std::fs::write(&file, b"x").expect("a file");
        assert!(
            check_output_root(&file).is_err(),
            "a file cannot be used as an output folder"
        );
        let missing = directory.path().join("not-there");
        assert!(
            check_output_root(&missing).is_err(),
            "a folder that does not exist is not silently created by the test"
        );
    }

    #[test]
    fn a_conversion_reports_how_many_pages_it_wrote() {
        let options = ConvertOptions::for_template(Template::Report);
        let directory = a_folder();
        let source = directory.path().join("note.md");
        std::fs::write(
            &source,
            "---\ntitle: Relatório Anual\nauthor: L. Arandas\n---\n\n# Introdução\n\nUm parágrafo.\n",
        )
        .expect("a markdown file");
        let paths = Paths::resolve(None, None);
        let cancel = AtomicBool::new(false);
        let mut quiet = |_: LogEntry| {};
        let report = convert(
            &paths,
            &[source.display().to_string()],
            directory.path(),
            &options,
            &cancel,
            &mut quiet,
        )
        .expect("a convertible document");
        let bytes = std::fs::read(&report.files[0].output).expect("the PDF");
        let pdf = vn_pdf::load(&bytes, &vn_pdf::Limits::default()).expect("vn-pdf parses it");
        assert_eq!(report.files[0].pages, pdf.pages.len());
    }

    #[test]
    fn only_markdown_files_are_collected() {
        let directory = a_folder();
        std::fs::write(directory.path().join("a.md"), "# A").expect("a");
        std::fs::write(directory.path().join("b.txt"), "b").expect("b");
        std::fs::create_dir_all(directory.path().join("sub")).expect("sub");
        std::fs::write(directory.path().join("sub").join("c.markdown"), "# C").expect("c");
        let found = collect_markdown(directory.path()).expect("the walk");
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn a_sequence_is_one_pdf_and_the_report_says_so() {
        let options = ConvertOptions::for_template(Template::Report);
        let directory = a_folder();
        let first = directory.path().join("primeiro.md");
        let second = directory.path().join("segundo.md");
        std::fs::write(&first, "---\ntitle: Primeiro Livro\n---\n\n# Primeiro\n\nUm.\n")
            .expect("the first file");
        std::fs::write(&second, "# Segundo\n\nOutro.\n").expect("the second file");
        let paths = Paths::resolve(None, None);
        let cancel = AtomicBool::new(false);
        let mut quiet = |_: LogEntry| {};
        let report = convert(
            &paths,
            &[first.display().to_string(), second.display().to_string()],
            directory.path(),
            &options,
            &cancel,
            &mut quiet,
        )
        .expect("a convertible sequence");
        assert_eq!(report.files.len(), 1, "a sequence is one PDF");
        let bytes = std::fs::read(&report.files[0].output).expect("the PDF");
        let pdf = vn_pdf::load(&bytes, &vn_pdf::Limits::default()).expect("vn-pdf parses it");
        assert!(pdf.pages.len() >= 3, "a cover, a contents and the body");
    }

    #[test]
    fn a_cancel_before_the_second_document_stops_the_sequence() {
        let options = ConvertOptions::for_template(Template::Folio);
        let directory = a_folder();
        let first = directory.path().join("um.md");
        let second = directory.path().join("dois.md");
        std::fs::write(&first, "# Um\n\nTexto.\n").expect("the first file");
        std::fs::write(&second, "# Dois\n\nTexto.\n").expect("the second file");
        let paths = Paths::resolve(None, None);
        let cancel = AtomicBool::new(true);
        let mut quiet = |_: LogEntry| {};
        let error = convert(
            &paths,
            &[first.display().to_string(), second.display().to_string()],
            directory.path(),
            &options,
            &cancel,
            &mut quiet,
        )
        .expect_err("a cancelled run does not produce a book");
        assert_eq!(error.to_string(), "cancelled");
    }

    #[test]
    fn the_preview_reads_the_sequence_in_the_order_it_was_given() {
        let directory = a_folder();
        let first = directory.path().join("um.md");
        let second = directory.path().join("dois.md");
        std::fs::write(&first, "# Primeiro\n").expect("the first file");
        std::fs::write(&second, "# Segundo\n").expect("the second file");
        let preview = read_sources(&[first.display().to_string(), second.display().to_string()])
            .expect("a readable sequence");
        assert_eq!(preview.files, 2);
        assert!(!preview.truncated);
        let first_at = preview.text.find("Primeiro").expect("the first document");
        let second_at = preview.text.find("Segundo").expect("the second document");
        assert!(first_at < second_at, "the order is the person's");
    }

    #[test]
    fn a_folder_in_the_preview_is_walked_and_sorted() {
        let directory = a_folder();
        std::fs::write(directory.path().join("b.md"), "# B\n").expect("b");
        std::fs::write(directory.path().join("a.md"), "# A\n").expect("a");
        let preview = read_sources(&[directory.path().display().to_string()]).expect("a readable folder");
        assert_eq!(preview.files, 2);
        let a_at = preview.text.find("# A").expect("a.md");
        let b_at = preview.text.find("# B").expect("b.md");
        assert!(a_at < b_at, "a folder reads in name order");
    }

    #[test]
    fn a_preview_this_large_is_cut_and_says_so() {
        let directory = a_folder();
        let big = directory.path().join("grande.md");
        let body = "a".repeat(PREVIEW_PER_FILE + 1024);
        std::fs::write(&big, body).expect("the big file");
        let preview = read_sources(&[big.display().to_string()]).expect("a readable file");
        assert!(preview.truncated);
        assert!(preview.note.is_some());
        assert!(preview.text.len() <= PREVIEW_PER_FILE);
    }

    #[test]
    fn something_that_is_not_markdown_is_refused_by_the_preview() {
        let directory = a_folder();
        let other = directory.path().join("nota.txt");
        std::fs::write(&other, "texto").expect("the file");
        assert!(read_sources(&[other.display().to_string()]).is_err());
    }
}
