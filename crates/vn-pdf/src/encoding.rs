//! Bytes to characters, and the whitespace rules of the PDF grammar.
//!
//! The whole file is parsed as **bytes**. Latin-1 is the only decoding under which one
//! byte is one character, which is exactly what a PDF name and a PDF string assume; the
//! conversion happens at the edges, when a name becomes a key or a run of text becomes a
//! `String`. Windows-1252 is used where the format means it — a one-byte font — and the
//! two tables differ on exactly the 0x80–0x9F range.

/// The whitespace set the PDF grammar names, which is also ASCII whitespace.
pub(crate) fn is_pdf_whitespace(byte: u8) -> bool {
    matches!(byte, 0 | b'\t' | b'\n' | 0x0c | b'\r' | b' ')
}

/// The characters that end a token.
pub(crate) fn is_delimiter(byte: u8) -> bool {
    matches!(
        byte,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

/// One byte per character, which is the only decoding under which one byte is one char.
///
/// A PDF name is a sequence of bytes, not of characters; Latin-1 is the convention that
/// keeps `<e7>` the single character `ç` instead of a UTF-8 replacement.
pub(crate) fn latin1_to_string(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| char::from(*byte)).collect()
}

/// The 0x80–0x9F range of cp1252, where it differs from Latin-1.
const CP1252_HIGH: [u16; 32] = [
    0x20ac, 0x0081, 0x201a, 0x0192, 0x201e, 0x2026, 0x2020, 0x2021, 0x02c6, 0x2030, 0x0160, 0x2039, 0x0152,
    0x008d, 0x017d, 0x008f, 0x0090, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014, 0x02dc, 0x2122,
    0x0161, 0x203a, 0x0153, 0x009d, 0x017e, 0x0178,
];

/// Decode bytes as Windows-1252, which is what a one-byte font means.
///
/// The bytes cp1252 leaves undefined (`0x81`, `0x8D`, `0x8F`, `0x90`, `0x9D`) decode to a
/// replacement character rather than to an invisible control character: a caller looking
/// for a euro sign should not silently get a C1 control code.
pub(crate) fn decode_cp1252(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| {
            if (0x80..=0x9f).contains(byte) {
                char::from_u32(u32::from(CP1252_HIGH[usize::from(byte - 0x80)]))
                    .unwrap_or(char::REPLACEMENT_CHARACTER)
            } else {
                char::from(*byte)
            }
        })
        .collect()
}

/// Collapse every run of whitespace to one space and trim, with JavaScript's idea of
/// whitespace: the reference implementation used `\s`, and Rust's `char::is_whitespace`
/// differs on exactly the characters a PDF tends to produce (narrow no-break space, BOM).
pub(crate) fn collapse_spaces(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_space = false;
    for ch in text.chars() {
        if is_js_space(ch) {
            in_space = true;
            continue;
        }
        if in_space && !out.is_empty() {
            out.push(' ');
        }
        in_space = false;
        out.push(ch);
    }
    out
}

/// JavaScript's `\s`.
fn is_js_space(ch: char) -> bool {
    matches!(
        ch,
        '\t' | '\n' | '\u{0b}' | '\u{0c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

/// A PDF text string: UTF-16BE when it begins with a byte-order mark, cp1252 otherwise.
///
/// This is the rule `/Title` and `/Author` use; a document that writes UTF-16BE without
/// the mark is out of spec, and one that writes Latin-1 bytes is what every generator
/// actually does, so cp1252 is the honest fallback.
pub(crate) fn decode_text_string(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xfe, 0xff]) {
        let (pairs, _) = bytes[2..].as_chunks::<2>();
        let units: Vec<u16> = pairs.iter().map(|pair| u16::from_be_bytes(*pair)).collect();
        return String::from_utf16_lossy(&units);
    }
    decode_cp1252(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cp1252_uses_the_table_not_latin1() {
        // 0xE7 is ç in both, but 0x80 is a euro sign only in cp1252.
        assert_eq!(decode_cp1252(&[0x63, 0x61, 0x66, 0xe9]), "café");
        assert_eq!(decode_cp1252(&[0x80]), "€");
        assert_eq!(decode_cp1252(&[0x96]), "–");
        assert_eq!(decode_cp1252(&[0xe7]), "ç");
    }

    #[test]
    fn a_utf16_string_with_a_bom_is_decoded_as_utf16() {
        assert_eq!(decode_text_string(&[0xfe, 0xff, 0x00, 0x56]), "V");
        assert_eq!(decode_text_string(b"Recibo"), "Recibo");
    }

    #[test]
    fn spaces_collapse_to_one_and_trim() {
        assert_eq!(collapse_spaces("  a\t b \n c  "), "a b c");
        assert_eq!(collapse_spaces("a\u{a0}\u{202f}b"), "a b");
        assert_eq!(collapse_spaces(""), "");
    }
}
