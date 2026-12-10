//! Reading BibTeX: the entries a `.bib` file holds, without touching the disk.
//!
//! A bibliography is text a person or Zotero wrote, and it is not always valid. This reader
//! is deliberately forgiving, because one broken entry should cost that entry and not the
//! whole file. Values are kept as they were written, minus the outer braces or quotes: the
//! window shows what the file says, and a LaTeX-to-Unicode pass would be a second reading of
//! the same text that nobody asked for.

/// One entry in a BibTeX file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    /// The citation key, e.g. `arandas2026notas`.
    pub key: String,
    /// The entry type, lowercased: `article`, `book`, …
    pub kind: String,
    /// `title`, when the entry has one.
    pub title: Option<String>,
    /// The `author` field, split on a standalone `and`.
    pub authors: Vec<String>,
    /// `year`.
    pub year: Option<String>,
    /// `journal`, `booktitle` or `publisher`, whichever the entry names first.
    pub venue: Option<String>,
    /// `doi`.
    pub doi: Option<String>,
    /// `url`.
    pub url: Option<String>,
}

/// Parse BibTeX text into the entries it holds.
///
/// Entries may appear in any order. `@comment`, `@preamble` and `@string` are skipped rather
/// than read, and an entry that does not parse is dropped while the next one is still read.
/// Text outside an entry, including a trailing note, is ignored, which is what lets the same
/// reader take a Zotero export and a hand-written file.
#[must_use]
pub fn parse(text: &str) -> Vec<Entry> {
    let chars: Vec<char> = text.chars().collect();
    let mut entries = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        if chars[at] != '@' {
            at += 1;
            continue;
        }
        match entry_at(&chars, at) {
            Step::Entry(entry, next) => {
                entries.push(entry);
                at = next;
            }
            Step::Skip(next) => at = next,
            Step::NotAnEntry => at += 1,
        }
    }
    entries
}

/// What one `@` turned out to be, and where reading resumes.
enum Step {
    /// A parsed entry, and the index after its closing delimiter.
    Entry(Entry, usize),
    /// A construct that is deliberately not an entry (a comment, a string, a broken entry),
    /// and the index after it.
    Skip(usize),
    /// An `@` that does not start an entry at all.
    NotAnEntry,
}

/// Read the entry that starts at `at`, an index holding `@`.
fn entry_at(chars: &[char], at: usize) -> Step {
    let mut index = at + 1;
    let type_start = index;
    while index < chars.len() && chars[index].is_ascii_alphabetic() {
        index += 1;
    }
    if index == type_start {
        return Step::NotAnEntry;
    }
    let kind: String = chars[type_start..index]
        .iter()
        .collect::<String>()
        .to_ascii_lowercase();
    while index < chars.len() && chars[index].is_whitespace() {
        index += 1;
    }
    let Some(&open) = chars.get(index) else {
        return Step::NotAnEntry;
    };
    if open != '{' && open != '(' {
        return Step::NotAnEntry;
    }
    let Some(after) = skip_balanced(chars, index) else {
        // An entry that never closes swallows the rest of the file: there is nowhere to
        // resume that would not be inside it.
        return Step::Skip(chars.len());
    };
    if matches!(kind.as_str(), "comment" | "preamble" | "string") {
        return Step::Skip(after);
    }
    let close = if open == '{' { '}' } else { ')' };
    if chars.get(after.saturating_sub(1)) != Some(&close) {
        return Step::Skip(after);
    }
    match parse_body(chars, index + 1, after - 1, &kind) {
        Some(entry) => Step::Entry(entry, after),
        None => Step::Skip(after),
    }
}

/// The index just past the delimiter that closes the one at `open_index`.
///
/// A quoted value is skipped whole, so a `}` or `)` inside it is text rather than the end of
/// the entry. In a parenthesised entry the braces are counted first: a field value written
/// `{A (B)}` must not let its parenthesis close the entry.
fn skip_balanced(chars: &[char], open_index: usize) -> Option<usize> {
    let close = match chars.get(open_index) {
        Some('{') => '}',
        Some('(') => ')',
        _ => return None,
    };
    let open = chars[open_index];
    let mut depth = 0usize;
    let mut braces = 0usize;
    let mut index = open_index;
    while index < chars.len() {
        let c = chars[index];
        if c == '"' {
            index += 1;
            while index < chars.len() && chars[index] != '"' {
                index += 1;
            }
            if index < chars.len() {
                index += 1;
            }
            continue;
        }
        if close == ')' {
            if c == '{' {
                braces += 1;
                index += 1;
                continue;
            }
            if c == '}' {
                braces = braces.saturating_sub(1);
                index += 1;
                continue;
            }
            if braces > 0 {
                index += 1;
                continue;
            }
        }
        if c == open {
            depth += 1;
        } else if c == close {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(index + 1);
            }
        }
        index += 1;
    }
    None
}

/// Read the inside of an entry: the key, then the fields it sets.
///
/// `None` means malformed: a key that is empty or carries an `=`, or a field with no `=` at
/// all. The caller skips the whole entry, which is why a bad one does not take the next with
/// it.
fn parse_body(chars: &[char], start: usize, end: usize, kind: &str) -> Option<Entry> {
    let mut parts = split_top_level(&chars[start..end], ',').into_iter();
    let key = unquote(parts.next()?);
    if key.is_empty() || key.contains('=') {
        return None;
    }
    let mut entry = Entry {
        key,
        kind: kind.to_owned(),
        ..Entry::default()
    };
    for part in parts {
        if part.iter().all(|c| c.is_whitespace()) {
            continue;
        }
        let equals = find_top_level(part, '=')?;
        let name = unquote(&part[..equals]).to_ascii_lowercase();
        if name.is_empty() {
            return None;
        }
        let value = unquote(&part[equals + 1..]);
        match name.as_str() {
            "title" => entry.title = Some(value),
            "author" => entry.authors = split_authors(&value),
            "year" => entry.year = Some(value),
            "journal" | "booktitle" | "publisher" if entry.venue.is_none() => {
                entry.venue = Some(value);
            }
            "doi" => entry.doi = Some(value),
            "url" => entry.url = Some(value),
            _ => {}
        }
    }
    Some(entry)
}

/// Split on `separator`, ignoring one inside braces or quotes.
fn split_top_level(text: &[char], separator: char) -> Vec<&[char]> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut depth = 0usize;
    let mut quoted = false;
    for (index, &c) in text.iter().enumerate() {
        if quoted {
            if c == '"' {
                quoted = false;
            }
            continue;
        }
        match c {
            '"' => quoted = true,
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ if c == separator && depth == 0 => {
                parts.push(&text[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
}

/// The index of the first top-level `needle`.
fn find_top_level(text: &[char], needle: char) -> Option<usize> {
    let mut depth = 0usize;
    let mut quoted = false;
    for (index, &c) in text.iter().enumerate() {
        if quoted {
            if c == '"' {
                quoted = false;
            }
            continue;
        }
        match c {
            '"' => quoted = true,
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ if c == needle && depth == 0 => return Some(index),
            _ => {}
        }
    }
    None
}

/// The value with its outer braces or quotes removed, and the ends trimmed.
fn unquote(raw: &[char]) -> String {
    let text = trimmed(raw);
    let stripped = match (text.first().copied(), text.last().copied()) {
        (Some('{'), Some('}')) | (Some('"'), Some('"')) if text.len() >= 2 => {
            trimmed(&text[1..text.len() - 1])
        }
        _ => text,
    };
    stripped.iter().collect()
}

/// The slice without leading or trailing whitespace.
fn trimmed(text: &[char]) -> &[char] {
    let mut start = 0;
    let mut end = text.len();
    while start < end && text[start].is_whitespace() {
        start += 1;
    }
    while end > start && text[end - 1].is_whitespace() {
        end -= 1;
    }
    &text[start..end]
}

/// Split an `author` value on a standalone `and`.
///
/// The comma inside `Arandas, Luís` is part of the name, not a separator, and an `and`
/// inside braces is part of a name rather than a boundary.
fn split_authors(value: &str) -> Vec<String> {
    let chars: Vec<char> = value.chars().collect();
    let mut authors = Vec::new();
    let mut start = 0;
    let mut depth = 0usize;
    let mut index = 0;
    while index < chars.len() {
        match chars[index] {
            '{' => {
                depth += 1;
                index += 1;
            }
            '}' => {
                depth = depth.saturating_sub(1);
                index += 1;
            }
            _ => {
                if depth == 0 && is_and(&chars, index) {
                    push_author(&chars[start..index], &mut authors);
                    index += 3;
                    start = index;
                } else {
                    index += 1;
                }
            }
        }
    }
    push_author(&chars[start..], &mut authors);
    authors
}

/// Whether the three characters at `index` are `and` and a word of its own.
fn is_and(chars: &[char], index: usize) -> bool {
    if index + 3 > chars.len() {
        return false;
    }
    let word: String = chars[index..index + 3].iter().collect();
    if !word.eq_ignore_ascii_case("and") {
        return false;
    }
    let before = index == 0 || chars[index - 1].is_whitespace();
    let after = chars.get(index + 3).is_none_or(|next| next.is_whitespace());
    before && after
}

/// Push a name, ignoring an empty piece left by a doubled separator.
fn push_author(piece: &[char], authors: &mut Vec<String>) {
    let name = trimmed(piece);
    if !name.is_empty() {
        authors.push(name.iter().collect());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_entries_are_read_in_order() {
        let text = "@article{first,\r\n  title = {One},\r\n  year = {2026}\r\n}\r\n\r\n\
                    @book{second,\r\n  title = {Two},\r\n  author = {Arandas, Luís},\r\n  year = {2025}\r\n}";
        let entries = parse(text);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].key, "first");
        assert_eq!(entries[0].kind, "article");
        assert_eq!(entries[0].title.as_deref(), Some("One"));
        assert_eq!(entries[0].year.as_deref(), Some("2026"));
        assert_eq!(entries[1].key, "second");
        assert_eq!(entries[1].kind, "book");
    }

    #[test]
    fn a_nested_brace_title_keeps_its_inner_braces() {
        let entries = parse("@article{a, title = {A {B} C}}");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title.as_deref(), Some("A {B} C"));
    }

    #[test]
    fn a_quoted_value_loses_only_its_quotes() {
        let entries = parse("@book{q, title = \"A {quoted} title\", year = \"2024\"}");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title.as_deref(), Some("A {quoted} title"));
        assert_eq!(entries[0].year.as_deref(), Some("2024"));
    }

    #[test]
    fn a_malformed_entry_is_skipped_and_the_next_one_is_read() {
        let text = "@article{broken, title }\n\n@book{good, title = {Still here}}";
        let entries = parse(text);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].key, "good");
        assert_eq!(entries[0].title.as_deref(), Some("Still here"));
    }

    #[test]
    fn a_comment_is_not_an_entry() {
        let text = "@comment{this is not an entry}\n\
                    @string{venue = \"A journal\"}\n\
                    @preamble{\"a preamble\"}\n\
                    @book{real, title = {Real}}";
        let entries = parse(text);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].key, "real");
        assert_eq!(entries[0].title.as_deref(), Some("Real"));
    }

    #[test]
    fn authors_are_split_on_and() {
        let entries = parse("@book{a, author = {Arandas, Luís and Silva, Ana}}");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].authors, ["Arandas, Luís", "Silva, Ana"]);
    }

    #[test]
    fn an_accented_author_survives_the_reader() {
        let entries = parse("@book{a, author = {Luís Arandas and Ana Silva}, title = {Memórias}}");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].authors, ["Luís Arandas", "Ana Silva"]);
        assert_eq!(entries[0].title.as_deref(), Some("Memórias"));
    }
}
