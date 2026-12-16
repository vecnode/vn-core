//! IA: the conversation, the model, and the panel beside it.
//!
//! The conversation owns the page: no heading, the transcript takes the height, the composer
//! is pinned under it and the turns grow upwards from there, at whatever width the window has.
//! The Ollama facts and the code editor are a right-hand panel at the chat's own height,
//! opened from `Ollama e código` at the chat's top right and closed by its chevron; the column
//! takes its width from the chat and gives it back.
//!
//! The panel has one tab to begin with, `Ollama`; opening a code block from an answer adds
//! `Código`, a [`vn_ui::code`] editor over the snippet. Closing the panel is one click and
//! the conversation keeps the whole page.
//!
//! A tool call is drawn as a card inside the turn that asked for it. The model proposes,
//! the person presses `Executar` or `Recusar`, and only then does the worker run anything:
//! the page draws the outcome the worker reports, and never invents one. The model pills
//! say what a model *declares*, not that a tool has run.
//!
//! An answer is Markdown, and it is drawn as blocks rather than as the bytes the model
//! typed: [`vn_ui::markdown`] owns the block-by-block paint, so a fenced command gets a
//! code block with its language, a copy button and a way into the editor instead of three
//! backticks. The parse happens on every frame while a turn is writing, which is what lets
//! an open fence appear as the code block it is becoming.

use egui::text::LayoutJob;
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Label, Layout, Margin, Rect, RichText, Sense, Stroke,
    TextFormat, Ui, Vec2,
};

use crate::chat::Stream;
use crate::domain::state::{AiStatus, ChatRole, ChatTurn, ModelInfo, ToolCallView, ToolOutcome};

use crate::action::Action;
use crate::fonts;
use crate::icons::{self, Icon};
use crate::theme;
use crate::widgets::{self, ButtonKind, Tone};
use crate::window::{AiTab, Window};
use crate::world::World;

/// The narrowest the conversation may get while the panel is open.
///
/// Below this the panel would be a sliver and the chat a column of three words a line, so
/// the panel closes instead of squeezing the page; the button opens it again when the
/// window has room for both.
const CHAT_MIN: f32 = 420.0;

/// The dock's width when it is showing beside the conversation.
pub const PANEL_WIDTH: f32 = 380.0;

/// The two tabs' height.
const DOCK_HEADER: f32 = 44.0;

/// The floor under the space the composer is given, so the bar cannot be squeezed away.
const COMPOSER_FLOOR: f32 = 116.0;

/// The strip above the transcript: the one control the conversation itself needs.
///
/// It is a row rather than a floating circle because a circle at the top right sat on top of
/// the first message of every conversation; a row gives the button a place of its own and
/// still leaves the chat the page's whole width.
const CHAT_BAR: f32 = 34.0;

/// The id the composer's field is focused under, so an opener can hand it the cursor.
const COMPOSER_ID: &str = "vn-ai-composer";

/// The three questions the page exists for. Clicking one writes it into the composer.
const OPENERS: [(&str, &str, &str); 3] = [
    (
        "A script to list processes",
        "PowerShell, ready to adapt on this machine",
        "Write a PowerShell script that lists processes by memory, largest first.",
    ),
    (
        "Explain an error",
        "paste the message and context",
        "Explain this error and what I should check first:",
    ),
    (
        "Review a snippet",
        "bring code and ask for a review",
        "Review this snippet and point out what may fail:",
    ),
];

/// Ollama, the models and the conversation, over the whole page.
///
/// The conversation is the page: it takes the width and the height it is given, minus the
/// panel when the panel is open. The panel is docked to the right edge at the chat's own
/// height — not a floating window — and the round button at the chat's top right opens it;
/// the panel's chevron closes it and gives the width back.
pub fn ai(window: &mut Window, ui: &mut Ui, world: &World) -> Vec<Action> {
    let mut actions = Vec::new();
    // The page takes the rest of the viewport: the chrome's scroll area then has nothing
    // left to scroll, and the composer cannot drift off the bottom of the page.
    let height = ui.available_height().max(320.0);
    let width = ui.available_width();
    let mut panel_width = if window.ai_dock_open {
        PANEL_WIDTH.min((width - CHAT_MIN).max(0.0))
    } else {
        0.0
    };
    if window.ai_dock_open && panel_width <= 0.0 {
        window.ai_dock_open = false;
        panel_width = 0.0;
    }
    let chat_width = (width - panel_width).max(0.0);
    ui.spacing_mut().item_spacing.x = 0.0;
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(chat_width, height),
            Layout::top_down(Align::Min),
            |ui| chat(window, ui, world, &mut actions),
        );
        if panel_width > 0.0 {
            ui.allocate_ui_with_layout(
                Vec2::new(panel_width, height),
                Layout::top_down(Align::Min),
                |ui| dock(window, ui, world, &mut actions, height),
            );
        }
    });
    actions
}
/// The transcript, the thinking line, the composer and its note: the whole column.
fn chat(window: &mut Window, ui: &mut Ui, world: &World, actions: &mut Vec<Action>) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let total_height = ui.available_height();
    let note_h = 20.0;
    let reserved = window.ai_composer.max(COMPOSER_FLOOR);
    // The bar, two gaps around the composer, and a point of slack for a rounding error.
    let transcript_h = (total_height - reserved - note_h - CHAT_BAR - 44.0).max(96.0);

    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::button_with(ui, ButtonKind::Ghost, Some(Icon::Spark), "Ollama and code", true)
                .clicked()
            {
                window.ai_dock_open = !window.ai_dock_open;
            }
        });
    });
    ui.add_space(2.0);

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

    ui.add_space(10.0);
    let measured = ui.scope(|ui| composer(window, ui, world, actions)).inner;
    window.ai_composer = measured;

    ui.add_space(10.0);
    note(ui, world);
}
/// The turns, or the welcome when there are none.
fn transcript(window: &mut Window, ui: &mut Ui, world: &World, actions: &mut Vec<Action>) {
    ui.set_max_width(ui.available_width());

    if world.ai.chat.is_empty() {
        let height = ui.available_height();
        let lead = ((height - 300.0) * 0.5).clamp(8.0, 150.0);
        match &world.ai.status {
            AiStatus::Unknown => {
                ui.add_space(lead.max(24.0));
                ui.horizontal(|ui| {
                    ui.spinner();
                    widgets::caption(ui, "Asking Ollama…");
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
        draw_turn(window, ui, turn, world, index, actions);
        ui.add_space(20.0);
    }
    if let Some(stream) = world.ai.chat.stream() {
        draw_stream(ui, stream, world, actions);
    }
    ui.add_space(4.0);
}

/// The turn being written: what the model is thinking, what it asked for, and what it has
/// said so far.
fn draw_stream(ui: &mut Ui, stream: &Stream, world: &World, actions: &mut Vec<Action>) {
    let model = if stream.model.is_empty() {
        world.active_model().unwrap_or("model")
    } else {
        stream.model.as_str()
    };
    stream_meta(ui, model, "writing");

    if !stream.thinking.trim().is_empty() {
        ui.add_space(8.0);
        thinking(ui, &stream.thinking, true);
    }
    for tool in &stream.tools {
        ui.add_space(8.0);
        tool_card(ui, tool, None, actions, false);
    }
    ui.add_space(8.0);
    if stream.is_empty() {
        ui.horizontal(|ui| {
            ui.spinner();
            widgets::caption(ui, "The model is thinking…");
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
                widgets::micro_label(ui, "thinking", palette.text_4);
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
        RichText::new("The conversation has not started")
            .size(theme::SECTION_TITLE)
            .strong()
            .color(palette.text),
    );
    ui.add_space(6.0);
    ui.add(
        Label::new(
            RichText::new(
                "The model runs on this machine's Ollama and can ask for tools to inspect the system, files and bibliography. Each call is a proposal: it runs only when you press Run. A code block can open in the editor beside it.",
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
fn draw_turn(
    window: &mut Window,
    ui: &mut Ui,
    turn: &ChatTurn,
    world: &World,
    index: usize,
    actions: &mut Vec<Action>,
) {
    match turn.role {
        ChatRole::User => user_turn(ui, turn),
        ChatRole::Assistant | ChatRole::System => {
            assistant_turn(window, ui, turn, world, index, actions);
        }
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

fn assistant_turn(
    window: &mut Window,
    ui: &mut Ui,
    turn: &ChatTurn,
    world: &World,
    index: usize,
    actions: &mut Vec<Action>,
) {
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
            .unwrap_or("model");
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
        if !turn.text.trim().is_empty() {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button_with(ui, ButtonKind::Ghost, None, "copy", true).clicked() {
                    ui.ctx().copy_text(turn.text.clone());
                }
            });
        }
    });
    ui.add_space(5.0);
    if let Some(reasoning) = turn.thinking.as_deref().filter(|text| !text.trim().is_empty()) {
        egui::CollapsingHeader::new(RichText::new("thinking").size(theme::MICRO).color(palette.text_4))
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
        // `abrir` is reported through the closure rather than drawn by the page: a code
        // block already knows its language and its own text, and the dock needs exactly
        // those two things. A second block opened in the same frame wins, which is what a
        // single click can produce.
        let mut opened: Option<(Option<String>, String)> = None;
        vn_ui::markdown::document_with(ui, &blocks, &mut |language, text| {
            opened = Some((language.map(str::to_owned), text.to_owned()));
        });
        if let Some((language, text)) = opened {
            window.open_snippet(language.as_deref(), &text);
        }
        let links = vn_ui::markdown::links(&blocks);
        if !links.is_empty() {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                for (text, url) in links.iter().take(8) {
                    if widgets::button_with(ui, ButtonKind::Ghost, Some(Icon::External), text, true)
                        .on_hover_text(url)
                        .clicked()
                    {
                        actions.push(Action::OpenUrl(url.clone()));
                    }
                }
            });
        }
    }
    for call in &turn.tools {
        ui.add_space(8.0);
        tool_card(ui, call, Some(index), actions, !world.ai.busy);
    }
}

/// The time of a turn, when the stamp carries one: `2026-12-09T17:24:11Z` is `17:24`.
fn clock(at: &str) -> Option<&str> {
    let time = at.get(11..16)?;
    time.contains(':').then_some(time)
}

/// One tool call: what the model asked for, and what the person did about it.
///
/// A pending call is the only place the page can start work, so it is the one card with
/// buttons: `Executar` sends the call to the worker and `Recusar` records that it will not
/// run. Once decided, the card keeps the arguments and folds the result away, because the
/// transcript is a record and not a control panel.
fn tool_card(
    ui: &mut Ui,
    call: &ToolCallView,
    turn: Option<usize>,
    actions: &mut Vec<Action>,
    can_run: bool,
) {
    let palette = theme::palette(ui.ctx());
    let pending = call.is_pending();
    let running = call.running;
    let (state, state_tone) = match &call.outcome {
        None if running => ("running", Tone::Accent),
        None if !can_run && turn.is_some() => ("running", Tone::Accent),
        None => ("waiting", Tone::Warn),
        Some(ToolOutcome::Done(_)) => ("done", Tone::Ok),
        Some(ToolOutcome::Failed(_)) => ("failed", Tone::Danger),
        Some(ToolOutcome::Denied) => ("denied", Tone::Slate),
        Some(ToolOutcome::Cancelled) => ("cancelled", Tone::Slate),
    };
    let (_, _, border) = widgets::colours(state_tone, &palette);
    egui::Frame::new()
        .fill(if pending { palette.warn_bg } else { palette.surface })
        .stroke(Stroke::new(1.0, if pending { border } else { palette.border }))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(13, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                ui.painter().rect(
                    rect,
                    CornerRadius::same(5),
                    palette.tool_bg,
                    Stroke::new(1.0, palette.tool_border),
                    egui::StrokeKind::Inside,
                );
                icons::draw(ui.painter(), rect.shrink(4.0), palette.tool, Icon::Plug);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(&call.name)
                            .size(theme::BODY_SMALL)
                            .monospace()
                            .strong()
                            .color(palette.text),
                    );
                    widgets::caption(
                        ui,
                        if pending {
                            "The model wants to run this tool."
                        } else {
                            "Tool requested by the model."
                        },
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if running {
                        if widgets::button(ui, "Cancel").clicked() {
                            actions.push(Action::CancelTool);
                        }
                    } else if pending && turn.is_some() && can_run {
                        if widgets::primary_button(ui, "Run").clicked() {
                            actions.push(Action::RunTool {
                                name: call.name.clone(),
                                arguments: call.arguments.clone(),
                            });
                        }
                        if widgets::button(ui, "Deny").clicked() {
                            actions.push(Action::DenyTool {
                                name: call.name.clone(),
                                arguments: call.arguments.clone(),
                            });
                        }
                    } else {
                        widgets::pill(ui, state, state_tone);
                    }
                });
            });
            ui.add_space(8.0);
            egui::Frame::new()
                .fill(palette.surface_2)
                .stroke(Stroke::new(1.0, palette.border))
                .corner_radius(theme::radius_small())
                .inner_margin(Margin::symmetric(9, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        Label::new(
                            RichText::new(&call.arguments)
                                .size(theme::MONO)
                                .monospace()
                                .color(palette.text_2),
                        )
                        .wrap()
                        .selectable(true),
                    );
                });
            if let Some(outcome) = &call.outcome {
                ui.add_space(6.0);
                match outcome {
                    ToolOutcome::Done(result) => {
                        egui::CollapsingHeader::new(
                            RichText::new("result").size(theme::MICRO).color(palette.text_4),
                        )
                        .id_salt(("vn-tool-result", turn, &call.name, &call.arguments))
                        .default_open(false)
                        .show(ui, |ui| {
                            ui.add(
                                Label::new(
                                    RichText::new(result)
                                        .size(theme::CAPTION)
                                        .monospace()
                                        .color(palette.text_2),
                                )
                                .wrap()
                                .selectable(true),
                            );
                            if widgets::button_with(ui, ButtonKind::Ghost, None, "copy", true).clicked() {
                                ui.ctx().copy_text(result.clone());
                            }
                        });
                    }
                    ToolOutcome::Failed(reason) => {
                        widgets::caption(ui, reason);
                    }
                    ToolOutcome::Denied => {
                        widgets::caption(ui, "Not run.");
                    }
                    ToolOutcome::Cancelled => {
                        widgets::caption(ui, "Cancelled mid-way.");
                    }
                }
            }
        });
}

/// The Ollama endpoint is not answering: the reason and the next action.
fn offline(ui: &mut Ui, reason: &str, actions: &mut Vec<Action>) {
    widgets::accented_card(ui, Tone::Warn, |ui| {
        ui.label(
            RichText::new("Ollama is not responding")
                .size(theme::BODY)
                .strong(),
        );
        widgets::caption(ui, reason);
        widgets::caption(
            ui,
            "Open the Ollama app in the system and try again; the window does not start it for you.",
        );
        ui.add_space(8.0);
        if widgets::button(ui, "Try again").clicked() {
            actions.push(Action::AiRefresh);
        }
    });
}

/// The composer: the field, what the model can do, the model, and send.
fn composer(window: &mut Window, ui: &mut Ui, world: &World, actions: &mut Vec<Action>) -> f32 {
    let palette = theme::palette(ui.ctx());
    let width = ui.available_width();
    let model = world.active_model();
    let enabled = world.ai.status.is_up() && model.is_some() && !world.ai.busy;
    let hint = if world.ai.busy {
        "Waiting for the answer…"
    } else if enabled {
        "Ask a question, paste a code snippet, or request a script…"
    } else {
        "No model — Ollama is not responding"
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
                    && widgets::button_with(ui, ButtonKind::Ghost, None, "new conversation", true).clicked()
                {
                    actions.push(Action::SessionNew);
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
    let model = model.to_owned();
    let context = world
        .models()
        .iter()
        .find(|candidate| candidate.name == model)
        .and_then(|candidate| candidate.context);
    actions.push(Action::AiChat {
        model,
        message: text,
        context,
    });
    window.chat_input.clear();
}

/// What the chosen model declares it can do, in the tool's colour rather than the accent's.
///
/// `tools` is Ollama's own capability flag: the model can be given tools, and the page shows
/// a call with a decision. The pill never claims that a tool has already run.
fn capability(ui: &mut Ui, world: &World) {
    let palette = theme::palette(ui.ctx());
    let (label, foreground, fill, border) = match world.active_model() {
        None => ("no model", palette.text_3, palette.surface_3, palette.border),
        Some(name) => {
            let tools = world
                .models()
                .iter()
                .any(|candidate| candidate.name == name && candidate.tools);
            if tools {
                (
                    "declares tools",
                    palette.tool,
                    palette.tool_bg,
                    palette.tool_border,
                )
            } else {
                ("no tools", palette.warn, palette.warn_bg, palette.warn_border)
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
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Stop the response"));
    ui.painter().circle_filled(rect.center(), 15.0, palette.accent);
    ui.painter().rect_filled(
        Rect::from_center_size(rect.center(), Vec2::splat(9.0)),
        CornerRadius::same(2),
        palette.accent_fg,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Stop the response")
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
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, "Send the message"));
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
    // The counts sit where the question was typed: how much conversation there is, what the
    // model wrote, and how fast it wrote it. All of them are Ollama's own numbers.
    let questions = world.ai.chat.questions();
    let generated = world.ai.chat.generated();
    let total = world.ai.chat.tokens();
    let rate = world.ai.chat.tokens_per_second();
    let right = if questions == 0 {
        host.to_owned()
    } else {
        let noun = if questions == 1 { "turn" } else { "turns" };
        let mut text = format!("{questions} {noun} · {} tokens", thousands(generated));
        if let Some(rate) = rate {
            // A whole number for the usual desktop rate, one decimal for a slow one that
            // would otherwise round to a misleading "0 tok/s".
            let rate = if rate >= 10.0 {
                format!("{rate:.0}")
            } else {
                format!("{rate:.1}")
            };
            text.push_str(&format!(" · {rate} tok/s"));
        }
        text
    };
    let detail = (questions > 0).then(|| {
        format!(
            "{} tokens generated · {} in total (prompt + response)",
            thousands(generated),
            thousands(total)
        )
    });
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Enter sends · Shift+Enter adds a line")
                .size(theme::MICRO)
                .color(palette.text_4),
        );
        if questions > 0
            && widgets::button_with(ui, ButtonKind::Ghost, None, "copy conversation", true).clicked()
        {
            ui.ctx().copy_text(export(&world.ai.chat));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let response = ui.label(
                RichText::new(right)
                    .size(theme::MICRO)
                    .monospace()
                    .color(palette.text_4),
            );
            if let Some(detail) = detail {
                response.on_hover_text(detail);
            }
        });
    });
}

/// The conversation as Markdown, for the clipboard.
///
/// A chat that cannot leave the window is a chat that cannot be quoted, filed or handed to
/// someone else, so copying is a first-class action rather than a screenshot of the page.
fn export(chat: &crate::chat::Chat) -> String {
    let mut out = String::from("# Conversation\n\n");
    for turn in chat.turns() {
        let who = match turn.role {
            ChatRole::User => "Person".to_owned(),
            ChatRole::Assistant => turn.model.clone().unwrap_or_else(|| "Model".to_owned()),
            ChatRole::System => "System".to_owned(),
        };
        out.push_str(&format!("## {who}\n\n"));
        if !turn.text.trim().is_empty() {
            out.push_str(turn.text.trim());
            out.push_str("\n\n");
        }
        for call in &turn.tools {
            let state = match &call.outcome {
                None if call.running => "running",
                None => "waiting",
                Some(ToolOutcome::Done(_)) => "done",
                Some(ToolOutcome::Failed(_)) => "failed",
                Some(ToolOutcome::Denied) => "denied",
                Some(ToolOutcome::Cancelled) => "cancelled",
            };
            out.push_str(&format!(
                "> Tool `{}` ({state}): `{}`\n\n",
                call.name, call.arguments
            ));
        }
    }
    out
}

/// A count with the thousands separator an English page reads by: `1,284`, not `1284`.
fn thousands(value: u64) -> String {
    let digits = value.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (len - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// The dock: the tab strip, the collapse, and whichever tab is showing.
fn dock(window: &mut Window, ui: &mut Ui, world: &World, actions: &mut Vec<Action>, height: f32) {
    let palette = theme::palette(ui.ctx());
    egui::Frame::new()
        .fill(palette.surface)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(CornerRadius::ZERO)
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(height);
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.horizontal(|ui| {
                ui.add_space(2.0);
                if tab_button(ui, window.ai_tab == AiTab::Ollama, Icon::Spark, "Ollama").clicked() {
                    window.ai_tab = AiTab::Ollama;
                }
                if !window.ai_snippets.is_empty()
                    && tab_button(ui, window.ai_tab == AiTab::Code, Icon::Code, "Code").clicked()
                {
                    window.ai_tab = AiTab::Code;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(4.0);
                    if widgets::icon_button(ui, Icon::ChevronRight, "Collapse the panel", true).clicked() {
                        window.ai_dock_open = false;
                    }
                });
            });
            let (rule, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(rule, CornerRadius::ZERO, palette.border);
            // The strip packs its tabs with no gap; the tab's own content does not.
            ui.spacing_mut().item_spacing.x = 8.0;
            let body = (height - DOCK_HEADER).max(160.0);
            match window.ai_tab {
                AiTab::Ollama => ollama_tab(window, ui, world, actions, body),
                AiTab::Code => code_tab(window, ui, body),
            }
        });
}

/// One tab: an icon, a label, and an accent rule under the one that is showing.
fn tab_button(ui: &mut Ui, selected: bool, icon: Icon, label: &str) -> egui::Response {
    let palette = theme::palette(ui.ctx());
    let colour = if selected { palette.text } else { palette.text_3 };
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), FontId::proportional(theme::BODY_SMALL), colour);
    let width = galley.size().x + 48.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, DOCK_HEADER), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, label));
    if ui.is_rect_visible(rect) {
        if response.hovered() && !selected {
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, palette.surface_2);
        }
        let mark = Rect::from_min_size(
            egui::pos2(rect.left() + 13.0, rect.center().y - 7.0),
            Vec2::splat(14.0),
        );
        icons::draw(
            ui.painter(),
            mark,
            if selected { palette.accent } else { palette.text_3 },
            icon,
        );
        ui.painter().galley(
            egui::pos2(mark.right() + 8.0, rect.center().y - galley.size().y / 2.0),
            galley,
            colour,
        );
        if selected {
            let underline = Rect::from_min_max(
                egui::pos2(rect.left() + 9.0, rect.bottom() - 2.0),
                egui::pos2(rect.right() - 9.0, rect.bottom()),
            );
            ui.painter()
                .rect_filled(underline, CornerRadius::same(1), palette.accent);
        }
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The Ollama tab: the endpoint, the models, and the download field.
/// The conversations kept in `data/conversations.json`.
fn sessions(window: &mut Window, ui: &mut Ui, world: &World, actions: &mut Vec<Action>) {
    let palette = theme::palette(ui.ctx());
    ui.horizontal(|ui| {
        widgets::micro_label(ui, "Conversations", palette.text_4);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::button_with(ui, ButtonKind::Ghost, Some(Icon::Plus), "new", !world.ai.busy).clicked()
            {
                actions.push(Action::SessionNew);
            }
        });
    });
    if world.ai.sessions.is_empty() {
        widgets::caption(ui, "This conversation is saved when the window closes.");
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("vn-ai-sessions")
        .max_height(170.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for session in &world.ai.sessions {
                let selected = world.ai.current_session.as_deref() == Some(session.id.as_str());
                ui.horizontal(|ui| {
                    let title = short_title(&session.title);
                    let response = ui
                        .add_enabled_ui(!world.ai.busy, |ui| {
                            ui.selectable_label(
                                selected,
                                RichText::new(&title).size(theme::BODY_SMALL).color(if selected {
                                    palette.accent
                                } else {
                                    palette.text
                                }),
                            )
                        })
                        .inner;
                    if response.on_hover_text(&session.title).clicked() {
                        actions.push(Action::SessionOpen(session.id.clone()));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::icon_button(ui, Icon::Trash, "Delete the conversation", !world.ai.busy)
                            .clicked()
                        {
                            window.session_delete = Some(session.id.clone());
                        }
                    });
                });
                let noun = if session.turns == 1 { "turn" } else { "turns" };
                let meta = format!("{} {noun} · {}", session.turns, short_date(&session.updated));
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    widgets::caption(ui, &meta);
                });
                if window.session_delete.as_deref() == Some(session.id.as_str()) {
                    ui.horizontal(|ui| {
                        widgets::caption(ui, "Delete this conversation?");
                        if widgets::button(ui, "yes").clicked() {
                            actions.push(Action::SessionDelete(session.id.clone()));
                            window.session_delete = None;
                        }
                        if widgets::button(ui, "no").clicked() {
                            window.session_delete = None;
                        }
                    });
                }
                ui.add_space(4.0);
            }
        });
}

/// The model's window and how much of it the last prompt used.
fn context(ui: &mut Ui, world: &World) {
    let palette = theme::palette(ui.ctx());
    widgets::micro_label(ui, "Context", palette.text_4);
    let Some(name) = world.active_model() else {
        widgets::caption(ui, "No model chosen.");
        return;
    };
    let model = world.models().iter().find(|candidate| candidate.name == name);
    let declared = model.and_then(|model| model.context);
    let window = crate::domain::context::budget(declared);
    let used = world.ai.chat.last_prompt();
    let fraction = (used as f32 / window as f32).clamp(0.0, 1.0);
    widgets::meter(
        ui,
        fraction,
        "in the last prompt",
        &format!("{} / {}", thousands(used), thousands(window)),
    );
    if let Some(declared) = declared
        && declared > window
    {
        widgets::caption(
            ui,
            &format!(
                "The model declares {}; the window used is {}.",
                thousands(declared),
                thousands(window)
            ),
        );
    } else if declared.is_none() {
        widgets::caption(ui, "The model does not declare a window; using 8,192 tokens.");
    }
    if world.ai.trimmed > 0 {
        widgets::caption(
            ui,
            &format!("{} old message(s) were left out to fit.", world.ai.trimmed),
        );
    }
}

/// A session title that fits the panel row.
fn short_title(title: &str) -> String {
    let mut out: String = title.chars().take(38).collect();
    if title.chars().count() > 38 {
        out.push('…');
    }
    out
}

/// The date part of an ISO stamp, with the `T` read as a space.
fn short_date(at: &str) -> String {
    at.get(0..16).unwrap_or(at).replace('T', " ")
}

/// The Ollama tab: conversations, the endpoint, its models, the context and a download.
fn ollama_tab(window: &mut Window, ui: &mut Ui, world: &World, actions: &mut Vec<Action>, body: f32) {
    egui::ScrollArea::vertical()
        .id_salt("vn-ai-dock-ollama")
        .max_height(body)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(Margin::symmetric(16, 14))
                .show(ui, |ui| {
                    ui.set_width((PANEL_WIDTH - 34.0).max(220.0));
                    ui.spacing_mut().item_spacing.y = 8.0;
                    sessions(window, ui, world, actions);
                    divider(ui);
                    endpoint(ui, world, actions);
                    divider(ui);
                    models(ui, world, actions);
                    divider(ui);
                    context(ui, world);
                    divider(ui);
                    download(window, ui, world, actions);
                    privacy(ui);
                });
        });
}

/// The Code tab: the snippet the person opened, in an editor.
///
/// The text is editable. It is not a file and it is not saved: a snippet from an answer is
/// something to try, and the header says how many lines it has instead of pretending to be
/// a document.
fn code_tab(window: &mut Window, ui: &mut Ui, body: f32) {
    let palette = theme::palette(ui.ctx());
    if window.ai_snippets.is_empty() {
        ui.add_space(24.0);
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            ui.vertical(|ui| {
                widgets::empty(
                    ui,
                    "No snippet open",
                    "Use open on a code block in the conversation to bring it here.",
                );
            });
        });
        return;
    }
    if window.ai_snippet >= window.ai_snippets.len() {
        window.ai_snippet = window.ai_snippets.len() - 1;
    }
    let index = window.ai_snippet;
    let count = window.ai_snippets.len();
    let mut close: Option<usize> = None;
    let mut selected: Option<usize> = None;
    let mut copy: Option<String> = None;
    egui::Frame::new()
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width((PANEL_WIDTH - 28.0).max(220.0));
            let snippet = &window.ai_snippets[index];
            let lines = vn_ui::code::line_count(&snippet.code);
            ui.horizontal(|ui| {
                widgets::micro_label(ui, "Snippet", palette.text_4);
                let noun = if lines == 1 { "line" } else { "lines" };
                widgets::caption(
                    ui,
                    &format!(
                        "{} · {lines} {noun}",
                        vn_ui::code::Language::from_tag(&snippet.language).label()
                    ),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::button_with(ui, ButtonKind::Ghost, Some(Icon::Close), "close", true).clicked()
                    {
                        close = Some(index);
                    }
                    if widgets::button_with(ui, ButtonKind::Ghost, None, "copy", true).clicked() {
                        copy = Some(snippet.code.clone());
                    }
                });
            });
            ui.add_space(4.0);
            if count > 1 {
                ui.horizontal_wrapped(|ui| {
                    for (position, snippet) in window.ai_snippets.iter().enumerate() {
                        let label = format!(
                            "{} · {}",
                            position + 1,
                            vn_ui::code::Language::from_tag(&snippet.language).label()
                        );
                        if widgets::chip(ui, position == index, &label).clicked() {
                            selected = Some(position);
                        }
                    }
                });
                ui.add_space(4.0);
            }
        });
    if let Some(position) = selected {
        window.ai_snippet = position;
    }
    if let Some(text) = copy {
        ui.ctx().copy_text(text);
    }
    if let Some(position) = close {
        window.close_snippet(position);
        return;
    }
    let Some(snippet) = window.ai_snippets.get_mut(index) else {
        return;
    };
    let language = vn_ui::code::Language::from_tag(&snippet.language);
    let editor_height = (body - 74.0).max(120.0);
    ui.allocate_ui_with_layout(
        Vec2::new((PANEL_WIDTH - 20.0).max(220.0), editor_height),
        Layout::top_down(Align::Min),
        |ui| {
            vn_ui::code::editor(ui, &mut snippet.code, language);
        },
    );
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
                AiStatus::Ready { .. } => widgets::pill(ui, "connected", Tone::Ok),
                AiStatus::Off { .. } => widgets::pill(ui, "disconnected", Tone::Slate),
                AiStatus::Unknown => widgets::pill(ui, "probing", Tone::Slate),
            }
        });
    });

    match &world.ai.status {
        AiStatus::Unknown => {
            ui.horizontal(|ui| {
                ui.spinner();
                widgets::caption(ui, "Probing the endpoint…");
            });
        }
        AiStatus::Off { reason } => {
            widgets::caption(ui, reason);
            widgets::caption(
                ui,
                "Open the Ollama app in the system; the window does not start it for you.",
            );
            if widgets::button_with(ui, ButtonKind::Secondary, Some(Icon::Refresh), "Try again", true)
                .clicked()
            {
                actions.push(Action::AiRefresh);
            }
        }
        AiStatus::Ready { host, models } => {
            widgets::path(ui, host);
            let ready = models.iter().filter(|model| model.tools).count();
            let total = models.len();
            let noun = if total == 1 { "model" } else { "models" };
            widgets::caption(ui, &format!("{total} {noun} · {ready} with tools"));
            if widgets::button_with(ui, ButtonKind::Ghost, Some(Icon::Refresh), "Update", true).clicked() {
                actions.push(Action::AiRefresh);
            }
        }
    }
}

/// The models the endpoint reported, and the one the conversation uses.
fn models(ui: &mut Ui, world: &World, actions: &mut Vec<Action>) {
    let palette = theme::palette(ui.ctx());
    widgets::micro_label(ui, "Model", palette.text_4);
    widgets::caption(ui, "The icon marks models that declare the tools capability.");
    ui.add_space(2.0);

    if world.models().is_empty() {
        widgets::caption(ui, "No models installed. Download one below.");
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
            format!("{} · declares the tools capability", model.name)
        } else {
            model.name.clone()
        })
        .clicked()
}

/// Pull a model by name.
fn download(window: &mut Window, ui: &mut Ui, world: &World, actions: &mut Vec<Action>) {
    let palette = theme::palette(ui.ctx());
    widgets::micro_label(ui, "Download", palette.text_4);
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
        if widgets::button_enabled(ui, "Download", ready).clicked() {
            actions.push(Action::AiPull(window.pull_input.trim().to_owned()));
            window.pull_input.clear();
        }
    });
    if let Some(pulling) = &world.ai.pulling {
        ui.horizontal(|ui| {
            ui.spinner();
            widgets::caption(ui, &format!("downloading {pulling}…"));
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
            RichText::new("Connects only to 127.0.0.1. The conversation does not leave this machine.")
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
    fn a_count_reads_in_thousands() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1284), "1,284");
        assert_eq!(thousands(1_284_000), "1,284,000");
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
                context: Some(32_768),
            }],
        };
        let context = egui::Context::default();
        let mut window = Window::new(&context, &world);
        window.chat_input = "  What is running?  ".to_owned();
        let mut actions = Vec::new();
        send(&mut window, &world, &mut actions);
        assert_eq!(
            actions,
            vec![Action::AiChat {
                model: "glm-4.7-flash:latest".to_owned(),
                message: "What is running?".to_owned(),
                context: Some(32_768),
            }]
        );
        assert!(window.chat_input.is_empty(), "the composer kept the sent text");

        // With no model there is nothing to send to, and nothing is sent.
        let empty = World::default();
        window.chat_input = "Hello".to_owned();
        let mut actions = Vec::new();
        send(&mut window, &empty, &mut actions);
        assert!(actions.is_empty());
    }

    #[test]
    fn a_pending_tool_is_drawn_with_both_decisions() {
        use crate::chat::Delta;
        use crate::domain::state::{ChatRole, ChatTurn, ToolCallView};

        let mut world = World::default();
        world.ai.chat.push(ChatTurn {
            role: ChatRole::User,
            model: None,
            thinking: None,
            text: "How much memory does this computer have?".to_owned(),
            tools: Vec::new(),
            at: "2026-12-09T17:21:00Z".to_owned(),
        });
        world.ai.chat.apply(Delta::Started("m".to_owned()));
        world
            .ai
            .chat
            .apply(Delta::Tool("system_info".to_owned(), "{}".to_owned()));
        world.ai.chat.apply(Delta::Finished(ChatTurn {
            role: ChatRole::Assistant,
            model: Some("m".to_owned()),
            thinking: None,
            text: String::new(),
            tools: vec![ToolCallView::pending("system_info".to_owned(), "{}".to_owned())],
            at: "2026-12-09T17:21:01Z".to_owned(),
        }));

        let context = egui::Context::default();
        crate::fonts::install(&context);
        let mut window = Window::new(&context, &world);
        let mut painted = Vec::new();
        for _ in 0..2 {
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900.0, 700.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let _ = ai(&mut window, ui, &world);
                },
            );
            for clipped in &output.shapes {
                if let egui::Shape::Text(text) = &clipped.shape {
                    painted.push(text.galley.text().to_owned());
                }
            }
            output.textures_delta.clear();
        }
        let all = painted.join(" | ");
        assert!(all.contains("system_info"), "{all}");
        assert!(all.contains("Run"), "{all}");
        assert!(all.contains("Deny"), "{all}");
    }
}
