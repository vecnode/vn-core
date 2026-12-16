//! The two page templates, as data.
//!
//! A template is not a file and not a script: it is a [`Spec`] of the numbers and colours
//! the engine lays the page out from. Nothing here touches the machine, so a template can
//! be tested and drawn by the interface without a conversion.

use serde::{Deserialize, Serialize};

/// A page template: typography and pagination rules.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Template {
    /// The reading document: one column, no cover, a title block and a continuous flow.
    #[default]
    Folio,
    /// The working document: a cover, a paginated contents page and numbered sections,
    /// each starting on a new page.
    Report,
}

impl Template {
    /// Every template, in the order the page shows them.
    pub const ALL: [Self; 2] = [Self::Folio, Self::Report];

    /// The identifier the configuration file stores.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Folio => "folio",
            Self::Report => "report",
        }
    }

    /// The name the page shows.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Folio => "Folio",
            Self::Report => "Report",
        }
    }

    /// One sentence saying what the template is for.
    #[must_use]
    pub fn blurb(self) -> &'static str {
        match self {
            Self::Folio => "Essay and article: one column, no cover, the title at the top of the first page.",
            Self::Report => "Working document: cover, paginated contents and numbered sections.",
        }
    }

    /// The spec the host renders from.
    #[must_use]
    pub fn spec(self) -> Spec {
        match self {
            Self::Folio => Spec {
                template: Self::Folio,
                frame: Frame { margin_mm: 25 },
                typeface: Typeface {
                    body_pt: 11,
                    leading: 1.53,
                    title: 2.4,
                    h1: 2.05,
                    h2: 1.38,
                    h3: 0.96,
                    eyebrow: 0.72,
                    mono: 0.86,
                    byline: 0.82,
                    subtitle: 1.18,
                    para_pt: 6.0,
                    item_pt: 3.0,
                    h1_before: 26.0,
                    h2_before: 18.0,
                    h3_before: 12.0,
                },
                palette: Palette {
                    ink: "#111111",
                    muted: "#555555",
                    rule: "#CFCFCF",
                    accent: "#111111",
                    tint: "#F2F2F2",
                    code: "#F4F4F4",
                },
                flow: Flow {
                    cover: false,
                    contents: false,
                    contents_depth: 2,
                    section_break: false,
                    numbered_sections: false,
                    justified: true,
                    body_starts_at_one: true,
                },
            },
            Self::Report => Spec {
                template: Self::Report,
                frame: Frame { margin_mm: 22 },
                typeface: Typeface {
                    body_pt: 10,
                    leading: 1.45,
                    title: 2.4,
                    h1: 1.7,
                    h2: 1.2,
                    h3: 0.98,
                    eyebrow: 0.7,
                    mono: 0.84,
                    byline: 0.8,
                    subtitle: 1.1,
                    para_pt: 5.0,
                    item_pt: 3.0,
                    h1_before: 0.0,
                    h2_before: 15.0,
                    h3_before: 10.0,
                },
                palette: Palette {
                    ink: "#111111",
                    muted: "#555555",
                    rule: "#CFCFCF",
                    accent: "#111111",
                    tint: "#F2F2F2",
                    code: "#F4F4F4",
                },
                flow: Flow {
                    cover: true,
                    contents: true,
                    contents_depth: 2,
                    section_break: true,
                    numbered_sections: true,
                    justified: false,
                    body_starts_at_one: true,
                },
            },
        }
    }
}

/// The page a template is laid out on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    /// The margin, in millimetres, on all four sides.
    pub margin_mm: u16,
}

/// The type scale of a template.
///
/// Every size except the body and the leading is a multiple of the body size, so changing
/// the body size in the interface scales the whole page rather than only its prose.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Typeface {
    /// The body size, in points.
    pub body_pt: u8,
    /// The line height, as a multiple of the body size.
    pub leading: f32,
    /// The title, as a multiple of the body size.
    pub title: f32,
    /// A first-level heading, as a multiple of the body size.
    pub h1: f32,
    /// A second-level heading, as a multiple of the body size.
    pub h2: f32,
    /// A third-level heading, as a multiple of the body size.
    pub h3: f32,
    /// The header and footer text, as a multiple of the body size.
    pub eyebrow: f32,
    /// Code, as a multiple of the body size.
    pub mono: f32,
    /// The byline under a title, as a multiple of the body size.
    pub byline: f32,
    /// A subtitle, as a multiple of the body size.
    pub subtitle: f32,
    /// The space after a paragraph, in points.
    pub para_pt: f32,
    /// The space between two list items, in points.
    ///
    /// Not the leading, which is the distance between two lines inside one item, and not
    /// `para_pt`, which is the space after a block: it is the gap between one bullet and the
    /// next, and a list reads badly when it is the paragraph's.
    pub item_pt: f32,
    /// The space before a first-level heading, in points.
    pub h1_before: f32,
    /// The space before a second-level heading, in points.
    pub h2_before: f32,
    /// The space before a third-level heading, in points.
    pub h3_before: f32,
}

/// The colours a template prints in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// Body text.
    pub ink: &'static str,
    /// Captions, bylines and the header and footer.
    pub muted: &'static str,
    /// Hairlines and rules.
    pub rule: &'static str,
    /// The template's one accent colour.
    pub accent: &'static str,
    /// The accent's pale tint, for a table's header row.
    pub tint: &'static str,
    /// The background of a code block.
    pub code: &'static str,
}

/// Which of the template's parts a conversion draws.
///
/// The template supplies the defaults; the page lets the person turn a part off, so a
/// two-page note does not need a cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Flow {
    /// Open on a cover page built from the front matter.
    pub cover: bool,
    /// Put a contents page after the cover.
    pub contents: bool,
    /// How deep the contents goes: `1` for first-level sections only, `2` for their
    /// subsections as well.
    pub contents_depth: u8,
    /// Start every first-level section on a new page.
    pub section_break: bool,
    /// Number the headings (`1`, `1.1`, `1.2`).
    pub numbered_sections: bool,
    /// Justify the body text.
    pub justified: bool,
    /// Number the body from one, so the cover and the contents carry no number.
    pub body_starts_at_one: bool,
}

/// Everything a template decides, before the person's overrides.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spec {
    /// The template this spec came from.
    pub template: Template,
    /// The page.
    pub frame: Frame,
    /// The type scale.
    pub typeface: Typeface,
    /// The colours.
    pub palette: Palette,
    /// The pagination rules.
    pub flow: Flow,
}

/// A colour written as `#RRGGBB`, as three components between 0 and 1.
///
/// Returns `None` for anything that is not six hexadecimal digits, so a malformed colour
/// is a missing pixel rather than a panic.
#[must_use]
pub fn hex_rgb(hex: &str) -> Option<(f32, f32, f32)> {
    let digits = hex.trim().strip_prefix('#').unwrap_or(hex);
    if digits.len() != 6 {
        return None;
    }
    let red = u8::from_str_radix(digits.get(0..2)?, 16).ok()?;
    let green = u8::from_str_radix(digits.get(2..4)?, 16).ok()?;
    let blue = u8::from_str_radix(digits.get(4..6)?, 16).ok()?;
    Some((
        f32::from(red) / 255.0,
        f32::from(green) / 255.0,
        f32::from(blue) / 255.0,
    ))
}
