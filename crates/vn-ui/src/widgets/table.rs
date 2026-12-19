//! The table: column sizing and visibility, row measuring, the measured cell widths and the
//! typed cells a page writes into.

use crate::theme::{self, palette};
use egui::{Align, Color32, FontId, Layout, Rect, RichText, Stroke, Ui, UiBuilder, Vec2};

use super::*;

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
pub(super) fn visible_columns(columns: &[Column], available: f32) -> Vec<bool> {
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
pub(super) fn kept(columns: &[Column], visible: &[bool]) -> Vec<Column> {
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
pub(super) fn widths_for(available: f32, columns: &[Column], natural: &[f32]) -> Vec<f32> {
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
pub(super) const MIN_COLUMN: f32 = 72.0;

/// The air between two columns.
///
/// Not `item_spacing` by accident: the widths are computed from the space left after
/// these gutters, so a row's columns and its heading line up to the point and the last
/// column ends exactly at the table's edge.
pub(super) const COLUMN_GUTTER: f32 = 12.0;

/// How many rows a table measures before it stops: a column's width is decided by its head.
pub(super) const MEASURED_ROWS: usize = 40;

/// The width the widest cell in each column wants, in kept-column order.
///
/// The rows are drawn into a child `Ui` that is invisible and disabled, at an unbounded
/// width, so nothing reaches the screen and a cell whose content is a button cannot be
/// pressed twice. Only [`MEASURED_ROWS`] rows are measured: a hundred-row table should not
/// pay for a second pass over all of it, and rows below the fold rarely ask for a width the
/// first forty did not.
pub(super) fn measure_cells<T>(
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
pub(super) fn heading_width(ui: &Ui, label: &str) -> f32 {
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
