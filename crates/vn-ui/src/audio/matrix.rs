//! The modulation matrix view: one row per route, with its source, target and signed depth.

use crate::theme::{self};
use egui::{FontId, Sense, Ui, Vec2};

use super::support::*;

/// One row of a modulation matrix: where it comes from, where it goes and the signed depth.
#[derive(Clone, Copy, Debug)]
pub struct ModMatrixRow<'a> {
    /// The source's display name.
    pub source: &'a str,
    /// The destination's display name.
    pub destination: &'a str,
    /// The signed depth in `-1..=1`.
    pub depth: f64,
    /// Whether the row's source is the selected modulation source.
    pub highlighted: bool,
}

/// A compact matrix of modulation routes, drawn as rows with a signed depth bar.
pub struct ModMatrixView<'a> {
    rows: &'a [ModMatrixRow<'a>],
}

impl<'a> ModMatrixView<'a> {
    /// A view of the rows.
    #[must_use]
    pub fn new(rows: &'a [ModMatrixRow<'a>]) -> Self {
        Self { rows }
    }

    /// Draw the rows. The caller supplies stable source and destination names; the view is
    /// read-only until the matrix has live source/target editing.
    pub fn show(self, ui: &mut Ui) {
        let palette = theme::palette(ui.ctx());
        if self.rows.is_empty() {
            ui.label(
                egui::RichText::new("No modulation rows yet.")
                    .size(theme::CAPTION)
                    .color(palette.text_4),
            );
            return;
        }
        egui::Grid::new("vn-audio-mod-matrix")
            .num_columns(3)
            .spacing(Vec2::new(10.0, 4.0))
            .show(ui, |ui| {
                for (heading, colour) in [
                    ("Source", palette.text_4),
                    ("Destination", palette.text_4),
                    ("Amount", palette.text_4),
                ] {
                    ui.label(
                        egui::RichText::new(heading)
                            .font(FontId::new(8.5, egui::FontFamily::Monospace))
                            .color(colour),
                    );
                }
                ui.end_row();
                for row in self.rows {
                    let source_colour = if row.highlighted {
                        palette.accent
                    } else {
                        palette.accent_2
                    };
                    ui.label(
                        egui::RichText::new(row.source)
                            .font(FontId::new(9.0, egui::FontFamily::Monospace))
                            .color(source_colour),
                    );
                    ui.label(
                        egui::RichText::new(row.destination)
                            .font(FontId::new(9.0, egui::FontFamily::Monospace))
                            .color(palette.warn),
                    );
                    ui.horizontal(|ui| {
                        let width = 74.0;
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
                        draw_signed_depth(ui.painter(), rect, row.depth, &palette);
                        ui.label(
                            egui::RichText::new(format!("{:+.2}", row.depth))
                                .font(FontId::new(8.5, egui::FontFamily::Monospace))
                                .color(palette.text_4),
                        );
                    });
                    ui.end_row();
                }
            });
    }
}
