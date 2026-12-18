//! Surfaces and text: cards, section headings, labels, pills, badges, the KPI tiles,
//! definition rows, notes, empty states and the path and figure displays.

use crate::theme::{self, Palette, palette};
use egui::{
    Align, Color32, FontId, Label, Layout, RichText, Sense, Stroke, Ui, Vec2, text::LayoutJob,
    text::TextFormat,
};

use super::*;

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
pub(super) fn marker(ui: &mut Ui, tone: Tone, colour: Color32) {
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
pub(super) const KPI_TILE_HEIGHT: f32 = 92.0;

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
pub(super) fn dotted(ui: &Ui, rect: egui::Rect, colour: Color32) {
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
