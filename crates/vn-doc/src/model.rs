//! The document the layout engine consumes.
//!
//! A typed tree, built straight from `pulldown-cmark`'s events. There is no HTML string
//! between the Markdown and the page, so there is no escaping step and no place for a quote
//! in the prose to end an attribute. Everything here is data: no I/O, no clock, no thread.
//!
//! The tree is the source of truth for the template as well — a heading carries its level,
//! a table carries its alignments, a list item carries whether it is a task — so the layout
//! never has to look at markup to decide what a thing is.

use std::collections::BTreeMap;
use std::fmt;

use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

/// How deep lists and quotes may nest before the document is refused.
///
/// A document that nests deeper than this is not prose a person writes; it is a file trying
/// to exhaust the stack, and the refusal is a sentence rather than a crash.
pub const MAX_DEPTH: usize = 64;

/// A whole document: the body of one Markdown file, or of several read as one book.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Document {
    /// The body, in reading order.
    pub blocks: Vec<Block>,
}

impl Document {
    /// Whether there is nothing to lay out.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }
}

/// One block-level element.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    /// A paragraph of inline content.
    Paragraph(Vec<Inline>),
    /// A section heading, with the number the template gave it, if any.
    Heading {
        /// One to six.
        level: u8,
        /// The text the template prints before the title, when sections are numbered.
        number: Option<String>,
        /// The heading's own words.
        spans: Vec<Inline>,
    },
    /// A list, ordered or not.
    List {
        /// Whether the list is numbered.
        ordered: bool,
        /// The number the first item takes; one for a bullet list.
        start: u64,
        /// The items, in order.
        items: Vec<Item>,
    },
    /// A block quote.
    Quote(Vec<Block>),
    /// A fenced or indented code block.
    Code {
        /// The code, verbatim.
        text: String,
        /// The fence's info string, when it had one.
        language: Option<String>,
    },
    /// A table with a header row.
    Table {
        /// The header row.
        head: Vec<Vec<Inline>>,
        /// The body rows.
        rows: Vec<Vec<Vec<Inline>>>,
        /// One alignment per column, as the Markdown asked.
        align: Vec<Align>,
    },
    /// A horizontal rule.
    Rule,
    /// An image on its own line.
    Image {
        /// The address, as written.
        src: String,
        /// The alt text.
        alt: String,
        /// The measured width in pixels, or zero when it was not measured.
        width_px: u32,
        /// The measured height in pixels, or zero when it was not measured.
        height_px: u32,
    },
    /// A forced page break, from the template rather than the prose.
    PageBreak,
    /// A footnote definition, printed at the end of the document.
    Footnote {
        /// The label the reference used.
        label: String,
        /// The footnote's own blocks.
        blocks: Vec<Block>,
    },
    /// Raw HTML, kept as text so it is shown rather than silently dropped.
    Html(String),
    /// The cover a template puts before the body.
    Cover {
        /// The document's title.
        title: String,
        /// The subtitle, when the front matter had one.
        subtitle: Option<String>,
        /// The author, when the front matter named one.
        author: Option<String>,
        /// The date, when the front matter had one.
        date: Option<String>,
    },
    /// The title block a reading template puts above the first page's prose.
    ///
    /// It is the cover's opposite: no page of its own, no band, no page break — the title,
    /// the subtitle, the author and the date, ruled off from the text that follows.
    Title {
        /// The document's title.
        title: String,
        /// The subtitle, when the front matter had one.
        subtitle: Option<String>,
        /// The author, when the front matter named one.
        author: Option<String>,
        /// The date, when the front matter had one.
        date: Option<String>,
    },
    /// The contents page, filled in by the layout once it knows where the headings landed.
    Contents {
        /// One entry per heading: its title, and the page it landed on.
        rows: Vec<(String, Option<usize>)>,
    },
}

/// One item of a list.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// For a task list, whether the box is ticked; `None` for an ordinary item.
    pub task: Option<bool>,
    /// The item's own blocks.
    pub blocks: Vec<Block>,
}

/// Inline content.
#[derive(Debug, Clone, PartialEq)]
pub enum Inline {
    /// A run of text with one style.
    Text {
        /// The words.
        text: String,
        /// How they are drawn.
        style: Style,
    },
    /// A link: what it says, and where it goes.
    Link {
        /// The address.
        url: String,
        /// What the link says — it can be styled, and can hold an image.
        spans: Vec<Inline>,
    },
    /// An image inside a paragraph.
    Image {
        /// The address, as written.
        src: String,
        /// The alt text.
        alt: String,
        /// The measured width in pixels, or zero when it was not measured.
        width_px: u32,
        /// The measured height in pixels, or zero when it was not measured.
        height_px: u32,
    },
    /// A hard line break, which the layout honours.
    Break,
    /// A footnote reference, printed as its label.
    Note(String),
}

/// How one run of text is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Style {
    /// `**strong**`, which the template draws in the semibold face.
    pub strong: bool,
    /// `*emphasis*`.
    pub emphasis: bool,
    /// A code span, which the template draws in the monospace face.
    pub code: bool,
    /// `~~struck~~`.
    pub strike: bool,
}

/// A column's alignment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Align {
    /// Left, the default.
    #[default]
    Left,
    /// Centred.
    Center,
    /// Right.
    Right,
}

/// Why a document could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelError {
    /// The document nests lists or quotes deeper than [`MAX_DEPTH`].
    TooDeep,
}

impl fmt::Display for ModelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooDeep => write!(
                formatter,
                "the document nests lists or quotes more than {MAX_DEPTH} deep"
            ),
        }
    }
}

impl std::error::Error for ModelError {}

/// The Markdown extensions the engine accepts, in one place.
///
/// The model, the outline and an application that collects images all parse the same
/// dialect; a second copy of this list is a document that reads differently depending on
/// which module looked at it.
#[must_use]
pub fn options() -> Options {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);
    options.insert(Options::ENABLE_FOOTNOTES);
    options.insert(Options::ENABLE_SMART_PUNCTUATION);
    options
}

/// Read Markdown into the tree.
///
/// `dimensions` is the measured pixel size of every image the caller could read, keyed by
/// the address exactly as it appears in the source. An address that is absent keeps a zero
/// size, and the layout decides what to do with an image it cannot measure.
///
/// # Errors
///
/// The document nests lists or quotes deeper than [`MAX_DEPTH`].
pub fn from_markdown(
    markdown: &str,
    dimensions: &BTreeMap<String, (u32, u32)>,
) -> Result<Document, ModelError> {
    let mut reader = Reader {
        events: Parser::new_ext(markdown, options()).peekable(),
        dimensions,
    };
    let blocks = reader.blocks(0, |_| false)?;
    Ok(Document { blocks })
}

/// The event reader.
struct Reader<'a, 'b> {
    events: std::iter::Peekable<Parser<'a>>,
    dimensions: &'b BTreeMap<String, (u32, u32)>,
}

impl<'a> Reader<'a, '_> {
    /// Read blocks until an end tag `closes` accepts, or the stream ends.
    fn blocks(&mut self, depth: usize, closes: fn(&TagEnd) -> bool) -> Result<Vec<Block>, ModelError> {
        if depth > MAX_DEPTH {
            return Err(ModelError::TooDeep);
        }
        let mut blocks = Vec::new();
        while let Some(event) = self.events.next() {
            match event {
                Event::End(end) => {
                    if closes(&end) {
                        break;
                    }
                }
                // A tight list item's content arrives with no `Paragraph` around it, so an
                // inline run at block level is a paragraph of its own. Reading it through
                // the inline reader is what keeps `code`, `strong` and links inside a tight
                // list, instead of one paragraph per text event and the styled runs lost.
                Event::Start(tag) if is_inline_tag(&tag) => {
                    blocks.push(self.tight_paragraph(Event::Start(tag)));
                }
                Event::Start(tag) => blocks.push(self.block(tag, depth)?),
                Event::Rule => blocks.push(Block::Rule),
                Event::Html(html) => blocks.push(Block::Html(html.to_string())),
                Event::Text(_)
                | Event::Code(_)
                | Event::SoftBreak
                | Event::HardBreak
                | Event::FootnoteReference(_)
                | Event::InlineHtml(_) => blocks.push(self.tight_paragraph(event)),
                _ => {}
            }
        }
        Ok(blocks)
    }

    /// One block, from its opening tag.
    fn block(&mut self, tag: Tag<'a>, depth: usize) -> Result<Block, ModelError> {
        if depth > MAX_DEPTH {
            return Err(ModelError::TooDeep);
        }
        Ok(match tag {
            Tag::Paragraph => {
                // An image alone in its paragraph is a block: that is how a figure is
                // written, and the layout scales it to the measure instead of setting it
                // in the middle of a line.
                let spans = self.inlines();
                match spans.as_slice() {
                    [
                        Inline::Image {
                            src,
                            alt,
                            width_px,
                            height_px,
                        },
                    ] => Block::Image {
                        src: src.clone(),
                        alt: alt.clone(),
                        width_px: *width_px,
                        height_px: *height_px,
                    },
                    _ => Block::Paragraph(spans),
                }
            }
            Tag::Heading { level, .. } => Block::Heading {
                level: level_of(level),
                number: None,
                spans: self.inlines(),
            },
            Tag::BlockQuote(_) => {
                let blocks = self.blocks(depth + 1, |end| matches!(end, TagEnd::BlockQuote(_)))?;
                Block::Quote(blocks)
            }
            Tag::CodeBlock(kind) => {
                let language = match &kind {
                    CodeBlockKind::Fenced(info) => {
                        let info = info.trim();
                        (!info.is_empty()).then(|| info.to_owned())
                    }
                    CodeBlockKind::Indented => None,
                };
                let mut text = String::new();
                for event in self.events.by_ref() {
                    match event {
                        Event::Text(part) => text.push_str(&part),
                        Event::End(TagEnd::CodeBlock) => break,
                        _ => {}
                    }
                }
                Block::Code { text, language }
            }
            Tag::List(start) => {
                let ordered = start.is_some();
                let start_at = start.unwrap_or(1);
                let mut items = Vec::new();
                while let Some(event) = self.events.next() {
                    match event {
                        Event::Start(Tag::Item) => {
                            let task = match self.events.peek() {
                                Some(Event::TaskListMarker(checked)) => {
                                    let checked = *checked;
                                    self.events.next();
                                    Some(checked)
                                }
                                _ => None,
                            };
                            let blocks = self.blocks(depth + 1, |end| matches!(end, TagEnd::Item))?;
                            items.push(Item { task, blocks });
                        }
                        Event::End(TagEnd::List(_)) => break,
                        _ => {}
                    }
                }
                Block::List {
                    ordered,
                    start: start_at,
                    items,
                }
            }
            Tag::Table(alignments) => {
                let align = alignments.into_iter().map(|alignment| match alignment {
                    Alignment::Center => Align::Center,
                    Alignment::Right => Align::Right,
                    Alignment::Left | Alignment::None => Align::Left,
                });
                let mut head = Vec::new();
                let mut rows = Vec::new();
                while let Some(event) = self.events.next() {
                    match event {
                        Event::Start(Tag::TableHead) => head = self.row()?,
                        Event::Start(Tag::TableRow) => rows.push(self.row()?),
                        Event::End(TagEnd::Table) => break,
                        _ => {}
                    }
                }
                Block::Table {
                    head,
                    rows,
                    align: align.collect(),
                }
            }
            Tag::HtmlBlock => {
                let mut html = String::new();
                for event in self.events.by_ref() {
                    match event {
                        Event::Html(part) => html.push_str(&part),
                        Event::End(TagEnd::HtmlBlock) => break,
                        _ => {}
                    }
                }
                Block::Html(html)
            }
            Tag::FootnoteDefinition(label) => {
                let blocks = self.blocks(depth + 1, |end| matches!(end, TagEnd::FootnoteDefinition))?;
                Block::Footnote {
                    label: label.to_string(),
                    blocks,
                }
            }
            // A construct the converter does not render: its content still comes through
            // the events that follow, so nothing is lost silently.
            _ => Block::Paragraph(Vec::new()),
        })
    }

    /// One table row, as its cells' inline content.
    fn row(&mut self) -> Result<Vec<Vec<Inline>>, ModelError> {
        let mut cells = Vec::new();
        while let Some(event) = self.events.next() {
            match event {
                Event::Start(Tag::TableCell) => cells.push(self.inlines()),
                Event::End(TagEnd::TableRow | TagEnd::TableHead) => break,
                _ => {}
            }
        }
        Ok(cells)
    }

    /// The inline content of a tight list item, which has no `Paragraph` of its own.
    ///
    /// Every consecutive inline event is one paragraph: pulldown gives a tight item's text
    /// and its nested list as one stream, and the block-level reader takes over again at the
    /// next block tag.
    fn tight_paragraph(&mut self, first: Event<'a>) -> Block {
        let mut spans = Vec::new();
        let mut style = Style::default();
        let mut link: Option<(String, Vec<Inline>)> = None;
        let mut image: Option<(String, String)> = None;
        self.inline(first, &mut spans, &mut style, &mut link, &mut image);
        while self.events.peek().is_some_and(is_inline_event) {
            let Some(event) = self.events.next() else { break };
            self.inline(event, &mut spans, &mut style, &mut link, &mut image);
        }
        Block::Paragraph(spans)
    }

    /// Inline content, until the enclosing block ends.
    ///
    /// An inline run stops at any block-level end tag: the paragraph, heading or table cell
    /// that owns it is the only thing that can end it.
    fn inlines(&mut self) -> Vec<Inline> {
        let mut spans: Vec<Inline> = Vec::new();
        let mut style = Style::default();
        let mut link: Option<(String, Vec<Inline>)> = None;
        let mut image: Option<(String, String)> = None;
        while let Some(event) = self.events.next() {
            if self.inline(event, &mut spans, &mut style, &mut link, &mut image) == InlineFlow::End {
                break;
            }
        }
        spans
    }

    /// One inline event, or the block end that closes the run.
    fn inline(
        &mut self,
        event: Event<'a>,
        spans: &mut Vec<Inline>,
        style: &mut Style,
        link: &mut Option<(String, Vec<Inline>)>,
        image: &mut Option<(String, String)>,
    ) -> InlineFlow {
        match event {
            Event::End(end) => match end {
                TagEnd::Strong => style.strong = false,
                TagEnd::Emphasis => style.emphasis = false,
                TagEnd::Strikethrough => style.strike = false,
                TagEnd::Link => {
                    if let Some((url, inner)) = link.take() {
                        push(spans, Inline::Link { url, spans: inner });
                    }
                }
                TagEnd::Image => {
                    if let Some((url, alt)) = image.take() {
                        push(spans, self.image(url, alt));
                    }
                }
                _ => return InlineFlow::End,
            },
            Event::Start(Tag::Strong) => style.strong = true,
            Event::Start(Tag::Emphasis) => style.emphasis = true,
            Event::Start(Tag::Strikethrough) => style.strike = true,
            Event::Start(Tag::Link { dest_url, .. }) => {
                *link = Some((dest_url.to_string(), Vec::new()));
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                *image = Some((dest_url.to_string(), String::new()));
            }
            Event::Text(text) => {
                if let Some((_, alt)) = image.as_mut() {
                    alt.push_str(&text);
                } else {
                    push_text(target(spans, link), &text, *style);
                }
            }
            Event::Code(code) => {
                let style = Style { code: true, ..*style };
                push_text(target(spans, link), &code, style);
            }
            Event::SoftBreak => push_text(target(spans, link), " ", *style),
            Event::HardBreak => push(spans, Inline::Break),
            Event::FootnoteReference(label) => {
                push(spans, Inline::Note(label.to_string()));
            }
            Event::InlineHtml(html) => push_text(target(spans, link), &html, *style),
            _ => {}
        }
        InlineFlow::Continue
    }

    /// An image inline, with the size the caller measured, if it measured one.
    fn image(&self, src: String, alt: String) -> Inline {
        let (width_px, height_px) = self.dimensions.get(&src).copied().unwrap_or((0, 0));
        Inline::Image {
            src,
            alt,
            width_px,
            height_px,
        }
    }
}

/// Whether an inline event ended its run or the run goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InlineFlow {
    /// The event belonged to the inline content.
    Continue,
    /// The event was a block end and the run is over.
    End,
}

/// Whether a tag opens inline content rather than a block.
fn is_inline_tag(tag: &Tag<'_>) -> bool {
    matches!(
        tag,
        Tag::Strong | Tag::Emphasis | Tag::Strikethrough | Tag::Link { .. } | Tag::Image { .. }
    )
}

/// Whether an event is inline content that arrived with no `Paragraph` around it.
fn is_inline_event(event: &Event<'_>) -> bool {
    match event {
        Event::Text(_)
        | Event::Code(_)
        | Event::SoftBreak
        | Event::HardBreak
        | Event::FootnoteReference(_)
        | Event::InlineHtml(_) => true,
        Event::Start(tag) => is_inline_tag(tag),
        // The end of an inline tag belongs to the run: a tight item's paragraph does not
        // stop at the `**` that closes its first sentence.
        Event::End(end) => matches!(
            end,
            TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough | TagEnd::Link | TagEnd::Image
        ),
        _ => false,
    }
}

/// The list an inline belongs to: a link's spans while inside one, the paragraph otherwise.
fn target<'s>(
    spans: &'s mut Vec<Inline>,
    link: &'s mut Option<(String, Vec<Inline>)>,
) -> &'s mut Vec<Inline> {
    match link {
        Some((_, inner)) => inner,
        None => spans,
    }
}

/// Append a run of text, merging it into the previous run when nothing distinguishes them.
fn push_text(spans: &mut Vec<Inline>, text: &str, style: Style) {
    if text.is_empty() {
        return;
    }
    if let Some(Inline::Text {
        text: previous,
        style: previous_style,
    }) = spans.last_mut()
        && *previous_style == style
    {
        previous.push_str(text);
        return;
    }
    spans.push(Inline::Text {
        text: text.to_owned(),
        style,
    });
}

/// Append an inline.
fn push(spans: &mut Vec<Inline>, inline: Inline) {
    spans.push(inline);
}

/// A heading's level, one to six.
fn level_of(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(markdown: &str) -> Document {
        from_markdown(markdown, &BTreeMap::new()).expect("the document parses")
    }

    fn text_of(spans: &[Inline]) -> String {
        let mut out = String::new();
        for span in spans {
            match span {
                Inline::Text { text, .. } => out.push_str(text),
                Inline::Link { spans, .. } => out.push_str(&text_of(spans)),
                Inline::Note(label) => out.push_str(label),
                _ => {}
            }
        }
        out
    }

    #[test]
    fn a_paragraph_is_its_words() {
        let document = parse("Uma frase simples.");
        let [Block::Paragraph(spans)] = document.blocks.as_slice() else {
            panic!("one paragraph");
        };
        assert_eq!(text_of(spans), "Uma frase simples.");
    }

    #[test]
    fn a_heading_keeps_its_level_and_words() {
        let document = parse("## O capítulo\n");
        let [Block::Heading { level, number, spans }] = document.blocks.as_slice() else {
            panic!("one heading");
        };
        assert_eq!(*level, 2);
        assert_eq!(*number, None);
        assert_eq!(text_of(spans), "O capítulo");
    }

    #[test]
    fn strong_and_emphasis_are_one_run_with_two_flags() {
        let document = parse("a **forte** e *ênfase*");
        let [Block::Paragraph(spans)] = document.blocks.as_slice() else {
            panic!("one paragraph");
        };
        let strong = spans.iter().any(|span| {
            matches!(span, Inline::Text { text, style } if text == "forte" && style.strong && !style.emphasis)
        });
        let emphasis = spans.iter().any(|span| {
            matches!(span, Inline::Text { text, style } if text == "ênfase" && style.emphasis && !style.strong)
        });
        assert!(strong, "strong is not a flagged run: {spans:?}");
        assert!(emphasis, "emphasis is not a flagged run: {spans:?}");
    }

    #[test]
    fn an_image_alone_in_its_paragraph_is_a_block() {
        let document = parse("![a figura](figura.png)\n");
        let [Block::Image { src, alt, .. }] = document.blocks.as_slice() else {
            panic!("one image block: {:?}", document.blocks);
        };
        assert_eq!(src, "figura.png");
        assert_eq!(alt, "a figura");
    }
    #[test]
    fn a_link_keeps_its_address_and_its_spans() {
        let document = parse("[o sítio](https://example.com)");
        let [Block::Paragraph(spans)] = document.blocks.as_slice() else {
            panic!("one paragraph");
        };
        let Some(Inline::Link { url, spans }) = spans.first() else {
            panic!("one link: {spans:?}");
        };
        assert_eq!(url, "https://example.com");
        assert_eq!(text_of(spans), "o sítio");
    }

    #[test]
    fn code_is_a_style_on_a_run() {
        let document = parse("use `cargo test` agora");
        let [Block::Paragraph(spans)] = document.blocks.as_slice() else {
            panic!("one paragraph");
        };
        assert!(spans.iter().any(|span| {
            matches!(span, Inline::Text { text, style } if text == "cargo test" && style.code)
        }));
    }

    #[test]
    fn a_fenced_block_keeps_its_text_and_language() {
        let document = parse("```rust\nlet a = 1;\n```\n");
        let [Block::Code { text, language }] = document.blocks.as_slice() else {
            panic!("one code block: {:?}", document.blocks);
        };
        assert_eq!(text, "let a = 1;\n");
        assert_eq!(language.as_deref(), Some("rust"));
    }

    #[test]
    fn an_ordered_list_keeps_its_start_and_its_items() {
        let document = parse("3. três\n4. quatro\n");
        let [
            Block::List {
                ordered,
                start,
                items,
            },
        ] = document.blocks.as_slice()
        else {
            panic!("one list: {:?}", document.blocks);
        };
        assert!(ordered);
        assert_eq!(*start, 3);
        assert_eq!(items.len(), 2);
    }

    #[test]
    fn a_nested_list_is_nested_blocks() {
        let document = parse("- um\n  - dois\n");
        let [Block::List { items, .. }] = document.blocks.as_slice() else {
            panic!("one list");
        };
        assert_eq!(items.len(), 1);
        let nested = items.first().and_then(|item| {
            item.blocks
                .iter()
                .find(|block| matches!(block, Block::List { .. }))
        });
        assert!(nested.is_some(), "the second list is not inside the first item");
    }

    #[test]
    fn a_task_item_carries_its_box() {
        let document = parse("- [x] feito\n- [ ] por fazer\n");
        let [Block::List { items, .. }] = document.blocks.as_slice() else {
            panic!("one list");
        };
        assert_eq!(items.first().map(|item| item.task), Some(Some(true)));
        assert_eq!(items.get(1).map(|item| item.task), Some(Some(false)));
    }

    #[test]
    fn a_tight_list_item_keeps_its_styled_runs() {
        // A tight item arrives with no `Paragraph` around its content, so an inline run at
        // block level has to be read as one paragraph: one per event would put every styled
        // run on its own line, and a code run would vanish.
        let document = parse("- **um** `dois` e três\n");
        let [Block::List { items, .. }] = document.blocks.as_slice() else {
            panic!("one list");
        };
        let blocks = &items[0].blocks;
        assert_eq!(blocks.len(), 1, "one paragraph: {blocks:?}");
        let Block::Paragraph(spans) = &blocks[0] else {
            panic!("a paragraph");
        };
        assert_eq!(text_of(spans), "um dois e três");
        assert!(
            spans
                .iter()
                .any(|span| matches!(span, Inline::Text { style, .. } if style.code)),
            "the code run is gone: {spans:?}"
        );
        assert!(
            spans
                .iter()
                .any(|span| matches!(span, Inline::Text { style, .. } if style.strong)),
            "the strong run is gone: {spans:?}"
        );
    }

    #[test]
    fn a_table_keeps_its_header_rows_and_alignments() {
        let document = parse("| a | b |\n|:--|--:|\n| 1 | 2 |\n");
        let [Block::Table { head, rows, align }] = document.blocks.as_slice() else {
            panic!("one table: {:?}", document.blocks);
        };
        assert_eq!(head.len(), 2);
        assert_eq!(text_of(&head[0]), "a");
        assert_eq!(rows.len(), 1);
        assert_eq!(text_of(&rows[0][1]), "2");
        assert_eq!(align, &[Align::Left, Align::Right]);
    }

    #[test]
    fn a_quote_holds_blocks() {
        let document = parse("> uma citação\n>\n> segundo parágrafo\n");
        let [Block::Quote(blocks)] = document.blocks.as_slice() else {
            panic!("one quote: {:?}", document.blocks);
        };
        assert_eq!(blocks.len(), 2);
    }

    #[test]
    fn a_rule_is_a_rule() {
        let document = parse("---\n");
        assert_eq!(document.blocks, vec![Block::Rule]);
    }

    #[test]
    fn an_image_inside_a_sentence_takes_the_size_it_was_measured_at() {
        let mut dimensions = BTreeMap::new();
        dimensions.insert("figura.png".to_owned(), (240_u32, 64_u32));
        let document = from_markdown("texto ![a marca](figura.png) e mais", &dimensions).expect("parses");
        let [Block::Paragraph(spans)] = document.blocks.as_slice() else {
            panic!("one paragraph: {:?}", document.blocks);
        };
        let Some(Inline::Image {
            src,
            alt,
            width_px,
            height_px,
        }) = spans.iter().find(|span| matches!(span, Inline::Image { .. }))
        else {
            panic!("one image: {spans:?}");
        };
        assert_eq!(src, "figura.png");
        assert_eq!(alt, "a marca");
        assert_eq!((*width_px, *height_px), (240, 64));
    }
    #[test]
    fn a_soft_break_is_a_space_and_a_hard_break_is_a_line() {
        let document = parse("uma\nlinha\n\noutra  \nlinha\n");
        let [Block::Paragraph(first), Block::Paragraph(second)] = document.blocks.as_slice() else {
            panic!("two paragraphs: {:?}", document.blocks);
        };
        assert_eq!(text_of(first), "uma linha");
        assert!(second.iter().any(|span| matches!(span, Inline::Break)));
    }

    #[test]
    fn a_footnote_keeps_its_reference_and_its_definition() {
        let document = parse("texto[^1]\n\n[^1]: a nota\n");
        let [Block::Paragraph(spans), Block::Footnote { label, blocks }] = document.blocks.as_slice() else {
            panic!("a paragraph and a footnote: {:?}", document.blocks);
        };
        assert!(
            spans
                .iter()
                .any(|span| matches!(span, Inline::Note(label) if label == "1"))
        );
        assert_eq!(label, "1");
        assert_eq!(blocks.len(), 1);
    }

    #[test]
    fn adjacent_runs_of_one_style_merge() {
        let document = parse("a *b* c");
        let [Block::Paragraph(spans)] = document.blocks.as_slice() else {
            panic!("one paragraph");
        };
        // "a ", "b" (emphasis), " c" — three runs, never one per token.
        assert_eq!(spans.len(), 3, "{spans:?}");
    }

    #[test]
    fn raw_html_is_kept_as_text_instead_of_vanishing() {
        let document = parse("<div>olá</div>\n");
        let [Block::Html(html)] = document.blocks.as_slice() else {
            panic!("one html block: {:?}", document.blocks);
        };
        assert!(html.contains("olá"), "{html}");
    }

    #[test]
    fn a_document_that_nests_too_deep_is_refused() {
        let deep = format!("{}x\n", "> ".repeat(MAX_DEPTH + 1));
        assert_eq!(from_markdown(&deep, &BTreeMap::new()), Err(ModelError::TooDeep));
    }
}
