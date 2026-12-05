//! A file of one record per line, read without losing the rest to one bad line.
//!
//! Append-only logs are how the suite survives a crash: ranger writes an intent before every
//! destructive act, vn-finance appends an invoice line and then syncs it, and vn-personal keeps
//! an activity log. They are all the same shape — one record per line, appended, never rewritten
//! — and they all meet the same two facts when they are read back:
//!
//! 1. **The last line may be torn.** A process that dies mid-write leaves half a line. That is a
//!    crash, not corruption, and it is not a reason to lose the nine hundred complete records
//!    before it.
//! 2. **A middle line may be wrong.** A hand-edited file, a disk that flipped a bit, a version
//!    that wrote a field the reader does not know. That is corruption, and it should be reported
//!    with its number rather than guessed at.
//!
//! This module owns that discipline and nothing else: the *format* is a closure the caller
//! supplies, so `vn-core` needs no JSON dependency and the line numbers, the torn-tail
//! distinction and the cap are written once.
//!
//! Both refusals land in a [`Problems`], which means a caller that wants to fail hard can ask
//! `problems.is_empty()` and one that wants to keep what it can simply keeps it.

use crate::report::Problems;

/// The kind a middle-of-file refusal is reported under.
pub const CORRUPT: &str = "line";

/// The kind a refusal of the final, unterminated line is reported under.
pub const TORN: &str = "torn tail";

/// The kind a cap that stopped the read is reported under.
pub const CAPPED: &str = "too many records";

/// Read one record per line, keeping what parses and reporting what does not.
///
/// - A trailing `\n` is a terminator, not an empty record.
/// - Blank and whitespace-only lines are skipped: an editor that adds one has not corrupted
///   anything.
/// - `\r\n` is accepted, because a file written on Windows is read on Linux.
/// - The last line without a terminator that fails to parse is reported as a **torn tail**, not
///   as a corrupt line, because the difference is a crash versus a defect and a person reading
///   the report can act on one of them.
/// - At most `cap` records are returned; the refusal says where the read stopped.
///
/// The parse closure returns the reason for a refusal, which becomes the sentence a person
/// reads. It may be called once per non-blank line.
pub fn read<T>(
    text: &str,
    cap: usize,
    mut parse: impl FnMut(&str) -> Result<T, String>,
) -> (Vec<T>, Problems) {
    let mut records = Vec::new();
    let mut problems = Problems::default();
    let total = text.lines().count();
    let torn = !text.is_empty() && !text.ends_with('\n');

    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        if line.trim().is_empty() {
            continue;
        }
        if records.len() >= cap {
            problems.push(CAPPED, format!("stopped after {cap} records, at line {number}"));
            break;
        }
        match parse(line) {
            Ok(record) => records.push(record),
            Err(reason) => {
                let kind = if torn && number == total { TORN } else { CORRUPT };
                problems.push(kind, format!("line {number}: {reason}"));
            }
        }
    }
    (records, problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A parser that accepts a line starting with `ok`.
    fn parse(line: &str) -> Result<String, String> {
        if line.starts_with("ok") {
            Ok(line.to_owned())
        } else {
            Err(String::from("not a record"))
        }
    }

    #[test]
    fn every_complete_line_is_a_record() {
        let (records, problems) = read("ok one\nok two\n", 100, parse);
        assert_eq!(records, ["ok one", "ok two"]);
        assert!(problems.is_empty());
    }

    #[test]
    fn a_trailing_newline_is_a_terminator_not_a_record() {
        let (records, _) = read("ok one\n", 100, parse);
        assert_eq!(records.len(), 1);
    }

    #[test]
    fn a_torn_last_line_is_named_as_one() {
        // The file ends without a newline *and* the last line does not parse: a crash mid-write.
        let (records, problems) = read("ok one\ngarbage", 100, parse);
        assert_eq!(records, ["ok one"]);
        assert_eq!(problems.len(), 1);
        assert!(problems.has(TORN), "{problems}");
        assert!(!problems.has(CORRUPT));
        assert!(problems.to_string().contains("line 2"), "{problems}");
    }

    #[test]
    fn a_bad_line_in_the_middle_is_corruption() {
        let (records, problems) = read("ok one\ngarbage\nok three\n", 100, parse);
        assert_eq!(records, ["ok one", "ok three"]);
        assert!(problems.has(CORRUPT));
        assert!(!problems.has(TORN));
        assert!(problems.to_string().contains("line 2"), "{problems}");
    }

    #[test]
    fn a_torn_line_that_parses_is_just_a_record() {
        // A complete record whose writer did not get to the newline is not a problem.
        let (records, problems) = read("ok one\nok two", 100, parse);
        assert_eq!(records, ["ok one", "ok two"]);
        assert!(problems.is_empty(), "{problems}");
    }

    #[test]
    fn a_blank_line_is_skipped_and_does_not_shift_the_numbers() {
        let (records, problems) = read("ok one\n\n   \ngarbage\n", 100, parse);
        assert_eq!(records, ["ok one"]);
        assert!(problems.to_string().contains("line 4"), "{problems}");
    }

    #[test]
    fn windows_line_endings_are_read() {
        let (records, problems) = read("ok one\r\nok two\r\n", 100, parse);
        assert_eq!(records, ["ok one", "ok two"]);
        assert!(problems.is_empty());
    }

    #[test]
    fn the_cap_stops_the_read_and_says_where() {
        let text = "ok a\nok b\nok c\n";
        let (records, problems) = read(text, 2, parse);
        assert_eq!(records.len(), 2);
        assert!(problems.has(CAPPED), "{problems}");
        assert!(problems.to_string().contains("line 3"), "{problems}");
    }

    #[test]
    fn an_empty_file_is_no_records_and_no_problems() {
        let (records, problems) = read("", 100, parse);
        assert!(records.is_empty());
        assert!(problems.is_empty());
    }

    #[test]
    fn a_file_of_only_bad_lines_reports_each_one_once() {
        let (records, problems) = read("bad\nworse\n", 100, parse);
        assert!(records.is_empty());
        assert_eq!(problems.len(), 2);
        assert_eq!(problems.count_of(CORRUPT), 2);
    }

    #[test]
    fn the_closure_is_called_only_for_non_blank_lines() {
        let mut seen = 0;
        let _ = read("ok a\n\nbad\n", 100, |line| {
            seen += 1;
            parse(line)
        });
        assert_eq!(seen, 2);
    }
}
