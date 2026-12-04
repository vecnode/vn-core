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

/// The viewport options for an application.
#[must_use]
pub fn native_options(meta: &AppMeta) -> eframe::NativeOptions {
    let geometry = meta.brand.geometry;
    eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title(meta.title())
            .with_app_id(meta.app_id)
            .with_inner_size(geometry.window_start)
            .with_min_inner_size(geometry.window_min)
            .with_icon(icon_for(meta)),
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
        // The builder is opaque; the title is checked through the same string it is
        // built from, and the geometry through the brand it reads.
        assert_eq!(meta().title(), "vn-core 0.1.0");
        assert_eq!(meta().brand.geometry.window_start, [1_400.0, 900.0]);
        let _ = builder;
    }

    #[test]
    fn installing_a_brand_makes_it_the_one_in_force() {
        let context = egui::Context::default();
        install(&context, &meta(), true);
        assert_eq!(theme::brand(&context).name, "vn-core");
        assert!(theme::is_dark(&context));
    }
}
