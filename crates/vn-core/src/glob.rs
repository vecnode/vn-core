//! Shell-style matching, for a vocabulary that is deliberately not a language.
//!
//! A rule pack, a catalogue filter and an allow-list all want to say "everything under
//! `target/*`" or "`*.dll`", and every one of them reaches for a regular expression first. That
//! is the wrong tool: a pattern language with groups, alternation and back-references is a
//! program by another name, and a program written by whoever supplies the rules. This is the
//! subset that answers the question — `*` for any run, `?` for one character — with two
//! properties that make it safe to run against data nobody vetted:
//!
//! 1. **It cannot backtrack exponentially.** The matcher is the two-pointer algorithm: a `*`
//!    remembers one place to resume, so `a*a*a*a*b` against a long run of `a`s is O(pattern ×
//!    text) and never the factorial walk a naive recursive matcher produces.
//! 2. **It does not allocate.** The pattern and the text are walked by byte offset, one
//!    character at a time, so a rule matched against every visible row of a frame costs no
//!    heap.
//!
//! Case folding is ASCII, and the limit is stated rather than hidden: `A` matches `a`, and `É`
//! matches only `É`. A caller that wants accented text to compare equal folds it first with
//! [`crate::search::fold`] — which is the same rule the search module already states, that
//! folding is for comparing and never for storing.

/// Whether `text` matches `pattern`, where `*` is any run and `?` is one character.
///
/// The whole text must match: there is no implicit wildcard at either end. Matching is
/// case-insensitive over ASCII; a non-ASCII character matches itself only.
///
/// **A star crosses a path separator.** This is a matcher over text, not a walker over a tree,
/// and it is the behaviour the rule vocabulary already depends on: `C:\Windows\*` matches
/// `C:\Windows\System32\cmd.exe`. A caller that means one path segment splits the path on its
/// separator first and matches the segment.
#[must_use]
pub fn glob(pattern: &str, text: &str) -> bool {
    let mut at_pattern = 0;
    let mut at_text = 0;
    // Where the last `*` was, and where in the text to resume if the tail fails.
    let mut star: Option<usize> = None;
    let mut resume = 0;

    while at_text < text.len() {
        match (char_at(pattern, at_pattern), char_at(text, at_text)) {
            (Some(('?', width)), Some((_, advance))) => {
                at_pattern += width;
                at_text += advance;
            }
            (Some(('*', width)), _) => {
                star = Some(at_pattern);
                at_pattern += width;
                resume = at_text;
            }
            (Some((wanted, width)), Some((found, advance))) if fold(wanted) == fold(found) => {
                at_pattern += width;
                at_text += advance;
            }
            _ => {
                // No literal match and no `*` left to give ground: the text cannot match.
                let Some(star_at) = star else {
                    return false;
                };
                let Some((_, advance)) = char_at(text, resume) else {
                    return false;
                };
                resume += advance;
                at_pattern = star_at + 1;
                at_text = resume;
            }
        }
    }

    // A pattern may end in stars, which match the empty tail.
    while let Some(('*', width)) = char_at(pattern, at_pattern) {
        at_pattern += width;
    }
    at_pattern == pattern.len()
}

/// The character at a byte offset, with its width; `None` at the end.
fn char_at(text: &str, at: usize) -> Option<(char, usize)> {
    let ch = text.get(at..)?.chars().next()?;
    Some((ch, ch.len_utf8()))
}

/// ASCII case folding, which is the whole of what this matcher claims.
fn fold(ch: char) -> char {
    ch.to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_exact_match_is_a_match() {
        assert!(glob("invoice", "invoice"));
        assert!(glob("", ""));
        assert!(!glob("invoice", "invoices"));
        assert!(!glob("invoice", "an invoice"));
    }

    #[test]
    fn a_star_spans_any_run_including_none() {
        assert!(glob("*.dll", "kernel32.dll"));
        assert!(glob("*.dll", ".dll"), "a star matches nothing too");
        assert!(glob("a*b", "ab"));
        assert!(glob("a*b", "a very long run b"));
        assert!(!glob("a*b", "a very long run c"));
    }

    #[test]
    fn a_question_mark_is_exactly_one_character() {
        assert!(glob("a?c", "abc"));
        assert!(!glob("a?c", "ac"), "one character means one");
        assert!(!glob("a?c", "abbc"));
        assert!(glob("??", "€€"), "a character, not a byte");
        assert!(glob("?", "é"));
    }

    #[test]
    fn the_whole_text_has_to_match() {
        assert!(!glob("target", "target/file"), "no implicit wildcard");
        assert!(glob("target/*", "target/file"));
        assert!(glob("*target*", "the target file"));
    }

    #[test]
    fn case_is_folded_over_ascii_only() {
        assert!(glob("*.DLL", "kernel32.dll"));
        assert!(glob("Invoice*", "INVOICE-001"));
        // Documented limit: a non-ASCII letter matches itself only, because the fold is ASCII.
        assert!(!glob("É*", "école"));
        assert!(glob("É*", "École"));
    }

    #[test]
    fn consecutive_stars_collapse() {
        assert!(glob("a**b", "ab"));
        assert!(glob("***", "anything"));
        assert!(glob("*", ""));
    }

    #[test]
    fn a_pattern_that_is_only_stars_matches_everything() {
        for text in ["", "a", "a much longer string", "ação"] {
            assert!(glob("*", text), "{text:?}");
        }
    }

    #[test]
    fn a_pattern_starving_for_text_backtracks() {
        // The classic case that a naive matcher turns exponential: four stars and a tail that
        // is almost there. It must terminate and be right.
        assert!(glob("a*a*a*a*b", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaab"));
        assert!(!glob("a*a*a*a*b", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaac"));
    }

    #[test]
    fn a_path_pattern_matches_the_shape_a_rule_means() {
        assert!(glob(r"C:\Windows\System32\*.exe", r"C:\Windows\System32\cmd.exe"));
        // A star is not path-aware, and that is the documented contract: it crosses a
        // separator, which is what a rule vocabulary means by "under this folder".
        assert!(glob(
            r"C:\Windows\System32\*.exe",
            r"C:\Windows\System32\drivers\a.exe"
        ));
        assert!(!glob(
            r"C:\Windows\System32\*.exe",
            r"C:\Windows\System32\cmd.bat"
        ));
        assert!(glob("*/System32/*", "/c/Windows/System32/cmd.exe"));
    }

    #[test]
    fn a_non_ascii_text_is_walked_by_character() {
        assert!(glob("ação*", "ação-2024.pdf"));
        assert!(glob("*ção", "declaração"));
        assert!(glob("?ção", "ação"));
        assert!(!glob("?ção", "açção"));
    }
}
