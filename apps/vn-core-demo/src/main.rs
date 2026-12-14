//! The reference application of the `vn-*` suite.
//!
//! It is deliberately complete: it launches the way every application in the suite launches
//! (data folder, single instance, log, preferences, brand), draws the shared chrome with
//! sixteen screens, runs background work through the job board, and keeps a graph document
//! and a preferences file on disk.
//!
//! The thirteen product screens are the ported `vn-personal`: a window for documents,
//! downloads, Markdown conversion, a local model, the bibliography, the network and the
//! machine. The reference application's own screens — the graph, the canvas, the audio
//! engine, the job board, the log — stay, because they are the suite's own vocabulary
//! running, and a foundation with no application is a foundation nobody has tested.
//!
//! The flags are the ones a window needs to be photographed and diagnosed, and nothing else:
//! `--page <slug>`, `--theme light|dark`, `--version`, `--diagnose`. There is no subcommand,
//! no TUI and no script.
//!
//! Read `main.rs` first: the launch sequence is the one a downstream application copies.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(unreachable_pub)]
// A build with a capability off keeps the shared code that capability also uses, and does
// not construct the variants only it produces. That is the lean template working as
// designed, not code worth deleting; the full build still has no dead code to report.
#![cfg_attr(
    not(all(
        feature = "net",
        feature = "pdf",
        feature = "doc",
        feature = "sys",
        feature = "audio"
    )),
    allow(dead_code)
)]
// A test asserts by panicking: the crate lints deny a panic in the code that ships, and a
// test module is not that code.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod action;
mod app;
#[cfg(feature = "audio")]
mod audio;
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

use action::Screen;
use domain::settings::Theme;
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

    if std::env::args_os().any(|argument| argument.to_string_lossy() == "--version") {
        println!("vn-core-demo {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let page = arg_value("--page").and_then(|slug| {
        let screen = Screen::from_slug(&slug);
        if screen.is_none() {
            eprintln!("vn-core-demo: unknown page `{slug}`");
        }
        screen
    });
    let theme = arg_value("--theme").and_then(|theme| match theme.to_ascii_lowercase().as_str() {
        "dark" => Some(true),
        "light" => Some(false),
        other => {
            eprintln!("vn-core-demo: unknown theme `{other}`");
            None
        }
    });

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

    // 3. The configuration, which the worker will keep current.
    let loaded = store::load(&paths);
    if let Some(note) = &loaded.note {
        log::warn!("configuration: {note}");
    }
    if std::env::args_os().any(|argument| argument.to_string_lossy() == "--diagnose") {
        diagnose(&paths, &loaded);
        return Ok(());
    }

    // 4. One window per data folder. A lock that cannot be *taken* is not the same fact as
    //    a lock that is *held*: the first must still open a window. A window opened on a
    //    named page is the screenshot mode, and it deliberately skips the lock so several
    //    pages can be photographed side by side.
    let mut lock_note = None;
    let guard = if page.is_some() {
        None
    } else {
        match InstanceGuard::acquire(&paths.data_dir) {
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
        }
    };

    // 5. The preferences, and the brand installed before the first frame.
    let prefs = Prefs::load(paths.data_file("window.json"));
    let dark = theme.unwrap_or(prefs.value().dark);
    // `--theme` is the starting palette, not a preference: it wins over the saved theme for
    // this launch, and the window writes nothing back, so a screenshot of the light palette
    // is the light palette even on a profile that chose dark.
    let mut config = loaded.config.clone();
    if let Some(dark) = theme {
        config.ui.theme = if dark { Theme::Dark } else { Theme::Light };
    }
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
            launch::install(&context.egui_ctx, &meta, dark);
            Ok(Box::new(
                app::App::new(
                    meta,
                    prefs,
                    geometry,
                    paths,
                    log,
                    guard,
                    context.egui_ctx.clone(),
                    config.clone(),
                    loaded.note.clone(),
                    page,
                    dark,
                )
                .notice(lock_note),
            ))
        }),
    )
}

/// The value after `--flag`, or after `--flag=`.
fn arg_value(flag: &str) -> Option<String> {
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        if argument == flag {
            return arguments.next();
        }
        if let Some(value) = argument.strip_prefix(&format!("{flag}=")) {
            return Some(value.to_owned());
        }
    }
    None
}

/// Print where everything is and whether the model server answers, then exit.
///
/// A release window has no console, so the one thing a person can do when it misbehaves is
/// run the binary from a terminal with this flag: every path the window uses, the
/// configuration it read, and whether the two services it talks to are up.
fn diagnose(paths: &Paths, loaded: &store::Loaded) {
    println!("vn-core-demo {}", env!("CARGO_PKG_VERSION"));
    println!("host:   {} {}", std::env::consts::OS, std::env::consts::ARCH);
    println!("config: {}", loaded.path.display());
    println!("data:   {}", paths.data_dir.display());
    println!("log:    {}", paths.log_dir.display());
    println!(
        "repo:   {}",
        paths
            .repo_root
            .as_ref()
            .map_or_else(|| "not found".to_owned(), |path| path.display().to_string())
    );
    println!(
        "library: {}",
        paths
            .library_dir
            .as_ref()
            .map_or_else(|| "not found".to_owned(), |path| path.display().to_string())
    );
    println!(
        "desktop: {}",
        directories::UserDirs::new()
            .and_then(|dirs| dirs.desktop_dir().map(|path| path.display().to_string()))
            .unwrap_or_else(|| "not found".to_owned())
    );
    match &loaded.note {
        Some(note) => println!("settings: {note}"),
        None => println!("settings: ok"),
    }
    #[cfg(feature = "net")]
    match host::ollama::Client::from_url(&loaded.config.ollama.host, loaded.config.ollama.allow_remote)
        .and_then(|client| client.status())
    {
        Ok(status) => println!("ollama:  {status:?}"),
        Err(error) => println!("ollama:  {error}"),
    }
    #[cfg(not(feature = "net"))]
    println!("ollama:  this build has no network capability");
}
