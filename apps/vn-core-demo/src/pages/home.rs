//! Resumo and Atividade.

use egui::{RichText, Ui};

use crate::domain::state::Load;
use vn_core::bytes::format_bytes;
use vn_core::output::LogEntry;

use crate::action::{Action, Page};
use crate::theme;
use crate::widgets::{self, Kpi, Tone};
use crate::window::Window;
use crate::world::World;

/// The dashboard.
pub fn overview(_window: &mut Window, ui: &mut Ui, world: &World) -> Vec<Action> {
    let mut actions = Vec::new();

    if let Some(error) = &world.error {
        widgets::accented_card(ui, Tone::Warn, |ui| {
            ui.horizontal(|ui| {
                widgets::severity(ui, "config", Tone::Warn);
                ui.label(
                    RichText::new("A configuração precisou de atenção")
                        .size(theme::BODY)
                        .strong(),
                );
            });
            widgets::caption(ui, error);
        });
        ui.add_space(14.0);
    }

    if world.paths.repo.is_none() {
        widgets::accented_card(ui, Tone::Warn, |ui| {
            ui.label(
                RichText::new("Não encontrei o repositório")
                    .size(theme::BODY)
                    .strong(),
            );
            widgets::caption(
                ui,
                "A biblioteca vive num repositório com library/. Abre a aplicação a partir \
                 dessa pasta, ou define VN_PERSONAL_REPO_ROOT.",
            );
        });
        ui.add_space(14.0);
    }

    let (disk_free, disk_total) = match &world.system {
        Load::Ready(facts) => (facts.disk_available, facts.disk_total),
        _ => (0, 0),
    };
    let library = world.library.ready().map_or(0, |library| library.docs.len());
    let downloads = world
        .downloads
        .ready()
        .map_or(0, |downloads| downloads.files.len());
    let models = world.models().len();

    widgets::kpi_tiles(
        ui,
        &[
            Kpi {
                label: "Documentos",
                value: &library.to_string(),
                text: false,
                support: Some("PDFs na biblioteca"),
                foot: world.paths.library.as_deref(),
            },
            Kpi {
                label: "Transferências",
                value: &downloads.to_string(),
                text: false,
                support: Some("ficheiros em downloads/"),
                foot: Some(&world.paths.downloads),
            },
            Kpi {
                label: "Modelos",
                value: &models.to_string(),
                text: false,
                support: Some("instalados"),
                foot: world.active_model(),
            },
            Kpi {
                label: "Disco livre",
                value: &format_bytes(disk_free),
                text: false,
                support: Some("livres"),
                foot: Some(&format!("de {}", format_bytes(disk_total))),
            },
        ],
        4,
    );

    ui.add_space(18.0);
    widgets::section(ui, "Atividade recente", None, None);
    widgets::card(ui, |ui| {
        let entries: Vec<&LogEntry> = world.output.entries.iter().rev().take(8).collect();
        if entries.is_empty() {
            widgets::caption(ui, "Ainda não há nada nesta sessão.");
        } else {
            for entry in entries.into_iter().rev() {
                entry_line(ui, entry);
            }
        }
        ui.add_space(6.0);
        if widgets::chip(ui, false, "ver tudo").clicked() {
            actions.push(Action::SetPage(Page::Activity));
        }
    });

    ui.add_space(12.0);
    widgets::footnote(ui, "Dados só neste computador · sem telemetria · sem servidores");
    actions
}

/// The full activity log.
pub fn activity(window: &mut Window, ui: &mut Ui, world: &World) -> Vec<Action> {
    let mut actions = Vec::new();
    ui.horizontal(|ui| {
        if widgets::chip(ui, window.follow, "seguir").clicked() {
            window.follow = !window.follow;
        }
        if widgets::chip(ui, false, "limpar").clicked() {
            actions.push(Action::ClearOutput);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            widgets::caption(
                ui,
                &format!(
                    "{} linha(s) em memória · {}{}logs{}vn-personal.log",
                    world.output.entries.len(),
                    world.paths.data,
                    std::path::MAIN_SEPARATOR,
                    std::path::MAIN_SEPARATOR
                ),
            );
        });
    });
    ui.add_space(10.0);

    let visible = world.output.visible();
    if visible.is_empty() {
        widgets::empty(
            ui,
            "Nada para mostrar",
            "A atividade aparece aqui à medida que abres documentos, descarregas ficheiros ou falas com o modelo.",
        );
        return actions;
    }
    let start = visible.len().saturating_sub(500);
    widgets::card(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        for entry in &visible[start..] {
            entry_line(ui, entry);
        }
    });
    ui.add_space(8.0);
    widgets::footnote(
        ui,
        &format!(
            "São mostradas as últimas {} de {} linhas; o ficheiro de log guarda tudo.",
            visible.len() - start,
            visible.len()
        ),
    );
    actions
}

/// One activity line, coloured by what it is.
pub(crate) fn entry_line(ui: &mut Ui, entry: &LogEntry) {
    use crate::domain::tag::{Tag, tag};
    let palette = theme::palette(ui.ctx());
    let tag_colour = match tag(entry.text()) {
        Some(Tag::Script | Tag::Net) => Some(palette.accent),
        Some(Tag::Ai) => Some(palette.accent_2),
        Some(Tag::Bib) => Some(palette.ok),
        None => None,
    };
    let (colour, prefix) = match entry {
        LogEntry::Command(_) => (palette.accent, "› "),
        LogEntry::Error(_) => (palette.danger, ""),
        LogEntry::Stderr(_) => (palette.warn, ""),
        LogEntry::Info(_) | LogEntry::Stdout(_) => (tag_colour.unwrap_or(palette.text_2), ""),
    };
    let text = format!("{prefix}{}", entry.text());
    let mut rich = RichText::new(text).size(theme::MONO).monospace().color(colour);
    if matches!(entry, LogEntry::Command(_)) {
        rich = rich.strong();
    }
    ui.add(egui::Label::new(rich).wrap());
}
