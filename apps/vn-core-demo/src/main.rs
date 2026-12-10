//! The reference application of the `vn-*` suite.
//!
//! It is deliberately complete: it launches the way every application in the suite launches
//! (data folder, single instance, log, preferences, brand), draws the shared chrome with
//! fifteen screens, runs background work through the job board, and keeps a graph document
//! and a preferences file on disk.
//!
//! The thirteen product screens are the ported `vn-personal`: a window for documents,
//! downloads, Markdown conversion, a local model, the bibliography, the network and the
//! machine. The six of the reference application — the graph, the canvas, the job board, the
//! log — stay, because they are the suite's own vocabulary running, and a foundation with no
//! application is a foundation nobody has tested.
//!
//! Read `main.rs` first: the launch sequence is the one a downstream application copies.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(unreachable_pub)]
// A test asserts by panicking: the crate lints deny a panic in the code that ships, and a
// test module is not that code.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod action;
mod app;
mod canvas_page;
mod chat;
mod domain;
mod graph;
mod host;
mod look;
mod pages;
mod window;
mod worker;
mod world;

/// The kit's modules, under the names the pages were written against.
///
/// `vn-personal` re-exported these so a page could say `crate::widgets::card`; keeping the
/// re-export is what let three and a half thousand lines of page code move without a single
/// import rewritten.
pub use vn_ui::{brand, fonts, icons, theme, widgets};

use host::paths::Paths;
use host::store;
use vn_core::notice::Notice;
use vn_platform::instance::{self, InstanceGuard, LockError};
use vn_shell::geometry::{GeometryPrefs, WindowGeometry};
use vn_shell::launch;
use vn_shell::meta::AppMeta;
use vn_shell::prefs::Prefs;

fn main() -> eframe::Result<()> {
    let meta = AppMeta {
        brand: look::BRAND,
        app_id: "vn-core-demo",
        version: env!("CARGO_PKG_VERSION"),
    };

    // 1. The folders the application owns. A folder that cannot be written has already
    //    been replaced by one that can, and the note says so.
    let paths = Paths::resolve(None, None);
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
    //    a lock that is *held*: the first must still open a window.
    let mut lock_note = None;
    let guard = match InstanceGuard::acquire(&paths.data_dir) {
        Ok(guard) => Some(guard),
        Err(LockError::Held) => {
            let _ = instance::request_wake(&paths.data_dir);
            return Ok(());
        }
        Err(LockError::Io(error)) => {
            log::error!("the window lock could not be taken: {error}");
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

    // 4. The configuration, which the worker will keep current.
    let loaded = store::load(&paths);
    if let Some(note) = &loaded.note {
        log::warn!("configuration: {note}");
    }

    // 5. The preferences, and the brand installed before the first frame.
    let prefs = Prefs::load(paths.data_file("window.json"));
    let geometry = GeometryPrefs::load(
        paths.data_file("window-geometry.json"),
        WindowGeometry::from_brand(&meta.brand.geometry),
    );
    let options = launch::native_options_with_geometry(&meta, Some(geometry.value()));
    let title = meta.title();

    eframe::run_native(
        &title,
        options,
        Box::new(move |context| {
            launch::install(&context.egui_ctx, &meta, prefs.value().dark);
            Ok(Box::new(
                app::App::new(
                    meta,
                    prefs,
                    geometry,
                    paths,
                    log,
                    guard,
                    context.egui_ctx.clone(),
                    loaded.config.clone(),
                    loaded.note.clone(),
                )
                .notice(lock_note),
            ))
        }),
    )
}
