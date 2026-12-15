//! The screens.
//!
//! A page draws and returns what it wants done. It never writes: the shell carries the
//! actions out and the next frame draws the result.
//!
//! The product's thirteen pages came from `vn-personal` and keep the signature they had —
//! `(window, ui, world)` — because that signature is the contract a page was written
//! against. The reference application's own screens take a [`DemoState`] instead: they need
//! the job board and the log, which the product's pages read through the `World`.
//!
//! A screen whose capability is not compiled is not in [`Screen::ALL`], so the rail does not
//! offer it. `--page` and a stored `last_page` can still name it, and then this module says
//! which module is missing instead of drawing a page that would be empty forever.

mod apps;
#[cfg(feature = "audio")]
pub(crate) mod audio;
pub mod demo;
mod home;
#[cfg(feature = "net")]
pub(crate) mod ollama;
#[cfg(feature = "doc")]
mod processar;
mod support;
mod tools;

use egui::Ui;

use crate::action::{Action, Screen};
use crate::widgets;
use crate::window::Window;
use crate::world::World;

pub use demo::DemoState;

/// Draw the screen the window is showing.
pub fn show(
    window: &mut Window,
    ui: &mut Ui,
    world: &World,
    screen: Screen,
    state: &mut DemoState<'_>,
) -> Vec<Action> {
    if !Screen::ALL.contains(&screen) {
        return unavailable(ui, screen);
    }
    match screen {
        Screen::Overview => home::overview(window, ui, world),
        Screen::Activity => home::activity(window, ui, world),
        Screen::Documents => apps::documents(window, ui, world),
        Screen::Downloads => apps::downloads(window, ui, world),
        #[cfg(feature = "doc")]
        Screen::Process => apps::process(window, ui, world),
        #[cfg(not(feature = "doc"))]
        Screen::Process => unavailable(ui, screen),
        #[cfg(feature = "net")]
        Screen::Ai => ollama::ai(window, ui, world),
        #[cfg(not(feature = "net"))]
        Screen::Ai => unavailable(ui, screen),
        Screen::Bibliography => tools::bibliography(window, ui, world),
        #[cfg(feature = "net")]
        Screen::Network => tools::network(window, ui, world),
        #[cfg(not(feature = "net"))]
        Screen::Network => unavailable(ui, screen),
        Screen::System => tools::system(window, ui, world),
        Screen::Tasks => tools::tasks(window, ui, world),
        Screen::Graph => demo::graph(ui, state),
        Screen::Canvas => crate::canvas_page::show(ui, state.graph),
        #[cfg(feature = "audio")]
        Screen::Audio => audio::show(window, ui, world),
        // The live log is drawn by the window itself, over `vn_shell::logs::Logs`: it is the
        // same view the Log screen has always shown, and it belongs to the shell.
        Screen::Log => Vec::new(),
        Screen::Settings => support::settings(window, ui, world),
        Screen::About => support::about(window, ui, world),
    }
}

/// A page this build did not compile.
fn unavailable(ui: &mut Ui, screen: Screen) -> Vec<Action> {
    widgets::empty(
        ui,
        screen.label(),
        "Esta compilação não inclui este módulo. Compila com a funcionalidade \
         correspondente para o abrir.",
    );
    Vec::new()
}
