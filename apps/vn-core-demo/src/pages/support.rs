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
    widgets::section(ui, "Aparência", None, None);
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
            widgets::caption(ui, "A preferência fica gravada; o sistema não a troca.");
        });
    });
    ui.add_space(16.0);
    widgets::section(
        ui,
        "Navegador",
        None,
        Some("Que navegador abre o endereço de uma aplicação."),
    );
    ui.horizontal(|ui| {
        for (preference, label) in [
            (BrowserPreference::Chrome, "Chrome"),
            (BrowserPreference::System, "Predefinido"),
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
        Some("Um endpoint local, em HTTP simples. Sem TLS, sem servidores remotos sem opt-in."),
    );
    widgets::field(
        ui,
        "Endereço",
        "http://127.0.0.1:11434",
        &mut window.settings.ollama.host,
    );
    widgets::field(ui, "Modelo", "llama3.2", &mut window.settings.ollama.model);
    ui.add_space(16.0);
    ui.horizontal(|ui| {
        if widgets::primary_button(ui, "Guardar").clicked() {
            actions.push(Action::SaveSettings(Box::new(window.settings.clone())));
        }
        if widgets::button(ui, "Abrir config.json").clicked() {
            actions.push(Action::OpenPath(world.paths.config.clone()));
        }
        if widgets::button(ui, "Abrir pasta de dados").clicked() {
            actions.push(Action::OpenPath(world.paths.data.clone()));
        }
    });
    ui.add_space(6.0);
    widgets::footnote(
        ui,
        "O ficheiro é lido no arranque e nunca reescrito sem este botão. Uma instalação antiga \
         continua a abrir: as chaves que faltam recebem o valor por omissão.",
    );
    ui.add_space(16.0);
    widgets::section(ui, "Caminhos", None, None);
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
                    label: "dados",
                    value: world.paths.data.as_str(),
                    small: Some("logs e o lock da janela"),
                },
                Def {
                    label: "sessões",
                    value: world.paths.sessions.as_str(),
                    small: Some("conversas guardadas entre arranques"),
                },
                Def {
                    label: "repositório",
                    value: world.paths.repo.as_deref().unwrap_or("—"),
                    small: Some("library/ e zotero/"),
                },
                Def {
                    label: "saída",
                    value: world.paths.output.as_str(),
                    small: Some("PDFs convertidos, numa pasta nova em output/"),
                },
                Def {
                    label: "biblioteca",
                    value: world.paths.library.as_deref().unwrap_or("—"),
                    small: None,
                },
                Def {
                    label: "Ambiente de Trabalho",
                    value: world.paths.desktop.as_str(),
                    small: Some("onde o descarregador escreve"),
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
                    RichText::new(format!("versão {}", world.version))
                        .size(theme::CAPTION)
                        .color(palette.text_3),
                );
                ui.label(
                    RichText::new("Documentos, transferências e a máquina que os guarda.")
                        .size(theme::BODY_SMALL)
                        .color(palette.text_2),
                );
            });
        });
    });
    ui.add_space(14.0);
    ui.columns(2, |columns| {
        widgets::card(&mut columns[0], |ui| {
            ui.label(RichText::new("Faz").size(theme::BODY).strong());
            widgets::notes(
                ui,
                Tone::Ok,
                &[
                    "Lê a biblioteca e as transferências sem as alterar.".to_owned(),
                    "Fala com o Ollama desta máquina, sem nuvem.".to_owned(),
                    "Lê o estado do Zotero e do .bib versionável.".to_owned(),
                    "Corre as verificações do sistema como módulos Rust, nunca por caminho.".to_owned(),
                ],
            );
        });
        widgets::card(&mut columns[1], |ui| {
            ui.label(RichText::new("Nunca faz").size(theme::BODY).strong());
            widgets::notes(
                ui,
                Tone::Slate,
                &[
                    "Não pede conta, telemetria nem atualizações.".to_owned(),
                    "Não abre nenhuma porta à escuta: o Ollama fica em 127.0.0.1.".to_owned(),
                    "Não escreve num PDF, numa fatura ou num .bib sem pedir.".to_owned(),
                    "Não eleva a janela: não há serviço, driver nem pedido de administrador.".to_owned(),
                    "Não esconde o que fez: tudo vai para a Atividade.".to_owned(),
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
                    label: "Licença",
                    value: "AGPL-3.0-only",
                    small: Some("copyleft: uma versão distribuída leva o código com a mesma licença"),
                },
                Def {
                    label: "Projeto",
                    value: "github.com/vecnode/vn-personal",
                    small: Some("o endereço é mostrado, nunca aberto por esta janela"),
                },
                Def {
                    label: "Interface",
                    value: "egui 0.37 · Inter · JetBrains Mono",
                    small: Some("a mesma gramática visual de vn-finance e vn-ranger"),
                },
            ],
        );
    });
    Vec::new()
}
