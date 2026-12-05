//! Hexadecimal, lowercase, and the name a digest makes.
//!
//! Two applications in the suite turn a digest into a *name*: ranger keys a quarantine entry on
//! sixteen hex characters, and vn-finance archives a document under the first twelve of its
//! SHA-256. Both are doing the same thing, and it is a security thing rather than a formatting
//! one: a name built from a digest contains only `[0-9a-f]`, so it cannot be a separator, a
//! `..`, a drive letter or a Unicode trick, and the code that joins it into a path cannot be
//! talked into leaving the folder it meant.
//!
//! The length stays the application's decision — eight bytes for an entry id, six for a
//! document name — because how many bits of a digest you are willing to trust is a policy. What
//! is shared is the alphabet and the guarantee.
//!
//! Nothing here panics: [`decode`] and [`short`] return `None` for anything that is not
//! hex or not a sane length.

/// The characters of one byte, in the order the value names them.
const DIGITS: &[u8; 16] = b"0123456789abcdef";

/// A byte slice as lowercase hexadecimal.
///
/// Allocates exactly `bytes.len() * 2` characters and nothing more.
#[must_use]
pub fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

/// Hexadecimal as bytes.
///
/// Accepts either case and requires an even number of characters; anything else is `None`,
/// because a truncated digest is not a digest.
#[must_use]
pub fn decode(text: &str) -> Option<Vec<u8>> {
    if !is_hex(text) {
        return None;
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut index = 0;
    while index + 1 < bytes.len() {
        out.push(nibble(bytes[index])? << 4 | nibble(bytes[index + 1])?);
        index += 2;
    }
    Some(out)
}

/// Whether the text is a well-formed hexadecimal string: non-empty, even, and only hex.
///
/// The even check is deliberate. `"abc"` is not a digest spelling, and a caller that accepts it
/// will pair the halves of two different digests somewhere later.
#[must_use]
pub fn is_hex(text: &str) -> bool {
    !text.is_empty() && text.len().is_multiple_of(2) && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// The first `hex_chars` characters of a digest, lowercase.
///
/// This is the name a digest makes: a short, colon-free, separator-free identifier. The length
/// is a policy — twelve characters for a document, sixteen for an entry — and a request that is
/// odd, zero or longer than the digest is `None` rather than a truncated surprise.
#[must_use]
pub fn short(digest: &[u8], hex_chars: usize) -> Option<String> {
    if hex_chars == 0 || !hex_chars.is_multiple_of(2) || hex_chars > digest.len() * 2 {
        return None;
    }
    Some(encode(&digest[..hex_chars / 2]))
}

/// One nibble, either case.
fn nibble(byte: u8) -> Option<u8> {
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

    #[test]
    fn a_digest_round_trips_through_hex() {
        let digest = [0x00, 0x0f, 0xa5, 0xff, 0x12];
        let text = encode(&digest);
        assert_eq!(text, "000fa5ff12");
        assert_eq!(decode(&text), Some(digest.to_vec()));
    }

    #[test]
    fn either_case_decodes_and_only_lowercase_encodes() {
        assert_eq!(decode("DEADBEEF"), decode("deadbeef"));
        assert_eq!(encode(&[0xde, 0xad]), "dead");
    }

    #[test]
    fn an_empty_digest_is_the_empty_string() {
        assert_eq!(encode(&[]), "");
        assert_eq!(decode(""), None, "an empty string is not a digest");
        assert!(!is_hex(""));
    }

    #[test]
    fn an_odd_string_is_not_hex() {
        assert!(!is_hex("abc"));
        assert_eq!(decode("abc"), None);
        assert!(is_hex("abcd"));
    }

    #[test]
    fn anything_outside_the_alphabet_is_refused() {
        for bad in ["gg", "0x12", "12 ", "١٢", "１２"] {
            assert!(!is_hex(bad), "{bad:?}");
            assert_eq!(decode(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_short_name_is_the_first_characters_of_the_digest() {
        let digest = [0xab, 0xcd, 0xef, 0x01, 0x23, 0x45, 0x67, 0x89];
        assert_eq!(short(&digest, 12).as_deref(), Some("abcdef012345"));
        assert_eq!(short(&digest, 16).as_deref(), Some("abcdef0123456789"));
    }

    #[test]
    fn a_short_name_cannot_ask_for_more_than_the_digest_holds() {
        let digest = [0xab, 0xcd];
        assert_eq!(short(&digest, 5), None, "an odd request");
        assert_eq!(short(&digest, 0), None);
        assert_eq!(short(&digest, 6), None, "longer than the digest");
        assert_eq!(short(&digest, 4).as_deref(), Some("abcd"));
    }

    #[test]
    fn a_short_name_is_only_ever_hex() {
        // The property the two applications rely on: whatever the digest, the name cannot carry
        // a separator, a dot or a drive letter.
        for seed in 0..=255_u8 {
            let digest = [seed; 32];
            let name = short(&digest, 12).expect("a name");
            assert!(name.bytes().all(|byte| byte.is_ascii_hexdigit()), "{name}");
            assert!(!name.contains(['/', '\\', '.', ':']));
        }
    }
}
