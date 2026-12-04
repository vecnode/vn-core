//! What a parser could not use, said out loud.
//!
//! A parser of hostile input is allowed to be partial: a document is real, and one stream it
//! cannot decode is not a reason to refuse the other nine hundred. What it is not allowed to do
//! is be *quietly* partial. `vn-pdf` grew a typed `Problem` for this, ranger's signature loader
//! grew a `Vec<String>` of notes for the same reason, and the launcher's checksum reader does
//! neither — it skips a malformed line and reports "not in the checksums", which is a different
//! sentence from the true one.
//!
//! This module is the collection those three kept rebuilding, with the two properties a parser
//! actually needs:
//!
//! 1. **Bounded.** A hostile document can produce a problem per page, per object, per byte. The
//!    collection has a capacity and, past it, counts instead of allocating — so a bomb is three
//!    integers rather than a gigabyte of sentences.
//! 2. **Deduplicated.** The same gap reported five hundred times is one gap. A document whose
//!    every page uses one unmapped font produces one problem, not five hundred.
//!
//! The kind is a `&'static str` rather than an enum so that a crate's own vocabulary stays in
//! the crate: `vn-pdf` names `"unsupported filter"`, ranger names `"unreadable database"`, and
//! neither has to widen a shared enum to add a case.

use std::fmt;

/// How many problems a [`Problems`] collects unless the caller says otherwise.
pub const DEFAULT_CAPACITY: usize = 64;

/// One thing a parser could not use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// A stable, untranslated label for the kind of gap.
    ///
    /// Compared by value, so two problems of one kind share it; never shown to a person
    /// directly — [`Problem::sentence`] is what a window draws.
    pub kind: &'static str,
    /// The sentence a person reads, in the application's own words.
    pub sentence: String,
}

/// A bounded, deduplicated list of what a parser could not use.
///
/// Empty is the normal result: a parser that understood everything says so by saying nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problems {
    entries: Vec<Problem>,
    capacity: usize,
    dropped: usize,
}

impl Default for Problems {
    /// A collection sized at [`DEFAULT_CAPACITY`].
    fn default() -> Self {
        Self::new(DEFAULT_CAPACITY)
    }
}

impl Problems {
    /// An empty collection that will hold `capacity` problems.
    ///
    /// A capacity of zero is treated as one, for the same reason [`Window`] does it: a
    /// collection that can hold nothing is not a collection, and silently discarding the *first*
    /// problem is worse than keeping it.
    ///
    /// [`Window`]: crate::window::Window
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            entries: Vec::new(),
            capacity: capacity.max(1),
            dropped: 0,
        }
    }

    /// Record a problem, returning whether it was stored.
    ///
    /// A problem identical to one already recorded — same kind, same sentence — is not stored
    /// again: the same gap reported five hundred times is one gap. A problem recorded after the
    /// capacity is full increments [`Problems::dropped`] and allocates nothing.
    pub fn push(&mut self, kind: &'static str, sentence: impl Into<String>) -> bool {
        let sentence = sentence.into();
        if self
            .entries
            .iter()
            .any(|problem| problem.kind == kind && problem.sentence == sentence)
        {
            return false;
        }
        if self.entries.len() >= self.capacity {
            self.dropped += 1;
            return false;
        }
        self.entries.push(Problem { kind, sentence });
        true
    }

    /// How many problems were kept.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether nothing was kept.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// How many problems the collection holds at most.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// How many problems were dropped after the capacity was reached.
    ///
    /// A caller that draws a count must add "and N more" when this is not zero; a count that
    /// silently stops at the cap is a lie the panel tells every time a document is bad.
    #[must_use]
    pub fn dropped(&self) -> usize {
        self.dropped
    }

    /// Whether anything was dropped.
    #[must_use]
    pub fn is_truncated(&self) -> bool {
        self.dropped > 0
    }

    /// The problems, in the order they were first recorded.
    pub fn iter(&self) -> impl Iterator<Item = &Problem> {
        self.entries.iter()
    }

    /// Whether a problem of this kind was recorded.
    #[must_use]
    pub fn has(&self, kind: &str) -> bool {
        self.entries.iter().any(|problem| problem.kind == kind)
    }

    /// How many problems of this kind were kept.
    #[must_use]
    pub fn count_of(&self, kind: &str) -> usize {
        self.entries.iter().filter(|problem| problem.kind == kind).count()
    }

    /// Drop every problem, keeping the capacity.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.dropped = 0;
    }
}

impl fmt::Display for Problems {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, problem) in self.entries.iter().enumerate() {
            if index > 0 {
                f.write_str("; ")?;
            }
            f.write_str(&problem.sentence)?;
        }
        if self.dropped > 0 {
            if !self.entries.is_empty() {
                f.write_str("; ")?;
            }
            write!(f, "and {} more", self.dropped)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_collection_says_nothing() {
        let problems = Problems::new(8);
        assert!(problems.is_empty());
        assert_eq!(problems.len(), 0);
        assert!(!problems.is_truncated());
        assert_eq!(problems.to_string(), "");
    }

    #[test]
    fn problems_keep_the_order_they_were_first_seen() {
        let mut problems = Problems::new(8);
        assert!(problems.push("missing font", "the font F3 was not decoded"));
        assert!(problems.push("unsupported filter", "a stream uses JBIG2"));
        let sentences: Vec<&str> = problems.iter().map(|p| p.sentence.as_str()).collect();
        assert_eq!(sentences, ["the font F3 was not decoded", "a stream uses JBIG2"]);
    }

    #[test]
    fn the_same_gap_five_hundred_times_is_one_gap() {
        let mut problems = Problems::new(64);
        for page in 1..=500 {
            // The same sentence on every page, because the sentence names the font rather
            // than the page: one unmapped font is one problem.
            let _ = page;
            problems.push("missing to-unicode", "the font F3 has no /ToUnicode map");
        }
        assert_eq!(problems.len(), 1);
        assert_eq!(problems.count_of("missing to-unicode"), 1);
        assert!(!problems.is_truncated());
    }

    #[test]
    fn a_different_sentence_is_a_different_problem() {
        let mut problems = Problems::new(8);
        problems.push("missing to-unicode", "the font F3 has no /ToUnicode map");
        problems.push("missing to-unicode", "the font F7 has no /ToUnicode map");
        assert_eq!(problems.len(), 2);
        assert_eq!(problems.count_of("missing to-unicode"), 2);
    }

    #[test]
    fn past_the_capacity_a_problem_is_counted_not_stored() {
        let mut problems = Problems::new(2);
        assert!(problems.push("a", "one"));
        assert!(problems.push("b", "two"));
        assert!(!problems.push("c", "three"));
        assert_eq!(problems.len(), 2);
        assert_eq!(problems.dropped(), 1);
        assert!(problems.is_truncated());
        assert!(!problems.has("c"));
    }

    #[test]
    fn a_capacity_of_zero_still_keeps_the_first_problem() {
        let mut problems = Problems::new(0);
        assert_eq!(problems.capacity(), 1);
        assert!(problems.push("a", "one"));
        assert!(!problems.push("b", "two"));
        assert_eq!(problems.len(), 1);
        assert_eq!(problems.dropped(), 1);
    }

    #[test]
    fn the_kind_is_asked_about_by_value() {
        let mut problems = Problems::new(8);
        problems.push("missing font", "the font F3 was not decoded");
        assert!(problems.has("missing font"));
        assert!(!problems.has("missing to-unicode"));
        assert_eq!(problems.count_of("missing font"), 1);
    }

    #[test]
    fn clearing_keeps_the_capacity_and_forgets_the_dropped_count() {
        let mut problems = Problems::new(1);
        problems.push("a", "one");
        problems.push("b", "two");
        assert_eq!(problems.dropped(), 1);
        problems.clear();
        assert!(problems.is_empty());
        assert_eq!(problems.dropped(), 0);
        assert_eq!(problems.capacity(), 1);
        assert!(problems.push("c", "three"));
    }

    #[test]
    fn a_display_joins_the_sentences_and_says_what_was_dropped() {
        let mut problems = Problems::new(2);
        problems.push("a", "the first thing");
        problems.push("b", "the second thing");
        assert_eq!(problems.to_string(), "the first thing; the second thing");
        problems.push("c", "the third thing");
        assert_eq!(
            problems.to_string(),
            "the first thing; the second thing; and 1 more"
        );
    }

    #[test]
    fn the_default_collection_is_the_stated_capacity() {
        let mut problems = Problems::default();
        assert_eq!(problems.capacity(), DEFAULT_CAPACITY);
        assert!(problems.push("a", "one"));
        assert_eq!(problems.to_string(), "one");
    }

    #[test]
    fn a_problem_dropped_after_a_clear_is_still_counted() {
        // The separator must not double up when the kept list is rebuilt: the display reads
        // "three; and 1 more", not "; and 1 more" or "three;; and 1 more".
        let mut problems = Problems::new(1);
        problems.push("a", "one");
        problems.push("b", "two");
        problems.clear();
        problems.push("c", "three");
        problems.push("d", "four");
        assert_eq!(problems.to_string(), "three; and 1 more");
    }
}
