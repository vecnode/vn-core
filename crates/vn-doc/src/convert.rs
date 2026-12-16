//! The book: prepared Markdown becomes one laid-out document.
//!
//! The assembly is pure and total. Its caller reads the files, measures the pictures and
//! collects the headings — the things that need a disk — and hands the parts here; this
//! module decides what the cover says, where the contents points, which page a section
//! starts on and where the furniture goes. The result is everything [`crate::pdf::render`]
//! needs, so a conversion is one `compose` and one `render` with no page read back.
//!
//! The order is the person's: several files are one book, read in the order they were
//! listed, with one cover, one contents page and a page counter that runs across all of
//! them. A single file is the same sequence with one part, which is why one code path
//! proves both.

use std::collections::BTreeMap;
use std::fmt;

use crate::ConvertOptions;
use crate::font::{Faces, FontError};
use crate::layout::{Frame, Furniture, Layout, Metrics, furnish, layout as lay_out};
use crate::model::{self, Block, ModelError};
use crate::outline::{self, Heading, Meta};
use crate::pdf::{Image, Metadata};

/// One Markdown document, read and measured but not yet laid out.
///
/// The body still carries its Markdown: parsing it here rather than in the caller keeps the
/// dialect and the engine in one crate, and lets the same part be laid out twice — as the
/// contents' first pass and as the book — without reading it again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// The front matter the document declared, already overridden by the person's title
    /// and author when this is the first part of the book.
    pub meta: Meta,
    /// The Markdown with the front matter removed.
    pub body: String,
    /// Its headings, in document order, numbered by [`crate::outline::outline`].
    pub headings: Vec<Heading>,
    /// The name to fall back on when neither the person nor the front matter named a title.
    pub fallback: String,
}

/// A document laid out and ready to be written.
pub struct Book {
    /// The pages, and everything on them.
    pub layout: Layout,
    /// The frame the layout was computed in.
    pub frame: Frame,
    /// The faces the writer embeds and its glyph map reads.
    pub fonts: Faces,
    /// The images the document names, decoded.
    pub images: BTreeMap<String, Image>,
    /// What the document says about itself.
    pub metadata: Metadata,
}

impl Book {
    /// How many pages the book has.
    #[must_use]
    pub fn len(&self) -> usize {
        self.layout.pages.len()
    }

    /// Whether the book has no page at all.
    ///
    /// A template that draws no cover, no contents and no body produces one blank page
    /// rather than none, so this is only true for a layout built by hand.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.layout.pages.is_empty()
    }
}

/// Why a book could not be assembled.
#[derive(Debug)]
pub enum ConvertError {
    /// One of the bundled faces could not be read.
    Font(FontError),
    /// The Markdown nests deeper than the engine's limit.
    Model(ModelError),
}

impl fmt::Display for ConvertError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Font(error) => write!(formatter, "{error}"),
            Self::Model(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for ConvertError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Font(error) => Some(error),
            Self::Model(error) => Some(error),
        }
    }
}

impl From<FontError> for ConvertError {
    fn from(error: FontError) -> Self {
        Self::Font(error)
    }
}

impl From<ModelError> for ConvertError {
    fn from(error: ModelError) -> Self {
        Self::Model(error)
    }
}

/// Lay the prepared documents out as one book.
///
/// `images` is every picture the caller could read, keyed by the address exactly as the
/// Markdown writes it. Its measured size comes from the same value the writer embeds, so a
/// picture cannot be laid out at one size and drawn at another.
///
/// # Errors
///
/// The Markdown nests deeper than [`model::MAX_DEPTH`], or a bundled face cannot be read.
pub fn compose(
    parts: &[Part],
    images: BTreeMap<String, Image>,
    options: &ConvertOptions,
) -> Result<Book, ConvertError> {
    let frame = options.layout_frame();
    let scale = options.layout_scale();
    let palette = options.layout_palette();
    let fonts = Faces::bundled()?;
    let metrics: &dyn Metrics = &fonts;

    let dimensions: BTreeMap<String, (u32, u32)> = images
        .iter()
        .map(|(name, image)| (name.clone(), image.dimensions()))
        .collect();

    let mut outline = outline::Outline::default();
    for part in parts {
        outline.headings.extend(part.headings.iter().cloned());
    }
    outline::number(&mut outline.headings, &options.flow);
    let meta = parts
        .iter()
        .find(|part| !part.meta.is_empty())
        .map(|part| part.meta.clone())
        .unwrap_or_default();
    let fallback = parts
        .first()
        .map_or_else(|| "Documento".to_owned(), |part| part.fallback.clone());

    let mut body: Vec<Block> = Vec::new();
    let mut numbered = 0_usize;
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            body.push(Block::PageBreak);
        }
        let mut document = model::from_markdown(&part.body, &dimensions)?;
        number_headings(&mut document.blocks, &outline.headings, &mut numbered);
        body.extend(document.blocks);
    }

    // The name the book carries: the typed title, the front matter's, or the file's own.
    // One expression, because the cover, the title block, the header and the metadata must
    // all say the same thing.
    let title = meta
        .title
        .clone()
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| fallback.clone());
    let cover = options.flow.cover.then(|| Block::Cover {
        title: title.clone(),
        subtitle: meta.subtitle.clone(),
        author: meta.author.clone(),
        date: meta.date.clone(),
    });
    let mut front: Vec<Block> = match cover {
        Some(cover) => vec![cover],
        // The reading template has no cover, so its front matter is a title block above the
        // first page's prose instead of a page of its own.
        None if !meta.is_empty() => vec![Block::Title {
            title: title.clone(),
            subtitle: meta.subtitle.clone(),
            author: meta.author.clone(),
            date: meta.date.clone(),
        }],
        None => Vec::new(),
    };
    // The body's own layout: where its headings land is what the contents page prints, and
    // nothing in the front matter can move a body page, so this is the only pass the body
    // needs.
    let body_layout = lay_out(&body, &frame, &scale, &palette, metrics);
    let depth = options.flow.contents_depth.max(1);
    let rows = body_layout.contents(depth);
    let wants_contents = options.flow.contents && !rows.is_empty();
    if wants_contents {
        // Provisional rows: the titles and the body's own page numbers reserve the number
        // column, so the contents takes the same number of pages it will take when the
        // numbers are the ones the reader sees.
        front.push(Block::Contents {
            rows: rows
                .iter()
                .map(|(title, page)| (title.clone(), Some(*page)))
                .collect(),
        });
    }
    // The pages before the body: a cover owns one, the contents own theirs, and a title
    // block shares the first page with the prose.
    let front_pages = match front.last() {
        Some(Block::Title { .. }) => 0,
        _ => lay_out(&front, &frame, &scale, &palette, metrics).len(),
    };
    if wants_contents {
        let printed = rows
            .into_iter()
            .map(|(title, page)| {
                let page = if options.flow.body_starts_at_one {
                    page
                } else {
                    page + front_pages
                };
                (title, Some(page))
            })
            .collect();
        if let Some(Block::Contents { rows: slot }) = front.last_mut() {
            *slot = printed;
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
            header: options.running_header.then_some(title.as_str()),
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
    let metadata = Metadata {
        title: title.clone(),
        author: meta.author.clone().unwrap_or_default(),
    };
    Ok(Book {
        layout: laid,
        frame,
        fonts,
        images,
        metadata,
    })
}

/// Put the outline's numbers on the model's headings, in document order.
fn number_headings(blocks: &mut [Block], headings: &[Heading], next: &mut usize) {
    for block in blocks {
        match block {
            Block::Heading { number, .. } => {
                if let Some(heading) = headings.get(*next) {
                    *number = (!heading.number.is_empty()).then(|| heading.number.clone());
                    *next += 1;
                }
            }
            Block::Quote(inner) => number_headings(inner, headings, next),
            Block::List { items, .. } => {
                for item in items {
                    number_headings(&mut item.blocks, headings, next);
                }
            }
            Block::Footnote { blocks, .. } => number_headings(blocks, headings, next),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline::{outline, split_frontmatter};
    use crate::{Paper, Template};

    /// A part from Markdown, as the host would prepare it: front matter split out, headings
    /// collected, a fallback name.
    fn part(markdown: &str, options: &ConvertOptions, first: bool, fallback: &str) -> Part {
        let (mut meta, body) = split_frontmatter(markdown);
        if first {
            if !options.title.trim().is_empty() {
                meta.title = Some(options.title.trim().to_owned());
            }
            if !options.author.trim().is_empty() {
                meta.author = Some(options.author.trim().to_owned());
            }
        }
        Part {
            meta,
            body: body.to_owned(),
            headings: outline(body, &options.flow).headings,
            fallback: fallback.to_owned(),
        }
    }

    fn assemble(markdown: &str, options: &ConvertOptions) -> Book {
        let parts = [part(markdown, options, true, "Documento")];
        compose(&parts, BTreeMap::new(), options).expect("the book is assembled")
    }

    fn page_texts(book: &Book) -> Vec<String> {
        book.layout
            .pages
            .iter()
            .map(|page| {
                page.runs
                    .iter()
                    .map(|run| run.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect()
    }

    fn printed_number(book: &Book, page: usize) -> Option<String> {
        let layout_page = book.layout.pages.get(page)?;
        let foot = book.frame.height - book.frame.margin;
        layout_page
            .runs
            .iter()
            .rev()
            .find(|run| run.y > foot && !run.text.is_empty() && run.text.chars().all(|c| c.is_ascii_digit()))
            .map(|run| run.text.clone())
    }

    const REPORT_SOURCE: &str = "---\ntitle: Relatório Anual\nauthor: L. Arandas\n\
                                 date: 2026-12-06\n---\n\n# Introdução\n\nUm parágrafo.\n\n\
                                 # Método\n\nOutro parágrafo.\n";

    #[test]
    fn a_report_opens_on_a_cover_and_a_contents_page() {
        let options = ConvertOptions::for_template(Template::Report);
        let book = assemble(REPORT_SOURCE, &options);
        let pages = page_texts(&book);
        assert!(pages.len() >= 3, "cover, contents and one body page");
        assert!(pages[0].contains("Relatório Anual"), "{}", pages[0]);
        assert!(
            !pages[0].contains("Introdução"),
            "the cover carries no body: {}",
            pages[0]
        );
        assert!(pages[1].contains("Contents"), "{}", pages[1]);
    }

    #[test]
    fn the_contents_names_the_page_each_section_landed_on() {
        let options = ConvertOptions::for_template(Template::Report);
        let book = assemble(REPORT_SOURCE, &options);
        let pages = page_texts(&book);
        let first_body = pages
            .iter()
            .enumerate()
            .skip(2)
            .find(|(_, page)| page.contains("Introdução"))
            .map(|(index, _)| index)
            .expect("the body page was found");
        let printed = printed_number(&book, first_body).expect("the body page is numbered");
        let contents = &book.layout.pages[1];
        let at = contents
            .runs
            .iter()
            .position(|run| run.text == "Introdução")
            .expect("the contents lists the section");
        let number = contents.runs[at..]
            .iter()
            .map(|run| run.text.as_str())
            .find(|text| !text.is_empty() && text.chars().all(|character| character.is_ascii_digit()))
            .expect("the contents prints a page");
        assert_eq!(number, printed, "the contents and the footer name the same page");
    }

    #[test]
    fn the_body_is_numbered_from_one_and_never_in_english() {
        let options = ConvertOptions::for_template(Template::Report);
        let book = assemble(REPORT_SOURCE, &options);
        assert_eq!(printed_number(&book, 2).as_deref(), Some("1"));
        assert_eq!(printed_number(&book, 3).as_deref(), Some("2"));
        assert_eq!(printed_number(&book, 0), None, "the cover is not numbered");
        assert_eq!(printed_number(&book, 1), None, "the contents is not numbered");
        for page in page_texts(&book) {
            assert!(!page.contains("Page "), "the English counter is gone: {page:?}");
        }
    }

    #[test]
    fn a_report_starts_each_section_on_a_new_page_and_a_reading_document_does_not() {
        let report = ConvertOptions::for_template(Template::Report);
        let book = assemble(REPORT_SOURCE, &report);
        let pages = page_texts(&book);
        let introduction = pages
            .iter()
            .enumerate()
            .skip(2)
            .find(|(_, page)| page.contains("Introdução"))
            .map(|(index, _)| index);
        let method = pages
            .iter()
            .enumerate()
            .skip(2)
            .find(|(_, page)| page.contains("Método"))
            .map(|(index, _)| index);
        assert!(
            introduction.is_some() && method.is_some(),
            "both sections are in the PDF"
        );
        assert_ne!(introduction, method, "each section of a report opens a page");

        let folio = ConvertOptions::for_template(Template::Folio);
        let book = assemble(REPORT_SOURCE, &folio);
        let pages = page_texts(&book);
        assert!(
            pages[0].contains("Introdução"),
            "the reading document opens on the text: {:?}",
            pages[0]
        );
        assert!(
            !pages.iter().any(|page| page.contains("Contents")),
            "and has no contents page"
        );
    }

    #[test]
    fn a_reading_document_numbers_its_pages_from_the_first_one() {
        let options = ConvertOptions::for_template(Template::Folio);
        let book = assemble(REPORT_SOURCE, &options);
        assert_eq!(printed_number(&book, 0).as_deref(), Some("1"));
    }

    #[test]
    fn a_reading_document_keeps_its_title_block() {
        let options = ConvertOptions::for_template(Template::Folio);
        let book = assemble(REPORT_SOURCE, &options);
        let pages = page_texts(&book);
        assert!(pages[0].contains("Relatório Anual"), "{:?}", pages[0]);
        assert!(
            pages[0].contains("L. Arandas"),
            "the author is in the block: {:?}",
            pages[0]
        );
        assert!(
            pages[0].contains("2026-12-06"),
            "the date is the small line above the title: {:?}",
            pages[0]
        );
        assert!(
            pages[0].contains("Introdução"),
            "the block shares the page with the prose: {:?}",
            pages[0]
        );
    }

    #[test]
    fn the_typed_title_and_author_reach_the_cover() {
        let options = ConvertOptions {
            title: "Portfólio 2026".to_owned(),
            author: "Ana Silva".to_owned(),
            ..ConvertOptions::for_template(Template::Report)
        };
        let book = assemble(REPORT_SOURCE, &options);
        let pages = page_texts(&book);
        assert!(pages[0].contains("Portfólio 2026"), "{:?}", pages[0]);
        assert!(pages[0].contains("Ana Silva"), "{:?}", pages[0]);
    }

    #[test]
    fn a_sequence_is_one_book_with_the_numbers_running_on() {
        let options = ConvertOptions::for_template(Template::Report);
        let first = "---\ntitle: Primeiro Livro\n---\n\n# Primeiro\n\nUm parágrafo.\n";
        let second = "# Segundo\n\nOutro parágrafo.\n";
        let parts = [
            part(first, &options, true, "primeiro"),
            part(second, &options, false, "segundo"),
        ];
        let book = compose(&parts, BTreeMap::new(), &options).expect("one book");
        let pages = page_texts(&book);
        assert!(pages[0].contains("Primeiro Livro"), "{:?}", pages[0]);
        assert!(
            pages[1].contains("Segundo"),
            "the contents lists both files: {:?}",
            pages[1]
        );
        assert!(
            pages
                .iter()
                .any(|page| page.contains("Segundo") && page.contains('2')),
            "the second document continues the numbering: {pages:?}"
        );
    }

    #[test]
    fn a_picture_is_laid_out_at_the_size_the_writer_embeds() {
        let options = ConvertOptions::default();
        let parts = [part("![figura](figura.png)\n", &options, true, "figura")];
        let images = BTreeMap::from([(
            "figura.png".to_owned(),
            Image {
                width: 64,
                height: 32,
                rgb: vec![128; 64 * 32 * 3],
            },
        )]);
        let book = compose(&parts, images, &options).expect("the book");
        let pictures: Vec<_> = book
            .layout
            .pages
            .iter()
            .flat_map(|page| page.pictures.iter())
            .collect();
        assert_eq!(pictures.len(), 1, "the picture is placed");
        assert!(pictures[0].rect.width > 0.0 && pictures[0].rect.height > 0.0);
        assert!(book.images.contains_key("figura.png"));
    }

    #[test]
    fn the_switch_removes_every_link_rectangle() {
        let markdown = "A [site](https://example.com/) e [outro](https://example.org/).\n";
        let options = ConvertOptions {
            clickable_links: false,
            ..ConvertOptions::default()
        };
        let book = assemble(markdown, &options);
        assert!(
            book.layout.pages.iter().all(|page| page.links.is_empty()),
            "the switch removes every rectangle"
        );
    }

    #[test]
    fn a_page_size_that_is_not_a4_reaches_the_frame() {
        let options = ConvertOptions {
            paper: Paper::Letter,
            ..ConvertOptions::default()
        };
        let book = assemble("# Carta\n\nTexto.\n", &options);
        assert!(book.frame.width > 600.0 && book.frame.width < 620.0);
        assert!(book.frame.height > 780.0 && book.frame.height < 800.0);
    }
}
