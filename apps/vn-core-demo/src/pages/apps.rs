//! Documentos, Transferências and Processar.

use std::path::{Path, PathBuf};

use egui::{RichText, Ui};

use crate::domain::state::{LibraryState, Load};
use vn_core::bytes::format_bytes;

use crate::action::Action;
use crate::theme;
use crate::widgets::{self, Column, Tone};
use crate::window::Window;
use crate::world::World;

/// The library.
pub fn documents(window: &mut Window, ui: &mut Ui, world: &World) -> Vec<Action> {
    match &world.reader.doc {
        Load::Loading => {
            widgets::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    widgets::caption(ui, "A abrir o documento…");
                });
            });
            return Vec::new();
        }
        Load::Failed(reason) => {
            let mut actions = Vec::new();
            widgets::accented_card(ui, Tone::Danger, |ui| {
                ui.label(
                    RichText::new("O documento não pôde ser aberto")
                        .size(theme::BODY)
                        .strong(),
                );
                widgets::caption(ui, reason);
                ui.add_space(6.0);
                if widgets::button(ui, "Voltar à biblioteca").clicked() {
                    actions.push(Action::ReaderClose);
                }
            });
            return actions;
        }
        Load::Ready(doc) => return reader(window, ui, world, doc),
        Load::Unknown => {}
    }
    let mut actions = Vec::new();
    match &world.library {
        Load::Unknown | Load::Loading => {
            widgets::caption(ui, "A ler a biblioteca…");
            return actions;
        }
        Load::Failed(reason) => {
            widgets::accented_card(ui, Tone::Danger, |ui| {
                ui.label(
                    RichText::new("A biblioteca não pôde ser lida")
                        .size(theme::BODY)
                        .strong(),
                );
                widgets::caption(ui, reason);
            });
            return actions;
        }
        Load::Ready(library) => {
            library_header(ui, world, library, &mut actions);
            ui.add_space(12.0);
            let needle = window.library_filter.trim().to_lowercase();
            let docs: Vec<&crate::domain::state::LibraryDoc> = library
                .docs
                .iter()
                .filter(|doc| {
                    needle.is_empty()
                        || doc.title.to_lowercase().contains(&needle)
                        || doc.author.to_lowercase().contains(&needle)
                        || doc.tags.iter().any(|tag| tag.contains(&needle))
                })
                .collect();
            if docs.is_empty() {
                widgets::empty(
                    ui,
                    if needle.is_empty() {
                        "A biblioteca está vazia"
                    } else {
                        "Nada corresponde à procura"
                    },
                    "Coloca PDFs em library/; esta página lê-os sem os alterar.",
                );
                return actions;
            }
            let columns = [
                Column::new("Título"),
                Column::new("Autor").optional(),
                Column::at("Ano", 64.0),
                Column::at("Páginas", 76.0).right(),
                Column::new("Etiquetas").optional(),
                Column::at("Tamanho", 92.0).right(),
                Column::new("Pasta").optional(),
                Column::at("", 90.0),
            ];
            widgets::table(
                ui,
                &columns,
                &docs,
                |_| false,
                |cells, doc| {
                    cells.strong(&doc.title);
                    cells.muted(&doc.author);
                    cells.mono(&doc.year);
                    match doc.pages {
                        Some(pages) => cells.total(&pages.to_string()),
                        None => cells.muted("—"),
                    }
                    let tags = if doc.tags.is_empty() {
                        "—".to_owned()
                    } else {
                        doc.tags.join(" · ")
                    };
                    cells.muted(&tags);
                    cells.total(&format_bytes(doc.size));
                    cells.muted(if doc.folder.is_empty() {
                        "raiz"
                    } else {
                        &doc.folder
                    });
                    cells.custom(|ui| {
                        if widgets::chip(ui, false, "ler").clicked() {
                            actions.push(Action::OpenDocument(doc.rel.clone()));
                        }
                    });
                },
            );
            ui.add_space(8.0);
            widgets::footnote(
                ui,
                "O leitor abre o PDF dentro da janela: o texto vem do vn-pdf e a página é \
                 desenhada pelo hayro. Nada é escrito no ficheiro.",
            );
        }
    }
    actions
}

fn library_header(ui: &mut Ui, world: &World, library: &LibraryState, actions: &mut Vec<Action>) {
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                widgets::micro_label(ui, "Biblioteca", theme::palette(ui.ctx()).text_4);
                widgets::path(ui, library.folder.as_deref().unwrap_or("—"));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(folder) = &world.paths.library
                    && widgets::button(ui, "Abrir pasta").clicked()
                {
                    actions.push(Action::OpenPath(folder.clone()));
                }
                if widgets::button(ui, "Atualizar").clicked() {
                    actions.push(Action::RefreshAll);
                }
            });
        });
    });
}

/// The open document: one page drawn, its text one click away.
fn reader(
    window: &mut Window,
    ui: &mut Ui,
    world: &World,
    doc: &crate::domain::state::ReaderDocument,
) -> Vec<Action> {
    let mut actions = Vec::new();
    let page = world.reader.page.min(doc.pages.len().saturating_sub(1));
    let total = doc.pages.len();
    let zoom = world.reader.zoom;
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            if widgets::button(ui, "Biblioteca").clicked() {
                actions.push(Action::ReaderClose);
            }
            ui.vertical(|ui| {
                ui.label(RichText::new(&doc.title).size(theme::BODY).strong());
                widgets::caption(
                    ui,
                    &format!("página {} de {total} · {:.0}%", page + 1, zoom * 100.0),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(folder) = &world.paths.library
                    && widgets::button(ui, "Abrir no sistema").clicked()
                {
                    let path = Path::new(folder).join(&doc.rel);
                    actions.push(Action::OpenPath(path.display().to_string()));
                }
                if widgets::button(ui, "−").clicked() {
                    actions.push(Action::ReaderZoom(((zoom - 0.25).max(0.5) * 100.0).round() as u16));
                }
                if widgets::button(ui, "+").clicked() {
                    actions.push(Action::ReaderZoom(((zoom + 0.25).min(3.0) * 100.0).round() as u16));
                }
                if widgets::chip(ui, window.reader_text, "texto").clicked() {
                    window.reader_text = !window.reader_text;
                }
            });
        });
        if !doc.problems.is_empty() {
            ui.add_space(4.0);
            widgets::caption(ui, &format!("O leitor avisou: {}", doc.problems.join("; ")));
        }
    });

    ui.add_space(10.0);
    if window.reader_text {
        if let Some(page_text) = doc.pages.get(page) {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height(620.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(if page_text.text.trim().is_empty() {
                                "Esta página não tem texto; é uma imagem."
                            } else {
                                &page_text.text
                            })
                            .size(theme::BODY_SMALL)
                            .monospace(),
                        )
                        .selectable(true),
                    );
                });
        }
    } else {
        match &world.reader.image {
            Load::Ready(image) => {
                let key = (doc.rel.clone(), page, (zoom * 100.0).round() as u32);
                if window.reader_texture_key.as_ref() != Some(&key) {
                    let (width, height) = (image.width as usize, image.height as usize);
                    if width > 0 && height > 0 && image.rgba.len() == width * height * 4 {
                        let pixels = egui::ColorImage::from_rgba_unmultiplied([width, height], &image.rgba);
                        window.reader_texture = Some(ui.ctx().load_texture(
                            format!("reader-{}-{page}", doc.rel),
                            pixels,
                            egui::TextureOptions::LINEAR,
                        ));
                        window.reader_texture_key = Some(key);
                    }
                }
                if let Some(texture) = &window.reader_texture {
                    let size = texture.size_vec2();
                    egui::ScrollArea::both()
                        .auto_shrink([false, false])
                        .max_height(640.0)
                        .show(ui, |ui| {
                            ui.add(
                                egui::Image::new(egui::load::SizedTexture::from_handle(texture))
                                    .fit_to_exact_size(size),
                            );
                        });
                } else {
                    widgets::caption(ui, "A página não pôde ser desenhada.");
                }
            }
            Load::Loading => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    widgets::caption(ui, "A desenhar a página…");
                });
            }
            Load::Failed(reason) => {
                widgets::accented_card(ui, Tone::Warn, |ui| {
                    ui.label(RichText::new("A página não pôde ser desenhada").strong());
                    widgets::caption(ui, reason);
                    if let Some(page_text) = doc.pages.get(page)
                        && !page_text.text.trim().is_empty()
                    {
                        widgets::caption(ui, "O texto da página está disponível no botão «texto».");
                    }
                });
            }
            Load::Unknown => {
                widgets::caption(ui, "Ainda não há página desenhada.");
            }
        }
    }

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if widgets::button_enabled(ui, "← Anterior", page > 0).clicked() {
            actions.push(Action::ReaderPage(page.saturating_sub(1)));
        }
        if widgets::button_enabled(ui, "Seguinte →", page + 1 < total).clicked() {
            actions.push(Action::ReaderPage(page + 1));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            widgets::caption(ui, &format!("{} página(s)", total));
        });
    });
    actions
}

/// The extensions this page treats as Markdown.
const MARKDOWN_EXTENSIONS: [&str; 5] = ["md", "markdown", "mdown", "mkd", "mkdn"];

/// Markdown to PDF.
/// Markdown to PDF.
pub fn process(window: &mut Window, ui: &mut Ui, world: &World) -> Vec<Action> {
    let dropped: Vec<PathBuf> = ui.ctx().input(|input| {
        input
            .raw
            .dropped_files
            .iter()
            .map(|file| file.path().to_path_buf())
            .filter(|path| !path.as_os_str().is_empty())
            .collect()
    });
    if !dropped.is_empty() {
        accept_drop(window, &dropped);
    }
    let mut actions = super::processar::show(window, ui, world);
    if let Some(prompt) = &world.docproc_prompt {
        folder_prompt(window, ui, prompt, &mut actions);
    }
    actions
}

/// The folder prompt: what Windows refused, on the page first, then a modal that asks where
/// the PDFs should go.
///
/// The conversion cannot guess a replacement: the Desktop of a lowered-integrity window, a
/// folder owned by another account and a read-only drive all refuse for different reasons,
/// and a PDF filed somewhere the person did not choose is a worse outcome than a question.
fn folder_prompt(
    window: &mut Window,
    ui: &mut Ui,
    prompt: &crate::domain::docproc::FolderPrompt,
    actions: &mut Vec<Action>,
) {
    widgets::accented_card(ui, Tone::Warn, |ui| {
        ui.label(
            RichText::new("O Windows recusou a pasta dos PDFs")
                .size(theme::BODY)
                .strong(),
        );
        widgets::caption(ui, &format!("{} · {}", prompt.refused, prompt.reason));
        ui.add_space(6.0);
        widgets::caption(
            ui,
            "Escolhe outra pasta na janela: os PDFs ficam lá, numa pasta nova.",
        );
    });

    // The field follows the prompt, not every frame: a new refused folder refills it, a
    // retry of the folder the person just typed keeps what they typed. It starts on the
    // Desktop, so the field is never empty even when no folder answered the write test.
    if window.docproc_prompt_for.as_deref() != Some(prompt.refused.as_str()) {
        if window.docproc_output.trim() != prompt.refused {
            window.docproc_output = if prompt.default.trim().is_empty() {
                prompt.refused.clone()
            } else {
                prompt.default.clone()
            };
        }
        window.docproc_prompt_for = Some(prompt.refused.clone());
    }

    let labels = vn_ui::labels::Labels {
        close: "fechar",
        ..vn_ui::labels::Labels::ENGLISH
    };
    let shown = vn_ui::modal::show_with(
        ui.ctx(),
        "docproc-folder",
        "Escolher a pasta dos PDFs",
        vn_ui::modal::Size::width(560.0),
        &labels,
        |ui| {
            widgets::caption(
                ui,
                &format!(
                    "Não consegui escrever em {}. {}. Indica uma pasta onde esta janela possa \
                     escrever; os PDFs ficam lá, dentro de uma pasta nova.",
                    prompt.refused, prompt.reason
                ),
            );
            ui.add_space(8.0);
            ui.add(
                egui::TextEdit::singleline(&mut window.docproc_output)
                    .hint_text("uma pasta, por exemplo C:\\Users\\…\\Documents")
                    .desired_width(f32::INFINITY)
                    .margin(egui::Margin::symmetric(9, 6)),
            );
            if !prompt.suggested.is_empty() {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for suggestion in &prompt.suggested {
                        let selected = window.docproc_output.trim() == suggestion;
                        if widgets::chip(ui, selected, suggestion).clicked() {
                            window.docproc_output = suggestion.clone();
                        }
                    }
                });
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let chosen = window.docproc_output.trim().to_owned();
                if widgets::primary_button_enabled(ui, "Guardar aqui", !chosen.is_empty()).clicked() {
                    actions.push(Action::ConvertMarkdown {
                        inputs: prompt.sources.clone(),
                        options: prompt.options.clone(),
                        output: Some(chosen),
                    });
                }
                if widgets::button(ui, "Cancelar").clicked() {
                    actions.push(Action::DismissConvertPrompt);
                }
            });
        },
    );
    if shown.closed {
        actions.push(Action::DismissConvertPrompt);
    }
}

/// Take what a drop brought in: Markdown files (and folders) are loaded, the rest is named.
///
/// A folder has no extension, so an extensionless path is offered to the converter as a
/// folder; every other extension has to be Markdown to reach the form.
fn accept_drop(window: &mut Window, dropped: &[PathBuf]) {
    let mut accepted: Vec<String> = Vec::new();
    let mut refused: Vec<String> = Vec::new();
    for path in dropped {
        let text = path.display().to_string();
        if is_markdown(path) || path.extension().is_none() {
            if !accepted.contains(&text) {
                accepted.push(text);
            }
        } else {
            let name = file_name(&text);
            if !refused.contains(&name) {
                refused.push(name);
            }
        }
    }
    if accepted.is_empty() {
        window.docproc_drop_note = Some(format!(
            "Só aceito Markdown: {} não é .md nem uma pasta.",
            refused.join(", ")
        ));
        return;
    }
    for text in accepted {
        if !window.docproc_dropped.contains(&text) {
            window.docproc_dropped.push(text);
        }
    }
    window.docproc_drop_note =
        (!refused.is_empty()).then(|| format!("Ficou de fora: {} — só Markdown.", refused.join(", ")));
}

/// Whether a path ends in one of the Markdown extensions, in any case.
fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            MARKDOWN_EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

/// The last component of a path, for a chip or a sentence.
fn file_name(value: &str) -> String {
    Path::new(value)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(value)
        .to_owned()
}

/// The link field, its progress and its result.
fn download_form(window: &mut Window, ui: &mut Ui, world: &World, actions: &mut Vec<Action>) {
    widgets::card(ui, |ui| {
        widgets::micro_label(ui, "Link", theme::palette(ui.ctx()).text_4);
        ui.add(
            egui::TextEdit::singleline(&mut window.download_url)
                .hint_text("https://…/video.mp4, .m3u8, ou uma página com <video>")
                .desired_width(f32::INFINITY)
                .margin(egui::Margin::symmetric(9, 6)),
        );
        widgets::caption(
            ui,
            "Liga directamente à fonte: sem yt-dlp, sem ffmpeg e sem conversão. \
             «Analisar» lê o contentor antes de gastares o tráfego; «Descarregar» guarda o \
             ficheiro em downloads/, ao lado do executável.",
        );
        ui.add_space(10.0);
        let url = window.download_url.trim().to_owned();
        let refused = matches!(
            &world.probe,
            Load::Ready(report) if report.refused
        );
        let probing = matches!(world.probe, Load::Loading);
        ui.horizontal(|ui| {
            if widgets::button(ui, "Analisar").clicked() && !url.is_empty() && !probing {
                window.download_variant = None;
                actions.push(Action::ProbeMedia(url.clone()));
            }
            let ready = !url.is_empty() && !world.download.running && !refused;
            if widgets::primary_button_enabled(ui, "Descarregar", ready).clicked() {
                actions.push(Action::DownloadMedia {
                    url: url.clone(),
                    variant: window.download_variant,
                    open_after: window.download_open_after,
                });
            }
            if world.download.running {
                ui.spinner();
                if let Some(total) = world.download.total.filter(|total| *total > 0) {
                    let fraction = (world.download.received as f32 / total as f32).clamp(0.0, 1.0);
                    ui.add(
                        egui::ProgressBar::new(fraction)
                            .desired_width(220.0)
                            .show_percentage(),
                    );
                } else {
                    widgets::caption(
                        ui,
                        &format!("{} recebidos", format_bytes(world.download.received)),
                    );
                }
            }
        });
        if refused {
            ui.add_space(6.0);
            widgets::caption(
                ui,
                "O inspector recusa este link (DRM ou segmentos por intervalos); \
                 «Descarregar» fica desligado.",
            );
        }
        if let Some(error) = &world.download.error {
            ui.add_space(6.0);
            widgets::caption(ui, error);
        }
        if let Some(file) = &world.download.file {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                widgets::caption(ui, "Guardado em");
                widgets::path(ui, file);
                if widgets::chip(ui, false, "abrir").clicked() {
                    actions.push(Action::OpenPath(file.clone()));
                }
                if widgets::chip(ui, false, "mostrar").clicked() {
                    actions.push(Action::RevealPath(file.clone()));
                }
            });
        }
        ui.add_space(6.0);
        if widgets::button(ui, "Info do descarregador").clicked() {
            window.download_info = true;
        }
    });
}

/// The inspector's card: what is in the link, before the bytes are spent.
fn inspector(window: &mut Window, ui: &mut Ui, world: &World, _actions: &mut Vec<Action>) {
    match &world.probe {
        Load::Unknown => {
            widgets::caption(
                ui,
                "Analisa o link para ver o contentor, os codecs, o tamanho e a duração — \
                 um intervalo de cada vez, sem descarregar o ficheiro.",
            );
        }
        Load::Loading => {
            ui.horizontal(|ui| {
                ui.spinner();
                widgets::caption(ui, "A analisar o link…");
            });
        }
        Load::Failed(reason) => {
            widgets::accented_card(ui, Tone::Warn, |ui| {
                ui.label(
                    RichText::new("Não consegui analisar este link")
                        .size(theme::BODY)
                        .strong(),
                );
                widgets::caption(ui, reason);
            });
        }
        Load::Ready(report) => {
            widgets::card(ui, |ui| {
                ui.horizontal(|ui| {
                    widgets::micro_label(ui, "Inspeção", theme::palette(ui.ctx()).text_4);
                    widgets::path(ui, &report.host);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if report.refused {
                            widgets::pill(ui, "recusado", Tone::Danger);
                        } else {
                            widgets::pill(ui, "legível", Tone::Ok);
                        }
                        widgets::caption(ui, &report.container);
                    });
                });
                ui.add_space(8.0);
                fact(
                    ui,
                    "Tamanho",
                    &report.size.map_or_else(|| "—".to_owned(), format_bytes),
                );
                fact(ui, "Duração", report.duration.as_deref().unwrap_or("—"));
                if report.tracks.is_empty() {
                    fact(ui, "Faixas", "—");
                } else {
                    for track in &report.tracks {
                        fact(ui, "Faixa", track);
                    }
                }
                if !report.variants.is_empty() {
                    ui.add_space(8.0);
                    widgets::micro_label(ui, "Variantes", theme::palette(ui.ctx()).text_4);
                    ui.horizontal_wrapped(|ui| {
                        if widgets::chip(ui, window.download_variant.is_none(), "melhor").clicked() {
                            window.download_variant = None;
                        }
                        for (index, summary) in report.variants.iter().enumerate() {
                            if widgets::chip(ui, window.download_variant == Some(index), summary).clicked() {
                                window.download_variant = Some(index);
                            }
                        }
                    });
                }
                if !report.warnings.is_empty() {
                    ui.add_space(8.0);
                    for warning in &report.warnings {
                        widgets::caption(ui, &format!("· {warning}"));
                    }
                }
            });
        }
    }
}

/// One label and its value, in the inspector's card.
fn fact(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [90.0, 18.0],
            egui::Label::new(
                RichText::new(label)
                    .size(theme::CAPTION)
                    .color(theme::palette(ui.ctx()).text_4),
            ),
        );
        ui.add(
            egui::Label::new(RichText::new(value).size(theme::BODY))
                .wrap()
                .selectable(true),
        );
    });
}

/// Where the file goes, and what the downloader refuses.
fn destination(window: &mut Window, ui: &mut Ui, world: &World, actions: &mut Vec<Action>) {
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                widgets::micro_label(ui, "Destino", theme::palette(ui.ctx()).text_4);
                widgets::path(ui, &world.paths.downloads);
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button(ui, "Abrir pasta").clicked() {
                    actions.push(Action::OpenPath(world.paths.downloads.clone()));
                }
                if widgets::switch(ui, window.download_open_after, "abrir no fim") {
                    window.download_open_after = !window.download_open_after;
                }
            });
        });
        widgets::caption(
            ui,
            "O nome vem do servidor; um nome já existente ganha um sufixo em vez de ser \
             substituído. O ficheiro só aparece com o nome final quando a transferência \
             termina.",
        );
    });
}

/// The downloader's rules. They are reference material, so they live behind a button
/// instead of taking the page's height.
const DOWNLOADER_RULES: [&str; 7] = [
    "· Só http e https: nenhum file://, ftp:// ou data: chega a um socket.",
    "· Só endereços públicos: um redireccionamento é um host novo e é verificado outra vez.",
    "· Um tecto em cada corpo: 4 MiB por página ou lista, 256 MiB por segmento, 4 GiB no total.",
    "· Escreve num ficheiro .part e só o renomeia quando a transferência termina.",
    "· Sem JavaScript, sem assinaturas e sem DRM; um stream cifrado é recusado, não decifrado.",
    "· Nada é executado: o downloader escreve bytes e não os abre.",
    "· O inspector lê no máximo 12 pedidos, com um intervalo por pedido.",
];

/// Where the origin column comes from.
const ORIGINS_NOTE: &str = "A origem fica registada em downloads/.origins.json: um ficheiro \
     chamado aula-07.m3u8.mp4 não diz de onde veio.";

/// The downloader's rules, in a modal.
fn downloader_info_modal(window: &mut Window, ctx: &egui::Context) {
    if !window.download_info {
        return;
    }
    let labels = vn_ui::labels::Labels {
        close: "fechar",
        ..vn_ui::labels::Labels::ENGLISH
    };
    let mut close = false;
    let shown = vn_ui::modal::show_with(
        ctx,
        "downloader-info",
        "O descarregador",
        vn_ui::modal::Size::width(620.0),
        &labels,
        |ui| {
            widgets::caption(
                ui,
                "O que a janela aceita e o que recusa ao analisar ou descarregar um link.",
            );
            ui.add_space(10.0);
            for rule in DOWNLOADER_RULES {
                widgets::caption(ui, rule);
            }
            ui.add_space(12.0);
            widgets::footnote(ui, ORIGINS_NOTE);
            ui.add_space(14.0);
            if widgets::button(ui, "Fechar").clicked() {
                close = true;
            }
        },
    );
    if shown.closed || close {
        window.download_info = false;
    }
}

/// The files already downloaded, with where each came from.
fn history(ui: &mut Ui, world: &World, actions: &mut Vec<Action>) {
    ui.add_space(12.0);
    widgets::section(ui, "Histórico", None, None);
    match &world.downloads {
        Load::Unknown | Load::Loading => {
            widgets::caption(ui, "A ler a pasta…");
        }
        Load::Failed(reason) => {
            widgets::accented_card(ui, Tone::Danger, |ui| {
                ui.label(
                    RichText::new("Não consegui ler a pasta")
                        .size(theme::BODY)
                        .strong(),
                );
                widgets::caption(ui, reason);
            });
        }
        Load::Ready(downloads) => {
            ui.horizontal(|ui| {
                widgets::caption(ui, "Pasta");
                widgets::path(ui, downloads.folder.as_deref().unwrap_or("—"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(folder) = &downloads.folder
                        && widgets::button(ui, "Abrir pasta").clicked()
                    {
                        actions.push(Action::OpenPath(folder.clone()));
                    }
                    if widgets::button(ui, "Atualizar").clicked() {
                        actions.push(Action::RefreshAll);
                    }
                });
            });
            ui.add_space(8.0);
            if downloads.files.is_empty() {
                widgets::empty(
                    ui,
                    "Ainda não há transferências",
                    "Cola um link acima. O ficheiro original fica em downloads/, ao lado do \
                     executável, sem conversão e sem serviços pelo meio.",
                );
                return;
            }
            let columns = [
                Column::new("Ficheiro"),
                Column::at("Origem", 160.0),
                Column::at("Tipo", 70.0),
                Column::at("Tamanho", 100.0).right(),
                Column::at("Modificado", 150.0).optional(),
                Column::at("", 130.0),
            ];
            widgets::table(
                ui,
                &columns,
                &downloads.files,
                |_| false,
                |cells, file| {
                    cells.strong(&file.name);
                    cells.muted(if file.source.is_empty() {
                        "—"
                    } else {
                        &file.source
                    });
                    cells.mono(&file.extension.to_uppercase());
                    cells.total(&format_bytes(file.size));
                    cells.date(&file.modified);
                    cells.custom(|ui| {
                        ui.horizontal(|ui| {
                            if widgets::chip(ui, false, "abrir").clicked()
                                && let Some(folder) = &downloads.folder
                            {
                                actions.push(Action::OpenPath(
                                    Path::new(folder).join(&file.name).display().to_string(),
                                ));
                            }
                            if widgets::chip(ui, false, "mostrar").clicked()
                                && let Some(folder) = &downloads.folder
                            {
                                actions.push(Action::RevealPath(
                                    Path::new(folder).join(&file.name).display().to_string(),
                                ));
                            }
                        });
                    });
                },
            );
        }
    }
}

/// The Desktop downloads.
pub fn downloads(window: &mut Window, ui: &mut Ui, world: &World) -> Vec<Action> {
    let mut actions = Vec::new();
    download_form(window, ui, world, &mut actions);
    ui.add_space(12.0);
    inspector(window, ui, world, &mut actions);
    ui.add_space(12.0);
    destination(window, ui, world, &mut actions);
    history(ui, world, &mut actions);
    downloader_info_modal(window, ui.ctx());
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_markdown_file_is_recognised_in_any_case() {
        assert!(is_markdown(Path::new("notes.md")));
        assert!(is_markdown(Path::new("C:\\docs\\NOTES.MD")));
        assert!(is_markdown(Path::new("a.markdown")));
        assert!(is_markdown(Path::new("a.mdown")));
        assert!(!is_markdown(Path::new("a.pdf")));
        assert!(!is_markdown(Path::new("a")));
    }

    #[test]
    fn a_drop_loads_the_markdown_and_names_what_it_refused() {
        let context = egui::Context::default();
        let world = World::default();
        let mut window = Window::new(&context, &world, vn_shell::logs::Logs::new(None));
        let folder = std::env::temp_dir();
        let one = folder.join("one.md");
        let two = folder.join("two.pdf");
        let three = folder.join("three.md");

        accept_drop(&mut window, &[one.clone(), two.clone(), three.clone()]);
        assert!(window.docproc_input.is_empty(), "a drop fills the sequence");
        assert_eq!(
            window.docproc_dropped,
            vec![one.display().to_string(), three.display().to_string()]
        );
        assert!(
            window
                .docproc_drop_note
                .as_deref()
                .unwrap_or_default()
                .contains("two.pdf")
        );

        // A drop with nothing acceptable leaves the source that is already loaded alone and
        // says why, instead of emptying the form.
        let photo = folder.join("photo.png");
        accept_drop(&mut window, &[photo]);
        assert!(window.docproc_input.is_empty());
        assert!(
            window
                .docproc_drop_note
                .as_deref()
                .unwrap_or_default()
                .contains("photo.png")
        );
    }

    #[test]
    fn the_downloader_info_modal_draws_and_stays_open() {
        let context = egui::Context::default();
        crate::fonts::install(&context);
        let mut warm = context.run_pass(egui::RawInput::default(), |_| {});
        warm.textures_delta.clear();
        let world = World::default();
        let mut window = Window::new(&context, &world, vn_shell::logs::Logs::new(None));
        window.download_info = true;
        let mut painted = false;
        // An egui area is registered on one pass and painted on the next; two passes are
        // what a frame loop does.
        for _ in 0..2 {
            let mut output = context.run_ui(egui::RawInput::default(), |ui| {
                downloader_info_modal(&mut window, ui.ctx());
            });
            painted |= output
                .shapes
                .iter()
                .any(|clipped| matches!(clipped.shape, egui::Shape::Text(_)));
            output.textures_delta.clear();
        }
        assert!(painted, "the modal paints its rules");
        assert!(window.download_info, "it closes only when asked");
    }

    #[test]
    fn a_folder_is_accepted_without_an_extension() {
        let context = egui::Context::default();
        let world = World::default();
        let mut window = Window::new(&context, &world, vn_shell::logs::Logs::new(None));
        let folder = std::env::temp_dir().join("notes");
        accept_drop(&mut window, std::slice::from_ref(&folder));
        assert_eq!(window.docproc_dropped, vec![folder.display().to_string()]);
        assert!(window.docproc_drop_note.is_none());
    }
}
