//! The block layout: a document becomes pages of placed words, rules, fills, pictures and
//! links.
//!
//! Pure, like the rest of `vnp-core`: the page frame, the type scale and the palette are
//! data, the width of a word comes from [`Metrics`], and the output is a value the writer
//! turns into PDF operators. Nothing here reads a file or looks at a clock.
//!
//! Coordinates are top-down: `y` is the distance from the top of the page, which is how a
//! page is laid out. The writer flips them once, when it writes a content stream.

use super::{Face, Line, Metrics, Paragraph};
use crate::TextAlign;
use crate::model::{Align, Block, Inline, Item, Style};

/// One colour, as three components between zero and one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colour {
    /// Red.
    pub red: f32,
    /// Green.
    pub green: f32,
    /// Blue.
    pub blue: f32,
}

impl Colour {
    /// A colour from its components.
    #[must_use]
    pub const fn new(red: f32, green: f32, blue: f32) -> Self {
        Self { red, green, blue }
    }
}

/// The page: its size and its margin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// The paper's width, in points.
    pub width: f32,
    /// The paper's height, in points.
    pub height: f32,
    /// The margin on all four sides, in points.
    pub margin: f32,
}

impl Frame {
    /// The width a line may use.
    #[must_use]
    pub fn measure(&self) -> f32 {
        (self.width - self.margin * 2.0).max(1.0)
    }

    /// The height a page may use.
    #[must_use]
    pub fn content(&self) -> f32 {
        (self.height - self.margin * 2.0).max(1.0)
    }
}

/// The type scale and the spacing the template asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scale {
    /// The body size.
    pub body: f32,
    /// Baseline to baseline.
    pub leading: f32,
    /// The first-level heading size.
    pub h1: f32,
    /// The second-level heading size.
    pub h2: f32,
    /// The third-level heading size.
    pub h3: f32,
    /// The monospace size.
    pub mono: f32,
    /// The title of a reading document, above its first page's prose.
    pub title: f32,
    /// A subtitle, under the title.
    pub subtitle: f32,
    /// A byline, under the subtitle.
    pub byline: f32,
    /// The small capital line above the title.
    pub eyebrow: f32,
    /// The space after a paragraph.
    pub paragraph: f32,
    /// The space between two list items.
    pub item_gap: f32,
    /// The space before a heading.
    pub heading_before: f32,
    /// The space after a heading.
    pub heading_after: f32,
    /// How the prose is set.
    pub align: TextAlign,
    /// Whether a section heading starts a page.
    pub section_break: bool,
}

impl Default for Scale {
    fn default() -> Self {
        Self {
            body: 10.5,
            leading: 15.0,
            h1: 10.5 * 1.7,
            h2: 10.5 * 1.3,
            h3: 10.5 * 1.1,
            mono: 10.5 * 0.9,
            title: 10.5 * 2.4,
            subtitle: 10.5 * 1.18,
            byline: 10.5 * 0.82,
            eyebrow: 10.5 * 0.72,
            paragraph: 8.0,
            item_gap: 3.0,
            heading_before: 12.0,
            heading_after: 5.0,
            align: TextAlign::Justified,
            section_break: false,
        }
    }
}

/// The colours the template draws with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// Body text.
    pub ink: Colour,
    /// Notes, captions and quotes.
    pub muted: Colour,
    /// The accent: section numbers and note labels.
    pub accent: Colour,
    /// Link text.
    pub link: Colour,
    /// Hairlines and table rules.
    pub rule: Colour,
    /// The background behind code.
    pub code: Colour,
    /// The background behind a table header.
    pub header: Colour,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            ink: Colour::new(0.09, 0.11, 0.10),
            muted: Colour::new(0.35, 0.40, 0.38),
            accent: Colour::new(0.18, 0.44, 0.37),
            link: Colour::new(0.18, 0.44, 0.37),
            rule: Colour::new(0.80, 0.82, 0.81),
            code: Colour::new(0.95, 0.96, 0.95),
            header: Colour::new(0.94, 0.96, 0.95),
        }
    }
}

/// A rectangle in page space, top-down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

/// One run of text on a page.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// The face it is drawn in.
    pub face: Face,
    /// The size, in points.
    pub size: f32,
    /// The left edge, in points from the page's left.
    pub x: f32,
    /// The baseline, in points from the page's top.
    pub y: f32,
    /// The words.
    pub text: String,
    /// The colour.
    pub colour: Colour,
}

/// A hairline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hairline {
    /// Where it starts.
    pub from: f32,
    /// Where it ends.
    pub to: f32,
    /// Its vertical position.
    pub y: f32,
    /// Its thickness.
    pub thickness: f32,
    /// Its colour.
    pub colour: Colour,
}

/// A filled rectangle: code background, table header, cover band.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fill {
    /// The rectangle.
    pub rect: Rect,
    /// The colour.
    pub colour: Colour,
}

/// An image the page places; the writer embeds the bytes.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// The rectangle it occupies.
    pub rect: Rect,
    /// The address, as the Markdown wrote it.
    pub src: String,
}

/// A clickable rectangle.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    /// Where it is.
    pub rect: Rect,
    /// Where it goes.
    pub url: String,
}

/// Where a heading landed, so the contents page can say.
#[derive(Debug, Clone, PartialEq)]
pub struct HeadingMark {
    /// One to six.
    pub level: u8,
    /// The page it starts on, counted from zero.
    pub page: usize,
    /// The heading's words, for the outline a reader shows.
    pub title: String,
}

/// One laid-out page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Page {
    /// The text.
    pub runs: Vec<Placed>,
    /// The hairlines.
    pub rules: Vec<Hairline>,
    /// The filled rectangles.
    pub fills: Vec<Fill>,
    /// The pictures.
    pub pictures: Vec<Picture>,
    /// The links.
    pub links: Vec<Link>,
    /// The headings that start here.
    pub headings: Vec<HeadingMark>,
}

/// A whole document, laid out.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// The pages, in order. Never empty: a document with nothing in it is one blank page.
    pub pages: Vec<Page>,
}

impl Layout {
    /// The page each heading starts on, in the order the headings appear.
    #[must_use]
    pub fn heading_pages(&self) -> Vec<usize> {
        let mut out = Vec::new();
        for (index, page) in self.pages.iter().enumerate() {
            for heading in &page.headings {
                if heading.page == index {
                    out.push(index);
                }
            }
        }
        out
    }

    /// How many pages the layout has.
    #[must_use]
    pub fn len(&self) -> usize {
        self.pages.len()
    }

    /// Whether the document produced no page at all. It never does: see [`Layout::pages`].
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }
}

impl Layout {
    /// The contents rows: every heading's title and the page it starts on, counted from
    /// one, in reading order, no deeper than `depth`.
    #[must_use]
    pub fn contents(&self, depth: u8) -> Vec<(String, usize)> {
        let mut rows = Vec::new();
        for (index, page) in self.pages.iter().enumerate() {
            for heading in &page.headings {
                if heading.level > depth {
                    continue;
                }
                let mut title = heading.title.clone();
                if title.chars().count() > 96 {
                    title = title.chars().take(95).collect::<String>() + "…";
                }
                rows.push((title, index + 1));
            }
        }
        rows
    }
}

/// The furniture a body page carries: its number, and the line above the text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Furniture<'a> {
    /// The first page that carries furniture: the cover and the contents come before it.
    pub first: usize,
    /// Count the body from one rather than the document's own number.
    pub restarts: bool,
    /// The document's name in the header; `None` draws no header.
    pub header: Option<&'a str>,
    /// Draw the page number in the footer.
    pub numbers: bool,
    /// Write "3 of 12" rather than "3".
    pub total: bool,
}

/// Number the pages and rule the header: the furniture every body page carries.
///
/// It is placed after the layout, because it is the only thing on a page that depends on how
/// many pages there are. `first` is the page the body starts on; a header draws in the top
/// margin and a number in the bottom one, so neither moves a line of prose — the frame's
/// margin is the room they have.
pub fn furnish(
    layout: &mut Layout,
    frame: &Frame,
    scale: &Scale,
    palette: &Palette,
    metrics: &dyn Metrics,
    furniture: &Furniture<'_>,
) {
    let all = layout.pages.len();
    let total = if furniture.restarts {
        all.saturating_sub(furniture.first)
    } else {
        all
    };
    let number_size = scale.body * 0.85;
    let header_size = scale.eyebrow;
    // The section a page belongs to is the last first-level heading at or before it, so a
    // page that starts a section names that section and the ones after it keep it.
    let mut section = String::new();
    for (index, page) in layout.pages.iter_mut().enumerate() {
        if index < furniture.first {
            continue;
        }
        for heading in &page.headings {
            if heading.level == 1 {
                section.clone_from(&heading.title);
            }
        }
        if let Some(header) = furniture.header {
            let baseline = frame.margin * 0.45;
            page.runs.push(Placed {
                face: Face::Regular,
                size: header_size,
                x: frame.margin,
                y: baseline,
                text: header.to_owned(),
                colour: palette.muted,
            });
            if !section.is_empty() {
                let width = metrics.advance(Face::Regular, header_size, &section);
                page.runs.push(Placed {
                    face: Face::Regular,
                    size: header_size,
                    x: frame.width - frame.margin - width,
                    y: baseline,
                    text: section.clone(),
                    colour: palette.muted,
                });
            }
            page.rules.push(Hairline {
                from: frame.margin,
                to: frame.width - frame.margin,
                y: baseline + header_size * 0.7,
                thickness: 0.5,
                colour: palette.rule,
            });
        }
        if furniture.numbers {
            let number = if furniture.restarts {
                index - furniture.first + 1
            } else {
                index + 1
            };
            let text = if furniture.total {
                format!("{number} of {total}")
            } else {
                number.to_string()
            };
            let width = metrics.advance(Face::Regular, number_size, &text);
            page.runs.push(Placed {
                face: Face::Regular,
                size: number_size,
                x: (frame.width - width) / 2.0,
                y: frame.height - frame.margin * 0.45,
                text,
                colour: palette.muted,
            });
        }
    }
}
/// Lay a document out.
#[must_use]
pub fn layout(
    blocks: &[Block],
    frame: &Frame,
    scale: &Scale,
    palette: &Palette,
    metrics: &dyn Metrics,
) -> Layout {
    let mut engine = Engine {
        frame,
        scale,
        palette,
        metrics,
        pages: Vec::new(),
        page: Page::default(),
        y: frame.margin,
    };
    engine.blocks(blocks, 0.0);
    engine.finish();
    Layout { pages: engine.pages }
}

/// The running layout state.
struct Engine<'a> {
    frame: &'a Frame,
    scale: &'a Scale,
    palette: &'a Palette,
    metrics: &'a dyn Metrics,
    pages: Vec<Page>,
    page: Page,
    y: f32,
}

impl Engine<'_> {
    fn measure(&self) -> f32 {
        self.frame.measure()
    }

    fn bottom(&self) -> f32 {
        self.frame.height - self.frame.margin
    }

    fn room(&self) -> f32 {
        self.bottom() - self.y
    }

    /// The page's top after a margin.
    fn top(&self) -> f32 {
        self.frame.margin
    }

    fn at_top(&self) -> bool {
        (self.y - self.top()).abs() < 0.01
    }

    fn next_page(&mut self) {
        self.pages.push(std::mem::take(&mut self.page));
        self.y = self.top();
    }

    /// Close the document. A page a trailing break left empty is dropped: a blank last page
    /// is not part of the document, it is the absence of one.
    fn finish(&mut self) {
        let page = &self.page;
        let blank = page.runs.is_empty()
            && page.rules.is_empty()
            && page.fills.is_empty()
            && page.pictures.is_empty()
            && page.headings.is_empty();
        if !blank || self.pages.is_empty() {
            self.pages.push(std::mem::take(&mut self.page));
        }
    }

    /// Make room, or start a page.
    fn require(&mut self, height: f32) {
        if !self.at_top() && height > self.room() {
            self.next_page();
        }
    }

    fn blocks(&mut self, blocks: &[Block], indent: f32) {
        for block in blocks {
            self.block(block, indent);
        }
    }

    fn block(&mut self, block: &Block, indent: f32) {
        match block {
            Block::Paragraph(spans) => {
                self.paragraph(spans, indent, self.palette.ink);
                self.y += self.scale.paragraph;
            }
            Block::Heading { level, number, spans } => self.heading(*level, number.as_deref(), spans, indent),
            Block::List {
                ordered,
                start,
                items,
            } => self.list(*ordered, *start, items, indent),
            Block::Quote(blocks) => self.quote(blocks, indent),
            Block::Code { text, .. } => self.code(text, indent),
            Block::Table { head, rows, align } => self.table(head, rows, align, indent),
            Block::Rule => self.rule(indent),
            Block::Image {
                src,
                alt,
                width_px,
                height_px,
            } => self.picture(src, alt, *width_px, *height_px, indent),
            Block::PageBreak => {
                if !self.at_top() {
                    self.next_page();
                }
            }
            Block::Footnote { label, blocks } => self.footnote(label, blocks, indent),
            Block::Html(html) => {
                let spans = vec![Inline::Text {
                    text: html.clone(),
                    style: Style::default(),
                }];
                self.paragraph(&spans, indent, self.palette.muted);
                self.y += self.scale.paragraph;
            }
            Block::Contents { rows } => self.contents(rows, indent),
            Block::Cover {
                title,
                subtitle,
                author,
                date,
            } => self.cover(title, subtitle.as_deref(), author.as_deref(), date.as_deref()),
            Block::Title {
                title,
                subtitle,
                author,
                date,
            } => self.title_block(title, subtitle.as_deref(), author.as_deref(), date.as_deref()),
        }
    }

    /// A paragraph, split across pages with no widow and no orphan.
    fn paragraph(&mut self, spans: &[Inline], indent: f32, colour: Colour) {
        let measure = self.measure() - indent;
        let lines = super::break_paragraph(
            spans,
            &Paragraph {
                size: self.scale.body,
                leading: self.scale.leading,
                measure,
                align: self.scale.align,
            },
            self.metrics,
        );
        self.lines(&lines, indent, colour);
    }

    /// Place lines, keeping at least two of a split paragraph on each page.
    fn lines(&mut self, lines: &[Line], indent: f32, colour: Colour) {
        let leading = self.scale.leading;
        let mut index = 0_usize;
        while index < lines.len() {
            let mut fits = (self.room() / leading).floor().max(0.0) as usize;
            if fits == 0 && !self.at_top() {
                self.next_page();
                fits = (self.room() / leading).floor().max(0.0) as usize;
            }
            let left = lines.len() - index;
            if left <= fits {
                for line in &lines[index..] {
                    self.line(line, indent, colour, self.y + leading);
                    self.y += leading;
                }
                return;
            }
            // A split costs a line to the widow rule: never leave one line alone.
            let mut take = fits;
            if left.saturating_sub(take) == 1 && take > 1 {
                take -= 1;
            }
            if take < 2 && !self.at_top() {
                self.next_page();
                continue;
            }
            if take == 0 {
                // The leading is taller than the page: place one line so the loop ends.
                take = 1;
            }
            for line in &lines[index..index + take] {
                self.line(line, indent, colour, self.y + leading);
                self.y += leading;
            }
            index += take;
            if index < lines.len() {
                self.next_page();
            }
        }
    }

    /// One line: its words, and a link rectangle wherever a link's words are.
    fn line(&mut self, line: &Line, indent: f32, colour: Colour, baseline: f32) {
        let mut rects: Vec<(f32, f32, String)> = Vec::new();
        let mut open: Option<(f32, f32, String)> = None;
        for word in &line.words {
            let x = self.frame.margin + indent + word.x;
            self.page.runs.push(Placed {
                face: word.face,
                size: self.scale.body,
                x,
                y: baseline,
                text: word.text.clone(),
                colour: if word.link.is_some() {
                    self.palette.link
                } else if word.style.code {
                    self.palette.ink
                } else {
                    colour
                },
            });
            match &word.link {
                Some(url) => {
                    let same = matches!(&open, Some((_, _, current)) if current == url);
                    if same {
                        if let Some((_, to, _)) = open.as_mut() {
                            *to = x + word.width;
                        }
                    } else {
                        if let Some(done) = open.take() {
                            rects.push(done);
                        }
                        open = Some((x, x + word.width, url.clone()));
                    }
                }
                None => {
                    if let Some(done) = open.take() {
                        rects.push(done);
                    }
                }
            }
        }
        if let Some(done) = open.take() {
            rects.push(done);
        }
        for (from, to, url) in rects {
            self.page.links.push(Link {
                rect: Rect {
                    x: from,
                    y: baseline - self.scale.body,
                    width: to - from,
                    height: self.scale.body * 1.25,
                },
                url,
            });
        }
    }
    /// A heading, kept with the first lines of what follows.
    fn heading(&mut self, level: u8, number: Option<&str>, spans: &[Inline], indent: f32) {
        let size = match level {
            1 => self.scale.h1,
            2 => self.scale.h2,
            _ => self.scale.h3,
        };
        let before = self.scale.heading_before;
        let after = self.scale.heading_after;
        let height = size * 1.22;
        // A section heading starts a page, but never two in a row at the top of one.
        if level == 1 && self.scale.section_break && !self.at_top() {
            self.next_page();
        }
        self.y += before;
        // The heading and two lines of the prose it introduces are one unit: a heading at
        // the foot of a page is a heading about nothing.
        self.require(height + after + 2.0 * self.scale.leading);
        let baseline = self.y + height * 0.8;
        let measure = self.measure() - indent;
        let mut x = self.frame.margin + indent;
        if let Some(number) = number
            && !number.is_empty()
        {
            let width = self.metrics.advance(Face::Regular, size, number);
            let text = format!("{number} ");
            self.page.runs.push(Placed {
                face: Face::Regular,
                size,
                x,
                y: baseline,
                text: text.clone(),
                colour: self.palette.accent,
            });
            x += width + self.metrics.advance(Face::Regular, size, " ");
        }
        let lines = super::break_paragraph(
            spans,
            &Paragraph {
                size,
                leading: size * 1.22,
                measure: (measure - (x - self.frame.margin - indent)).max(1.0),
                align: TextAlign::Left,
            },
            self.metrics,
        );
        for line in &lines {
            for word in &line.words {
                self.page.runs.push(Placed {
                    face: Face::Semibold,
                    size,
                    x: x + word.x,
                    y: baseline,
                    text: word.text.clone(),
                    colour: self.palette.ink,
                });
            }
        }
        self.page.headings.push(HeadingMark {
            level,
            page: self.pages.len(),
            title: text_of(spans),
        });
        self.y = baseline + size * 0.22 + after;
    }

    fn list(&mut self, ordered: bool, start: u64, items: &[Item], indent: f32) {
        let marker_indent = 18.0;
        for (index, item) in items.iter().enumerate() {
            let marker = if let Some(checked) = item.task {
                if checked { "☑" } else { "☐" }.to_owned()
            } else if ordered {
                format!("{}.", start + index as u64)
            } else {
                "•".to_owned()
            };
            // The marker shares the item's first line, so the room for that line has to be
            // taken before the marker is drawn: a marker alone at the bottom of a page is a
            // bullet with nothing after it. Two lines, because the widow rule will move a
            // paragraph that has only one line of room rather than orphan it.
            self.require(self.scale.leading * 2.0);
            let baseline = self.y + self.scale.leading;
            self.page.runs.push(Placed {
                face: Face::Regular,
                size: self.scale.body,
                x: self.frame.margin + indent,
                y: baseline,
                text: marker,
                colour: self.palette.accent,
            });
            let before = self.y;
            self.blocks(&item.blocks, indent + marker_indent);
            if (self.y - before).abs() < 0.01 {
                self.y += self.scale.leading;
            } else {
                self.y += self.scale.item_gap;
            }
        }
        self.y += self.scale.paragraph * 0.5;
    }

    fn quote(&mut self, blocks: &[Block], indent: f32) {
        let inner = indent + 12.0;
        let rule_x = self.frame.margin + indent;
        let start = self.y;
        self.blocks(blocks, inner);
        let height = self.y - start;
        // The rule is drawn after the content, because a quote can cross a page; only the
        // part on this page is ruled.
        if height > 0.0 {
            let opened = Rect {
                x: rule_x,
                y: start,
                width: 2.0,
                height,
            };
            self.page.fills.push(Fill {
                rect: opened,
                colour: self.palette.accent,
            });
        }
        self.y += self.scale.paragraph * 0.6;
    }

    fn code(&mut self, text: &str, indent: f32) {
        let size = self.scale.mono;
        let leading = size * 1.45;
        let padding = 8.0;
        let lines: Vec<&str> = text.lines().collect();
        let mut index = 0;
        while index < lines.len() {
            let mut fits = ((self.room() - padding * 2.0) / leading).floor().max(0.0) as usize;
            if fits == 0 && !self.at_top() {
                self.next_page();
                fits = ((self.room() - padding * 2.0) / leading).floor().max(0.0) as usize;
            }
            fits = fits.max(1);
            let take = (lines.len() - index).min(fits);
            let height = take as f32 * leading + padding * 2.0;
            let top = self.y;
            self.page.fills.push(Fill {
                rect: Rect {
                    x: self.frame.margin + indent,
                    y: top,
                    width: self.measure() - indent,
                    height,
                },
                colour: self.palette.code,
            });
            let mut baseline = top + padding + leading * 0.8;
            for line in &lines[index..index + take] {
                if !line.is_empty() {
                    self.page.runs.push(Placed {
                        face: Face::Mono,
                        size,
                        x: self.frame.margin + indent + padding,
                        y: baseline,
                        text: (*line).to_owned(),
                        colour: self.palette.ink,
                    });
                }
                baseline += leading;
            }
            self.y = top + height;
            index += take;
            if index < lines.len() {
                self.next_page();
            }
        }
        self.y += self.scale.paragraph * 0.7;
    }

    fn table(&mut self, head: &[Vec<Inline>], rows: &[Vec<Vec<Inline>>], align: &[Align], indent: f32) {
        let columns = head.len().max(rows.first().map_or(1, Vec::len)).max(1);
        let width = (self.measure() - indent) / columns as f32;
        let padding = 5.0;
        let cell = Paragraph {
            size: self.scale.body,
            leading: self.scale.body * 1.35,
            measure: (width - padding * 2.0).max(1.0),
            align: TextAlign::Left,
        };
        // The header is laid once and repeated on every page the table crosses.
        let head_lines: Vec<Vec<Line>> = (0..columns)
            .map(|column| {
                let spans = head.get(column).map_or(&[][..], Vec::as_slice);
                super::break_paragraph(spans, &cell, self.metrics)
            })
            .collect();
        let head_height =
            head_lines.iter().map(Vec::len).max().unwrap_or(1) as f32 * cell.leading + padding * 2.0;
        self.require(head_height + cell.leading * 2.0);
        self.table_head(&head_lines, indent, width, padding, head_height, cell.leading);
        for row in rows {
            let cells: Vec<Vec<Line>> = (0..columns)
                .map(|column| {
                    let spans = row.get(column).map_or(&[][..], Vec::as_slice);
                    super::break_paragraph(spans, &cell, self.metrics)
                })
                .collect();
            let height = cells.iter().map(Vec::len).max().unwrap_or(1) as f32 * cell.leading + padding * 2.0;
            if height > self.room() && !self.at_top() {
                self.next_page();
                self.table_head(&head_lines, indent, width, padding, head_height, cell.leading);
            }
            let top = self.y;
            for (column, lines) in cells.iter().enumerate() {
                let x = self.frame.margin + indent + column as f32 * width + padding;
                let align = align.get(column).copied().unwrap_or_default();
                let mut baseline = top + padding + cell.leading * 0.8;
                for line in lines {
                    let mut offset = 0.0;
                    if align == Align::Right {
                        offset = cell.measure - line.width;
                    } else if align == Align::Center {
                        offset = (cell.measure - line.width) / 2.0;
                    }
                    for word in &line.words {
                        self.page.runs.push(Placed {
                            face: word.face,
                            size: cell.size,
                            x: x + offset + word.x,
                            y: baseline,
                            text: word.text.clone(),
                            colour: self.palette.ink,
                        });
                    }
                    baseline += cell.leading;
                }
            }
            self.y = top + height;
            self.page.rules.push(Hairline {
                from: self.frame.margin + indent,
                to: self.frame.margin + indent + width * columns as f32,
                y: self.y,
                thickness: 0.5,
                colour: self.palette.rule,
            });
            self.y += 0.5;
        }
        self.y += self.scale.paragraph;
    }

    fn table_head(
        &mut self,
        head: &[Vec<Line>],
        indent: f32,
        width: f32,
        padding: f32,
        height: f32,
        leading: f32,
    ) {
        let top = self.y;
        self.page.fills.push(Fill {
            rect: Rect {
                x: self.frame.margin + indent,
                y: top,
                width: width * head.len() as f32,
                height,
            },
            colour: self.palette.header,
        });
        for (column, lines) in head.iter().enumerate() {
            let x = self.frame.margin + indent + column as f32 * width + padding;
            let mut baseline = top + padding + leading * 0.8;
            for line in lines {
                for word in &line.words {
                    self.page.runs.push(Placed {
                        face: Face::Semibold,
                        size: self.scale.body,
                        x: x + word.x,
                        y: baseline,
                        text: word.text.clone(),
                        colour: self.palette.ink,
                    });
                }
                baseline += leading;
            }
        }
        self.y = top + height;
    }

    /// The cover: a title block at the top, the author and the date at the foot, and a
    /// hairline between them. It always starts a page.
    fn cover(&mut self, title: &str, subtitle: Option<&str>, author: Option<&str>, date: Option<&str>) {
        if !self.at_top() {
            self.next_page();
        }
        let measure = self.measure();
        let title_size = self.scale.h1 * 1.35;
        let mut y = self.top() + self.scale.leading * 6.0;
        let lines = super::break_paragraph(
            &[Inline::Text {
                text: title.to_owned(),
                style: Style {
                    strong: true,
                    ..Style::default()
                },
            }],
            &Paragraph {
                size: title_size,
                leading: title_size * 1.15,
                measure,
                align: TextAlign::Left,
            },
            self.metrics,
        );
        for line in &lines {
            for word in &line.words {
                self.page.runs.push(Placed {
                    face: Face::Semibold,
                    size: title_size,
                    x: self.frame.margin + word.x,
                    y,
                    text: word.text.clone(),
                    colour: self.palette.ink,
                });
            }
            y += title_size * 1.15;
        }
        if let Some(subtitle) = subtitle {
            y += self.scale.leading * 0.6;
            let lines = super::break_paragraph(
                &[Inline::Text {
                    text: subtitle.to_owned(),
                    style: Style::default(),
                }],
                &Paragraph {
                    size: self.scale.h2,
                    leading: self.scale.h2 * 1.2,
                    measure,
                    align: TextAlign::Left,
                },
                self.metrics,
            );
            for line in &lines {
                for word in &line.words {
                    self.page.runs.push(Placed {
                        face: Face::Regular,
                        size: self.scale.h2,
                        x: self.frame.margin + word.x,
                        y,
                        text: word.text.clone(),
                        colour: self.palette.muted,
                    });
                }
                y += self.scale.h2 * 1.2;
            }
        }
        let foot = self.bottom() - self.scale.leading * 3.0;
        let mut foot_y = foot;
        for entry in [author, date].into_iter().flatten() {
            let lines = super::break_paragraph(
                &[Inline::Text {
                    text: entry.to_owned(),
                    style: Style::default(),
                }],
                &Paragraph {
                    size: self.scale.body,
                    leading: self.scale.leading,
                    measure,
                    align: TextAlign::Left,
                },
                self.metrics,
            );
            for line in &lines {
                for word in &line.words {
                    self.page.runs.push(Placed {
                        face: Face::Regular,
                        size: self.scale.body,
                        x: self.frame.margin + word.x,
                        y: foot_y,
                        text: word.text.clone(),
                        colour: self.palette.muted,
                    });
                }
                foot_y += self.scale.leading;
            }
        }
        self.page.rules.push(Hairline {
            from: self.frame.margin,
            to: self.frame.margin + measure,
            y: self.bottom() - self.scale.leading * 4.0,
            thickness: 0.6,
            colour: self.palette.rule,
        });
        self.next_page();
    }

    /// The reading template's title block: the front matter above the first page's prose.
    ///
    /// Unlike the cover it takes no page of its own and leaves no band: the date, the title,
    /// the subtitle and the author, a hairline, and the text that follows on the same page.
    fn title_block(&mut self, title: &str, subtitle: Option<&str>, author: Option<&str>, date: Option<&str>) {
        if !self.at_top() {
            self.next_page();
        }
        let measure = self.measure();
        let mut y = self.y;
        if let Some(date) = date.map(str::trim).filter(|value| !value.is_empty()) {
            y = self.place_text(
                y,
                &date.to_uppercase(),
                Face::Regular,
                self.scale.eyebrow,
                self.scale.eyebrow * 1.25,
                self.palette.accent,
                measure,
            );
            y += 9.0;
        }
        y = self.place_text(
            y,
            title,
            Face::Semibold,
            self.scale.title,
            self.scale.title * 1.1,
            self.palette.ink,
            measure,
        );
        y += 5.0;
        if let Some(subtitle) = subtitle.map(str::trim).filter(|value| !value.is_empty()) {
            y = self.place_text(
                y,
                subtitle,
                Face::Regular,
                self.scale.subtitle,
                self.scale.subtitle * 1.2,
                self.palette.muted,
                measure,
            );
            y += 7.0;
        }
        if let Some(author) = author.map(str::trim).filter(|value| !value.is_empty()) {
            y = self.place_text(
                y,
                author,
                Face::Regular,
                self.scale.byline,
                self.scale.byline * 1.2,
                self.palette.muted,
                measure,
            );
        }
        self.y = y + 13.0;
        self.page.rules.push(Hairline {
            from: self.frame.margin,
            to: self.frame.margin + measure,
            y: self.y,
            thickness: 0.8,
            colour: self.palette.rule,
        });
        self.y += 0.8 + 24.0;
    }

    /// Place one styled block of text from `top`, and return the y it ends at.
    fn place_text(
        &mut self,
        top: f32,
        text: &str,
        face: Face,
        size: f32,
        leading: f32,
        colour: Colour,
        measure: f32,
    ) -> f32 {
        let spans = [Inline::Text {
            text: text.to_owned(),
            style: Style {
                strong: face == Face::Semibold,
                ..Style::default()
            },
        }];
        let lines = super::break_paragraph(
            &spans,
            &Paragraph {
                size,
                leading,
                measure,
                align: TextAlign::Left,
            },
            self.metrics,
        );
        let mut y = top;
        for line in &lines {
            y += leading;
            for word in &line.words {
                self.page.runs.push(Placed {
                    face,
                    size,
                    x: self.frame.margin + word.x,
                    y,
                    text: word.text.clone(),
                    colour,
                });
            }
        }
        y
    }

    /// The contents page: one row per heading, the number flush right.
    fn contents(&mut self, rows: &[(String, Option<usize>)], indent: f32) {
        let size = self.scale.body;
        let row = size * 1.75;
        let measure = self.measure() - indent;
        let title = "Contents";
        let title_size = self.scale.h1;
        self.require(title_size * 1.4 + row);
        self.page.runs.push(Placed {
            face: Face::Semibold,
            size: title_size,
            x: self.frame.margin + indent,
            y: self.y + title_size,
            text: title.to_owned(),
            colour: self.palette.ink,
        });
        self.y += title_size * 1.4 + row * 0.5;
        for (text, number) in rows {
            self.require(row + 0.5);
            let baseline = self.y + row * 0.72;
            let number = number.map(|number| number.to_string());
            let number_width = number
                .as_deref()
                .map_or(0.0, |number| self.metrics.advance(Face::Regular, size, number));
            let room = (measure - number_width - 18.0).max(20.0);
            let text = self.fit(text, Face::Regular, size, room);
            self.page.runs.push(Placed {
                face: Face::Regular,
                size,
                x: self.frame.margin + indent,
                y: baseline,
                text,
                colour: self.palette.ink,
            });
            if let Some(number) = number {
                let x = self.frame.margin + indent + measure - number_width;
                self.page.runs.push(Placed {
                    face: Face::Regular,
                    size,
                    x,
                    y: baseline,
                    text: number,
                    colour: self.palette.muted,
                });
            }
            self.y += row;
            self.page.rules.push(Hairline {
                from: self.frame.margin + indent,
                to: self.frame.margin + indent + measure,
                y: self.y,
                thickness: 0.5,
                colour: self.palette.rule,
            });
            self.y += 0.5;
        }
        self.y += self.scale.paragraph;
    }

    /// Cut a string until it fits a width, ending it with an ellipsis when it did not.
    fn fit(&self, text: &str, face: Face, size: f32, width: f32) -> String {
        if self.metrics.advance(face, size, text) <= width {
            return text.to_owned();
        }
        let mut characters: Vec<char> = text.chars().collect();
        while !characters.is_empty() {
            characters.pop();
            let mut candidate: String = characters.iter().collect();
            candidate.push('…');
            if self.metrics.advance(face, size, &candidate) <= width {
                return candidate;
            }
        }
        "…".to_owned()
    }
    fn rule(&mut self, indent: f32) {
        self.y += self.scale.paragraph;
        self.require(0.5 + self.scale.leading);
        self.page.rules.push(Hairline {
            from: self.frame.margin + indent,
            to: self.frame.margin + self.measure() - indent,
            y: self.y,
            thickness: 0.5,
            colour: self.palette.rule,
        });
        self.y += 0.5 + self.scale.leading;
    }

    fn picture(&mut self, src: &str, alt: &str, width_px: u32, height_px: u32, indent: f32) {
        let width = self.measure() - indent;
        let height = if width_px == 0 || height_px == 0 {
            width * 0.4
        } else {
            width * height_px as f32 / width_px as f32
        };
        self.require(height + 2.0 * self.scale.leading);
        self.page.pictures.push(Picture {
            rect: Rect {
                x: self.frame.margin + indent,
                y: self.y,
                width,
                height,
            },
            src: src.to_owned(),
        });
        self.y += height + 4.0;
        if !alt.is_empty() {
            let spans = vec![Inline::Text {
                text: alt.to_owned(),
                style: Style::default(),
            }];
            let lines = super::break_paragraph(
                &spans,
                &Paragraph {
                    size: self.scale.body * 0.8,
                    leading: self.scale.body * 1.2,
                    measure: width,
                    align: TextAlign::Left,
                },
                self.metrics,
            );
            for line in &lines {
                for word in &line.words {
                    self.page.runs.push(Placed {
                        face: Face::Regular,
                        size: self.scale.body * 0.8,
                        x: self.frame.margin + indent + word.x,
                        y: self.y + word.width.min(self.scale.body),
                        text: word.text.clone(),
                        colour: self.palette.muted,
                    });
                }
                self.y += self.scale.body * 1.2;
            }
        }
        self.y += self.scale.paragraph;
    }

    fn footnote(&mut self, label: &str, blocks: &[Block], indent: f32) {
        let baseline = self.y + self.scale.leading;
        self.page.runs.push(Placed {
            face: Face::Regular,
            size: self.scale.body * 0.85,
            x: self.frame.margin + indent,
            y: baseline,
            text: format!("[{label}]"),
            colour: self.palette.accent,
        });
        self.blocks(blocks, indent + 22.0);
        self.y += self.scale.paragraph * 0.5;
    }
}

/// The words of some spans, without their styling.
fn text_of(spans: &[Inline]) -> String {
    let mut out = String::new();
    for span in spans {
        match span {
            Inline::Text { text, .. } => out.push_str(text),
            Inline::Link { spans, .. } => out.push_str(&text_of(spans)),
            Inline::Note(label) => {
                out.push('[');
                out.push_str(label);
                out.push(']');
            }
            Inline::Image { alt, .. } => out.push_str(alt),
            Inline::Break => out.push(' '),
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Block, Inline, Item, Style};

    /// Five points a character at ten points, and a leading of twelve.
    struct Mock;

    impl Metrics for Mock {
        fn advance(&self, _face: Face, size: f32, text: &str) -> f32 {
            text.chars().count() as f32 * size * 0.5
        }

        fn ascent(&self, _face: Face, size: f32) -> f32 {
            size * 0.8
        }

        fn descent(&self, _face: Face, size: f32) -> f32 {
            -size * 0.2
        }

        fn line_gap(&self, _face: Face, _size: f32) -> f32 {
            0.0
        }
    }

    fn frame() -> Frame {
        // A small page makes pagination easy to see: 100 x 100, margin 10, so the content
        // is 80 x 80 and a 12 pt leading gives six lines a page.
        Frame {
            width: 100.0,
            height: 100.0,
            margin: 10.0,
        }
    }

    fn scale() -> Scale {
        Scale {
            body: 10.0,
            leading: 12.0,
            h1: 16.0,
            h2: 13.0,
            h3: 11.0,
            mono: 9.0,
            title: 24.0,
            subtitle: 12.0,
            byline: 8.5,
            eyebrow: 7.5,
            paragraph: 6.0,
            item_gap: 3.0,
            heading_before: 6.0,
            heading_after: 4.0,
            align: TextAlign::Left,
            section_break: false,
        }
    }

    fn paragraph(words: &str) -> Block {
        Block::Paragraph(vec![Inline::Text {
            text: words.to_owned(),
            style: Style::default(),
        }])
    }

    fn heading(level: u8, text: &str) -> Block {
        Block::Heading {
            level,
            number: None,
            spans: vec![Inline::Text {
                text: text.to_owned(),
                style: Style::default(),
            }],
        }
    }

    fn laid(blocks: &[Block]) -> Layout {
        layout(blocks, &frame(), &scale(), &Palette::default(), &Mock)
    }

    #[test]
    fn the_contents_takes_exactly_the_pages_it_needs() {
        // The title takes 22.4 pt and half a row; a row is 17.5 pt on an 80 pt page. Two
        // rows fit after the title, then four a page: 2 + 4 + 4 + 2, so four pages.
        let rows: Vec<(String, Option<usize>)> = (0..12)
            .map(|index| (format!("Secção {index}"), Some(index + 1)))
            .collect();
        let pages = laid(&[Block::Contents { rows }]).pages;
        assert_eq!(pages.len(), 4, "the contents took {} pages", pages.len());
        let titles: Vec<String> = pages
            .iter()
            .flat_map(|page| page.runs.iter())
            .filter(|run| run.text.starts_with("Secção"))
            .map(|run| run.text.clone())
            .collect();
        assert_eq!(titles.len(), 12, "{titles:?}");
        let numbers: Vec<&str> = pages[3]
            .runs
            .iter()
            .map(|run| run.text.as_str())
            .filter(|text| !text.is_empty() && text.chars().all(|character| character.is_ascii_digit()))
            .collect();
        assert_eq!(numbers, ["11", "12"]);
    }

    #[test]
    fn a_heading_with_one_line_left_moves_to_the_next_page() {
        // Four lines fill the page down to the last 12 pt, where the heading would sit
        // with a single line under it.
        let filler = "aaaaa ".repeat(12);
        let pages = laid(&[
            paragraph(filler.trim()),
            heading(2, "Secção"),
            paragraph("uma linha"),
        ])
        .pages;
        assert!(
            !pages[0].headings.iter().any(|mark| mark.level == 2),
            "the heading stayed"
        );
        assert!(
            pages.last().is_some_and(|page| !page.headings.is_empty()),
            "the heading vanished"
        );
    }
    #[test]
    fn a_list_marker_never_stays_behind_alone() {
        // Five lines of filler leave 20 pt, less than the two lines a three-line item needs:
        // the marker and the item's first lines have to move together.
        let filler = "aaaaa ".repeat(10);
        let item = Item {
            task: None,
            blocks: vec![paragraph("aaaaa aaaaa aaaaa aaaaa aaaaa aaaaa")],
        };
        let pages = laid(&[
            paragraph(filler.trim()),
            Block::List {
                ordered: true,
                start: 1,
                items: vec![item],
            },
        ])
        .pages;
        let markers: Vec<usize> = pages
            .iter()
            .enumerate()
            .filter(|(_, page)| page.runs.iter().any(|run| run.text == "1."))
            .map(|(index, _)| index)
            .collect();
        assert_eq!(markers, [1], "the marker is on the page its item starts on");
        assert!(
            pages[1].runs.iter().any(|run| run.text == "aaaaa"),
            "the item's first line is on the same page as its marker"
        );
    }

    #[test]
    fn the_title_block_sets_the_front_matter_above_the_prose() {
        // A page tall enough for the block and a line of prose: the block is not a cover and
        // must not push the text to a page of its own.
        let tall = Frame {
            width: 200.0,
            height: 400.0,
            margin: 10.0,
        };
        let pages = layout(
            &[
                Block::Title {
                    title: "Um título".to_owned(),
                    subtitle: Some("um subtítulo".to_owned()),
                    author: Some("Ana".to_owned()),
                    date: Some("2026".to_owned()),
                },
                paragraph("o texto"),
            ],
            &tall,
            &scale(),
            &Palette::default(),
            &Mock,
        )
        .pages;
        assert_eq!(pages.len(), 1, "the title block takes no page of its own");
        let texts: Vec<&str> = pages[0].runs.iter().map(|run| run.text.as_str()).collect();
        assert!(texts.contains(&"Um"), "{texts:?}");
        assert!(texts.contains(&"título"), "{texts:?}");
        assert!(texts.contains(&"subtítulo"), "{texts:?}");
        assert!(texts.contains(&"Ana"), "{texts:?}");
        assert!(
            texts.contains(&"2026"),
            "the date is set above the title: {texts:?}"
        );
        let rule = pages[0]
            .rules
            .iter()
            .find(|rule| (rule.thickness - 0.8).abs() < 0.01);
        assert!(rule.is_some(), "the title block is ruled off from the prose");
        let prose = pages[0].runs.iter().find(|run| run.text == "o").map(|run| run.y);
        assert!(
            prose.is_some_and(|y| y > rule.map_or(0.0, |rule| rule.y)),
            "the prose starts below the rule"
        );
    }

    #[test]
    fn a_markdown_document_lays_out_end_to_end() {
        let markdown = "# Um\n\nUm parágrafo com **forte** e um [link](https://example.com).\n\n\
                        - um\n- dois\n\n> uma citação\n\n```rust\nlet x = 1;\n```\n\n\
                        ## Dois\n\nMais texto, com ação e coração.\n";
        let document = crate::model::from_markdown(markdown, &std::collections::BTreeMap::new())
            .expect("the document parses");
        let laid = laid(&document.blocks);
        assert!(!laid.is_empty(), "no page");
        for (index, page) in laid.pages.iter().enumerate() {
            assert!(!page.runs.is_empty(), "page {index} is blank");
        }
        assert_eq!(laid.heading_pages().len(), 2, "a heading lost its page");
    }
    #[test]
    fn the_cover_sets_the_title_and_the_author_and_starts_a_page() {
        let pages = laid(&[
            paragraph("antes"),
            Block::Cover {
                title: "Um livro".to_owned(),
                subtitle: Some("com subtítulo".to_owned()),
                author: Some("vecnode".to_owned()),
                date: Some("2026".to_owned()),
            },
            paragraph("depois"),
        ])
        .pages;
        assert_eq!(pages.len(), 3, "{} pages", pages.len());
        let words: Vec<&str> = pages[1].runs.iter().map(|run| run.text.as_str()).collect();
        assert!(words.contains(&"Um"), "{words:?}");
        assert!(words.contains(&"vecnode"), "{words:?}");
        assert!(words.contains(&"2026"), "{words:?}");
    }

    #[test]
    fn the_furniture_numbers_the_pages_it_is_given() {
        let mut document = laid(&[paragraph("um"), Block::PageBreak, paragraph("dois")]);
        furnish(
            &mut document,
            &frame(),
            &scale(),
            &Palette::default(),
            &Mock,
            &Furniture {
                first: 0,
                restarts: false,
                header: None,
                numbers: true,
                total: false,
            },
        );
        let numbers: Vec<&str> = document
            .pages
            .iter()
            .map(|page| page.runs.last().map_or("", |run| run.text.as_str()))
            .collect();
        assert_eq!(numbers, ["1", "2"]);
    }

    #[test]
    fn the_furniture_can_name_the_total_and_rule_a_header() {
        let mut document = laid(&[
            heading(1, "Introdução"),
            paragraph("um"),
            Block::PageBreak,
            paragraph("dois"),
        ]);
        furnish(
            &mut document,
            &frame(),
            &scale(),
            &Palette::default(),
            &Mock,
            &Furniture {
                first: 0,
                restarts: false,
                header: Some("Relatório"),
                numbers: true,
                total: true,
            },
        );
        for page in &document.pages {
            let text: Vec<&str> = page.runs.iter().map(|run| run.text.as_str()).collect();
            assert!(text.contains(&"Relatório"), "{text:?}");
            assert!(
                page.rules.iter().any(|rule| rule.y < frame().margin),
                "the header draws a rule inside the top margin"
            );
        }
        let numbers: Vec<&str> = document
            .pages
            .iter()
            .map(|page| page.runs.last().map_or("", |run| run.text.as_str()))
            .collect();
        assert_eq!(numbers, ["1 of 2", "2 of 2"]);
        // The section on the second page is still the one the first page opened.
        let second: Vec<&str> = document.pages[1]
            .runs
            .iter()
            .map(|run| run.text.as_str())
            .collect();
        assert!(second.contains(&"Introdução"), "{second:?}");
    }

    #[test]
    fn the_contents_rows_are_the_headings_with_their_pages() {
        let document = laid(&[
            heading(1, "Um"),
            paragraph("texto"),
            Block::PageBreak,
            heading(2, "Dois"),
        ]);
        let rows = document.contents(6);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], ("Um".to_owned(), 1));
        assert_eq!(rows[1], ("Dois".to_owned(), 2));
    }
    #[test]
    fn a_long_paragraph_crosses_pages() {
        // Twenty words of five characters: 25 pt each, so three a line at 80 pt, and the
        // paragraph is seven lines: more than one page.
        let text = "aaaaa ".repeat(20);
        let pages = laid(&[paragraph(text.trim())]).pages;
        assert!(pages.len() >= 2, "{} page(s)", pages.len());
        assert!(!pages[0].runs.is_empty());
    }

    #[test]
    fn a_heading_is_never_left_alone_at_the_foot_of_a_page() {
        // Five lines fill the page, then the heading would have one line under it.
        let filler = "aaaaa ".repeat(15);
        let pages = laid(&[
            paragraph(filler.trim()),
            heading(2, "Secção"),
            paragraph("uma linha"),
        ])
        .pages;
        let last = pages.last().expect("a page");
        assert!(
            last.headings.is_empty() || last.runs.len() > 2,
            "the heading was stranded: {:?}",
            last.headings
        );
    }

    #[test]
    fn a_split_paragraph_leaves_two_lines_on_each_side() {
        let text = "aaaaa ".repeat(20);
        let pages = laid(&[paragraph(text.trim())]).pages;
        let first_lines = pages[0].runs.len();
        let second_lines = pages.get(1).map_or(0, |page| page.runs.len());
        assert!(
            first_lines >= 2 && second_lines >= 2,
            "{first_lines} / {second_lines}"
        );
    }

    #[test]
    fn a_code_block_is_a_filled_rectangle_and_monospace_lines() {
        let pages = laid(&[Block::Code {
            text: "let a = 1;\nlet b = 2;".to_owned(),
            language: None,
        }])
        .pages;
        assert_eq!(pages[0].fills.len(), 1);
        assert!(pages[0].runs.iter().all(|run| run.face == Face::Mono));
        assert_eq!(pages[0].runs.len(), 2);
    }

    #[test]
    fn an_ordered_list_prints_its_numbers() {
        let pages = laid(&[Block::List {
            ordered: true,
            start: 3,
            items: vec![
                Item {
                    task: None,
                    blocks: vec![paragraph("três")],
                },
                Item {
                    task: None,
                    blocks: vec![paragraph("quatro")],
                },
            ],
        }])
        .pages;
        let markers: Vec<&str> = pages[0]
            .runs
            .iter()
            .map(|run| run.text.as_str())
            .filter(|text| text.ends_with('.'))
            .collect();
        assert_eq!(markers, ["3.", "4."]);
    }

    #[test]
    fn a_table_repeats_its_header_on_the_next_page() {
        let head = vec![
            vec![Inline::Text {
                text: "Coluna".to_owned(),
                style: Style::default(),
            }],
            vec![Inline::Text {
                text: "Outra".to_owned(),
                style: Style::default(),
            }],
        ];
        let rows: Vec<Vec<Vec<Inline>>> = (0..12)
            .map(|index| {
                vec![
                    vec![Inline::Text {
                        text: format!("linha {index}"),
                        style: Style::default(),
                    }],
                    vec![Inline::Text {
                        text: "x".to_owned(),
                        style: Style::default(),
                    }],
                ]
            })
            .collect();
        let pages = laid(&[Block::Table {
            head,
            rows,
            align: vec![Align::Left, Align::Left],
        }])
        .pages;
        assert!(pages.len() >= 2, "the table did not cross a page");
        let header_on_second = pages[1]
            .runs
            .iter()
            .any(|run| run.text == "Coluna" && run.face == Face::Semibold);
        assert!(header_on_second, "the header was not repeated");
    }

    #[test]
    fn a_link_leaves_a_rectangle_on_the_line_it_sits_on() {
        let pages = laid(&[Block::Paragraph(vec![Inline::Link {
            url: "https://example.com".to_owned(),
            spans: vec![Inline::Text {
                text: "o sítio".to_owned(),
                style: Style::default(),
            }],
        }])])
        .pages;
        assert_eq!(pages[0].links.len(), 1);
        assert_eq!(pages[0].links[0].url, "https://example.com");
        assert!(pages[0].links[0].rect.width > 0.0);
    }

    #[test]
    fn an_image_is_scaled_to_the_measure() {
        let pages = laid(&[Block::Image {
            src: "figura.png".to_owned(),
            alt: String::new(),
            width_px: 200,
            height_px: 100,
        }])
        .pages;
        let picture = pages[0].pictures.first().expect("a picture");
        assert!((picture.rect.width - 80.0).abs() < 0.01, "{:?}", picture.rect);
        assert!((picture.rect.height - 40.0).abs() < 0.01, "{:?}", picture.rect);
    }

    #[test]
    fn a_rule_is_one_line_between_two_spaces() {
        let pages = laid(&[paragraph("antes"), Block::Rule, paragraph("depois")]).pages;
        assert_eq!(pages[0].rules.len(), 1);
    }

    #[test]
    fn a_trailing_page_break_does_not_add_a_blank_page() {
        let pages = laid(&[paragraph("um"), Block::PageBreak]).pages;
        assert_eq!(pages.len(), 1);
    }
    #[test]
    fn a_page_break_starts_a_new_page() {
        let pages = laid(&[paragraph("um"), Block::PageBreak, paragraph("dois")]).pages;
        assert_eq!(pages.len(), 2);
    }

    #[test]
    fn an_empty_document_is_one_blank_page() {
        let document = laid(&[]);
        assert_eq!(document.len(), 1);
        assert!(document.pages[0].runs.is_empty());
    }

    #[test]
    fn a_heading_records_the_page_it_starts_on() {
        let pages = laid(&[
            heading(1, "Um"),
            paragraph("texto"),
            Block::PageBreak,
            heading(1, "Dois"),
        ]);
        assert_eq!(pages.heading_pages(), vec![0, 1]);
    }
}
