//! The level, the record and the filter of a log line, as data.
//!
//! A log is three things a program must agree about with itself: **what happened** (a
//! [`Record`]), **how loud it is** (a [`Level`]) and **who is allowed to say it** (a
//! [`Filter`]). Every application in the suite writes through the `log` facade, whose
//! `target` is the module path — which is what makes `vn_net::http=warn` a filter over
//! modules rather than a second logging system.
//!
//! Nothing here reads the clock, opens a file or starts a thread. The timestamp is a
//! field, the sink is the caller's, and the format is a value. That is what lets the
//! writer, the viewer and a test share one definition of "a log line" without any of
//! them owning the others.
//!
//! The line is the text format the suite writes:
//!
//! ```text
//! 2026-12-05T10:43:14.123Z INFO  vn_net::http: GET https://example.invalid
//! ```
//!
//! [`parse_line`] reads it back into a borrowed [`Line`], so a viewer can walk a file
//! without allocating, and [`Record`] is the owned form a channel or a window keeps.

use core::fmt;

use crate::report::Problems;
use crate::time;

/// The most bytes [`parse_line`] will look at.
///
/// A log line is written by us, so a line longer than this is either a corrupted file or
/// something that is not one of ours. Refusing it keeps a parser of a local file from
/// becoming a parser of arbitrary text.
pub const MAX_LINE_BYTES: usize = 64 * 1024;

/// How loud a record is.
///
/// The order is the one a filter uses: `Error` is the most severe and `Trace` the least,
/// so `level <= limit` is "this level is allowed". Deriving `Ord` is deliberate — a
/// viewer sorts by it, and a hand-written rank would be one more thing to get wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// Something failed.
    Error,
    /// Something is worth looking at but did not fail.
    Warn,
    /// The ordinary progress of the program.
    Info,
    /// Detail a developer asked for.
    Debug,
    /// Detail a developer asks for one module at a time.
    Trace,
}

impl Level {
    /// Every level, most severe first.
    pub const ALL: [Self; 5] = [Self::Error, Self::Warn, Self::Info, Self::Debug, Self::Trace];

    /// The four-letter spelling the line carries.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warn => "WARN",
            Self::Info => "INFO",
            Self::Debug => "DEBUG",
            Self::Trace => "TRACE",
        }
    }

    /// Read a level, case-insensitively.
    ///
    /// `WARN` and `WARNING` are both accepted because both are written by hand in a
    /// `RUST_LOG` string; everything else is exact.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_uppercase().as_str() {
            "ERROR" | "ERR" => Some(Self::Error),
            "WARN" | "WARNING" => Some(Self::Warn),
            "INFO" => Some(Self::Info),
            "DEBUG" => Some(Self::Debug),
            "TRACE" => Some(Self::Trace),
            _ => None,
        }
    }
}

impl fmt::Display for Level {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// One line of the log, owned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// Milliseconds since the Unix epoch, UTC.
    pub time_unix_ms: i64,
    /// How loud it is.
    pub level: Level,
    /// The module that wrote it: a `log` target.
    pub target: String,
    /// The sentence itself.
    pub message: String,
    /// The source file, when the record carries one.
    pub file: Option<String>,
    /// The line in that file.
    pub line: Option<u32>,
}

impl Record {
    /// A record with a timestamp, a level, a target and a message.
    #[must_use]
    pub fn new(
        time_unix_ms: i64,
        level: Level,
        target: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            time_unix_ms,
            level,
            target: target.into(),
            message: message.into(),
            file: None,
            line: None,
        }
    }

    /// Attach the source location, when the writer knows it.
    #[must_use]
    pub fn at(mut self, file: impl Into<String>, line: u32) -> Self {
        self.file = Some(file.into());
        self.line = Some(line);
        self
    }

    /// The timestamp as the suite writes it: `YYYY-MM-DDTHH:MM:SS.mmmZ`.
    #[must_use]
    pub fn timestamp(&self) -> String {
        time::format_unix_millis(self.time_unix_ms)
    }
}

impl fmt::Display for Record {
    /// The text line, with no newline.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} {:<5} {}: {}",
            self.timestamp(),
            self.level.as_str(),
            self.target,
            self.message
        )
    }
}

/// A line read back from the text format, borrowing from it.
///
/// The timestamp is parsed into milliseconds so a caller can sort and age the record;
/// the target and the message are slices, so walking a whole file allocates nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line<'a> {
    /// Milliseconds since the Unix epoch, UTC.
    pub time_unix_ms: i64,
    /// How loud it is.
    pub level: Level,
    /// The module that wrote it.
    pub target: &'a str,
    /// The sentence itself.
    pub message: &'a str,
}

impl Line<'_> {
    /// The owned record this line describes.
    #[must_use]
    pub fn to_record(self) -> Record {
        Record::new(self.time_unix_ms, self.level, self.target, self.message)
    }
}

/// Read one text line.
///
/// Returns `None` for anything that is not a line this module writes: a truncated
/// timestamp, an unknown level, no `target: ` separator. A caller that keeps a file of
/// them reports the refusal rather than guessing, which is the same rule the parsers in
/// this crate follow.
#[must_use]
pub fn parse_line(line: &str) -> Option<Line<'_>> {
    let line = line.trim_end_matches(['\r', '\n']);
    if line.len() > MAX_LINE_BYTES {
        return None;
    }
    let (stamp, rest) = line.split_once(' ')?;
    let time_unix_ms = parse_stamp(stamp)?;
    let rest = rest.trim_start();
    let (level, rest) = rest.split_once(' ')?;
    let level = Level::parse(level)?;
    let rest = rest.trim_start();
    let (target, message) = rest.split_once(": ")?;
    if target.is_empty() || target.len() > 200 {
        return None;
    }
    Some(Line {
        time_unix_ms,
        level,
        target,
        message,
    })
}

/// Parse `YYYY-MM-DDTHH:MM:SS.mmmZ` into milliseconds.
fn parse_stamp(stamp: &str) -> Option<i64> {
    if let Some((base, fraction)) = stamp.split_once('.') {
        let millis = fraction.strip_suffix('Z')?;
        if millis.len() != 3 || !millis.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let millis: i64 = millis.parse().ok()?;
        // `base` is `YYYY-MM-DDTHH:MM:SS`, a shape `parse_iso` accepts with no offset;
        // asking for a temporary string here would allocate on every line of a file.
        let parts = time::parse_iso(base)?;
        Some(parts.to_unix().saturating_mul(1_000).saturating_add(millis))
    } else {
        let parts = time::parse_iso(stamp)?;
        Some(parts.to_unix().saturating_mul(1_000))
    }
}

/// One `target=level` rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Directive {
    /// A module target: compared as a prefix at a `::` boundary.
    pub target: String,
    /// The most verbose level that target may write.
    pub level: Level,
}

/// Which modules may write, and how loudly.
///
/// The default is the level a program starts with; every directive raises or lowers one
/// target. Matching takes the **longest** matching target, so `vn_platform=debug` does not
/// silence `vn_platform::log=warn`. A target that is a prefix of another only matches at a
/// module boundary: `vn_net` covers `vn_net::http` and not `vn_network`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filter {
    directives: Vec<Directive>,
    default: Level,
}

impl Filter {
    /// A filter with only a default level.
    #[must_use]
    pub fn new(default: Level) -> Self {
        Self {
            directives: Vec::new(),
            default,
        }
    }

    /// Add a target rule. A later rule for the same target wins.
    #[must_use]
    pub fn with(mut self, target: impl Into<String>, level: Level) -> Self {
        self.directives.push(Directive {
            target: target.into(),
            level,
        });
        self
    }

    /// Read a `RUST_LOG`-shaped string: `info`, `vn_net=debug`, `info,vn_ui=warn`.
    ///
    /// A token without `=` sets the default; a token with one sets that target. A token
    /// that parses as neither is reported through [`Problems`] and skipped — a typo in
    /// one directive must not disable the rest, and it must not be silent either.
    #[must_use]
    pub fn parse(text: &str, default: Level) -> (Self, Problems) {
        let mut filter = Self::new(default);
        let mut problems = Problems::new(8);
        for token in text.split(',') {
            let token = token.trim();
            if token.is_empty() {
                continue;
            }
            match token.rsplit_once('=') {
                Some((target, level)) => {
                    let target = target.trim();
                    match Level::parse(level) {
                        Some(level) if !target.is_empty() => filter.directives.push(Directive {
                            target: target.to_owned(),
                            level,
                        }),
                        _ => {
                            problems.push("directive", format!("`{token}` is not a target=level directive"));
                        }
                    }
                }
                None => match Level::parse(token) {
                    Some(level) => filter.default = level,
                    None => {
                        problems.push("directive", format!("`{token}` is not a level or a directive"));
                    }
                },
            }
        }
        (filter, problems)
    }

    /// The level in force for `target`.
    #[must_use]
    pub fn level_for(&self, target: &str) -> Level {
        let mut best: Option<(&str, Level)> = None;
        for directive in &self.directives {
            if !target_matches(&directive.target, target) {
                continue;
            }
            if best.is_none_or(|(name, _)| directive.target.len() >= name.len()) {
                best = Some((&directive.target, directive.level));
            }
        }
        best.map_or(self.default, |(_, level)| level)
    }

    /// Whether a record at `level` from `target` is allowed.
    #[must_use]
    pub fn enabled(&self, target: &str, level: Level) -> bool {
        level <= self.level_for(target)
    }

    /// The default level, for a writer that has to set the facade's global maximum.
    #[must_use]
    pub fn default_level(&self) -> Level {
        self.default
    }

    /// The most verbose level any target may write.
    #[must_use]
    pub fn max_level(&self) -> Level {
        self.directives
            .iter()
            .map(|directive| directive.level)
            .chain([self.default])
            .max()
            .unwrap_or(self.default)
    }

    /// The rules, in the order they were written.
    #[must_use]
    pub fn directives(&self) -> &[Directive] {
        &self.directives
    }
}

/// Whether `target` is `name` or a module inside it.
#[must_use]
pub fn target_matches(name: &str, target: &str) -> bool {
    target == name
        || target
            .strip_prefix(name)
            .is_some_and(|rest| rest.starts_with("::"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_is_read_case_insensitively() {
        assert_eq!(Level::parse("warn"), Some(Level::Warn));
        assert_eq!(Level::parse(" WARNING "), Some(Level::Warn));
        assert_eq!(Level::parse("TRACE"), Some(Level::Trace));
        assert_eq!(Level::parse("loud"), None);
    }

    #[test]
    fn severity_orders_error_first() {
        assert!(Level::Error < Level::Warn);
        assert!(Level::Warn < Level::Info);
        assert!(Level::Info < Level::Debug);
        assert!(Level::Debug < Level::Trace);
    }

    #[test]
    fn a_target_matches_its_modules_and_not_its_lookalikes() {
        assert!(target_matches("vn_net", "vn_net"));
        assert!(target_matches("vn_net", "vn_net::http"));
        assert!(target_matches("vn_net::http", "vn_net::http"));
        assert!(!target_matches("vn_net", "vn_network"));
        assert!(!target_matches("vn_net", "vn_netx::http"));
        assert!(!target_matches("vn_net::http", "vn_net"));
    }

    #[test]
    fn the_longest_directive_wins() {
        let filter = Filter::new(Level::Info)
            .with("vn_platform", Level::Debug)
            .with("vn_platform::log", Level::Warn);
        assert_eq!(filter.level_for("vn_platform"), Level::Debug);
        assert_eq!(filter.level_for("vn_platform::log"), Level::Warn);
        assert_eq!(filter.level_for("vn_platform::paths"), Level::Debug);
        assert_eq!(filter.level_for("vn_net"), Level::Info);
    }

    #[test]
    fn enabled_is_the_severity_floor() {
        let filter = Filter::new(Level::Warn);
        assert!(filter.enabled("anything", Level::Error));
        assert!(filter.enabled("anything", Level::Warn));
        assert!(!filter.enabled("anything", Level::Info));
    }

    #[test]
    fn a_directive_string_is_read_into_a_filter_and_its_problems() {
        let (filter, problems) = Filter::parse("info,vn_net=debug,not a directive", Level::Error);
        assert_eq!(filter.default_level(), Level::Info);
        assert_eq!(filter.level_for("vn_net::http"), Level::Debug);
        assert_eq!(filter.max_level(), Level::Debug);
        assert_eq!(problems.len(), 1);
        assert!(
            problems
                .iter()
                .next()
                .is_some_and(|problem| problem.kind == "directive")
        );
    }

    #[test]
    fn a_written_line_reads_back() {
        let record = Record::new(1_766_000_000_123, Level::Info, "vn_net::http", "GET /x: ok");
        let line = record.to_string();
        let parsed = parse_line(&line).expect("our own line parses");
        assert_eq!(parsed.time_unix_ms, record.time_unix_ms);
        assert_eq!(parsed.level, Level::Info);
        assert_eq!(parsed.target, "vn_net::http");
        assert_eq!(parsed.message, "GET /x: ok");
        assert_eq!(parsed.to_record(), record);
    }

    #[test]
    fn a_line_without_a_fraction_is_accepted() {
        let parsed = parse_line("2026-12-05T10:43:14Z WARN  vn_ui: a warning").expect("parses");
        assert_eq!(parsed.time_unix_ms % 1_000, 0);
        assert_eq!(parsed.level, Level::Warn);
    }

    #[test]
    fn malformed_lines_are_refused_rather_than_guessed() {
        for line in [
            "",
            "not a line",
            "2026-12-05T10:43:14.123Z LOUD vn_ui: message",
            "2026-12-05T10:43:14.123Z INFO no separator",
            "2026-12-05T10:43:14.12Z INFO vn_ui: two digits",
            "2026-12-05T10:43:14.123Z INFO : empty target",
        ] {
            assert!(parse_line(line).is_none(), "{line:?} must be refused");
        }
    }

    #[test]
    fn a_line_longer_than_the_cap_is_refused() {
        let mut line = String::from("2026-12-05T10:43:14.123Z INFO vn_ui: ");
        line.push_str(&"x".repeat(MAX_LINE_BYTES));
        assert!(parse_line(&line).is_none());
    }
}
