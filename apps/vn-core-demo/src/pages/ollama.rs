//! IA: the conversation, the model, and the Ollama endpoint beside it.
//!
//! The page is two columns. On the left the transcript takes the height, the composer is
//! pinned under it and the turns grow upwards from there; on the right the Ollama facts —
//! the endpoint, the model list and the download field — sit in one column, so the page is
//! a place to talk rather than a form with a chat box at the bottom.
//!
//! Under [`PANEL_MIN_CONTENT`] the right column would squeeze the transcript below a
//! readable measure, so it folds into a button in the page header and the same panel opens
//! as a window. The composer keeps the model picker either way, so nothing about the
//! conversation becomes unreachable on a small window.
//!
//! A tool call is drawn as a row inside the turn that asked for it. The runner does not
//! call tools yet — [`crate::domain::state::ChatTurn::tools`] is filled by the worker when it
//! does — so the rows appear only once there is something to show, and the page never
//! invents one.
//!
//! An answer is Markdown, and it is drawn as blocks rather than as the bytes the model
//! typed: [`vn_ui::markdown`] owns the block-by-block paint, so a fenced command gets a
//! code block with its language and a copy button instead of three backticks. The parse
//! happens on every frame while a turn is writing, which is what lets an open fence appear
//! as the code block it is becoming.

use egui::text::LayoutJob;
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Label, Layout, Margin, Rect, RichText, Sense, Stroke,
    TextFormat, Ui, Vec2,
};

use crate::chat::Stream;
use crate::domain::state::{AiStatus, ChatRole, ChatTurn, ModelInfo};

use crate::action::Action;
use crate::fonts;
use crate::icons::{self, Icon};
use crate::theme;
use crate::widgets::{self, ButtonKind, Tone};
use crate::window::Window;
use crate::world::World;

/// The widest the transcript gets: about eighty-five characters at [`theme::BODY`].
const TRANSCRIPT_MAX: f32 = 660.0;

/// The Ollama column's width.
pub const PANEL_WIDTH: f32 = 360.0;

/// The gap between the transcript and the panel.
const COLUMN_GAP: f32 = 20.0;

/// The narrowest page content that holds a readable transcript beside the panel.
///
/// Below this the panel folds into the page header. The page and the header both ask
/// [`panel_inline`], so they cannot disagree about which of the two is showing.
pub const PANEL_MIN_CONTENT: f32 = 940.0;

/// The floor under the space the composer is given, so the bar cannot be squeezed away.
const COMPOSER_FLOOR: f32 = 116.0;

/// The id the composer's field is focused under, so an opener can hand it the cursor.
const COMPOSER_ID: &str = "vn-ai-composer";

/// The three questions the page exists for. Clicking one writes it into the composer.
const OPENERS: [(&str, &str, &str); 3] = [
    (
        "O que está a correr?",
        "processos, portas e há quanto tempo",
        "O que está a correr agora?",
    ),
    (
        "O que ocupa espaço?",
        "as pastas maiores em downloads/ e na biblioteca",
        "O que ocupa mais espaço em downloads/ e na biblioteca?",
    ),
    (
        "O que diz este log?",
        "o registo da aplicação, filtrado pelo módulo",
        "O que diz o registo da aplicação nas últimas horas?",
    ),
];

/// Whether a page this wide can show the panel beside the transcript.
#[must_use]
pub fn panel_inline(content: f32) -> bool {
    content >= PANEL_MIN_CONTENT
}

/// Ollama, the models and the conversation.
pub fn ai(window: &mut Window, ui: &mut Ui, world: &World) -> Vec<Action> {
    let mut actions = Vec::new();
    let width = ui.available_width();
    let inline = panel_inline(width);
    // The page takes the rest of the viewport: the chrome's scroll area then has nothing
    // left to scroll, and the composer cannot drift off the bottom of the page.
    let height = ui.available_height().max(420.0);
    let chat_width = if inline {
        (width - PANEL_WIDTH - COLUMN_GAP).max(320.0)
    } else {
        width
    };

    ui.spacing_mut().item_spacing.x = 0.0;
    ui.horizontal_top(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(chat_width, height), Sense::hover());
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                chat(window, ui, world, &mut actions);
            },
        );
        if inline {
            ui.add_space(COLUMN_GAP);
            ui.allocate_ui_with_layout(
                Vec2::new(PANEL_WIDTH, height),
                Layout::top_down(Align::Min),
                |ui| panel(window, ui, world, &mut actions),
            );
        }
    });

    // A window too narrow for the column still has a door to it. The panel is the same
    // function in both places, so the two cannot drift.
    if !inline && window.ollama_open {
        let mut open = true;
        let ctx = ui.ctx().clone();
        egui::Window::new("Ollama")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(PANEL_WIDTH + 24.0)
            .anchor(Align2::RIGHT_TOP, Vec2::new(-24.0, 96.0))
            .show(&ctx, |ui| {
                ui.set_width(PANEL_WIDTH);
                panel(window, ui, world, &mut actions);
            });
        window.ollama_open = open;
    }

    actions
}

/// The transcript, the thinking line, the composer and its note — one column.
fn chat(window: &mut Window, ui: &mut Ui, world: &World, actions: &mut Vec<Action>) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let total = ui.available_height();
    let note_h = 20.0;
    let reserved = window.ai_composer.max(COMPOSER_FLOOR);
    // Two gaps surround the composer, and a point of slack keeps the page's own scroll
    // area from growing a bar for a rounding error.
    let transcript_h = (total - reserved - note_h - 24.0).max(96.0);

    // A scroll area is the one container that *claims* the height it is given instead of
    // shrinking to its content: `auto_shrink([false, false])` with `max_height` fills the
    // transcript band, so the composer lands at the bottom of the page rather than under
    // the last turn.
    let mut area = egui::ScrollArea::vertical()
        .id_salt("vn-ai-transcript")
        .max_height(transcript_h)
        .auto_shrink([false, false]);
    if !world.ai.chat.is_empty() {
        area = area.stick_to_bottom(true);
    }
    area.show(ui, |ui| transcript(window, ui, world, actions));

    ui.add_space(8.0);
    let measured = ui.scope(|ui| composer(window, ui, world, actions)).inner;
    window.ai_composer = measured;

    ui.add_space(8.0);
    note(ui, world);
}

/// The turns, or the welcome when there are none.
fn transcript(window: &mut Window, ui: &mut Ui, world: &World, actions: &mut Vec<Action>) {
    let width = ui.available_width().min(TRANSCRIPT_MAX);
    ui.set_max_width(width);

    if world.ai.chat.is_empty() {
        let height = ui.available_height();
        let lead = ((height - 300.0) * 0.5).clamp(8.0, 150.0);
        match &world.ai.status {
            AiStatus::Unknown => {
                ui.add_space(lead.max(24.0));
                ui.horizontal(|ui| {
                    ui.spinner();
                    widgets::caption(ui, "A perguntar ao Ollama…");
                });
            }
            AiStatus::Off { reason } => {
                ui.add_space(lead.max(8.0));
                offline(ui, reason, actions);
            }
            AiStatus::Ready { .. } => {
                ui.add_space(lead);
                welcome(window, ui);
            }
        }
        return;
    }

    if let AiStatus::Off { reason } = &world.ai.status {
        offline(ui, reason, actions);
        ui.add_space(14.0);
    }
    for (index, turn) in world.ai.chat.turns().iter().enumerate() {
        draw_turn(ui, turn, world, index);
        ui.add_space(20.0);
    }
    if let Some(stream) = world.ai.chat.stream() {
        draw_stream(ui, stream, world);
    }
    ui.add_space(4.0);
}

/// The turn being written: what the model is thinking, what it asked for, and what it has
/// said so far.
fn draw_stream(ui: &mut Ui, stream: &Stream, world: &World) {
    let model = if stream.model.is_empty() {
        world.active_model().unwrap_or("modelo")
    } else {
        stream.model.as_str()
    };
    stream_meta(ui, model, "a escrever");

    if !stream.thinking.trim().is_empty() {
        ui.add_space(8.0);
        thinking(ui, &stream.thinking, true);
    }
    for tool in &stream.tools {
        ui.add_space(8.0);
        tool_row(ui, tool);
    }
    ui.add_space(8.0);
    if stream.text.is_empty() && stream.tools.is_empty() && stream.thinking.trim().is_empty() {
        ui.horizontal(|ui| {
            ui.spinner();
            widgets::caption(ui, "O modelo está a pensar…");
        });
        return;
    }
    if !stream.text.is_empty() {
        // A block cursor is what says "this sentence is still being written"; it is not
        // part of the turn, which replaces this view when the stream ends. The text is
        // parsed as Markdown on every frame, so an open fence is drawn as the code block
        // it is becoming rather than as three backticks and a wall of text.
        let mut text = stream.text.clone();
        text.push('▍');
        let blocks = vn_ui::markdown::parse(&text);
        vn_ui::markdown::document(ui, &blocks);
    }
}

/// The line above a turn: who is writing, and how it is going.
fn stream_meta(ui: &mut Ui, model: &str, state: &str) {
    let palette = theme::palette(ui.ctx());
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
        ui.painter().circle_filled(rect.center(), 3.0, palette.accent);
        ui.add_space(2.0);
        ui.label(
            RichText::new(model)
                .size(theme::MICRO)
                .monospace()
                .color(palette.text_3),
        );
        ui.label(RichText::new("·").size(theme::MICRO).color(palette.text_4));
        ui.label(RichText::new(state).size(theme::MICRO).color(palette.text_4));
    });
    ui.add_space(5.0);
}

/// The model's reasoning: live while it writes, behind a toggle once the turn is done.
fn thinking(ui: &mut Ui, text: &str, live: bool) {
    let palette = theme::palette(ui.ctx());
    egui::Frame::new()
        .fill(palette.surface_2)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(theme::radius())
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                widgets::micro_label(ui, "a pensar", palette.text_4);
                if live {
                    ui.spinner();
                }
            });
            ui.add_space(4.0);
            ui.add(
                Label::new(text_job(text, theme::CAPTION, 1.55, palette.text_3))
                    .wrap()
                    .selectable(true),
            );
        });
}
/// What the page says before the first question.
fn welcome(window: &mut Window, ui: &mut Ui) {
    let palette = theme::palette(ui.ctx());
    ui.label(
        RichText::new("A conversa ainda não começou")
            .size(theme::SECTION_TITLE)
            .strong()
            .color(palette.text),
    );
    ui.add_space(6.0);
    ui.add(
        Label::new(
            RichText::new(
                "O modelo responde a partir das ferramentas desta janela — os processos, o \
                 disco, o registo — e não de memória.",
            )
            .size(theme::BODY)
            .color(palette.text_3),
        )
        .wrap(),
    );
    ui.add_space(22.0);
    for (title, detail, prompt) in OPENERS {
        opener(ui, title, detail, prompt, window);
        ui.add_space(10.0);
    }
}

/// One of the three questions: a row that writes itself into the composer.
fn opener(ui: &mut Ui, title: &str, detail: &str, prompt: &str, window: &mut Window) {
    let palette = theme::palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 56.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let fill = if hovered {
            palette.surface_2
        } else {
            palette.surface
        };
        let border = if hovered {
            palette.accent_border
        } else {
            palette.border
        };
        ui.painter().rect(
            rect,
            theme::radius(),
            fill,
            Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
        let text_at = |dy: f32| egui::pos2(rect.left() + 12.0, rect.top() + dy);
        ui.painter().text(
            text_at(10.0),
            Align2::LEFT_TOP,
            title,
            FontId::new(theme::BODY_SMALL, fonts::semibold()),
            palette.text,
        );
        ui.painter().text(
            text_at(30.0),
            Align2::LEFT_TOP,
            detail,
            FontId::proportional(theme::CAPTION),
            palette.text_3,
        );
        let arrow = Rect::from_center_size(
            egui::pos2(rect.right() - 18.0, rect.center().y),
            Vec2::splat(14.0),
        );
        icons::draw(ui.painter(), arrow, palette.text_4, Icon::ChevronRight);
    }
    if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        window.chat_input = prompt.to_owned();
        ui.memory_mut(|memory| memory.request_focus(egui::Id::unique(COMPOSER_ID)));
    }
}

/// One turn: a bubble on the right for the person, prose and its tools for the model.
fn draw_turn(ui: &mut Ui, turn: &ChatTurn, world: &World, index: usize) {
    match turn.role {
        ChatRole::User => user_turn(ui, turn),
        ChatRole::Assistant | ChatRole::System => assistant_turn(ui, turn, world, index),
    }
}

fn user_turn(ui: &mut Ui, turn: &ChatTurn) {
    let palette = theme::palette(ui.ctx());
    let max = (ui.available_width() * 0.78).max(140.0);
    // The bubble is as wide as its words, up to the measure: laying the galley out here
    // is what lets the frame hug the text instead of filling the column.
    let mut job = prose(&turn.text, palette.text);
    job.wrap.max_width = (max - 26.0).max(80.0);
    let galley = ui.painter().layout_job(job);
    let width = galley.size().x + 26.0;
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        egui::Frame::new()
            .fill(palette.surface)
            .stroke(Stroke::new(1.0, palette.border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(13, 8))
            .show(ui, |ui| {
                ui.set_width(width - 26.0);
                ui.add(Label::new(galley).selectable(true));
            });
    });
}

fn assistant_turn(ui: &mut Ui, turn: &ChatTurn, world: &World, index: usize) {
    let palette = theme::palette(ui.ctx());
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
        let dot = if turn.role == ChatRole::System {
            palette.slate
        } else {
            palette.accent
        };
        ui.painter().circle_filled(rect.center(), 3.0, dot);
        ui.add_space(2.0);
        let model = turn
            .model
            .as_deref()
            .or_else(|| world.active_model())
            .unwrap_or("modelo");
        ui.label(
            RichText::new(model)
                .size(theme::MICRO)
                .monospace()
                .color(palette.text_3),
        );
        if let Some(clock) = clock(&turn.at) {
            ui.label(RichText::new("·").size(theme::MICRO).color(palette.text_4));
            ui.label(RichText::new(clock).size(theme::MICRO).color(palette.text_4));
        }
    });
    ui.add_space(5.0);
    if let Some(reasoning) = turn.thinking.as_deref().filter(|text| !text.trim().is_empty()) {
        egui::CollapsingHeader::new(
            RichText::new("pensamento")
                .size(theme::MICRO)
                .color(palette.text_4),
        )
        .id_salt(("vn-ai-thinking", index))
        .default_open(false)
        .show(ui, |ui| {
            ui.add(
                Label::new(text_job(reasoning, theme::CAPTION, 1.55, palette.text_3))
                    .wrap()
                    .selectable(true),
            );
        });
        ui.add_space(4.0);
    }
    if !turn.text.is_empty() {
        let blocks = vn_ui::markdown::parse(&turn.text);
        vn_ui::markdown::document(ui, &blocks);
    }
    for line in &turn.tools {
        ui.add_space(8.0);
        tool_row(ui, line);
    }
}

/// The time of a turn, when the stamp carries one: `2026-12-09T17:24:11Z` is `17:24`.
fn clock(at: &str) -> Option<&str> {
    let time = at.get(11..16)?;
    time.contains(':').then_some(time)
}

/// A tool the turn called, as one line inside that turn.
fn tool_row(ui: &mut Ui, line: &str) {
    let palette = theme::palette(ui.ctx());
    egui::Frame::new()
        .fill(palette.surface)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(11, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                ui.painter().rect(
                    rect,
                    CornerRadius::same(5),
                    palette.tool_bg,
                    Stroke::new(1.0, palette.tool_border),
                    egui::StrokeKind::Inside,
                );
                icons::draw(ui.painter(), rect.shrink(4.0), palette.tool, Icon::Plug);
                ui.add_space(2.0);
                ui.add(
                    Label::new(
                        RichText::new(line)
                            .size(theme::MONO)
                            .monospace()
                            .color(palette.text_2),
                    )
                    .wrap(),
                );
            });
        });
}

/// The Ollama endpoint is not answering: the reason and the next action.
fn offline(ui: &mut Ui, reason: &str, actions: &mut Vec<Action>) {
    widgets::accented_card(ui, Tone::Warn, |ui| {
        ui.label(
            RichText::new("O Ollama não está a responder")
                .size(theme::BODY)
                .strong(),
        );
        widgets::caption(ui, reason);
        widgets::caption(
            ui,
            "Abre a aplicação do Ollama no sistema e tenta outra vez; a janela não a inicia \
             por ti.",
        );
        ui.add_space(8.0);
        if widgets::button(ui, "Tentar outra vez").clicked() {
            actions.push(Action::AiRefresh);
        }
    });
}

/// The composer: the field, what the model can do, the model, and send.
fn composer(window: &mut Window, ui: &mut Ui, world: &World, actions: &mut Vec<Action>) -> f32 {
    let palette = theme::palette(ui.ctx());
    let width = ui.available_width().min(TRANSCRIPT_MAX);
    let model = world.active_model();
    let enabled = world.ai.status.is_up() && model.is_some() && !world.ai.busy;
    let hint = if world.ai.busy {
        "Aguarda a resposta…"
    } else if enabled {
        "Pergunta o que está a correr, o que ocupa espaço, ou o que diz um log…"
    } else {
        "Sem modelo — o Ollama não está a responder"
    };

    let response = egui::Frame::new()
        .fill(palette.surface)
        .stroke(Stroke::new(1.0, palette.border_2))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.set_width((width - 28.0).max(80.0));
            ui.spacing_mut().item_spacing.y = 0.0;
            let edit = ui.add_enabled(
                enabled,
                egui::TextEdit::multiline(&mut window.chat_input)
                    .id(egui::Id::unique(COMPOSER_ID))
                    .hint_text(hint)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .frame(egui::Frame::NONE)
                    .margin(Margin::symmetric(1, 2)),
            );
            let enter = enabled
                && edit.has_focus()
                && ui.input(|input| input.key_pressed(egui::Key::Enter) && !input.modifiers.shift);
            if enter {
                send(window, world, actions);
            }
            // One height for every control in the bar, so a button, the model and the send
            // circle sit on one line instead of each on its own.
            ui.add_space(10.0);
            ui.spacing_mut().interact_size.y = 30.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                capability(ui, world);
                if !world.ai.chat.turns().is_empty()
                    && widgets::button_with(ui, ButtonKind::Ghost, None, "limpar conversa", true).clicked()
                {
                    actions.push(Action::AiReset);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if world.ai.busy {
                        if stop_button(ui).clicked() {
                            actions.push(Action::AiStop);
                        }
                    } else {
                        let ready = enabled && !window.chat_input.trim().is_empty();
                        if send_button(ui, ready).clicked() {
                            send(window, world, actions);
                        }
                    }
                    model_picker(ui, world, actions);
                });
            });
        });
    response.response.rect.height()
}

/// Send what is in the composer, to the model the composer names.
fn send(window: &mut Window, world: &World, actions: &mut Vec<Action>) {
    let text = window.chat_input.trim().to_owned();
    if text.is_empty() {
        return;
    }
    let Some(model) = world.active_model() else {
        return;
    };
    actions.push(Action::AiChat {
        model: model.to_owned(),
        message: text,
    });
    window.chat_input.clear();
}

/// What the chosen model can do, in the tool's colour rather than the accent's.
fn capability(ui: &mut Ui, world: &World) {
    let palette = theme::palette(ui.ctx());
    let (label, foreground, fill, border) = match world.active_model() {
        None => ("sem modelo", palette.text_3, palette.surface_3, palette.border),
        Some(name) => {
            let tools = world
                .models()
                .iter()
                .any(|candidate| candidate.name == name && candidate.tools);
            if tools {
                (
                    "com ferramentas",
                    palette.tool,
                    palette.tool_bg,
                    palette.tool_border,
                )
            } else {
                (
                    "sem ferramentas",
                    palette.warn,
                    palette.warn_bg,
                    palette.warn_border,
                )
            }
        }
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(theme::radius_small())
        .inner_margin(Margin::symmetric(7, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                icons::inline(ui, Icon::Plug, 11.0, foreground);
                ui.label(RichText::new(label).size(theme::MICRO).color(foreground));
            });
        });
}

/// The model the next turn uses, and the menu that changes it.
fn model_picker(ui: &mut Ui, world: &World, actions: &mut Vec<Action>) {
    let Some(name) = world.active_model() else {
        return;
    };
    let palette = theme::palette(ui.ctx());
    let font = FontId::new(theme::MONO, egui::FontFamily::Monospace);
    let measured = ui
        .painter()
        .layout_no_wrap(name.to_owned(), font, palette.text_2)
        .size()
        .x;
    let width = (measured + 44.0).clamp(120.0, 300.0);
    ui.scope(|ui| {
        // egui paints a menu button from its own grey defaults; the suite's face is the
        // surface with a hairline. The scope is the model picker's, so nothing else moves.
        let widgets = &mut ui.style_mut().visuals.widgets;
        widgets.inactive.weak_bg_fill = palette.surface;
        widgets.hovered.weak_bg_fill = palette.surface_2;
        widgets.active.weak_bg_fill = palette.surface_3;
        widgets.inactive.bg_stroke = Stroke::new(1.0, palette.border);
        widgets.hovered.bg_stroke = Stroke::new(1.0, palette.border_2);
        widgets.active.bg_stroke = Stroke::new(1.0, palette.accent);

        egui::ComboBox::from_id_salt("vn-ai-model")
            .selected_text(
                RichText::new(name)
                    .size(theme::MONO)
                    .monospace()
                    .color(palette.text_2),
            )
            .width(width)
            // A popup reads its style from the context rather than from the scope, so the
            // card has to be handed over explicitly; otherwise its rows are toolkit grey.
            .popup_style(egui::style::StyleModifier::new(move |style| {
                style.visuals.window_fill = palette.surface;
                style.visuals.window_stroke = Stroke::new(1.0, palette.border);
                style.visuals.popup_shadow = egui::epaint::Shadow {
                    offset: [0, 10],
                    blur: 28,
                    spread: 0,
                    color: Color32::from_black_alpha(38),
                };
                style.visuals.widgets.inactive.weak_bg_fill = palette.surface;
                style.visuals.widgets.hovered.weak_bg_fill = palette.surface_2;
                style.visuals.widgets.active.weak_bg_fill = palette.surface_3;
            }))
            .show_ui(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for model in world.models() {
                    let selected = model.name == name;
                    if ui
                        .selectable_label(
                            selected,
                            RichText::new(&model.name).size(theme::BODY_SMALL).monospace(),
                        )
                        .clicked()
                    {
                        actions.push(Action::AiSelectModel(model.name.clone()));
                    }
                }
            });
    });
}

/// While the model writes, the send circle is the one control that can do something.
fn stop_button(ui: &mut Ui) -> egui::Response {
    let palette = theme::palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    ui.painter().circle_filled(rect.center(), 15.0, palette.accent);
    ui.painter().rect_filled(
        Rect::from_center_size(rect.center(), Vec2::splat(9.0)),
        CornerRadius::same(2),
        palette.accent_fg,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Parar a resposta")
}

/// A circular arrow: the one thing the composer does.
fn send_button(ui: &mut Ui, enabled: bool) -> egui::Response {
    let palette = theme::palette(ui.ctx());
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(30.0), sense);
    let fill = if enabled {
        palette.accent
    } else {
        palette.surface_3
    };
    ui.painter().circle_filled(rect.center(), 15.0, fill);
    if !enabled {
        ui.painter()
            .circle_stroke(rect.center(), 15.0, Stroke::new(1.0, palette.border));
    }
    let colour = if enabled {
        palette.accent_fg
    } else {
        palette.text_4
    };
    let stroke = Stroke::new(1.8, colour);
    let centre = rect.center();
    ui.painter().line_segment(
        [centre + Vec2::new(0.0, 5.0), centre + Vec2::new(0.0, -4.5)],
        stroke,
    );
    ui.painter().line_segment(
        [centre + Vec2::new(-4.0, -0.5), centre + Vec2::new(0.0, -4.5)],
        stroke,
    );
    ui.painter().line_segment(
        [centre + Vec2::new(4.0, -0.5), centre + Vec2::new(0.0, -4.5)],
        stroke,
    );
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// The line under the composer: how to send, and which endpoint will answer.
fn note(ui: &mut Ui, world: &World) {
    let palette = theme::palette(ui.ctx());
    let host = match &world.ai.status {
        AiStatus::Ready { host, .. } => host.as_str(),
        _ => world.settings.ollama.host.as_str(),
    };
    // The counts sit where the question was typed: how much conversation there is, and
    // what it has cost. Both are Ollama's own numbers, not an estimate.
    let questions = world.ai.chat.questions();
    let right = if questions == 0 {
        host.to_owned()
    } else {
        let noun = if questions == 1 { "turno" } else { "turnos" };
        format!(
            "{questions} {noun} · {} tokens",
            thousands(world.ai.chat.tokens())
        )
    };
    ui.set_max_width(ui.available_width().min(TRANSCRIPT_MAX));
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Enter envia · Shift+Enter muda de linha")
                .size(theme::MICRO)
                .color(palette.text_4),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(right)
                    .size(theme::MICRO)
                    .monospace()
                    .color(palette.text_4),
            );
        });
    });
}

/// A count with the thin thousands a Portuguese page reads by: `1 284`, not `1284`.
fn thousands(value: u64) -> String {
    let digits = value.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (len - index).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(digit);
    }
    out
}

/// The Ollama column: the endpoint, the models, and the download field.
fn panel(window: &mut Window, ui: &mut Ui, world: &World, actions: &mut Vec<Action>) {
    let palette = theme::palette(ui.ctx());
    egui::Frame::new()
        .fill(palette.surface)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(theme::radius())
        .inner_margin(Margin::symmetric(18, 16))
        .show(ui, |ui| {
            ui.set_width(PANEL_WIDTH - 36.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            endpoint(ui, world, actions);
            divider(ui);
            models(ui, world, actions);
            divider(ui);
            download(window, ui, world, actions);
            privacy(ui);
        });
}

/// A hairline between two sections, with the air the panel needs around it.
fn divider(ui: &mut Ui) {
    let palette = theme::palette(ui.ctx());
    ui.add_space(14.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, palette.border);
    ui.add_space(14.0);
}

/// The endpoint, its state, and the refresh.
fn endpoint(ui: &mut Ui, world: &World, actions: &mut Vec<Action>) {
    let palette = theme::palette(ui.ctx());
    ui.horizontal(|ui| {
        widgets::micro_label(ui, "Ollama", palette.text_4);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            match &world.ai.status {
                AiStatus::Ready { .. } => widgets::pill(ui, "ligado", Tone::Ok),
                AiStatus::Off { .. } => widgets::pill(ui, "desligado", Tone::Slate),
                AiStatus::Unknown => widgets::pill(ui, "a perguntar", Tone::Slate),
            }
        });
    });

    match &world.ai.status {
        AiStatus::Unknown => {
            ui.horizontal(|ui| {
                ui.spinner();
                widgets::caption(ui, "A perguntar ao endpoint…");
            });
        }
        AiStatus::Off { reason } => {
            widgets::caption(ui, reason);
            widgets::caption(
                ui,
                "Abre a aplicação do Ollama no sistema; a janela não a inicia por ti.",
            );
            if widgets::button_with(
                ui,
                ButtonKind::Secondary,
                Some(Icon::Refresh),
                "Tentar outra vez",
                true,
            )
            .clicked()
            {
                actions.push(Action::AiRefresh);
            }
        }
        AiStatus::Ready { host, models } => {
            widgets::path(ui, host);
            let ready = models.iter().filter(|model| model.tools).count();
            let total = models.len();
            let noun = if total == 1 { "modelo" } else { "modelos" };
            widgets::caption(ui, &format!("{total} {noun} · {ready} com ferramentas"));
            if widgets::button_with(ui, ButtonKind::Ghost, Some(Icon::Refresh), "Atualizar", true).clicked() {
                actions.push(Action::AiRefresh);
            }
        }
    }
}

/// The models the endpoint reported, and the one the conversation uses.
fn models(ui: &mut Ui, world: &World, actions: &mut Vec<Action>) {
    let palette = theme::palette(ui.ctx());
    widgets::micro_label(ui, "Modelo", palette.text_4);
    widgets::caption(ui, "Só os modelos com ferramentas conseguem chamar o sistema.");
    ui.add_space(2.0);

    if world.models().is_empty() {
        widgets::caption(ui, "Não há modelos instalados. Descarrega um abaixo.");
        return;
    }
    let selected = world.active_model();
    for model in world.models() {
        if model_row(ui, model, selected == Some(model.name.as_str())) {
            actions.push(Action::AiSelectModel(model.name.clone()));
        }
    }
}

/// One model: the whole row is the target, and the check marks the one in use.
fn model_row(ui: &mut Ui, model: &ModelInfo, selected: bool) -> bool {
    let palette = theme::palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::click());
    if ui.is_rect_visible(rect) {
        if selected {
            ui.painter()
                .rect_filled(rect, theme::radius_small(), palette.accent_bg);
        } else if response.hovered() {
            ui.painter()
                .rect_filled(rect, theme::radius_small(), palette.surface_2);
        }
        let mut left = rect.left() + 8.0;
        if selected {
            let check = Rect::from_min_size(egui::pos2(left, rect.center().y - 6.0), Vec2::splat(12.0));
            icons::draw(ui.painter(), check, palette.accent, Icon::Check);
        }
        left += 21.0;
        // A model that can call tools says so where it is chosen: the tag is a capability,
        // which is the one thing the tool colour is for.
        let mut right = rect.right() - 8.0;
        if model.tools {
            let tag = Rect::from_center_size(egui::pos2(right - 6.0, rect.center().y), Vec2::splat(11.0));
            icons::draw(ui.painter(), tag, palette.tool, Icon::Plug);
            right -= 20.0;
        }
        let name_rect = Rect::from_min_max(egui::pos2(left, rect.top()), egui::pos2(right, rect.bottom()));
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(name_rect)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.add(
                    Label::new(
                        RichText::new(&model.name)
                            .size(theme::MONO)
                            .monospace()
                            .color(if selected { palette.text } else { palette.text_2 }),
                    )
                    .truncate(),
                );
            },
        );
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if model.tools {
            format!("{} · pode chamar ferramentas", model.name)
        } else {
            model.name.clone()
        })
        .clicked()
}

/// Pull a model by name.
fn download(window: &mut Window, ui: &mut Ui, world: &World, actions: &mut Vec<Action>) {
    let palette = theme::palette(ui.ctx());
    widgets::micro_label(ui, "Descarregar", palette.text_4);
    ui.add_space(2.0);
    let width = ui.available_width();
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut window.pull_input)
                .hint_text("llama3.2")
                .desired_width((width - 104.0).max(80.0))
                .margin(Margin::symmetric(8, 5)),
        );
        let ready = !window.pull_input.trim().is_empty();
        if widgets::button_enabled(ui, "Descarregar", ready).clicked() {
            actions.push(Action::AiPull(window.pull_input.trim().to_owned()));
            window.pull_input.clear();
        }
    });
    if let Some(pulling) = &world.ai.pulling {
        ui.horizontal(|ui| {
            ui.spinner();
            widgets::caption(ui, &format!("a descarregar {pulling}…"));
        });
    }
}

/// The page's one promise about the machine, in the panel's last line.
fn privacy(ui: &mut Ui) {
    let palette = theme::palette(ui.ctx());
    ui.add_space(10.0);
    ui.horizontal_top(|ui| {
        icons::inline(ui, Icon::Lock, 12.0, palette.text_3);
        ui.add_space(2.0);
        ui.label(
            RichText::new("Só liga a 127.0.0.1. A conversa não sai desta máquina.")
                .size(theme::MICRO)
                .color(palette.text_4),
        );
    });
}

/// Body text with the leading the conversation column was measured against.
fn prose(text: &str, colour: Color32) -> LayoutJob {
    text_job(text, theme::BODY, 1.55, colour)
}

/// A paragraph at any size, with the leading given as a multiple of the size.
fn text_job(text: &str, size: f32, leading: f32, colour: Color32) -> LayoutJob {
    LayoutJob::single_section(
        text.to_owned(),
        TextFormat {
            font_id: FontId::proportional(size),
            color: colour,
            line_height: Some(size * leading),
            ..Default::default()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_folds_exactly_below_the_measure_it_needs() {
        assert!(!panel_inline(PANEL_MIN_CONTENT - 1.0));
        assert!(panel_inline(PANEL_MIN_CONTENT));
    }

    #[test]
    fn a_count_reads_in_thousands() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1284), "1 284");
        assert_eq!(thousands(1_284_000), "1 284 000");
    }

    #[test]
    fn a_clock_is_read_only_when_the_stamp_carries_one() {
        // A stamp that is not `YYYY-MM-DDTHH:MM…` shows no time rather than a made-up one.
        assert_eq!(clock("2026-12-09T17:21:00Z"), Some("17:21"));
        assert_eq!(clock("17:21"), None);
        assert_eq!(clock(""), None);
    }

    #[test]
    fn a_sent_turn_carries_the_model_the_composer_showed() {
        // The composer names a model; the runner has to answer with that one, not with
        // whatever the settings file happens to say.
        use crate::domain::state::{AiStatus, ModelInfo};
        let mut world = World::default();
        world.ai.status = AiStatus::Ready {
            host: "http://127.0.0.1:11434".to_owned(),
            models: vec![ModelInfo {
                name: "glm-4.7-flash:latest".to_owned(),
                tools: true,
            }],
        };
        let context = egui::Context::default();
        let mut window = Window::new(&context, &world, vn_shell::logs::Logs::new(None));
        window.chat_input = "  O que está a correr?  ".to_owned();
        let mut actions = Vec::new();
        send(&mut window, &world, &mut actions);
        assert_eq!(
            actions,
            vec![Action::AiChat {
                model: "glm-4.7-flash:latest".to_owned(),
                message: "O que está a correr?".to_owned(),
            }]
        );
        assert!(window.chat_input.is_empty(), "the composer kept the sent text");

        // With no model there is nothing to send to, and nothing is sent.
        let empty = World::default();
        window.chat_input = "Olá".to_owned();
        let mut actions = Vec::new();
        send(&mut window, &empty, &mut actions);
        assert!(actions.is_empty());
    }
}
