//! `/ToUnicode` CMaps: a font's character codes in, text out.
//!
//! A CMap is PostScript, and only two of its many forms matter here: `beginbfchar`, one
//! code at a time, and `beginbfrange`, a range with a base or an array of destinations.
//! Everything else in the stream is ignored, which is why the tokenizer below is small on
//! purpose: it is not a PostScript interpreter, and reading it as one would be a bug with
//! an audience.

use std::collections::BTreeMap;

/// The most mappings one CMap may produce.
///
/// A range is `<0000> <FFFF>` at most, so this is one full BMP; it also stops a stream of
/// many overlapping ranges from becoming the document's memory ceiling.
pub(crate) const MAX_MAPPINGS: usize = 65_536;

/// Parse a `/ToUnicode` CMap into `code → text`.
///
/// The destination is UTF-16BE, so four hex digits are one code unit: reading two at a
/// time would turn `<0056>` into NUL followed by `V`.
pub(crate) fn parse_to_unicode(source: &str) -> BTreeMap<u32, String> {
    let mut map = BTreeMap::new();
    let tokens = tokens(source);
    let mut index = 0_usize;

    while index < tokens.len() && map.len() < MAX_MAPPINGS {
        let token = tokens[index].as_str();
        if token == "beginbfchar" {
            index += 1;
            while index < tokens.len() && tokens[index] != "endbfchar" && map.len() < MAX_MAPPINGS {
                let from = tokens.get(index).cloned().unwrap_or_default();
                let to = tokens.get(index + 1).cloned().unwrap_or_default();
                index += 2;
                if from.starts_with('<') && to.starts_with('<') {
                    let code = u32::from_str_radix(from.trim_matches(['<', '>']), 16).unwrap_or(0);
                    let inner = to.trim_matches(['<', '>']).to_owned();
                    map.insert(code, hex_to_text(&inner));
                }
            }
        } else if token == "beginbfrange" {
            index += 1;
            while index < tokens.len() && tokens[index] != "endbfrange" && map.len() < MAX_MAPPINGS {
                let low = tokens.get(index).cloned().unwrap_or_default();
                let high = tokens.get(index + 1).cloned().unwrap_or_default();
                let target = tokens.get(index + 2).cloned().unwrap_or_default();
                index += 3;
                if !low.starts_with('<') || !high.starts_with('<') {
                    continue;
                }
                let from = i64::from_str_radix(low.trim_matches(['<', '>']), 16).unwrap_or(0);
                let to = i64::from_str_radix(high.trim_matches(['<', '>']), 16).unwrap_or(0);
                if to < from || to - from > 65_535 {
                    continue;
                }
                if target.starts_with('<') {
                    let base = target.trim_matches(['<', '>']);
                    let tail_start = base.len().saturating_sub(4);
                    let tail = i64::from_str_radix(&base[tail_start..], 16).unwrap_or(0);
                    let head = &base[..tail_start];
                    for code in from..=to {
                        if map.len() >= MAX_MAPPINGS {
                            break;
                        }
                        let suffix = format!("{:04x}", tail + (code - from));
                        map.insert(code as u32, hex_to_text(&format!("{head}{suffix}")));
                    }
                } else if target == "[" {
                    let mut offset = 0_i64;
                    while index < tokens.len() && tokens[index] != "]" && map.len() < MAX_MAPPINGS {
                        let item = tokens[index].clone();
                        index += 1;
                        if item.starts_with('<') {
                            let inner = item.trim_matches(['<', '>']).to_owned();
                            map.insert((from + offset) as u32, hex_to_text(&inner));
                        }
                        offset += 1;
                    }
                }
            }
        }
        index += 1;
    }
    map
}

/// One token of a CMap: the only shapes `parse_to_unicode` needs.
fn tokens(source: &str) -> Vec<String> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens: Vec<String> = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if ch == '<' {
            let mut end = index + 1;
            while end < chars.len() && chars[end] != '>' {
                end += 1;
            }
            let last = end.min(chars.len().saturating_sub(1));
            tokens.push(chars[index..=last].iter().collect());
            index = end + 1;
            continue;
        }
        if ch == '[' || ch == ']' {
            tokens.push(ch.to_string());
            index += 1;
            continue;
        }
        if ch.is_ascii_alphabetic() {
            let mut end = index;
            while end < chars.len() && chars[end].is_ascii_alphabetic() {
                end += 1;
            }
            tokens.push(chars[index..end].iter().collect());
            index = end;
            continue;
        }
        if ch.is_ascii_digit() || ch == '-' {
            let mut end = index;
            if chars[end] == '-' {
                end += 1;
            }
            while end < chars.len() && chars[end].is_ascii_digit() {
                end += 1;
            }
            tokens.push(chars[index..end].iter().collect());
            index = end;
            continue;
        }
        index += 1;
    }
    tokens
}

/// Hex digits as UTF-16BE text, four at a time.
fn hex_to_text(hex: &str) -> String {
    let digits: Vec<char> = hex.chars().collect();
    let parse = |slice: &[char]| -> u32 {
        let text: String = slice.iter().collect();
        u32::from_str_radix(&text, 16).unwrap_or(0)
    };
    if digits.len().is_multiple_of(4) {
        let mut units: Vec<u16> = Vec::new();
        let mut index = 0;
        while index + 3 < digits.len() {
            units.push(parse(&digits[index..index + 4]) as u16);
            index += 4;
        }
        return String::from_utf16_lossy(&units);
    }
    digits
        .chunks(2)
        .map(|pair| char::from_u32(parse(pair)).unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_character_map_is_read() {
        let map = parse_to_unicode("1 beginbfchar <0001> <0056> endbfchar");
        assert_eq!(map.get(&1), Some(&"V".to_owned()));
    }

    #[test]
    fn a_range_walks_up_from_its_base() {
        let map = parse_to_unicode("1 beginbfrange <0010> <0012> <0041> endbfrange");
        assert_eq!(map.get(&0x10), Some(&"A".to_owned()));
        assert_eq!(map.get(&0x11), Some(&"B".to_owned()));
        assert_eq!(map.get(&0x12), Some(&"C".to_owned()));
    }

    #[test]
    fn a_range_with_an_array_assigns_each_destination() {
        let map = parse_to_unicode("1 beginbfrange <0001> <0002> [<0041> <0042>] endbfrange");
        assert_eq!(map.get(&1), Some(&"A".to_owned()));
        assert_eq!(map.get(&2), Some(&"B".to_owned()));
    }

    #[test]
    fn a_backwards_range_is_ignored_rather_than_run() {
        let map = parse_to_unicode("1 beginbfrange <0012> <0010> <0041> endbfrange");
        assert!(map.is_empty());
    }

    #[test]
    fn a_mapping_cannot_grow_past_the_cap() {
        // Every code maps to itself, so the cap is reached by the range's size alone.
        let map = parse_to_unicode("1 beginbfrange <0000> <ffff> <0000> endbfrange");
        assert_eq!(map.len(), MAX_MAPPINGS);
    }

    #[test]
    fn four_hex_digits_are_one_code_unit() {
        assert_eq!(hex_to_text("0056"), "V");
        // A surrogate pair is two units and becomes one character.
        assert_eq!(hex_to_text("d83dde00"), "😀");
    }
}
