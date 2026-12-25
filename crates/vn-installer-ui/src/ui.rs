//! The shared visual system: palette, typography, vector icons and a few small widgets.
//!
//! Both themes are defined here and nowhere else. The rest of the UI only consumes `Palette`,
//! `Weight` and the helpers below, so a colour or typography change is made once.

use std::sync::Arc;

use egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, FontId, Key,
    Margin, Painter, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, TextStyle, Ui,
    Vec2 as V2, WidgetInfo, text::LayoutJob,
};

const FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/SchibstedGrotesk-Variable.ttf");

/// The four weights used by the mockup. Each gets its own variation of the same font.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Weight {
    Regular,
    Medium,
    Semibold,
    Bold,
}

impl Weight {
    fn key(self) -> &'static str {
        match self {
            Self::Regular => "Schibsted Grotesk 450",
            Self::Medium => "Schibsted Grotesk 570",
            Self::Semibold => "Schibsted Grotesk 620",
            Self::Bold => "Schibsted Grotesk 690",
        }
    }

    fn variation(self) -> f32 {
        match self {
            Self::Regular => 450.0,
            Self::Medium => 570.0,
            Self::Semibold => 620.0,
            Self::Bold => 690.0,
        }
    }

    pub(crate) fn family(self) -> FontFamily {
        FontFamily::Name(self.key().into())
    }

    pub(crate) fn font(self, size: f32) -> FontId {
        FontId::new(size, self.family())
    }
}

/// Colours for one theme. Values mirror the CSS mockup's tokens.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Palette {
    pub(crate) dark: bool,
    pub(crate) bg: Color32,
    pub(crate) sidebar: Color32,
    pub(crate) surface: Color32,
    pub(crate) surface_hover: Color32,
    pub(crate) selected_bg: Color32,
    pub(crate) selected_border: Color32,
    pub(crate) text: Color32,
    pub(crate) text_muted: Color32,
    pub(crate) text_faint: Color32,
    pub(crate) line: Color32,
    pub(crate) line_strong: Color32,
    pub(crate) accent: Color32,
    pub(crate) accent_text: Color32,
    pub(crate) accent_soft: Color32,
    pub(crate) accent_border: Color32,
    pub(crate) action_bg: Color32,
    pub(crate) action_hover: Color32,
    pub(crate) action_fg: Color32,
    pub(crate) ghost_bg: Color32,
    pub(crate) disabled_bg: Color32,
    pub(crate) led: Color32,
    pub(crate) led_halo: Color32,
    pub(crate) green: Color32,
    pub(crate) green_halo: Color32,
    pub(crate) warn: Color32,
    pub(crate) error: Color32,
    pub(crate) preview_bg: Color32,
    pub(crate) preview_line: Color32,
}

fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb(
        ((hex >> 16) & 0xff) as u8,
        ((hex >> 8) & 0xff) as u8,
        (hex & 0xff) as u8,
    )
}

impl Palette {
    pub(crate) fn for_dark(dark: bool) -> Self {
        if dark {
            Self {
                dark: true,
                bg: rgb(0x10130f),
                sidebar: rgb(0x121612),
                surface: rgb(0x171c17),
                surface_hover: rgb(0x1d241d),
                selected_bg: rgb(0x202820),
                selected_border: rgb(0x3c483b),
                text: rgb(0xeeeadf),
                text_muted: rgb(0xaeb3a5),
                text_faint: rgb(0x8d9586),
                line: rgb(0x293129),
                line_strong: rgb(0x3a4539),
                accent: rgb(0xe8b15a),
                accent_text: rgb(0xf2c474),
                accent_soft: Color32::from_rgba_unmultiplied(232, 177, 90, 31),
                accent_border: Color32::from_rgba_unmultiplied(232, 177, 90, 71),
                action_bg: rgb(0xe8b45d),
                action_hover: rgb(0xf2c370),
                action_fg: rgb(0x1c1509),
                ghost_bg: rgb(0x171c17),
                disabled_bg: rgb(0x151915),
                led: rgb(0xf2b95c),
                led_halo: Color32::from_rgba_unmultiplied(242, 185, 92, 43),
                green: rgb(0x86cfa4),
                green_halo: Color32::from_rgba_unmultiplied(134, 207, 164, 38),
                warn: rgb(0xe7b04b),
                error: rgb(0xf07a7a),
                preview_bg: rgb(0x0b0e0c),
                preview_line: Color32::from_rgba_unmultiplied(236, 229, 209, 26),
            }
        } else {
            Self {
                dark: false,
                bg: rgb(0xf5f1e8),
                sidebar: rgb(0xeee9df),
                surface: rgb(0xfbf9f3),
                surface_hover: rgb(0xf1ede3),
                selected_bg: rgb(0xfffdf8),
                selected_border: rgb(0xc9bda7),
                text: rgb(0x1b2018),
                text_muted: rgb(0x565e52),
                text_faint: rgb(0x5c6357),
                line: rgb(0xdbd4c5),
                line_strong: rgb(0xbdb4a1),
                accent: rgb(0x9d5f16),
                accent_text: rgb(0x78470e),
                accent_soft: rgb(0xf5e7cf),
                accent_border: rgb(0xe0cba6),
                action_bg: rgb(0x21261f),
                action_hover: rgb(0x2e352b),
                action_fg: rgb(0xf8f4e8),
                ghost_bg: rgb(0xfaf8f2),
                disabled_bg: rgb(0xedeae0),
                led: rgb(0xb6741d),
                led_halo: Color32::from_rgba_unmultiplied(182, 116, 29, 36),
                green: rgb(0x2a7042),
                green_halo: Color32::from_rgba_unmultiplied(46, 122, 73, 36),
                warn: rgb(0x9a5a00),
                error: rgb(0xb33030),
                preview_bg: rgb(0x141914),
                preview_line: Color32::from_rgba_unmultiplied(255, 248, 230, 31),
            }
        }
    }
}

/// Install the typeface and both theme variants into egui.
pub(crate) fn configure(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    for weight in [Weight::Regular, Weight::Medium, Weight::Semibold, Weight::Bold] {
        let mut font = FontData::from_static(FONT_BYTES);
        font.tweak.coords = egui::epaint::text::VariationCoords::new([(b"wght", weight.variation())]);
        fonts.font_data.insert(weight.key().to_owned(), Arc::new(font));
        let mut family = vec![weight.key().to_owned()];
        family.extend(fallback.iter().cloned());
        fonts.families.insert(weight.family(), family);
    }
    if let Some(regular) = fonts.families.get(&Weight::Regular.family()).cloned() {
        fonts.families.insert(FontFamily::Proportional, regular);
    }
    ctx.set_fonts(fonts);

    ctx.all_styles_mut(|style| {
        style
            .text_styles
            .insert(TextStyle::Body, Weight::Regular.font(13.0));
        style
            .text_styles
            .insert(TextStyle::Button, Weight::Semibold.font(12.5));
        style
            .text_styles
            .insert(TextStyle::Small, Weight::Regular.font(12.0));
        style
            .text_styles
            .insert(TextStyle::Heading, Weight::Semibold.font(20.0));
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.interact_size.y = 28.0;
        style.spacing.scroll.floating = true;
        style.spacing.scroll.bar_width = 6.0;
        style.spacing.scroll.floating_width = 6.0;

        let pal = Palette::for_dark(style.visuals.dark_mode);
        let v = &mut style.visuals;
        let radius = CornerRadius::same(9);
        for widget in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            widget.corner_radius = radius;
        }
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(9);
        v.window_fill = pal.surface;
        v.window_stroke = Stroke::new(1.0, pal.line_strong);
        v.panel_fill = pal.bg;
        v.extreme_bg_color = pal.surface;
        v.text_edit_bg_color = Some(pal.surface);
        v.faint_bg_color = pal.surface;
        v.code_bg_color = pal.surface;
        v.weak_text_color = Some(pal.text_muted);
        v.hyperlink_color = pal.accent_text;
        v.warn_fg_color = pal.warn;
        v.error_fg_color = pal.error;
        v.selection.bg_fill = pal.accent;
        v.selection.stroke = Stroke::new(1.0, pal.action_fg);
        v.interact_cursor = Some(CursorIcon::PointingHand);

        let noninteractive = &mut v.widgets.noninteractive;
        noninteractive.bg_fill = pal.bg;
        noninteractive.weak_bg_fill = pal.bg;
        noninteractive.bg_stroke = Stroke::new(1.0, pal.line);
        noninteractive.fg_stroke = Stroke::new(1.0, pal.text);
        noninteractive.bg_stroke = Stroke::new(1.0, pal.line);

        let inactive = &mut v.widgets.inactive;
        inactive.weak_bg_fill = pal.ghost_bg;
        inactive.bg_fill = pal.ghost_bg;
        inactive.bg_stroke = Stroke::new(1.0, pal.line);
        inactive.fg_stroke = Stroke::new(1.0, pal.text_muted);

        let hovered = &mut v.widgets.hovered;
        hovered.weak_bg_fill = pal.surface_hover;
        hovered.bg_fill = pal.surface_hover;
        hovered.bg_stroke = Stroke::new(1.0, pal.line_strong);
        hovered.fg_stroke = Stroke::new(1.5, pal.text);

        let active = &mut v.widgets.active;
        active.weak_bg_fill = pal.selected_bg;
        active.bg_fill = pal.selected_bg;
        active.bg_stroke = Stroke::new(1.0, pal.line_strong);
        active.fg_stroke = Stroke::new(2.0, pal.text);

        let open = &mut v.widgets.open;
        open.weak_bg_fill = pal.surface_hover;
        open.bg_fill = pal.surface;
        open.bg_stroke = Stroke::new(1.0, pal.line);
        open.fg_stroke = Stroke::new(1.0, pal.text);
    });
}

/// A `RichText` with an explicit weight and size.
pub(crate) fn text(value: impl Into<String>, size: f32, weight: Weight, color: Color32) -> RichText {
    RichText::new(value).font(weight.font(size)).color(color)
}

/// Uppercase microcopy with the mockup's letter spacing.
pub(crate) fn tracked(value: &str, size: f32, weight: Weight, color: Color32, spacing: f32) -> LayoutJob {
    let format = egui::TextFormat {
        font_id: weight.font(size),
        color,
        extra_letter_spacing: spacing,
        ..Default::default()
    };
    LayoutJob::simple_format(value.to_owned(), format)
}

/// Width of `count` CSS-style `ch` units (the width of the `0` glyph) for a given font.
pub(crate) fn ch_width(ui: &Ui, font: FontId, color: Color32, count: f32) -> f32 {
    let glyph = ui.painter().layout_no_wrap("0".to_owned(), font, color);
    glyph.size().x * count
}

/// The vector icon set used by the installer interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// Download or install.
    Download,
    /// Refresh or update.
    Refresh,
    /// Remove.
    Trash,
    /// A folder.
    Folder,
    /// Disclosure chevron.
    ChevronDown,
    /// Navigate to an entry.
    ArrowRight,
    /// Search.
    Search,
    /// Light appearance.
    Sun,
    /// Dark appearance.
    Moon,
    /// Close or clear.
    Close,
    /// User guides.
    Guides,
}

/// How much visual weight a button carries.
#[derive(Clone, Copy, Debug)]
pub enum ButtonKind {
    /// The principal action.
    Primary,
    /// A quieter action.
    Quiet,
    /// The lightest, ghosted action.
    Ghost,
}

impl ButtonKind {
    fn colors(self, pal: &Palette, enabled: bool, hovered: bool, pressed: bool) -> (Color32, Color32) {
        if !enabled {
            let fill = match self {
                Self::Ghost => Color32::TRANSPARENT,
                _ => pal.disabled_bg,
            };
            return (fill, pal.text_faint);
        }
        match self {
            Self::Primary => (
                if hovered || pressed {
                    pal.action_hover
                } else {
                    pal.action_bg
                },
                pal.action_fg,
            ),
            Self::Quiet => (
                if hovered || pressed {
                    pal.surface_hover
                } else {
                    pal.ghost_bg
                },
                pal.text,
            ),
            Self::Ghost => (
                if hovered || pressed {
                    pal.surface_hover
                } else {
                    Color32::TRANSPARENT
                },
                if hovered || pressed {
                    pal.text
                } else {
                    pal.text_muted
                },
            ),
        }
    }

    fn border(self, pal: &Palette, enabled: bool, hovered: bool) -> Stroke {
        match (self, enabled) {
            (Self::Primary, _) => Stroke::NONE,
            (Self::Ghost, _) => Stroke::NONE,
            (Self::Quiet, false) => Stroke::new(1.0, pal.line),
            (Self::Quiet, true) => Stroke::new(1.0, if hovered { pal.line_strong } else { pal.line }),
        }
    }
}

/// Whether a custom button was activated by a pointer click or by Enter/Space while focused.
pub(crate) fn clicked(ui: &Ui, response: &Response) -> bool {
    response.clicked()
        || (response.has_focus()
            && ui.input(|input| input.key_pressed(Key::Enter) || input.key_pressed(Key::Space)))
}

/// A filled, outlined or quiet push button with an optional vector icon.
pub(crate) fn button(
    ui: &mut Ui,
    pal: &Palette,
    label: &str,
    icon: Option<Icon>,
    kind: ButtonKind,
    enabled: bool,
) -> Response {
    button_sized(
        ui,
        pal,
        label,
        icon,
        kind,
        enabled,
        40.0,
        false,
        Weight::Semibold,
        12.0,
    )
}

/// A smaller button for the top bar and secondary rows.
pub(crate) fn button_small(
    ui: &mut Ui,
    pal: &Palette,
    label: &str,
    icon: Option<Icon>,
    kind: ButtonKind,
    enabled: bool,
) -> Response {
    button_sized(
        ui,
        pal,
        label,
        icon,
        kind,
        enabled,
        36.0,
        false,
        Weight::Medium,
        12.0,
    )
}

/// A full-width primary button (the sidebar's Install all / Update all).
pub(crate) fn button_full(
    ui: &mut Ui,
    pal: &Palette,
    label: &str,
    icon: Option<Icon>,
    kind: ButtonKind,
    enabled: bool,
) -> Response {
    button_sized(
        ui,
        pal,
        label,
        icon,
        kind,
        enabled,
        42.0,
        true,
        Weight::Semibold,
        12.5,
    )
}

/// The width a non-full-width button will occupy, without allocating it yet.
pub(crate) fn button_width(ui: &Ui, label: &str, icon: Option<Icon>, height: f32, font_size: f32) -> f32 {
    let font = Weight::Semibold.font(font_size);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::WHITE);
    let icon_width = if icon.is_some() { 15.0 } else { 0.0 };
    let gap = if icon.is_some() { 7.0 } else { 0.0 };
    let pad_x = if height > 40.0 { 15.0 } else { 13.0 };
    icon_width + gap + galley.size().x + pad_x * 2.0
}

#[allow(clippy::too_many_arguments)]
fn button_sized(
    ui: &mut Ui,
    pal: &Palette,
    label: &str,
    icon: Option<Icon>,
    kind: ButtonKind,
    enabled: bool,
    height: f32,
    full_width: bool,
    weight: Weight,
    font_size: f32,
) -> Response {
    let font = weight.font(font_size);
    let probe = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), pal.text);
    let icon_width = if icon.is_some() { 15.0 } else { 0.0 };
    let gap = if icon.is_some() { 7.0 } else { 0.0 };
    let content_width = icon_width + gap + probe.size().x;
    let pad_x = if height > 40.0 { 15.0 } else { 13.0 };
    let desired = V2::new(
        if full_width {
            ui.available_width()
        } else {
            content_width + pad_x * 2.0
        },
        height,
    );
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(desired, sense);
    if response.clicked() {
        response.request_focus();
    }

    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let (fill, fg) = kind.colors(pal, enabled, hovered, pressed);
    let painter = ui.painter().with_clip_rect(rect.expand(3.0));

    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, CornerRadius::same(9), fill);
    }
    let border = kind.border(pal, enabled, hovered);
    if border != Stroke::NONE {
        painter.rect_stroke(rect, CornerRadius::same(9), border, StrokeKind::Inside);
    }

    let start_x = rect.center().x - content_width / 2.0;
    if let Some(icon) = icon {
        let icon_rect = Rect::from_center_size(
            Pos2::new(start_x + icon_width / 2.0, rect.center().y),
            V2::splat(15.0),
        );
        paint_icon(&painter, icon_rect, icon, fg);
    }
    let text_x = start_x + icon_width + gap;
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, fg);
    painter.galley(
        Pos2::new(text_x, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );

    if response.has_focus() && enabled {
        painter.rect_stroke(
            rect.expand(2.0),
            CornerRadius::same(11),
            Stroke::new(2.0, pal.accent),
            StrokeKind::Outside,
        );
    }
    if enabled && hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response.widget_info(|| WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, label));
    response
}

/// A square, icon-only button such as the theme switch.
pub(crate) fn icon_button(ui: &mut Ui, pal: &Palette, icon: Icon, enabled: bool, tooltip: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(V2::splat(36.0), Sense::click());
    if response.clicked() {
        response.request_focus();
    }
    let hovered = enabled && response.hovered();
    let painter = ui.painter().with_clip_rect(rect.expand(3.0));
    if hovered {
        painter.rect_filled(rect, CornerRadius::same(9), pal.surface_hover);
        painter.rect_stroke(
            rect,
            CornerRadius::same(9),
            Stroke::new(1.0, pal.line),
            StrokeKind::Inside,
        );
    }
    let color = if !enabled {
        pal.text_faint
    } else if hovered {
        pal.text
    } else {
        pal.text_muted
    };
    paint_icon(&painter, rect.shrink(10.0), icon, color);
    if response.has_focus() && enabled {
        painter.rect_stroke(
            rect.expand(2.0),
            CornerRadius::same(11),
            Stroke::new(2.0, pal.accent),
            StrokeKind::Outside,
        );
    }
    if enabled && hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response.widget_info(|| WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, tooltip));
    response.on_hover_text(tooltip)
}

/// Draw a small LED with a soft halo. `center` is the middle of the LED core.
pub(crate) fn paint_led(painter: &Painter, center: Pos2, color: Color32, halo: Color32, radius: f32) {
    painter.circle_filled(center, radius + 3.0, halo);
    painter.circle_filled(center, radius, color);
}

/// A compact status pill with an LED, used in the suite header.
pub(crate) fn pill(
    ui: &mut Ui,
    pal: &Palette,
    label: &str,
    fg: Color32,
    bg: Color32,
    border: Color32,
    led: Color32,
) -> Response {
    let job = tracked(label, 11.0, Weight::Semibold, fg, 1.15);
    let galley = ui.painter().layout_job(job);
    let height = 25.0;
    let width = 10.0 + 5.0 + 7.0 + galley.size().x + 10.0;
    let (rect, response) = ui.allocate_exact_size(V2::new(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(13), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(13),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let led_center = Pos2::new(rect.left() + 10.0 + 2.5, rect.center().y);
    paint_led(painter, led_center, led, pal.led_halo, 2.5);
    painter.galley(
        Pos2::new(rect.left() + 24.0, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    response
}

/// Draw one of the mockup's 24×24 line icons into `rect`, preserving its stroke weight.
pub(crate) fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let side = rect.width().min(rect.height());
    let s = side / 24.0;
    let stroke = Stroke::new((1.75 * s).max(1.2), color);
    let p = |x: f32, y: f32| Pos2::new(rect.left() + x * s, rect.top() + y * s);
    let line = |points: &[Pos2]| {
        painter.add(Shape::line(points.to_vec(), stroke));
    };

    match icon {
        Icon::Download => {
            painter.line_segment([p(12.0, 3.0), p(12.0, 14.0)], stroke);
            line(&[p(8.0, 10.0), p(12.0, 14.0), p(16.0, 10.0)]);
            painter.line_segment([p(5.0, 20.0), p(19.0, 20.0)], stroke);
        }
        Icon::Refresh => {
            let c = p(12.0, 12.0);
            let r = 8.0 * s;
            painter.add(Shape::line(arc_points(c, r, -7.1, -143.1, 26), stroke));
            painter.line_segment([p(5.6, 7.2), p(3.5, 9.0)], stroke);
            line(&[p(3.5, 4.5), p(3.5, 9.0), p(8.0, 9.0)]);
            painter.add(Shape::line(arc_points(c, r, 172.9, 36.9, 26), stroke));
            painter.line_segment([p(18.4, 16.8), p(20.5, 15.0)], stroke);
            line(&[p(20.5, 19.5), p(20.5, 15.0), p(16.0, 15.0)]);
        }
        Icon::Trash => {
            painter.line_segment([p(4.0, 7.0), p(20.0, 7.0)], stroke);
            line(&[p(9.5, 7.0), p(9.5, 4.0), p(14.5, 4.0), p(14.5, 7.0)]);
            line(&[p(6.5, 7.0), p(7.3, 20.0), p(16.7, 20.0), p(17.5, 7.0)]);
            painter.line_segment([p(10.0, 11.0), p(10.0, 16.5)], stroke);
            painter.line_segment([p(14.0, 11.0), p(14.0, 16.5)], stroke);
        }
        Icon::Folder => {
            line(&[
                p(3.0, 8.0),
                p(3.0, 18.0),
                p(4.5, 20.0),
                p(19.5, 20.0),
                p(21.0, 18.0),
                p(21.0, 9.0),
                p(19.0, 6.5),
                p(12.0, 6.5),
                p(10.0, 4.5),
                p(5.0, 4.5),
                p(3.0, 8.0),
            ]);
        }
        Icon::ChevronDown => {
            line(&[p(6.0, 9.0), p(12.0, 15.0), p(18.0, 9.0)]);
        }
        Icon::ArrowRight => {
            painter.line_segment([p(5.0, 12.0), p(19.0, 12.0)], stroke);
            line(&[p(14.0, 7.0), p(19.0, 12.0), p(14.0, 17.0)]);
        }
        Icon::Search => {
            painter.circle_stroke(p(10.8, 10.8), 6.3 * s, stroke);
            painter.line_segment([p(15.5, 15.5), p(19.8, 19.8)], stroke);
        }
        Icon::Sun => {
            painter.circle_stroke(p(12.0, 12.0), 4.0 * s, stroke);
            for (x1, y1, x2, y2) in [
                (12.0, 2.5, 12.0, 4.7),
                (12.0, 19.3, 12.0, 21.5),
                (4.7, 4.7, 6.3, 6.3),
                (17.7, 17.7, 19.3, 19.3),
                (2.5, 12.0, 4.7, 12.0),
                (19.3, 12.0, 21.5, 12.0),
                (4.7, 19.3, 6.3, 17.7),
                (17.7, 6.3, 19.3, 4.7),
            ] {
                painter.line_segment([p(x1, y1), p(x2, y2)], stroke);
            }
        }
        Icon::Moon => {
            // The two SVG arcs of the crescent, sampled into a closed outline.
            let r = 8.6;
            let c1 = p(16.53, 7.47);
            let c2 = p(12.87, 11.13);
            let mut points = arc_points(c1, r * s, 62.5, 207.5, 24);
            points.extend(arc_points(c2, r * s, 27.5, 242.5, 28));
            painter.add(Shape::closed_line(points, stroke));
        }
        Icon::Close => {
            painter.line_segment([p(6.0, 6.0), p(18.0, 18.0)], stroke);
            painter.line_segment([p(18.0, 6.0), p(6.0, 18.0)], stroke);
        }
        Icon::Guides => {
            line(&[
                p(5.0, 4.0),
                p(19.0, 4.0),
                p(19.0, 20.0),
                p(5.0, 20.0),
                p(5.0, 4.0),
            ]);
            painter.line_segment([p(9.0, 8.0), p(15.0, 8.0)], stroke);
            painter.line_segment([p(9.0, 12.0), p(15.0, 12.0)], stroke);
        }
    }
}

fn arc_points(center: Pos2, radius: f32, start_deg: f32, end_deg: f32, steps: usize) -> Vec<Pos2> {
    (0..=steps)
        .map(|i| {
            let a = (start_deg + (end_deg - start_deg) * i as f32 / steps as f32).to_radians();
            Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin())
        })
        .collect()
}

/// Thin horizontal rule across the available width.
pub(crate) fn rule(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(V2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, color);
}

/// The raised surface shared by the app's confirmation dialogs.
pub(crate) fn modal_frame(pal: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(pal.surface)
        .stroke(Stroke::new(1.0, pal.line_strong))
        .corner_radius(CornerRadius::same(18))
        .inner_margin(Margin::same(26))
        .shadow(egui::epaint::Shadow {
            offset: [0, 18],
            blur: 48,
            spread: 0,
            color: Color32::from_black_alpha(if pal.dark { 135 } else { 55 }),
        })
}

/// The dimming layer behind a modal.
pub(crate) fn modal_backdrop(pal: &Palette) -> Color32 {
    Color32::from_black_alpha(if pal.dark { 150 } else { 96 })
}

/// Zoom that fits the 1400×860 design to a client size (0.78× to 2.0×).
///
/// The launch path starts maximized, so this uses the real client size rather than the monitor
/// size (which includes the taskbar and window chrome). Smaller displays scale down to fit;
/// larger ones scale up so the interface does not sit small in a large window.
/// A small dot + text line for suite metadata inside a manually painted row.
pub(crate) fn paint_meta_dot_text(
    painter: &Painter,
    left: f32,
    center_y: f32,
    color: Color32,
    halo: Color32,
    text: &str,
    font: FontId,
) {
    paint_led(painter, Pos2::new(left + 3.0, center_y), color, halo, 2.5);
    painter.text(
        Pos2::new(left + 12.0, center_y),
        Align2::LEFT_CENTER,
        text,
        font,
        color,
    );
}

/// Right-align helper for a row of controls inside a horizontal layout.
/// Margins used by the desktop layout at a given window width.
pub(crate) fn metrics(width: f32) -> Metrics {
    if width < 1100.0 {
        Metrics {
            sidebar: 264.0,
            padding: 20.0,
            list: 220.0,
            gap: 18.0,
        }
    } else if width < 1240.0 {
        Metrics {
            sidebar: 284.0,
            padding: 24.0,
            list: 252.0,
            gap: 22.0,
        }
    } else {
        Metrics {
            sidebar: 306.0,
            padding: 30.0,
            list: 286.0,
            gap: 28.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Metrics {
    pub(crate) sidebar: f32,
    pub(crate) padding: f32,
    pub(crate) list: f32,
    pub(crate) gap: f32,
}

/// Remove an element's background and default frame for text edits inside custom fields.
#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: Color32) -> f32 {
        let values = [color.r(), color.g(), color.b()].map(|value| {
            let channel = value as f32 / 255.0;
            if channel <= 0.04045 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * values[0] + 0.7152 * values[1] + 0.0722 * values[2]
    }

    fn contrast(foreground: Color32, background: Color32) -> f32 {
        let (bright, dark) = {
            let (a, b) = (luminance(foreground), luminance(background));
            if a >= b { (a, b) } else { (b, a) }
        };
        (bright + 0.05) / (dark + 0.05)
    }

    #[test]
    fn palette_text_and_action_pairs_meet_wcag_aa() {
        for dark in [true, false] {
            let p = Palette::for_dark(dark);
            for (name, foreground, background) in [
                ("text on bg", p.text, p.bg),
                ("muted on bg", p.text_muted, p.bg),
                ("faint on bg", p.text_faint, p.bg),
                ("faint on sidebar", p.text_faint, p.sidebar),
                ("muted on surface", p.text_muted, p.surface),
                ("action text", p.action_fg, p.action_bg),
                ("accent text on bg", p.accent_text, p.bg),
                ("status green on sidebar", p.green, p.sidebar),
                ("warning on bg", p.warn, p.bg),
                ("error on bg", p.error, p.bg),
            ] {
                let actual = contrast(foreground, background);
                assert!(
                    actual >= 4.5,
                    "{} is only {actual:.2}:1 in {} theme",
                    name,
                    if dark { "dark" } else { "light" }
                );
            }
        }
    }
}
