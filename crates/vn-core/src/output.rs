//! One line of process output, classified.
//!
//! The interface draws colour and tags; this module decides what a line *is*. Keeping the
//! decision here means the activity page, the CLI and the log file all agree about what
//! counts as an error — `stderr` is not one, because many tools write progress there.

/// Which stream a line arrived on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    /// Standard output.
    Stdout,
    /// Standard error.
    Stderr,
}

/// One entry in the activity log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogEntry {
    /// The command that produced the lines below it.
    Command(String),
    /// A neutral line the program itself wrote.
    Info(String),
    /// A failure.
    Error(String),
    /// Ordinary process output.
    Stdout(String),
    /// Process output on stderr that is not an error.
    Stderr(String),
}

impl LogEntry {
    /// The text, whatever kind of entry this is.
    #[must_use]
    pub fn text(&self) -> &str {
        match self {
            Self::Command(text)
            | Self::Info(text)
            | Self::Error(text)
            | Self::Stdout(text)
            | Self::Stderr(text) => text,
        }
    }

    /// Whether this entry is worth the alert colour.
    #[must_use]
    pub fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }
}

/// Classify one line from a child process.
///
/// A tool announces a failure with a bracketed word; anything else keeps the stream it
/// arrived on, so a warning on `stderr` can be drawn as a warning rather than as a
/// disaster.
#[must_use]
pub fn classify(stream: Stream, line: &str) -> LogEntry {
    let trimmed = line.trim_start();
    if trimmed.starts_with("[ERROR]") || trimmed.starts_with("[FAIL]") {
        return LogEntry::Error(line.to_owned());
    }
    match stream {
        Stream::Stdout => LogEntry::Stdout(line.to_owned()),
        Stream::Stderr => LogEntry::Stderr(line.to_owned()),
    }
}

/// Whether a stderr line is progress rather than a failure.
///
/// Build tools write progress and percentages to stderr; painting every one of them red
/// would make a healthy build look broken. The word is the signal: a line that announces
/// itself as information, a warning or an OK is not an error.
#[must_use]
pub fn is_non_error_stderr_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') {
        // BuildKit's progress lines are all `#12 0.4 …`.
        return true;
    }
    for prefix in ["[INFO]", "[WARNING]", "[WARN]", "[OK]"] {
        if trimmed.starts_with(prefix) {
            return true;
        }
    }
    false
}

/// Split a chunk of process output into lines, keeping the last partial line.
#[must_use]
pub fn split_chunk(chunk: &str) -> (Vec<String>, String) {
    let mut parts: Vec<String> = chunk.split('\n').map(str::to_owned).collect();
    let tail = parts.pop().unwrap_or_default();
    let parts = parts
        .into_iter()
        .map(|line| {
            line.strip_suffix('\r')
                .map_or_else(|| line.clone(), str::to_owned)
        })
        .collect();
    (parts, tail)
}

/// Remove ANSI escape sequences from one line.
///
/// Colour is written even when stdout is a pipe. A terminal would interpret the
/// sequences; an egui label would print them.
#[must_use]
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(character) = chars.next() {
        if character != '\u{1b}' {
            out.push(character);
            continue;
        }
        match chars.peek() {
            Some('[') => {
                chars.next();
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            }
            Some(']') => {
                chars.next();
                for next in chars.by_ref() {
                    if next == '\u{7}' {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stderr_progress_is_not_an_error() {
        assert!(is_non_error_stderr_line("[INFO] pulling"));
        assert!(is_non_error_stderr_line("#12 0.4 building"));
        assert!(!is_non_error_stderr_line("error: no such image"));
    }

    #[test]
    fn ansi_is_removed() {
        assert_eq!(strip_ansi("\u{1b}[32mok\u{1b}[0m"), "ok");
    }

    #[test]
    fn the_last_partial_line_is_not_lost() {
        let (lines, tail) = split_chunk("one\ntwo\nthr");
        assert_eq!(lines, vec!["one", "two"]);
        assert_eq!(tail, "thr");
    }

    #[test]
    fn a_failure_is_a_failure() {
        assert!(matches!(
            classify(Stream::Stdout, "[ERROR] docker is not running"),
            LogEntry::Error(_)
        ));
        assert!(matches!(
            classify(Stream::Stderr, "downloading 42%"),
            LogEntry::Stderr(_)
        ));
    }
}
