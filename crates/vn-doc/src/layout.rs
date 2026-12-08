//! Line breaking: the words of a paragraph, placed on lines.
//!
//! Pure. The width of a word comes from a [`Metrics`] implementation the caller supplies, so
//! a geometry test is an assertion and not a font file, and the host is free to measure with
//! its own tables.
//!
//! Breaking is greedy: a word joins the line when it fits and starts the next one when it
//! does not. A justified line spreads what it has left across its gaps; the last line of a
//! paragraph is never justified, because a last line stretched to the measure is not a
//! justified line, it is a mistake. A centred or a flush-right paragraph moves whole lines
//! instead, and moves its last line like any other.
//!
//! A word wider than the measure is not broken. Hyphenation is a separate policy and arrives
//! with the block layout; until then such a word overflows, which is visible and fixable,
//! rather than being cut at a place the language would not cut it.

mod blocks;

pub use blocks::{
    Colour, Fill, Frame, Furniture, Hairline, HeadingMark, Layout, Link, Page, Palette, Picture, Placed,
    Rect, Scale, furnish, layout,
};

use super::TextAlign;
use super::model::{Inline, Style};

/// One of the three faces the window ships.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    /// Inter Regular, the body.
    Regular,
    /// Inter SemiBold, for strong runs and headings.
    Semibold,
    /// JetBrains Mono, for code.
    Mono,
}

impl Face {
    /// The face a run is drawn in.
    ///
    /// Emphasis has no face of its own: the bundle ships three weights and no italic, so an
    /// emphasised run keeps its family and the layout decides whether to slant it.
    #[must_use]
    pub fn of(style: Style) -> Self {
        if style.code {
            Self::Mono
        } else if style.strong {
            Self::Semibold
        } else {
            Self::Regular
        }
    }
}

/// What the layout needs to know about a face, and cannot know by itself.
pub trait Metrics {
    /// The width of a string at a size, in points.
    fn advance(&self, face: Face, size: f32, text: &str) -> f32;
    /// The distance above the baseline, in points.
    fn ascent(&self, face: Face, size: f32) -> f32;
    /// The distance below the baseline, in points (negative).
    fn descent(&self, face: Face, size: f32) -> f32;
    /// The space the face asks for between two lines, in points.
    fn line_gap(&self, face: Face, size: f32) -> f32;
}

/// The one paragraph setting the breaker needs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paragraph {
    /// The body size, in points.
    pub size: f32,
    /// Baseline to baseline, in points.
    pub leading: f32,
    /// The room a line has, in points.
    pub measure: f32,
    /// How the prose is set.
    pub align: TextAlign,
}

impl Default for Paragraph {
    fn default() -> Self {
        Self {
            size: 10.5,
            leading: 15.0,
            measure: 451.0,
            align: TextAlign::Justified,
        }
    }
}

/// One word, placed on a line.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    /// The word, without its space.
    pub text: String,
    /// The face it is drawn in.
    pub face: Face,
    /// The style it inherited, so the layout can colour it.
    pub style: Style,
    /// Where it starts, from the left edge of the measure.
    pub x: f32,
    /// How wide it is.
    pub width: f32,
    /// The address it links to, when it is inside a link.
    pub link: Option<String>,
    /// Whether a space separates it from the word before it. A punctuation run that
    /// follows a bold word has none, and must not be pushed to the next line alone.
    pub space_before: bool,
}

/// One line of a paragraph.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// The words, in order, already placed.
    pub words: Vec<Word>,
    /// How wide the line ended up: the measure when it was justified.
    pub width: f32,
}

impl Line {
    /// The line's words, joined by one space. For diagnostics and tests.
    #[must_use]
    pub fn text(&self) -> String {
        self.words
            .iter()
            .map(|word| word.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Break a paragraph into lines.
///
/// `spans` is the paragraph's inline content. An empty paragraph produces no line, and an
/// inline image contributes its alt text, because a line break has to measure something.
#[must_use]
pub fn break_paragraph(spans: &[Inline], paragraph: &Paragraph, metrics: &dyn Metrics) -> Vec<Line> {
    let pieces = pieces(spans, paragraph.size, metrics);
    let mut lines: Vec<Line> = Vec::new();
    let mut current: Vec<Word> = Vec::new();
    let mut right = 0.0_f32;
    for piece in pieces {
        match piece {
            Piece::Break => {
                lines.push(Line {
                    width: right,
                    words: std::mem::take(&mut current),
                });
                right = 0.0;
            }
            Piece::Word(word) => {
                let space = current.last().map_or(0.0, |previous| {
                    if word.space_before {
                        metrics.advance(previous.face, paragraph.size, " ")
                    } else {
                        0.0
                    }
                });
                // A break is only allowed where the source had a space: "forte," is one
                // thing even when the comma is its own run.
                if !current.is_empty() && word.space_before && right + space + word.width > paragraph.measure
                {
                    lines.push(Line {
                        width: right,
                        words: std::mem::take(&mut current),
                    });
                    right = 0.0;
                }
                let space = if current.is_empty() { 0.0 } else { space };
                let x = right + space;
                right = x + word.width;
                current.push(Word { x, ..word });
            }
        }
    }
    if !current.is_empty() {
        lines.push(Line {
            width: right,
            words: current,
        });
    }
    if paragraph.align != TextAlign::Left {
        align(&mut lines, paragraph.measure, paragraph.align);
    }
    lines
}

/// Set the lines the way the paragraph asked.
///
/// Justified spreads a full line's leftover across its gaps; centred and flush right move the
/// whole line by a fraction of it. The two are not the same operation: justifying changes the
/// spaces, and aligning changes the lines.
fn align(lines: &mut [Line], measure: f32, align: TextAlign) {
    let fraction = match align {
        TextAlign::Left => return,
        TextAlign::Justified => {
            justify(lines, measure);
            return;
        }
        TextAlign::Center => 0.5,
        TextAlign::Right => 1.0,
    };
    for line in lines {
        let leftover = measure - line.width;
        if !leftover.is_finite() || leftover <= 0.0 {
            continue;
        }
        let by = leftover * fraction;
        for word in &mut line.words {
            word.x += by;
        }
    }
}

/// Spread each full line's leftover room across its gaps; leave the last line alone.
fn justify(lines: &mut [Line], measure: f32) {
    let last = lines.len().saturating_sub(1);
    for (index, line) in lines.iter_mut().enumerate() {
        if index == last || line.words.len() < 2 {
            continue;
        }
        let leftover = measure - line.width;
        if !leftover.is_finite() || leftover <= 0.0 {
            continue;
        }
        let gaps = line.words.len() - 1;
        let extra = leftover / gaps as f32;
        for (position, word) in line.words.iter_mut().enumerate() {
            word.x += extra * position as f32;
        }
        line.width = measure;
    }
}

/// A word, or a break the source asked for.
enum Piece {
    Word(Word),
    Break,
}

/// Flatten inline content into the pieces a line is made of.
fn pieces(spans: &[Inline], size: f32, metrics: &dyn Metrics) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut space = false;
    flatten(spans, size, metrics, None, &mut out, &mut space);
    out
}

/// Walk the spans, carrying the link and whether a space is pending from the last word.
fn flatten(
    spans: &[Inline],
    size: f32,
    metrics: &dyn Metrics,
    link: Option<&str>,
    out: &mut Vec<Piece>,
    space: &mut bool,
) {
    for span in spans {
        match span {
            Inline::Text { text, style } => {
                let face = Face::of(*style);
                let mut word = String::new();
                for character in text.chars() {
                    if character.is_whitespace() {
                        if !word.is_empty() {
                            out.push(word_piece(&word, face, *style, size, metrics, link, *space));
                            word.clear();
                        }
                        *space = true;
                    } else {
                        word.push(character);
                    }
                }
                if !word.is_empty() {
                    out.push(word_piece(&word, face, *style, size, metrics, link, *space));
                    *space = false;
                }
            }
            Inline::Link { spans, url } => flatten(spans, size, metrics, Some(url), out, space),
            Inline::Note(label) => {
                let text = format!("[{label}]");
                out.push(word_piece(
                    &text,
                    Face::Regular,
                    Style::default(),
                    size,
                    metrics,
                    link,
                    *space,
                ));
                *space = false;
            }
            Inline::Image { alt, .. } => {
                if !alt.is_empty() {
                    out.push(word_piece(
                        alt,
                        Face::Regular,
                        Style::default(),
                        size,
                        metrics,
                        link,
                        *space,
                    ));
                    *space = false;
                }
            }
            Inline::Break => {
                out.push(Piece::Break);
                *space = false;
            }
        }
    }
}

/// One word, measured.
fn word_piece(
    text: &str,
    face: Face,
    style: Style,
    size: f32,
    metrics: &dyn Metrics,
    link: Option<&str>,
    space_before: bool,
) -> Piece {
    Piece::Word(Word {
        text: text.to_owned(),
        face,
        style,
        x: 0.0,
        width: metrics.advance(face, size, text),
        link: link.map(str::to_owned),
        space_before,
    })
}
#[cfg(test)]
mod tests {
    use super::*;

    /// A metric with no font behind it: 5 pt per character at 10 pt, and a wider mono.
    struct Mock;

    impl Metrics for Mock {
        fn advance(&self, face: Face, size: f32, text: &str) -> f32 {
            let per_character = match face {
                Face::Regular => 0.5,
                Face::Semibold => 0.55,
                Face::Mono => 0.6,
            };
            text.chars().count() as f32 * size * per_character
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

    fn text(value: &str) -> Inline {
        Inline::Text {
            text: value.to_owned(),
            style: Style::default(),
        }
    }

    fn paragraph(measure: f32, align: TextAlign) -> Paragraph {
        Paragraph {
            size: 10.0,
            leading: 15.0,
            measure,
            align,
        }
    }

    #[test]
    fn words_fill_a_line_and_start_the_next_one() {
        // "aaaa" = 20, space = 5, "bbbb" = 20 -> 45; a third word would need 70.
        let spans = [text("aaaa bbbb cccc")];
        let lines = break_paragraph(&spans, &paragraph(60.0, TextAlign::Left), &Mock);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(lines[0].text(), "aaaa bbbb");
        assert_eq!(lines[0].width, 45.0);
        assert_eq!(lines[1].text(), "cccc");
        assert_eq!(lines[1].width, 20.0);
    }

    #[test]
    fn a_justified_line_reaches_the_measure_and_the_last_line_does_not() {
        let spans = [text("aaaa bbbb cccc")];
        let lines = break_paragraph(&spans, &paragraph(60.0, TextAlign::Justified), &Mock);
        assert_eq!(lines[0].width, 60.0);
        // The gap grew from 5 to 20, so the second word starts at 40.
        assert_eq!(lines[0].words[1].x, 40.0);
        assert_eq!(lines[1].width, 20.0, "the last line was stretched");
    }

    #[test]
    fn a_centred_paragraph_moves_its_last_line_too() {
        let spans = [text("aaaa bbbb cccc")];
        let lines = break_paragraph(&spans, &paragraph(60.0, TextAlign::Center), &Mock);
        // The first line is 45 of 60: it starts 7.5 in and keeps its own width.
        assert_eq!(lines[0].words[0].x, 7.5);
        assert_eq!(lines[0].width, 45.0, "aligning is not justifying");
        // The last line is 20 of 60 and is centred like any other — that is the
        // difference from a justified paragraph, whose last line stays flush left.
        assert_eq!(lines[1].words[0].x, 20.0);
    }

    #[test]
    fn a_right_aligned_paragraph_ends_its_last_line_on_the_measure() {
        let spans = [text("aaaa bbbb cccc")];
        let lines = break_paragraph(&spans, &paragraph(60.0, TextAlign::Right), &Mock);
        assert_eq!(lines[0].words[0].x, 15.0);
        assert_eq!(lines[1].words[0].x, 40.0);
        assert_eq!(lines[1].words[0].x + lines[1].width, 60.0);
    }

    #[test]
    fn a_left_aligned_paragraph_is_what_the_engine_always_drew() {
        let spans = [text("aaaa bbbb")];
        let lines = break_paragraph(&spans, &paragraph(60.0, TextAlign::Left), &Mock);
        assert_eq!(lines[0].words[0].x, 0.0);
        assert_eq!(lines[0].width, 45.0);
    }

    #[test]
    fn a_strong_word_is_measured_in_the_semibold_face() {
        let spans = [
            text("aaaa "),
            Inline::Text {
                text: "bbbb".to_owned(),
                style: Style {
                    strong: true,
                    ..Style::default()
                },
            },
        ];
        let lines = break_paragraph(&spans, &paragraph(200.0, TextAlign::Left), &Mock);
        assert_eq!(lines[0].words[1].face, Face::Semibold);
        assert_eq!(lines[0].words[1].width, 22.0);
    }

    #[test]
    fn a_code_run_is_measured_in_the_mono_face() {
        let spans = [Inline::Text {
            text: "fn".to_owned(),
            style: Style {
                code: true,
                ..Style::default()
            },
        }];
        let lines = break_paragraph(&spans, &paragraph(200.0, TextAlign::Left), &Mock);
        assert_eq!(lines[0].words[0].face, Face::Mono);
        assert_eq!(lines[0].words[0].width, 12.0);
    }

    #[test]
    fn a_hard_break_ends_the_line_where_it_stands() {
        let spans = [text("um"), Inline::Break, text("dois")];
        let lines = break_paragraph(&spans, &paragraph(200.0, TextAlign::Left), &Mock);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(lines[0].text(), "um");
        assert_eq!(lines[1].text(), "dois");
    }

    #[test]
    fn a_link_contributes_its_own_words() {
        let spans = [Inline::Link {
            url: "https://example.com".to_owned(),
            spans: vec![text("o sítio")],
        }];
        let lines = break_paragraph(&spans, &paragraph(200.0, TextAlign::Left), &Mock);
        assert_eq!(lines[0].text(), "o sítio");
    }

    #[test]
    fn an_empty_paragraph_has_no_line() {
        assert!(break_paragraph(&[], &paragraph(200.0, TextAlign::Justified), &Mock).is_empty());
    }

    #[test]
    fn a_word_wider_than_the_measure_overflows_instead_of_vanishing() {
        let spans = [text("palavraimpossivel")];
        let lines = break_paragraph(&spans, &paragraph(20.0, TextAlign::Justified), &Mock);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].width > 20.0, "{}", lines[0].width);
    }

    #[test]
    fn a_word_wider_than_the_measure_is_left_alone_by_every_alignment() {
        // A line that already overflows has negative room: shifting it would drag it into
        // the margin, which is a worse answer than letting it overflow where it is.
        let spans = [text("palavraimpossivel")];
        for align in [TextAlign::Center, TextAlign::Right] {
            let lines = break_paragraph(&spans, &paragraph(20.0, align), &Mock);
            assert_eq!(lines[0].words[0].x, 0.0, "{align:?}");
        }
    }
}
