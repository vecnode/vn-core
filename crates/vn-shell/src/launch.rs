//! Starting the window.
//!
//! The launch sequence every application in the suite shared — install fonts, install the
//! brand, set the viewport, hand eframe the app — is three functions here. What is left in
//! an application's `main` is the part that is genuinely its own: resolving its data
//! folder, taking its instance lock and constructing its state.

use egui::{IconData, ViewportBuilder};
use vn_ui::brand;
use vn_ui::fonts;
use vn_ui::theme;

use crate::geometry::{GeometryLimits, WindowGeometry};

pub use crate::meta::AppMeta;

/// The 64 × 64 icon for an application, rasterised from its brand mark.
#[must_use]
pub fn icon_for(meta: &AppMeta) -> IconData {
    IconData {
        rgba: brand::icon_rgba(&meta.brand.mark),
        width: brand::ICON_SIDE,
        height: brand::ICON_SIDE,
    }
}

/// The viewport options for an application, with the brand's starting geometry.
#[must_use]
pub fn native_options(meta: &AppMeta) -> eframe::NativeOptions {
    native_options_with_geometry(meta, None)
}

/// The viewport options for an application, with a geometry the window remembered.
///
/// A missing or unusable geometry falls back to the brand's starting size and leaves the
/// position to the operating system. A maximised or fullscreen window is restored in that
/// state, with its saved position and size kept for the restore.
#[must_use]
pub fn native_options_with_geometry(
    meta: &AppMeta,
    geometry: Option<&WindowGeometry>,
) -> eframe::NativeOptions {
    let brand = meta.brand.geometry;
    let mut builder = ViewportBuilder::default()
        .with_title(meta.title())
        .with_app_id(meta.app_id)
        .with_min_inner_size(brand.window_min)
        .with_icon(icon_for(meta));
    match geometry {
        Some(saved) => {
            let limits = GeometryLimits::from_brand(&brand);
            let saved = saved.sanitised(&limits, egui::vec2(brand.window_start[0], brand.window_start[1]));
            builder = builder.with_inner_size(saved.size_vec());
            if let Some(position) = saved.position_pos() {
                builder = builder.with_position(position);
            }
            builder = builder
                .with_maximized(saved.maximized)
                .with_fullscreen(saved.fullscreen);
        }
        None => builder = builder.with_inner_size(brand.window_start),
    }
    eframe::NativeOptions {
        viewport: builder,
        ..Default::default()
    }
}

/// Install the brand, the fonts and the palette into a fresh context.
///
/// Call this first in the app creator, before anything is drawn: `set_fonts` takes effect
/// on the next pass, so a window that draws before this call has one frame in the wrong
/// typeface.
pub fn install(context: &egui::Context, meta: &AppMeta, dark: bool) {
    fonts::install(context);
    theme::install(context, meta.brand);
    theme::apply(context, dark);
}

#[cfg(test)]
mod tests {
    use super::*;
    use vn_ui::theme::Brand;

    fn meta() -> AppMeta {
        AppMeta {
            brand: Brand::CORE,
            app_id: "vn-core",
            version: "0.1.0",
        }
    }

    #[test]
    fn the_icon_is_the_size_egui_expects() {
        let icon = icon_for(&meta());
        assert_eq!(icon.width, 64);
        assert_eq!(icon.height, 64);
        assert_eq!(icon.rgba.len(), 64 * 64 * 4);
    }

    #[test]
    fn the_viewport_carries_the_title_and_the_geometry() {
        let options = native_options(&meta());
        let builder = options.viewport;
        assert_eq!(builder.title.as_deref(), Some("vn-core 0.1.0"));
        assert_eq!(builder.inner_size, Some(egui::vec2(1_400.0, 900.0)));
        assert_eq!(builder.min_inner_size, Some(egui::vec2(980.0, 740.0)));
        assert_eq!(builder.position, None);
        assert_eq!(builder.maximized, None);
        assert_eq!(builder.fullscreen, None);
    }

    #[test]
    fn a_saved_geometry_reaches_the_viewport() {
        let saved = WindowGeometry {
            position: Some([12.0, 24.0]),
            size: [1_000.0, 760.0],
            maximized: true,
            fullscreen: false,
        };
        let options = native_options_with_geometry(&meta(), Some(&saved));
        let builder = options.viewport;
        assert_eq!(builder.position, Some(egui::pos2(12.0, 24.0)));
        assert_eq!(builder.inner_size, Some(egui::vec2(1_000.0, 760.0)));
        assert_eq!(builder.maximized, Some(true));
        assert_eq!(builder.fullscreen, Some(false));
    }

    #[test]
    fn a_broken_geometry_falls_back_to_the_brand() {
        let saved = WindowGeometry {
            position: Some([f32::NAN, f32::INFINITY]),
            size: [f32::NAN, 0.0],
            ..WindowGeometry::default()
        };
        let options = native_options_with_geometry(&meta(), Some(&saved));
        let builder = options.viewport;
        assert_eq!(builder.position, None);
        assert_eq!(builder.inner_size, Some(egui::vec2(1_400.0, 900.0)));
    }

    #[test]
    fn installing_a_brand_makes_it_the_one_in_force() {
        let context = egui::Context::default();
        install(&context, &meta(), true);
        assert_eq!(theme::brand(&context).name, "vn-core");
        assert!(theme::is_dark(&context));
    }
}
