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
use crate::ConvertOptions;
use crate::layout::{Furniture, Metrics, Page, furnish, layout as lay_out};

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

/// The pages a conversion would produce for the specimen document, under `options`.
///
/// The contents page is the reason this is more than one call: its rows name the pages the
/// body's headings landed on, so the body is laid out once to find them, and the whole
/// document — front matter, contents, body — is laid out again so the page numbers are the
/// ones a reader would turn to.
///
/// `metrics` is the caller's: the writer measures with [`crate::font::Faces`], and a window
/// that previews measures with the fonts it has installed, which is what keeps a preview and
/// the PDF it previews the same layout. Nothing here knows what a screen is.
#[must_use]
pub fn preview_pages(options: &ConvertOptions, metrics: &dyn Metrics) -> Vec<Page> {
    let frame = options.layout_frame();
    let scale = options.layout_scale();
    let palette = options.layout_palette();
    let specimen = Specimen::of(&options.title, &options.author, &options.flow);
    let body = lay_out(&specimen.body, &frame, &scale, &palette, metrics);

    let mut front = specimen.front;
    let rows = body.contents(options.flow.contents_depth.max(1));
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
    // whatever the front matter took — unless the body is numbered from one.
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
    document.extend(specimen.body);
    let mut laid = lay_out(&document, &frame, &scale, &palette, metrics);
    if options.page_numbers || options.running_header {
        let furniture = Furniture {
            first: front_pages,
            restarts: options.flow.body_starts_at_one,
            header: options.running_header.then_some(specimen.title.as_str()),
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

    /// The writer's own faces: a preview measured any other way would disagree with the PDF
    /// it is previewing, which is the whole reason the layout is shared.
    fn faces() -> crate::font::Faces {
        crate::font::Faces::bundled().expect("the bundled faces")
    }

    fn preview(template: crate::Template) -> Vec<Page> {
        preview_pages(&ConvertOptions::for_template(template), &faces())
    }

    #[test]
    fn the_report_template_previews_a_cover_a_contents_and_a_body() {
        let pages = preview(crate::Template::Report);
        assert_eq!(pages.len(), 3, "cover, contents, body");
        assert!(!pages[0].runs.is_empty(), "the cover carries its title");
        assert!(!pages[1].runs.is_empty(), "the contents page carries its rows");
        assert!(
            !pages[2].headings.is_empty(),
            "the body carries the headings the contents names"
        );
    }

    #[test]
    fn the_reading_template_has_no_cover_and_starts_on_the_title_block() {
        let pages = preview(crate::Template::Folio);
        assert_eq!(pages.len(), 1, "one page, no cover and no contents");
        assert!(!pages[0].headings.is_empty());
    }

    #[test]
    fn turning_the_cover_and_the_contents_off_leaves_the_body() {
        let mut report = ConvertOptions::for_template(crate::Template::Report);
        report.flow.cover = false;
        report.flow.contents = false;
        // The front matter becomes a title block that shares the first page, but the report
        // still starts every section on a new page, so the body takes the second one.
        assert_eq!(preview_pages(&report, &faces()).len(), 2);
        // With the section break off as well it is one page: the title block, a rule, the
        // prose — which is the reading template's own shape.
        report.flow.section_break = false;
        assert_eq!(preview_pages(&report, &faces()).len(), 1);
    }

    #[test]
    fn centring_moves_the_body_lines_and_leaving_it_alone_does_not() {
        let left = ConvertOptions::for_template(crate::Template::Report);
        let mut centred = left.clone();
        centred.align = crate::TextAlign::Center;
        let indent = |pages: &[Page]| {
            pages
                .last()
                .map_or(0.0, |page| page.runs.iter().map(|run| run.x).sum())
        };
        let faces = faces();
        let plain = indent(&preview_pages(&left, &faces));
        let shifted = indent(&preview_pages(&centred, &faces));
        assert!(
            shifted > plain,
            "centring must push the body inwards: {shifted} vs {plain}"
        );
    }

    #[test]
    fn the_running_header_and_the_total_reach_the_preview() {
        let mut options = ConvertOptions::for_template(crate::Template::Report);
        options.title = "Relatório Anual".to_owned();
        options.running_header = true;
        options.page_number_total = true;
        let pages = preview_pages(&options, &faces());
        let body = pages.last().expect("a body page");
        let text: Vec<&str> = body.runs.iter().map(|run| run.text.as_str()).collect();
        assert!(text.contains(&"Relatório Anual"), "{text:?}");
        assert!(
            text.iter().any(|run| run.contains(" de ")),
            "the footer names the total: {text:?}"
        );
    }

    #[test]
    fn the_item_gap_changes_the_page_without_changing_the_heading() {
        // The page number sits at a fixed height near the foot, so it would be the lowest
        // run on both pages and hide the difference the gap makes.
        let mut tight = ConvertOptions::for_template(crate::Template::Folio);
        tight.page_numbers = false;
        let mut loose = tight.clone();
        loose.item_gap_pt = 12;
        let bottom = |pages: &[Page]| {
            pages.first().map_or(0.0, |page| {
                page.runs.iter().map(|run| run.y).fold(0.0_f32, f32::max)
            })
        };
        let faces = faces();
        assert!(
            bottom(&preview_pages(&loose, &faces)) > bottom(&preview_pages(&tight, &faces)),
            "a wider item gap pushes the page's content down"
        );
    }
}
