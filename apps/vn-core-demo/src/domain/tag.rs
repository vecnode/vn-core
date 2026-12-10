//! The bracketed markers vn-personal writes into its own activity lines.
//!
//! The foundation classifies a line by what it *is* — a command, a failure, ordinary
//! output on one stream or the other. This application also prefixes some of the lines it
//! writes with a marker in square brackets (`[AI]`, `[BIB]`, …) so the activity page
//! can colour and group them. Those markers are this application's vocabulary, not the
//! suite's: the foundation has no `Tag` enum, and adding one would make every other
//! application carry a word it never writes.
//!
//! A tagged line is still ordinary output to [`vn_core::output`]. The marker is read from
//! the text when a page draws the line, which is why nothing here changes the entry a
//! stream produces.

use vn_core::output::{LogEntry, Stream};

/// A marker a line begins with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tag {
    /// `[AI]` or `[OLLAMA]`
    Ai,
    /// `[SCRIPT]`
    Script,
    /// `[BIB]`
    Bib,
    /// `[NET]`
    Net,
}

/// The marker a line begins with, if any.
#[must_use]
pub fn tag(text: &str) -> Option<Tag> {
    let text = text.trim_start();
    if text.starts_with("[AI]") || text.starts_with("[OLLAMA]") {
        Some(Tag::Ai)
    } else if text.starts_with("[SCRIPT]") {
        Some(Tag::Script)
    } else if text.starts_with("[BIB]") {
        Some(Tag::Bib)
    } else if text.starts_with("[NET]") {
        Some(Tag::Net)
    } else {
        None
    }
}

/// Whether a line begins with one of this application's markers.
#[must_use]
pub fn is_tagged(text: &str) -> bool {
    tag(text).is_some()
}

/// Classify one line from a child process.
///
/// The foundation's classifier decides what the line is; the marker does not make it a
/// different kind of entry here, it makes it a tagged one. The wrapper exists so the call
/// sites keep one entry point and the decision is written down once.
#[must_use]
pub fn classify(stream: Stream, line: &str) -> LogEntry {
    vn_core::output::classify(stream, line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_marker_is_recognised() {
        assert_eq!(tag("[AI] thinking"), Some(Tag::Ai));
        assert_eq!(tag("[OLLAMA] model loaded"), Some(Tag::Ai));
        assert_eq!(tag("[SCRIPT] done"), Some(Tag::Script));
        assert_eq!(tag("[BIB] 12 entries"), Some(Tag::Bib));
        assert_eq!(tag("[NET] 22/tcp"), Some(Tag::Net));
    }

    #[test]
    fn a_plain_line_carries_no_marker() {
        assert_eq!(tag("nothing here"), None);
        assert!(!is_tagged("nothing here"));
        assert!(is_tagged("  [AI] indented still counts"));
    }

    #[test]
    fn a_tagged_line_is_ordinary_output_with_a_marker() {
        // The foundation has no Tag variant, and this application does not add one: the
        // line keeps the stream it arrived on and the marker is read from its text.
        let entry = classify(Stream::Stdout, "[AI] thinking");
        assert!(matches!(entry, LogEntry::Stdout(_)));
        assert_eq!(tag(entry.text()), Some(Tag::Ai));
    }

    #[test]
    fn a_failure_marker_still_wins_over_the_stream() {
        assert!(matches!(
            classify(Stream::Stdout, "[ERROR] nothing is running"),
            LogEntry::Error(_)
        ));
    }
}
