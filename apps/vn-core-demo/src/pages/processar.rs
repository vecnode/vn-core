//! Processar: four steps, a preview, and the result of the last conversion.
//!
//! The page used to be three columns of controls with the action at the bottom, which is a
//! shape that makes a person scan every field to find the one that matters. It is now read
//! as a short sequence — the source, the document, the output, and the result — with the
//! preview beside it and the convert button where the eye lands first. Every control it had
//! is still here; only the order and the grouping changed.
//!
//! The preview is the same engine that writes the PDF: [`vn_doc::specimen::preview_pages`]
//! through the window's own metrics, so what the card shows is the layout the converter will
//! produce rather than a second drawing that agrees today.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::Path;

use egui::{Align2, Color32, FontId, Layout, Rect, RichText, Sense, Stroke, Ui, Vec2};

use crate::domain::docproc::SourcePreview;
use crate::domain::state::Load;
use vn_doc::{Orientation, Paper, Template, TextAlign};

use crate::action::Action;
use crate::theme;
use crate::widgets::{self, Column, Tone, slider, switch};
use crate::window::Window;
use crate::world::World;

/// The preview column's width, and the gap beside it.
const SIDE_WIDTH: f32 = 372.0;
const COLUMN_GAP: f32 = 20.0;

/// The width below which the page stacks instead of keeping the preview beside the steps.
const STACK_BELOW: f32 = 980.0;

/// Draw the page.
pub(super) fn show(window: &mut Window, ui: &mut Ui, world: &World) -> Vec<Action> {
    let mut actions = Vec::new();
    let inputs = inputs(window);
    action_bar(window, ui, world, &inputs, &mut actions);

    // A queue change is one read, not one per frame: the fingerprint is kept until the
    // person adds, removes or reorders a file.
    if window.docproc_dropped.is_empty() {
        window.docproc_source_key = None;
    } else {
        let key = queue_key(&window.docproc_dropped);
        if window.docproc_source_key != Some(key) {
            window.docproc_source_key = Some(key);
            actions.push(Action::PreviewSources {
                inputs: window.docproc_dropped.clone(),
            });
        }
    }
    let source = if window.docproc_dropped.is_empty() {
        None
    } else {
        world.docproc_source.ready()
    };

    if let Some(note) = window.docproc_drop_note.clone() {
        ui.add_space(8.0);
        widgets::caption(ui, &note);
    }

    ui.add_space(18.0);
    let total = ui.available_width();
    if total < STACK_BELOW {
        source_step(window, ui);
        ui.add_space(28.0);
        document_step(window, ui);
        ui.add_space(28.0);
        output_step(window, ui, source);
        ui.add_space(28.0);
        preview_step(window, ui, &world.docproc_source);
    } else {
        let main = (total - SIDE_WIDTH - COLUMN_GAP).max(420.0);
        // The two columns and their gap are the whole width; the layout's own item spacing
        // would add a second gap and push the preview past the window's right edge.
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(Vec2::new(main, 0.0), Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(main);
                ui.set_max_width(main);
                // A label in a horizontal row does not wrap by default, so one long
                // caption would widen the whole column and push the preview off the
                // page. The steps wrap; the controls keep their own sizes.
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                source_step(window, ui);
                ui.add_space(28.0);
                document_step(window, ui);
                ui.add_space(28.0);
                output_step(window, ui, source);
            });
            ui.add_space(COLUMN_GAP);
            ui.allocate_ui_with_layout(
                Vec2::new(SIDE_WIDTH, 0.0),
                Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(SIDE_WIDTH);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                    preview_step(window, ui, &world.docproc_source);
                },
            );
        });
    }

    ui.add_space(28.0);
    result(ui, world);

    if window.docproc_preview {
        preview_modal(window, ui.ctx(), source);
    }
    actions
}

/// A fingerprint of the queue, so one change is one source read.
fn queue_key(paths: &[String]) -> u64 {
    let mut hasher = DefaultHasher::new();
    paths.hash(&mut hasher);
    hasher.finish()
}

/// The files the button would convert: the queue, or the field when the queue is empty.
fn inputs(window: &Window) -> Vec<String> {
    let mut inputs = window.docproc_dropped.clone();
    if inputs.is_empty() {
        let typed = window.docproc_input.trim();
        if !typed.is_empty() {
            inputs.push(typed.to_owned());
        }
    }
    inputs
}

/// The strip above the steps: what would be converted, and the one button that does it.
fn action_bar(window: &mut Window, ui: &mut Ui, world: &World, inputs: &[String], actions: &mut Vec<Action>) {
    let palette = theme::palette(ui.ctx());
    let busy = matches!(world.docproc, Load::Loading);
    let ready = !inputs.is_empty() && !busy;
    let count = inputs.len();
    let noun = if count == 1 { "ficheiro" } else { "ficheiros" };
    let summary = if count == 0 {
        "Nenhum ficheiro na sequência".to_owned()
    } else {
        format!(
            "{count} {noun} · {} · {}",
            window.docproc_template.label(),
            window.docproc_paper.label()
        )
    };

    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                widgets::micro_label(ui, "A converter", palette.text_4);
                ui.add_space(2.0);
                ui.label(
                    RichText::new(summary)
                        .size(theme::FIGURE_ROW)
                        .strong()
                        .color(if ready { palette.text } else { palette.text_3 }),
                );
                ui.add_space(2.0);
                let output = if window.docproc_output_dir.trim().is_empty() {
                    "output/ ao lado do executável"
                } else {
                    window.docproc_output_dir.trim()
                };
                ui.label(
                    RichText::new(format!("Destino: {output}"))
                        .size(theme::CAPTION)
                        .color(palette.text_3),
                );
            });
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if widgets::primary_button_enabled(ui, "Converter em PDF", ready).clicked() {
                    let output = window.docproc_output_dir.trim().to_owned();
                    actions.push(Action::ConvertMarkdown {
                        inputs: inputs.to_vec(),
                        options: window.docproc_options(),
                        output: (!output.is_empty()).then_some(output),
                    });
                }
                if let Load::Ready(report) = &world.docproc
                    && widgets::button(ui, "Abrir pasta").clicked()
                {
                    actions.push(Action::OpenPath(report.folder.clone()));
                }
                if busy {
                    ui.spinner();
                    widgets::caption(ui, "A converter…");
                }
            });
        });
    });
}

/// Step one: the source queue, in reading order.
fn source_step(window: &mut Window, ui: &mut Ui) {
    let count = window.docproc_dropped.len();
    let hint = format!("{count} ficheiro{}", if count == 1 { "" } else { "s" });
    widgets::section(
        ui,
        "1 · Fonte",
        Some(&hint),
        Some("A ordem desta lista é a ordem do documento."),
    );

    widgets::card(ui, |ui| {
        if window.docproc_dropped.is_empty() {
            empty_queue(ui);
        } else {
            queue(ui, window);
        }

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            // The field shares the row with `Adicionar` and `limpar`; the reserve is their
            // measured width plus the gaps, not a guess that leaves one button outside the
            // card and widens the whole column under the preview beside it.
            let width = (ui.available_width() - 215.0).max(140.0);
            ui.add(
                egui::TextEdit::singleline(&mut window.docproc_input)
                    .hint_text("um ficheiro .md ou uma pasta")
                    .desired_width(width)
                    .margin(egui::Margin::symmetric(9, 5)),
            );
            if widgets::button(ui, "Adicionar").clicked() {
                let text = window.docproc_input.trim().to_owned();
                if !text.is_empty() && !window.docproc_dropped.contains(&text) {
                    window.docproc_dropped.push(text);
                    window.docproc_input.clear();
                }
            }
            if !window.docproc_dropped.is_empty()
                && widgets::button_with(
                    ui,
                    widgets::ButtonKind::Ghost,
                    Some(crate::icons::Icon::Trash),
                    "limpar",
                    true,
                )
                .clicked()
            {
                window.docproc_dropped.clear();
            }
        });
        ui.add_space(8.0);
        drop_strip(ui);
    });
}

/// The queue when it has something in it: a number, the file's name, and its actions.
fn queue(ui: &mut Ui, window: &mut Window) {
    let palette = theme::palette(ui.ctx());
    let mut up = None;
    let mut down = None;
    let mut remove = None;
    for (index, path) in window.docproc_dropped.iter().enumerate() {
        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), Sense::hover());
        if response.hovered() {
            ui.painter()
                .rect_filled(rect, theme::radius_small(), palette.surface_2);
        }
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(Vec2::new(8.0, 0.0)))
                .layout(Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.label(
                    RichText::new(format!("{:02}", index + 1))
                        .monospace()
                        .size(theme::CAPTION)
                        .color(palette.accent),
                );
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(file_name(path))
                            .size(theme::BODY_SMALL)
                            .color(palette.text_2),
                    )
                    .truncate(),
                )
                .on_hover_text(path);
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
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
            },
        );
        ui.add_space(4.0);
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
}

/// The queue when it is empty: one line saying what can go in it.
fn empty_queue(ui: &mut Ui) {
    let palette = theme::palette(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 54.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, theme::radius_small(), palette.surface_2);
    let mark = Rect::from_center_size(egui::pos2(rect.left() + 28.0, rect.center().y), Vec2::splat(20.0));
    crate::icons::draw(ui.painter(), mark, palette.text_4, crate::icons::Icon::Document);
    let text_at = |dy: f32| egui::pos2(rect.left() + 50.0, rect.center().y + dy);
    ui.painter().text(
        text_at(-9.0),
        Align2::LEFT_CENTER,
        "Nada na sequência",
        FontId::new(theme::BODY_SMALL, crate::fonts::semibold()),
        palette.text_2,
    );
    ui.painter().text(
        text_at(9.0),
        Align2::LEFT_CENTER,
        "Arrasta um .md para a faixa abaixo, ou escreve o caminho.",
        FontId::proportional(theme::CAPTION),
        palette.text_3,
    );
}

/// The dashed strip a file can be dropped on.
fn drop_strip(ui: &mut Ui) {
    let palette = theme::palette(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::hover());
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
}

/// Step two: the document's identity, the two templates, and the composition behind them.
fn document_step(window: &mut Window, ui: &mut Ui) {
    widgets::section(
        ui,
        "2 · Documento",
        Some(window.docproc_template.label()),
        Some("O modelo decide a forma; a composição ajusta o que ele escolheu."),
    );

    widgets::card(ui, |ui| {
        ui.horizontal_top(|ui| {
            let width = (ui.available_width() - 10.0) / 2.0;
            ui.allocate_ui_with_layout(Vec2::new(width, 0.0), Layout::top_down(egui::Align::Min), |ui| {
                widgets::field(ui, "Título", "título do documento", &mut window.docproc_title);
            });
            ui.add_space(12.0);
            ui.allocate_ui_with_layout(Vec2::new(width, 0.0), Layout::top_down(egui::Align::Min), |ui| {
                widgets::field(ui, "Autor", "autor", &mut window.docproc_author);
            });
        });
        ui.add_space(16.0);
        ui.columns(2, |columns| {
            for (index, template) in Template::ALL.into_iter().enumerate() {
                if template_tile(&mut columns[index], window, template) {
                    apply_template(window, template);
                }
            }
        });
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            let open = window.docproc_editor;
            if widgets::button_with(
                ui,
                widgets::ButtonKind::Ghost,
                Some(if open {
                    crate::icons::Icon::ChevronLeft
                } else {
                    crate::icons::Icon::ChevronRight
                }),
                if open {
                    "fechar a composição"
                } else {
                    "ajustar a composição"
                },
                true,
            )
            .clicked()
            {
                window.docproc_editor = !open;
            }
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::caption(
                    ui,
                    &format!(
                        "{} mm · {} pt · {}% · {}",
                        window.docproc_margin,
                        window.docproc_font,
                        window.docproc_leading,
                        window.docproc_align.label()
                    ),
                );
            });
        });
        if window.docproc_editor {
            ui.add_space(14.0);
            ui.separator();
            ui.add_space(14.0);
            composition(ui, window);
        }
    });
}

/// Take a template's own numbers into the controls, so the editor starts from what was picked.
fn apply_template(window: &mut Window, template: Template) {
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

/// The composition: the type, the measure and the air, two controls to a row.
fn composition(ui: &mut Ui, window: &mut Window) {
    // The two columns are different controls, not one table: a wider gutter keeps a label
    // from reading as the end of the slider beside it.
    let spacing = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = 24.0;
    ui.columns(2, |columns| {
        slider(
            &mut columns[0],
            "Margem",
            &mut window.docproc_margin,
            15,
            35,
            " mm",
        );
        slider(
            &mut columns[1],
            "Entre pontos",
            &mut window.docproc_item_gap,
            0,
            12,
            " pt",
        );
        columns[0].add_space(14.0);
        columns[1].add_space(14.0);

        let mut font = u16::from(window.docproc_font);
        if slider(&mut columns[0], "Corpo", &mut font, 9, 14, " pt") {
            window.docproc_font = u8::try_from(font).unwrap_or(window.docproc_font);
        }
        slider(
            &mut columns[1],
            "Entre parágrafos",
            &mut window.docproc_paragraph_gap,
            0,
            16,
            " pt",
        );
        columns[0].add_space(14.0);
        columns[1].add_space(14.0);

        let mut leading = window.docproc_leading;
        if slider(&mut columns[0], "Entrelinha", &mut leading, 130, 180, "%") {
            window.docproc_leading = leading;
        }
        slider(
            &mut columns[1],
            "Antes de títulos",
            &mut window.docproc_heading_before,
            0,
            36,
            " pt",
        );
        columns[0].add_space(14.0);
        columns[1].add_space(14.0);

        slider(
            &mut columns[0],
            "Escala dos títulos",
            &mut window.docproc_heading_scale,
            80,
            130,
            "%",
        );
        slider(
            &mut columns[1],
            "Corpo do código",
            &mut window.docproc_mono_scale,
            80,
            130,
            "%",
        );
        columns[0].add_space(14.0);
        columns[1].add_space(14.0);

        let palette = theme::palette(columns[0].ctx());
        columns[0].label(
            RichText::new("Alinhamento")
                .size(theme::BODY_SMALL)
                .color(palette.text_2),
        );
        columns[0].add_space(7.0);
        columns[0].horizontal_wrapped(|ui| {
            // The two columns' 24-point gutter is not the gap between four chips: at that
            // spacing the fourth label wraps inside its own button.
            ui.spacing_mut().item_spacing.x = 6.0;
            for align in TextAlign::ALL {
                if widgets::chip(ui, window.docproc_align == align, align.label()).clicked() {
                    window.docproc_align = align;
                }
            }
        });
    });
    ui.spacing_mut().item_spacing.x = spacing;
    ui.add_space(16.0);
    ui.separator();
    ui.add_space(12.0);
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
    ui.add_space(6.0);
    widgets::caption(
        ui,
        match window.docproc_template {
            Template::Report => {
                "Documento de trabalho: capa com moldura, índice paginado e secções numeradas."
            }
            Template::Folio => "Ensaio e artigo: uma coluna, sem capa, o título no topo da primeira página.",
        },
    );
}

/// Step three: paper, links, the page furniture, and where the files go.
fn output_step(window: &mut Window, ui: &mut Ui, source: Option<&SourcePreview>) {
    let count = window.preview_pages(ui.ctx(), source).len();
    let hint = format!("{count} página(s)");
    widgets::section(
        ui,
        "3 · PDF e saída",
        Some(&hint),
        Some("O que o PDF leva além do texto, e onde fica."),
    );

    widgets::card(ui, |ui| {
        let palette = theme::palette(ui.ctx());
        ui.horizontal_wrapped(|ui| {
            widgets::micro_label(ui, "Papel", palette.text_4);
            for paper in [Paper::A4, Paper::Letter] {
                if widgets::chip(ui, window.docproc_paper == paper, paper.label()).clicked() {
                    window.docproc_paper = paper;
                }
            }
            ui.add_space(18.0);
            widgets::micro_label(ui, "Orientação", palette.text_4);
            for orientation in [Orientation::Portrait, Orientation::Landscape] {
                if widgets::chip(ui, window.docproc_orientation == orientation, orientation.label()).clicked()
                {
                    window.docproc_orientation = orientation;
                }
            }
        });
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            widgets::micro_label(ui, "Ligações", palette.text_4);
            if widgets::chip(ui, window.docproc_black_links, "pretas").clicked() {
                window.docproc_black_links = true;
            }
            if widgets::chip(ui, !window.docproc_black_links, "azuis").clicked() {
                window.docproc_black_links = false;
            }
            ui.add_space(18.0);
            widgets::micro_label(ui, "Página", palette.text_4);
            if switch(ui, window.docproc_page_numbers, "n.º") {
                window.docproc_page_numbers = !window.docproc_page_numbers;
            }
            if switch(ui, window.docproc_page_total, "«3 de 12»") {
                window.docproc_page_total = !window.docproc_page_total;
            }
            if switch(ui, window.docproc_header, "cabeçalho") {
                window.docproc_header = !window.docproc_header;
            }
        });
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if switch(ui, window.docproc_clickable_links, "links clicáveis") {
                window.docproc_clickable_links = !window.docproc_clickable_links;
            }
            if switch(ui, window.docproc_open_after, "abrir no fim") {
                window.docproc_open_after = !window.docproc_open_after;
            }
        });
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(12.0);
        widgets::field(
            ui,
            "Saída",
            "output/ ao lado do executável",
            &mut window.docproc_output_dir,
        );
        widgets::footnote(
            ui,
            "O Markdown é convertido nesta janela: sem pandoc, sem TeX e sem contentor. Se o \
             Windows recusar a pasta, a janela pergunta onde os guardar.",
        );
    });
}

/// The preview column: the page the conversion would write, and the way into all of them.
fn preview_step(window: &mut Window, ui: &mut Ui, state: &Load<SourcePreview>) {
    let frame = window.docproc_options().layout_frame();
    let source = state.ready();
    let mut open: Option<usize> = None;
    let mut navigate: Option<isize> = None;
    let pages = window.preview_pages(ui.ctx(), source).len();
    let error = window.preview_error().map(str::to_owned);
    let shown = window.docproc_preview_page.min(pages.saturating_sub(1));
    let hint = match state {
        Load::Ready(_) => format!("{pages} página(s) · documento"),
        Load::Loading => "a ler o documento…".to_owned(),
        _ => format!("{pages} página(s) · exemplo"),
    };
    widgets::section(ui, "Pré-visualização", Some(&hint), None);

    widgets::card(ui, |ui| {
        if let Some(error) = &error {
            widgets::accented_card(ui, Tone::Warn, |ui| {
                ui.label(
                    RichText::new("Não consegui pré-visualizar este documento")
                        .size(theme::BODY)
                        .strong(),
                );
                widgets::caption(ui, error);
                widgets::caption(
                    ui,
                    "A conversão pode ainda funcionar; o Markdown é que não foi lido para a \
                     pré-visualização.",
                );
            });
            return;
        }
        let width = (ui.available_width() - 4.0).clamp(140.0, 280.0);
        let height = width * frame.height / frame.width;
        ui.vertical_centered(|ui| {
            let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
            if let Some(page) = window.preview_pages(ui.ctx(), source).get(shown) {
                vn_ui::document::draw(ui.painter(), rect, page, &frame);
            }
            // A hairline around the sheet, so a white page on a white card still has an edge.
            ui.painter().rect_stroke(
                rect,
                2.0,
                Stroke::new(1.0, theme::palette(ui.ctx()).border_2),
                egui::StrokeKind::Inside,
            );
            if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                open = Some(shown);
            }
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if widgets::button_enabled(ui, "‹", shown > 0).clicked() {
                navigate = Some(-1);
            }
            widgets::caption(ui, &format!("{} / {pages}", shown + 1));
            if widgets::button_enabled(ui, "›", shown + 1 < pages).clicked() {
                navigate = Some(1);
            }
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button(ui, "Ver todas").clicked() {
                    open = Some(shown);
                }
                if !window.docproc_dropped.is_empty() && widgets::button(ui, "Atualizar").clicked() {
                    window.docproc_source_key = None;
                }
            });
        });
        ui.add_space(10.0);
        match state {
            Load::Ready(source) => {
                widgets::caption(
                    ui,
                    &format!(
                        "{} ficheiro(s) do teu documento, pelo mesmo motor que escreve o PDF.",
                        source.files
                    ),
                );
                if let Some(note) = &source.note {
                    ui.add_space(4.0);
                    widgets::caption(ui, note);
                }
            }
            Load::Loading => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    widgets::caption(ui, "A ler o Markdown…");
                });
            }
            Load::Failed(reason) => {
                widgets::caption(ui, reason);
            }
            Load::Unknown => {
                widgets::caption(
                    ui,
                    "Documento de exemplo. Ao juntares um ficheiro, esta coluna passa a mostrar \
                     o teu Markdown com o papel, a margem e o corpo que vais converter.",
                );
            }
        }
    });

    if let Some(direction) = navigate
        && pages > 0
    {
        let next = (shown as isize + direction).clamp(0, pages as isize - 1) as usize;
        window.docproc_preview_page = next;
    }
    if let Some(page) = open {
        window.docproc_preview = true;
        window.docproc_preview_page = page;
    }
}

/// What the last conversion produced, under the steps.
fn result(ui: &mut Ui, world: &World) {
    match &world.docproc {
        Load::Unknown => {}
        Load::Loading => {
            ui.horizontal(|ui| {
                ui.spinner();
                widgets::caption(ui, "A converter…");
            });
        }
        Load::Failed(reason) => {
            widgets::section(ui, "Resultado", Some("falhou"), None);
            widgets::accented_card(ui, Tone::Danger, |ui| {
                ui.label(RichText::new("A conversão falhou").size(theme::BODY).strong());
                widgets::caption(ui, reason);
            });
        }
        Load::Ready(report) => {
            let hint = format!(
                "{} ficheiro(s) · {} aviso(s)",
                report.files.len(),
                report.warnings
            );
            widgets::section(ui, "Resultado", Some(&hint), None);
            widgets::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        widgets::micro_label(ui, "Saída", theme::palette(ui.ctx()).text_4);
                        widgets::path(ui, &report.folder);
                    });
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        widgets::caption(ui, &hint);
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
            });
        }
    }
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
            if selected { palette.accent } else { palette.border },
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
    let (rect, _) = ui.allocate_exact_size(Vec2::new(44.0, 60.0), Sense::hover());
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
        let frame = Rect::from_min_size(inner.min, Vec2::new(inner.width(), 17.0));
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
                inner.left_top() + Vec2::new(6.0, 7.0),
                inner.left_top() + Vec2::new(20.0, 7.0),
            ],
            Stroke::new(2.0, ink),
        );
    } else {
        ui.painter().line_segment(
            [inner.left_top(), inner.left_top() + Vec2::new(22.0, 0.0)],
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

/// The PDF preview modal: one page at a time, with navigation.
fn preview_modal(window: &mut Window, ctx: &egui::Context, source: Option<&SourcePreview>) {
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
            let pages = window.preview_pages(ctx, source);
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
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    widgets::caption(ui, &format!("{paper} · {total} página(s) · layout do motor"));
                });
            });
            ui.add_space(8.0);
            let width = ui.available_width().min(430.0);
            let height = width * frame.height / frame.width;
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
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

/// A row action: a small square drawn from the theme, not the platform button.
fn row_button(ui: &mut Ui, glyph: &str) -> bool {
    let palette = theme::palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), Sense::click());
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
    Path::new(value)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(value)
        .to_owned()
}
