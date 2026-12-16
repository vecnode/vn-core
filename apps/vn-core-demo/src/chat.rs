//! The conversation, as data.
//!
//! A chat is three things: the turns that are finished, the turn being written, and the
//! counts that say what it has cost. None of them needs a window, a socket or a clock, so
//! they live here rather than in a page — and a page, a terminal front end or a test can
//! all drive the same conversation through [`Chat::apply`].
//!
//! The design rule is that **one function moves the state**: [`Chat::apply`] over a
//! [`Delta`]. A streamed answer therefore has no hidden state to test around — every frame
//! a window draws is a value a test can build in three lines, and the runner's events are
//! the same values the page already understands.

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use crate::domain::state::{ChatRole, ChatTurn, ChatUsage, ToolCallView, ToolOutcome};

/// One step of a conversation, as the runner reports it.
///
/// A delta is what *happened*, not what should be drawn: the page decides how a tool call
/// looks, and this crate only records that one was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Delta {
    /// A model has started writing an answer.
    Started(String),
    /// A piece of the model's reasoning.
    Thinking(String),
    /// A piece of the answer.
    Content(String),
    /// A tool the model asked for, as its name and its JSON arguments.
    Tool(String, String),
    /// What the finished turn cost, as tokens, generated tokens and their time.
    Stats(ChatUsage),
    /// The answer is complete.
    Finished(ChatTurn),
    /// The turn being written stopped without a completed turn: what arrived is kept as a
    /// turn only when the runner says so, and the stream itself is over.
    Aborted,
}

/// The turn being written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stream {
    /// The model writing it.
    pub model: String,
    /// What it has said so far.
    pub text: String,
    /// What it has thought so far.
    pub thinking: String,
    /// The tools it has asked for so far.
    pub tools: Vec<ToolCallView>,
}

impl Stream {
    /// Whether it has produced anything yet: a spinner is the only thing to draw until it
    /// has.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.thinking.trim().is_empty() && self.tools.is_empty()
    }
}

/// A conversation: what was said, what is being said, and what it cost.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Chat {
    turns: Vec<ChatTurn>,
    stream: Option<Stream>,
    tokens: u64,
    generated: u64,
    eval_nanos: u64,
    last_prompt: u64,
}

impl Chat {
    /// An empty conversation.
    #[cfg(test)]
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Record a turn that is already complete — a question, or an answer that arrived in
    /// one piece.
    #[cfg(test)]
    pub fn push(&mut self, turn: ChatTurn) {
        self.turns.push(turn);
    }

    /// Apply one step of the conversation.
    pub fn apply(&mut self, delta: Delta) {
        match delta {
            Delta::Started(model) => {
                self.stream = Some(Stream {
                    model,
                    ..Stream::default()
                });
            }
            Delta::Thinking(piece) => {
                if let Some(stream) = self.stream.as_mut() {
                    stream.thinking.push_str(&piece);
                }
            }
            Delta::Content(piece) => {
                if let Some(stream) = self.stream.as_mut() {
                    stream.text.push_str(&piece);
                }
            }
            Delta::Tool(name, arguments) => {
                if let Some(stream) = self.stream.as_mut() {
                    stream.tools.push(ToolCallView::pending(name, arguments));
                }
            }
            Delta::Stats(usage) => {
                self.tokens = self.tokens.saturating_add(usage.tokens);
                self.generated = self.generated.saturating_add(usage.generated);
                self.eval_nanos = self.eval_nanos.saturating_add(usage.eval_nanos);
                if usage.prompt > 0 {
                    self.last_prompt = usage.prompt;
                }
            }
            Delta::Finished(turn) => {
                self.turns.push(turn);
                self.stream = None;
            }
            Delta::Aborted => {
                self.stream = None;
            }
        }
    }

    /// The finished turns, oldest first.
    #[must_use]
    pub fn turns(&self) -> &[ChatTurn] {
        &self.turns
    }

    /// The turn being written, when one is.
    #[must_use]
    pub fn stream(&self) -> Option<&Stream> {
        self.stream.as_ref()
    }

    /// The tokens the conversation has cost, as the model counted them.
    #[must_use]
    pub fn tokens(&self) -> u64 {
        self.tokens
    }

    /// The tokens the last prompt held, which is what the context meter shows.
    ///
    /// It is the server's own `prompt_eval_count`, not the estimate: zero until an answer
    /// has measured one.
    #[must_use]
    pub fn last_prompt(&self) -> u64 {
        self.last_prompt
    }

    /// Replace the conversation with a stored one, as opening a session does.
    pub fn restore(&mut self, turns: Vec<ChatTurn>, usage: ChatUsage) {
        self.turns = turns;
        self.stream = None;
        self.tokens = usage.tokens;
        self.generated = usage.generated;
        self.eval_nanos = usage.eval_nanos;
        self.last_prompt = usage.prompt;
    }

    /// The tokens the model wrote, which is what a generation rate divides by.
    #[must_use]
    pub fn generated(&self) -> u64 {
        self.generated
    }

    /// The conversation's generation rate, in tokens per second.
    ///
    /// It is cumulative over every answer, so a tool loop's second turn counts too, and it is
    /// `None` rather than zero when the server did not report how long generation took: a
    /// measured zero and an unmeasured value are different claims.
    #[must_use]
    pub fn tokens_per_second(&self) -> Option<f64> {
        if self.generated == 0 || self.eval_nanos == 0 {
            return None;
        }
        Some(self.generated as f64 / (self.eval_nanos as f64 / 1_000_000_000.0))
    }

    /// How many questions were asked.
    #[must_use]
    pub fn questions(&self) -> usize {
        self.turns
            .iter()
            .filter(|turn| turn.role == ChatRole::User)
            .count()
    }

    /// Whether an answer is being written.
    #[must_use]
    pub fn is_writing(&self) -> bool {
        self.stream.is_some()
    }

    /// Whether there is nothing to draw yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.turns.is_empty() && self.stream.is_none()
    }

    /// Mark the newest open call with this name and arguments as running.
    ///
    /// It is the state between the person's click and the executor's answer: the card keeps
    /// its arguments and loses its buttons.
    pub fn mark_tool_running(&mut self, name: &str, arguments: &str) -> bool {
        let matching =
            |call: &ToolCallView| call.name == name && call.arguments == arguments && call.is_open();
        if let Some(stream) = self.stream.as_mut()
            && let Some(call) = stream.tools.iter_mut().rev().find(|call| matching(call))
        {
            call.running = true;
            return true;
        }
        for turn in self.turns.iter_mut().rev() {
            if let Some(call) = turn.tools.iter_mut().rev().find(|call| matching(call)) {
                call.running = true;
                return true;
            }
        }
        false
    }

    /// Record what became of a tool the model asked for.
    ///
    /// The newest open call with the same name and arguments is the one resolved: a model
    /// that asks twice for the same thing gets two cards, and the first answer belongs to the
    /// first card. Returns whether an open call was found.
    pub fn resolve_tool(&mut self, name: &str, arguments: &str, outcome: ToolOutcome) -> bool {
        let matching =
            |call: &ToolCallView| call.name == name && call.arguments == arguments && call.is_open();
        if let Some(stream) = self.stream.as_mut()
            && let Some(call) = stream.tools.iter_mut().rev().find(|call| matching(call))
        {
            call.outcome = Some(outcome);
            call.running = false;
            return true;
        }
        for turn in self.turns.iter_mut().rev() {
            if let Some(call) = turn.tools.iter_mut().rev().find(|call| matching(call)) {
                call.outcome = Some(outcome);
                call.running = false;
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_question(text: &str) -> ChatTurn {
        ChatTurn {
            role: ChatRole::User,
            model: None,
            thinking: None,
            text: text.to_owned(),
            tools: Vec::new(),
            at: "2026-12-09T17:21:00Z".to_owned(),
        }
    }

    fn an_answer(text: &str) -> ChatTurn {
        ChatTurn {
            role: ChatRole::Assistant,
            model: Some("glm-4.7-flash:latest".to_owned()),
            thinking: None,
            text: text.to_owned(),
            tools: Vec::new(),
            at: "2026-12-09T17:21:40Z".to_owned(),
        }
    }

    #[test]
    fn a_streamed_answer_builds_up_and_then_becomes_a_turn() {
        let mut chat = Chat::new();
        chat.push(a_question("What is running?"));
        chat.apply(Delta::Started("glm-4.7-flash:latest".to_owned()));
        chat.apply(Delta::Thinking("I see ".to_owned()));
        chat.apply(Delta::Thinking("the processes.".to_owned()));
        chat.apply(Delta::Tool("sistema.processos".to_owned(), "{}".to_owned()));
        chat.apply(Delta::Content("There are ".to_owned()));
        chat.apply(Delta::Content("three.".to_owned()));

        let stream = chat.stream().expect("a stream");
        assert_eq!(stream.model, "glm-4.7-flash:latest");
        assert_eq!(stream.thinking, "I see the processes.");
        assert_eq!(stream.text, "There are three.");
        assert_eq!(stream.tools.len(), 1);
        assert_eq!(stream.tools[0].name, "sistema.processos");
        assert!(stream.tools[0].is_pending());
        assert!(chat.is_writing());

        chat.apply(Delta::Finished(an_answer("There are three.")));
        assert!(chat.stream().is_none());
        assert!(!chat.is_writing());
        assert_eq!(chat.turns().len(), 2);
        assert_eq!(chat.questions(), 1);
    }

    #[test]
    fn a_delta_with_no_stream_is_ignored_rather_than_invented() {
        // A late piece after the turn closed, or before it opened, is not a turn.
        let mut chat = Chat::new();
        chat.apply(Delta::Content("late".to_owned()));
        chat.apply(Delta::Thinking("late".to_owned()));
        chat.apply(Delta::Tool("late".to_owned(), "{}".to_owned()));
        assert!(chat.stream().is_none());
        assert!(chat.is_empty());
    }

    #[test]
    fn the_counts_add_up_and_clearing_forgets_everything() {
        let mut chat = Chat::new();
        chat.apply(Delta::Stats(ChatUsage {
            tokens: 120,
            ..ChatUsage::default()
        }));
        chat.apply(Delta::Stats(ChatUsage {
            tokens: 80,
            ..ChatUsage::default()
        }));
        assert_eq!(chat.tokens(), 200);
        assert!(chat.tokens_per_second().is_none(), "no time, no rate");
        chat.push(a_question("Hello"));
        chat.apply(Delta::Started("m".to_owned()));
        chat.apply(Delta::Content("Hello.".to_owned()));

        chat.restore(Vec::new(), ChatUsage::default());
        assert!(chat.is_empty());
        assert_eq!(chat.tokens(), 0);
        assert_eq!(chat.questions(), 0);
    }

    #[test]
    fn an_empty_stream_is_what_a_spinner_is_for() {
        let mut chat = Chat::new();
        chat.apply(Delta::Started("m".to_owned()));
        assert!(chat.stream().expect("a stream").is_empty());
        chat.apply(Delta::Content("x".to_owned()));
        assert!(!chat.stream().expect("a stream").is_empty());
    }

    #[test]
    fn a_rate_is_cumulative_and_absent_when_the_server_gave_no_time() {
        let mut chat = Chat::new();
        chat.apply(Delta::Stats(ChatUsage {
            tokens: 120,
            generated: 60,
            eval_nanos: 1_000_000_000,
            prompt: 90,
        }));
        chat.apply(Delta::Stats(ChatUsage {
            tokens: 80,
            generated: 40,
            eval_nanos: 1_000_000_000,
            prompt: 110,
        }));
        let rate = chat.tokens_per_second().expect("a measured rate");
        assert!((rate - 50.0).abs() < 0.001, "{rate}");
        assert_eq!(chat.tokens(), 200);
        assert_eq!(chat.last_prompt(), 110);

        chat.restore(Vec::new(), ChatUsage::default());
        assert_eq!(chat.tokens(), 0);
        assert!(chat.tokens_per_second().is_none());
    }

    #[test]
    fn a_running_tool_has_no_buttons_and_can_still_be_resolved() {
        let mut chat = Chat::new();
        chat.push(a_question("Which files?"));
        chat.apply(Delta::Started("m".to_owned()));
        chat.apply(Delta::Tool("listar".to_owned(), "{}".to_owned()));
        chat.apply(Delta::Finished(ChatTurn {
            role: ChatRole::Assistant,
            model: Some("m".to_owned()),
            thinking: None,
            text: String::new(),
            tools: vec![ToolCallView::pending("listar".to_owned(), "{}".to_owned())],
            at: "2026-12-09T17:21:40Z".to_owned(),
        }));

        assert!(chat.mark_tool_running("listar", "{}"));
        let call = &chat.turns()[1].tools[0];
        assert!(call.running);
        assert!(!call.is_pending(), "a running call is not waiting for approval");
        assert!(chat.resolve_tool("listar", "{}", ToolOutcome::Cancelled));
        assert_eq!(chat.turns()[1].tools[0].outcome, Some(ToolOutcome::Cancelled));
        assert!(!chat.turns()[1].tools[0].running);
    }

    #[test]
    fn a_restored_conversation_carries_its_turns_and_counts() {
        let mut chat = Chat::new();
        chat.restore(
            vec![a_question("Hello")],
            ChatUsage {
                tokens: 42,
                generated: 20,
                eval_nanos: 1_000_000,
                prompt: 30,
            },
        );
        assert_eq!(chat.turns().len(), 1);
        assert_eq!(chat.tokens(), 42);
        assert_eq!(chat.last_prompt(), 30);
        assert!(chat.tokens_per_second().is_some());
        assert!(!chat.is_writing());
    }

    #[test]
    fn a_tool_outcome_is_written_to_the_call_that_asked_for_it() {
        let mut chat = Chat::new();
        chat.push(a_question("Which files?"));
        chat.apply(Delta::Started("m".to_owned()));
        chat.apply(Delta::Tool("listar".to_owned(), "{\"path\":\".\"}".to_owned()));
        chat.apply(Delta::Finished(ChatTurn {
            role: ChatRole::Assistant,
            model: Some("m".to_owned()),
            thinking: None,
            text: String::new(),
            tools: vec![ToolCallView::pending(
                "listar".to_owned(),
                "{\"path\":\".\"}".to_owned(),
            )],
            at: "2026-12-09T17:21:40Z".to_owned(),
        }));

        assert!(chat.resolve_tool("listar", "{\"path\":\".\"}", ToolOutcome::Done("a.md".to_owned())));
        let call = &chat.turns()[1].tools[0];
        assert!(matches!(&call.outcome, Some(ToolOutcome::Done(text)) if text == "a.md"));
        // A resolved call is not resolved twice, and another call is untouched.
        assert!(!chat.resolve_tool("listar", "{\"path\":\".\"}", ToolOutcome::Denied));
        assert!(!chat.resolve_tool("outra", "{}", ToolOutcome::Denied));
    }
}
