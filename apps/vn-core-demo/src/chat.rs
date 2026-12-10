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

// The caller of this module is the worker, which lands next; the allowance comes out with
// `worker.rs` rather than being left behind.
#![allow(dead_code)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use crate::domain::state::{ChatRole, ChatTurn};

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
    /// A tool the model asked for, written as `name(arguments)`.
    Tool(String),
    /// What the finished turn cost, in tokens.
    Tokens(u32),
    /// The answer is complete.
    Finished(ChatTurn),
    /// The turn being written stopped without a completed turn: what arrived is kept as a
    /// turn only when the runner says so, and the stream itself is over.
    Aborted,
    /// The conversation was forgotten.
    Cleared,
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
    pub tools: Vec<String>,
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
}

impl Chat {
    /// An empty conversation.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Record a turn that is already complete — a question, or an answer that arrived in
    /// one piece.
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
            Delta::Tool(line) => {
                if let Some(stream) = self.stream.as_mut() {
                    stream.tools.push(line);
                }
            }
            Delta::Tokens(tokens) => {
                self.tokens = self.tokens.saturating_add(u64::from(tokens));
            }
            Delta::Finished(turn) => {
                self.turns.push(turn);
                self.stream = None;
            }
            Delta::Aborted => {
                self.stream = None;
            }
            Delta::Cleared => {
                self.turns.clear();
                self.stream = None;
                self.tokens = 0;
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
        chat.push(a_question("O que está a correr?"));
        chat.apply(Delta::Started("glm-4.7-flash:latest".to_owned()));
        chat.apply(Delta::Thinking("Vejo ".to_owned()));
        chat.apply(Delta::Thinking("os processos.".to_owned()));
        chat.apply(Delta::Tool("sistema.processos({})".to_owned()));
        chat.apply(Delta::Content("São ".to_owned()));
        chat.apply(Delta::Content("três.".to_owned()));

        let stream = chat.stream().expect("a stream");
        assert_eq!(stream.model, "glm-4.7-flash:latest");
        assert_eq!(stream.thinking, "Vejo os processos.");
        assert_eq!(stream.text, "São três.");
        assert_eq!(stream.tools, ["sistema.processos({})"]);
        assert!(chat.is_writing());

        chat.apply(Delta::Finished(an_answer("São três.")));
        assert!(chat.stream().is_none());
        assert!(!chat.is_writing());
        assert_eq!(chat.turns().len(), 2);
        assert_eq!(chat.questions(), 1);
    }

    #[test]
    fn a_delta_with_no_stream_is_ignored_rather_than_invented() {
        // A late piece after the turn closed, or before it opened, is not a turn.
        let mut chat = Chat::new();
        chat.apply(Delta::Content("tarde".to_owned()));
        chat.apply(Delta::Thinking("tarde".to_owned()));
        chat.apply(Delta::Tool("tarde".to_owned()));
        assert!(chat.stream().is_none());
        assert!(chat.is_empty());
    }

    #[test]
    fn the_counts_add_up_and_clearing_forgets_everything() {
        let mut chat = Chat::new();
        chat.apply(Delta::Tokens(120));
        chat.apply(Delta::Tokens(80));
        assert_eq!(chat.tokens(), 200);
        chat.push(a_question("Olá"));
        chat.apply(Delta::Started("m".to_owned()));
        chat.apply(Delta::Content("Olá.".to_owned()));

        chat.apply(Delta::Cleared);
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
}
