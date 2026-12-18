//! The small vocabulary every page is built from.
//!
//! The browser panel expressed these in CSS: a card was a `border: 1px` and a
//! `border-radius: 6px`, a pill was a coloured span, a KPI was a grid track. egui has
//! no cascade, so each one is a function here — built once, with the stylesheet's own
//! measurements, so a page reads as a page of this product rather than as a form.
//!
//! Nothing here decides anything. A widget formats and lays out what the model
//! already computed.

use egui::{
    Align, Color32, FontId, Label, Layout, Rect, RichText, Sense, Stroke, TextStyle, Ui, UiBuilder, Vec2,
    text::LayoutJob, text::TextFormat,
};

use crate::icons::{self, Icon};
use crate::theme::{self, Palette, TextRole, palette};

/// What a status colour means.
///
/// The vocabulary is [`vn_core::notice`]'s: a notice and a pill describe the same six
/// meanings, so the kit re-exports the one enum instead of defining a second. This module
/// decides only how each one is drawn.
pub use vn_core::notice::Tone;

/// The foreground, background and border a tone uses.
#[must_use]
pub fn colours(tone: Tone, palette: &Palette) -> (Color32, Color32, Color32) {
    match tone {
        Tone::Ok => (palette.ok, palette.ok_bg, palette.ok_border),
        Tone::Warn => (palette.warn, palette.warn_bg, palette.warn_border),
        Tone::Danger => (palette.danger, palette.danger_bg, palette.danger_border),
        Tone::Slate => (palette.slate, palette.slate_bg, palette.slate_border),
        Tone::Na => (palette.text_4, Color32::TRANSPARENT, palette.border_2),
        Tone::Accent => (palette.accent, palette.accent_bg, palette.accent_border),
    }
}

/// A bordered surface.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let palette = palette(ui.ctx());
    egui::Frame::new()
        .fill(palette.surface)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(theme::radius())
        .inner_margin(egui::Margin::symmetric(18, 16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A card with a coloured edge on the left, for something that needs attention.
pub fn accented_card<R>(ui: &mut Ui, tone: Tone, add: impl FnOnce(&mut Ui) -> R) -> R {
    let palette = palette(ui.ctx());
    let (foreground, background, _) = colours(tone, &palette);
    let response = egui::Frame::new()
        .fill(background)
        .stroke(Stroke::new(1.0, foreground.gamma_multiply(0.35)))
        .corner_radius(theme::radius())
        .inner_margin(egui::Margin::symmetric(18, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        });
    // A frame stroke is one width on every edge; the design's alert has a 4 px bar on
    // the left only, so it is painted over the edge rather than drawn by the frame.
    let rect = response.response.rect;
    let bar = egui::Rect::from_min_max(rect.min, egui::pos2(rect.left() + 4.0, rect.bottom()));
    ui.painter().rect_filled(bar, theme::radius_small(), foreground);
    response.inner
}

/// A section heading, its hint on the right, and the sentence saying why it exists.
///
/// The lead is not decoration: the person this is for has never had to think about a
/// `declaração periódica`, and a heading alone does not teach.
pub fn section(ui: &mut Ui, title: &str, hint: Option<&str>, lead: Option<&str>) {
    let palette = palette(ui.ctx());
    let heading = RichText::new(title)
        .size(theme::SECTION_TITLE)
        .strong()
        .color(palette.text);
    // The title wraps *only* when it has no hint beside it: a label in a horizontal row
    // is laid out on one line however narrow its column, which is how a long obligation
    // name came out of the modal's own border. Alone, it is a vertical label and wraps.
    match hint {
        None => {
            ui.label(heading);
        }
        Some(hint) => {
            ui.horizontal(|ui| {
                ui.label(heading);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    // Truncated rather than left to run: a hint long enough to be
                    // interesting is also long enough to push a narrow window sideways.
                    ui.add(
                        Label::new(RichText::new(hint).size(theme::CAPTION).color(palette.text_3)).truncate(),
                    );
                });
            });
        }
    }
    ui.add_space(6.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .hline(rect.x_range(), rect.center().y, Stroke::new(1.0, palette.border));
    if let Some(lead) = lead {
        ui.add_space(10.0);
        capped(ui, 760.0, |ui| {
            ui.label(RichText::new(lead).size(theme::BODY).color(palette.text_2));
        });
    }
    ui.add_space(14.0);
}

/// Draw something in a column of at most `wanted` points — and never wider than what is
/// left of the page.
///
/// `Ui::set_max_width` *sets* the width rather than clamping it, so a paragraph capped
/// at 760 in a 616-point page is laid out 760 wide and runs off the right edge: text
/// nobody can reach, on a window that does not scroll sideways. Reserving a child of the
/// smaller of the two keeps the reading measure on a wide screen and keeps the paragraph
/// inside the page on a narrow one.
pub fn capped<R>(ui: &mut Ui, wanted: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let width = ui.available_width().min(wanted);
    ui.allocate_ui_with_layout(Vec2::new(width, 0.0), Layout::top_down(Align::LEFT), |ui| {
        ui.set_min_width(width);
        ui.set_max_width(width);
        add(ui)
    })
    .inner
}

/// The sentence that explains a page, when the window's own header already carries its
/// title.
///
/// One page does this — IVA, where a heading repeated a title two centimetres above it —
/// and the paragraph is the same paragraph a [`section`] draws, so the two cannot drift.
pub fn lead(ui: &mut Ui, text: &str) {
    let palette = palette(ui.ctx());
    capped(ui, 760.0, |ui| {
        ui.label(RichText::new(text).size(theme::BODY).color(palette.text_2));
    });
}

/// An uppercase micro-label with the letter-spacing the stylesheet uses.
///
/// egui has no tracking on a plain label, so this lays the text out by hand. Without
/// it an uppercase label at 11 px reads as a shout rather than as a label.
pub fn micro_label(ui: &mut Ui, text: &str, colour: Color32) {
    let font = FontId::proportional(theme::MICRO);
    let mut job = LayoutJob::single_section(
        text.to_uppercase(),
        TextFormat {
            font_id: font.clone(),
            color: colour,
            extra_letter_spacing: 0.6,
            ..Default::default()
        },
    );
    job.wrap.max_width = f32::INFINITY;
    ui.label(job);
}

/// A caption under something, or a fact about the last refresh.
pub fn caption(ui: &mut Ui, text: &str) {
    let palette = palette(ui.ctx());
    ui.label(RichText::new(text).size(theme::CAPTION).color(palette.text_3));
}

/// A footnote: where a number came from, or what it does not include.
pub fn footnote(ui: &mut Ui, text: &str) {
    let palette = palette(ui.ctx());
    capped(ui, 880.0, |ui| {
        ui.label(RichText::new(text).size(theme::BODY_SMALL).color(palette.text_4));
    });
}

/// A status pill: a bordered label with a leading mark.
pub fn pill(ui: &mut Ui, text: &str, tone: Tone) {
    let palette = palette(ui.ctx());
    let (foreground, background, border) = colours(tone, &palette);
    let fill = if background == Color32::TRANSPARENT {
        palette.surface
    } else {
        background
    };
    let stroke = Stroke::new(1.0, border);
    egui::Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(theme::radius_small())
        .inner_margin(egui::Margin::symmetric(9, 2))
        .show(ui, |ui| {
            // Truncated, not left to grow: a pill lives in a table cell, a cell has a
            // fixed width, and a pill two points wider than its column pushes every
            // column after it — which is how the Agenda page came to be wider than the
            // window. `truncate` only bites when the cell really has no room; when it
            // does, the text is drawn whole and the hover has the rest.
            ui.add(
                Label::new(
                    RichText::new(text)
                        .size(theme::CAPTION)
                        .strong()
                        .color(foreground),
                )
                .truncate(),
            )
            .on_hover_text(text);
        });
}

/// A metadata badge: smaller than a pill, uppercase, and quieter.
pub fn badge(ui: &mut Ui, text: &str, tone: Tone) {
    let palette = palette(ui.ctx());
    let (foreground, background, border) = colours(tone, &palette);
    let fill = if background == Color32::TRANSPARENT {
        palette.surface_2
    } else {
        background
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(theme::radius_small())
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| {
            let font = FontId::proportional(theme::MICRO);
            let mut job = LayoutJob::single_section(
                text.to_uppercase(),
                TextFormat {
                    font_id: font,
                    color: foreground,
                    extra_letter_spacing: 0.4,
                    ..Default::default()
                },
            );
            job.wrap.max_width = f32::INFINITY;
            // See `pill`: a badge in a fixed-width cell must not widen the row.
            ui.add(Label::new(job).truncate()).on_hover_text(text);
        });
}

/// A severity tag: the leading element of an alert row.
pub fn severity(ui: &mut Ui, text: &str, tone: Tone) {
    let palette = palette(ui.ctx());
    let (foreground, background, border) = colours(tone, &palette);
    egui::Frame::new()
        .fill(background)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(theme::radius_small())
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                marker(ui, tone, foreground);
                ui.add_space(2.0);
                let font = FontId::proportional(theme::MICRO);
                let mut job = LayoutJob::single_section(
                    text.to_uppercase(),
                    TextFormat {
                        font_id: font,
                        color: foreground,
                        extra_letter_spacing: 0.55,
                        ..Default::default()
                    },
                );
                job.wrap.max_width = f32::INFINITY;
                ui.label(job);
            });
        });
}

/// The square that used to be a character.
///
/// The header drew "▲ ATENÇÃO" and the triangle arrived as a box on a machine whose
/// fonts had no U+25B2. egui ships no symbol font, and a fallback that silently draws
/// tofu is worse than no marker at all, so the marker is a shape: a diamond for
/// something going wrong, a triangle for something to look at, a filled dot for
/// everything being fine, and an empty dot where the tone says nothing.
fn marker(ui: &mut Ui, tone: Tone, colour: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
    let centre = rect.center();
    match tone {
        Tone::Danger | Tone::Warn => {
            // The apex is a little above centre so the triangle reads as sitting on the
            // baseline of the text rather than floating beside it.
            let points = if tone == Tone::Danger {
                vec![
                    egui::pos2(centre.x, centre.y - 3.3),
                    egui::pos2(centre.x + 3.3, centre.y),
                    egui::pos2(centre.x, centre.y + 3.3),
                    egui::pos2(centre.x - 3.3, centre.y),
                ]
            } else {
                vec![
                    egui::pos2(centre.x, centre.y - 3.3),
                    egui::pos2(centre.x + 3.4, centre.y + 2.6),
                    egui::pos2(centre.x - 3.4, centre.y + 2.6),
                ]
            };
            ui.painter()
                .add(egui::Shape::convex_polygon(points, colour, Stroke::NONE));
        }
        Tone::Ok => {
            ui.painter().circle_filled(centre, 2.7, colour);
        }
        _ => {
            ui.painter().circle_stroke(centre, 2.4, Stroke::new(1.1, colour));
        }
    }
}

/// A counter in the rail: a small rounded number, coloured by how urgent it is.
pub fn count(ui: &mut Ui, text: &str, tone: Tone) {
    let palette = palette(ui.ctx());
    let (foreground, _, _) = colours(tone, &palette);
    egui::Frame::new()
        .fill(palette.surface_3)
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(7, 0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(theme::MICRO).color(foreground));
        });
}

/// One figure in the strip at the top of the dashboard.
pub struct Kpi<'a> {
    /// What it is.
    pub label: &'a str,
    /// The number, already formatted.
    pub value: &'a str,
    /// The sentence under it saying what it counts.
    pub support: Option<&'a str>,
    /// The quiet line at the bottom: how it was arrived at.
    pub foot: Option<&'a str>,
    /// Whether the value is a name rather than a figure.
    ///
    /// A host name set at the figure size shouts, and beside a count it reads as the
    /// biggest number in the row. A name is set at the body size instead: the figures
    /// keep the taille, and the tile that names the machine stays a name.
    pub text: bool,
}

/// The figures at the top of a page, one row each.
///
/// They were five cards side by side, which reads as five competing headlines: the eye
/// crosses four vertical rules to find the figure it wants, the answers get shorter than
/// the questions, and in a narrow window the columns squeeze until the labels wrap into
/// each other. A row per figure — name and its sentence on the left, the number and where
/// it came from on the right — reads down the numbers instead, the way a statement does.
pub fn kpi_rows(ui: &mut Ui, items: &[Kpi<'_>]) {
    let palette = palette(ui.ctx());
    if items.is_empty() {
        return;
    }
    egui::Frame::new()
        .fill(palette.surface)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(theme::radius())
        .inner_margin(egui::Margin::symmetric(16, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    let (rule, _) =
                        ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                    ui.painter()
                        .hline(rule.x_range(), rule.center().y, Stroke::new(1.0, palette.border));
                }
                ui.add_space(9.0);
                ui.horizontal_top(|ui| {
                    // The figure's column keeps its width on every row, so the numbers
                    // line up with each other and not merely with their own label.
                    let value_width = (ui.available_width() * 0.30).clamp(130.0, 220.0);
                    let left = (ui.available_width() - value_width - 16.0).max(120.0);
                    ui.allocate_ui_with_layout(Vec2::new(left, 0.0), Layout::top_down(Align::LEFT), |ui| {
                        ui.set_min_width(left);
                        ui.set_max_width(left);
                        micro_label(ui, item.label, palette.text_3);
                        if let Some(support) = item.support {
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(support)
                                    .size(theme::BODY_SMALL)
                                    .color(palette.text_3),
                            );
                        }
                        // Where the figure came from, under the sentence it belongs to:
                        // on the right it had to wrap beside the number, and a provenance
                        // cut in half is not a provenance.
                        if let Some(foot) = item.foot {
                            ui.add_space(1.0);
                            ui.label(RichText::new(foot).size(theme::CAPTION).color(palette.text_4));
                        }
                    });
                    ui.allocate_ui_with_layout(
                        Vec2::new(value_width, 0.0),
                        Layout::top_down(Align::RIGHT),
                        |ui| {
                            ui.set_min_width(value_width);
                            ui.set_max_width(value_width);
                            ui.label(
                                RichText::new(item.value)
                                    .size(theme::FIGURE_ROW)
                                    .strong()
                                    .color(palette.text),
                            );
                        },
                    );
                });
                ui.add_space(9.0);
            }
        });
}

/// The height of one figure tile, margins excluded.
///
/// Fixed rather than measured: `ui.columns` gives each column the height of its own
/// content, so a tile whose `foot` is `None` used to be one line shorter than the tile
/// beside it and the strip's bottom edge came out ragged.
const KPI_TILE_HEIGHT: f32 = 92.0;

/// The figures at the top of a page, as compact tiles: one to five across.
///
/// [`kpi_rows`] gives every figure a full-width row with room for a sentence under it.
/// That is right for a dashboard whose figures are the page's argument, and wrong for a
/// strip of five counters: five rows of a hundred points is half a screen before the
/// first card. This lays the same [`Kpi`] vocabulary out as tiles, so the strip is one
/// band high and the page below it starts where a person expects.
pub fn kpi_tiles(ui: &mut Ui, items: &[Kpi<'_>], columns: usize) {
    if items.is_empty() {
        return;
    }
    let palette = palette(ui.ctx());
    let columns = columns.clamp(1, 5).min(items.len().max(1));
    ui.columns(columns, |cells| {
        for (index, item) in items.iter().enumerate() {
            let ui = &mut cells[index % columns];
            egui::Frame::new()
                .fill(palette.surface)
                .stroke(Stroke::new(1.0, palette.border))
                .corner_radius(theme::radius())
                .inner_margin(egui::Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.set_min_height(KPI_TILE_HEIGHT);
                    ui.set_max_height(KPI_TILE_HEIGHT);
                    // A tile is one fact: the label, the number and a line under it. The
                    // window's paragraph gap would turn three lines into a column.
                    ui.spacing_mut().item_spacing.y = 2.0;
                    micro_label(ui, item.label, palette.text_3);
                    ui.add_space(3.0);
                    // The figure leads the tile; a narrow column truncates it rather than
                    // pushing the tile wider than the page. A name (a host, an operating
                    // system) is set at the body size: at the figure size it would be the
                    // largest "number" in a row of counts.
                    let size = if item.text {
                        theme::BODY
                    } else {
                        theme::FIGURE_SMALL
                    };
                    ui.add(
                        egui::Label::new(RichText::new(item.value).size(size).strong().color(palette.text))
                            .truncate(),
                    )
                    .on_hover_text(item.value);
                    if let Some(support) = item.support {
                        ui.add(
                            egui::Label::new(
                                RichText::new(support)
                                    .size(theme::BODY_SMALL)
                                    .color(palette.text_3),
                            )
                            .truncate(),
                        )
                        .on_hover_text(support);
                    }
                    if let Some(foot) = item.foot {
                        ui.add(
                            egui::Label::new(RichText::new(foot).size(theme::CAPTION).color(palette.text_4))
                                .truncate(),
                        )
                        .on_hover_text(foot);
                    }
                });
        }
    });
}

/// The same figures, two to a row.
///
/// The vocabulary is [`kpi_rows`]' — a micro label, the sentence saying what the number
/// counts, the line saying how it was arrived at, and the figure on the right — laid out
/// as a grid so four figures take two rows instead of four. The block keeps its own
/// border and its hairlines; what changes is that the rules are now a cross.
///
/// Inside a tile the figure sits at the top right, beside the words rather than under
/// them: stacked, every tile was four lines tall and two rows of them were as tall as the
/// four rows this replaces. The figure keeps its natural width so a seven-figure sum
/// narrows the label column instead of wrapping the money.
pub fn kpi_grid(ui: &mut Ui, items: &[Kpi<'_>]) {
    let palette = palette(ui.ctx());
    if items.is_empty() {
        return;
    }
    /// Figures per row.
    const COLUMNS: usize = 2;
    /// The air between the two tiles of a row, where the vertical hairline goes.
    ///
    /// Wide enough that a figure ending at its tile's right edge does not read as
    /// belonging to the tile across the rule.
    const GUTTER: f32 = 28.0;
    egui::Frame::new()
        .fill(palette.surface)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(theme::radius())
        .inner_margin(egui::Margin::symmetric(16, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (row_index, row) in items.chunks(COLUMNS).enumerate() {
                if row_index > 0 {
                    let (rule, _) =
                        ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                    ui.painter()
                        .hline(rule.x_range(), rule.center().y, Stroke::new(1.0, palette.border));
                }
                ui.add_space(8.0);
                let width =
                    ((ui.available_width() - GUTTER * (COLUMNS - 1) as f32) / COLUMNS as f32).max(120.0);
                // The cells are placed edge to edge and the gutter is added by hand, so
                // the vertical rule lands in the middle of it rather than at the mercy of
                // the item spacing between two children.
                let response = ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (index, item) in row.iter().enumerate() {
                        if index > 0 {
                            ui.add_space(GUTTER);
                        }
                        ui.allocate_ui_with_layout(
                            Vec2::new(width, 0.0),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ui.set_min_width(width);
                                ui.set_max_width(width);
                                // The figure keeps its natural width at the right and the
                                // words take what is left: a seven-figure sum pushes the
                                // label column narrower instead of wrapping a money value,
                                // and the tile stays three lines tall rather than four.
                                ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                                    ui.spacing_mut().item_spacing.x = 10.0;
                                    ui.label(
                                        RichText::new(item.value)
                                            .size(theme::FIGURE_ROW)
                                            .strong()
                                            .color(palette.text),
                                    );
                                    let words = ui.available_width();
                                    ui.allocate_ui_with_layout(
                                        Vec2::new(words, 0.0),
                                        Layout::top_down(Align::LEFT),
                                        |ui| {
                                            ui.set_min_width(words);
                                            ui.set_max_width(words);
                                            micro_label(ui, item.label, palette.text_3);
                                            if let Some(support) = item.support {
                                                ui.add_space(2.0);
                                                ui.label(
                                                    RichText::new(support)
                                                        .size(theme::BODY_SMALL)
                                                        .color(palette.text_3),
                                                );
                                            }
                                            if let Some(foot) = item.foot {
                                                ui.add_space(1.0);
                                                ui.label(
                                                    RichText::new(foot)
                                                        .size(theme::CAPTION)
                                                        .color(palette.text_4),
                                                );
                                            }
                                        },
                                    );
                                });
                            },
                        );
                    }
                });
                let rect = response.response.rect;
                if row.len() > 1 {
                    let x = rect.left() + width + GUTTER / 2.0;
                    ui.painter()
                        .vline(x, rect.y_range(), Stroke::new(1.0, palette.border));
                }
                ui.add_space(10.0);
            }
        });
}

/// A dotted rule, which the design uses under a definition and inside a KPI's foot.
fn dotted(ui: &Ui, rect: egui::Rect, colour: Color32) {
    let stroke = Stroke::new(1.0, colour);
    ui.painter().add(egui::Shape::dashed_line(
        &[rect.left_center(), rect.right_center()],
        stroke,
        2.0,
        3.0,
    ));
}

/// A horizontal meter: a fraction, drawn as a track and a fill.
pub fn meter(ui: &mut Ui, fraction: f32, label: &str, value: &str) {
    let palette = palette(ui.ctx());
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(theme::MICRO).color(palette.text_3));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(value)
                    .size(theme::CAPTION)
                    .strong()
                    .color(palette.text),
            );
        });
    });
    ui.add_space(4.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 5.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(2), palette.surface_3);
    let filled = egui::Rect::from_min_size(
        rect.min,
        Vec2::new(rect.width() * fraction.clamp(0.0, 1.0), rect.height()),
    );
    ui.painter()
        .rect_filled(filled, egui::CornerRadius::same(2), palette.accent);
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(2),
        Stroke::new(1.0, palette.border),
        egui::StrokeKind::Inside,
    );
}

/// One definition: a label, its value, and a quiet line under it.
pub struct Def<'a> {
    /// What the row is about.
    pub label: &'a str,
    /// The read-only value.
    pub value: &'a str,
    /// A sentence under the value.
    pub small: Option<&'a str>,
}

/// The definition list the enquadramento uses: a fixed label column and dotted rules.
///
/// The rule is drawn *between* rows, never after the last one. A rule under the final
/// row is an empty row: the card ends with a dotted line, six points of air and then its
/// border, which reads as a fourth entry whose value failed to draw — the gap that made
/// the IRS page look unfinished.
pub fn defs(ui: &mut Ui, rows: &[Def<'_>]) {
    let palette = palette(ui.ctx());
    for (index, row) in rows.iter().enumerate() {
        if index > 0 {
            ui.add_space(6.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
            dotted(ui, rect, palette.border);
            ui.add_space(6.0);
        }
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(Vec2::new(172.0, 0.0), Layout::top_down(Align::LEFT), |ui| {
                // A definition list is a table with two columns: without the minimum the
                // label column shrank to the longest label and the values started at a
                // different x on every row.
                ui.set_min_width(172.0);
                ui.label(
                    RichText::new(row.label)
                        .size(theme::BODY_SMALL)
                        .color(palette.text_3),
                );
            });
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), 0.0),
                Layout::top_down(Align::LEFT),
                |ui| {
                    ui.label(RichText::new(row.value).size(theme::BODY).color(palette.text));
                    if let Some(small) = row.small {
                        ui.label(RichText::new(small).size(theme::CAPTION).color(palette.text_4));
                    }
                },
            );
        });
    }
}

/// A list of notes, each with a coloured mark.
///
/// A note is a sentence, so it has to wrap, and wrapping is the thing this widget got
/// wrong once: egui sets a horizontal layout's wrap mode to `Extend`, so a label inside
/// `ui.horizontal_top` is laid out on one line however narrow its `max_width` is made.
/// The pack's 21 open questions became 21 lines of four to six thousand points, the page
/// grew to seven thousand points wide, the vertical scroll area followed its content
/// into that width (its disabled axis expands to fit), and the scroll bar was painted
/// four thousand points to the right of the window — invisible, with no way to scroll a
/// page taller than the screen. The paragraph is therefore a *vertical* child of a fixed
/// width, which is the layout that wraps.
pub fn notes(ui: &mut Ui, tone: Tone, lines: &[String]) {
    let palette = palette(ui.ctx());
    let (foreground, _, _) = colours(tone, &palette);
    for line in lines {
        ui.horizontal_top(|ui| {
            // The mark's square, then the air after it: the paragraph gets what is left.
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
            ui.painter().circle_filled(rect.center(), 3.0, foreground);
            let width = ui.available_width();
            ui.allocate_ui_with_layout(Vec2::new(width, 0.0), Layout::top_down(Align::LEFT), |ui| {
                ui.set_max_width(width);
                ui.label(RichText::new(line).size(theme::BODY_SMALL).color(palette.text_2));
            });
        });
    }
}

/// The empty state: a dashed box that says what is missing, not that something failed.
pub fn empty(ui: &mut Ui, title: &str, body: &str) {
    let palette = palette(ui.ctx());
    let response = egui::Frame::new()
        .fill(palette.surface_2)
        .stroke(Stroke::new(1.0, palette.border_2))
        .corner_radius(theme::radius())
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(title)
                    .size(theme::BODY)
                    .strong()
                    .color(palette.text_2),
            );
            ui.label(RichText::new(body).size(theme::CAPTION).color(palette.text_3));
        });
    // A dashed border is one more thing a frame cannot express.
    let rect = response.response.rect;
    ui.painter().add(egui::Shape::dashed_line(
        &[
            rect.left_bottom(),
            rect.right_bottom(),
            rect.right_top(),
            rect.left_top(),
            rect.left_bottom(),
        ],
        Stroke::new(1.0, palette.border_2),
        4.0,
        3.0,
    ));
}
/// A monospaced, selectable path or hash.
pub fn path(ui: &mut Ui, value: &str) {
    let palette = palette(ui.ctx());
    if value.is_empty() {
        ui.label(RichText::new("—").size(theme::BODY_SMALL).color(palette.text_4));
        return;
    }
    ui.add(
        Label::new(
            RichText::new(value)
                .size(theme::MONO)
                .monospace()
                .color(palette.text_2),
        )
        .wrap()
        .selectable(true),
    );
}

/// A chip, for the row of choices above a list.
pub fn chip(ui: &mut Ui, selected: bool, text: &str) -> egui::Response {
    chip_sized(ui, selected, text, 24.0)
}

/// A chip at the compact height used by modal title rows and other dense headers.
pub fn chip_compact(ui: &mut Ui, selected: bool, text: &str) -> egui::Response {
    chip_sized(ui, selected, text, 16.0)
}

fn chip_sized(ui: &mut Ui, selected: bool, text: &str, min_height: f32) -> egui::Response {
    let palette = palette(ui.ctx());
    let (colour, fill, stroke) = if selected {
        (
            palette.accent,
            palette.accent_bg,
            Stroke::new(1.0, palette.accent_border),
        )
    } else {
        (
            palette.text_2,
            Color32::TRANSPARENT,
            Stroke::new(1.0, palette.border),
        )
    };
    ui.scope(|ui| {
        if min_height < 24.0 {
            ui.spacing_mut().button_padding = Vec2::new(5.0, 1.0);
        }
        let widgets = &mut ui.style_mut().visuals.widgets;
        widgets.inactive.weak_bg_fill = fill;
        widgets.hovered.weak_bg_fill = if selected {
            palette.accent_border
        } else {
            palette.surface_2
        };
        widgets.active.weak_bg_fill = palette.surface_3;
        widgets.inactive.bg_stroke = stroke;
        widgets.hovered.bg_stroke = Stroke::new(
            1.0,
            if selected {
                palette.accent
            } else {
                palette.accent_border
            },
        );
        widgets.active.bg_stroke = Stroke::new(1.0, palette.accent_border);
        ui.add(
            egui::Button::new(RichText::new(text).size(theme::MICRO).color(colour))
                .corner_radius(theme::radius_small())
                .min_size(Vec2::new(0.0, min_height)),
        )
    })
    .inner
}

/// A switch: a track and a knob, with its label beside it. Returns whether it was clicked.
///
/// Drawn from the palette rather than from the platform's checkbox, so it follows the light
/// and dark themes and reads as one control with the chip and the button beside it. The
/// caller owns the state: this draws what it is told and reports the click.
pub fn switch(ui: &mut Ui, on: bool, label: &str) -> bool {
    let palette = palette(ui.ctx());
    // The instrument mockup's toggle: a 22 x 12 track with an 8 px thumb, tinted with the
    // accent surface when on instead of a bright white pill. The label stays beside it.
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        FontId::proportional(9.5),
        if on { palette.accent_2 } else { palette.text_3 },
    );
    let track = Vec2::new(22.0, 12.0);
    let width = track.x + 6.0 + galley.size().x;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 16.0), Sense::click());
    let track_rect = Rect::from_center_size(egui::pos2(rect.left() + track.x / 2.0, rect.center().y), track);
    let fill = if on { palette.accent_bg } else { palette.surface_3 };
    ui.painter().rect_filled(track_rect, 6.0, fill);
    ui.painter().rect_stroke(
        track_rect,
        6.0,
        Stroke::new(
            1.0,
            if on {
                palette.accent_border
            } else {
                palette.border_2
            },
        ),
        egui::StrokeKind::Inside,
    );
    let knob = if on {
        track_rect.right() - 8.0
    } else {
        track_rect.left() + 6.0
    };
    ui.painter().circle_filled(
        egui::pos2(knob, track_rect.center().y),
        4.0,
        if on { palette.accent } else { palette.text_3 },
    );
    ui.painter().galley(
        egui::pos2(track_rect.right() + 6.0, rect.center().y - galley.size().y / 2.0),
        galley,
        if on { palette.accent_2 } else { palette.text_3 },
    );
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, label));
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.clicked()
}

/// A select box in the suite's language.
///
/// The button is the same surface, border and corner as the other controls, and the open
/// list uses the page surface instead of egui's neutral grey. The options are `(value, label)`
/// pairs; the label of the selected value is what the button shows. Returns whether the
/// selection changed.
///
/// The value type is compared with `PartialEq` and cloned only when an option is chosen, so
/// an option list can carry `String` device names or small `Copy` enums.
pub fn dropdown<T>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    selected: &mut T,
    options: &[(T, String)],
) -> bool
where
    T: Clone + PartialEq,
{
    dropdown_with_text_size(ui, id, selected, options, 9.5)
}

/// The same dropdown at the instrument bar's 8 px select size.
///
/// The command bar's ARP strip follows the mockup's 20 px selects; a full 9.5 px dropdown
/// needs wider boxes and steals width from the output monitor. The menu, surface and
/// selection language are shared with [`dropdown`]; only the text is smaller.
pub fn dropdown_compact<T>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    selected: &mut T,
    options: &[(T, String)],
) -> bool
where
    T: Clone + PartialEq,
{
    dropdown_with_text_size(ui, id, selected, options, 8.0)
}

fn dropdown_with_text_size<T>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    selected: &mut T,
    options: &[(T, String)],
    text_size: f32,
) -> bool
where
    T: Clone + PartialEq,
{
    let theme = theme::theme(ui.ctx());
    let palette = theme.palette;
    let selected_text = options
        .iter()
        .find(|(value, _)| value == selected)
        .map(|(_, label)| label.clone())
        .unwrap_or_default();
    let mut changed = false;
    ui.scope(|ui| {
        let visuals = &mut ui.style_mut().visuals;
        visuals.window_fill = palette.surface;
        visuals.window_stroke = Stroke::new(1.0, palette.border);
        visuals.window_corner_radius = egui::CornerRadius::same(2);
        visuals.menu_corner_radius = egui::CornerRadius::same(2);
        visuals.selection.bg_fill = palette.accent_bg;
        visuals.selection.stroke = Stroke::new(1.0, palette.accent_border);
        let widgets = &mut visuals.widgets;
        widgets.inactive.weak_bg_fill = palette.surface_3;
        widgets.hovered.weak_bg_fill = palette.accent_bg;
        widgets.active.weak_bg_fill = palette.accent_bg;
        widgets.open.weak_bg_fill = palette.accent_bg;
        widgets.inactive.bg_fill = palette.surface_3;
        widgets.hovered.bg_fill = palette.accent_bg;
        widgets.active.bg_fill = palette.accent_bg;
        widgets.open.bg_fill = palette.accent_bg;
        widgets.inactive.bg_stroke = Stroke::new(1.0, palette.border_2);
        widgets.hovered.bg_stroke = Stroke::new(1.0, palette.accent_border);
        widgets.active.bg_stroke = Stroke::new(1.0, palette.accent_border);
        widgets.open.bg_stroke = Stroke::new(1.0, palette.accent_border);
        widgets.inactive.fg_stroke = Stroke::new(1.0, palette.text_2);
        widgets.hovered.fg_stroke = Stroke::new(1.0, palette.text);
        widgets.active.fg_stroke = Stroke::new(1.0, palette.text);
        widgets.open.fg_stroke = Stroke::new(1.0, palette.text);
        for widget in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
            &mut widgets.open,
        ] {
            widget.corner_radius = egui::CornerRadius::same(4);
        }
        let chevron = palette.text_4;
        egui::ComboBox::from_id_salt(id)
            .width(ui.available_width())
            .truncate()
            .selected_text(RichText::new(selected_text).size(text_size).color(palette.text_2))
            .icon(move |ui, rect, _visuals, _open| {
                let center = rect.center();
                let half_width = 4.0;
                let half_height = 2.2;
                let stroke = Stroke::new(1.0, chevron);
                let bottom = egui::pos2(center.x, center.y + half_height);
                ui.painter().line_segment(
                    [egui::pos2(center.x - half_width, center.y - half_height), bottom],
                    stroke,
                );
                ui.painter().line_segment(
                    [bottom, egui::pos2(center.x + half_width, center.y - half_height)],
                    stroke,
                );
            })
            .show_ui(ui, |ui| {
                for (value, label) in options {
                    changed |= ui
                        .selectable_value(
                            selected,
                            value.clone(),
                            RichText::new(label).size(text_size).color(palette.text_2),
                        )
                        .changed();
                }
            });
    });
    changed
}

/// A menu button in the suite's language.
///
/// The closed button uses the secondary-button surface and the opened list uses the page
/// surface, border and accent selection instead of egui's neutral grey menu. The caller keeps
/// control of the label's size and colour, so a compact `…` trigger and a full-word trigger
/// share the same theming.
pub fn menu_button<R>(
    ui: &mut Ui,
    label: impl Into<egui::WidgetText>,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<Option<R>> {
    menu_button_sized(ui, label, Vec2::ZERO, add_contents)
}

/// The same themed menu button with an explicit minimum hit rectangle.
///
/// Use this for compact icon triggers such as `…` so the target can stay readable even when the
/// glyph alone would produce a very narrow button.
pub fn menu_button_sized<R>(
    ui: &mut Ui,
    label: impl Into<egui::WidgetText>,
    min_size: Vec2,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<Option<R>> {
    let palette = palette(ui.ctx());
    ui.scope(|ui| {
        button_style(ui, false);
        let visuals = &mut ui.style_mut().visuals;
        visuals.window_fill = palette.surface;
        visuals.window_stroke = Stroke::new(1.0, palette.border);
        visuals.window_corner_radius = egui::CornerRadius::same(2);
        visuals.menu_corner_radius = egui::CornerRadius::same(2);
        visuals.selection.bg_fill = palette.accent_bg;
        visuals.selection.stroke = Stroke::new(1.0, palette.accent_border);
        let widgets = &mut visuals.widgets;
        widgets.inactive.fg_stroke = Stroke::new(1.0, palette.text_2);
        widgets.hovered.fg_stroke = Stroke::new(1.0, palette.text);
        widgets.active.fg_stroke = Stroke::new(1.0, palette.text);
        widgets.open.fg_stroke = Stroke::new(1.0, palette.text);
        let (response, inner) =
            egui::menu::MenuButton::from_button(egui::Button::new(label).min_size(min_size))
                .ui(ui, add_contents);
        egui::InnerResponse::new(inner.map(|inner| inner.inner), response)
    })
    .inner
}

/// A slider in the switch's language: a label, the value in the accent, and a track wide
/// enough to place a value on.
///
/// The label is part of the control rather than a cell beside it: a row of sliders whose
/// names live in a fixed column puts the number a person is changing far from the word that
/// says what it changes. The track is the full width, the value is a badge at the right, and
/// the minimum and maximum are printed under the ends so a drag has a scale.
///
/// Keyboard: arrows by one, Page Up/Down by five, Home and End for the ends. Returns whether
/// the value changed.
pub fn slider(ui: &mut Ui, label: &str, value: &mut u16, min: u16, max: u16, suffix: &str) -> bool {
    let palette = palette(ui.ctx());
    let available = ui.available_width();
    let width = if available.is_finite() {
        available.max(24.0)
    } else {
        120.0
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 52.0), Sense::click_and_drag());
    let span = f32::from(max.saturating_sub(min)).max(1.0);
    let mut changed = false;

    // The name, and the value as the accent badge a person reads before dragging.
    ui.painter().text(
        egui::pos2(rect.left(), rect.top() + 1.0),
        egui::Align2::LEFT_TOP,
        label,
        FontId::proportional(theme::BODY_SMALL),
        palette.text_2,
    );
    let value_text = format!("{value}{suffix}");
    let value_galley = ui.painter().layout_no_wrap(
        value_text.clone(),
        FontId::new(theme::CAPTION, egui::FontFamily::Monospace),
        palette.accent,
    );
    let badge_width = value_galley.size().x + 18.0;
    let badge = Rect::from_min_size(
        egui::pos2(rect.right() - badge_width, rect.top() - 1.0),
        Vec2::new(badge_width, 21.0),
    );
    ui.painter()
        .rect_filled(badge, theme::radius_small(), palette.accent_bg);
    ui.painter().galley(
        egui::pos2(
            badge.center().x - value_galley.size().x / 2.0,
            badge.center().y - value_galley.size().y / 2.0,
        ),
        value_galley,
        palette.accent,
    );

    // The track, its filled part, and the knob.
    let track_y = rect.top() + 33.0;
    let track = Rect::from_min_max(
        egui::pos2(rect.left() + 2.0, track_y - 3.0),
        egui::pos2(rect.right() - 2.0, track_y + 3.0),
    );
    let fraction = (f32::from(value.saturating_sub(min)) / span).clamp(0.0, 1.0);
    ui.painter().rect_filled(track, 3.0, palette.surface_3);
    let knob_x = track.left() + track.width() * fraction;
    let filled = Rect::from_min_max(track.min, egui::pos2(knob_x, track.max.y));
    ui.painter().rect_filled(filled, 3.0, palette.accent);
    let hot = response.hovered() || response.dragged();
    let radius = if hot { 9.0 } else { 7.5 };
    ui.painter()
        .circle_filled(egui::pos2(knob_x, track_y), radius, Color32::WHITE);
    ui.painter().circle_stroke(
        egui::pos2(knob_x, track_y),
        radius,
        Stroke::new(2.0, palette.accent),
    );
    ui.painter().text(
        egui::pos2(track.left(), rect.bottom() - 1.0),
        egui::Align2::LEFT_BOTTOM,
        min.to_string(),
        FontId::proportional(theme::MICRO),
        palette.text_4,
    );
    ui.painter().text(
        egui::pos2(track.right(), rect.bottom() - 1.0),
        egui::Align2::RIGHT_BOTTOM,
        max.to_string(),
        FontId::proportional(theme::MICRO),
        palette.text_4,
    );

    // A click or a drag sets the value from the pointer's place on the track.
    if (response.clicked() || response.dragged())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let fraction = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0);
        let next = min + (fraction * span).round() as u16;
        if next != *value {
            *value = next;
            changed = true;
        }
    }
    if response.clicked() {
        response.request_focus();
    }
    if response.has_focus() {
        let mut step = 0_i32;
        ui.input(|input| {
            if input.key_pressed(egui::Key::ArrowLeft) || input.key_pressed(egui::Key::ArrowDown) {
                step -= 1;
            }
            if input.key_pressed(egui::Key::ArrowRight) || input.key_pressed(egui::Key::ArrowUp) {
                step += 1;
            }
            if input.key_pressed(egui::Key::PageDown) {
                step -= 5;
            }
            if input.key_pressed(egui::Key::PageUp) {
                step += 5;
            }
            if input.key_pressed(egui::Key::Home) {
                step = i32::from(min) - i32::from(*value);
            }
            if input.key_pressed(egui::Key::End) {
                step = i32::from(max) - i32::from(*value);
            }
        });
        if step != 0 {
            let next = (i32::from(*value) + step).clamp(i32::from(min), i32::from(max)) as u16;
            if next != *value {
                *value = next;
                changed = true;
            }
        }
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            theme::radius_small(),
            Stroke::new(1.0, palette.accent),
            egui::StrokeKind::Inside,
        );
    }
    response
        .widget_info(|| egui::WidgetInfo::slider(true, f64::from(*value), format!("{label}: {value_text}")));
    if response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if hot || response.has_focus() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    changed
}

/// A decimal slider in the same language as [`slider`].
///
/// The value is printed in the accent badge with `decimals` places, the track is linear
/// between `min` and `max`, and the pointer and keyboard steps quantise to the displayed
/// precision. The caller owns the value; the return value says whether it changed.
pub fn slider_f64(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    min: f64,
    max: f64,
    suffix: &str,
    decimals: usize,
) -> bool {
    slider_f64_impl(ui, label, value, min, max, suffix, decimals, None)
}

#[cfg(feature = "audio")]
pub(crate) fn slider_f64_with_default(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    min: f64,
    max: f64,
    suffix: &str,
    decimals: usize,
    default_value: f64,
) -> bool {
    slider_f64_impl(ui, label, value, min, max, suffix, decimals, Some(default_value))
}

fn slider_f64_impl(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    min: f64,
    max: f64,
    suffix: &str,
    decimals: usize,
    default_value: Option<f64>,
) -> bool {
    let palette = palette(ui.ctx());
    let decimals = decimals.min(6);
    if !value.is_finite() {
        *value = min;
    }
    let span = max - min;
    let span = if span.is_finite() && span > 0.0 { span } else { 1.0 };
    let available = ui.available_width();
    let width = if available.is_finite() {
        available.max(24.0)
    } else {
        120.0
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 52.0), Sense::click_and_drag());
    let mut changed = false;

    ui.painter().text(
        egui::pos2(rect.left(), rect.top() + 1.0),
        egui::Align2::LEFT_TOP,
        label,
        FontId::proportional(theme::BODY_SMALL),
        palette.text_2,
    );
    let value_text = format!("{:.*}{}", decimals, *value, suffix);
    let value_galley = ui.painter().layout_no_wrap(
        value_text.clone(),
        FontId::new(theme::CAPTION, egui::FontFamily::Monospace),
        palette.accent,
    );
    let badge_width = value_galley.size().x + 18.0;
    let badge = Rect::from_min_size(
        egui::pos2(rect.right() - badge_width, rect.top() - 1.0),
        Vec2::new(badge_width, 21.0),
    );
    ui.painter()
        .rect_filled(badge, theme::radius_small(), palette.accent_bg);
    ui.painter().galley(
        egui::pos2(
            badge.center().x - value_galley.size().x / 2.0,
            badge.center().y - value_galley.size().y / 2.0,
        ),
        value_galley,
        palette.accent,
    );

    let track_y = rect.top() + 33.0;
    let track = Rect::from_min_max(
        egui::pos2(rect.left() + 2.0, track_y - 3.0),
        egui::pos2(rect.right() - 2.0, track_y + 3.0),
    );
    let fraction = if span > 0.0 {
        ((*value - min) / span).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    ui.painter().rect_filled(track, 3.0, palette.surface_3);
    let knob_x = track.left() + track.width() * fraction;
    let filled = Rect::from_min_max(track.min, egui::pos2(knob_x, track.max.y));
    ui.painter().rect_filled(filled, 3.0, palette.accent);
    let hot = response.hovered() || response.dragged();
    let radius = if hot { 9.0 } else { 7.5 };
    ui.painter()
        .circle_filled(egui::pos2(knob_x, track_y), radius, Color32::WHITE);
    ui.painter().circle_stroke(
        egui::pos2(knob_x, track_y),
        radius,
        Stroke::new(2.0, palette.accent),
    );
    ui.painter().text(
        egui::pos2(track.left(), rect.bottom() - 1.0),
        egui::Align2::LEFT_BOTTOM,
        min.to_string(),
        FontId::proportional(theme::MICRO),
        palette.text_4,
    );
    ui.painter().text(
        egui::pos2(track.right(), rect.bottom() - 1.0),
        egui::Align2::RIGHT_BOTTOM,
        max.to_string(),
        FontId::proportional(theme::MICRO),
        palette.text_4,
    );

    let step = 10_f64.powi(-(decimals as i32));
    if (response.clicked() || response.dragged())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let fraction = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0);
        let raw = min + f64::from(fraction) * span;
        let next = ((raw / step).round() * step).clamp(min, max);
        if (next - *value).abs() > 1e-12 {
            *value = next;
            changed = true;
        }
    }
    if response.clicked() {
        response.request_focus();
    }
    if response.has_focus() {
        let mut delta = 0.0_f64;
        ui.input(|input| {
            if input.key_pressed(egui::Key::ArrowLeft) || input.key_pressed(egui::Key::ArrowDown) {
                delta -= step;
            }
            if input.key_pressed(egui::Key::ArrowRight) || input.key_pressed(egui::Key::ArrowUp) {
                delta += step;
            }
            if input.key_pressed(egui::Key::PageDown) {
                delta -= step * 10.0;
            }
            if input.key_pressed(egui::Key::PageUp) {
                delta += step * 10.0;
            }
            if input.key_pressed(egui::Key::Home) {
                delta = min - *value;
            }
            if input.key_pressed(egui::Key::End) {
                delta = max - *value;
            }
        });
        if delta != 0.0 {
            let next = (*value + delta).clamp(min, max);
            if (next - *value).abs() > 1e-12 {
                *value = next;
                changed = true;
            }
        }
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            theme::radius_small(),
            Stroke::new(1.0, palette.accent),
            egui::StrokeKind::Inside,
        );
    }
    if let Some(default_value) = default_value.filter(|default| default.is_finite()) {
        let mut reset = false;
        response.context_menu(|ui| {
            if ui.button("Reset to default").clicked() {
                reset = true;
                ui.close();
            }
        });
        if reset {
            let next = default_value.clamp(min, max);
            if (next - *value).abs() > 1e-12 {
                *value = next;
                changed = true;
            }
        }
    }
    response.widget_info(|| egui::WidgetInfo::slider(true, *value, format!("{label}: {value_text}")));
    if response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if hot || response.has_focus() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    changed
}

/// A decimal slider on a logarithmic track.
///
/// The value is printed in the accent badge, the pointer maps linearly in `ln(value)` between
/// `min` and `max`, and the track labels its endpoints plus every power of ten between them.
/// This is the frequency-like control: `20 Hz` to `20 kHz` gets useful resolution at the low
/// end rather than a single pixel for the whole audible bass range. `min` must be positive;
/// an unusable range leaves the value alone and draws nothing. The caller owns the value and
/// the return value says whether it changed.
pub fn slider_log_f64(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    min: f64,
    max: f64,
    suffix: &str,
    decimals: usize,
) -> bool {
    slider_log_f64_impl(ui, label, value, min, max, suffix, decimals, None)
}

#[cfg(feature = "audio")]
pub(crate) fn slider_log_f64_with_default(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    min: f64,
    max: f64,
    suffix: &str,
    decimals: usize,
    default_value: f64,
) -> bool {
    slider_log_f64_impl(ui, label, value, min, max, suffix, decimals, Some(default_value))
}

fn slider_log_f64_impl(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    min: f64,
    max: f64,
    suffix: &str,
    decimals: usize,
    default_value: Option<f64>,
) -> bool {
    if !min.is_finite() || !max.is_finite() || min <= 0.0 || max <= min {
        return false;
    }
    let palette = palette(ui.ctx());
    let decimals = decimals.min(6);
    if !value.is_finite() {
        *value = min;
    }
    *value = value.clamp(min, max);
    let available = ui.available_width();
    let width = if available.is_finite() {
        available.max(24.0)
    } else {
        120.0
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 58.0), Sense::click_and_drag());
    let mut changed = false;

    ui.painter().text(
        egui::pos2(rect.left(), rect.top() + 1.0),
        egui::Align2::LEFT_TOP,
        label,
        FontId::proportional(theme::BODY_SMALL),
        palette.text_2,
    );
    let value_text = format!("{:.*}{}", decimals, *value, suffix);
    let value_galley = ui.painter().layout_no_wrap(
        value_text.clone(),
        FontId::new(theme::CAPTION, egui::FontFamily::Monospace),
        palette.accent,
    );
    let badge_width = value_galley.size().x + 18.0;
    let badge = Rect::from_min_size(
        egui::pos2(rect.right() - badge_width, rect.top() - 1.0),
        Vec2::new(badge_width, 21.0),
    );
    ui.painter()
        .rect_filled(badge, theme::radius_small(), palette.accent_bg);
    ui.painter().galley(
        egui::pos2(
            badge.center().x - value_galley.size().x / 2.0,
            badge.center().y - value_galley.size().y / 2.0,
        ),
        value_galley,
        palette.accent,
    );

    let track_y = rect.top() + 31.0;
    let track = Rect::from_min_max(
        egui::pos2(rect.left() + 2.0, track_y - 3.0),
        egui::pos2(rect.right() - 2.0, track_y + 3.0),
    );
    let fraction = log_fraction(*value, min, max);
    ui.painter().rect_filled(track, 3.0, palette.surface_3);
    let knob_x = track.left() + track.width() * fraction as f32;
    let filled = Rect::from_min_max(track.min, egui::pos2(knob_x, track.max.y));
    ui.painter().rect_filled(filled, 3.0, palette.accent);
    let hot = response.hovered() || response.dragged();
    let radius = if hot { 9.0 } else { 7.5 };
    ui.painter()
        .circle_filled(egui::pos2(knob_x, track_y), radius, Color32::WHITE);
    ui.painter().circle_stroke(
        egui::pos2(knob_x, track_y),
        radius,
        Stroke::new(2.0, palette.accent),
    );

    let mut ticks = Vec::new();
    ticks.push(min);
    let mut power = 10_f64.powi(min.log10().ceil() as i32);
    while power < max {
        if power > min {
            ticks.push(power);
        }
        power *= 10.0;
    }
    ticks.push(max);
    for (index, tick) in ticks.iter().enumerate() {
        let x = track.left() + track.width() * log_fraction(*tick, min, max) as f32;
        ui.painter().line_segment(
            [
                egui::pos2(x, track.bottom() + 2.0),
                egui::pos2(x, track.bottom() + 5.0),
            ],
            Stroke::new(1.0, palette.border_2),
        );
        let alignment = if index + 1 == ticks.len() {
            egui::Align2::RIGHT_TOP
        } else if index == 0 {
            egui::Align2::LEFT_TOP
        } else {
            egui::Align2::CENTER_TOP
        };
        ui.painter().text(
            egui::pos2(x, track.bottom() + 6.0),
            alignment,
            log_tick_label(*tick),
            FontId::new(theme::MICRO, egui::FontFamily::Monospace),
            palette.text_4,
        );
    }

    let step = 10_f64.powi(-(decimals as i32));
    if (response.clicked() || response.dragged())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let fraction = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64;
        let raw = min * (max / min).powf(fraction);
        let next = ((raw / step).round() * step).clamp(min, max);
        if (next - *value).abs() > 1e-12 {
            *value = next;
            changed = true;
        }
    }
    if response.clicked() {
        response.request_focus();
    }
    if response.has_focus() {
        let current_fraction = log_fraction(*value, min, max);
        let mut target_fraction = current_fraction;
        let mut use_target = false;
        ui.input(|input| {
            if input.key_pressed(egui::Key::ArrowLeft) || input.key_pressed(egui::Key::ArrowDown) {
                target_fraction -= 0.005;
                use_target = true;
            }
            if input.key_pressed(egui::Key::ArrowRight) || input.key_pressed(egui::Key::ArrowUp) {
                target_fraction += 0.005;
                use_target = true;
            }
            if input.key_pressed(egui::Key::PageDown) {
                target_fraction -= 0.05;
                use_target = true;
            }
            if input.key_pressed(egui::Key::PageUp) {
                target_fraction += 0.05;
                use_target = true;
            }
            if input.key_pressed(egui::Key::Home) {
                target_fraction = 0.0;
                use_target = true;
            }
            if input.key_pressed(egui::Key::End) {
                target_fraction = 1.0;
                use_target = true;
            }
        });
        if use_target {
            let raw = min * (max / min).powf(target_fraction.clamp(0.0, 1.0));
            let next = ((raw / step).round() * step).clamp(min, max);
            if (next - *value).abs() > 1e-12 {
                *value = next;
                changed = true;
            }
        }
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            theme::radius_small(),
            Stroke::new(1.0, palette.accent),
            egui::StrokeKind::Inside,
        );
    }
    if let Some(default_value) = default_value.filter(|default| default.is_finite()) {
        let mut reset = false;
        response.context_menu(|ui| {
            if ui.button("Reset to default").clicked() {
                reset = true;
                ui.close();
            }
        });
        if reset {
            let next = default_value.clamp(min, max);
            if (next - *value).abs() > 1e-12 {
                *value = next;
                changed = true;
            }
        }
    }
    response.widget_info(|| egui::WidgetInfo::slider(true, *value, format!("{label}: {value_text}")));
    if response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if hot || response.has_focus() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    changed
}

fn log_fraction(value: f64, min: f64, max: f64) -> f64 {
    if value <= 0.0 || max <= min || min <= 0.0 {
        return 0.0;
    }
    ((value.ln() - min.ln()) / (max / min).ln()).clamp(0.0, 1.0)
}

fn log_tick_label(value: f64) -> String {
    let rounded = value.round();
    if (value - rounded).abs() < 1e-9 && rounded >= 1_000.0 {
        format!("{}k", rounded / 1_000.0)
    } else {
        format!("{rounded}")
    }
}

/// A secondary button, sized like the ones in the design.
///
/// The fill lives in the widget's *visuals* rather than in a `Button::fill`, which is
/// what gives it the same hover step as a rail row: surface, then the quieter surface,
/// then the quiet fill while pressed.
pub fn button(ui: &mut Ui, text: &str) -> egui::Response {
    button_enabled(ui, text, true)
}

/// A secondary button that may be disabled.
pub fn button_enabled(ui: &mut Ui, text: &str, enabled: bool) -> egui::Response {
    ui.scope(|ui| {
        button_style(ui, false);
        ui.add_enabled(
            enabled,
            egui::Button::new(
                RichText::new(text)
                    .size(theme::BODY_SMALL)
                    .color(palette(ui.ctx()).text_2),
            )
            .corner_radius(theme::radius())
            .min_size(Vec2::new(0.0, 28.0)),
        )
    })
    .inner
}

/// A primary button.
pub fn primary_button(ui: &mut Ui, text: &str) -> egui::Response {
    primary_button_enabled(ui, text, true)
}

/// A primary button that may be disabled.
pub fn primary_button_enabled(ui: &mut Ui, text: &str, enabled: bool) -> egui::Response {
    ui.scope(|ui| {
        button_style(ui, true);
        ui.add_enabled(
            enabled,
            egui::Button::new(
                RichText::new(text)
                    .size(theme::BODY_SMALL)
                    .strong()
                    .color(palette(ui.ctx()).accent_fg),
            )
            .corner_radius(theme::radius())
            .min_size(Vec2::new(0.0, 28.0)),
        )
    })
    .inner
}

/// How prominent a button is.
///
/// The suite drew four kinds in three places before this existed: a primary action, the
/// ordinary one, a low-emphasis one, and the one that destroys something. They are the same
/// four in every application, so they are one enum and one drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// The one thing to do on a surface.
    Primary,
    /// Everything else.
    Secondary,
    /// A low-emphasis action.
    Ghost,
    /// Something destructive.
    Danger,
}

/// A button with a kind and an optional icon.
///
/// The launcher, finance and ranger each grew this function separately; the kit now draws
/// it once, with the palette's own hover step and the suite's label face.
pub fn button_with(
    ui: &mut Ui,
    kind: ButtonKind,
    icon: Option<Icon>,
    text: &str,
    enabled: bool,
) -> egui::Response {
    button_with_width(ui, kind, icon, text, enabled, None)
}

/// The same button, stretched across the width available.
pub fn button_with_full(
    ui: &mut Ui,
    kind: ButtonKind,
    icon: Option<Icon>,
    text: &str,
    enabled: bool,
) -> egui::Response {
    let width = ui.available_width();
    button_with_width(ui, kind, icon, text, enabled, Some(width))
}

/// The one implementation behind [`button_with`] and [`button_with_full`].
fn button_with_width(
    ui: &mut Ui,
    kind: ButtonKind,
    icon: Option<Icon>,
    text: &str,
    enabled: bool,
    width_override: Option<f32>,
) -> egui::Response {
    let theme = theme::theme(ui.ctx());
    let palette = theme.palette;
    let (base, hover, pressed, foreground, stroke) = match kind {
        ButtonKind::Primary => (
            palette.accent,
            palette.accent_2,
            palette.accent_2,
            palette.accent_fg,
            Stroke::NONE,
        ),
        ButtonKind::Secondary => (
            palette.surface_2,
            palette.surface_3,
            palette.surface_3,
            palette.text,
            Stroke::new(1.0, palette.border),
        ),
        ButtonKind::Ghost => (
            Color32::TRANSPARENT,
            palette.surface_3,
            palette.surface_3,
            palette.text_2,
            Stroke::NONE,
        ),
        ButtonKind::Danger => (
            palette.surface_2,
            Palette::tint(palette.danger, 46),
            Palette::tint(palette.danger, 74),
            palette.danger,
            Stroke::new(1.0, Palette::tint(palette.danger, 90)),
        ),
    };

    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), theme.strong(TextRole::Label), foreground);

    let icon_size = 15.0;
    let gap = if icon.is_some() { theme.spacing.sm } else { 0.0 };
    let width = galley.size().x + if icon.is_some() { icon_size + gap } else { 0.0 } + theme.spacing.md * 2.0;
    let size = egui::vec2(width_override.unwrap_or(width.max(64.0)), 32.0);

    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(size, sense);

    if ui.is_rect_visible(rect) {
        let hovered = enabled && response.hovered();
        let fill = if !enabled {
            base.gamma_multiply(0.5)
        } else if response.is_pointer_button_down_on() {
            pressed
        } else if hovered {
            hover
        } else {
            base
        };
        // The pointer has to change something a person can see without hunting for it: a
        // secondary button's hairline becomes a boundary, a ghost button's label brightens.
        let stroke = match (kind, hovered) {
            (ButtonKind::Secondary, true) => Stroke::new(1.0, palette.border_2),
            (ButtonKind::Primary, true) => Stroke::new(1.0, palette.accent_2),
            (ButtonKind::Danger, true) => Stroke::new(1.0, Palette::tint(palette.danger, 140)),
            _ => stroke,
        };
        let foreground = if !enabled {
            palette.text_3
        } else if hovered && kind == ButtonKind::Ghost {
            palette.text
        } else {
            foreground
        };

        let painter = ui.painter();
        painter.rect(
            rect,
            theme.radii.corner_medium(),
            fill,
            stroke,
            egui::StrokeKind::Inside,
        );

        let mut left = rect.left() + theme.spacing.md;
        if let Some(icon) = icon {
            let icon_rect = egui::Rect::from_min_size(
                egui::pos2(left, rect.center().y - icon_size / 2.0),
                egui::vec2(icon_size, icon_size),
            );
            icons::draw(painter, icon_rect, foreground, icon);
            left += icon_size + gap;
        }
        painter.galley(
            egui::pos2(left, rect.center().y - galley.size().y / 2.0),
            galley,
            foreground,
        );
    }

    // A painted button is still a button: without this the accessibility tree has the
    // label but no role, so a screen reader reads a word where a control should be and an
    // automation client cannot press it.
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, text));
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Put the button colours in this `Ui`'s widget visuals for the next add.
///
/// A `Button::fill` wins over every state, so a button with an explicit fill is the same
/// colour under the pointer as away from it. These are the three states egui asks for,
/// and they mirror the rail's own hover step.
fn button_style(ui: &mut Ui, primary: bool) {
    let palette = palette(ui.ctx());
    let widgets = &mut ui.style_mut().visuals.widgets;
    if primary {
        widgets.inactive.weak_bg_fill = palette.accent;
        widgets.hovered.weak_bg_fill = palette.accent_2;
        widgets.active.weak_bg_fill = palette.accent_2;
        widgets.inactive.bg_stroke = Stroke::new(1.0, palette.accent);
        widgets.hovered.bg_stroke = Stroke::new(1.0, palette.accent_2);
        widgets.active.bg_stroke = Stroke::new(1.0, palette.accent_2);
    } else {
        widgets.inactive.weak_bg_fill = palette.surface;
        widgets.hovered.weak_bg_fill = palette.surface_2;
        widgets.active.weak_bg_fill = palette.surface_3;
        widgets.inactive.bg_stroke = Stroke::new(1.0, palette.border_2);
        widgets.hovered.bg_stroke = Stroke::new(1.0, palette.accent_border);
        widgets.active.bg_stroke = Stroke::new(1.0, palette.accent_border);
    }
}

/// A square button holding only an icon.
///
/// `tooltip` is the only label the button has, so it is not optional in spirit: an icon
/// with no word is a guess, and the tooltip is where the guess is answered. An empty
/// string draws no tooltip at all.
pub fn icon_button(ui: &mut Ui, icon: Icon, tooltip: &str, enabled: bool) -> egui::Response {
    icon_button_sized(ui, icon, tooltip, enabled, 32.0)
}

/// The same icon button at a chosen square size.
///
/// The instrument bar's top actions use the mockup's 27 px target instead of the default
/// 32 px one. The glyph stays proportional; the hit rectangle never drops below the 24 px
/// accessible minimum.
pub fn icon_button_sized(ui: &mut Ui, icon: Icon, tooltip: &str, enabled: bool, size: f32) -> egui::Response {
    let size = size.clamp(24.0, 64.0);
    let theme = theme::theme(ui.ctx());
    let palette = theme.palette;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), sense);

    if ui.is_rect_visible(rect) {
        if enabled && (response.hovered() || response.is_pointer_button_down_on()) {
            let fill = if response.is_pointer_button_down_on() {
                palette.surface_3
            } else {
                palette.surface_2
            };
            ui.painter().rect_filled(rect, theme.radii.corner_medium(), fill);
        }
        let colour = if !enabled {
            palette.text_3
        } else if response.hovered() {
            palette.text
        } else {
            palette.text_2
        };
        icons::draw(ui.painter(), rect.shrink(size * 0.25), colour, icon);
    }

    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tooltip));

    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

/// A square icon button that shows whether it is the chosen one.
///
/// [`icon_button`] cannot say "this is the current one": a hover and a selection would
/// look the same. The chosen one gets an accent tint behind it and accent ink on it,
/// which is how a person already reads the selected row in a rail.
pub fn icon_toggle(ui: &mut Ui, icon: Icon, selected: bool, tooltip: &str, enabled: bool) -> egui::Response {
    let theme = theme::theme(ui.ctx());
    let palette = theme.palette;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(32.0), sense);

    if ui.is_rect_visible(rect) {
        let fill = if selected {
            Palette::tint(palette.accent, if theme.dark { 46 } else { 30 })
        } else if enabled && response.is_pointer_button_down_on() {
            palette.surface_3
        } else if enabled && response.hovered() {
            palette.surface_2
        } else {
            Color32::TRANSPARENT
        };
        if fill != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, theme.radii.corner_medium(), fill);
        }

        let colour = if selected {
            palette.accent
        } else if !enabled {
            palette.text_3
        } else if response.hovered() {
            palette.text
        } else {
            palette.text_2
        };
        icons::draw(ui.painter(), rect.shrink(8.0), colour, icon);
    }

    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, tooltip));

    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

/// A selected icon action at the instrument bar's compact 27 px size.
///
/// The Signal Deck shows its light-theme action as a bordered accent tile while the dark-theme
/// action is plain; this is the selected-state counterpart to [`icon_button_sized`] for that
/// small target. The fill, border and ink follow the mockup's action tile rather than the
/// larger generic toggle.
pub fn icon_toggle_sized(
    ui: &mut Ui,
    icon: Icon,
    selected: bool,
    tooltip: &str,
    enabled: bool,
    size: f32,
) -> egui::Response {
    let size = size.clamp(24.0, 64.0);
    let theme = theme::theme(ui.ctx());
    let palette = theme.palette;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), sense);

    if ui.is_rect_visible(rect) {
        if selected {
            ui.painter()
                .rect_filled(rect, theme.radii.corner_medium(), palette.accent_bg);
            ui.painter().rect_stroke(
                rect,
                theme.radii.corner_medium(),
                Stroke::new(1.0, palette.accent_border),
                egui::StrokeKind::Inside,
            );
        } else if enabled && (response.is_pointer_button_down_on() || response.hovered()) {
            let fill = if response.is_pointer_button_down_on() {
                palette.surface_3
            } else {
                palette.surface_2
            };
            ui.painter().rect_filled(rect, theme.radii.corner_medium(), fill);
        }
        let colour = if selected {
            palette.accent_2
        } else if !enabled {
            palette.text_3
        } else if response.hovered() {
            palette.text
        } else {
            palette.text_2
        };
        icons::draw(ui.painter(), rect.shrink(size * 0.25), colour, icon);
    }

    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, tooltip));

    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

/// A text field for filtering a list, sized for the right-hand end of a page header.
pub fn search_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> egui::Response {
    let theme = theme::theme(ui.ctx());
    ui.add(
        egui::TextEdit::singleline(text)
            .hint_text(hint)
            .desired_width(width)
            .font(theme.font(TextRole::Body))
            .margin(egui::Margin::symmetric(theme.spacing.md as i8, 7)),
    )
}

/// A hairline rule, with a gap above and below it.
pub fn separator(ui: &mut Ui) {
    let theme = theme::theme(ui.ctx());
    ui.add_space(theme.spacing.md);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::ZERO, theme.palette.border);
    ui.add_space(theme.spacing.md);
}

/// A label with an icon before it, on one line.
pub fn icon_label(ui: &mut Ui, icon: Icon, text: &str, tone: Tone) {
    let theme = theme::theme(ui.ctx());
    let (foreground, _, _) = colours(tone, &theme.palette);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
        icons::draw(ui.painter(), rect, foreground, icon);
        ui.add_space(theme.spacing.xs);
        ui.label(
            RichText::new(text)
                .size(theme.size(TextRole::Caption))
                .color(theme.palette.text_2),
        );
    });
}

/// A labelled text field, for the forms.
pub fn field(ui: &mut Ui, label: &str, hint: &str, value: &mut String) {
    let palette = palette(ui.ctx());
    ui.label(
        RichText::new(label)
            .size(theme::BODY_SMALL)
            .strong()
            .color(palette.text_2),
    );
    ui.add_space(6.0);
    ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width(f32::INFINITY)
            .font(TextStyle::Body)
            .margin(egui::Margin::symmetric(10, 7)),
    );
    ui.add_space(8.0);
}

/// A number, big, in the place a page states its total.
pub fn figure(ui: &mut Ui, value: &str) {
    let palette = palette(ui.ctx());
    ui.label(
        RichText::new(value)
            .size(theme::FIGURE_SMALL)
            .strong()
            .color(palette.text),
    );
}

/// One column of a table.
#[derive(Debug, Clone, Copy)]
pub struct Column {
    /// The heading.
    pub label: &'static str,
    /// A fixed width, or `0.0` to share whatever the fixed columns leave.
    pub width: f32,
    /// Where the content sits inside its column.
    pub align: Align,
    /// Whether the table may leave this column out when the window is too narrow for the
    /// whole set.
    pub optional: bool,
}

impl Column {
    /// A flexible column.
    #[must_use]
    pub fn new(label: &'static str) -> Self {
        Self {
            label,
            width: 0.0,
            align: Align::LEFT,
            optional: false,
        }
    }

    /// A column of a fixed width.
    #[must_use]
    pub fn at(label: &'static str, width: f32) -> Self {
        Self {
            label,
            width,
            align: Align::LEFT,
            optional: false,
        }
    }

    /// Right-align it, which is what a number wants.
    #[must_use]
    pub fn right(mut self) -> Self {
        self.align = Align::RIGHT;
        self
    }

    /// Mark it as one the table can do without.
    ///
    /// For a figure that is already stated in the row above, or on another page: nine
    /// columns squeezed into a small window gives nine columns of two letters, and six
    /// proper ones is a table. Optional columns are dropped together, and only when
    /// keeping them would shrink every column past three quarters of its authored width.
    #[must_use]
    pub fn optional(mut self) -> Self {
        self.optional = true;
        self
    }

    /// What the column would like, for deciding whether the set fits.
    fn wanted(&self) -> f32 {
        if self.width > 0.0 { self.width } else { 160.0 }
    }
}

/// Which columns fit. See [`Column::optional`].
fn visible_columns(columns: &[Column], available: f32) -> Vec<bool> {
    let wanted: f32 = columns.iter().map(Column::wanted).sum();
    let squeeze = available / wanted.max(1.0);
    // Three quarters is about the point where a column's heading stops fitting and every
    // cell starts wrapping mid-word.
    let keep_optional = squeeze >= 0.75;
    columns
        .iter()
        .map(|column| !column.optional || keep_optional)
        .collect()
}

/// The columns that survived, in order.
fn kept(columns: &[Column], visible: &[bool]) -> Vec<Column> {
    columns
        .iter()
        .zip(visible)
        .filter(|(_, shown)| **shown)
        .map(|(column, _)| *column)
        .collect()
}

/// Work out each column's width from what it holds.
///
/// The table is `width: 100%`, so the columns must add up to the room; what changed is how
/// the room is divided. It used to be shared equally among the flexible columns, which gave
/// a heading and a file path the same points and let the path run into the column after it.
/// It is now shared in proportion to what each column asked for (its widest cell, and never
/// less than a word), so a column whose content is twice as wide gets about twice the width,
/// and the total still lands exactly on the table's edge.
///
/// An authored width is a floor, not a request: a caller that said 170 points meant it.
fn widths_for(available: f32, columns: &[Column], natural: &[f32]) -> Vec<f32> {
    let available = available.max(160.0);
    let wants: Vec<f32> = columns
        .iter()
        .zip(natural)
        .map(|(column, measured)| {
            if column.width > 0.0 {
                column.width
            } else {
                measured.max(MIN_COLUMN)
            }
        })
        .collect();
    let total: f32 = wants.iter().sum();
    if !total.is_finite() || total <= 0.0 {
        return vec![MIN_COLUMN; columns.len()];
    }
    let scale = available / total;
    wants.iter().map(|want| want * scale).collect()
}

/// The narrowest a flexible column may become: about a word at the body size.
const MIN_COLUMN: f32 = 72.0;
/// The air between two columns.
///
/// Not `item_spacing` by accident: the widths are computed from the space left after
/// these gutters, so a row's columns and its heading line up to the point and the last
/// column ends exactly at the table's edge.
const COLUMN_GUTTER: f32 = 12.0;

/// How many rows a table measures before it stops: a column's width is decided by its head.
const MEASURED_ROWS: usize = 40;

/// The width the widest cell in each column wants, in kept-column order.
///
/// The rows are drawn into a child `Ui` that is invisible and disabled, at an unbounded
/// width, so nothing reaches the screen and a cell whose content is a button cannot be
/// pressed twice. Only [`MEASURED_ROWS`] rows are measured: a hundred-row table should not
/// pay for a second pass over all of it, and rows below the fold rarely ask for a width the
/// first forty did not.
fn measure_cells<T>(
    ui: &mut Ui,
    columns: &[Column],
    visible: &[bool],
    items: &[T],
    row: &mut impl FnMut(&mut Cells<'_, '_>, &T),
) -> Vec<f32> {
    let kept_count = visible.iter().filter(|shown| **shown).count();
    let mut natural = vec![0.0_f32; kept_count];
    if items.is_empty() || kept_count == 0 {
        return natural;
    }
    let rect = Rect::from_min_size(
        ui.next_widget_position(),
        Vec2::new(ui.available_width().max(160.0), 0.0),
    );
    let mut scratch = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    scratch.set_invisible();
    for item in items.iter().take(MEASURED_ROWS) {
        let mut cells = Cells::measuring(&mut scratch, columns, visible, &mut natural);
        row(&mut cells, item);
    }
    natural
}

/// The width a column's heading needs, so a narrow column never truncates its own label.
fn heading_width(ui: &Ui, label: &str) -> f32 {
    let text = label.to_uppercase();
    // The tracking `micro_label` sets by hand, which a plain measurement does not know about.
    let tracking = 0.6 * text.chars().count() as f32;
    ui.painter()
        .layout_no_wrap(text, FontId::proportional(theme::MICRO), Color32::WHITE)
        .size()
        .x
        + tracking
}

/// A table: a heading row and one row per item, with hairlines between.
///
/// The design's tables are `width: 100%` with auto columns; this distributes the same
/// way, fixed widths first and the rest sharing what is left. Cells are filled by
/// calling the accessors on [`Cells`] in column order, which is what keeps a row from
/// drifting out of step with its heading.
///
/// Three details make it a table rather than a row of boxes. Each cell is given its
/// width as a *minimum* — `allocate_ui_with_layout` otherwise shrinks a cell to its
/// content and the columns become ragged, which is what a table is not. The gutter
/// between columns is subtracted before the widths are worked out, so a money column and
/// the one after it never touch. And every cell starts at the top of its row
/// (`horizontal_top`), so a row whose client name carries a second line of caption does
/// not push its money to the middle of the row while the row above sits at the top.
pub fn table<T>(
    ui: &mut Ui,
    columns: &[Column],
    items: &[T],
    highlight: impl Fn(&T) -> bool,
    mut row: impl FnMut(&mut Cells<'_, '_>, &T),
) {
    let palette = palette(ui.ctx());
    let room = (ui.available_width() - 20.0).max(160.0);
    let visible = visible_columns(columns, room);
    let shown = kept(columns, &visible);
    let gutters = COLUMN_GUTTER * shown.len().saturating_sub(1) as f32;
    // What the cells want, measured before a single one is drawn: the widest row decides,
    // and no column is narrower than its own heading. This is the pass that keeps a path out
    // of the column after it.
    let mut natural = measure_cells(ui, columns, &visible, items, &mut row);
    for (slot, column) in natural.iter_mut().zip(shown.iter()) {
        *slot = slot.max(heading_width(ui, column.label));
    }
    let widths = widths_for((room - gutters).max(160.0), &shown, &natural);

    egui::Frame::new()
        .fill(palette.surface_2)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.x = COLUMN_GUTTER;
            ui.horizontal_top(|ui| {
                let mut width = widths.iter();
                for (index, column) in columns.iter().enumerate() {
                    if !visible.get(index).copied().unwrap_or(true) {
                        continue;
                    }
                    let width = width.next().copied().unwrap_or(80.0);
                    ui.allocate_ui_with_layout(Vec2::new(width, 0.0), Layout::top_down(column.align), |ui| {
                        ui.set_min_width(width);
                        micro_label(ui, column.label, palette.text_3);
                    });
                }
            });
        });

    for item in items {
        let fill = if highlight(item) {
            palette.accent_bg
        } else {
            Color32::TRANSPARENT
        };
        let response = egui::Frame::new()
            .fill(fill)
            .inner_margin(egui::Margin::symmetric(10, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.x = COLUMN_GUTTER;
                ui.horizontal_top(|ui| {
                    let mut cells = Cells::new(ui, &widths, columns, &visible);
                    row(&mut cells, item);
                });
            });
        let rect = response.response.rect;
        ui.painter()
            .hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, palette.border));
    }
}

/// The pen a table row writes with: one call per column, in order.
pub struct Cells<'u, 'c> {
    ui: &'u mut Ui,
    widths: &'c [f32],
    columns: &'c [Column],
    visible: &'c [bool],
    index: usize,
    /// How many of the columns so far were kept, which is where the widths are.
    drawn: usize,
    /// Set in a measuring pass: the widest content seen for each kept column.
    measured: Option<&'c mut [f32]>,
}

impl<'u, 'c> Cells<'u, 'c> {
    fn new(ui: &'u mut Ui, widths: &'c [f32], columns: &'c [Column], visible: &'c [bool]) -> Self {
        Self {
            ui,
            widths,
            columns,
            visible,
            index: 0,
            drawn: 0,
            measured: None,
        }
    }

    /// A pen that measures instead of drawing.
    fn measuring(
        ui: &'u mut Ui,
        columns: &'c [Column],
        visible: &'c [bool],
        measured: &'c mut [f32],
    ) -> Self {
        Self {
            ui,
            widths: &[],
            columns,
            visible,
            index: 0,
            drawn: 0,
            measured: Some(measured),
        }
    }

    /// Move to the next column and draw in it — or, for a column the table dropped, do
    /// nothing at all, which is why a page writes every cell whether or not it is shown.
    fn advance(&mut self, add: impl FnOnce(&mut Ui)) {
        let Some(column) = self.columns.get(self.index) else {
            return;
        };
        let shown = self.visible.get(self.index).copied().unwrap_or(true);
        self.index += 1;
        if !shown {
            return;
        }
        let align = column.align;
        let drawn = self.drawn;
        self.drawn += 1;
        let Self {
            ui, widths, measured, ..
        } = self;
        if let Some(measured) = measured.as_mut() {
            // Unbounded, invisible and disabled: the cell is laid out at the width its
            // content wants, nothing reaches the screen, and a button inside a cell cannot
            // be pressed by the act of measuring it.
            let response = ui.allocate_ui_with_layout(Vec2::new(0.0, 0.0), Layout::top_down(align), |ui| {
                ui.set_max_width(f32::INFINITY);
                add(ui);
            });
            if let Some(slot) = measured.get_mut(drawn) {
                *slot = slot.max(response.response.rect.width());
            }
            return;
        }
        let width = widths.get(drawn).copied().unwrap_or(80.0);
        ui.allocate_ui_with_layout(Vec2::new(width, 0.0), Layout::top_down(align), |ui| {
            // The width is a minimum as well as a maximum: a cell that shrank to its
            // text would put every column after it in a different place on each row.
            ui.set_min_width(width);
            ui.set_max_width(width);
            add(ui);
        });
    }

    /// Plain text.
    pub fn text(&mut self, value: &str) {
        let palette = palette(self.ui.ctx());
        self.advance(|ui| {
            ui.label(RichText::new(value).size(theme::BODY).color(palette.text));
        });
    }

    /// The row's subject, in the emphasis the design gives it.
    pub fn strong(&mut self, value: &str) {
        let palette = palette(self.ui.ctx());
        self.advance(|ui| {
            ui.label(
                RichText::new(value)
                    .size(theme::BODY)
                    .strong()
                    .color(palette.text),
            );
        });
    }

    /// A quiet cell: a caption, a legal basis.
    pub fn muted(&mut self, value: &str) {
        let palette = palette(self.ui.ctx());
        self.advance(|ui| {
            ui.label(RichText::new(value).size(theme::CAPTION).color(palette.text_3));
        });
    }

    /// An identifier, a hash or a timestamp, in the monospace face.
    ///
    /// Monospace is for values a person *compares character by character* — a source id,
    /// a stored file name, a hash in the Cofre. It is not for money: a price is read as a
    /// quantity, and setting it in a coding face puts the table in two alphabets at once,
    /// which is what made the invoices table look assembled rather than designed.
    pub fn mono(&mut self, value: &str) {
        let palette = palette(self.ui.ctx());
        self.advance(|ui| {
            ui.label(
                RichText::new(value)
                    .size(theme::MONO)
                    .monospace()
                    .color(palette.text_2),
            );
        });
    }

    /// A date: the body face, in the second ink.
    ///
    /// A date is a number read as a date, so it takes the size of the row's other values
    /// and gives up emphasis instead of legibility.
    pub fn date(&mut self, value: &str) {
        let palette = palette(self.ui.ctx());
        self.advance(|ui| {
            ui.label(RichText::new(value).size(theme::BODY).color(palette.text_2));
        });
    }

    /// A figure, sitting where its column's alignment puts it.
    ///
    /// Money and percentages go here rather than through a hand-rolled right-to-left
    /// layout in every page: the column already knows it is right-aligned, and a cell
    /// that laid itself out would be a second opinion on the same question.
    ///
    /// It is `BODY`, the size of the row's other values, because a table is read along
    /// its rows: a number set one size smaller than the name beside it is the number
    /// apologising for itself. Right alignment, not a second typeface, is what makes a
    /// column of money scan.
    pub fn figure(&mut self, value: &str) {
        let palette = palette(self.ui.ctx());
        self.advance(|ui| {
            ui.label(RichText::new(value).size(theme::BODY).color(palette.text));
        });
    }

    /// The figure a row adds up to: the same size as [`Cells::figure`], in the strong
    /// weight, so the column that is the answer to the row leads it without growing.
    pub fn total(&mut self, value: &str) {
        let palette = palette(self.ui.ctx());
        self.advance(|ui| {
            ui.label(
                RichText::new(value)
                    .size(theme::BODY)
                    .strong()
                    .color(palette.text),
            );
        });
    }

    /// A dash, for a cell that has nothing to say.
    pub fn nothing(&mut self) {
        let palette = palette(self.ui.ctx());
        self.advance(|ui| {
            ui.label(RichText::new("—").size(theme::BODY_SMALL).color(palette.text_4));
        });
    }

    /// A status pill.
    pub fn pill(&mut self, text: &str, tone: Tone) {
        self.advance(|ui| pill(ui, text, tone));
    }

    /// A metadata badge.
    pub fn badge(&mut self, text: &str, tone: Tone) {
        self.advance(|ui| badge(ui, text, tone));
    }

    /// Anything else, drawn by the caller.
    pub fn custom(&mut self, add: impl FnOnce(&mut Ui)) {
        self.advance(add);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_follows_its_content_and_not_an_equal_share() {
        // The defect this replaced: four equal columns in 700 points, and a 420-point path
        // ran into the one after it. The path's column now asks for what it holds.
        let columns = [
            Column::new("Fonte"),
            Column::at("Ano", 64.0),
            Column::new("Pasta"),
        ];
        let widths = widths_for(700.0, &columns, &[420.0, 40.0, 120.0]);
        assert!(widths[0] > 400.0, "the path gets most of the room: {widths:?}");
        assert!(
            (widths.iter().sum::<f32>() - 700.0).abs() < 0.5,
            "the columns still add up to the table: {widths:?}"
        );
    }

    #[test]
    fn an_authored_width_is_a_floor_and_a_short_column_keeps_a_word() {
        let columns = [Column::at("Ano", 64.0), Column::new("Pasta")];
        // The authored column keeps its 64 even though its cells are four characters, and
        // the flexible one is never squeezed below a word.
        let widths = widths_for(400.0, &columns, &[10.0, 0.0]);
        assert!(widths[0] >= 63.0, "{widths:?}");
        assert!(widths[1] >= 63.0, "{widths:?}");
    }

    #[test]
    fn a_table_with_nothing_measured_still_lays_out() {
        let columns = [Column::new("a"), Column::new("b")];
        let widths = widths_for(500.0, &columns, &[0.0, 0.0]);
        assert_eq!(widths.len(), 2);
        assert!((widths.iter().sum::<f32>() - 500.0).abs() < 0.5, "{widths:?}");
    }

    #[test]
    fn the_switch_and_the_slider_draw_and_keep_the_callers_state() {
        // Both report a change and neither owns the value: the caller's `on` and `amount`
        // must come out exactly as they went in when nothing is clicked.
        let ctx = egui::Context::default();
        theme::install(&ctx, theme::Brand::CORE);
        theme::apply(&ctx, true);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(420.0, 240.0));
        let mut amount: u16 = 22;
        let mut switched = false;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                switched = switch(ui, true, "page numbers");
                let changed = slider(ui, "margin", &mut amount, 15, 35, " mm");
                assert!(!changed, "no pointer, no change");
            },
        );
        output.textures_delta.clear();
        assert!(!switched);
        assert_eq!(amount, 22);
        assert!(output.shapes.len() >= 4, "both painted: {}", output.shapes.len());
    }

    #[test]
    fn the_log_slider_maps_a_positive_range_and_keeps_idle_state() {
        let ctx = egui::Context::default();
        theme::install(&ctx, theme::Brand::CORE);
        theme::apply(&ctx, true);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(420.0, 240.0));
        let mut cutoff = 800.0_f64;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                let changed = slider_log_f64(ui, "cutoff", &mut cutoff, 20.0, 20_000.0, " Hz", 0);
                assert!(!changed, "no pointer, no change");
            },
        );
        output.textures_delta.clear();
        assert_eq!(cutoff, 800.0);
        assert!(
            output.shapes.len() >= 4,
            "the slider painted: {}",
            output.shapes.len()
        );
        assert_eq!(log_fraction(20.0, 20.0, 20_000.0), 0.0);
        assert_eq!(log_fraction(20_000.0, 20.0, 20_000.0), 1.0);
        let middle = (20.0_f64 * 20_000.0).sqrt();
        assert!((log_fraction(middle, 20.0, 20_000.0) - 0.5).abs() < 1e-12);
        assert_eq!(log_tick_label(20.0), "20");
        assert_eq!(log_tick_label(1_000.0), "1k");
        assert_eq!(log_tick_label(20_000.0), "20k");
    }

    #[test]
    fn the_dropdown_and_decimal_slider_keep_the_callers_state() {
        let ctx = egui::Context::default();
        theme::install(&ctx, theme::Brand::CORE);
        theme::apply(&ctx, true);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(420.0, 240.0));
        let mut choice = 1_u8;
        let options = [
            (0_u8, "silent".to_owned()),
            (1_u8, "tone".to_owned()),
            (2_u8, "noise".to_owned()),
        ];
        let mut gain = 0.25_f64;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                let changed = dropdown(ui, "choice", &mut choice, &options);
                assert!(!changed, "no pointer, no change");
                let changed = slider_f64(ui, "gain", &mut gain, 0.0, 0.5, "", 2);
                assert!(!changed, "no pointer, no change");
            },
        );
        output.textures_delta.clear();
        assert_eq!(choice, 1);
        assert_eq!(gain, 0.25);
        assert!(output.shapes.len() >= 4, "both painted: {}", output.shapes.len());
    }

    #[test]
    fn every_tone_has_a_readable_pair() {
        let light = Palette::light(crate::theme::Accent::TEAL);
        for tone in [
            Tone::Ok,
            Tone::Warn,
            Tone::Danger,
            Tone::Slate,
            Tone::Na,
            Tone::Accent,
        ] {
            let (foreground, background, border) = colours(tone, &light);
            assert_ne!(foreground, Color32::TRANSPARENT, "{tone:?} must have a colour");
            assert_ne!(border, Color32::TRANSPARENT, "{tone:?} must have a border");
            // `Na` is the one tone whose fill is the surface behind it.
            if tone != Tone::Na {
                assert_ne!(background, Color32::TRANSPARENT, "{tone:?} must have a fill");
            }
        }
    }

    #[test]
    fn the_icon_widgets_draw_at_the_minimum_window() {
        // The header of a page is where these land: an icon button, a toggle, a search
        // field, a rule and an icon label. Drawn headless at the minimum size, so a
        // layout that only fits a maximised window is a failing test rather than a
        // surprise on a laptop.
        let ctx = egui::Context::default();
        theme::install(&ctx, theme::Brand::CORE);
        theme::apply(&ctx, true);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(980.0, 740.0));
        let mut query = String::from("docker");
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                ui.horizontal(|ui| {
                    let _ = icon_button(ui, Icon::Refresh, "Check again", true);
                    let _ = icon_toggle(ui, Icon::Grid, true, "Grid", true);
                    let _ = icon_toggle_sized(ui, Icon::Moon, true, "Switch to dark theme", true, 27.0);
                    let _ = search_field(ui, &mut query, "Search", 220.0);
                });
                separator(ui);
                icon_label(ui, Icon::Lock, "Data stays on this computer", Tone::Ok);
            },
        );
        output.textures_delta.clear();
        assert!(
            output.shapes.len() >= 5,
            "the widgets painted {} shapes",
            output.shapes.len()
        );
    }

    #[test]
    fn the_four_button_kinds_draw_in_both_palettes() {
        // The kinds are the launcher's four, drawn once. A kind that paints nothing is a
        // control a person cannot see, which is why every one is drawn here, enabled and
        // disabled, in both modes.
        let ctx = egui::Context::default();
        theme::install(&ctx, theme::Brand::CORE);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(980.0, 740.0));
        for dark in [true, false] {
            theme::apply(&ctx, dark);
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    for kind in [
                        ButtonKind::Primary,
                        ButtonKind::Secondary,
                        ButtonKind::Ghost,
                        ButtonKind::Danger,
                    ] {
                        let _ = button_with(ui, kind, Some(Icon::Check), "Action", true);
                        let _ = button_with(ui, kind, None, "Disabled", false);
                    }
                    let _ = button_with_full(ui, ButtonKind::Primary, Some(Icon::Plus), "Full", true);
                },
            );
            output.textures_delta.clear();
            assert!(
                output.shapes.len() >= 8,
                "the buttons painted {} shapes",
                output.shapes.len()
            );
        }
    }

    #[test]
    fn a_sized_menu_button_keeps_its_hit_floor_in_both_themes() {
        let ctx = egui::Context::default();
        theme::install(&ctx, theme::Brand::CORE);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(240.0, 120.0));
        for dark in [true, false] {
            theme::apply(&ctx, dark);
            let mut width = 0.0;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    let response = menu_button_sized(ui, "…", Vec2::new(24.0, 18.0), |ui| {
                        ui.label("item");
                    });
                    width = response.response.rect.width();
                },
            );
            output.textures_delta.clear();
            assert!(
                width >= 23.9,
                "the compact trigger must keep its 24 px floor (dark={dark}, width={width})"
            );
        }
    }
}
