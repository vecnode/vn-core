//! A hex pattern, and the matcher that runs it over a buffer.
//!
//! This is the vocabulary of a body signature: bytes, `??` for one unknown byte, a gap written
//! `{n}`, `{n-m}` or `*`, and `(aa|bb)` for a choice. There is no regular expression, no
//! back-reference and no code, because a pattern is *data from outside the program* — it comes
//! with a signature database somebody else wrote. A pattern is a list of what must be where,
//! which is why it can be counted, bounded and refused before it is ever run.
//!
//! Two properties are load-bearing:
//!
//! - **Every match is budgeted.** A gap followed by a long run is the one construct that can
//!   cost more than the buffer is long, so each visit spends from a [`Budget`] and an exhausted
//!   budget ends the match without a panic and without a hang.
//! - **The anchor is the first literal run.** A pattern that begins with bytes is searched for by
//!   those bytes, so the common case costs one scan of the buffer rather than an attempted match
//!   at every offset.

use std::fmt;

/// How large a pattern, a gap and a match may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The most tokens one pattern may compile to.
    pub max_tokens: usize,
    /// The largest number of bytes one gap may express.
    pub max_gap: u32,
    /// The most alternatives one `(…)` group may hold.
    pub max_alternatives: usize,
    /// The deepest a `(…)` group may nest.
    pub max_depth: u8,
    /// The steps one match may spend before it gives up.
    pub max_steps: u64,
}

impl Default for Limits {
    fn default() -> Self {
        // Eight thousand tokens is far more than any published body signature needs, and a
        // megabyte is roughly the largest shift a real signature uses.
        Self {
            max_tokens: 8_192,
            max_gap: 1 << 20,
            max_alternatives: 64,
            max_depth: 4,
            max_steps: 1_000_000,
        }
    }
}

/// One token of a compiled pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Token {
    /// Exactly this byte.
    Byte(u8),
    /// `??`: one byte, any value.
    AnyByte,
    /// A gap: between `min` and `max` bytes, inclusive.
    Gap {
        /// The fewest bytes the gap may consume.
        min: u32,
        /// The most bytes the gap may consume.
        max: u32,
    },
    /// `(aa|bb)`: one of several token sequences.
    Alt(Vec<Vec<Token>>),
}

/// Why a pattern could not be compiled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternError {
    /// The pattern holds no token at all.
    Empty,
    /// A single `?` is not a wildcard; the format spells it `??`.
    SingleQuestion {
        /// The byte offset of the `?`.
        at: usize,
    },
    /// A hex byte was written with an odd number of digits.
    OddHex {
        /// The byte offset where the byte started.
        at: usize,
    },
    /// A character that is not hex appeared where a byte was expected.
    BadHex {
        /// The byte offset of the character.
        at: usize,
    },
    /// A `{…}` gap was not `{n}`, `{n-m}` or `{n-}`.
    BadGap {
        /// The byte offset of the `{`.
        at: usize,
    },
    /// A gap is larger than the limits allow.
    GapTooLarge {
        /// The byte offset of the `{`.
        at: usize,
    },
    /// A `(` was never closed.
    UnclosedGroup {
        /// The byte offset of the `(`.
        at: usize,
    },
    /// A `)` or `|` appeared outside a group.
    UnopenedGroup {
        /// The byte offset of the character.
        at: usize,
    },
    /// A character the format does not use.
    Unexpected {
        /// The byte offset of the character.
        at: usize,
        /// The character itself.
        found: char,
    },
    /// The pattern compiled to more tokens than the limits allow.
    TooManyTokens,
    /// The pattern nests groups deeper than the limits allow.
    TooDeep,
    /// A group holds more alternatives than the limits allow.
    TooManyAlternatives,
}

impl fmt::Display for PatternError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("the pattern is empty"),
            Self::SingleQuestion { at } => {
                write!(f, "a single `?` at byte {at} is not a wildcard; write `??`")
            }
            Self::OddHex { at } => write!(f, "the hex byte at {at} has an odd number of digits"),
            Self::BadHex { at } => write!(f, "the character at {at} is not hex"),
            Self::BadGap { at } => write!(f, "the gap at {at} is not `{{n}}`, `{{n-m}}` or `{{n-}}`"),
            Self::GapTooLarge { at } => write!(f, "the gap at {at} is larger than the limits allow"),
            Self::UnclosedGroup { at } => write!(f, "the group at {at} is never closed"),
            Self::UnopenedGroup { at } => write!(f, "the `)` or `|` at {at} has no group"),
            Self::Unexpected { at, found } => write!(f, "the character {found:?} at {at} is not used"),
            Self::TooManyTokens => f.write_str("the pattern has too many tokens"),
            Self::TooDeep => f.write_str("the pattern nests groups too deeply"),
            Self::TooManyAlternatives => f.write_str("a group has too many alternatives"),
        }
    }
}

impl std::error::Error for PatternError {}

/// A compiled pattern, ready to match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    tokens: Vec<Token>,
    anchor: Vec<u8>,
}

impl Pattern {
    /// Compile the hex text of a signature.
    ///
    /// Spaces and tabs between tokens are ignored, because a published signature database is
    /// written to be read. Everything else is refused with the byte offset that caused it.
    pub fn compile(text: &str, limits: &Limits) -> Result<Self, PatternError> {
        if !text.is_ascii() {
            // Every offset below is a byte offset, and a non-ASCII character would make the
            // reported positions disagree with the input.
            return Err(PatternError::BadHex { at: 0 });
        }
        let bytes = text.as_bytes();
        let mut at = 0;
        let tokens = sequence(bytes, &mut at, limits, 0, false)?;
        if at != bytes.len() {
            return Err(PatternError::Unexpected {
                at,
                found: char::from(bytes[at]),
            });
        }
        if tokens.is_empty() {
            return Err(PatternError::Empty);
        }
        let anchor = tokens
            .iter()
            .take_while(|token| matches!(token, Token::Byte(_)))
            .map(|token| match token {
                Token::Byte(byte) => *byte,
                _ => 0,
            })
            .collect();
        Ok(Self { tokens, anchor })
    }

    /// The tokens, for a test or a diagnostic.
    #[must_use]
    pub fn tokens(&self) -> &[Token] {
        &self.tokens
    }

    /// The leading literal run the search is anchored on; empty when the pattern does not
    /// begin with bytes.
    #[must_use]
    pub fn anchor(&self) -> &[u8] {
        &self.anchor
    }

    /// Find the first match at or after `from`, as `(start, end)` byte offsets.
    ///
    /// `None` means the pattern is not there **or** the budget ran out: the caller checks
    /// [`Budget::exhausted`] to tell those apart, because one is a fact about the file and the
    /// other is a fact about the scan.
    #[must_use]
    pub fn find(&self, haystack: &[u8], from: usize, budget: &mut Budget) -> Option<(usize, usize)> {
        if from > haystack.len() {
            return None;
        }
        if self.anchor.is_empty() {
            for start in from..=haystack.len() {
                if let Some(end) = match_from(&self.tokens, 0, haystack, start, budget) {
                    return Some((start, end));
                }
                if budget.exhausted() {
                    return None;
                }
            }
            return None;
        }

        let width = self.anchor.len();
        let mut at = from;
        while at + width <= haystack.len() {
            if &haystack[at..at + width] == self.anchor.as_slice() {
                if let Some(end) = match_from(&self.tokens, 0, haystack, at, budget) {
                    return Some((at, end));
                }
                if budget.exhausted() {
                    return None;
                }
            }
            at += 1;
        }
        None
    }

    /// Whether the pattern matches starting exactly at `at`.
    pub fn matches_at(&self, haystack: &[u8], at: usize, budget: &mut Budget) -> Option<usize> {
        match_from(&self.tokens, 0, haystack, at, budget)
    }
}

/// How much work one match may do before it gives up.
#[derive(Debug, Clone, Copy)]
pub struct Budget {
    remaining: u64,
    exhausted: bool,
}

impl Budget {
    /// A budget that may spend this many steps.
    #[must_use]
    pub fn new(steps: u64) -> Self {
        Self {
            remaining: steps,
            exhausted: false,
        }
    }

    /// Spend some steps; `false` means the budget is now exhausted and the caller must stop.
    pub fn spend(&mut self, steps: u64) -> bool {
        if self.exhausted {
            return false;
        }
        match self.remaining.checked_sub(steps) {
            Some(remaining) => {
                self.remaining = remaining;
                true
            }
            None => {
                self.remaining = 0;
                self.exhausted = true;
                false
            }
        }
    }

    /// Whether the budget ran out.
    #[must_use]
    pub fn exhausted(&self) -> bool {
        self.exhausted
    }

    /// How many steps are left.
    #[must_use]
    pub fn remaining(&self) -> u64 {
        self.remaining
    }
}

/// Match a token sequence from `index` at `pos`, returning the end offset.
fn match_from(
    tokens: &[Token],
    mut index: usize,
    haystack: &[u8],
    mut pos: usize,
    budget: &mut Budget,
) -> Option<usize> {
    loop {
        let Some(token) = tokens.get(index) else {
            return Some(pos);
        };
        if !budget.spend(1) {
            return None;
        }
        match token {
            Token::Byte(wanted) => {
                if haystack.get(pos) != Some(wanted) {
                    return None;
                }
                pos += 1;
                index += 1;
            }
            Token::AnyByte => {
                if pos >= haystack.len() {
                    return None;
                }
                pos += 1;
                index += 1;
            }
            Token::Gap { min, max } => {
                let lowest = *min as usize;
                let highest = (*max as usize).min(haystack.len() - pos);
                if lowest > highest {
                    return None;
                }
                for take in lowest..=highest {
                    if !budget.spend(1) {
                        return None;
                    }
                    if let Some(end) = match_from(tokens, index + 1, haystack, pos + take, budget) {
                        return Some(end);
                    }
                    if budget.exhausted() {
                        return None;
                    }
                }
                return None;
            }
            Token::Alt(alternatives) => {
                for alternative in alternatives {
                    if !budget.spend(1) {
                        return None;
                    }
                    if let Some(middle) = match_from(alternative, 0, haystack, pos, budget)
                        && let Some(end) = match_from(tokens, index + 1, haystack, middle, budget)
                    {
                        return Some(end);
                    }
                    if budget.exhausted() {
                        return None;
                    }
                }
                return None;
            }
        }
    }
}

/// Parse a sequence of tokens, stopping at `)` or `|` when inside a group.
fn sequence(
    bytes: &[u8],
    at: &mut usize,
    limits: &Limits,
    depth: u8,
    in_group: bool,
) -> Result<Vec<Token>, PatternError> {
    let mut tokens: Vec<Token> = Vec::new();
    while *at < bytes.len() {
        let byte = bytes[*at];
        match byte {
            b' ' | b'\t' | b'\r' | b'\n' => {
                *at += 1;
            }
            b')' | b'|' if in_group => break,
            b')' | b'|' => return Err(PatternError::UnopenedGroup { at: *at }),
            b'(' => {
                let opened = *at;
                *at += 1;
                if depth + 1 > limits.max_depth {
                    return Err(PatternError::TooDeep);
                }
                let mut alternatives: Vec<Vec<Token>> = Vec::new();
                loop {
                    alternatives.push(sequence(bytes, at, limits, depth + 1, true)?);
                    if alternatives.len() > limits.max_alternatives {
                        return Err(PatternError::TooManyAlternatives);
                    }
                    match bytes.get(*at) {
                        Some(b'|') => *at += 1,
                        Some(b')') => {
                            *at += 1;
                            break;
                        }
                        _ => return Err(PatternError::UnclosedGroup { at: opened }),
                    }
                }
                tokens.push(Token::Alt(alternatives));
            }
            b'?' => {
                if bytes.get(*at + 1) != Some(&b'?') {
                    return Err(PatternError::SingleQuestion { at: *at });
                }
                *at += 2;
                tokens.push(Token::AnyByte);
            }
            b'*' => {
                *at += 1;
                tokens.push(Token::Gap {
                    min: 0,
                    max: limits.max_gap,
                });
            }
            b'{' => {
                let opened = *at;
                *at += 1;
                let min = number(bytes, at).ok_or(PatternError::BadGap { at: opened })?;
                let max = match bytes.get(*at) {
                    Some(b'}') => min,
                    Some(b'-') => {
                        *at += 1;
                        match bytes.get(*at) {
                            Some(b'}') => limits.max_gap,
                            _ => number(bytes, at).ok_or(PatternError::BadGap { at: opened })?,
                        }
                    }
                    _ => return Err(PatternError::BadGap { at: opened }),
                };
                if bytes.get(*at) != Some(&b'}') {
                    return Err(PatternError::BadGap { at: opened });
                }
                *at += 1;
                if min > max || max > limits.max_gap {
                    return Err(PatternError::GapTooLarge { at: opened });
                }
                tokens.push(Token::Gap { min, max });
            }
            _ => {
                let started = *at;
                let high = hex(byte).ok_or(PatternError::BadHex { at: started })?;
                let Some(low) = bytes.get(started + 1).copied().and_then(hex) else {
                    return Err(PatternError::OddHex { at: started });
                };
                *at += 2;
                tokens.push(Token::Byte(high << 4 | low));
            }
        }
        if tokens.len() > limits.max_tokens {
            return Err(PatternError::TooManyTokens);
        }
    }
    Ok(tokens)
}

/// A decimal number, without allocating.
fn number(bytes: &[u8], at: &mut usize) -> Option<u32> {
    let started = *at;
    let mut value: u32 = 0;
    while let Some(byte) = bytes.get(*at).copied().filter(u8::is_ascii_digit) {
        value = value.checked_mul(10)?.checked_add(u32::from(byte - b'0'))?;
        *at += 1;
    }
    (*at > started).then_some(value)
}

/// One hex digit.
fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn budget() -> Budget {
        Budget::new(Limits::default().max_steps)
    }

    #[test]
    fn a_literal_pattern_matches_where_it_is() {
        let pattern = Pattern::compile("4d5a", &Limits::default()).expect("a pattern");
        assert_eq!(pattern.anchor(), [0x4d, 0x5a]);
        let hit = pattern.find(b"\x00\x01MZ\x02", 0, &mut budget());
        assert_eq!(hit, Some((2, 4)));
    }

    #[test]
    fn a_wildcard_matches_one_byte_and_no_more() {
        let pattern = Pattern::compile("4d??5a", &Limits::default()).expect("a pattern");
        assert!(pattern.find(b"MxZ", 0, &mut budget()).is_some());
        assert!(pattern.find(b"MZ", 0, &mut budget()).is_none());
        assert!(pattern.find(b"Mxyz", 0, &mut budget()).is_none());
    }

    #[test]
    fn a_gap_is_a_range() {
        let pattern = Pattern::compile("4d{2}5a", &Limits::default()).expect("a pattern");
        assert!(pattern.find(b"MabZ", 0, &mut budget()).is_some());
        assert!(pattern.find(b"MabcdZ", 0, &mut budget()).is_none());

        let ranged = Pattern::compile("4d{1-3}5a", &Limits::default()).expect("a pattern");
        assert!(ranged.find(b"MaZ", 0, &mut budget()).is_some());
        assert!(ranged.find(b"MabcZ", 0, &mut budget()).is_some());
        assert!(ranged.find(b"MabcdZ", 0, &mut budget()).is_none());
    }

    #[test]
    fn a_gap_with_no_upper_bound_stops_at_the_buffer() {
        let pattern = Pattern::compile("4d{2-}5a", &Limits::default()).expect("a pattern");
        assert!(pattern.find(b"MabcdefghZ", 0, &mut budget()).is_some());
    }

    #[test]
    fn an_alternative_matches_either_branch() {
        let pattern = Pattern::compile("(4d5a|5045)", &Limits::default()).expect("a pattern");
        assert!(pattern.find(b"MZ", 0, &mut budget()).is_some());
        assert!(pattern.find(b"PE", 0, &mut budget()).is_some());
        assert!(pattern.find(b"XX", 0, &mut budget()).is_none());
        assert!(pattern.anchor().is_empty(), "a choice is not an anchor");
    }

    #[test]
    fn nested_alternatives_are_read() {
        let pattern = Pattern::compile("4d(5a|(50|45)4b)", &Limits::default()).expect("a pattern");
        assert_eq!(pattern.find(b"MZ", 0, &mut budget()), Some((0, 2)));
        assert_eq!(pattern.find(b"MPK", 0, &mut budget()), Some((0, 3)));
        assert_eq!(pattern.find(b"MEK", 0, &mut budget()), Some((0, 3)));
    }

    #[test]
    fn spaces_between_tokens_are_ignored() {
        let spaced = Pattern::compile("4d 5a ?? 00", &Limits::default()).expect("a pattern");
        let tight = Pattern::compile("4d5a??00", &Limits::default()).expect("a pattern");
        assert_eq!(spaced, tight);
    }

    #[test]
    fn a_bad_pattern_is_refused_with_its_offset() {
        assert_eq!(
            Pattern::compile("4d5", &Limits::default()),
            Err(PatternError::OddHex { at: 2 })
        );
        assert_eq!(
            Pattern::compile("4d?5a", &Limits::default()),
            Err(PatternError::SingleQuestion { at: 2 })
        );
        assert_eq!(
            Pattern::compile("zz", &Limits::default()),
            Err(PatternError::BadHex { at: 0 })
        );
        assert_eq!(
            Pattern::compile("4d{2", &Limits::default()),
            Err(PatternError::BadGap { at: 2 })
        );
        assert_eq!(
            Pattern::compile("(4d5a", &Limits::default()),
            Err(PatternError::UnclosedGroup { at: 0 })
        );
        assert_eq!(
            Pattern::compile("4d5a)", &Limits::default()),
            Err(PatternError::UnopenedGroup { at: 4 })
        );
        assert_eq!(Pattern::compile("", &Limits::default()), Err(PatternError::Empty));
        assert_eq!(
            Pattern::compile("é", &Limits::default()),
            Err(PatternError::BadHex { at: 0 })
        );
    }

    #[test]
    fn a_gap_beyond_the_limits_is_refused() {
        let limits = Limits {
            max_gap: 16,
            ..Limits::default()
        };
        assert_eq!(
            Pattern::compile("4d{17}5a", &limits),
            Err(PatternError::GapTooLarge { at: 2 })
        );
        assert!(Pattern::compile("4d{16}5a", &limits).is_ok());
    }

    #[test]
    fn nesting_deeper_than_the_limits_is_refused() {
        let limits = Limits {
            max_depth: 2,
            ..Limits::default()
        };
        assert_eq!(Pattern::compile("(((4d)))", &limits), Err(PatternError::TooDeep));
        // Two levels is exactly the limit, so it is allowed; the third is the refusal.
        assert!(Pattern::compile("((4d))", &limits).is_ok());
        assert!(Pattern::compile("(4d|5a)", &limits).is_ok());
    }

    #[test]
    fn a_hostile_pattern_exhausts_its_budget_rather_than_hanging() {
        // A gap followed by a gap: every take of the first is tried against the rest, which is
        // the shape a match budget exists for.
        let pattern = Pattern::compile("{0-}{0-}ff", &Limits::default()).expect("a pattern");
        let mut small = Budget::new(64);
        let haystack = vec![0_u8; 4_096];
        assert!(pattern.find(&haystack, 0, &mut small).is_none());
        assert!(small.exhausted(), "the budget, not the file, ended it");
    }

    #[test]
    fn a_budget_that_is_exactly_enough_still_matches() {
        let pattern = Pattern::compile("4d5a", &Limits::default()).expect("a pattern");
        let mut budget = Budget::new(3);
        assert_eq!(pattern.find(b"MZ", 0, &mut budget), Some((0, 2)));
        assert!(!budget.exhausted());
    }
}
