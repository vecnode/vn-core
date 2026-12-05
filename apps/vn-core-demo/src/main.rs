//! The reference application of the `vn-*` suite.
//!
//! It is deliberately small and deliberately complete: it launches the way every
//! application in the suite launches (data folder, single instance, log, preferences,
//! brand), draws the shared chrome with six screens, runs background work through the
//! job board, and writes a preferences file. What it does not have is a domain — the
//! screens demonstrate the shared vocabulary rather than a product.
//!
//! Read `main.rs` first: the launch sequence is the one a downstream application copies.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(unreachable_pub)]

mod app;
mod canvas_page;
mod graph;
mod pages;
mod screens;

use vn_core::notice::Notice;
use vn_platform::instance::{self, InstanceGuard, LockError};
use vn_platform::paths::Paths;
use vn_shell::geometry::{GeometryPrefs, WindowGeometry};
use vn_shell::launch;
use vn_shell::meta::AppMeta;
use vn_shell::prefs::Prefs;
use vn_ui::theme::{Accent, Brand, Geometry, Mark};

/// The demo's whole visual identity: a name, a tagline, an accent and a mark.
///
/// A downstream application changes this constant and nothing else about the look.
pub const BRAND: Brand = Brand {
    name: "vn-core",
    tagline: "The suite's shared core, running.",
    accent: Accent::AZURE,
    mark: Mark::AZURE,
    geometry: Geometry::SPACIOUS,
};

fn main() -> eframe::Result<()> {
    let meta = AppMeta {
        brand: BRAND,
        app_id: "vn-core-demo",
        version: env!("CARGO_PKG_VERSION"),
    };

    // 1. The folders the application owns. A folder that cannot be written has already
    //    been replaced by one that can, and the note says so.
    let paths = Paths::for_app("vn-core-demo", "VN_CORE")
        .unwrap_or_else(|_| Paths::under("vn-core-demo", std::env::temp_dir().join("vn-core-demo")));
    let ensured = paths.ensure();

    // 2. The log, before anything that could fail. A release window keeps warnings and
    //    errors; a development build also keeps the framework's own info lines.
    let level = if cfg!(debug_assertions) { "info" } else { "warn" };
    let log = vn_platform::log::init("vn-core-demo", &paths.log_dir, level).ok();
    if let Err(error) = ensured {
        log::error!("the data folder could not be created: {error}");
    }
    if let Some(note) = &paths.fallback_note {
        log::warn!("{note}");
    }

    // 3. One window per data folder. A lock that cannot be *taken* is not the same fact as
    //    a lock that is *held*: the first must still open a window. Treating both as "another
    //    copy is running" is how a folder permission problem, a redirected profile or a
    //    sandbox became an application that exits with no window, no message and no log line.
    let mut lock_note = None;
    let guard = match InstanceGuard::acquire(&paths.data_dir) {
        Ok(guard) => Some(guard),
        Err(LockError::Held) => {
            let _ = instance::request_wake(&paths.data_dir);
            return Ok(());
        }
        Err(LockError::Io(error)) => {
            log::error!("the window lock could not be taken: {error}");
            // One sentence for one launch problem: if the folder is read-only, the lock and
            // the settings fail for the same reason, and the notice says both facts once.
            lock_note = Some(if paths.read_only {
                Notice::warn(format!(
                    "This session can't use its data folder ({error}), so settings won't be \
                     saved and a second copy may open."
                ))
            } else {
                Notice::warn(format!(
                    "The window lock could not be taken ({error}); a second copy may open."
                ))
            });
            None
        }
    };

    // 4. The preferences, and the brand installed before the first frame.
    let prefs = Prefs::load(paths.data_file("window.json"));
    let geometry = GeometryPrefs::load(
        paths.data_file("window-geometry.json"),
        WindowGeometry::from_brand(&BRAND.geometry),
    );
    let options = launch::native_options_with_geometry(&meta, Some(geometry.value()));
    let title = meta.title();

    eframe::run_native(
        &title,
        options,
        Box::new(move |context| {
            launch::install(&context.egui_ctx, &meta, prefs.value().dark);
            Ok(Box::new(
                app::DemoApp::new(meta, prefs, geometry, paths, log, guard, context.egui_ctx.clone())
                    .notice(lock_note),
            ))
        }),
    )
}
