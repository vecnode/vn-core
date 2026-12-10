//! The choices a conversion is made of, as data.
//!
//! Every field is the person's, not the template's: a template supplies the defaults and
//! nothing here guesses one. The three `layout_*` methods turn the choices into the units a
//! page is drawn in, and they are the only place that conversion happens, so a window that
//! previews and a host that writes cannot disagree about what a slider means.

use serde::{Deserialize, Serialize};

use crate::layout;
use crate::template::{Flow, Template, hex_rgb};
/// The page size a document is rendered on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Paper {
    /// A4, 210 x 297 mm.
    #[default]
    A4,
    /// US Letter, 215.9 x 279.4 mm.
    Letter,
}

impl Paper {
    /// The width and height, in millimetres.
    #[must_use]
    pub fn millimetres(self) -> (f32, f32) {
        match self {
            Self::A4 => (210.0, 297.0),
            Self::Letter => (215.9, 279.4),
        }
    }

    /// The word the page shows.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::A4 => "A4",
            Self::Letter => "Letter",
        }
    }
}

/// Which way a page is turned.
///
/// A4 and Letter are both described portrait, and a wide table is the reason to turn one.
/// The writer reads the frame and not this value, so a landscape page is exactly the same
/// layout code with its width and height exchanged.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Orientation {
    /// Taller than wide.
    #[default]
    Portrait,
    /// Wider than tall.
    Landscape,
}

impl Orientation {
    /// The word the page shows.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Portrait => "Retrato",
            Self::Landscape => "Paisagem",
        }
    }

    /// The paper's width and height, after the turn.
    #[must_use]
    pub fn turn(self, (width, height): (f32, f32)) -> (f32, f32) {
        match self {
            Self::Portrait => (width, height),
            Self::Landscape => (height, width),
        }
    }
}

/// The colour links are printed in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkColour {
    /// The accent blue.
    #[default]
    Blue,
    /// Black, for a document that is going to a printer.
    Black,
}

/// How the body of a document is set on the page.
///
/// The template supplies one of these and the person overrides it. It is deliberately not
/// [`crate::model::Align`]: that one is a table column's alignment and has three states, while a
/// document has four — the justified setting is what tells a reading document from a report,
/// and dropping it would change every page the Fólio template ever printed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextAlign {
    /// Ragged right, flush left. The default, and what the working template already does.
    #[default]
    Left,
    /// Flush both edges; the last line of a paragraph stays left.
    Justified,
    /// Every line centred in the measure.
    Center,
    /// Ragged left, flush right.
    Right,
}

impl TextAlign {
    /// Every alignment, in the order the page shows them: justified sits beside left, because
    /// it is a left-family setting and not a fifth direction.
    pub const ALL: [Self; 4] = [Self::Left, Self::Justified, Self::Center, Self::Right];

    /// The word the page shows.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Left => "Esquerda",
            Self::Justified => "Justificado",
            Self::Center => "Centro",
            Self::Right => "Direita",
        }
    }
}

impl LinkColour {
    /// The colour, as `#RRGGBB`, for the page the layout prints.
    #[must_use]
    pub fn hex(self) -> &'static str {
        match self {
            Self::Blue => "#1f6feb",
            Self::Black => "#1f1f1a",
        }
    }
}

/// Everything the page asks the converter for.
///
/// The template supplies the defaults for the paper, the body size, the margin and the
/// flow; the fields beside it are the person's overrides, and a conversion never guesses
/// one of them.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ConvertOptions {
    /// The page template.
    pub template: Template,
    /// Which of the template's parts are drawn: a cover, a contents page, a page break
    /// before every top-level section.
    pub flow: Flow,
    /// The page size.
    pub paper: Paper,
    /// Whether the page is tall or wide.
    pub orientation: Orientation,
    /// The body size, in points.
    pub font_size: u8,
    /// The line height, as a percentage of the body size (`145` is 1.45).
    pub leading_percent: u16,
    /// The margin, in millimetres, on all four sides.
    pub margin_mm: u16,
    /// How the body is set on the page.
    pub align: TextAlign,
    /// The space between two list items, in points.
    ///
    /// Not the leading: the leading is the distance between two lines *inside* one item.
    pub item_gap_pt: u16,
    /// The space after a paragraph, in points.
    pub paragraph_gap_pt: u16,
    /// The space before a heading, in points.
    pub heading_before_pt: u16,
    /// The headings' scale, as a percentage of the template's own (`100` is the template).
    pub heading_scale_percent: u16,
    /// The code's scale, as a percentage of the body size's own ratio (`100` is the template).
    pub mono_scale_percent: u16,
    /// The link colour.
    pub link_colour: LinkColour,
    /// Draw a page number in the footer of every body page.
    pub page_numbers: bool,
    /// Write «3 de 12» in the footer rather than «3».
    pub page_number_total: bool,
    /// Draw the document's name, and the current section, above every body page.
    pub running_header: bool,
    /// Make a link in the Markdown clickable in the PDF.
    pub clickable_links: bool,
    /// The title the book opens on; empty takes the Markdown's front matter.
    pub title: String,
    /// The author the cover names; empty takes the Markdown's front matter.
    pub author: String,
    /// Open the output folder when the conversion finishes.
    pub open_after: bool,
}

impl Default for ConvertOptions {
    fn default() -> Self {
        Self::for_template(Template::default())
    }
}

impl ConvertOptions {
    /// The options a template starts from before the person changes anything.
    #[must_use]
    pub fn for_template(template: Template) -> Self {
        let spec = template.spec();
        Self {
            template,
            flow: spec.flow,
            paper: Paper::A4,
            orientation: Orientation::Portrait,
            font_size: spec.typeface.body_pt,
            leading_percent: (spec.typeface.leading * 100.0).round() as u16,
            margin_mm: spec.frame.margin_mm,
            align: if spec.flow.justified {
                TextAlign::Justified
            } else {
                TextAlign::Left
            },
            item_gap_pt: spec.typeface.item_pt.round() as u16,
            paragraph_gap_pt: spec.typeface.para_pt.round() as u16,
            heading_before_pt: spec.typeface.h2_before.round() as u16,
            heading_scale_percent: 100,
            mono_scale_percent: 100,
            link_colour: LinkColour::Black,
            page_numbers: true,
            page_number_total: false,
            running_header: false,
            clickable_links: true,
            title: String::new(),
            author: String::new(),
            open_after: false,
        }
    }

    /// The page, in points, as the layout measures it.
    #[must_use]
    pub fn layout_frame(&self) -> layout::Frame {
        let (width, height) = self.orientation.turn(self.paper.millimetres());
        let per_millimetre = 72.0 / 25.4;
        layout::Frame {
            width: width * per_millimetre,
            height: height * per_millimetre,
            margin: f32::from(self.margin_mm) * per_millimetre,
        }
    }

    /// The type scale, the spacing and the alignment the layout draws with.
    ///
    /// This is the whole of the conversion's geometry: everything above it is a choice and
    /// everything here is the same choice in the units a page is drawn in. The window uses
    /// it too, so a preview and a PDF cannot disagree about what a slider means.
    #[must_use]
    pub fn layout_scale(&self) -> layout::Scale {
        let spec = self.template.spec();
        let body = f32::from(self.font_size);
        let headings = f32::from(self.heading_scale_percent) / 100.0;
        let code = f32::from(self.mono_scale_percent) / 100.0;
        layout::Scale {
            body,
            leading: body * f32::from(self.leading_percent) / 100.0,
            h1: body * spec.typeface.h1 * headings,
            h2: body * spec.typeface.h2 * headings,
            h3: body * spec.typeface.h3 * headings,
            mono: body * spec.typeface.mono * code,
            title: body * spec.typeface.title,
            subtitle: body * spec.typeface.subtitle,
            byline: body * spec.typeface.byline,
            eyebrow: body * spec.typeface.eyebrow,
            paragraph: f32::from(self.paragraph_gap_pt),
            item_gap: f32::from(self.item_gap_pt),
            heading_before: f32::from(self.heading_before_pt),
            heading_after: 5.0,
            align: self.align,
            // The person's override, not the template's: a switch that reaches the options
            // and stops there is a switch that does nothing.
            section_break: self.flow.section_break,
        }
    }

    /// The colours the document prints in.
    #[must_use]
    pub fn layout_palette(&self) -> layout::Palette {
        let spec = self.template.spec();
        let colour = |hex: &str| {
            hex_rgb(hex).map_or(layout::Palette::default().ink, |(red, green, blue)| {
                layout::Colour::new(red, green, blue)
            })
        };
        layout::Palette {
            ink: colour(spec.palette.ink),
            muted: colour(spec.palette.muted),
            accent: colour(spec.palette.accent),
            link: colour(self.link_colour.hex()),
            rule: colour(spec.palette.rule),
            code: colour(spec.palette.code),
            header: colour(spec.palette.tint),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a4_is_the_default_and_has_its_own_size() {
        assert_eq!(Paper::default(), Paper::A4);
        assert_eq!(Paper::A4.millimetres(), (210.0, 297.0));
        assert_eq!(Paper::Letter.millimetres(), (215.9, 279.4));
    }

    #[test]
    fn the_default_options_ship_the_page_numbers_and_the_clickable_links() {
        let options = ConvertOptions::default();
        assert!(options.page_numbers, "page numbers start on");
        assert!(options.clickable_links, "links start clickable");
    }

    #[test]
    fn the_default_template_is_the_reading_one() {
        assert_eq!(Template::default(), Template::Folio);
        assert_eq!(ConvertOptions::default().template, Template::Folio);
    }

    #[test]
    fn each_template_has_a_distinct_id_and_label() {
        let ids: Vec<&str> = Template::ALL.iter().map(|template| template.id()).collect();
        let labels: Vec<&str> = Template::ALL.iter().map(|template| template.label()).collect();
        assert_eq!(ids.len(), 2);
        assert_eq!(labels.len(), 2);
        assert_ne!(ids[0], ids[1], "two templates cannot share an id");
        assert_ne!(labels[0], labels[1], "two templates cannot share a label");
    }

    #[test]
    fn the_working_template_asks_for_a_cover_and_a_contents_page() {
        let folio = Template::Folio.spec().flow;
        let report = Template::Report.spec().flow;
        assert!(!folio.cover, "the reading template has no cover");
        assert!(!folio.contents, "the reading template has no contents page");
        assert!(report.cover, "the working template opens on a cover");
        assert!(report.contents, "the working template has a contents page");
        assert!(
            report.section_break,
            "every section of a report starts on a new page"
        );
        assert!(report.numbered_sections, "the report numbers its sections");
    }

    #[test]
    fn a_template_chooses_the_paper_size_and_margin_it_was_designed_for() {
        let report = ConvertOptions::for_template(Template::Report);
        assert_eq!(report.template, Template::Report);
        assert_eq!(report.margin_mm, Template::Report.spec().frame.margin_mm);
        assert_eq!(
            report.font_size,
            Template::Report.spec().typeface.body_pt,
            "the body size follows the template"
        );
        assert!(report.flow.contents, "the flow follows the template");
    }

    #[test]
    fn a_hex_colour_parses_and_a_bad_one_is_none() {
        let (r, g, b) = hex_rgb("#0F766E").expect("a hex colour");
        assert!((r - 15.0 / 255.0).abs() < 0.0001);
        assert!((g - 118.0 / 255.0).abs() < 0.0001);
        assert!((b - 110.0 / 255.0).abs() < 0.0001);
        assert_eq!(hex_rgb("not a colour"), None);
        assert_eq!(hex_rgb("#GGGGGG"), None);
        // A six-byte string that is not six characters must not panic.
        assert_eq!(hex_rgb("#ééé"), None);
    }

    #[test]
    fn the_template_decides_the_default_alignment() {
        // The reading template justifies and the working one is ragged right; that
        // difference is the whole style of each, so a fresh conversion takes it from the
        // template rather than from the enum's default.
        assert_eq!(
            ConvertOptions::for_template(Template::Folio).align,
            TextAlign::Justified
        );
        assert_eq!(
            ConvertOptions::for_template(Template::Report).align,
            TextAlign::Left
        );
    }

    #[test]
    fn every_alignment_reads_as_a_word() {
        for align in TextAlign::ALL {
            assert!(!align.label().is_empty(), "{align:?}");
        }
    }

    #[test]
    fn the_three_gaps_start_at_the_template_s_numbers() {
        let folio = ConvertOptions::for_template(Template::Folio);
        assert_eq!(folio.item_gap_pt, 3);
        assert_eq!(folio.paragraph_gap_pt, 6);
        assert_eq!(folio.heading_before_pt, 18);
        let report = ConvertOptions::for_template(Template::Report);
        assert_eq!(report.item_gap_pt, 3);
        assert_eq!(report.paragraph_gap_pt, 5);
        assert_eq!(report.heading_before_pt, 15);
    }

    #[test]
    fn landscape_turns_the_paper_and_leaves_the_margin_alone() {
        let mut options = ConvertOptions::default();
        let portrait = options.layout_frame();
        options.orientation = Orientation::Landscape;
        let landscape = options.layout_frame();
        assert!((landscape.width - portrait.height).abs() < 0.001);
        assert!((landscape.height - portrait.width).abs() < 0.001);
        assert!((landscape.margin - portrait.margin).abs() < 0.001);
    }

    #[test]
    fn the_two_scales_multiply_what_the_template_chose() {
        let mut options = ConvertOptions::for_template(Template::Folio);
        let base = options.layout_scale();
        options.heading_scale_percent = 120;
        options.mono_scale_percent = 80;
        let scaled = options.layout_scale();
        assert!((scaled.h1 - base.h1 * 1.2).abs() < 0.001);
        assert!((scaled.h2 - base.h2 * 1.2).abs() < 0.001);
        assert!((scaled.mono - base.mono * 0.8).abs() < 0.001);
        assert!((scaled.body - base.body).abs() < 0.001, "the body is untouched");
    }
}
