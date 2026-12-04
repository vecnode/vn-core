//! Finding what a person typed.
//!
//! Four applications filter a list by a query, and all four do the same three things: trim,
//! `to_lowercase`, `contains`. That is correct for English and wrong for Portuguese: typing
//! `acao` finds nothing in `ação`, and typing `ação` finds nothing in a document stored as
//! `ac\u{327}ao`. The comparison has to be folded; the *value* must not be.
//!
//! Two rules follow from that, and the whole module is built around them:
//!
//! 1. **Folding is for matching.** [`fold`] exists so a caller can compare, and the bytes of a
//!    receipt, a quotation or a stored name never go through it. `vn-finance` already tests
//!    that "an accent stripped is a different sentence", and that stays true.
//! 2. **A match is a range in the original.** [`find`] returns [`Hit::at`] as byte offsets
//!    into the string the caller passed, so a filter can highlight what matched without
//!    translating indices back through a lowercased copy — the step every hand-written filter
//!    gets wrong when it slices the original with offsets from the folded string.
//!
//! The scan is a Knuth–Morris–Pratt pass: one char at a time over the haystack, with the
//! automaton built once in [`Query::new`]. A haystack of four thousand `a`s and a query that
//! almost matches costs one pass, not four thousand, which is what makes this safe to run
//! over every visible row of every frame.

use std::borrow::Cow;
use std::ops::Range;

/// The most characters a query may keep.
///
/// A query is built once per keystroke, so it may allocate; a paste of a megabyte must not
/// buy a megabyte of automaton on the frame thread. A query longer than this is truncated on
/// a character boundary, which is a stated limit rather than a silent one: nobody types 256
/// characters to filter a list. Compare [`Query::len`] with this constant to detect it.
pub const MAX_QUERY_CHARS: usize = 256;

/// A query, folded and prepared for matching.
///
/// Build it once when the text changes, not once per row: [`Query::new`] allocates the folded
/// characters and the automaton, and [`find`] then allocates nothing at all.
#[derive(Debug, Clone)]
pub struct Query {
    folded: Vec<char>,
    failure: Vec<usize>,
}

impl Query {
    /// Fold and prepare a query.
    ///
    /// The value is trimmed first, because a trailing space in a search field is almost always
    /// accidental, and truncated at [`MAX_QUERY_CHARS`]. An empty query matches nothing —
    /// [`find`] returns `None` rather than claiming every row.
    #[must_use]
    pub fn new(raw: &str) -> Self {
        let folded: Vec<char> = raw.trim().chars().map(fold_char).take(MAX_QUERY_CHARS).collect();
        let failure = failure_table(&folded);
        Self { folded, failure }
    }

    /// The number of characters the query holds, after folding and truncation.
    #[must_use]
    pub fn len(&self) -> usize {
        self.folded.len()
    }

    /// Whether the query holds nothing.
    ///
    /// An empty query is not an error: it is a search field that has been cleared, and the
    /// caller shows every row.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.folded.is_empty()
    }
}

/// Where a query matched, and whether it stands alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// Byte offsets into the original haystack, ready to slice or to highlight.
    pub at: Range<usize>,
    /// Whether the match is bounded by something that is not a word character.
    ///
    /// `true` for `ação` in `a ação`, `false` for the same query in `reação`. A caller that
    /// ranks results puts a whole word above a fragment; one that only filters ignores it.
    pub whole_word: bool,
}

/// Find `query` in `haystack`, folding case and the Portuguese accents.
///
/// Returns the **first** match, as byte offsets into `haystack`. Folding is per character, so
/// `ç` matches `c` and `ã` matches `a`, but a character that folds to more than one — `ß` to
/// `ss` — does not fold at all: the table is written out, and it says what it covers.
#[must_use]
pub fn find(haystack: &str, query: &Query) -> Option<Hit> {
    let needle = query.folded.as_slice();
    let length = needle.len();
    if length == 0 {
        return None;
    }

    let mut matched = 0;
    for (index, ch) in haystack.char_indices() {
        let folded = fold_char(ch);
        while matched > 0 && needle[matched] != folded {
            matched = query.failure[matched - 1];
        }
        if needle[matched] == folded {
            matched += 1;
        }
        if matched == length {
            let end = index + ch.len_utf8();
            let start = start_of_last(haystack, end, length);
            return Some(Hit {
                at: start..end,
                whole_word: is_whole_word(haystack, start, end),
            });
        }
    }
    None
}

/// Fold a value for matching: lowercase, and strip a Portuguese accent to its base letter.
///
/// Returned borrowed when there is nothing to change, so the common case costs one scan. Use
/// the result to *compare*; never to display, store or quote — [`safe`](crate::text::safe) and
/// the caller's own formatting are for that.
#[must_use]
pub fn fold(raw: &str) -> Cow<'_, str> {
    if !raw.chars().any(|ch| fold_char(ch) != ch) {
        return Cow::Borrowed(raw);
    }
    Cow::Owned(raw.chars().map(fold_char).collect())
}

/// One character, folded for comparison.
///
/// The table is written out rather than generated from `unicode-normalization`, because a
/// dependency in this crate is inherited by every application — including the two that
/// promise no network. It covers the Latin letters a Portuguese desktop meets: the ASCII
/// range, the Portuguese diacritics, and the neighbouring Latin-1 forms so that a name typed
/// in another language still matches.
fn fold_char(ch: char) -> char {
    match ch {
        'A'..='Z' => ch.to_ascii_lowercase(),
        'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' | 'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'Ç' | 'ç' => 'c',
        'È' | 'É' | 'Ê' | 'Ë' | 'è' | 'é' | 'ê' | 'ë' => 'e',
        'Ì' | 'Í' | 'Î' | 'Ï' | 'ì' | 'í' | 'î' | 'ï' => 'i',
        'Ñ' | 'ñ' => 'n',
        'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
        'Ù' | 'Ú' | 'Û' | 'Ü' | 'ù' | 'ú' | 'û' | 'ü' => 'u',
        'Ý' | 'ý' | 'ÿ' => 'y',
        other => other,
    }
}

/// The prefix table the scan uses to fall back without rescanning.
fn failure_table(needle: &[char]) -> Vec<usize> {
    let mut failure = vec![0; needle.len()];
    let mut length = 0;
    for index in 1..needle.len() {
        while length > 0 && needle[index] != needle[length] {
            length = failure[length - 1];
        }
        if needle[index] == needle[length] {
            length += 1;
        }
        failure[index] = length;
    }
    failure
}

/// The byte index where the last `count` characters of `haystack[..end]` begin.
fn start_of_last(haystack: &str, end: usize, count: usize) -> usize {
    let mut start = end;
    for _ in 0..count {
        let Some(ch) = haystack[..start].chars().next_back() else {
            return 0;
        };
        start -= ch.len_utf8();
    }
    start
}

/// Whether the match is bounded by non-word characters on both sides.
fn is_whole_word(haystack: &str, start: usize, end: usize) -> bool {
    let before = haystack[..start].chars().next_back();
    let after = haystack[end..].chars().next();
    !before.is_some_and(is_word) && !after.is_some_and(is_word)
}

/// What counts as part of a word: a letter, a digit or an underscore.
fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_exact_substring_is_found_with_its_range() {
        let hit = find("a invoice today", &Query::new("invoice"));
        let hit = hit.expect("a hit");
        assert_eq!(hit.at, 2..9);
        assert!(hit.whole_word);
        assert_eq!(&"a invoice today"[hit.at], "invoice");
    }

    #[test]
    fn case_is_folded_both_ways() {
        assert!(find("INVOICE", &Query::new("invoice")).is_some());
        assert!(find("invoice", &Query::new("INVOICE")).is_some());
        assert!(find("InVoice", &Query::new("iNvOiCe")).is_some());
    }

    #[test]
    fn a_portuguese_accent_is_folded_in_both_directions() {
        // The defect this module exists for: neither of these matches a `contains` today.
        let hit = find("Ação", &Query::new("acao")).expect("unaccented query, accented text");
        assert_eq!(&"Ação"[hit.at.clone()], "Ação");
        assert_eq!(hit.at, 0..6, "the range covers the accented original");
        assert!(find("acao", &Query::new("Ação")).is_some());
        assert!(find("declaração", &Query::new("declaracao")).is_some());
        assert!(find("RELAÇÃO", &Query::new("relacao")).is_some());
    }

    #[test]
    fn an_accent_is_not_smoothed_away_from_a_different_word() {
        // Folding is a comparison aid, not a correction: `pais` and `país` still compare
        // equal, which is why a caller must not replace a stored value with the folded one.
        assert!(find("país", &Query::new("pais")).is_some());
        assert!(find("pais", &Query::new("pais")).is_some());
    }

    #[test]
    fn a_word_inside_a_word_is_not_a_whole_word() {
        let inside = find("reação", &Query::new("acao")).expect("a hit");
        assert!(!inside.whole_word, "{inside:?}");
        let alone = find("uma ação", &Query::new("acao")).expect("a hit");
        assert!(alone.whole_word, "{alone:?}");
    }

    #[test]
    fn a_cleared_query_matches_nothing() {
        assert!(Query::new("").is_empty());
        assert!(Query::new("   ").is_empty());
        assert!(find("anything", &Query::new("")).is_none());
    }

    #[test]
    fn a_query_is_trimmed_before_it_is_folded() {
        assert_eq!(Query::new("  invoice \n").len(), 7);
        assert!(find("an invoice", &Query::new(" invoice ")).is_some());
    }

    #[test]
    fn a_long_query_is_truncated_rather_than_allocating_a_megabyte() {
        let long = "a".repeat(MAX_QUERY_CHARS * 4);
        assert_eq!(Query::new(&long).len(), MAX_QUERY_CHARS);
    }

    #[test]
    fn a_pathological_haystack_is_one_pass() {
        // A quadratic scan would take 4 000 * 4 000 steps here; this must be instant.
        let haystack = "a".repeat(4_000);
        let query = Query::new(&format!("{}b", "a".repeat(200)));
        assert!(find(&haystack, &query).is_none());
    }

    #[test]
    fn an_overlapping_repeat_still_finds_the_first_full_match() {
        let hit = find("aaaaab", &Query::new("aaab")).expect("a hit");
        assert_eq!(hit.at, 2..6);
    }

    #[test]
    fn a_match_can_end_at_the_last_character() {
        let hit = find("report.pdf", &Query::new("pdf")).expect("a hit");
        assert_eq!(hit.at, 7..10);
        assert!(hit.whole_word);
    }

    #[test]
    fn a_query_that_is_not_there_is_not_a_hit() {
        assert!(find("invoice", &Query::new("receipt")).is_none());
        assert!(find("", &Query::new("invoice")).is_none());
    }

    #[test]
    fn the_scan_agrees_with_a_naive_fold() {
        // The automaton is the part that can be subtly wrong, so every pair is also answered
        // the obvious way: fold both sides and ask whether one contains the other.
        let haystacks = [
            "",
            "a",
            "Ação",
            "reação",
            "invoice-2024-03.pdf",
            "aaaaab",
            "straße",
            "Declaração de alterações",
        ];
        let needles = [
            "a",
            "acao",
            "AÇÃO",
            "invoice",
            "aaab",
            "strasse",
            "alteracoes",
            "zzz",
            "ção",
        ];
        for haystack in haystacks {
            for needle in needles {
                let query = Query::new(needle);
                assert!(!query.is_empty());
                let expected = fold(haystack).contains(&*fold(needle.trim()));
                assert_eq!(
                    find(haystack, &query).is_some(),
                    expected,
                    "{haystack:?} / {needle:?}"
                );
            }
        }
    }

    #[test]
    fn fold_borrows_when_there_is_nothing_to_change() {
        assert!(matches!(fold("invoice.pdf"), Cow::Borrowed(_)));
        assert!(matches!(fold("ação"), Cow::Owned(_)));
        assert_eq!(fold("AÇÃO"), "acao");
        assert_eq!(fold("Declaração"), "declaracao");
    }

    #[test]
    fn a_character_that_folds_to_two_is_left_alone() {
        // Documented limit: `ß` is not `ss` here, because folding is per character.
        assert_eq!(fold("straße"), "straße");
        assert!(find("straße", &Query::new("strasse")).is_none());
    }
}
