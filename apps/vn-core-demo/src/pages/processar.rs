//! Processar: the source queue, the PDF controls, the template and its preview.

use std::path::Path;

use egui::{Align2, Color32, FontId, Rect, RichText, Sense, Stroke, Ui};

use crate::domain::state::Load;
use vn_doc::{Paper, Template, TextAlign};

use crate::action::Action;
use crate::theme;
use crate::widgets::{self, Column, Tone, slider, switch};
use crate::window::Window;
use crate::world::World;

/// The page's three columns, and the width below which they stack.
const SIDE_WIDTH: f32 = 318.0;
const PREVIEW_WIDTH: f32 = 350.0;
const STACK_BELOW: f32 = 1080.0;

/// The column the editor's labels sit in.
///
/// A fixed column, not a label in front of the control: seven rows whose names differ in
/// length otherwise start their tracks at seven different x positions, which reads as a
/// broken form rather than as seven settings of one kind.
const LABEL_COLUMN: f32 = 108.0;

/// Draw the page.
pub(super) fn show(window: &mut Window, ui: &mut Ui, world: &World) -> Vec<Action> {
    let mut actions = Vec::new();
    if let Some(note) = window.docproc_drop_note.clone() {
        widgets::caption(ui, &note);
        ui.add_space(6.0);
    }

    let total = ui.available_width();
    if total < STACK_BELOW {
        source_card(window, ui);
        ui.add_space(12.0);
        pdf_card(window, ui);
        ui.add_space(12.0);
        model_card(window, ui);
        ui.add_space(12.0);
        preview_card(window, ui);
    } else {
        let middle = (total - SIDE_WIDTH - PREVIEW_WIDTH - 32.0).max(340.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.allocate_ui_with_layout(
                egui::vec2(SIDE_WIDTH, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.set_width(SIDE_WIDTH);
                    source_card(window, ui);
                    ui.add_space(16.0);
                    pdf_card(window, ui);
                },
            );
            ui.add_space(16.0);
            ui.allocate_ui_with_layout(
                egui::vec2(middle, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.set_width(middle);
                    model_card(window, ui);
                },
            );
            ui.add_space(16.0);
            ui.allocate_ui_with_layout(
                egui::vec2(PREVIEW_WIDTH, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.set_width(PREVIEW_WIDTH);
                    preview_card(window, ui);
                },
            );
        });
    }

    ui.add_space(16.0);
    ui.horizontal(|ui| {
        let mut inputs = window.docproc_dropped.clone();
        if inputs.is_empty() {
            let typed = window.docproc_input.trim();
            if !typed.is_empty() {
                inputs.push(typed.to_owned());
            }
        }
        let ready = !inputs.is_empty() && !matches!(world.docproc, Load::Loading);
        if widgets::primary_button_enabled(ui, "Converter em PDF", ready).clicked() {
            let output = window.docproc_output_dir.trim();
            actions.push(Action::ConvertMarkdown {
                inputs,
                options: window.docproc_options(),
                output: (!output.is_empty()).then(|| output.to_owned()),
            });
        }
        if let Load::Ready(report) = &world.docproc
            && widgets::button(ui, "Abrir pasta").clicked()
        {
            actions.push(Action::OpenPath(report.folder.clone()));
        }
    });

    if window.docproc_preview {
        preview_modal(window, ui.ctx());
    }

    ui.add_space(14.0);
    result(ui, world);
    actions
}

/// What the last conversion produced.
fn result(ui: &mut Ui, world: &World) {
    match &world.docproc {
        Load::Unknown => {
            widgets::footnote(
                ui,
                "O Markdown é convertido nesta janela: sem pandoc, sem TeX e sem contentor. \
                 Os PDFs ficam em output/, ao lado do executável; se o Windows recusar essa \
                 pasta, a janela pergunta onde os guardar.",
            );
        }
        Load::Loading => {
            ui.horizontal(|ui| {
                ui.spinner();
                widgets::caption(ui, "A converter…");
            });
        }
        Load::Failed(reason) => {
            widgets::accented_card(ui, Tone::Danger, |ui| {
                ui.label(RichText::new("A conversão falhou").size(theme::BODY).strong());
                widgets::caption(ui, reason);
            });
        }
        Load::Ready(report) => {
            widgets::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        widgets::micro_label(ui, "Saída", theme::palette(ui.ctx()).text_4);
                        widgets::path(ui, &report.folder);
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        widgets::caption(
                            ui,
                            &format!(
                                "{} ficheiro(s) · {} aviso(s)",
                                report.files.len(),
                                report.warnings
                            ),
                        );
                    });
                });
            });
            ui.add_space(10.0);
            let columns = [Column::new("Fonte"), Column::new("PDF")];
            widgets::table(
                ui,
                &columns,
                &report.files,
                |_| false,
                |cells, file| {
                    cells.muted(&file.source);
                    cells.strong(
                        Path::new(&file.output)
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or(&file.output),
                    );
                },
            );
        }
    }
}

/// The source queue: ordered, reorderable, and the field that appends to it.
fn source_card(window: &mut Window, ui: &mut Ui) {
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            widgets::micro_label(ui, "Fonte", theme::palette(ui.ctx()).text_4);
            ui.label(
                RichText::new(format!(
                    "{} ficheiro{}",
                    window.docproc_dropped.len(),
                    if window.docproc_dropped.len() == 1 {
                        ""
                    } else {
                        "s"
                    }
                ))
                .size(theme::CAPTION)
                .color(theme::palette(ui.ctx()).accent),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !window.docproc_dropped.is_empty() && widgets::button(ui, "limpar").clicked() {
                    window.docproc_dropped.clear();
                }
            });
        });
        ui.add_space(6.0);
        ui.separator();

        let mut up = None;
        let mut down = None;
        let mut remove = None;
        for (index, path) in window.docproc_dropped.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{:02}", index + 1))
                        .monospace()
                        .size(theme::CAPTION)
                        .color(theme::palette(ui.ctx()).accent),
                );
                ui.label(
                    RichText::new(file_name(path))
                        .size(theme::BODY_SMALL)
                        .color(theme::palette(ui.ctx()).text_2),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if row_button(ui, "×") {
                        remove = Some(index);
                    }
                    if row_button(ui, "↓") {
                        down = Some(index);
                    }
                    if row_button(ui, "↑") {
                        up = Some(index);
                    }
                });
            });
        }
        if let Some(index) = up
            && index > 0
        {
            window.docproc_dropped.swap(index, index - 1);
        }
        if let Some(index) = down
            && index + 1 < window.docproc_dropped.len()
        {
            window.docproc_dropped.swap(index, index + 1);
        }
        if let Some(index) = remove {
            window.docproc_dropped.remove(index);
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 94.0).max(120.0);
            ui.add(
                egui::TextEdit::singleline(&mut window.docproc_input)
                    .hint_text("um ficheiro .md ou uma pasta")
                    .desired_width(width)
                    .margin(egui::Margin::symmetric(8, 5)),
            );
            if widgets::button(ui, "Adicionar").clicked() {
                let text = window.docproc_input.trim().to_owned();
                if !text.is_empty() && !window.docproc_dropped.contains(&text) {
                    window.docproc_dropped.push(text);
                    window.docproc_input.clear();
                }
            }
        });
        ui.add_space(8.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), Sense::hover());
        let palette = theme::palette(ui.ctx());
        // A drag over the window with a file in hand, and the pointer inside this strip: the
        // drop itself is read from `raw.dropped_files` on the next frame, so the only thing
        // this can promise is "here, not somewhere else".
        let carrying = ui.ctx().input(|input| !input.raw.hovered_files.is_empty());
        let over = carrying
            && ui
                .ctx()
                .pointer_hover_pos()
                .is_some_and(|pointer| rect.contains(pointer));
        if over {
            ui.painter()
                .rect_filled(rect, theme::radius_small(), palette.accent_bg);
            ui.painter().rect_stroke(
                rect,
                theme::radius_small(),
                Stroke::new(2.0, palette.accent),
                egui::StrokeKind::Inside,
            );
            ui.ctx().set_cursor_icon(egui::CursorIcon::Copy);
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "larga para juntar à sequência",
                FontId::proportional(theme::CAPTION),
                palette.accent,
            );
        } else {
            ui.painter().rect_stroke(
                rect,
                theme::radius_small(),
                Stroke::new(1.0, palette.border_2),
                egui::StrokeKind::Inside,
            );
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "larga ficheiros .md para juntar",
                FontId::proportional(theme::CAPTION),
                palette.text_4,
            );
        }
    });
}

/// The PDF-level choices: paper, links, footer, output.
fn pdf_card(window: &mut Window, ui: &mut Ui) {
    widgets::card(ui, |ui| {
        let count = window.preview_pages(ui.ctx()).len();
        ui.horizontal(|ui| {
            widgets::micro_label(ui, "PDF", theme::palette(ui.ctx()).text_4);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{count} página(s)"))
                        .size(theme::CAPTION)
                        .color(theme::palette(ui.ctx()).accent),
                );
            });
        });
        ui.horizontal_wrapped(|ui| {
            widgets::micro_label(ui, "Papel", theme::palette(ui.ctx()).text_4);
            for paper in [Paper::A4, Paper::Letter] {
                if widgets::chip(ui, window.docproc_paper == paper, paper.label()).clicked() {
                    window.docproc_paper = paper;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            widgets::micro_label(ui, "Ligações", theme::palette(ui.ctx()).text_4);
            if widgets::chip(ui, window.docproc_black_links, "pretas").clicked() {
                window.docproc_black_links = true;
            }
            if widgets::chip(ui, !window.docproc_black_links, "azuis").clicked() {
                window.docproc_black_links = false;
            }
        });
        ui.horizontal_wrapped(|ui| {
            if switch(ui, window.docproc_page_numbers, "n.º de página") {
                window.docproc_page_numbers = !window.docproc_page_numbers;
            }
            if switch(ui, window.docproc_page_total, "«3 de 12»") {
                window.docproc_page_total = !window.docproc_page_total;
            }
            if switch(ui, window.docproc_header, "cabeçalho corrente") {
                window.docproc_header = !window.docproc_header;
            }
            if switch(ui, window.docproc_clickable_links, "clicáveis") {
                window.docproc_clickable_links = !window.docproc_clickable_links;
            }
            if switch(ui, window.docproc_open_after, "abrir no fim") {
                window.docproc_open_after = !window.docproc_open_after;
            }
        });
        ui.add_space(8.0);
        widgets::field(
            ui,
            "Saída",
            "output/ ao lado do executável",
            &mut window.docproc_output_dir,
        );
    });
}

/// The document identity, the template tiles and the template's own knobs.
fn model_card(window: &mut Window, ui: &mut Ui) {
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            widgets::micro_label(ui, "Modelo", theme::palette(ui.ctx()).text_4);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button(ui, if window.docproc_editor { "fechar" } else { "editar" }).clicked() {
                    window.docproc_editor = !window.docproc_editor;
                }
            });
        });
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            let width = (ui.available_width() - 8.0) / 2.0;
            ui.allocate_ui_with_layout(
                egui::vec2(width, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    widgets::field(ui, "Título", "título do documento", &mut window.docproc_title);
                },
            );
            ui.allocate_ui_with_layout(
                egui::vec2(width, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    widgets::field(ui, "Autor", "autor", &mut window.docproc_author);
                },
            );
        });
        ui.add_space(10.0);
        ui.columns(2, |columns| {
            for (index, template) in Template::ALL.into_iter().enumerate() {
                if template_tile(&mut columns[index], window, template) {
                    window.docproc_template = template;
                    let spec = template.spec();
                    let flow = spec.flow;
                    window.docproc_cover = flow.cover;
                    window.docproc_contents = flow.contents;
                    window.docproc_numbered = flow.numbered_sections;
                    window.docproc_section_break = flow.section_break;
                    window.docproc_font = spec.typeface.body_pt;
                    window.docproc_margin = spec.frame.margin_mm;
                    window.docproc_leading = (spec.typeface.leading * 100.0).round() as u16;
                    window.docproc_align = if flow.justified {
                        TextAlign::Justified
                    } else {
                        TextAlign::Left
                    };
                    window.docproc_item_gap = spec.typeface.item_pt.round() as u16;
                    window.docproc_paragraph_gap = spec.typeface.para_pt.round() as u16;
                    window.docproc_heading_before = spec.typeface.h2_before.round() as u16;
                }
            }
        });
        if window.docproc_editor {
            ui.add_space(10.0);
            ui.separator();
            editor_row(ui, "Margem", |ui| {
                slider(ui, &mut window.docproc_margin, 15, 35, " mm");
            });
            editor_row(ui, "Corpo", |ui| {
                let mut font = u16::from(window.docproc_font);
                if slider(ui, &mut font, 9, 14, " pt") {
                    window.docproc_font = u8::try_from(font).unwrap_or(window.docproc_font);
                }
            });
            editor_row(ui, "Entrelinha", |ui| {
                let mut leading = window.docproc_leading;
                if slider(ui, &mut leading, 130, 180, "%") {
                    window.docproc_leading = leading;
                }
            });
            editor_row(ui, "Alinhamento", |ui| {
                for align in TextAlign::ALL {
                    if widgets::chip(ui, window.docproc_align == align, align.label()).clicked() {
                        window.docproc_align = align;
                    }
                }
            });
            editor_row(ui, "Entre pontos", |ui| {
                slider(ui, &mut window.docproc_item_gap, 0, 12, " pt");
            });
            editor_row(ui, "Entre parágrafos", |ui| {
                slider(ui, &mut window.docproc_paragraph_gap, 0, 16, " pt");
            });
            editor_row(ui, "Antes de títulos", |ui| {
                slider(ui, &mut window.docproc_heading_before, 0, 36, " pt");
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if switch(ui, window.docproc_cover, "capa") {
                    window.docproc_cover = !window.docproc_cover;
                }
                if switch(ui, window.docproc_contents, "índice") {
                    window.docproc_contents = !window.docproc_contents;
                }
                if switch(ui, window.docproc_numbered, "numeração") {
                    window.docproc_numbered = !window.docproc_numbered;
                }
                if switch(ui, window.docproc_section_break, "quebra por secção") {
                    window.docproc_section_break = !window.docproc_section_break;
                }
            });
            widgets::caption(
                ui,
                match window.docproc_template {
                    Template::Report => {
                        "Documento de trabalho: capa com moldura, índice paginado e secções numeradas. Só preto e branco."
                    }
                    Template::Folio => {
                        "Ensaio e artigo: uma coluna, sem capa, o título no topo da primeira página. Só preto e branco."
                    }
                },
            );
        }
    });
}

/// One template tile, with its miniature page.
fn template_tile(ui: &mut Ui, window: &Window, template: Template) -> bool {
    let palette = theme::palette(ui.ctx());
    let selected = window.docproc_template == template;
    let response = egui::Frame::new()
        .fill(if selected {
            palette.surface_3
        } else {
            palette.surface
        })
        .stroke(Stroke::new(
            1.0,
            if selected { palette.text } else { palette.border },
        ))
        .corner_radius(theme::radius())
        .inner_margin(egui::Margin::symmetric(9, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                draw_thumb(ui, template);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(template.label())
                            .size(theme::BODY_SMALL)
                            .strong()
                            .color(palette.text),
                    );
                    widgets::caption(ui, template.blurb());
                });
            });
        })
        .response;
    response.interact(Sense::click()).clicked()
}

/// A small page outline, black and white.
fn draw_thumb(ui: &mut Ui, template: Template) {
    let palette = theme::palette(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(egui::vec2(44.0, 60.0), Sense::hover());
    let white = Color32::WHITE;
    let ink = Color32::from_rgb(17, 17, 17);
    let line = Color32::from_rgb(215, 220, 228);
    ui.painter().rect_filled(rect, 2.0, white);
    ui.painter().rect_stroke(
        rect,
        2.0,
        Stroke::new(1.0, palette.border_2),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink(6.0);
    if template == Template::Report {
        let frame = Rect::from_min_size(inner.min, egui::vec2(inner.width(), 17.0));
        for (a, b) in [
            (frame.left_top(), frame.right_top()),
            (frame.right_top(), frame.right_bottom()),
            (frame.right_bottom(), frame.left_bottom()),
            (frame.left_bottom(), frame.left_top()),
        ] {
            ui.painter().line_segment([a, b], Stroke::new(1.0, ink));
        }
        ui.painter().line_segment(
            [
                inner.left_top() + egui::vec2(6.0, 7.0),
                inner.left_top() + egui::vec2(20.0, 7.0),
            ],
            Stroke::new(2.0, ink),
        );
    } else {
        ui.painter().line_segment(
            [inner.left_top(), inner.left_top() + egui::vec2(22.0, 0.0)],
            Stroke::new(2.0, ink),
        );
    }
    for row in 0..4 {
        let y = inner.top() + 30.0 + row as f32 * 5.0;
        let right = inner.right() - if row == 3 { 14.0 } else { 0.0 };
        ui.painter().line_segment(
            [egui::pos2(inner.left(), y), egui::pos2(right, y)],
            Stroke::new(2.0, line),
        );
    }
}

/// Two page thumbnails and the way into the PDF preview.
fn preview_card(window: &mut Window, ui: &mut Ui) {
    let frame = window.docproc_options().layout_frame();
    let mut open = None;
    widgets::card(ui, |ui| {
        let pages = window.preview_pages(ui.ctx());
        ui.horizontal(|ui| {
            widgets::micro_label(ui, "Pré-visualização", theme::palette(ui.ctx()).text_4);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{} página(s)", pages.len()))
                        .size(theme::CAPTION)
                        .color(theme::palette(ui.ctx()).accent),
                );
            });
        });
        ui.add_space(6.0);
        let width = ((ui.available_width() - 10.0) / 2.0).max(100.0);
        let height = width * frame.height / frame.width;
        ui.horizontal(|ui| {
            if pages.len() == 1 {
                ui.add_space(((ui.available_width() - width) / 2.0).max(0.0));
            }
            for (index, page) in pages.iter().take(2).enumerate() {
                let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), Sense::click());
                vn_ui::document::draw(ui.painter(), rect, page, &frame);
                if response.clicked() {
                    open = Some(index);
                }
            }
        });
        ui.add_space(8.0);
        if widgets::button(ui, "Abrir pré-visualização").clicked() {
            open = Some(0);
        }
    });
    if let Some(page) = open {
        window.docproc_preview = true;
        window.docproc_preview_page = page;
    }
}

/// The PDF preview modal: one page at a time, with navigation.
fn preview_modal(window: &mut Window, ctx: &egui::Context) {
    let frame = window.docproc_options().layout_frame();
    let paper = window.docproc_paper.label();
    let labels = vn_ui::labels::Labels {
        close: "fechar",
        ..vn_ui::labels::Labels::ENGLISH
    };
    let mut navigate: Option<isize> = None;
    let mut total = 0_usize;
    let mut page = 0_usize;
    let shown = vn_ui::modal::show_with(
        ctx,
        "docproc-preview",
        "Pré-visualização do PDF",
        vn_ui::modal::Size::width(900.0),
        &labels,
        |ui| {
            let requested = window.docproc_preview_page;
            let pages = window.preview_pages(ctx);
            total = pages.len();
            page = requested.min(total.saturating_sub(1));
            ui.horizontal(|ui| {
                if widgets::button_enabled(ui, "‹", page > 0).clicked() {
                    navigate = Some(-1);
                }
                widgets::caption(ui, &format!("{} / {}", page + 1, total));
                if widgets::button_enabled(ui, "›", page + 1 < total).clicked() {
                    navigate = Some(1);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    widgets::caption(ui, &format!("{paper} · {total} página(s) · layout do motor"));
                });
            });
            ui.add_space(8.0);
            let width = ui.available_width().min(430.0);
            let height = width * frame.height / frame.width;
            let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
            if let Some(page) = pages.get(page) {
                vn_ui::document::draw(ui.painter(), rect, page, &frame);
            }
        },
    );
    if shown.closed {
        window.docproc_preview = false;
    }
    if let Some(direction) = navigate
        && total > 0
    {
        let next = (page as isize + direction).clamp(0, total as isize - 1) as usize;
        window.docproc_preview_page = next;
    }
}

/// One of the editor's labelled rows, with the label in its own column.
fn editor_row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    let palette = theme::palette(ui.ctx());
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(LABEL_COLUMN, 26.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label(RichText::new(label).size(theme::CAPTION).color(palette.text_2));
            },
        );
        add(ui);
    });
}

/// A row action: a small square drawn from the theme, not the platform button.
fn row_button(ui: &mut Ui, glyph: &str) -> bool {
    let palette = theme::palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), Sense::click());
    let hot = response.hovered();
    ui.painter()
        .rect_filled(rect, 6.0, if hot { palette.surface_3 } else { palette.surface });
    ui.painter().rect_stroke(
        rect,
        6.0,
        Stroke::new(1.0, if hot { palette.accent } else { palette.border }),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(11.0),
        if hot { palette.accent } else { palette.text_2 },
    );
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.clicked()
}

/// The last component of a path, for a row.
fn file_name(value: &str) -> String {
    std::path::Path::new(value)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(value)
        .to_owned()
}
