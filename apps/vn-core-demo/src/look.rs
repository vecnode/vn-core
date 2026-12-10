//! The reference application's identity.
//!
//! A brand is a value, not a filesystem: the name, the sentence under it, the accent family,
//! the crystal's inlay and the few geometry numbers the window disagrees with. Everything
//! else about the look — the palette, the type scale, the spacing, the radii — comes from
//! `vn_ui::theme`, so a change there reaches this window without a diff here.

use vn_ui::theme::{Accent, Brand, Geometry, Mark};

/// What this window is called, and how it is drawn.
pub const BRAND: Brand = Brand {
    name: "vn-core",
    tagline: "The suite's shared core, running.",
    accent: Accent::AZURE,
    mark: Mark::AZURE,
    geometry: Geometry::SPACIOUS,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_accent_and_the_mark_are_the_same_family() {
        // An azure accent beside an ember crystal would read as two products in one bar.
        assert_eq!(BRAND.accent, Accent::AZURE);
        assert_eq!(BRAND.mark, Mark::AZURE);
        assert_eq!(BRAND.geometry, Geometry::SPACIOUS);
    }
}
