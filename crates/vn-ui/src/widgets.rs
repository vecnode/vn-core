//! The small vocabulary every page is built from.
//!
//! The browser panel expressed these in CSS: a card was a `border: 1px` and a
//! `border-radius: 6px`, a pill was a coloured span, a KPI was a grid track. egui has
//! no cascade, so each one is a function here - built once, with the stylesheet's own
//! measurements, so a page reads as a page of this product rather than as a form.
//!
//! The widgets are grouped by what they do: surfaces and text, input controls, buttons and
//! icon controls, and the table. The public names are re-exported here so the existing
//! `vn_ui::widgets` paths do not move. Nothing here decides anything: a widget formats and
//! lays out what the model already computed.

mod buttons;
mod controls;
mod surfaces;
mod table;

pub use buttons::{
    ButtonKind, button, button_enabled, button_with, button_with_full, icon_button, icon_button_sized,
    icon_label, icon_toggle, icon_toggle_sized, primary_button, primary_button_enabled, separator,
};
pub use controls::{
    chip, chip_compact, dropdown, dropdown_compact, field, menu_button, menu_button_sized, search_field,
    slider, slider_f64, slider_log_f64, switch,
};
pub use surfaces::{
    Def, Kpi, accented_card, badge, capped, caption, card, colours, count, defs, empty, figure, footnote,
    kpi_grid, kpi_rows, kpi_tiles, lead, meter, micro_label, notes, path, pill, section, severity,
};
pub use table::{Cells, Column, table};

// These two helpers are crate-internal switches, not part of the public kit. They belong to
// the audio feature, so the re-export must follow the same gate.
#[cfg(feature = "audio")]
pub(crate) use controls::{slider_f64_with_default, slider_log_f64_with_default};

/// What a status colour means.
///
/// The vocabulary is [`vn_core::notice`]'s: a notice and a pill describe the same six
/// meanings, so the kit re-exports the one enum instead of defining a second. This module
/// decides only how each one is drawn.
pub use vn_core::notice::Tone;

#[cfg(test)]
mod tests {
    use crate::icons::Icon;
    use crate::theme::{self, Palette};
    use egui::{Color32, Vec2};

    use super::Tone;
    use super::buttons::*;
    use super::controls::*;
    use super::surfaces::*;
    use super::table::*;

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
