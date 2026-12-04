//! The PDF object grammar, over bytes.
//!
//! The shapes this reader needs are small: names, numbers, strings, arrays, dictionaries,
//! booleans, null, and indirect references. Everything is parsed from `&[u8]` and never
//! from a `String`, because a PDF name is bytes and Latin-1 is the only decoding that does
//! not turn one byte into two.
//!
//! Parsing is deliberately forgiving: a malformed token becomes `Null` and the caller
//! carries on, because a single bad dictionary must not hide the rest of a document. What
//! it is not is unbounded: nesting is capped and every value is charged to a [`Budget`],
//! so a dictionary of dictionaries cannot become the real size of the file.

use crate::encoding::{is_delimiter, is_pdf_whitespace, latin1_to_string};

/// How deep an array or dictionary may nest before the reader treats the rest as null.
pub(crate) const MAX_DEPTH: usize = 64;

/// A value of the PDF object language.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Value {
    /// `/Name`.
    Name(String),
    /// A number; PDF reals and integers share one type here.
    Number(f64),
    /// A string, kept as its bytes.
    Str(Vec<u8>),
    /// `N G R`.
    Ref(u32, u32),
    /// `[ … ]`.
    Array(Vec<Value>),
    /// `<< … >>`, in insertion order.
    Dict(Vec<(String, Value)>),
    /// `true` or `false`.
    Bool(bool),
    /// `null`, and every token the parser could not make sense of.
    Null,
}

impl Value {
    /// The value of a key in a dictionary.
    pub(crate) fn dict_get(&self, key: &str) -> Option<&Self> {
        match self {
            Self::Dict(entries) => entries
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    /// The name, when this is one.
    pub(crate) fn as_name(&self) -> Option<&str> {
        match self {
            Self::Name(name) => Some(name),
            _ => None,
        }
    }

    /// The number, when this is one.
    pub(crate) fn as_number(&self) -> Option<f64> {
        match self {
            Self::Number(number) => Some(*number),
            _ => None,
        }
    }

    /// The entries, when this is a dictionary.
    pub(crate) fn as_dict(&self) -> Option<&[(String, Self)]> {
        match self {
            Self::Dict(entries) => Some(entries),
            _ => None,
        }
    }

    /// The items, when this is an array.
    pub(crate) fn as_array(&self) -> Option<&[Self]> {
        match self {
            Self::Array(items) => Some(items),
            _ => None,
        }
    }
}

/// A cursor over the file.
pub(crate) struct Cursor<'a> {
    /// The bytes being read.
    pub(crate) data: &'a [u8],
    /// Where the cursor is.
    pub(crate) pos: usize,
}

impl<'a> Cursor<'a> {
    /// A cursor at `pos`.
    pub(crate) fn new(data: &'a [u8], pos: usize) -> Self {
        Self { data, pos }
    }

    /// The byte under the cursor.
    pub(crate) fn peek(&self) -> Option<u8> {
        self.data.get(self.pos).copied()
    }

    /// The byte `offset` ahead of the cursor.
    pub(crate) fn peek_at(&self, offset: usize) -> Option<u8> {
        self.data.get(self.pos + offset).copied()
    }

    /// Everything from the cursor on.
    pub(crate) fn rest(&self) -> &'a [u8] {
        self.data.get(self.pos..).unwrap_or(&[])
    }

    /// Whether the bytes under the cursor begin with `needle`.
    pub(crate) fn starts_with(&self, needle: &[u8]) -> bool {
        self.rest().starts_with(needle)
    }
}

/// How many values one parse may create, and whether it ran out.
pub(crate) struct Budget {
    left: usize,
    hit: bool,
}

impl Budget {
    /// A budget of `cap` values.
    pub(crate) fn new(cap: usize) -> Self {
        Self {
            left: cap,
            hit: false,
        }
    }

    /// Charge one value; `false` when the budget is gone.
    fn take(&mut self) -> bool {
        if self.left == 0 {
            self.hit = true;
            false
        } else {
            self.left -= 1;
            true
        }
    }

    /// Whether the parse asked for more values than the budget allowed.
    pub(crate) fn exhausted(&self) -> bool {
        self.hit
    }
}

/// Skip whitespace and `%` comments.
pub(crate) fn skip_whitespace(cursor: &mut Cursor<'_>) {
    while let Some(byte) = cursor.peek() {
        if is_pdf_whitespace(byte) {
            cursor.pos += 1;
            continue;
        }
        if byte == b'%' {
            while let Some(inner) = cursor.peek() {
                if inner == b'\n' || inner == b'\r' {
                    break;
                }
                cursor.pos += 1;
            }
            continue;
        }
        return;
    }
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub(crate) fn read_hex_string(cursor: &mut Cursor<'_>) -> Vec<u8> {
    cursor.pos += 1; // the '<'
    let mut digits: Vec<u8> = Vec::new();
    while let Some(byte) = cursor.peek() {
        if byte == b'>' {
            cursor.pos += 1;
            break;
        }
        if hex_value(byte).is_some() {
            digits.push(byte);
        }
        cursor.pos += 1;
    }
    if digits.len() % 2 == 1 {
        digits.push(b'0');
    }
    digits
        .chunks(2)
        .filter_map(|pair| {
            let high = hex_value(*pair.first()?)?;
            let low = hex_value(*pair.get(1)?)?;
            Some(high * 16 + low)
        })
        .collect()
}

pub(crate) fn read_literal_string(cursor: &mut Cursor<'_>) -> Vec<u8> {
    cursor.pos += 1; // the '('
    let mut depth = 1_i32;
    let mut out: Vec<u8> = Vec::new();
    while let Some(byte) = cursor.peek() {
        cursor.pos += 1;
        if byte == b'\\' {
            let Some(escape) = cursor.peek() else {
                break;
            };
            cursor.pos += 1;
            match escape {
                b'n' => out.push(b'\n'),
                b'r' => out.push(b'\r'),
                b't' => out.push(b'\t'),
                b'b' => out.push(0x08),
                b'f' => out.push(0x0c),
                b'\n' => {}
                b'\r' => {
                    if cursor.peek() == Some(b'\n') {
                        cursor.pos += 1;
                    }
                }
                b'0'..=b'7' => {
                    let mut octal = vec![escape];
                    while octal.len() < 3 {
                        match cursor.peek() {
                            Some(next @ b'0'..=b'7') => {
                                octal.push(next);
                                cursor.pos += 1;
                            }
                            _ => break,
                        }
                    }
                    if let Ok(text) = std::str::from_utf8(&octal)
                        && let Ok(value) = u8::from_str_radix(text, 8)
                    {
                        out.push(value);
                    }
                }
                other => out.push(other),
            }
            continue;
        }
        if byte == b'(' {
            depth += 1;
            out.push(byte);
            continue;
        }
        if byte == b')' {
            depth -= 1;
            if depth == 0 {
                break;
            }
            out.push(byte);
            continue;
        }
        out.push(byte);
    }
    out
}

pub(crate) fn read_name(cursor: &mut Cursor<'_>) -> String {
    cursor.pos += 1; // the '/'
    let mut out: Vec<u8> = Vec::new();
    while let Some(byte) = cursor.peek() {
        if is_pdf_whitespace(byte) || is_delimiter(byte) {
            break;
        }
        cursor.pos += 1;
        if byte == b'#' {
            let first = cursor.peek().and_then(hex_value);
            let second = cursor.peek_at(1).and_then(hex_value);
            if let (Some(high), Some(low)) = (first, second) {
                out.push(high * 16 + low);
                cursor.pos += 2;
                continue;
            }
        }
        out.push(byte);
    }
    latin1_to_string(&out)
}

pub(crate) fn read_number_token(cursor: &mut Cursor<'_>) -> Option<f64> {
    let start = cursor.pos;
    while let Some(byte) = cursor.peek() {
        if matches!(byte, b'+' | b'-' | b'.' | b'0'..=b'9') {
            cursor.pos += 1;
        } else {
            break;
        }
    }
    if cursor.pos == start {
        return None;
    }
    let text = latin1_to_string(&cursor.data[start..cursor.pos]);
    match text.parse::<f64>() {
        Ok(value) if value.is_finite() => Some(value),
        _ => {
            cursor.pos = start;
            None
        }
    }
}

/// Read one value.
pub(crate) fn read_value(cursor: &mut Cursor<'_>, depth: usize, budget: &mut Budget) -> Value {
    if depth > MAX_DEPTH || !budget.take() {
        return Value::Null;
    }
    skip_whitespace(cursor);
    let Some(byte) = cursor.peek() else {
        return Value::Null;
    };

    if byte == b'<' {
        if cursor.peek_at(1) == Some(b'<') {
            cursor.pos += 2;
            let mut entries: Vec<(String, Value)> = Vec::new();
            loop {
                skip_whitespace(cursor);
                let Some(next) = cursor.peek() else {
                    break;
                };
                if next == b'>' && cursor.peek_at(1) == Some(b'>') {
                    cursor.pos += 2;
                    break;
                }
                if next != b'/' {
                    // Not a key: consume one value so a malformed dictionary cannot spin
                    // for ever, and ignore it.
                    let before = cursor.pos;
                    read_value(cursor, depth + 1, budget);
                    if cursor.pos == before {
                        cursor.pos += 1;
                    }
                    continue;
                }
                let key = read_name(cursor);
                let value = read_value(cursor, depth + 1, budget);
                entries.push((key, value));
            }
            return Value::Dict(entries);
        }
        return Value::Str(read_hex_string(cursor));
    }

    if byte == b'/' {
        return Value::Name(read_name(cursor));
    }

    if byte == b'[' {
        cursor.pos += 1;
        let mut items: Vec<Value> = Vec::new();
        loop {
            skip_whitespace(cursor);
            let Some(next) = cursor.peek() else {
                break;
            };
            if next == b']' {
                cursor.pos += 1;
                break;
            }
            let before = cursor.pos;
            items.push(read_value(cursor, depth + 1, budget));
            if cursor.pos == before {
                cursor.pos += 1;
            }
        }
        return Value::Array(items);
    }

    if byte == b'(' {
        return Value::Str(read_literal_string(cursor));
    }

    if cursor.starts_with(b"true") {
        cursor.pos += 4;
        return Value::Bool(true);
    }
    if cursor.starts_with(b"false") {
        cursor.pos += 5;
        return Value::Bool(false);
    }
    if cursor.starts_with(b"null") {
        cursor.pos += 4;
        return Value::Null;
    }

    // A number — which may be the first half of an indirect reference ("12 0 R").
    let Some(first) = read_number_token(cursor) else {
        cursor.pos = (cursor.pos + 1).min(cursor.data.len());
        return Value::Null;
    };
    let after_first = cursor.pos;
    skip_whitespace(cursor);
    if let Some(second) = read_number_token(cursor) {
        skip_whitespace(cursor);
        if cursor.peek() == Some(b'R') {
            cursor.pos += 1;
            let number = if first >= 0.0 { first as u32 } else { 0 };
            let generation = if second >= 0.0 { second as u32 } else { 0 };
            return Value::Ref(number, generation);
        }
    }
    cursor.pos = after_first;
    Value::Number(first)
}

/// `indexOf` for a byte slice.
pub(crate) fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from >= haystack.len() {
        return None;
    }
    haystack[from..]
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|offset| offset + from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(input: &[u8]) -> Value {
        let mut cursor = Cursor::new(input, 0);
        read_value(&mut cursor, 0, &mut Budget::new(1_000))
    }

    #[test]
    fn a_dictionary_keeps_its_entries() {
        let value = parse(b"<< /Type /Page /Count 3 /Kids [1 0 R] >>");
        assert_eq!(value.dict_get("Type").and_then(Value::as_name), Some("Page"));
        assert_eq!(value.dict_get("Count").and_then(Value::as_number), Some(3.0));
        assert_eq!(
            value.dict_get("Kids"),
            Some(&Value::Array(vec![Value::Ref(1, 0)]))
        );
    }

    #[test]
    fn a_literal_string_handles_escapes_and_nesting() {
        assert_eq!(parse(b"(a\\(b\\)c)"), Value::Str(b"a(b)c".to_vec()));
        assert_eq!(parse(b"(line\\nbreak)"), Value::Str(b"line\nbreak".to_vec()));
        assert_eq!(
            parse(b"(nested (parens) here)"),
            Value::Str(b"nested (parens) here".to_vec())
        );
    }

    #[test]
    fn a_hex_string_pairs_its_digits() {
        assert_eq!(parse(b"<48656C6C6F>"), Value::Str(b"Hello".to_vec()));
        // An odd number of digits is padded with a zero, per the spec.
        assert_eq!(parse(b"<414>"), Value::Str(b"A@".to_vec()));
    }

    #[test]
    fn a_name_decodes_its_hash_escapes() {
        assert_eq!(parse(b"/A#20B"), Value::Name("A B".to_owned()));
    }

    #[test]
    fn an_indirect_reference_is_one_value() {
        assert_eq!(parse(b"12 0 R"), Value::Ref(12, 0));
        // A pair of numbers that is not followed by R is just a number.
        assert_eq!(parse(b"12 0"), Value::Number(12.0));
    }

    #[test]
    fn a_comment_is_whitespace() {
        assert_eq!(parse(b"% a comment\n42"), Value::Number(42.0));
    }

    #[test]
    fn nesting_beyond_the_cap_becomes_null_instead_of_a_stack_overflow() {
        let mut input = vec![b'['; MAX_DEPTH + 10];
        input.extend(std::iter::repeat_n(b']', MAX_DEPTH + 10));
        let value = parse(&input);
        assert!(matches!(value, Value::Array(_)));
    }

    #[test]
    fn the_value_budget_stops_a_huge_collection() {
        let mut cursor = Cursor::new(b"[1 1 1 1 1 1 1 1 1 1 1 1]", 0);
        let mut budget = Budget::new(4);
        let value = read_value(&mut cursor, 0, &mut budget);
        assert!(budget.exhausted());
        assert!(matches!(value, Value::Array(_)));
    }
}
