//! What an application tells the shell about itself.

use vn_ui::theme::Brand;

/// The identity of one application.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AppMeta {
    /// The brand: name, tagline, accent, mark and geometry.
    pub brand: Brand,
    /// The application id the window manager sees, for grouping and for the taskbar.
    pub app_id: &'static str,
    /// The version, usually `env!("CARGO_PKG_VERSION")`.
    pub version: &'static str,
}

impl AppMeta {
    /// The title bar's text: the name and the version.
    #[must_use]
    pub fn title(&self) -> String {
        format!("{} {}", self.brand.name, self.version)
    }

    /// The sentence the rail foot shows: the version and the promise.
    #[must_use]
    pub fn foot(&self) -> String {
        format!("v{} · local only, no telemetry", self.version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_carries_the_version() {
        let meta = AppMeta {
            brand: Brand::CORE,
            app_id: "vn-core",
            version: "0.1.0",
        };
        assert_eq!(meta.title(), "vn-core 0.1.0");
        assert!(meta.foot().contains("no telemetry"));
    }
}
