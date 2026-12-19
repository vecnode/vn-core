//! The worker's assistant side: model discovery and pulls, chat sessions and history, the
//! streaming turn loop, tool calls and the bibliography lookup.

#[cfg(feature = "net")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(feature = "net")]
use std::sync::{Arc, mpsc};
use std::thread;

#[cfg(feature = "net")]
use crate::domain::session::StoredSession;
#[cfg(feature = "net")]
use crate::domain::settings::AppConfig;
#[cfg(feature = "doc")]
use crate::domain::state::Load;
#[cfg(feature = "net")]
use crate::domain::state::{AiStatus, ChatTurn, ChatUsage, Tone, ToolOutcome};
#[cfg(feature = "net")]
use crate::domain::state::{ChatRole, ToolCallView};
#[cfg(feature = "net")]
use vn_core::output::LogEntry;

#[cfg(feature = "net")]
use crate::action::Action;
#[cfg(feature = "net")]
use crate::host::store;
#[cfg(feature = "doc")]
use crate::host::{bib, bibscan};
#[cfg(feature = "net")]
use crate::host::{ollama, sessions, tools};

use super::*;

impl State {
    #[cfg(feature = "net")]
    pub(crate) fn refresh_ai(&mut self) {
        let events = self.events.clone();
        let config = self.config.clone();
        thread::spawn(move || {
            let _ = fetch_ai(events, config);
        });
    }

    #[cfg(feature = "net")]
    pub(crate) fn pull_model(&mut self, name: String) {
        let events = self.events.clone();
        let config = self.config.clone();
        let _ = events.send(Event::AiPulling(Some(name.clone())));
        self.spawn_job(format!("Download {name}"), move |cancel, report| {
            let client = match ollama::Client::from_url(&config.ollama.host, config.ollama.allow_remote) {
                Ok(client) => client,
                Err(error) => {
                    report(LogEntry::Error(error.to_string()));
                    let _ = events.send(Event::AiPulling(None));
                    return;
                }
            };
            let result = client.pull(&name, &mut |line| {
                report(LogEntry::Info(format!("[AI] {line}")));
                let _ = cancel;
            });
            if let Err(error) = result {
                report(LogEntry::Error(error.to_string()));
            }
            let _ = events.send(Event::AiPulling(None));
            if let Ok(status) = client.status() {
                let _ = events.send(Event::Ai(status));
            }
        });
    }

    /// Start a new conversation, keeping the one that was open.
    #[cfg(feature = "net")]
    pub(crate) fn new_session(&mut self) {
        if self.chat_active.load(Ordering::Relaxed) || self.tool_run.is_some() {
            self.notice("Wait for the answer before changing conversation.", Tone::Warn);
            return;
        }
        // An empty conversation is already a new one; a second click must not fill the list
        // with blanks that hold nothing.
        if self
            .sessions
            .lock()
            .ok()
            .and_then(|book| book.current().map(|session| session.turns.is_empty()))
            .unwrap_or(false)
        {
            self.send_restore();
            self.send_sessions();
            return;
        }
        let id = self.next_session_id();
        let now = store::now_iso();
        if let Ok(mut book) = self.sessions.lock() {
            book.new_session(&id, &now);
        }
        self.chat_context = None;
        self.save_sessions();
        self.send_restore();
        self.send_sessions();
    }

    /// Open a stored conversation.
    #[cfg(feature = "net")]
    pub(crate) fn open_session(&mut self, id: &str) {
        if self.chat_active.load(Ordering::Relaxed) || self.tool_run.is_some() {
            self.notice("Wait for the answer before changing conversation.", Tone::Warn);
            return;
        }
        let opened = self
            .sessions
            .lock()
            .map(|mut book| book.open(id))
            .unwrap_or(false);
        if opened {
            self.chat_context = None;
            self.adopt_current_model();
            self.save_sessions();
            self.send_restore();
            self.send_sessions();
        }
    }

    /// Delete a stored conversation, keeping the window on a valid one.
    #[cfg(feature = "net")]
    pub(crate) fn delete_session(&mut self, id: &str) {
        let current = self.current_session_id().as_deref() == Some(id);
        if current && (self.chat_active.load(Ordering::Relaxed) || self.tool_run.is_some()) {
            self.notice(
                "Wait for the answer before deleting this conversation.",
                Tone::Warn,
            );
            return;
        }
        let needs_new = self
            .sessions
            .lock()
            .map(|mut book| {
                book.delete(id);
                !book.has_current()
            })
            .unwrap_or(false);
        if needs_new {
            let next = self.next_session_id();
            if let Ok(mut book) = self.sessions.lock() {
                book.ensure(&next, &store::now_iso());
            }
        }
        self.save_sessions();
        if current {
            self.chat_context = None;
            self.adopt_current_model();
            self.send_restore();
        }
        self.send_sessions();
    }

    /// The model that last answered the open conversation, for a tool continuation after a
    /// session is opened or its predecessor deleted.
    #[cfg(feature = "net")]
    pub(crate) fn adopt_current_model(&mut self) {
        self.chat_model = self.sessions.lock().ok().and_then(|book| {
            book.current()
                .and_then(|session| session.turns.iter().rev().find_map(|turn| turn.model.clone()))
        });
    }

    /// A fresh identifier from the clock and a counter, so two in one second differ.
    #[cfg(feature = "net")]
    pub(crate) fn next_session_id(&mut self) -> String {
        loop {
            self.session_seq = self.session_seq.saturating_add(1);
            let id = format!("{}-{}", store::now_unix(), self.session_seq);
            let exists = self
                .sessions
                .lock()
                .map(|book| book.sessions.iter().any(|session| session.id == id))
                .unwrap_or(false);
            if !exists {
                return id;
            }
        }
    }

    /// The conversation the window is showing.
    #[cfg(feature = "net")]
    pub(crate) fn current_session_id(&self) -> Option<String> {
        self.sessions.lock().ok().and_then(|book| book.current.clone())
    }

    /// Write the book down. A failure is a line, not a dialog: the next turn tries again.
    #[cfg(feature = "net")]
    pub(crate) fn save_sessions(&self) {
        let snapshot = self.sessions.lock().ok().map(|book| book.clone());
        if let Some(book) = snapshot
            && let Err(error) = sessions::save(&self.paths, &book)
        {
            self.line(LogEntry::Error(format!(
                "[AI] could not save the conversations: {error}"
            )));
        }
    }

    /// Tell the page what the conversations file now holds.
    #[cfg(feature = "net")]
    pub(crate) fn send_sessions(&self) {
        if let Ok(book) = self.sessions.lock() {
            let _ = self.events.send(Event::Sessions(book.summaries()));
        }
    }

    /// Replace the page's conversation with the open one.
    #[cfg(feature = "net")]
    pub(crate) fn send_restore(&self) {
        let restore = self
            .sessions
            .lock()
            .ok()
            .and_then(|book| {
                book.current()
                    .map(|session| (session.turns.clone(), session.usage()))
            })
            .unwrap_or_default();
        let _ = self.events.send(Event::ChatRestore {
            turns: restore.0,
            usage: restore.1,
        });
        let _ = self.events.send(Event::ChatTrimmed(0));
    }

    /// One question, and the answer streamed back.
    #[cfg(feature = "net")]
    pub(crate) fn chat(&mut self, model: String, message: String, context: Option<u64>) {
        if self.chat_active.load(Ordering::Relaxed) || self.tool_run.is_some() {
            self.notice("Wait for the previous answer.", Tone::Warn);
            return;
        }
        self.chat_context = context;
        let history = self.history();
        let user_turn = ChatTurn {
            role: ChatRole::User,
            model: None,
            thinking: None,
            text: message.clone(),
            tools: Vec::new(),
            at: store::now_iso(),
        };
        self.push_turn(user_turn);
        self.stream_turn(model, message, history);
    }

    /// Ask the model to answer again, now that a tool result is in the conversation.
    #[cfg(feature = "net")]
    pub(crate) fn continue_chat(&mut self, model: String) {
        let history = self.history();
        self.stream_turn(
            model,
            "Use the tool result to answer the previous question. If you need another one, \
             ask for it."
                .to_owned(),
            history,
        );
    }

    /// Send one turn and stream the answer, wherever the turn came from.
    #[cfg(feature = "net")]
    pub(crate) fn stream_turn(&mut self, model: String, message: String, history: Vec<(String, String)>) {
        self.chat_model = Some(model.clone());
        let _ = self.events.send(Event::ChatStart(model.clone()));
        let _ = self.events.send(Event::ChatBusy(true));

        let events = self.events.clone();
        let config = self.config.clone();
        let stop = ollama::Stop::new();
        self.chat_stop = Some(stop.clone());
        self.chat_active.store(true, Ordering::Relaxed);
        let active = self.chat_active.clone();
        let system = self.system_prompt();
        let fitted = crate::domain::context::fit(&history, &message, &system, self.chat_context);
        let _ = self.events.send(Event::ChatTrimmed(fitted.dropped));
        let history = fitted.history;
        let num_ctx = Some(crate::domain::context::budget(self.chat_context));
        let offered = tools::spec();
        let book_handle = self.sessions.clone();
        let paths = self.paths.clone();
        let session_id = self.current_session_id();
        thread::spawn(move || {
            let client = match ollama::Client::from_url(&config.ollama.host, config.ollama.allow_remote) {
                Ok(client) => client,
                Err(error) => {
                    let _ = events.send(Event::Notice(error.to_string(), Tone::Danger));
                    let _ = events.send(Event::ChatBusy(false));
                    active.store(false, Ordering::Relaxed);
                    return;
                }
            };
            let mut answer = String::new();
            let mut thinking = String::new();
            let mut calls: Vec<ToolCallView> = Vec::new();
            let result = client.chat_stream(
                &model,
                Some(&system),
                &history,
                &message,
                &offered,
                num_ctx,
                &stop,
                &mut |delta| match delta {
                    ollama::ChatDelta::Content(piece) => {
                        answer.push_str(&piece);
                        let _ = events.send(Event::ChatContent(piece));
                    }
                    ollama::ChatDelta::Thinking(piece) => {
                        thinking.push_str(&piece);
                        let _ = events.send(Event::ChatThinking(piece));
                    }
                    ollama::ChatDelta::Tool(call) => {
                        calls.push(ToolCallView::pending(call.name.clone(), call.arguments.clone()));
                        let _ = events.send(Event::ChatTool {
                            name: call.name,
                            arguments: call.arguments,
                        });
                    }
                },
            );
            let stats = result.as_ref().copied().unwrap_or_default();
            let usage = ChatUsage {
                tokens: u64::from(stats.prompt_tokens) + u64::from(stats.reply_tokens),
                generated: u64::from(stats.reply_tokens),
                eval_nanos: stats.eval_nanos,
                prompt: u64::from(stats.prompt_tokens),
            };
            // Some models write the whole answer into the reasoning channel and leave
            // `content` empty; an answer that turned out to be empty is shown as the text,
            // because a turn nobody can read is not a turn.
            let mut text = answer;
            let mut reasoning = (!thinking.trim().is_empty()).then_some(thinking);
            if text.trim().is_empty()
                && let Some(reasoning) = reasoning.take()
            {
                text = reasoning;
            }
            // A reply that stopped halfway is still what the person watched arrive, so it
            // becomes a turn rather than a sentence in a corner.
            let partial = !text.trim().is_empty() || !calls.is_empty();
            let mut summaries = Vec::new();
            let mut still_current = false;
            if result.is_ok() || partial {
                let turn = ChatTurn {
                    role: ChatRole::Assistant,
                    model: Some(model),
                    thinking: reasoning,
                    text,
                    tools: calls,
                    at: store::now_iso(),
                };
                if let Ok(mut book) = book_handle.lock() {
                    if let Some(session) = session_id
                        .as_deref()
                        .and_then(|id| book.sessions.iter_mut().find(|session| session.id == id))
                    {
                        session.turns.push(turn.clone());
                        session.set_usage(usage);
                        session.updated = store::now_iso();
                    }
                    still_current = book.current.as_deref() == session_id.as_deref();
                    summaries = book.summaries();
                    let snapshot = book.clone();
                    drop(book);
                    let _ = sessions::save(&paths, &snapshot);
                }
                if still_current {
                    let _ = events.send(Event::ChatAppend(turn));
                }
            }
            let _ = events.send(Event::ChatStats(usage));
            if !summaries.is_empty() {
                let _ = events.send(Event::Sessions(summaries));
            }
            let _ = events.send(Event::ChatBusy(false));
            active.store(false, Ordering::Relaxed);
            if let Err(error) = result {
                if ollama::is_stopped(&error) {
                    let _ = events.send(Event::Notice("Answer interrupted.".to_owned(), Tone::Slate));
                } else {
                    let sentence = if partial {
                        format!("The answer was cut off: {error}")
                    } else {
                        error.to_string()
                    };
                    let _ = events.send(Event::Notice(sentence, Tone::Danger));
                }
            }
        });
    }

    /// The conversation as the model's message list, tool results included.
    #[cfg(feature = "net")]
    pub(crate) fn history(&self) -> Vec<(String, String)> {
        let Ok(book) = self.sessions.lock() else {
            return Vec::new();
        };
        let Some(session) = book.current() else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        for turn in &session.turns {
            let role = match turn.role {
                ChatRole::Assistant => "assistant",
                ChatRole::System => "system",
                ChatRole::User => "user",
            };
            rows.push((role.to_owned(), turn.text.clone()));
            for call in &turn.tools {
                let Some(outcome) = &call.outcome else {
                    continue;
                };
                let result = match outcome {
                    ToolOutcome::Done(text) => text.clone(),
                    ToolOutcome::Failed(reason) => format!("failed: {reason}"),
                    ToolOutcome::Denied => "the person declined the call.".to_owned(),
                    ToolOutcome::Cancelled => "the person cancelled the call.".to_owned(),
                };
                rows.push((
                    "system".to_owned(),
                    format!(
                        "Tool `{}` with the arguments {}: {result}",
                        call.name, call.arguments
                    ),
                ));
            }
        }
        rows
    }

    /// The configured system prompt with the tool protocol after it.
    #[cfg(feature = "net")]
    pub(crate) fn system_prompt(&self) -> String {
        let base = self.config.prompts.system.as_deref().unwrap_or("").trim();
        if base.is_empty() {
            tools::protocol()
        } else {
            format!("{base}\n\n{}", tools::protocol())
        }
    }

    /// Append a turn to the open conversation, write it down, and tell the page.
    #[cfg(feature = "net")]
    pub(crate) fn push_turn(&self, turn: ChatTurn) {
        if let Ok(mut book) = self.sessions.lock()
            && let Some(session) = book.current_mut()
        {
            if session.title.is_empty() && turn.role == ChatRole::User {
                session.title = StoredSession::title_from(std::slice::from_ref(&turn));
            }
            session.turns.push(turn.clone());
            session.updated = store::now_iso();
        }
        self.save_sessions();
        let _ = self.events.send(Event::ChatAppend(turn));
        self.send_sessions();
    }

    /// Run a tool the person approved, on its own thread, and let the model continue when it
    /// finishes. The worker's action loop stays free: Stop and another page's work still run
    /// while a slow folder is being read.
    #[cfg(feature = "net")]
    pub(crate) fn run_tool(&mut self, name: String, arguments: String) {
        if self.tool_run.is_some() {
            self.notice("A tool is already running.", Tone::Warn);
            return;
        }
        if !tools::is_known(&name) {
            self.notice(
                format!("The tool `{name}` does not exist in this window."),
                Tone::Danger,
            );
            return;
        }
        if !self.mark_tool_running(&name, &arguments) {
            return;
        }
        let id = self.next_tool_run;
        self.next_tool_run = self.next_tool_run.saturating_add(1);
        let cancel = Arc::new(AtomicBool::new(false));
        self.tool_run = Some(ToolRun {
            id,
            name: name.clone(),
            arguments: arguments.clone(),
            cancel: cancel.clone(),
        });
        let _ = self.events.send(Event::ChatBusy(true));

        let paths = self.paths.clone();
        let config = self.config.clone();
        let work_name = name.clone();
        let work_arguments = arguments.clone();
        let work_cancel = cancel.clone();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let outcome = tools::run(&work_name, &work_arguments, &paths, &config, &work_cancel);
            let _ = tx.send(outcome);
        });
        let actions = self.actions.clone();
        thread::spawn(move || {
            let outcome = match rx.recv_timeout(TOOL_TIMEOUT) {
                Ok(outcome) => outcome,
                Err(_) => {
                    cancel.store(true, Ordering::Relaxed);
                    ToolOutcome::Failed("timed out (30 s).".to_owned())
                }
            };
            let _ = actions.send(Action::ToolCompleted {
                run_id: id,
                name,
                arguments,
                outcome,
            });
        });
    }

    /// Mark the newest open call as running, and tell the page.
    #[cfg(feature = "net")]
    pub(crate) fn mark_tool_running(&self, name: &str, arguments: &str) -> bool {
        let mut found = false;
        if let Ok(mut book) = self.sessions.lock()
            && let Some(session) = book.current_mut()
        {
            for turn in session.turns.iter_mut().rev() {
                let Some(call) = turn
                    .tools
                    .iter_mut()
                    .rev()
                    .find(|call| call.name == name && call.arguments == arguments && call.is_open())
                else {
                    continue;
                };
                call.running = true;
                found = true;
                break;
            }
        }
        if found {
            self.save_sessions();
            let _ = self.events.send(Event::ChatToolRunning {
                name: name.to_owned(),
                arguments: arguments.to_owned(),
            });
        }
        found
    }

    /// A tool finished: resolve its card, and ask the model to answer with the result.
    #[cfg(feature = "net")]
    pub(crate) fn tool_completed(
        &mut self,
        run_id: u64,
        name: String,
        arguments: String,
        outcome: ToolOutcome,
    ) {
        if !self.tool_run.as_ref().is_some_and(|run| run.id == run_id) {
            return;
        }
        self.tool_run = None;
        let cancelled = matches!(outcome, ToolOutcome::Cancelled);
        self.resolve_tool(&name, &arguments, outcome);
        if cancelled {
            let _ = self.events.send(Event::ChatBusy(false));
            self.notice("Tool cancelled.", Tone::Slate);
        } else if let Some(model) = self.chat_model.clone() {
            self.continue_chat(model);
        }
    }

    /// Stop a running tool. Its thread sees the flag at the next bounded step and its late
    /// result is ignored, because the run identifier no longer matches.
    #[cfg(feature = "net")]
    pub(crate) fn cancel_tool(&mut self) {
        let Some(run) = self.tool_run.take() else {
            return;
        };
        run.cancel.store(true, Ordering::Relaxed);
        self.resolve_tool(&run.name, &run.arguments, ToolOutcome::Cancelled);
        let _ = self.events.send(Event::ChatBusy(false));
        self.notice("Tool cancelled.", Tone::Slate);
    }

    /// Record a tool's outcome in the turn that asked for it, and tell the page.
    ///
    /// Returns whether an open call was found, so a second click on the same card cannot run
    /// the tool twice.
    #[cfg(feature = "net")]
    pub(crate) fn resolve_tool(&self, name: &str, arguments: &str, outcome: ToolOutcome) -> bool {
        let mut resolved = false;
        if let Ok(mut book) = self.sessions.lock()
            && let Some(session) = book.current_mut()
        {
            for turn in session.turns.iter_mut().rev() {
                let Some(call) = turn
                    .tools
                    .iter_mut()
                    .rev()
                    .find(|call| call.name == name && call.arguments == arguments && call.is_open())
                else {
                    continue;
                };
                call.outcome = Some(outcome.clone());
                call.running = false;
                resolved = true;
                break;
            }
        }
        if resolved {
            self.save_sessions();
            let _ = self.events.send(Event::ChatToolResult {
                name: name.to_owned(),
                arguments: arguments.to_owned(),
                outcome,
            });
        }
        resolved
    }

    /// Refuse a tool the model proposed; the conversation stays where it was.
    #[cfg(feature = "net")]
    pub(crate) fn deny_tool(&mut self, name: &str, arguments: &str) {
        let _ = self.resolve_tool(name, arguments, ToolOutcome::Denied);
    }

    /// Look for the bibliography managers, off the frame.
    #[cfg(feature = "doc")]
    pub(crate) fn bib_scan(&mut self) {
        let events = self.events.clone();
        let paths = self.paths.clone();
        thread::spawn(move || {
            let _ = events.send(Event::BibLibraries(Load::Loading));
            let found = bibscan::scan(&paths);
            let _ = events.send(Event::BibLibraries(Load::Ready(found)));
        });
    }

    /// Point the bibliography at a `.bib` the scan found.
    #[cfg(feature = "doc")]
    pub(crate) fn bib_use(&mut self, path: String) {
        self.config.zotero.bib_path = Some(path);
        self.save_config();
        let state = bib::status(&self.config, &self.paths);
        let _ = self.events.send(Event::Bib(state));
    }
}

/// Read Ollama and tell the window what it found.
#[cfg(feature = "net")]
pub(crate) fn fetch_ai(events: mpsc::Sender<Event>, config: AppConfig) -> AiStatus {
    let status = ollama::Client::from_url(&config.ollama.host, config.ollama.allow_remote)
        .and_then(|client| client.status())
        .unwrap_or_else(|error| AiStatus::Off {
            reason: error.to_string(),
        });
    match &status {
        AiStatus::Ready { host, models } => {
            let _ = events.send(Event::Line(LogEntry::Info(format!(
                "[AI] Ollama at {host} · {} model(s)",
                models.len()
            ))));
        }
        AiStatus::Off { reason } => {
            let _ = events.send(Event::Line(LogEntry::Error(format!("[AI] {reason}"))));
        }
        AiStatus::Unknown => {}
    }
    let _ = events.send(Event::Ai(status.clone()));
    status
}
