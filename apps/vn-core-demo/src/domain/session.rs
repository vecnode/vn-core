//! Conversations on disk.
//!
//! A chat is not a document, but it has the same requirement: closing the window must not
//! throw it away. A [`SessionFile`] is the whole book of conversations, its current one, and
//! the few counts a restored session needs; the worker owns the file and writes it, while
//! the page draws [`SessionSummary`] values and names one it wants to open.
//!
//! Everything here is total and takes "now" as a parameter: the clock and the path live in
//! the host, so a test can build a book and read it back without touching either.

use serde::{Deserialize, Serialize};

use crate::domain::state::{ChatRole, ChatTurn, ChatUsage};

/// How many conversations the book keeps before the oldest is forgotten.
///
/// The current one is never dropped. A chat is cheap (text), but a book that grows without a
/// bound is a data folder that grows without one.
pub const MAX_SESSIONS: usize = 50;

/// The longest title a session derives from its first question.
const TITLE_LEN: usize = 56;

/// One conversation, as it is written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct StoredSession {
    /// A stable identifier, made by the worker.
    pub id: String,
    /// A title derived from the first question, or empty before there is one.
    #[serde(default)]
    pub title: String,
    /// When it last changed, as `YYYY-MM-DDTHH:MM:SSZ`.
    #[serde(default)]
    pub updated: String,
    /// The turns, oldest first.
    #[serde(default)]
    pub turns: Vec<ChatTurn>,
    /// The conversation's tokens, as the last write counted them.
    #[serde(default)]
    pub tokens: u64,
    /// The tokens the model wrote.
    #[serde(default)]
    pub generated: u64,
    /// The time it spent writing them, in nanoseconds.
    #[serde(default)]
    pub eval_nanos: u64,
    /// The tokens the last prompt held, for the context meter.
    #[serde(default)]
    pub prompt: u64,
}

impl StoredSession {
    /// A conversation with no turns.
    #[must_use]
    pub fn blank(id: &str, at: &str) -> Self {
        Self {
            id: id.to_owned(),
            title: String::new(),
            updated: at.to_owned(),
            turns: Vec::new(),
            tokens: 0,
            generated: 0,
            eval_nanos: 0,
            prompt: 0,
        }
    }

    /// The counts a restored chat starts with.
    #[must_use]
    pub fn usage(&self) -> ChatUsage {
        ChatUsage {
            tokens: self.tokens,
            generated: self.generated,
            eval_nanos: self.eval_nanos,
            prompt: self.prompt,
        }
    }

    /// Write the counts back, after a turn.
    pub fn set_usage(&mut self, usage: ChatUsage) {
        self.tokens = usage.tokens;
        self.generated = usage.generated;
        self.eval_nanos = usage.eval_nanos;
        self.prompt = usage.prompt;
    }

    /// The title a conversation with these turns deserves.
    ///
    /// The first question, on one line, cut at a word boundary where that is close enough:
    /// a list of eight conversations that all begin "Explica este erro e o que devo…" is a
    /// list nobody can tell apart.
    #[must_use]
    pub fn title_from(turns: &[ChatTurn]) -> String {
        let Some(first) = turns
            .iter()
            .find(|turn| turn.role == ChatRole::User)
            .map(|turn| turn.text.trim())
            .filter(|text| !text.is_empty())
        else {
            return String::new();
        };
        let line = first.lines().next().unwrap_or(first).trim();
        if line.chars().count() <= TITLE_LEN {
            return line.to_owned();
        }
        let mut cut: String = line.chars().take(TITLE_LEN).collect();
        if let Some(index) = cut.rfind(' ') {
            cut.truncate(index);
        }
        cut.push('…');
        cut
    }

    /// What the conversations list shows for this one.
    #[must_use]
    pub fn summary(&self, current: bool) -> SessionSummary {
        SessionSummary {
            id: self.id.clone(),
            title: if self.title.is_empty() {
                "Untitled conversation".to_owned()
            } else {
                self.title.clone()
            },
            turns: self
                .turns
                .iter()
                .filter(|turn| turn.role == ChatRole::User)
                .count(),
            updated: self.updated.clone(),
            current,
        }
    }
}

/// The whole book: every conversation and which one is open.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionFile {
    /// The file's own version, so a later format can migrate rather than guess.
    #[serde(default = "version")]
    pub version: u32,
    /// The identifier of the conversation the window is showing.
    #[serde(default)]
    pub current: Option<String>,
    /// Every conversation, oldest first.
    #[serde(default)]
    pub sessions: Vec<StoredSession>,
}

impl Default for SessionFile {
    fn default() -> Self {
        Self {
            version: version(),
            current: None,
            sessions: Vec::new(),
        }
    }
}

fn version() -> u32 {
    1
}

impl SessionFile {
    /// The conversation that is open, when the current identifier still names one.
    #[must_use]
    pub fn current(&self) -> Option<&StoredSession> {
        self.current
            .as_deref()
            .and_then(|id| self.sessions.iter().find(|session| session.id == id))
    }

    /// The open conversation, to append to.
    pub fn current_mut(&mut self) -> Option<&mut StoredSession> {
        let id = self.current.clone()?;
        self.sessions.iter_mut().find(|session| session.id == id)
    }

    /// Whether the current identifier points at a conversation that exists.
    #[must_use]
    pub fn has_current(&self) -> bool {
        self.current().is_some()
    }

    /// Make sure there is an open conversation; create one when there is not.
    ///
    /// The identifier and the timestamp come from the caller, because this module has no
    /// clock and no opinion about how an id is made.
    pub fn ensure(&mut self, id: &str, at: &str) {
        if !self.has_current() {
            self.new_session(id, at);
        }
    }

    /// Start a conversation and make it the open one.
    pub fn new_session(&mut self, id: &str, at: &str) {
        if !self.sessions.iter().any(|session| session.id == id) {
            self.sessions.push(StoredSession::blank(id, at));
        }
        self.current = Some(id.to_owned());
        self.trim();
    }

    /// Open an existing conversation; whether the identifier named one.
    pub fn open(&mut self, id: &str) -> bool {
        if self.sessions.iter().any(|session| session.id == id) {
            self.current = Some(id.to_owned());
            true
        } else {
            false
        }
    }

    /// Remove a conversation; whether it was there.
    ///
    /// Deleting the open one leaves the newest remaining conversation open, or none at all —
    /// the worker calls [`Self::ensure`] after this and a blank one appears.
    pub fn delete(&mut self, id: &str) -> bool {
        let before = self.sessions.len();
        self.sessions.retain(|session| session.id != id);
        if self.sessions.len() == before {
            return false;
        }
        if self.current.as_deref() == Some(id) {
            self.current = self.sessions.last().map(|session| session.id.clone());
        }
        true
    }

    /// Stamp the open conversation as changed now.
    pub fn touch(&mut self, at: &str) {
        if let Some(session) = self.current_mut() {
            session.updated = at.to_owned();
        }
    }

    /// What the conversations list shows, newest first.
    #[must_use]
    pub fn summaries(&self) -> Vec<SessionSummary> {
        let current = self.current.as_deref();
        self.sessions
            .iter()
            .rev()
            .map(|session| session.summary(current == Some(session.id.as_str())))
            .collect()
    }

    /// Forget the oldest conversations beyond [`MAX_SESSIONS`], never the open one.
    fn trim(&mut self) {
        while self.sessions.len() > MAX_SESSIONS {
            let Some(index) = self
                .sessions
                .iter()
                .position(|session| Some(session.id.as_str()) != self.current.as_deref())
            else {
                break;
            };
            self.sessions.remove(index);
        }
    }
}

/// What the conversations list draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSummary {
    /// The identifier to open or delete.
    pub id: String,
    /// The first question, shortened; never empty.
    pub title: String,
    /// How many questions it holds.
    pub turns: usize,
    /// When it last changed.
    pub updated: String,
    /// Whether it is the conversation on screen.
    pub current: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_turn(role: ChatRole, text: &str) -> ChatTurn {
        ChatTurn {
            role,
            model: None,
            thinking: None,
            text: text.to_owned(),
            tools: Vec::new(),
            at: "2026-12-10T22:00:00Z".to_owned(),
        }
    }

    #[test]
    fn a_session_takes_its_title_from_the_first_question() {
        let turns = [
            a_turn(ChatRole::User, "  Explain this error  "),
            a_turn(ChatRole::Assistant, "Of course."),
        ];
        assert_eq!(StoredSession::title_from(&turns), "Explain this error");
        assert_eq!(
            StoredSession::title_from(&[a_turn(ChatRole::Assistant, "Hello")]),
            ""
        );
        let long = format!("{} {}", "sentence".repeat(12), "end");
        let title = StoredSession::title_from(&[a_turn(ChatRole::User, &long)]);
        assert!(title.chars().count() <= TITLE_LEN + 1, "{title}");
        assert!(title.ends_with('…'), "{title}");
    }

    #[test]
    fn a_book_opens_creates_and_deletes_without_losing_the_current_one() {
        let mut book = SessionFile::default();
        assert!(!book.has_current());
        book.ensure("s1", "t1");
        assert_eq!(book.current().map(|s| s.id.as_str()), Some("s1"));
        book.new_session("s2", "t2");
        assert_eq!(book.current().map(|s| s.id.as_str()), Some("s2"));
        assert!(book.open("s1"));
        assert!(!book.open("gone"));
        assert!(book.delete("s1"));
        assert_eq!(book.current().map(|s| s.id.as_str()), Some("s2"));
        assert!(!book.delete("s1"));
    }

    #[test]
    fn the_book_keeps_the_cap_and_the_open_conversation() {
        let mut book = SessionFile::default();
        for index in 0..(MAX_SESSIONS + 4) {
            book.new_session(&format!("s{index}"), "t");
        }
        assert_eq!(book.sessions.len(), MAX_SESSIONS);
        assert_eq!(
            book.current().map(|session| session.id.clone()),
            Some(format!("s{}", MAX_SESSIONS + 3))
        );
        assert!(book.sessions.iter().all(|s| s.id != "s0"), "oldest forgotten");
    }

    #[test]
    fn a_summary_counts_questions_and_never_has_an_empty_title() {
        let mut session = StoredSession::blank("s1", "2026-12-10T22:00:00Z");
        session.turns.push(a_turn(ChatRole::User, "Hello"));
        session.turns.push(a_turn(ChatRole::Assistant, "Hello!"));
        session.title = StoredSession::title_from(&session.turns);
        let summary = session.summary(true);
        assert_eq!(summary.turns, 1);
        assert_eq!(summary.title, "Hello");
        assert!(summary.current);
        assert_eq!(
            StoredSession::blank("s2", "t").summary(false).title,
            "Untitled conversation"
        );
    }

    #[test]
    fn a_tool_call_round_trips_with_its_outcome() {
        use crate::domain::state::{ToolCallView, ToolOutcome};

        let mut session = StoredSession::blank("s1", "t1");
        session.turns.push(ChatTurn {
            role: ChatRole::Assistant,
            model: Some("m".to_owned()),
            thinking: None,
            text: String::new(),
            tools: vec![ToolCallView {
                name: "system_info".to_owned(),
                arguments: "{}".to_owned(),
                outcome: Some(ToolOutcome::Done("memory".to_owned())),
                running: false,
            }],
            at: "2026-12-10T22:00:00Z".to_owned(),
        });
        let json = serde_json::to_string(&session).expect("a session");
        let back: StoredSession = serde_json::from_str(&json).expect("a reader");
        assert_eq!(back, session);
        assert_eq!(
            back.turns[0].tools[0].outcome,
            Some(ToolOutcome::Done("memory".to_owned()))
        );
    }

    #[test]
    fn a_book_round_trips_through_json() {
        let mut book = SessionFile::default();
        book.new_session("s1", "t1");
        let session = book.current_mut().expect("the session");
        session.turns.push(a_turn(ChatRole::User, "Hello"));
        session.set_usage(ChatUsage {
            tokens: 12,
            generated: 7,
            eval_nanos: 1_000_000,
            prompt: 5,
        });
        let json = serde_json::to_string(&book).expect("a book");
        let back: SessionFile = serde_json::from_str(&json).expect("a reader");
        assert_eq!(back.summaries(), book.summaries());
        assert_eq!(
            back.current().map(StoredSession::usage),
            Some(ChatUsage {
                tokens: 12,
                generated: 7,
                eval_nanos: 1_000_000,
                prompt: 5,
            })
        );
    }
}
