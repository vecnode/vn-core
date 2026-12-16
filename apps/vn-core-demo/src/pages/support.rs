//! Definições and Sobre.

use egui::{RichText, Ui};

use crate::domain::settings::{BrowserPreference, Theme};

use crate::action::Action;
use crate::theme;
use crate::widgets::{self, Def, Tone};
use crate::window::Window;
use crate::world::World;

/// Preferences.
pub fn settings(window: &mut Window, ui: &mut Ui, world: &World) -> Vec<Action> {
    let mut actions = Vec::new();
    widgets::section(ui, "Appearance", None, None);
    ui.horizontal(|ui| {
        for theme in [Theme::Light, Theme::Dark] {
            let selected = window.settings.ui.theme == theme;
            if widgets::chip(ui, selected, theme.label()).clicked() {
                window.settings.ui.theme = theme;
                window.dark = theme.is_dark();
                actions.push(Action::SetTheme(theme));
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            widgets::caption(ui, "The preference is saved; the system does not override it.");
        });
    });
    ui.add_space(16.0);
    widgets::section(
        ui,
        "Browser",
        None,
        Some("Which browser opens an application's address."),
    );
    ui.horizontal(|ui| {
        for (preference, label) in [
            (BrowserPreference::Chrome, "Chrome"),
            (BrowserPreference::System, "Default"),
        ] {
            let selected = window.settings.ui.browser == preference;
            if widgets::chip(ui, selected, label).clicked() {
                window.settings.ui.browser = preference;
            }
        }
    });
    ui.add_space(16.0);
    widgets::section(
        ui,
        "Ollama",
        None,
        Some("A local endpoint over plain HTTP. No TLS, no remote servers without opt-in."),
    );
    widgets::field(
        ui,
        "Address",
        "http://127.0.0.1:11434",
        &mut window.settings.ollama.host,
    );
    widgets::field(ui, "Model", "llama3.2", &mut window.settings.ollama.model);
    ui.add_space(16.0);
    ui.horizontal(|ui| {
        if widgets::primary_button(ui, "Save").clicked() {
            actions.push(Action::SaveSettings(Box::new(window.settings.clone())));
        }
        if widgets::button(ui, "Open config.json").clicked() {
            actions.push(Action::OpenPath(world.paths.config.clone()));
        }
        if widgets::button(ui, "Open data folder").clicked() {
            actions.push(Action::OpenPath(world.paths.data.clone()));
        }
    });
    ui.add_space(6.0);
    widgets::footnote(
        ui,
        "The file is read at launch and never rewritten without this button. An older install still opens: missing keys take the default value.",
    );
    ui.add_space(16.0);
    widgets::section(ui, "Paths", None, None);
    widgets::card(ui, |ui| {
        widgets::defs(
            ui,
            &[
                Def {
                    label: "config.json",
                    value: world.paths.config.as_str(),
                    small: None,
                },
                Def {
                    label: "data",
                    value: world.paths.data.as_str(),
                    small: Some("logs and the window lock"),
                },
                Def {
                    label: "sessions",
                    value: world.paths.sessions.as_str(),
                    small: Some("conversations saved between launches"),
                },
                Def {
                    label: "repository",
                    value: world.paths.repo.as_deref().unwrap_or("—"),
                    small: Some("library/ and zotero/"),
                },
                Def {
                    label: "output",
                    value: world.paths.output.as_str(),
                    small: Some("converted PDFs, in a new folder under output/"),
                },
                Def {
                    label: "library",
                    value: world.paths.library.as_deref().unwrap_or("—"),
                    small: None,
                },
                Def {
                    label: "Desktop",
                    value: world.paths.desktop.as_str(),
                    small: Some("where the downloader writes"),
                },
            ],
        );
    });
    actions
}

/// What this application is, and is not.
pub fn about(_window: &mut Window, ui: &mut Ui, world: &World) -> Vec<Action> {
    let palette = theme::palette(ui.ctx());
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            crate::brand::tile_inline(ui, 64.0, &crate::look::BRAND.mark);
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("vn-personal")
                        .size(20.0)
                        .family(crate::fonts::semibold())
                        .color(palette.text),
                );
                ui.label(
                    RichText::new(format!("version {}", world.version))
                        .size(theme::CAPTION)
                        .color(palette.text_3),
                );
                ui.label(
                    RichText::new("Documents, downloads and the machine that keeps them.")
                        .size(theme::BODY_SMALL)
                        .color(palette.text_2),
                );
            });
        });
    });
    ui.add_space(14.0);
    ui.columns(2, |columns| {
        widgets::card(&mut columns[0], |ui| {
            ui.label(RichText::new("Does").size(theme::BODY).strong());
            widgets::notes(
                ui,
                Tone::Ok,
                &[
                    "Reads the library and downloads without changing them.".to_owned(),
                    "Talks to this machine's Ollama, with no cloud.".to_owned(),
                    "Reads the state of Zotero and the versionable .bib.".to_owned(),
                    "Runs the system checks as Rust modules, never by path.".to_owned(),
                ],
            );
        });
        widgets::card(&mut columns[1], |ui| {
            ui.label(RichText::new("Never does").size(theme::BODY).strong());
            widgets::notes(
                ui,
                Tone::Slate,
                &[
                    "Does not ask for an account, telemetry or updates.".to_owned(),
                    "Opens no listening port: Ollama stays on 127.0.0.1.".to_owned(),
                    "Does not write to a PDF, invoice or .bib without asking.".to_owned(),
                    "Does not elevate the window: no service, driver or administrator prompt.".to_owned(),
                    "Hides nothing it did: everything goes to Activity.".to_owned(),
                ],
            );
        });
    });
    ui.add_space(14.0);
    widgets::card(ui, |ui| {
        widgets::defs(
            ui,
            &[
                Def {
                    label: "License",
                    value: "AGPL-3.0-only",
                    small: Some("copyleft: a distributed version ships the code under the same license"),
                },
                Def {
                    label: "Project",
                    value: "github.com/vecnode/vn-personal",
                    small: Some("the address is shown, never opened by this window"),
                },
                Def {
                    label: "Interface",
                    value: "egui 0.37 · Inter · JetBrains Mono",
                    small: Some("the same visual grammar as vn-finance and vn-ranger"),
                },
            ],
        );
    });
    Vec::new()
}
