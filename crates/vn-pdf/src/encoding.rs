//! Bytes to characters, and the whitespace rules of the PDF grammar.
//!
//! The whole file is parsed as **bytes**. Latin-1 is the only decoding under which one
//! byte is one character, which is exactly what a PDF name and a PDF string assume; the
//! conversion happens at the edges, when a name becomes a key or a run of text becomes a
//! `String`.
//!
//! A one-byte font carries an **encoding**: WinAnsi (cp1252, the common case), MacRoman or
//! the Adobe Standard encoding, optionally overridden per code by a `/Differences` array
//! of glyph names. That array is how a subset font says "code 65 is a euro sign": without
//! it the text of a modern invoice is mojibake. This module is the table half; the font
//! half is in `document`.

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

/// Decode bytes as Windows-1252, which is what a one-byte font means by default.
///
/// The bytes cp1252 leaves undefined (`0x81`, `0x8D`, `0x8F`, `0x90`, `0x9D`) decode to a
/// replacement character rather than to an invisible control character: a caller looking
/// for a euro sign should not silently get a C1 control code.
pub(crate) fn decode_cp1252(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| cp1252_char(*byte).unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

fn cp1252_char(byte: u8) -> Option<char> {
    if (0x80..=0x9f).contains(&byte) {
        char::from_u32(u32::from(CP1252_HIGH[usize::from(byte - 0x80)]))
    } else {
        Some(char::from(byte))
    }
}

/// The base encoding a one-byte font's codes are read through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BaseEncoding {
    /// Windows-1252, the default and the common case.
    WinAnsi,
    /// The classic Mac OS Roman encoding.
    MacRoman,
    /// The Adobe Standard encoding: ASCII plus a typographic upper half.
    Standard,
}

impl BaseEncoding {
    /// The encoding a `/BaseEncoding` or `/Encoding` name means.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        match name {
            "WinAnsiEncoding" => Some(Self::WinAnsi),
            "MacRomanEncoding" => Some(Self::MacRoman),
            "StandardEncoding" => Some(Self::Standard),
            _ => None,
        }
    }

    /// The character one code stands for, or `None` where the table has no glyph.
    pub(crate) fn decode(self, byte: u8) -> Option<char> {
        match self {
            Self::WinAnsi => cp1252_char(byte),
            Self::MacRoman => {
                if byte < 0x80 {
                    Some(char::from(byte))
                } else {
                    Some(MAC_ROMAN[usize::from(byte - 0x80)])
                }
            }
            Self::Standard => {
                if byte < 0x80 {
                    match byte {
                        0x27 => Some('\u{2019}'),
                        0x60 => Some('\u{2018}'),
                        _ => Some(char::from(byte)),
                    }
                } else {
                    standard_high(byte)
                }
            }
        }
    }
}

/// The upper half of Mac OS Roman, in code order from 0x80.
#[rustfmt::skip]
const MAC_ROMAN: [char; 128] = [
    'Ä', 'Å', 'Ç', 'É', 'Ñ', 'Ö', 'Ü', 'á', 'à', 'â', 'ä', 'ã', 'å', 'ç', 'é', 'è',
    'ê', 'ë', 'í', 'ì', 'î', 'ï', 'ñ', 'ó', 'ò', 'ô', 'ö', 'õ', 'ú', 'ù', 'û', 'ü',
    '†', '°', '¢', '£', '§', '•', '¶', 'ß', '®', '©', '™', '´', '¨', '≠', 'Æ', 'Ø',
    '∞', '±', '≤', '≥', '¥', 'µ', '∂', '∑', '∏', 'π', '∫', 'ª', 'º', 'Ω', 'æ', 'ø',
    '¿', '¡', '¬', '√', 'ƒ', '≈', '∆', '«', '»', '…', '\u{a0}', 'À', 'Ã', 'Õ', 'Œ', 'œ',
    '–', '—', '“', '”', '‘', '’', '÷', '◊', 'ÿ', 'Ÿ', '⁄', '€', '‹', '›', 'ﬁ', 'ﬂ',
    '‡', '·', '‚', '„', '‰', 'Â', 'Ê', 'Á', 'Ë', 'È', 'Í', 'Î', 'Ï', 'Ì', 'Ó', 'Ô',
    '\u{f8ff}', 'Ò', 'Ú', 'Û', 'Ù', 'ı', 'ˆ', '˜', '¯', '˘', '˙', '˚', '¸', '˝', '˛', 'ˇ',
];

/// The upper half of the Adobe Standard encoding; `None` where the code has no glyph.
fn standard_high(byte: u8) -> Option<char> {
    Some(match byte {
        0xa1 => '¡',
        0xa2 => '¢',
        0xa3 => '£',
        0xa4 => '⁄',
        0xa5 => '¥',
        0xa6 => 'ƒ',
        0xa7 => '§',
        0xa8 => '¤',
        0xa9 => '\u{2019}',
        0xaa => '\u{201c}',
        0xab => '«',
        0xac => '‹',
        0xad => '›',
        0xae => 'ﬁ',
        0xaf => 'ﬂ',
        0xb1 => '–',
        0xb2 => '†',
        0xb3 => '‡',
        0xb4 => '·',
        0xb6 => '¶',
        0xb7 => '•',
        0xb8 => '‚',
        0xb9 => '„',
        0xba => '\u{201d}',
        0xbb => '\u{2018}',
        0xbc => '…',
        0xbd => '\u{2019}',
        0xbe => '—',
        0xbf => '\u{2018}',
        0xc1 => '\u{2018}',
        0xc2 => '´',
        0xc3 => 'ˆ',
        0xc4 => '˜',
        0xc5 => '¯',
        0xc6 => '˘',
        0xc7 => '˙',
        0xc8 => '¨',
        0xca => '˚',
        0xcb => '¸',
        0xcd => '˝',
        0xce => '˛',
        0xcf => 'ˇ',
        0xd0 => '—',
        0xe1 => 'Æ',
        0xe3 => 'ª',
        0xe8 => 'Ł',
        0xe9 => 'Ø',
        0xea => 'Œ',
        0xeb => 'º',
        0xf1 => 'æ',
        0xf5 => 'ı',
        0xf8 => 'ł',
        0xf9 => 'ø',
        0xfa => 'œ',
        0xfb => 'ß',
        _ => return None,
    })
}

/// The text a glyph name stands for, for a `/Differences` array.
///
/// Three shapes cover almost every name in a generated PDF: a plain ASCII letter or digit,
/// a well-known Latin or typographic name (`eacute`, `endash`, `Euro`), and a Unicode
/// escape (`uni20AC`, `u1F600`). A name this does not know is skipped, which keeps the
/// characters around it rather than inventing one.
pub(crate) fn glyph_name_to_text(name: &str) -> Option<String> {
    // Subset fonts suffix a variant: `a.sc`, `one.oldstyle`. The base name is the glyph.
    let name = name.split('.').next().unwrap_or(name);
    if name.is_empty() || name == "notdef" {
        return None;
    }
    if let Some(text) = unicode_escape(name) {
        return Some(text);
    }
    let bytes = name.as_bytes();
    if bytes.len() == 1 && bytes[0].is_ascii_alphanumeric() {
        return Some(name.to_owned());
    }
    let text = match name {
        "zero" => "0",
        "one" => "1",
        "two" => "2",
        "three" => "3",
        "four" => "4",
        "five" => "5",
        "six" => "6",
        "seven" => "7",
        "eight" => "8",
        "nine" => "9",
        "space" => " ",
        "exclam" => "!",
        "quotedbl" => "\"",
        "numbersign" => "#",
        "dollar" => "$",
        "percent" => "%",
        "ampersand" => "&",
        "quotesingle" => "'",
        "parenleft" => "(",
        "parenright" => ")",
        "asterisk" => "*",
        "plus" => "+",
        "comma" => ",",
        "hyphen" => "-",
        "period" => ".",
        "slash" => "/",
        "colon" => ":",
        "semicolon" => ";",
        "less" => "<",
        "equal" => "=",
        "greater" => ">",
        "question" => "?",
        "at" => "@",
        "bracketleft" => "[",
        "backslash" => "\\",
        "bracketright" => "]",
        "asciicircum" => "^",
        "underscore" => "_",
        "grave" => "`",
        "braceleft" => "{",
        "bar" => "|",
        "braceright" => "}",
        "asciitilde" => "~",
        "quoteleft" => "\u{2018}",
        "quoteright" => "\u{2019}",
        "quotedblleft" => "\u{201c}",
        "quotedblright" => "\u{201d}",
        "quotesinglbase" => "\u{201a}",
        "quotedblbase" => "\u{201e}",
        "guillemotleft" => "«",
        "guillemotright" => "»",
        "guilsinglleft" => "‹",
        "guilsinglright" => "›",
        "bullet" => "•",
        "endash" => "–",
        "emdash" => "—",
        "ellipsis" => "…",
        "dagger" => "†",
        "daggerdbl" => "‡",
        "perthousand" => "‰",
        "trademark" => "™",
        "registered" => "®",
        "copyright" => "©",
        "degree" => "°",
        "section" => "§",
        "paragraph" => "¶",
        "periodcentered" => "·",
        "middot" => "·",
        "Euro" => "€",
        "sterling" => "£",
        "yen" => "¥",
        "cent" => "¢",
        "currency" => "¤",
        "fraction" => "⁄",
        "exclamdown" => "¡",
        "questiondown" => "¿",
        "multiply" => "×",
        "divide" => "÷",
        "plusminus" => "±",
        "minus" => "−",
        "mu" => "µ",
        "onehalf" => "½",
        "onequarter" => "¼",
        "threequarters" => "¾",
        "fi" => "ﬁ",
        "fl" => "ﬂ",
        "ff" => "ﬀ",
        "ffi" => "ﬃ",
        "ffl" => "ﬄ",
        "germandbls" => "ß",
        "dotlessi" => "ı",
        "nbspace" => "\u{a0}",
        "Aacute" => "Á",
        "aacute" => "á",
        "Agrave" => "À",
        "agrave" => "à",
        "Acircumflex" => "Â",
        "acircumflex" => "â",
        "Atilde" => "Ã",
        "atilde" => "ã",
        "Adieresis" => "Ä",
        "adieresis" => "ä",
        "Aring" => "Å",
        "aring" => "å",
        "AE" => "Æ",
        "ae" => "æ",
        "Ccedilla" => "Ç",
        "ccedilla" => "ç",
        "Eacute" => "É",
        "eacute" => "é",
        "Egrave" => "È",
        "egrave" => "è",
        "Ecircumflex" => "Ê",
        "ecircumflex" => "ê",
        "Edieresis" => "Ë",
        "edieresis" => "ë",
        "Iacute" => "Í",
        "iacute" => "í",
        "Igrave" => "Ì",
        "igrave" => "ì",
        "Icircumflex" => "Î",
        "icircumflex" => "î",
        "Idieresis" => "Ï",
        "idieresis" => "ï",
        "Ntilde" => "Ñ",
        "ntilde" => "ñ",
        "Oacute" => "Ó",
        "oacute" => "ó",
        "Ograve" => "Ò",
        "ograve" => "ò",
        "Ocircumflex" => "Ô",
        "ocircumflex" => "ô",
        "Otilde" => "Õ",
        "otilde" => "õ",
        "Odieresis" => "Ö",
        "odieresis" => "ö",
        "Oslash" => "Ø",
        "oslash" => "ø",
        "OE" => "Œ",
        "oe" => "œ",
        "Uacute" => "Ú",
        "uacute" => "ú",
        "Ugrave" => "Ù",
        "ugrave" => "ù",
        "Ucircumflex" => "Û",
        "ucircumflex" => "û",
        "Udieresis" => "Ü",
        "udieresis" => "ü",
        "Yacute" => "Ý",
        "yacute" => "ý",
        "Ydieresis" => "Ÿ",
        "ydieresis" => "ÿ",
        "eth" => "ð",
        "Eth" => "Ð",
        "thorn" => "þ",
        "Thorn" => "Þ",
        "Lslash" => "Ł",
        "lslash" => "ł",
        "Scaron" => "Š",
        "scaron" => "š",
        "Zcaron" => "Ž",
        "zcaron" => "ž",
        _ => return None,
    };
    Some(text.to_owned())
}

/// `uniXXXX` and `uXXXX`/`uXXXXXX` names.
fn unicode_escape(name: &str) -> Option<String> {
    if let Some(hex) = name.strip_prefix("uni")
        && hex.len() == 4
    {
        let value = u32::from_str_radix(hex, 16).ok()?;
        return char::from_u32(value).map(String::from);
    }
    if let Some(hex) = name.strip_prefix('u')
        && (4..=6).contains(&hex.len())
        && hex.chars().all(|character| character.is_ascii_hexdigit())
    {
        let value = u32::from_str_radix(hex, 16).ok()?;
        return char::from_u32(value).map(String::from);
    }
    None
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
    fn the_macroman_table_has_one_entry_per_high_byte() {
        assert_eq!(MAC_ROMAN.len(), 128);
        assert_eq!(BaseEncoding::MacRoman.decode(0x8e), Some('é'));
        assert_eq!(BaseEncoding::MacRoman.decode(0xa5), Some('•'));
        assert_eq!(BaseEncoding::MacRoman.decode(0xd5), Some('’'));
        assert_eq!(BaseEncoding::MacRoman.decode(0xde), Some('ﬁ'));
        assert_eq!(BaseEncoding::MacRoman.decode(b'A'), Some('A'));
    }

    #[test]
    fn the_standard_encoding_has_its_own_quotes_and_holes() {
        assert_eq!(BaseEncoding::Standard.decode(0x27), Some('\u{2019}'));
        assert_eq!(BaseEncoding::Standard.decode(0x60), Some('\u{2018}'));
        assert_eq!(BaseEncoding::Standard.decode(0xa5), Some('¥'));
        assert_eq!(BaseEncoding::Standard.decode(0xae), Some('ﬁ'));
        assert_eq!(BaseEncoding::Standard.decode(0x80), None);
        assert_eq!(BaseEncoding::Standard.decode(b'B'), Some('B'));
    }

    #[test]
    fn an_encoding_name_is_understood() {
        assert_eq!(
            BaseEncoding::from_name("WinAnsiEncoding"),
            Some(BaseEncoding::WinAnsi)
        );
        assert_eq!(
            BaseEncoding::from_name("MacRomanEncoding"),
            Some(BaseEncoding::MacRoman)
        );
        assert_eq!(
            BaseEncoding::from_name("StandardEncoding"),
            Some(BaseEncoding::Standard)
        );
        assert_eq!(BaseEncoding::from_name("Identity-H"), None);
    }

    #[test]
    fn glyph_names_cover_the_three_shapes() {
        assert_eq!(glyph_name_to_text("eacute").as_deref(), Some("é"));
        assert_eq!(glyph_name_to_text("Euro").as_deref(), Some("€"));
        assert_eq!(glyph_name_to_text("uni20AC").as_deref(), Some("€"));
        assert_eq!(glyph_name_to_text("u00E9").as_deref(), Some("é"));
        assert_eq!(glyph_name_to_text("a.sc").as_deref(), Some("a"));
        assert_eq!(glyph_name_to_text("zero").as_deref(), Some("0"));
        assert_eq!(glyph_name_to_text("endash").as_deref(), Some("–"));
        assert_eq!(glyph_name_to_text("notdef"), None);
        assert_eq!(glyph_name_to_text("notaglyph"), None);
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
