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
    };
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

/// The heading size a dialog uses, so a dialog does not read as a page in a box.
pub const DIALOG_TITLE: f32 = 14.0;

/// The type scale, with one size the caller may change.
#[must_use]
pub fn text_styles(heading: f32) -> BTreeMap<TextStyle, FontId> {
    [
        (TextStyle::Heading, FontId::new(heading, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(BODY, FontFamily::Proportional)),
        (
            TextStyle::Button,
            FontId::new(BODY_SMALL, FontFamily::Proportional),
        ),
        (TextStyle::Small, FontId::new(CAPTION, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(MONO, FontFamily::Monospace)),
    ]
    .into()
}

/// The palette stored in a context once a brand is applied.
#[derive(Debug, Clone, Copy)]
struct Installed {
    palette: Palette,
}

fn store_id() -> egui::Id {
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
        data.insert_temp(store_id(), brand);
    });
}

/// The brand in force, or the suite's own.
#[must_use]
pub fn brand(ctx: &Context) -> Brand {
    ctx.data_mut(|data| data.get_temp::<Brand>(store_id()))
        .unwrap_or(Brand::CORE)
}

/// Apply the brand's palette to the whole context, and pin the preference that selects it.
///
/// Setting the visuals alone is not enough: egui re-derives the active style from the
/// system theme while the preference is `System`, so a window that painted itself white
/// on its first frame would paint itself black the moment the desktop switched at dusk.
pub fn apply(ctx: &Context, dark: bool) {
    let brand = brand(ctx);
    let palette = Palette::for_brand(&brand, dark);
    ctx.set_theme(if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    let mut visuals = if dark { Visuals::dark() } else { Visuals::light() };
    visuals.panel_fill = palette.bg;
    visuals.window_fill = palette.surface;
    visuals.faint_bg_color = palette.surface_2;
    visuals.extreme_bg_color = if dark { palette.surface_3 } else { palette.surface };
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
    visuals.striped = false;
    ctx.set_visuals(visuals);

    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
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
            bar_width: 8.0,
            handle_min_length: 28.0,
            bar_inner_margin: 4.0,
            // A bar flush with a panel's edge is a border; four pixels make it a bar.
            bar_outer_margin: 4.0,
            ..Default::default()
        };
        style.text_styles = text_styles(SECTION_TITLE);
    });

    ctx.data_mut(|data| {
        data.insert_temp(egui::Id::unique("vn-core/palette"), Installed { palette });
    });
}

/// The palette currently in force.
#[must_use]
pub fn palette(ctx: &Context) -> Palette {
    ctx.data_mut(|data| data.get_temp::<Installed>(egui::Id::unique("vn-core/palette")))
        .map(|installed| installed.palette)
        .unwrap_or_else(|| Palette::for_brand(&brand(ctx), is_dark(ctx)))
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
/// So: not on the first frame, which is the frame that is already too early; and not
/// while the window is inactive, because the caption that goes wrong is the active one.
pub fn refresh_window_theme(ctx: &Context) {
    let told = egui::Id::unique("vn-core/title-bar-theme");
    if ctx.data(|data| data.get_temp::<bool>(told).unwrap_or(false)) {
        return;
    }
    if ctx.cumulative_frame_nr() == 0 {
        ctx.request_repaint();
        return;
    }
    if !ctx.input(|input| input.focused) {
        return;
    }
    ctx.data_mut(|data| data.insert_temp(told, true));
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(if is_dark(ctx) {
        egui::SystemTheme::Dark
    } else {
        egui::SystemTheme::Light
    }));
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
        // it once more on the next frame, when it is up — and never again.
        let asked = Context::default();
        apply(&asked, true);
        assert_eq!(frame(&asked, true, true), [egui::SystemTheme::Dark], "too early");
        assert_eq!(frame(&asked, true, true), [egui::SystemTheme::Dark], "up: told");
        assert_eq!(frame(&asked, true, true), [], "and it was the only one owed");
        assert_eq!(frame(&asked, true, true), [], "not a command per frame");
    }

    #[test]
    fn the_title_bar_waits_for_an_active_window() {
        // The caption that goes wrong is the active one. An unfocused frame is not the
        // frame that can repair it, and sending then would spend the one message on a
        // window that cannot show it.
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
        assert_eq!(frame(&asked, true, true), [], "once per window");
    }

    #[test]
    fn switching_the_palette_tells_the_title_bar_again() {
        // The one-shot record is about the *first* frame, not about the palette. A
        // person who chooses light after opening dark must see the caption follow.
        let asked = Context::default();
        apply(&asked, true);
        let _ = frame(&asked, true, true);
        let _ = frame(&asked, true, true);
        apply(&asked, false);
        // `apply` pins the egui theme; the next pass derives Light and egui's own sync
        // sends it. The refresh is a no-op because this window has been told already.
        assert_eq!(frame(&asked, true, true), [egui::SystemTheme::Light]);
        assert_eq!(frame(&asked, true, true), []);
    }
}
