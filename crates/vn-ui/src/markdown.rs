//! Markdown: the text a model writes, as blocks, and the blocks as widgets.
//!
//! An answer arrives as Markdown: a fenced command, a list, a table, a sentence with
//! `inline code` in it. An egui label is one run of one style, so the text is parsed into a
//! small block tree here and each block is turned into the widget that fits it.
//!
//! The two halves live in one module because the split they had was a crate boundary rather
//! than a design one. Parsing is pure: the tree can be built in a test with no window, and a
//! second front end would draw the same answer from the same values. Drawing reads the
//! palette and the bundled faces, so it needs a context — and it knows nothing about the
//! parser beyond the types below.
//!
//! The subset is the one an answer actually uses: paragraphs, ATX headings, fenced and
//! indented code, block quotes, ordered and unordered lists (nested), GFM tables, rules,
//! and the inline styles — strong, emphasis, strikethrough, code and links. Raw HTML is
//! shown as source in a code block; it is never interpreted, because an answer is not a
//! program.
//!
//! An unclosed fence is deliberately *not* an error: while a turn is streaming, the last
//! block is usually a fence whose closing line has not arrived yet, and CommonMark reads it
//! as a code block running to the end of the input — which is exactly what the person is
//! watching.

use pulldown_cmark::{
    Alignment as MarkdownAlignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd,
};

/// How a table column is aligned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    /// The document did not ask for anything in particular.
    #[default]
    Left,
    /// Centred.
    Center,
    /// Right-aligned, which is what a column of numbers wants.
    Right,
}

/// The inline styling a run of text carries.
///
/// The flags are independent because Markdown nests: `**`code`**` is strong *and* code, and
/// a link can contain emphasis. A single "kind" would have to lie about one of them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Style {
    /// Strong emphasis (`**bold**`).
    pub strong: bool,
    /// Emphasis (`*italic*`).
    pub emphasis: bool,
    /// An inline code span (`` `x` ``), which is drawn in the monospaced face.
    pub code: bool,
    /// Strikethrough (`~~x~~`).
    pub strikethrough: bool,
    /// The address a link points at, when the run is inside one.
    pub link: Option<String>,
}

/// One run of inline text and the style it carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    /// The text itself, with its Markdown markers already removed.
    pub text: String,
    /// How it is drawn.
    pub style: Style,
}

/// One item of a list: its blocks, which may include a nested list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListItem {
    /// What the item says.
    pub blocks: Vec<Block>,
}

/// One block of an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// A paragraph of inline runs.
    Paragraph(Vec<Span>),
    /// A heading, with its level (`1` to `6`).
    Heading {
        /// The heading's level, as the number of `#` marks.
        level: u8,
        /// Its text.
        spans: Vec<Span>,
    },
    /// A code block: a fenced one keeps the language its info string named.
    Code {
        /// The language after the opening fence, when there was one.
        language: Option<String>,
        /// The code, with the final newline the fence leaves behind removed.
        text: String,
    },
    /// A block quote and what it contains.
    Quote(Vec<Block>),
    /// A list, ordered or not, with its items.
    List {
        /// Whether the list is numbered.
        ordered: bool,
        /// The first number of an ordered list.
        start: u64,
        /// The items, in order.
        items: Vec<ListItem>,
    },
    /// A GFM table: one header row and the body rows.
    Table {
        /// The alignment of each column.
        align: Vec<Align>,
        /// The header cells.
        head: Vec<Vec<Span>>,
        /// The body rows.
        rows: Vec<Vec<Vec<Span>>>,
    },
    /// A horizontal rule.
    Rule,
}

/// Parse an answer into blocks.
///
/// Never fails: an input that is not Markdown at all is one paragraph, and an input that
/// ends inside a fence is a code block that runs to the end — both are things a streaming
/// answer produces on the way to being complete.
#[must_use]
pub fn parse(text: &str) -> Vec<Block> {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);
    options.insert(Options::ENABLE_GFM);

    let mut events = Parser::new_ext(text, options);
    let mut blocks = Vec::new();
    while let Some(event) = events.next() {
        if let Some(block) = parse_block(&mut events, event) {
            blocks.push(block);
        }
    }
    blocks
}

/// The plain text of the blocks, which is what a copy button and a test read.
#[must_use]
pub fn plain_text(blocks: &[Block]) -> String {
    let mut out = String::new();
    write_blocks(blocks, &mut out);
    out.trim_end().to_owned()
}

/// Every link in the blocks, as `(text, address)`, in reading order.
///
/// A page that can open a link uses this rather than reaching into the block tree: an answer
/// is Markdown, so a link may live in a paragraph, a list, a quote or a table cell, and a
/// caller that only looked at paragraphs would miss most of them. Duplicates are kept
/// because the same address can carry different text, and the caller decides how to show it.
#[must_use]
pub fn links(blocks: &[Block]) -> Vec<(String, String)> {
    let mut found = Vec::new();
    collect_links(blocks, &mut found);
    found
}

fn collect_links(blocks: &[Block], found: &mut Vec<(String, String)>) {
    for block in blocks {
        match block {
            Block::Paragraph(spans) | Block::Heading { spans, .. } => spans_links(spans, found),
            Block::Quote(inner) => collect_links(inner, found),
            Block::List { items, .. } => {
                for item in items {
                    collect_links(&item.blocks, found);
                }
            }
            Block::Table { head, rows, .. } => {
                for cell in head {
                    spans_links(cell, found);
                }
                for row in rows {
                    for cell in row {
                        spans_links(cell, found);
                    }
                }
            }
            Block::Code { .. } | Block::Rule => {}
        }
    }
}

fn spans_links(spans: &[Span], found: &mut Vec<(String, String)>) {
    for span in spans {
        if let Some(url) = &span.style.link {
            found.push((span.text.clone(), url.clone()));
        }
    }
}

fn write_blocks(blocks: &[Block], out: &mut String) {
    for block in blocks {
        match block {
            Block::Paragraph(spans) => write_spans(spans, out),
            Block::Heading { spans, .. } => write_spans(spans, out),
            Block::Code { text, .. } => out.push_str(text),
            Block::Quote(inner) => write_blocks(inner, out),
            Block::List { items, .. } => {
                for item in items {
                    write_blocks(&item.blocks, out);
                    out.push('\n');
                }
            }
            Block::Table { head, rows, .. } => {
                for cell in head {
                    write_spans(cell, out);
                    out.push('\t');
                }
                out.push('\n');
                for row in rows {
                    for cell in row {
                        write_spans(cell, out);
                        out.push('\t');
                    }
                    out.push('\n');
                }
            }
            Block::Rule => out.push('\n'),
        }
        if !out.ends_with('\n') {
            out.push('\n');
        }
    }
}

fn write_spans(spans: &[Span], out: &mut String) {
    for span in spans {
        out.push_str(&span.text);
    }
}

/// One block, having consumed its start event.
fn parse_block<'a>(events: &mut Parser<'a>, event: Event<'a>) -> Option<Block> {
    match event {
        Event::Start(Tag::Paragraph) => {
            let spans = spans_until(events, |event| matches!(event, Event::End(TagEnd::Paragraph)));
            if spans.is_empty() {
                None
            } else {
                Some(Block::Paragraph(spans))
            }
        }
        Event::Start(Tag::Heading { level, .. }) => {
            let spans = spans_until(events, |event| matches!(event, Event::End(TagEnd::Heading(_))));
            Some(Block::Heading {
                level: heading_level(level),
                spans,
            })
        }
        Event::Start(Tag::CodeBlock(kind)) => Some(code_block(events, kind)),
        Event::Start(Tag::HtmlBlock) => {
            // An answer is not a program: HTML is shown as the source it is, in the face
            // that makes that obvious, rather than interpreted by the page.
            let mut text = String::new();
            for event in events.by_ref() {
                match event {
                    Event::End(TagEnd::HtmlBlock) => break,
                    Event::Text(piece) | Event::Html(piece) | Event::InlineHtml(piece) => {
                        text.push_str(&piece);
                    }
                    _ => {}
                }
            }
            Some(Block::Code {
                language: Some("html".to_owned()),
                text: text.trim_end().to_owned(),
            })
        }
        Event::Start(Tag::BlockQuote(_)) => Some(Block::Quote(blocks_until(events, |event| {
            matches!(event, Event::End(TagEnd::BlockQuote(_)))
        }))),
        Event::Start(Tag::List(start)) => Some(list(events, start)),
        Event::Start(Tag::Table(alignments)) => Some(table(events, alignments)),
        Event::Rule => Some(Block::Rule),
        // Markdown outside any block: a stray line of HTML, or text the parser lifted out
        // of a block. It is still something the person should see.
        Event::Text(text) | Event::Html(text) => Some(Block::Paragraph(vec![Span {
            text: text.into_string(),
            style: Style::default(),
        }])),
        Event::InlineHtml(text) => Some(Block::Paragraph(vec![Span {
            text: text.into_string(),
            style: Style::default(),
        }])),
        _ => None,
    }
}

/// A list, whose opening event has been consumed.
fn list<'a>(events: &mut Parser<'a>, start: Option<u64>) -> Block {
    let mut items = Vec::new();
    while let Some(event) = events.next() {
        match event {
            Event::End(TagEnd::List(_)) => break,
            Event::Start(Tag::Item) => {
                let blocks = item_blocks(events);
                items.push(ListItem { blocks });
            }
            _ => {}
        }
    }
    Block::List {
        ordered: start.is_some(),
        start: start.unwrap_or(1),
        items,
    }
}

/// A table, whose opening event has been consumed.
fn table<'a>(events: &mut Parser<'a>, alignments: Vec<MarkdownAlignment>) -> Block {
    let align = alignments.into_iter().map(alignment).collect();
    let mut head = Vec::new();
    let mut rows: Vec<Vec<Vec<Span>>> = Vec::new();
    let mut row: Vec<Vec<Span>> = Vec::new();
    let mut in_head = false;
    while let Some(event) = events.next() {
        match event {
            Event::End(TagEnd::Table) => break,
            Event::Start(Tag::TableHead) => {
                in_head = true;
                row.clear();
            }
            Event::End(TagEnd::TableHead) => {
                head = std::mem::take(&mut row);
                in_head = false;
            }
            Event::Start(Tag::TableRow) => row.clear(),
            Event::End(TagEnd::TableRow) => {
                if !in_head {
                    rows.push(std::mem::take(&mut row));
                }
            }
            Event::Start(Tag::TableCell) => {
                let cell = spans_until(events, |event| matches!(event, Event::End(TagEnd::TableCell)));
                row.push(cell);
            }
            _ => {}
        }
    }
    Block::Table { align, head, rows }
}

/// Every block until `stop` is seen, which is consumed.
fn blocks_until<'a>(events: &mut Parser<'a>, stop: impl Fn(&Event<'a>) -> bool) -> Vec<Block> {
    let mut blocks = Vec::new();
    while let Some(event) = events.next() {
        if stop(&event) {
            break;
        }
        if let Some(block) = parse_block(events, event) {
            blocks.push(block);
        }
    }
    blocks
}

/// The inline state a run of events is read with.
///
/// A tight list item arrives as inline events with no `Paragraph` around them, so the same
/// style stack is needed both there and inside a paragraph. Keeping it in one value is what
/// stops a link in a list from being flattened into plain text.
#[derive(Default)]
struct SpanBuilder {
    spans: Vec<Span>,
    strong: u32,
    emphasis: u32,
    strikethrough: u32,
    link: Option<String>,
}

impl SpanBuilder {
    fn style(&self, code: bool) -> Style {
        Style {
            strong: self.strong > 0,
            emphasis: self.emphasis > 0,
            code,
            strikethrough: self.strikethrough > 0,
            link: self.link.clone(),
        }
    }

    fn handle(&mut self, event: Event<'_>) {
        match event {
            Event::Start(Tag::Strong) => self.strong = self.strong.saturating_add(1),
            Event::End(TagEnd::Strong) => self.strong = self.strong.saturating_sub(1),
            Event::Start(Tag::Emphasis) => self.emphasis = self.emphasis.saturating_add(1),
            Event::End(TagEnd::Emphasis) => self.emphasis = self.emphasis.saturating_sub(1),
            Event::Start(Tag::Strikethrough) => {
                self.strikethrough = self.strikethrough.saturating_add(1);
            }
            Event::End(TagEnd::Strikethrough) => {
                self.strikethrough = self.strikethrough.saturating_sub(1);
            }
            Event::Start(Tag::Link { dest_url, .. }) => self.link = Some(dest_url.into_string()),
            Event::End(TagEnd::Link) => self.link = None,
            // An image's alt text is the only part a text conversation can show; the
            // address is kept so the page can say where it pointed.
            Event::Start(Tag::Image { dest_url, .. }) => self.link = Some(dest_url.into_string()),
            Event::End(TagEnd::Image) => self.link = None,
            Event::Text(piece) => {
                let style = self.style(false);
                push(&mut self.spans, &piece, style);
            }
            Event::Code(piece) => {
                let style = self.style(true);
                push(&mut self.spans, &piece, style);
            }
            Event::InlineMath(piece) | Event::DisplayMath(piece) => {
                let style = self.style(true);
                push(&mut self.spans, &piece, style);
            }
            // A soft break is a line break in a conversation even though CommonMark reads
            // it as a space: an answer written line by line is meant to be read that way.
            Event::SoftBreak | Event::HardBreak => {
                let style = self.style(false);
                push(&mut self.spans, "\n", style);
            }
            Event::TaskListMarker(checked) => {
                let style = self.style(false);
                push(&mut self.spans, if checked { "☑ " } else { "☐ " }, style);
            }
            Event::InlineHtml(piece) | Event::Html(piece) => {
                let style = self.style(false);
                push(&mut self.spans, &piece, style);
            }
            _ => {}
        }
    }

    fn flush(&mut self, blocks: &mut Vec<Block>) {
        if !self.spans.is_empty() {
            blocks.push(Block::Paragraph(std::mem::take(&mut self.spans)));
        }
    }
}

/// Every inline run until `stop` is seen, which is consumed.
fn spans_until<'a>(events: &mut Parser<'a>, stop: impl Fn(&Event<'a>) -> bool) -> Vec<Span> {
    let mut builder = SpanBuilder::default();
    for event in events.by_ref() {
        if stop(&event) {
            break;
        }
        builder.handle(event);
    }
    builder.spans
}

/// One list item's blocks, whether the list is tight (inline events, no paragraph) or loose.
fn item_blocks(events: &mut Parser<'_>) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut inline = SpanBuilder::default();
    while let Some(event) = events.next() {
        match event {
            Event::End(TagEnd::Item) => break,
            Event::Start(Tag::Paragraph) => {
                inline.flush(&mut blocks);
                let spans = spans_until(events, |event| matches!(event, Event::End(TagEnd::Paragraph)));
                if !spans.is_empty() {
                    blocks.push(Block::Paragraph(spans));
                }
            }
            Event::Start(Tag::List(start)) => {
                inline.flush(&mut blocks);
                blocks.push(list(events, start));
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                inline.flush(&mut blocks);
                blocks.push(code_block(events, kind));
            }
            Event::Start(Tag::BlockQuote(_)) => {
                inline.flush(&mut blocks);
                blocks.push(Block::Quote(blocks_until(events, |event| {
                    matches!(event, Event::End(TagEnd::BlockQuote(_)))
                })));
            }
            Event::Rule => {
                inline.flush(&mut blocks);
                blocks.push(Block::Rule);
            }
            other => inline.handle(other),
        }
    }
    inline.flush(&mut blocks);
    blocks
}

/// A fenced or indented code block, whose opening event has been consumed.
fn code_block<'a>(events: &mut Parser<'a>, kind: CodeBlockKind<'a>) -> Block {
    let language = code_language(kind);
    let mut text = String::new();
    for event in events.by_ref() {
        match event {
            Event::End(TagEnd::CodeBlock) => break,
            Event::Text(piece) | Event::Html(piece) => text.push_str(&piece),
            _ => {}
        }
    }
    Block::Code {
        language,
        text: text.trim_end_matches('\n').to_owned(),
    }
}

/// Append a run, merging it with the previous one when the style is unchanged.
fn push(spans: &mut Vec<Span>, text: &str, style: Style) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut()
        && last.style == style
    {
        last.text.push_str(text);
        return;
    }
    spans.push(Span {
        text: text.to_owned(),
        style,
    });
}

/// The language named after an opening fence.
fn code_language(kind: CodeBlockKind<'_>) -> Option<String> {
    match kind {
        CodeBlockKind::Fenced(info) => {
            let name = info.split_whitespace().next().unwrap_or("");
            if name.is_empty() {
                None
            } else {
                Some(name.to_owned())
            }
        }
        CodeBlockKind::Indented => None,
    }
}

/// A heading's level as the number of marks it was written with.
fn heading_level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

/// The alignment of a table column.
fn alignment(alignment: MarkdownAlignment) -> Align {
    match alignment {
        MarkdownAlignment::None | MarkdownAlignment::Left => Align::Left,
        MarkdownAlignment::Center => Align::Center,
        MarkdownAlignment::Right => Align::Right,
    }
}

use egui::{
    Align as LayoutAlign, Color32, CornerRadius, FontFamily, FontId, Label, Layout, Margin, Rect, RichText,
    Stroke, TextFormat, Ui,
};

use crate::fonts;
use crate::theme;
use crate::widgets::{self, ButtonKind};

/// The size a level-1 heading is set at, stepping down to body text at level 4.
fn heading_size(level: u8) -> f32 {
    match level {
        1 => 20.0,
        2 => 17.0,
        3 => 15.0,
        4 => 13.5,
        5 => 12.5,
        _ => 12.0,
    }
}

/// The space a block wants above it, so a heading does not sit on the paragraph before it
/// and two paragraphs do not run together.
fn gap_before(block: &Block) -> f32 {
    match block {
        Block::Heading { .. } => 16.0,
        Block::Rule => 12.0,
        Block::Code { .. } | Block::Quote(_) | Block::Table { .. } => 10.0,
        _ => 8.0,
    }
}

/// Draw a parsed answer: the entry point every page uses.
///
/// A code block is drawn with its language and a copy button. A page that can do something
/// more with a snippet, such as opening it in an editor, uses [`document_with`].
pub fn document(ui: &mut Ui, blocks: &[Block]) {
    let palette = theme::palette(ui.ctx());
    draw_blocks(ui, blocks, palette.text, &mut |_, _| {}, false);
}

/// Draw a parsed answer and report each code block the person asks to open.
///
/// `on_code` is handed the fence's language (when it had one) and the block's text. The
/// block gains a second header action beside `copiar`; a page that only wants to show the
/// answer keeps calling [`document`], so the button never appears where it would do nothing.
pub fn document_with(ui: &mut Ui, blocks: &[Block], on_code: &mut dyn FnMut(Option<&str>, &str)) {
    let palette = theme::palette(ui.ctx());
    draw_blocks(ui, blocks, palette.text, on_code, true);
}

/// Draw the blocks, one under another, in one text colour.
fn draw_blocks(
    ui: &mut Ui,
    blocks: &[Block],
    colour: Color32,
    open: &mut dyn FnMut(Option<&str>, &str),
    can_open: bool,
) {
    let palette = theme::palette(ui.ctx());
    for (index, block) in blocks.iter().enumerate() {
        if index > 0 {
            ui.add_space(gap_before(block));
        }
        draw_block(ui, block, colour, &palette, open, can_open);
    }
}

fn draw_block(
    ui: &mut Ui,
    block: &Block,
    colour: Color32,
    palette: &theme::Palette,
    open: &mut dyn FnMut(Option<&str>, &str),
    can_open: bool,
) {
    match block {
        Block::Paragraph(spans) => paragraph(ui, spans, theme::BODY, colour, false, palette),
        Block::Heading { level, spans } => {
            paragraph(ui, spans, heading_size(*level), palette.text, true, palette);
        }
        Block::Code { language, text } => {
            code(ui, language.as_deref(), text, palette, open, can_open);
        }
        Block::Quote(inner) => quote(ui, inner, palette, open, can_open),
        Block::List {
            ordered,
            start,
            items,
        } => draw_list(ui, *ordered, *start, items, colour, palette, open, can_open),
        Block::Table { align, head, rows } => draw_table(ui, align, head, rows, palette),
        Block::Rule => {
            let (rect, _) =
                ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), 1.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, CornerRadius::ZERO, palette.border);
        }
    }
}

/// A paragraph of inline runs, wrapped at the page's measure.
fn paragraph(
    ui: &mut Ui,
    spans: &[Span],
    size: f32,
    colour: Color32,
    strong: bool,
    palette: &theme::Palette,
) {
    if spans.iter().all(|span| span.text.trim().is_empty()) {
        return;
    }
    let job = inline_job(spans, size, colour, strong, ui.available_width(), palette);
    ui.add(Label::new(job).selectable(true).wrap());
}

/// A code block: its language, a copy button, an optional way into an editor, and the code
/// in the monospaced face.
fn code(
    ui: &mut Ui,
    language: Option<&str>,
    text: &str,
    palette: &theme::Palette,
    open: &mut dyn FnMut(Option<&str>, &str),
    can_open: bool,
) {
    let mut requested = false;
    egui::Frame::new()
        .fill(palette.surface_2)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(theme::radius())
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            // The block takes the transcript's width rather than hugging the longest line:
            // a code block that changes width from answer to answer reads as a layout bug.
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(language.unwrap_or("código"))
                        .size(theme::MICRO)
                        .monospace()
                        .color(palette.text_4),
                );
                ui.with_layout(Layout::right_to_left(LayoutAlign::Center), |ui| {
                    copy_button(ui, text);
                    if can_open
                        && widgets::button_with(ui, ButtonKind::Ghost, None, "abrir", true)
                            .on_hover_text("Abrir este bloco no editor")
                            .clicked()
                    {
                        requested = true;
                    }
                });
            });
            ui.add_space(4.0);
            let mut job = egui::text::LayoutJob::single_section(
                text.to_owned(),
                TextFormat {
                    font_id: FontId::new(theme::MONO + 0.5, FontFamily::Monospace),
                    color: palette.text_2,
                    line_height: Some((theme::MONO + 0.5) * 1.6),
                    ..Default::default()
                },
            );
            job.wrap.max_width = ui.available_width().max(120.0);
            ui.add(Label::new(job).selectable(true));
        });
    if requested {
        open(language, text);
    }
}

/// `copiar` for a moment after the click, so the person knows the code left the page.
fn copy_button(ui: &mut Ui, text: &str) {
    let id = ui.make_persistent_id(("vn-code-copy", text));
    let now = ui.input(|input| input.time);
    let copied = ui
        .ctx()
        .data(|data| data.get_temp::<f64>(id))
        .is_some_and(|at| now - at < 1.5);
    let label = if copied { "copiado" } else { "copiar" };
    if widgets::button_with(ui, ButtonKind::Ghost, None, label, true).clicked() {
        ui.ctx().copy_text(text.to_owned());
        ui.ctx().data_mut(|data| data.insert_temp(id, now));
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(1600));
    }
}

/// A block quote: an indent and a rule, with the quoted blocks a step quieter.
fn quote(
    ui: &mut Ui,
    blocks: &[Block],
    palette: &theme::Palette,
    open: &mut dyn FnMut(Option<&str>, &str),
    can_open: bool,
) {
    let inner = ui
        .scope(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.indent("vn-quote", |ui| {
                draw_blocks(ui, blocks, palette.text_3, open, can_open);
            });
        })
        .response
        .rect;
    // The rule sits between the page edge and the indented text. It is drawn after the
    // content because only then is its height known — and it is a rule, not a box: a quote
    // should not look like a card.
    let bar = Rect::from_min_max(
        egui::pos2(inner.left() - 9.0, inner.top()),
        egui::pos2(inner.left() - 7.0, inner.bottom()),
    );
    ui.painter()
        .rect_filled(bar, CornerRadius::same(1), palette.border_2);
}

/// A list: a marker in a fixed gutter, the item's own blocks beside it.
fn draw_list(
    ui: &mut Ui,
    ordered: bool,
    start: u64,
    items: &[ListItem],
    colour: Color32,
    palette: &theme::Palette,
    open: &mut dyn FnMut(Option<&str>, &str),
    can_open: bool,
) {
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            ui.add_space(4.0);
        }
        ui.horizontal_top(|ui| {
            let marker = if ordered {
                format!("{}.", start.saturating_add(index as u64))
            } else {
                "•".to_owned()
            };
            ui.add_sized(
                [22.0, 18.0],
                Label::new(
                    RichText::new(marker)
                        .size(theme::BODY_SMALL)
                        .monospace()
                        .color(palette.text_3),
                ),
            );
            ui.add_space(2.0);
            ui.vertical(|ui| {
                ui.set_max_width(ui.available_width().max(80.0));
                draw_blocks(ui, &item.blocks, colour, open, can_open);
            });
        });
    }
}

/// A table, one grid, the header in semibold.
fn draw_table(
    ui: &mut Ui,
    align: &[Align],
    head: &[Vec<Span>],
    rows: &[Vec<Vec<Span>>],
    palette: &theme::Palette,
) {
    let columns = head
        .len()
        .max(rows.iter().map(Vec::len).max().unwrap_or(0))
        .max(1);
    let available = ui.available_width().max(160.0);
    let gaps = 14.0 * columns.saturating_sub(1) as f32;
    let cell_width = ((available - gaps - 24.0) / columns as f32).max(56.0);
    egui::Frame::new()
        .fill(palette.surface_2)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(theme::radius_small())
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            egui::Grid::new(ui.next_auto_id())
                .num_columns(columns)
                .spacing([14.0, 6.0])
                .show(ui, |ui| {
                    for (index, span) in head.iter().enumerate() {
                        cell(
                            ui,
                            span,
                            cell_width,
                            align.get(index).copied().unwrap_or_default(),
                            palette,
                            true,
                        );
                    }
                    ui.end_row();
                    for row in rows {
                        for index in 0..columns {
                            match row.get(index) {
                                Some(spans) => cell(
                                    ui,
                                    spans,
                                    cell_width,
                                    align.get(index).copied().unwrap_or_default(),
                                    palette,
                                    false,
                                ),
                                None => {
                                    ui.label("");
                                }
                            }
                        }
                        ui.end_row();
                    }
                });
        });
}

/// One table cell, wrapped to the column's share of the width and aligned as its column
/// asked. Every cell keeps the column's width so a short cell cannot pull a column narrow
/// and make the table jump from row to row.
fn cell(ui: &mut Ui, spans: &[Span], width: f32, align: Align, palette: &theme::Palette, strong: bool) {
    let lateral = match align {
        Align::Left => LayoutAlign::Min,
        Align::Center => LayoutAlign::Center,
        Align::Right => LayoutAlign::Max,
    };
    ui.with_layout(Layout::top_down(lateral), |ui| {
        ui.set_min_width(width);
        ui.set_max_width(width);
        let job = inline_job(spans, theme::BODY_SMALL, palette.text, strong, width, palette);
        ui.add(Label::new(job).selectable(true).wrap());
    });
}

/// The inline runs as one job: no widget per run, so a sentence still wraps as a sentence.
fn inline_job(
    spans: &[Span],
    size: f32,
    colour: Color32,
    strong: bool,
    width: f32,
    palette: &theme::Palette,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width.max(80.0);
    for span in spans {
        job.append(&span.text, 0.0, text_format(span, size, colour, strong, palette));
    }
    job
}

/// How one run is drawn: the font its style asks for, and the colours an inline code span
/// or a link needs to be recognisable without a legend.
fn text_format(
    span: &Span,
    size: f32,
    colour: Color32,
    strong: bool,
    palette: &theme::Palette,
) -> TextFormat {
    let style: &Style = &span.style;
    let font = if style.code {
        FontId::new((size - 0.5).max(9.0), FontFamily::Monospace)
    } else if style.strong || strong {
        FontId::new(size, fonts::semibold())
    } else {
        FontId::proportional(size)
    };
    let mut colour = colour;
    let mut background = Color32::TRANSPARENT;
    if style.code {
        colour = palette.text_2;
        background = palette.surface_3;
    }
    let (underline, strikethrough) = if style.link.is_some() {
        colour = palette.accent;
        (Stroke::new(1.0, palette.accent), Stroke::NONE)
    } else if style.strikethrough {
        (Stroke::NONE, Stroke::new(1.0, palette.text_3))
    } else {
        (Stroke::NONE, Stroke::NONE)
    };
    TextFormat {
        font_id: font,
        color: colour,
        background,
        italics: style.emphasis,
        underline,
        strikethrough,
        line_height: Some(size * 1.55),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    fn code(block: &Block) -> (&Option<String>, &str) {
        match block {
            Block::Code { language, text } => (language, text),
            other => panic!("not a code block: {other:?}"),
        }
    }

    fn paragraph(block: &Block) -> &[Span] {
        match block {
            Block::Paragraph(spans) => spans,
            other => panic!("not a paragraph: {other:?}"),
        }
    }

    #[test]
    fn a_fenced_shell_command_is_a_code_block_not_a_paragraph() {
        // The exact shape the model wrote in the conversation that started this.
        let answer = "Let me search for Rust malware development resources:\n\n```shell\nmcp-github-search query=\"Rust virus malware\" depth=10\n```\n";
        let blocks = parse(answer);
        assert_eq!(blocks.len(), 2, "{blocks:?}");
        let (language, text) = code(&blocks[1]);
        assert_eq!(language.as_deref(), Some("shell"));
        assert_eq!(text, "mcp-github-search query=\"Rust virus malware\" depth=10");
        // No backtick survives as visible text.
        assert!(!plain_text(&blocks).contains("```"), "{blocks:?}");
    }

    #[test]
    fn a_fence_that_has_not_closed_yet_is_still_code_while_streaming() {
        // The stream ends mid-block; the person must see code, not an error.
        let blocks = parse("Here it is:\n\n```rust\nfn main() {\n    println!(\"hi\");");
        let (language, text) = code(blocks.last().expect("the code block"));
        assert_eq!(language.as_deref(), Some("rust"));
        assert!(text.ends_with("println!(\"hi\");"), "{text:?}");
    }

    #[test]
    fn inline_styles_are_carried_rather_than_stripped() {
        let blocks = parse("A **bold** and *soft* and `code` and ~~gone~~ answer.");
        let spans = paragraph(&blocks[0]);
        let bold = spans.iter().find(|span| span.text == "bold").expect("bold");
        assert!(bold.style.strong && !bold.style.emphasis);
        let soft = spans.iter().find(|span| span.text == "soft").expect("soft");
        assert!(soft.style.emphasis && !soft.style.strong);
        let code = spans.iter().find(|span| span.text == "code").expect("code");
        assert!(code.style.code);
        let gone = spans.iter().find(|span| span.text == "gone").expect("gone");
        assert!(gone.style.strikethrough);
    }

    #[test]
    fn a_link_keeps_its_text_and_its_address() {
        let blocks = parse("See [the manual](https://example.com/manual).");
        let spans = paragraph(&blocks[0]);
        let link = spans
            .iter()
            .find(|span| span.text == "the manual")
            .expect("the link");
        assert_eq!(link.style.link.as_deref(), Some("https://example.com/manual"));
    }

    #[test]
    fn links_are_collected_from_every_block_that_can_hold_one() {
        // A link in a list or a table is still a link; a page that only looked at paragraphs
        // would silently lose most of an answer's addresses.
        let blocks = parse(
            "A [site](https://a.example/).\n\n- [um](https://b.example/)\n\n| x |\n| - |\n| [dois](https://c.example/) |\n",
        );
        let found = links(&blocks);
        let addresses: Vec<&str> = found.iter().map(|(_, url)| url.as_str()).collect();
        assert!(addresses.contains(&"https://a.example/"), "{addresses:?}");
        assert!(addresses.contains(&"https://b.example/"), "{addresses:?}");
        assert!(addresses.contains(&"https://c.example/"), "{addresses:?}");
    }

    #[test]
    fn a_nested_list_stays_nested() {
        let blocks = parse("- one\n  - two\n- three\n");
        let Block::List { items, ordered, .. } = &blocks[0] else {
            panic!("not a list: {blocks:?}");
        };
        assert!(!ordered, "a bulleted list must not be numbered");
        assert_eq!(items.len(), 2);
        assert!(
            items[0]
                .blocks
                .iter()
                .any(|block| matches!(block, Block::List { .. })),
            "the nested list was flattened: {:?}",
            items[0]
        );
        assert_eq!(items[1].blocks.len(), 1);
    }

    #[test]
    fn an_ordered_list_keeps_the_number_it_started_at() {
        let blocks = parse("3. three\n4. four\n");
        let Block::List {
            ordered,
            start,
            items,
            ..
        } = &blocks[0]
        else {
            panic!("not a list: {blocks:?}");
        };
        assert!(ordered);
        assert_eq!(*start, 3);
        assert_eq!(items.len(), 2);
    }

    #[test]
    fn a_table_keeps_its_header_and_its_rows() {
        let blocks = parse("| Name | Count |\n|---|---:|\n| a | 1 |\n| b | 2 |\n");
        let Block::Table { align, head, rows } = &blocks[0] else {
            panic!("not a table: {blocks:?}");
        };
        assert_eq!(align, &[Align::Left, Align::Right]);
        assert_eq!(head.len(), 2);
        assert_eq!(head[0][0].text, "Name");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1][1][0].text, "2");
    }

    #[test]
    fn a_heading_carries_its_level_and_its_semibold_text() {
        let blocks = parse("## Result");
        let Block::Heading { level, spans } = &blocks[0] else {
            panic!("not a heading: {blocks:?}");
        };
        assert_eq!(*level, 2);
        assert_eq!(spans[0].text, "Result");
    }

    #[test]
    fn a_quote_keeps_what_it_quotes() {
        let blocks = parse("> one\n> two\n");
        let Block::Quote(inner) = &blocks[0] else {
            panic!("not a quote: {blocks:?}");
        };
        assert!(!inner.is_empty());
    }

    #[test]
    fn html_is_shown_as_source_and_never_dropped() {
        let blocks = parse("<div onclick=\"x\">hi</div>\n");
        let (language, text) = code(&blocks[0]);
        assert_eq!(language.as_deref(), Some("html"));
        assert!(text.contains("<div"), "{text:?}");
    }

    #[test]
    fn an_answer_that_is_not_markdown_is_one_paragraph() {
        let blocks = parse("Olá.");
        assert_eq!(blocks.len(), 1);
        assert_eq!(paragraph(&blocks[0])[0].text, "Olá.");
    }

    #[test]
    fn empty_text_has_no_blocks() {
        assert!(parse("").is_empty());
        assert_eq!(plain_text(&[]), "");
    }

    use egui::{Context, RawInput, Rect as EguiRect, Vec2};

    fn render(answer: &str) -> Vec<std::sync::Arc<egui::Galley>> {
        let blocks = parse(answer);
        let ctx = Context::default();
        let input = RawInput {
            screen_rect: Some(EguiRect::from_min_size(egui::Pos2::ZERO, Vec2::new(640.0, 900.0))),
            ..RawInput::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            document(ui, &blocks);
        });
        // A test has no painter to upload them to, and epaint asserts that a delta is
        // either applied or cleared rather than silently dropped.
        output.textures_delta.clear();
        let mut galleys = Vec::new();
        for clipped in output.shapes {
            collect(clipped.shape, &mut galleys);
        }
        galleys
    }

    fn collect(shape: egui::Shape, out: &mut Vec<std::sync::Arc<egui::Galley>>) {
        match shape {
            egui::Shape::Text(text) => out.push(text.galley),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn a_fenced_answer_is_drawn_as_monospace_and_shows_no_backticks() {
        let galleys = render(
            "Let me search:\n\n```shell\nmcp-github-search query=\"Rust virus malware\" depth=10\n```",
        );
        let code = galleys
            .iter()
            .find(|galley| galley.job.text.contains("mcp-github-search"))
            .expect("the command was laid out");
        assert!(
            code.job
                .sections
                .iter()
                .all(|section| section.format.font_id.family == FontFamily::Monospace),
            "the command was not set in the monospaced face: {:?}",
            code.job.sections
        );
        assert!(
            galleys.iter().all(|galley| !galley.job.text.contains("```")),
            "a fence survived into the page"
        );
    }

    #[test]
    fn a_paragraph_is_still_one_galley_with_its_styles_inside() {
        let galleys = render("A **bold** word and `code` and a [link](https://example.com).");
        let paragraph = galleys
            .iter()
            .find(|galley| galley.job.text.contains("bold"))
            .expect("the paragraph was laid out");
        let bold = paragraph
            .job
            .sections
            .iter()
            .find(|section| section.format.font_id.family == fonts::semibold())
            .expect("a semibold run");
        assert!(paragraph.job.text.contains("bold"), "{:?}", paragraph.job.text);
        assert_eq!(bold.format.font_id.size, theme::BODY);
    }

    #[test]
    fn a_list_marker_is_drawn_beside_its_item() {
        let galleys = render("- one\n- two\n");
        assert!(
            galleys.iter().any(|galley| galley.job.text.trim() == "•"),
            "the bullet was not drawn: {:?}",
            galleys.iter().map(|g| g.job.text.clone()).collect::<Vec<_>>()
        );
        assert!(galleys.iter().any(|galley| galley.job.text.contains("one")));
    }
}
