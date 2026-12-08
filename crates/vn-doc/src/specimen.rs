//! A small document the interface lays out, to show what a template does.
//!
//! It is not a conversion and it never becomes one: a fixed set of blocks whose only job is
//! to exercise the things a template changes — a cover or a title block, two heading levels,
//! a list and a link — so the window can draw the engine's own layout instead of an imitation
//! of it. The words are specimens too; only the geometry belongs to the document.
//!
//! The contents page is not here: it is built from the headings the body landed on, which is
//! something only a layout knows, so the caller composes it after laying [`Specimen::body`]
//! out once.

use super::Flow;
use super::model::{Block, Inline, Item, Style};

/// The date the specimen's front matter carries.
///
/// A constant, not the clock: `vnp-core` has no clock, and a preview that changed on its own
/// would look like a document somebody had edited.
pub const SAMPLE_DATE: &str = "2026-12-06";

/// The two halves of the specimen, in the order a conversion composes them.
pub struct Specimen {
    /// The name the specimen carries, already resolved: the title, or «Sem título».
    pub title: String,
    /// The cover or the title block, before any body page.
    pub front: Vec<Block>,
    /// The prose, with the headings a contents page is built from.
    pub body: Vec<Block>,
}

impl Specimen {
    /// The specimen for a template's flow and the two names the window holds.
    ///
    /// An empty title or author becomes the words the page already shows when the fields are
    /// blank, so the cover is never drawn with a hole in it.
    #[must_use]
    pub fn of(title: &str, author: &str, flow: &Flow) -> Self {
        let title = or_else(title, "Sem título");
        let author = or_else(author, "Sem autor");
        let number = |value: &str| flow.numbered_sections.then(|| value.to_owned());
        let front = if flow.cover {
            vec![Block::Cover {
                title: title.clone(),
                subtitle: None,
                author: Some(author),
                date: Some(SAMPLE_DATE.to_owned()),
            }]
        } else {
            vec![Block::Title {
                title: title.clone(),
                subtitle: None,
                author: Some(author),
                date: Some(SAMPLE_DATE.to_owned()),
            }]
        };
        let body = vec![
            Block::Heading {
                level: 1,
                number: number("1"),
                spans: vec![text("Introdução")],
            },
            Block::Paragraph(vec![text("Este relatório reúne o trabalho do ano.")]),
            Block::Heading {
                level: 2,
                number: number("1.1"),
                spans: vec![text("Método")],
            },
            Block::List {
                ordered: false,
                start: 1,
                items: vec![
                    item("o arquivo passou a ser lido;"),
                    item("as notas ganharam índice;"),
                    item("o relatório é um só PDF."),
                ],
            },
            Block::Heading {
                level: 2,
                number: number("1.2"),
                spans: vec![text("Resultados")],
            },
            Block::Paragraph(vec![
                text("A numeração continua entre ficheiros. "),
                Inline::Link {
                    url: "https://exemplo.pt/relatorio".to_owned(),
                    spans: vec![text("exemplo.pt")],
                },
            ]),
        ];
        Self { title, front, body }
    }
}

/// The text, or the fallback when it is only whitespace.
fn or_else(value: &str, fallback: &str) -> String {
    let value = value.trim();
    if value.is_empty() {
        fallback.to_owned()
    } else {
        value.to_owned()
    }
}

/// One run of unstyled text.
fn text(value: &str) -> Inline {
    Inline::Text {
        text: value.to_owned(),
        style: Style::default(),
    }
}

/// A list item of one line.
fn item(value: &str) -> Item {
    Item {
        task: None,
        blocks: vec![Block::Paragraph(vec![text(value)])],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cover_template_opens_on_a_cover_and_a_reading_one_on_a_title_block() {
        let report = Specimen::of("Relatório", "L. Arandas", &crate::Template::Report.spec().flow);
        assert!(matches!(report.front.as_slice(), [Block::Cover { .. }]));
        let folio = Specimen::of("Ensaio", "L. Arandas", &crate::Template::Folio.spec().flow);
        assert!(matches!(folio.front.as_slice(), [Block::Title { .. }]));
    }

    #[test]
    fn the_body_has_the_two_heading_levels_a_contents_page_needs() {
        let specimen = Specimen::of("t", "a", &crate::Template::Report.spec().flow);
        let levels: Vec<u8> = specimen
            .body
            .iter()
            .filter_map(|block| match block {
                Block::Heading { level, .. } => Some(*level),
                _ => None,
            })
            .collect();
        assert_eq!(levels, vec![1, 2, 2], "{levels:?}");
        // And a list with three items, which is what the item gap needs to be visible on.
        let items = specimen.body.iter().find_map(|block| match block {
            Block::List { items, .. } => Some(items.len()),
            _ => None,
        });
        assert_eq!(items, Some(3));
    }

    #[test]
    fn the_numbers_follow_the_flow_switch() {
        let mut flow = crate::Template::Report.spec().flow;
        flow.numbered_sections = true;
        let numbered = Specimen::of("t", "a", &flow);
        let numbers: Vec<Option<String>> = numbered
            .body
            .iter()
            .filter_map(|block| match block {
                Block::Heading { number, .. } => Some(number.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            numbers,
            vec![
                Some("1".to_owned()),
                Some("1.1".to_owned()),
                Some("1.2".to_owned())
            ]
        );
        flow.numbered_sections = false;
        let plain = Specimen::of("t", "a", &flow);
        assert!(
            plain
                .body
                .iter()
                .all(|block| !matches!(block, Block::Heading { number: Some(_), .. }))
        );
    }

    #[test]
    fn a_blank_name_becomes_the_words_the_page_already_uses() {
        let specimen = Specimen::of("   ", "", &crate::Template::Report.spec().flow);
        let [Block::Cover { title, author, .. }] = specimen.front.as_slice() else {
            panic!("a cover");
        };
        assert_eq!(title, "Sem título");
        assert_eq!(author.as_deref(), Some("Sem autor"));
    }
}
