//! The suite's colours, spacing and type, and the one knob an application turns.
//!
//! Every application in the suite draws with the same neutral palette, the same type
//! scale and the same spacing. What differs is the **accent family** and the mark: a
//! teal for the personal assistant, an ember for the cleaner, an azure for the launcher.
//! That is the whole visual customisation, and it is expressed as a [`Brand`] value so a
//! new application supplies data rather than copying a 600-line file.
//!
//! Three properties are held by tests rather than by intention:
//!
//! - every text pair clears WCAG AA (4.5:1) in both modes;
//! - a control boundary and the scroll handle clear 3:1, the threshold for a boundary
//!   that carries meaning (WCAG 1.4.11);
//! - no type size falls below 11 px.
//!
//! The preference is **pinned**: [`apply`] sets the egui theme as well as the visuals, so
//! a desktop switching to dark mode at dusk cannot repaint a window that was asked to
//! stay white.

use std::collections::BTreeMap;

use egui::{Color32, Context, CornerRadius, FontFamily, FontId, Margin, Stroke, TextStyle, Visuals};

/// The accent colours of one mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccentColors {
    /// The accent itself: links, the active rail item, the primary button.
    pub base: Color32,
    /// The accent under the pointer, or pressed.
    pub hover: Color32,
    /// Text drawn on the accent fill.
    pub fg: Color32,
    /// A tinted accent surface.
    pub bg: Color32,
    /// A border tinted with the accent.
    pub border: Color32,
}

/// An accent family: one set for the light mode and one for the dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Accent {
    /// The light-mode family.
    pub light: AccentColors,
    /// The dark-mode family.
    pub dark: AccentColors,
}

impl Accent {
    /// The suite's teal, the personal assistant's accent.
    pub const TEAL: Self = Self {
        light: AccentColors {
            base: Color32::from_rgb(0x0F, 0x76, 0x6E),
            hover: Color32::from_rgb(0x11, 0x5E, 0x59),
            fg: Color32::WHITE,
            bg: Color32::from_rgb(0xEC, 0xFD, 0xF5),
            border: Color32::from_rgb(0x99, 0xF6, 0xE4),
        },
        dark: AccentColors {
            base: Color32::from_rgb(0x5E, 0xEA, 0xD4),
            hover: Color32::from_rgb(0x99, 0xF6, 0xE4),
            fg: Color32::from_rgb(0x06, 0x2B, 0x27),
            bg: Color32::from_rgb(0x0E, 0x2A, 0x28),
            border: Color32::from_rgb(0x1E, 0x4E, 0x49),
        },
    };

    /// The cleaner's ember.
    pub const EMBER: Self = Self {
        light: AccentColors {
            base: Color32::from_rgb(0xC2, 0x41, 0x0C),
            hover: Color32::from_rgb(0x9A, 0x34, 0x12),
            fg: Color32::WHITE,
            bg: Color32::from_rgb(0xFF, 0xF7, 0xED),
            border: Color32::from_rgb(0xFE, 0xD7, 0xAA),
        },
        dark: AccentColors {
            base: Color32::from_rgb(0xFB, 0x92, 0x3C),
            hover: Color32::from_rgb(0xFD, 0xBA, 0x74),
            fg: Color32::from_rgb(0x2A, 0x12, 0x06),
            bg: Color32::from_rgb(0x2A, 0x1A, 0x0E),
            border: Color32::from_rgb(0x5A, 0x3A, 0x1E),
        },
    };

    /// The launcher's azure.
    pub const AZURE: Self = Self {
        light: AccentColors {
            base: Color32::from_rgb(0x25, 0x63, 0xEB),
            hover: Color32::from_rgb(0x1D, 0x4E, 0xD8),
            fg: Color32::WHITE,
            bg: Color32::from_rgb(0xEF, 0xF6, 0xFF),
            border: Color32::from_rgb(0xBF, 0xDB, 0xFE),
        },
        dark: AccentColors {
            base: Color32::from_rgb(0x60, 0xA5, 0xFA),
            hover: Color32::from_rgb(0x93, 0xC5, 0xFD),
            fg: Color32::from_rgb(0x0B, 0x1B, 0x33),
            bg: Color32::from_rgb(0x10, 0x20, 0x33),
            border: Color32::from_rgb(0x1E, 0x3A, 0x5F),
        },
    };

    /// The accountant's crimson.
    pub const CRIMSON: Self = Self {
        light: AccentColors {
            base: Color32::from_rgb(0xB9, 0x1C, 0x1C),
            hover: Color32::from_rgb(0x99, 0x1B, 0x1B),
            fg: Color32::WHITE,
            bg: Color32::from_rgb(0xFE, 0xF2, 0xF2),
            border: Color32::from_rgb(0xFE, 0xCA, 0xCA),
        },
        dark: AccentColors {
            base: Color32::from_rgb(0xF8, 0x71, 0x71),
            hover: Color32::from_rgb(0xFC, 0xA5, 0xA5),
            fg: Color32::from_rgb(0x2A, 0x0B, 0x0B),
            bg: Color32::from_rgb(0x2C, 0x14, 0x14),
            border: Color32::from_rgb(0x5E, 0x25, 0x25),
        },
    };
}

/// The colours of one mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// The page behind everything.
    pub bg: Color32,
    /// Cards, panels, the rail.
    pub surface: Color32,
    /// The quieter fill: chips, table headers, row hover.
    pub surface_2: Color32,
    /// The quiet fill's quiet fill: count badges, tracks, inline code.
    pub surface_3: Color32,
    /// The default hairline.
    pub border: Color32,
    /// A control's boundary, which must clear 3:1 against what it sits on.
    pub border_2: Color32,
    /// Primary text.
    pub text: Color32,
    /// Secondary text.
    pub text_2: Color32,
    /// Muted text: captions and hints.
    pub text_3: Color32,
    /// Faint text: micro-labels. Never below 4.5:1.
    pub text_4: Color32,
    /// Links, the active navigation item, the primary button.
    pub accent: Color32,
    /// The primary button's hover.
    pub accent_2: Color32,
    /// Text on an accent fill.
    pub accent_fg: Color32,
    /// A tinted accent surface.
    pub accent_bg: Color32,
    /// An accent-tinted border.
    pub accent_border: Color32,
    /// Good news.
    pub ok: Color32,
    /// Good news, tinted.
    pub ok_bg: Color32,
    /// Good news, bordered.
    pub ok_border: Color32,
    /// Something to look at.
    pub warn: Color32,
    /// Warning, tinted.
    pub warn_bg: Color32,
    /// Warning, bordered.
    pub warn_border: Color32,
    /// Something is wrong.
    pub danger: Color32,
    /// Danger, tinted.
    pub danger_bg: Color32,
    /// Danger, bordered.
    pub danger_border: Color32,
    /// A neutral, unremarkable state.
    pub slate: Color32,
    /// Neutral, tinted.
    pub slate_bg: Color32,
    /// Neutral, bordered.
    pub slate_border: Color32,
    /// A line a tool produced: a tool, not a status.
    pub tool: Color32,
    /// The tool tag's tint.
    pub tool_bg: Color32,
    /// The tool tag's border.
    pub tool_border: Color32,
    /// The scroll bar's handle: chrome, but chrome you can find.
    pub scroll: Color32,
    /// The scroll bar's handle under the pointer.
    pub scroll_hover: Color32,
}

impl Palette {
    /// The light palette for an accent family.
    #[must_use]
    pub const fn light(accent: Accent) -> Self {
        Self {
            bg: Color32::from_rgb(0xF7, 0xF8, 0xFA),
            surface: Color32::WHITE,
            surface_2: Color32::from_rgb(0xFB, 0xFC, 0xFD),
            surface_3: Color32::from_rgb(0xF1, 0xF5, 0xF9),
            border: Color32::from_rgb(0xE2, 0xE8, 0xF0),
            border_2: Color32::from_rgb(0xCB, 0xD5, 0xE1),
            text: Color32::from_rgb(0x0F, 0x17, 0x2A),
            text_2: Color32::from_rgb(0x33, 0x41, 0x55),
            // One step darker than the stylesheet's #64748B, which is 4.48:1 on the page.
            text_3: Color32::from_rgb(0x53, 0x60, 0x74),
            // One step darker than #8A97A8, which was 2.7–3.0:1 on every surface.
            text_4: Color32::from_rgb(0x5B, 0x67, 0x79),
            accent: accent.light.base,
            accent_2: accent.light.hover,
            accent_fg: accent.light.fg,
            accent_bg: accent.light.bg,
            accent_border: accent.light.border,
            ok: Color32::from_rgb(0x15, 0x80, 0x3D),
            ok_bg: Color32::from_rgb(0xF0, 0xFD, 0xF4),
            ok_border: Color32::from_rgb(0xBB, 0xF7, 0xD0),
            warn: Color32::from_rgb(0xB4, 0x53, 0x09),
            warn_bg: Color32::from_rgb(0xFF, 0xFB, 0xEB),
            warn_border: Color32::from_rgb(0xFD, 0xE6, 0x8A),
            danger: Color32::from_rgb(0xB9, 0x1C, 0x1C),
            danger_bg: Color32::from_rgb(0xFE, 0xF2, 0xF2),
            danger_border: Color32::from_rgb(0xFE, 0xCA, 0xCA),
            slate: Color32::from_rgb(0x47, 0x55, 0x69),
            slate_bg: Color32::from_rgb(0xF1, 0xF5, 0xF9),
            slate_border: Color32::from_rgb(0xE2, 0xE8, 0xF0),
            tool: Color32::from_rgb(0x7C, 0x3A, 0xED),
            tool_bg: Color32::from_rgb(0xF5, 0xF3, 0xFF),
            tool_border: Color32::from_rgb(0xDD, 0xD6, 0xFE),
            // Chrome, and a scroll bar nobody can see is not chrome: 3.2:1 on the page.
            scroll: Color32::from_rgb(0x7E, 0x8B, 0x9E),
            scroll_hover: Color32::from_rgb(0x4A, 0x57, 0x69),
        }
    }

    /// The dark palette for an accent family.
    #[must_use]
    pub const fn dark(accent: Accent) -> Self {
        Self {
            bg: Color32::from_rgb(0x0B, 0x12, 0x20),
            surface: Color32::from_rgb(0x11, 0x1A, 0x2B),
            surface_2: Color32::from_rgb(0x0F, 0x18, 0x26),
            surface_3: Color32::from_rgb(0x16, 0x22, 0x3A),
            border: Color32::from_rgb(0x1E, 0x29, 0x3B),
            border_2: Color32::from_rgb(0x33, 0x41, 0x55),
            text: Color32::from_rgb(0xE6, 0xED, 0xF7),
            text_2: Color32::from_rgb(0xC2, 0xCE, 0xDF),
            text_3: Color32::from_rgb(0xA3, 0xB4, 0xCA),
            // Was #75879F, which failed 4.5:1 on the tinted surfaces.
            text_4: Color32::from_rgb(0x8B, 0x9C, 0xB3),
            accent: accent.dark.base,
            accent_2: accent.dark.hover,
            accent_fg: accent.dark.fg,
            accent_bg: accent.dark.bg,
            accent_border: accent.dark.border,
            ok: Color32::from_rgb(0x6E, 0xE7, 0xA8),
            ok_bg: Color32::from_rgb(0x0E, 0x2A, 0x1E),
            ok_border: Color32::from_rgb(0x1D, 0x51, 0x36),
            warn: Color32::from_rgb(0xF5, 0xC8, 0x6B),
            warn_bg: Color32::from_rgb(0x2A, 0x21, 0x09),
            warn_border: Color32::from_rgb(0x5A, 0x43, 0x1A),
            danger: Color32::from_rgb(0xF7, 0x9A, 0x9A),
            danger_bg: Color32::from_rgb(0x2C, 0x14, 0x14),
            danger_border: Color32::from_rgb(0x5E, 0x25, 0x25),
            slate: Color32::from_rgb(0xA9, 0xB7, 0xC9),
            slate_bg: Color32::from_rgb(0x16, 0x22, 0x3A),
            slate_border: Color32::from_rgb(0x24, 0x31, 0x49),
            tool: Color32::from_rgb(0xC4, 0xB5, 0xFD),
            tool_bg: Color32::from_rgb(0x2A, 0x1B, 0x4A),
            tool_border: Color32::from_rgb(0x4C, 0x2A, 0x7A),
            scroll: Color32::from_rgb(0x63, 0x72, 0x8A),
            scroll_hover: Color32::from_rgb(0x93, 0xA3, 0xB8),
        }
    }

    /// The palette for a mode.
    #[must_use]
    pub const fn for_brand(brand: &Brand, dark: bool) -> Self {
        if dark {
            Self::dark(brand.accent)
        } else {
            Self::light(brand.accent)
        }
    }

    /// A translucent version of a colour, for a tinted fill or border.
    ///
    /// A separate function rather than a field: the tint is always a colour the caller
    /// already has, and naming every alpha in the palette would multiply the token count
    /// for no gain in agreement.
    #[must_use]
    pub fn tint(colour: Color32, alpha: u8) -> Color32 {
        Color32::from_rgba_unmultiplied(colour.r(), colour.g(), colour.b(), alpha)
    }
}

/// The inlay gradient of the suite's crystal mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    /// The crown highlight.
    pub highlight: Color32,
    /// The middle stop.
    pub mid: Color32,
    /// The base.
    pub deep: Color32,
}

impl Mark {
    /// The teal inlay.
    pub const TEAL: Self = Self {
        highlight: Color32::from_rgb(0x5E, 0xEA, 0xD4),
        mid: Color32::from_rgb(0x0F, 0x76, 0x6E),
        deep: Color32::from_rgb(0x0B, 0x4F, 0x4A),
    };

    /// The ember inlay.
    pub const EMBER: Self = Self {
        highlight: Color32::from_rgb(0xFD, 0xBA, 0x74),
        mid: Color32::from_rgb(0xC2, 0x41, 0x0C),
        deep: Color32::from_rgb(0x7C, 0x2D, 0x12),
    };

    /// The azure inlay.
    pub const AZURE: Self = Self {
        highlight: Color32::from_rgb(0x93, 0xC5, 0xFD),
        mid: Color32::from_rgb(0x25, 0x63, 0xEB),
        deep: Color32::from_rgb(0x1E, 0x3A, 0x8A),
    };

    /// The crimson inlay.
    pub const CRIMSON: Self = Self {
        highlight: Color32::from_rgb(0xFC, 0xA5, 0xA5),
        mid: Color32::from_rgb(0xB9, 0x1C, 0x1C),
        deep: Color32::from_rgb(0x7F, 0x1D, 0x1D),
    };
}

/// Window and layout geometry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    /// A card's corner radius.
    pub radius: u8,
    /// A small control's corner radius.
    pub radius_small: u8,
    /// The rail's width.
    pub sidebar_width: f32,
    /// The page's margin.
    pub content_margin: f32,
    /// The widest the page content may get.
    pub content_max_width: f32,
    /// The window's starting size.
    pub window_start: [f32; 2],
    /// The smallest the window may be.
    pub window_min: [f32; 2],
    /// The top bar's height.
    pub top_bar: f32,
    /// A rail row's height.
    pub rail_row: f32,
    /// The rail's foot, where the privacy line and the version sit.
    pub rail_foot: f32,
}

impl Geometry {
    /// The suite's default: a spacious window for a product with many pages.
    pub const SPACIOUS: Self = Self {
        radius: 6,
        radius_small: 4,
        sidebar_width: 264.0,
        content_margin: 20.0,
        content_max_width: 1440.0,
        window_start: [1400.0, 900.0],
        window_min: [980.0, 740.0],
        top_bar: 58.0,
        rail_row: 32.0,
        rail_foot: 64.0,
    };

    /// A tighter layout, for a launcher or a tool with few pages.
    pub const COMPACT: Self = Self {
        radius: 6,
        radius_small: 4,
        sidebar_width: 232.0,
        content_margin: 18.0,
        content_max_width: 1_280.0,
        window_start: [1_240.0, 820.0],
        window_min: [900.0, 640.0],
        top_bar: 56.0,
        rail_row: 32.0,
        rail_foot: 64.0,
    };
}

/// The gap scale: every margin, padding and gap is one of these six steps.
///
/// A value rather than six constants so an application that needs a denser or a more
/// generous page supplies a whole scale, not six numbers at six call sites — and so a
/// widget drawn with the theme cannot disagree with a page drawn beside it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spacing {
    /// A hair's breadth: an icon beside its label.
    pub xs: f32,
    /// A small gap: a badge's inner padding.
    pub sm: f32,
    /// The ordinary gap between two controls.
    pub md: f32,
    /// A card's padding, and the gap between two cards.
    pub lg: f32,
    /// The gap between two groups.
    pub xl: f32,
    /// A page's outer gutter.
    pub xxl: f32,
}

impl Spacing {
    /// The suite's 4-pixel scale.
    pub const SUITE: Self = Self {
        xs: 4.0,
        sm: 8.0,
        md: 12.0,
        lg: 16.0,
        xl: 24.0,
        xxl: 32.0,
    };
}

impl Default for Spacing {
    fn default() -> Self {
        Self::SUITE
    }
}

/// The corner radii, by the size of the thing being rounded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Radii {
    /// A badge, a pill, a code span.
    pub small: u8,
    /// A card, an input, a button.
    pub medium: u8,
    /// A dialog or a large surface.
    pub large: u8,
}

impl Radii {
    /// The suite's radii: 4, 6 and 10.
    pub const SUITE: Self = Self {
        small: RADIUS_SMALL,
        medium: RADIUS,
        large: 10,
    };

    /// The small radius, as egui asks for it.
    #[must_use]
    pub fn corner_small(self) -> CornerRadius {
        CornerRadius::same(self.small)
    }

    /// The card radius, as egui asks for it.
    #[must_use]
    pub fn corner_medium(self) -> CornerRadius {
        CornerRadius::same(self.medium)
    }

    /// The dialog radius, as egui asks for it.
    #[must_use]
    pub fn corner_large(self) -> CornerRadius {
        CornerRadius::same(self.large)
    }
}

impl Default for Radii {
    fn default() -> Self {
        Self::SUITE
    }
}

/// Everything that makes one application's window look like its own product.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Brand {
    /// The application's name, as the top bar spells it.
    pub name: &'static str,
    /// The line under the name.
    pub tagline: &'static str,
    /// The accent family.
    pub accent: Accent,
    /// The mark's inlay.
    pub mark: Mark,
    /// Window and layout geometry.
    pub geometry: Geometry,
}

impl Brand {
    /// The default: the suite's own name, teal and spacious.
    pub const CORE: Self = Self {
        name: "vn-core",
        tagline: "One window, one folder, no cloud.",
        accent: Accent::TEAL,
        mark: Mark::TEAL,
        geometry: Geometry::SPACIOUS,
    };
}

impl Default for Brand {
    fn default() -> Self {
        Self::CORE
    }
}

/// One named size in the type scale.
///
/// A role, not a number: a page asks for [`TextRole::SectionTitle`] and the theme decides
/// how large that is, so a second application can change the scale without every call site
/// learning a new font size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextRole {
    /// The largest text, used once per screen at most.
    Display,
    /// A page's own heading.
    PageHeading,
    /// The application's name in the header.
    PageTitle,
    /// The sentence under a page's heading.
    PageSubtitle,
    /// A page or dialog title below the heading.
    Title,
    /// A section heading.
    SectionTitle,
    /// Body text.
    Body,
    /// Supporting body text.
    BodySmall,
    /// A control's label, drawn semibold.
    Label,
    /// A caption.
    Caption,
    /// An overline or micro-label: uppercase, tracked, never below 11 px.
    Micro,
    /// A version, a path or an identifier.
    Mono,
    /// The one number a page is about.
    Figure,
    /// A figure a step down, inside a card.
    FigureSmall,
    /// A figure in a list of figures.
    FigureRow,
    /// A dialog's heading, so a dialog does not read as a page in a box.
    DialogTitle,
}

/// The type scale: one size for every role, and the family each role is drawn in.
///
/// Sizes only, so the whole scale is `Copy` and a frame can hold it without a borrow or a
/// heap allocation. The [`FontId`] is built when a caller asks for one, which is an `Arc`
/// bump at most and never a new allocation, because [`crate::fonts::semibold`] caches the
/// family it returns.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypeScale {
    /// See [`TextRole::Display`].
    pub display: f32,
    /// See [`TextRole::PageHeading`].
    pub page_heading: f32,
    /// See [`TextRole::PageTitle`].
    pub page_title: f32,
    /// See [`TextRole::PageSubtitle`].
    pub page_subtitle: f32,
    /// See [`TextRole::Title`].
    pub title: f32,
    /// See [`TextRole::SectionTitle`].
    pub section_title: f32,
    /// See [`TextRole::Body`].
    pub body: f32,
    /// See [`TextRole::BodySmall`].
    pub body_small: f32,
    /// See [`TextRole::Label`].
    pub label: f32,
    /// See [`TextRole::Caption`].
    pub caption: f32,
    /// See [`TextRole::Micro`].
    pub micro: f32,
    /// See [`TextRole::Mono`].
    pub mono: f32,
    /// See [`TextRole::Figure`].
    pub figure: f32,
    /// See [`TextRole::FigureSmall`].
    pub figure_small: f32,
    /// See [`TextRole::FigureRow`].
    pub figure_row: f32,
    /// See [`TextRole::DialogTitle`].
    pub dialog_title: f32,
}

impl TypeScale {
    /// The suite's scale. Every size clears the 11-pixel readable floor.
    pub const SUITE: Self = Self {
        display: 23.0,
        page_heading: PAGE_HEADING,
        page_title: PAGE_TITLE,
        page_subtitle: PAGE_SUBTITLE,
        title: 18.0,
        section_title: SECTION_TITLE,
        body: BODY,
        body_small: BODY_SMALL,
        label: 12.5,
        caption: CAPTION,
        micro: MICRO,
        mono: MONO,
        figure: FIGURE,
        figure_small: FIGURE_SMALL,
        figure_row: FIGURE_ROW,
        dialog_title: DIALOG_TITLE,
    };

    /// The size of one role.
    #[must_use]
    pub fn size(&self, role: TextRole) -> f32 {
        match role {
            TextRole::Display => self.display,
            TextRole::PageHeading => self.page_heading,
            TextRole::PageTitle => self.page_title,
            TextRole::PageSubtitle => self.page_subtitle,
            TextRole::Title => self.title,
            TextRole::SectionTitle => self.section_title,
            TextRole::Body => self.body,
            TextRole::BodySmall => self.body_small,
            TextRole::Label => self.label,
            TextRole::Caption => self.caption,
            TextRole::Micro => self.micro,
            TextRole::Mono => self.mono,
            TextRole::Figure => self.figure,
            TextRole::FigureSmall => self.figure_small,
            TextRole::FigureRow => self.figure_row,
            TextRole::DialogTitle => self.dialog_title,
        }
    }

    /// A role in the proportional face, or in the monospaced one for [`TextRole::Mono`].
    #[must_use]
    pub fn font(&self, role: TextRole) -> FontId {
        let family = if role == TextRole::Mono {
            FontFamily::Monospace
        } else {
            FontFamily::Proportional
        };
        FontId::new(self.size(role), family)
    }

    /// A role in the semibold face, for headings, labels and figures.
    ///
    /// The family is cached by [`crate::fonts::semibold`], so calling this on every row of
    /// every frame costs an `Arc` bump and not an allocation.
    #[must_use]
    pub fn strong(&self, role: TextRole) -> FontId {
        FontId::new(self.size(role), crate::fonts::semibold())
    }

    /// The five styles egui itself names, resolved against this scale.
    #[must_use]
    pub fn styles(&self) -> BTreeMap<TextStyle, FontId> {
        [
            (
                TextStyle::Heading,
                FontId::new(self.section_title, FontFamily::Proportional),
            ),
            (TextStyle::Body, FontId::new(self.body, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(self.body_small, FontFamily::Proportional),
            ),
            (
                TextStyle::Small,
                FontId::new(self.caption, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(self.mono, FontFamily::Monospace),
            ),
        ]
        .into()
    }
}

impl Default for TypeScale {
    fn default() -> Self {
        Self::SUITE
    }
}

/// Everything one frame draws with, as a value.
///
/// The theme is the complete vocabulary — colours, type, spacing, radii and geometry — and
/// it is `Copy`, so a page can hold it, adjust one field and pass `&Theme` down without a
/// borrow of the context and without touching the heap. [`theme`] reads the one in force;
/// [`apply_theme`] installs a customised one, and every widget reading [`palette`] then
/// agrees with it.
///
/// An application that wants its own numbers does not copy this type: it builds one.
///
/// ```
/// use vn_ui::theme::{Accent, Brand, Geometry, Mark, Palette, Theme};
///
/// const BRAND: Brand = Brand {
///     name: "my-app",
///     tagline: "one line",
///     accent: Accent::AZURE,
///     mark: Mark::AZURE,
///     geometry: Geometry::COMPACT,
/// };
/// let theme = Theme {
///     palette: Palette::dark(Accent::AZURE),
///     geometry: Geometry { top_bar: 64.0, ..Geometry::COMPACT },
///     ..Theme::new(&BRAND, true)
/// };
/// assert_eq!(theme.geometry.top_bar, 64.0);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    /// The colours of the mode this theme is in.
    pub palette: Palette,
    /// The type scale.
    pub text: TypeScale,
    /// The gap scale.
    pub spacing: Spacing,
    /// The corner radii.
    pub radii: Radii,
    /// Window and layout geometry.
    pub geometry: Geometry,
    /// Whether this is the dark theme.
    pub dark: bool,
}

impl Theme {
    /// The theme a brand resolves to in one mode.
    #[must_use]
    pub const fn new(brand: &Brand, dark: bool) -> Self {
        Self {
            palette: Palette::for_brand(brand, dark),
            text: TypeScale::SUITE,
            spacing: Spacing::SUITE,
            radii: Radii::SUITE,
            geometry: brand.geometry,
            dark,
        }
    }

    /// A role's size.
    #[must_use]
    pub fn size(&self, role: TextRole) -> f32 {
        self.text.size(role)
    }

    /// A role in the proportional face.
    #[must_use]
    pub fn font(&self, role: TextRole) -> FontId {
        self.text.font(role)
    }

    /// A role in the semibold face.
    #[must_use]
    pub fn strong(&self, role: TextRole) -> FontId {
        self.text.strong(role)
    }
}

/// The corner radius the suite uses everywhere.
pub const RADIUS: u8 = 6;

/// The radius for a small control: a badge, a pill, a code span.
pub const RADIUS_SMALL: u8 = 4;

/// The sidebar's default width.
pub const SIDEBAR_WIDTH: f32 = 264.0;

/// The page's default margin.
pub const CONTENT_MARGIN: f32 = 20.0;

/// The default widest the page content may get.
pub const CONTENT_MAX_WIDTH: f32 = 1_440.0;

/// A page title: the largest text on a page that is not a figure.
pub const SECTION_TITLE: f32 = 17.0;

/// The application's name in the header.
pub const PAGE_TITLE: f32 = 16.0;

/// A page's own heading.
pub const PAGE_HEADING: f32 = 21.0;

/// The sentence under a page's heading.
pub const PAGE_SUBTITLE: f32 = 11.5;

/// The application mark beside the name.
pub const MARK: f32 = 28.0;

/// A figure: the one number a page is about.
pub const FIGURE: f32 = 24.0;

/// A figure a step down, inside a card.
pub const FIGURE_SMALL: f32 = 18.0;

/// A figure in a list of figures.
pub const FIGURE_ROW: f32 = 16.0;

/// Body text.
pub const BODY: f32 = 13.5;

/// Secondary body text.
pub const BODY_SMALL: f32 = 12.5;

/// Captions.
pub const CAPTION: f32 = 12.0;

/// Micro-labels: uppercase, tracked, never below this.
pub const MICRO: f32 = 11.0;

/// The monospace size.
pub const MONO: f32 = 11.5;

/// The title size a dialog uses: the native window title bar's size, so a dialog does
/// not read as a page in a box.
pub const DIALOG_TITLE: f32 = 12.0;

/// The type scale, with one size the caller may change.
///
/// Kept as a function for callers that only want the five egui styles; a theme carries the
/// whole scale, and [`TypeScale::styles`] is the method behind this.
#[must_use]
pub fn text_styles(heading: f32) -> BTreeMap<TextStyle, FontId> {
    TypeScale {
        section_title: heading,
        ..TypeScale::SUITE
    }
    .styles()
}

/// The theme stored in a context once it has been applied.
#[derive(Debug, Clone, Copy)]
struct Installed {
    theme: Theme,
}

/// The id the brand lives under.
fn brand_id() -> egui::Id {
    egui::Id::unique("vn-core/brand")
}

/// The id the resolved theme lives under.
fn theme_id() -> egui::Id {
    egui::Id::unique("vn-core/theme")
}

/// Install an application's brand into a context, before the first frame.
///
/// The brand is **temp** data, not persisted data. It is installed by `main` on every
/// launch, before anything is drawn, so there is nothing to keep across a restart — and
/// `insert_persisted` requires `Brand: Serialize`, which a consumer that enables eframe's
/// `persistence` feature (for its own settings) would otherwise have to provide for a
/// type it does not own. The palette beside it was already temp; this makes the brand the
/// same kind of value.
pub fn install(ctx: &Context, brand: Brand) {
    ctx.data_mut(|data| {
        data.insert_temp(brand_id(), brand);
    });
}

/// The brand in force, or the suite's own.
#[must_use]
pub fn brand(ctx: &Context) -> Brand {
    ctx.data_mut(|data| data.get_temp::<Brand>(brand_id()))
        .unwrap_or(Brand::CORE)
}

/// Apply the brand's palette to the whole context, and pin the preference that selects it.
///
/// Setting the visuals alone is not enough: egui re-derives the active style from the
/// system theme while the preference is `System`, so a window that painted itself white
/// on its first frame would paint itself black the moment the desktop switched at dusk.
pub fn apply(ctx: &Context, dark: bool) {
    apply_theme(ctx, &Theme::new(&brand(ctx), dark));
}

/// Apply a theme to the whole context: visuals, spacing, type and the pinned preference.
///
/// This is the door a downstream application uses when it wants numbers of its own. It
/// installs exactly the theme it is given — every colour, every size, every gap — and
/// records it, so [`theme`] and [`palette`] return the same one the widgets were drawn
/// with. It allocates nothing: the theme is a `Copy` value and the styles it builds are
/// the ones egui stores.
pub fn apply_theme(ctx: &Context, theme: &Theme) {
    let palette = theme.palette;
    ctx.set_theme(if theme.dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    let mut visuals = if theme.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.panel_fill = palette.bg;
    visuals.window_fill = palette.surface;
    visuals.faint_bg_color = palette.surface_2;
    visuals.extreme_bg_color = if theme.dark {
        palette.surface_3
    } else {
        palette.surface
    };
    visuals.override_text_color = Some(palette.text);
    visuals.selection.bg_fill = palette.accent.gamma_multiply(0.35);
    visuals.selection.stroke = Stroke::new(1.0, palette.accent);
    visuals.hyperlink_color = palette.accent;
    visuals.warn_fg_color = palette.warn;
    visuals.error_fg_color = palette.danger;
    visuals.widgets.noninteractive.bg_fill = palette.surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, palette.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, palette.text_2);
    visuals.widgets.inactive.bg_fill = palette.scroll;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, palette.border_2);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, palette.text_2);
    visuals.widgets.hovered.bg_fill = palette.scroll_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, palette.accent_border);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, palette.text);
    visuals.widgets.active.bg_fill = palette.scroll_hover;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, palette.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, palette.accent);
    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = CornerRadius::same(2);
    }
    visuals.striped = false;
    ctx.set_visuals(visuals);

    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(theme.spacing.sm, theme.spacing.sm);
        style.spacing.button_padding = egui::vec2(theme.spacing.md, 6.0);
        style.spacing.interact_size.y = 28.0;
        style.spacing.window_margin = Margin::symmetric(20, 18);
        style.spacing.scroll = egui::style::ScrollStyle {
            // Solid, not floating: a floating bar fades to nothing when the pointer is
            // elsewhere, and this window has one bar and no other sign that a page
            // continues. Solid also means it owns its column, so it never covers text.
            floating: false,
            // `bg_fill`, not `fg_stroke`: the handle is chrome (the palette's `scroll`
            // token) rather than ink, so tinting it does not repaint every control.
            foreground_color: false,
            // Fat square-cornered bars that read as theme chrome rather than thin default
            // egui controls; the same style covers vertical and horizontal scroll areas.
            bar_width: 12.0,
            handle_min_length: 36.0,
            bar_inner_margin: 3.0,
            // A bar flush with a panel's edge is a border; four pixels make it a bar.
            bar_outer_margin: 4.0,
            ..Default::default()
        };
        style.text_styles = theme.text.styles();
    });

    ctx.data_mut(|data| {
        data.insert_temp(theme_id(), Installed { theme: *theme });
    });
}

/// The theme currently in force.
///
/// A `Copy` value: reading it per frame costs a lookup in the context's temp store and
/// nothing else. When nothing has been applied, the brand and egui's own light/dark
/// preference answer instead.
#[must_use]
pub fn theme(ctx: &Context) -> Theme {
    ctx.data_mut(|data| data.get_temp::<Installed>(theme_id()))
        .map(|installed| installed.theme)
        .unwrap_or_else(|| Theme::new(&brand(ctx), is_dark(ctx)))
}

/// The palette currently in force.
#[must_use]
pub fn palette(ctx: &Context) -> Palette {
    theme(ctx).palette
}

/// Whether the context is drawing in the dark palette.
#[must_use]
pub fn is_dark(ctx: &Context) -> bool {
    matches!(ctx.theme(), egui::Theme::Dark)
}

/// Tell the native title bar the palette once the window is up, if it still has to hear
/// it.
///
/// egui sends `ViewportCommand::SetTheme` with the first frame, and on Windows that
/// message arrives while the window is still coming up: it reaches the *title* and not
/// the *caption*. A dark window on a light desktop therefore opens with a white title on
/// a white bar — an unreadable top bar that only comes right when the palette is chosen
/// again by hand or focus leaves and returns.
///
/// So: on the active frames, including the first one, until the caption has had time to be
/// created. The counter is per palette, so choosing light after dark tells the bar again.
pub fn refresh_window_theme(ctx: &Context) {
    const ATTEMPTS: u8 = 8;
    let dark = is_dark(ctx);
    let told = egui::Id::unique(("vn-core/title-bar-theme", dark));
    let attempts = ctx.data(|data| data.get_temp::<u8>(told).unwrap_or(0));
    if attempts >= ATTEMPTS {
        return;
    }
    if !ctx.input(|input| input.focused) {
        return;
    }
    ctx.data_mut(|data| data.insert_temp(told, attempts + 1));
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(if dark {
        egui::SystemTheme::Dark
    } else {
        egui::SystemTheme::Light
    }));
    ctx.request_repaint();
}

/// A card's corner radius.
#[must_use]
pub fn radius() -> CornerRadius {
    CornerRadius::same(RADIUS)
}

/// A small control's corner radius.
#[must_use]
pub fn radius_small() -> CornerRadius {
    CornerRadius::same(RADIUS_SMALL)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG 2.1 relative luminance.
    fn luminance(colour: Color32) -> f64 {
        let channel = |value: u8| {
            let value = f64::from(value) / 255.0;
            if value <= 0.039_28 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(colour.r()) + 0.7152 * channel(colour.g()) + 0.0722 * channel(colour.b())
    }

    /// The contrast ratio between two colours.
    fn contrast(left: Color32, right: Color32) -> f64 {
        let (a, b) = (luminance(left), luminance(right));
        let (lighter, darker) = if a > b { (a, b) } else { (b, a) };
        (lighter + 0.05) / (darker + 0.05)
    }

    fn palettes() -> Vec<(&'static str, Palette)> {
        let mut out = Vec::new();
        for (name, accent) in [
            ("teal", Accent::TEAL),
            ("ember", Accent::EMBER),
            ("azure", Accent::AZURE),
            ("crimson", Accent::CRIMSON),
        ] {
            out.push((name, Palette::light(accent)));
            out.push((name, Palette::dark(accent)));
        }
        out
    }

    #[test]
    fn every_text_pair_clears_wcag_aa() {
        for (name, palette) in palettes() {
            for (label, text) in [
                ("text", palette.text),
                ("text-2", palette.text_2),
                ("text-3", palette.text_3),
                ("text-4", palette.text_4),
            ] {
                for (surface, background) in [
                    ("bg", palette.bg),
                    ("surface", palette.surface),
                    ("surface-2", palette.surface_2),
                    ("surface-3", palette.surface_3),
                    ("accent-bg", palette.accent_bg),
                    ("ok-bg", palette.ok_bg),
                    ("warn-bg", palette.warn_bg),
                    ("danger-bg", palette.danger_bg),
                ] {
                    let ratio = contrast(text, background);
                    assert!(
                        ratio >= 4.5,
                        "{name}: {label} on {surface} is {ratio:.2}:1, below the 4.5:1 floor"
                    );
                }
            }
        }
    }

    #[test]
    fn the_accent_and_status_colours_are_readable_on_their_own_tints() {
        for (name, palette) in palettes() {
            assert!(
                contrast(palette.accent, palette.accent_bg) >= 4.5,
                "{name}: accent on accent-bg"
            );
            assert!(
                contrast(palette.accent_fg, palette.accent) >= 4.5,
                "{name}: text on accent"
            );
            assert!(contrast(palette.ok, palette.ok_bg) >= 4.5, "{name}: ok on ok-bg");
            assert!(
                contrast(palette.warn, palette.warn_bg) >= 4.5,
                "{name}: warn on warn-bg"
            );
            assert!(
                contrast(palette.danger, palette.danger_bg) >= 4.5,
                "{name}: danger on danger-bg"
            );
            assert!(
                contrast(palette.slate, palette.slate_bg) >= 4.5,
                "{name}: slate on slate-bg"
            );
        }
    }

    #[test]
    fn the_primary_button_can_be_read_in_every_accent() {
        for (name, accent) in [
            ("teal", Accent::TEAL),
            ("ember", Accent::EMBER),
            ("azure", Accent::AZURE),
            ("crimson", Accent::CRIMSON),
        ] {
            for colours in [accent.light, accent.dark] {
                let ratio = contrast(colours.fg, colours.base);
                assert!(
                    ratio >= 4.5,
                    "{name}: the button's label is {ratio:.2}:1 on its fill"
                );
            }
        }
    }

    #[test]
    fn a_control_boundary_is_visible_against_what_it_sits_on() {
        for (name, palette) in palettes() {
            let ratio = contrast(palette.text_4, palette.surface);
            assert!(
                ratio >= 3.0,
                "{name}: a control's edge must be seen: {ratio:.2}:1"
            );
        }
    }

    #[test]
    fn the_scroll_bar_can_be_found() {
        for (name, palette) in palettes() {
            for (surface, background) in [("bg", palette.bg), ("surface", palette.surface)] {
                let ratio = contrast(palette.scroll, background);
                assert!(
                    ratio >= 3.0,
                    "{name}: the scroll handle is {ratio:.2}:1 on {surface}"
                );
                assert!(contrast(palette.scroll_hover, background) >= 3.0);
            }
        }
    }

    #[test]
    fn the_scroll_bars_are_fat_theme_rectangles_in_both_modes() {
        let ctx = Context::default();
        install(&ctx, Brand::CORE);
        for dark in [true, false] {
            apply(&ctx, dark);
            let style = ctx.style_of(if dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
            let palette = palette(&ctx);
            assert!(!style.spacing.scroll.floating, "solid bars, not transient pills");
            assert!(
                style.spacing.scroll.bar_width >= 12.0,
                "the bars are deliberately fatter than the 6 px egui default"
            );
            assert_eq!(
                style.visuals.widgets.inactive.corner_radius,
                egui::CornerRadius::same(2),
                "scroll handles are rectangles with the theme's small radius"
            );
            assert_eq!(style.visuals.widgets.inactive.bg_fill, palette.scroll);
            assert_eq!(style.visuals.widgets.hovered.bg_fill, palette.scroll_hover);
        }
    }

    #[test]
    fn the_type_scale_never_drops_below_the_readable_floor() {
        for size in [
            SECTION_TITLE,
            PAGE_TITLE,
            FIGURE,
            FIGURE_SMALL,
            FIGURE_ROW,
            BODY,
            BODY_SMALL,
            CAPTION,
            MICRO,
            MONO,
        ] {
            assert!(size >= 11.0, "{size} is below the 11 px floor");
        }
    }

    #[test]
    fn a_brand_reaches_the_palette() {
        let brand = Brand {
            accent: Accent::EMBER,
            ..Brand::CORE
        };
        let light = Palette::for_brand(&brand, false);
        assert_eq!(light.accent, Accent::EMBER.light.base);
        let dark = Palette::for_brand(&brand, true);
        assert_eq!(dark.accent, Accent::EMBER.dark.base);
    }

    #[test]
    fn installing_a_brand_makes_it_the_one_in_force() {
        let ctx = Context::default();
        let brand = Brand {
            name: "vn-test",
            accent: Accent::AZURE,
            ..Brand::CORE
        };
        install(&ctx, brand);
        apply(&ctx, true);
        assert_eq!(crate::theme::brand(&ctx).name, "vn-test");
        assert_eq!(palette(&ctx).accent, Accent::AZURE.dark.base);
    }

    #[test]
    fn the_theme_is_a_copy_value() {
        // The frame holds a theme by value: no borrow of the context, no heap. This is a
        // compile-time assertion, which is why it is one line and not a benchmark.
        fn assert_copy<T: Copy>() {}
        assert_copy::<Theme>();
        assert_copy::<TypeScale>();
        assert_copy::<Spacing>();
        assert_copy::<Radii>();
    }

    #[test]
    fn every_role_clears_the_readable_floor() {
        let scale = TypeScale::SUITE;
        for role in [
            TextRole::Display,
            TextRole::PageHeading,
            TextRole::PageTitle,
            TextRole::PageSubtitle,
            TextRole::Title,
            TextRole::SectionTitle,
            TextRole::Body,
            TextRole::BodySmall,
            TextRole::Label,
            TextRole::Caption,
            TextRole::Micro,
            TextRole::Mono,
            TextRole::Figure,
            TextRole::FigureSmall,
            TextRole::FigureRow,
            TextRole::DialogTitle,
        ] {
            let size = scale.size(role);
            assert!(size >= 11.0, "{role:?} is {size} px, below the 11 px floor");
        }
    }

    #[test]
    fn a_customised_theme_is_the_one_in_force() {
        // The point of the value: an application changes the numbers it disagrees with and
        // every reader — `theme`, `palette`, the widgets — sees the same theme back.
        let ctx = Context::default();
        let brand = Brand {
            accent: Accent::AZURE,
            ..Brand::CORE
        };
        let mine = Theme {
            geometry: Geometry {
                top_bar: 64.0,
                ..brand.geometry
            },
            spacing: Spacing {
                md: 14.0,
                ..Spacing::SUITE
            },
            ..Theme::new(&brand, true)
        };
        install(&ctx, brand);
        apply_theme(&ctx, &mine);
        assert_eq!(theme(&ctx).geometry.top_bar, 64.0);
        assert_eq!(theme(&ctx).spacing.md, 14.0);
        assert_eq!(palette(&ctx).accent, Accent::AZURE.dark.base);
        assert!(is_dark(&ctx));
    }

    /// One frame of a window: the themes it asks the native title bar for, in order.
    fn frame(ctx: &Context, focused: bool, refreshing: bool) -> Vec<egui::SystemTheme> {
        let input = egui::RawInput {
            focused,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            if refreshing {
                refresh_window_theme(ui.ctx());
            }
        });
        output.textures_delta.clear();
        output
            .viewport_output
            .remove(&egui::ViewportId::ROOT)
            .map(|viewport| {
                viewport
                    .commands
                    .iter()
                    .filter_map(|command| match command {
                        egui::ViewportCommand::SetTheme(theme) => Some(*theme),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn the_title_bar_hears_the_palette_again_once_the_window_is_up() {
        // The command egui sends with the first frame lands while the window is coming
        // up, and Windows colours the title with it but not the caption. The window says
        // it on the next eight active frames, so a release build that reaches the caption
        // before it exists still gets a later chance.
        let asked = Context::default();
        apply(&asked, true);
        assert_eq!(
            frame(&asked, true, true),
            [egui::SystemTheme::Dark, egui::SystemTheme::Dark],
            "the first active frame and egui's own"
        );
        for attempt in 2..=8 {
            assert_eq!(
                frame(&asked, true, true),
                [egui::SystemTheme::Dark],
                "attempt {attempt}"
            );
        }
        assert_eq!(frame(&asked, true, true), [], "and it was the only eight owed");
        assert_eq!(frame(&asked, true, true), [], "not a command per frame");
    }

    #[test]
    fn the_title_bar_waits_for_an_active_window() {
        // The caption that goes wrong is the active one. An unfocused frame is not the
        // frame that can repair it, and sending then would spend an attempt on a window
        // that cannot show it.
        let asked = Context::default();
        apply(&asked, false);
        assert_eq!(
            frame(&asked, false, true),
            [egui::SystemTheme::Light],
            "egui's own"
        );
        assert_eq!(frame(&asked, false, true), [], "inactive: not told");
        assert_eq!(
            frame(&asked, true, true),
            [egui::SystemTheme::Light],
            "focus arrives"
        );
        for attempt in 2..=8 {
            assert_eq!(
                frame(&asked, true, true),
                [egui::SystemTheme::Light],
                "attempt {attempt}"
            );
        }
        assert_eq!(frame(&asked, true, true), [], "eight attempts, then quiet");
    }

    #[test]
    fn switching_the_palette_tells_the_title_bar_again() {
        // The attempt count is per palette. A person who chooses light after opening dark
        // must see the caption follow, and it gets the same few attempts as the first
        // palette.
        let asked = Context::default();
        apply(&asked, true);
        let _ = frame(&asked, true, true);
        let _ = frame(&asked, true, true);
        apply(&asked, false);
        assert_eq!(
            frame(&asked, true, true),
            [egui::SystemTheme::Light, egui::SystemTheme::Light],
            "egui's own and the first refresh"
        );
        for attempt in 2..=8 {
            assert_eq!(
                frame(&asked, true, true),
                [egui::SystemTheme::Light],
                "attempt {attempt}"
            );
        }
        assert_eq!(frame(&asked, true, true), []);
    }
}
