//! A document's pages before the PDF: the Markdown a person queued, laid out.
//!
//! [`crate::specimen`] answers "what does this template look like?" with a fixed document.
//! This module answers the other question a converter's preview has to answer: "what will
//! *my* document look like?". The text is the caller's, already read from disk; the metrics
//! are the caller's, so a window that draws with egui's fonts and the writer that embeds the
//! bundled faces lay out the same pages.
//!
//! Nothing here reads a file or looks at a clock. The front matter is read with the same
//! parser the conversion uses, the body with the same Markdown model, the headings with the
//! same outline, and the furniture is drawn by the same [`furnish`] the book uses, so the
//! preview cannot drift from the PDF by being a second implementation.

use std::collections::BTreeMap;

use crate::ConvertOptions;
use crate::layout::{Furniture, Metrics, Page, furnish, layout as lay_out};
use crate::model::{self, Block, ModelError};
use crate::outline;

/// The pages a document would produce, and the few facts a page wants to show about it.
#[derive(Debug, Clone, PartialEq)]
pub struct Preview {
    /// The pages, in the order the PDF would write them.
    pub pages: Vec<Page>,
    /// The title the front matter or the person gave it.
    pub title: String,
    /// How many headings the document has, which is what a contents page would list.
    pub headings: usize,
    /// How many top-level blocks the body has.
    pub blocks: usize,
}

/// Why a document could not be previewed.
#[derive(Debug)]
pub enum PreviewError {
    /// The Markdown nests deeper than the engine's limit.
    Model(ModelError),
}

impl std::fmt::Display for PreviewError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Model(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for PreviewError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Model(error) => Some(error),
        }
    }
}

/// Lay `markdown` out as the conversion would.
///
/// The title and author follow the conversion's precedence: what the person typed, then the
/// document's front matter, then the words a blank cover uses. A document that cannot be
/// parsed is an error rather than a blank page, because the person asked to see *this* text.
///
/// # Errors
///
/// The Markdown nests lists or quotes deeper than [`model::MAX_DEPTH`].
pub fn pages(
    markdown: &str,
    fallback: &str,
    options: &ConvertOptions,
    metrics: &dyn Metrics,
) -> Result<Preview, PreviewError> {
    let (meta, body) = outline::split_frontmatter(markdown);
    let document = model::from_markdown(body, &BTreeMap::new()).map_err(PreviewError::Model)?;
    let title = choose(options.title.trim(), meta.title.as_deref(), fallback);
    let author = choose_author(options.author.trim(), meta.author.as_deref());
    let typed = !options.title.trim().is_empty() || !options.author.trim().is_empty();
    let named = typed || !meta.is_empty();
    let front = front_blocks(options, &title, author, meta.subtitle, meta.date, named);
    let headings = document
        .blocks
        .iter()
        .filter(|block| matches!(block, Block::Heading { .. }))
        .count();
    let blocks = document.blocks.len();
    let pages = compose(front, document.blocks, &title, options, metrics);
    Ok(Preview {
        pages,
        title,
        headings,
        blocks,
    })
}

/// The cover or the title block, from the names the document and the person supplied.
///
/// A cover template always opens on a cover; a reading template opens on a title block only
/// when there is a title to put in it. The conversion makes the same decision in
/// [`crate::convert::compose`], and a document with no front matter is why the difference
/// matters: a preview that always added a title block would show a cover the PDF never has.
fn front_blocks(
    options: &ConvertOptions,
    title: &str,
    author: Option<String>,
    subtitle: Option<String>,
    date: Option<String>,
    named: bool,
) -> Vec<Block> {
    if options.flow.cover {
        vec![Block::Cover {
            title: title.to_owned(),
            subtitle,
            author,
            date,
        }]
    } else if named {
        vec![Block::Title {
            title: title.to_owned(),
            subtitle,
            author,
            date,
        }]
    } else {
        Vec::new()
    }
}

/// The first non-empty value, or the fallback.
fn choose(typed: &str, declared: Option<&str>, fallback: &str) -> String {
    if !typed.is_empty() {
        return typed.to_owned();
    }
    match declared.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => value.to_owned(),
        None => {
            let fallback = fallback.trim();
            if fallback.is_empty() {
                "Documento".to_owned()
            } else {
                fallback.to_owned()
            }
        }
    }
}

/// The author, when the person or the document named one.
///
/// A cover with no author is a cover with no author: inventing «Sem autor» would put a name
/// on a page the PDF leaves blank.
fn choose_author(typed: &str, declared: Option<&str>) -> Option<String> {
    if !typed.is_empty() {
        return Some(typed.to_owned());
    }
    declared
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// Assemble a front matter and a body into the pages a conversion writes.
///
/// This is the part both previews share: the contents page names the pages the body's
/// headings landed on, so the body is laid out once to learn them and the whole document is
/// laid out again with the contents in place.
pub(crate) fn compose(
    front: Vec<Block>,
    body: Vec<Block>,
    title: &str,
    options: &ConvertOptions,
    metrics: &dyn Metrics,
) -> Vec<Page> {
    let frame = options.layout_frame();
    let scale = options.layout_scale();
    let palette = options.layout_palette();
    let body_layout = lay_out(&body, &frame, &scale, &palette, metrics);

    let mut front = front;
    let rows = body_layout.contents(options.flow.contents_depth.max(1));
    let wants_contents = options.flow.contents && !rows.is_empty();
    if wants_contents {
        front.push(Block::Contents {
            rows: rows
                .iter()
                .map(|(title, page)| (title.clone(), Some(*page)))
                .collect(),
        });
    }
    // A title block shares the first page with the prose; a cover and a contents own pages.
    let front_pages = if front.is_empty() {
        0
    } else {
        match front.last() {
            Some(Block::Title { .. }) => 0,
            _ => lay_out(&front, &frame, &scale, &palette, metrics).len(),
        }
    };
    // The contents prints the pages a reader turns to, which is the body's own number plus
    // whatever the front matter took, unless the body is numbered from one.
    if front_pages > 0
        && !options.flow.body_starts_at_one
        && let Some(Block::Contents { rows }) = front.last_mut()
    {
        for (_, page) in rows.iter_mut() {
            if let Some(page) = page {
                *page += front_pages;
            }
        }
    }

    let mut document = front;
    if front_pages > 0 {
        document.push(Block::PageBreak);
    }
    document.extend(body);
    let mut laid = lay_out(&document, &frame, &scale, &palette, metrics);
    if options.page_numbers || options.running_header {
        let furniture = Furniture {
            first: front_pages,
            restarts: options.flow.body_starts_at_one,
            header: options.running_header.then_some(title),
            numbers: options.page_numbers,
            total: options.page_number_total,
        };
        furnish(&mut laid, &frame, &scale, &palette, metrics, &furniture);
    }
    if !options.clickable_links {
        for page in &mut laid.pages {
            page.links.clear();
        }
    }
    laid.pages
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Template;
    use crate::font::Faces;

    fn options() -> ConvertOptions {
        let mut options = ConvertOptions::for_template(Template::Folio);
        options.flow.contents = false;
        options
    }

    fn text_of(pages: &[Page]) -> String {
        pages
            .iter()
            .flat_map(|page| page.runs.iter())
            .map(|run| run.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn the_document_s_own_words_reach_the_page() {
        let faces = Faces::bundled().expect("the bundled faces");
        let preview = pages("# Introdução\n\nUm parágrafo.", "Documento", &options(), &faces).expect("pages");
        let text = text_of(&preview.pages);
        assert!(text.contains("Introdução"), "{text}");
        assert!(text.contains("Um parágrafo."), "{text}");
        assert_eq!(preview.headings, 1);
    }

    #[test]
    fn the_front_matter_names_the_document_and_the_person_overrules_it() {
        let faces = Faces::bundled().expect("the bundled faces");
        let markdown = "---\ntitle: Do ficheiro\nauthor: Ana\n---\n\n# Um\n";
        let preview = pages(markdown, "Documento", &options(), &faces).expect("pages");
        assert_eq!(preview.title, "Do ficheiro");
        let mut typed = options();
        typed.title = "Do campo".to_owned();
        let preview = pages(markdown, "Documento", &typed, &faces).expect("pages");
        assert_eq!(preview.title, "Do campo");
    }

    #[test]
    fn a_document_with_no_words_is_one_page_and_not_an_error() {
        let faces = Faces::bundled().expect("the bundled faces");
        let preview = pages("", "Documento", &options(), &faces).expect("pages");
        assert_eq!(preview.pages.len(), 1);
        assert_eq!(preview.title, "Documento");
        assert_eq!(preview.blocks, 0);
    }

    #[test]
    fn a_cover_template_gives_the_front_matter_its_own_page() {
        let faces = Faces::bundled().expect("the bundled faces");
        let mut with_cover = ConvertOptions::for_template(Template::Report);
        with_cover.flow.contents = false;
        let preview = pages("# Um\n\nTexto.", "Documento", &with_cover, &faces).expect("pages");
        assert!(preview.pages.len() >= 2, "{:?}", preview.pages.len());
    }

    #[test]
    fn a_document_with_no_front_matter_does_not_grow_a_title_the_pdf_lacks() {
        // The reading template draws a title block only when there is something to put in
        // it; a preview that always drew one would show a cover the conversion never writes.
        let faces = Faces::bundled().expect("the bundled faces");
        let preview = pages("# Um\n\nTexto.", "Documento", &options(), &faces).expect("pages");
        let text = text_of(&preview.pages);
        assert!(!text.contains("Sem título"), "{text}");
        assert!(!text.contains("Sem autor"), "{text}");
        assert!(text.contains("Um"), "{text}");
    }
}
