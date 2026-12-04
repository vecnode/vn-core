//! The strings a frame draws.
//!
//! A window draws a name, a path or a line of evidence on every visible row of every frame,
//! and every one of those strings came from the machine and is therefore untrusted. Three
//! things follow, and this module is the whole of them:
//!
//! 1. **A cut is a character boundary, not a byte.** `&text[..n]` panics inside a multi-byte
//!    character. The launcher's colour parser carried exactly that panic, reachable by
//!    typing a hex value, and now carries the regression test for it; a display helper that
//!    slices is one keystroke from the same defect, so [`elide`] counts characters.
//! 2. **The common case does not allocate.** A value that already fits is returned as
//!    [`Cow::Borrowed`], which is also the proof: a borrowed value cannot have allocated.
//! 3. **Some characters lie.** A right-to-left override can draw `invoice\u{202E}fdp.exe` as
//!    `invoiceexe.pdf`; a zero-width space can hide the difference between two names.
//!    [`safe`] removes the characters that change how the rest is *shown*, and leaves the
//!    stored string alone.
//!
//! [`elide_middle`] and [`shorten_path`] are the two shapes a path needs: a long one is cut
//! in the middle so the file name survives, and a path under the person's home is written
//! with `~`. Neither reads a filesystem — the home is an argument, which is what keeps this
//! crate free of I/O and what makes both functions testable with a string.

use std::borrow::Cow;

/// The mark a cut leaves behind.
const ELLIPSIS: char = '…';

/// The zero-width joiner, which joins two emoji into one and dangles when separated.
const ZWJ: char = '\u{200D}';

/// Cut a value to `max_chars` characters, marking the cut with `…`.
///
/// A value that already fits is returned borrowed and unchanged, so the common case — a file
/// name in a table cell, forty times a frame — allocates nothing. A cut never lands inside a
/// character, and never leaves a zero-width joiner dangling at the end.
///
/// `max_chars == 0` is the empty string rather than a lone ellipsis: a column too narrow for
/// one character has no room for a mark either.
#[must_use]
pub fn elide(text: &str, max_chars: usize) -> Cow<'_, str> {
    if max_chars == 0 {
        return Cow::Borrowed("");
    }

    // One pass decides both questions: does it fit, and where does the kept part end if it
    // does not. `keep` leaves one character of room for the ellipsis.
    let keep = max_chars - 1;
    let mut cut = 0;
    let mut longer = false;
    for (seen, (index, _)) in text.char_indices().enumerate() {
        if seen == keep {
            cut = index;
        }
        if seen == max_chars {
            longer = true;
            break;
        }
    }
    if !longer {
        return Cow::Borrowed(text);
    }

    let cut = trim_trailing_zwj(text, cut);
    let mut out = String::with_capacity(cut + ELLIPSIS.len_utf8());
    out.push_str(&text[..cut]);
    out.push(ELLIPSIS);
    Cow::Owned(out)
}

/// Cut a value in the middle, keeping both ends and the part after the last separator.
///
/// This is the shape a path wants: `C:\Users\luisarandas\AppData\Local\vn\report.pdf` becomes
/// `C:\Users\luisaranda…\report.pdf`, so the file name — the only part a person is looking
/// for — is never what gets cut. When the whole file name fits in the tail budget, the cut
/// starts at the separator that introduces it.
///
/// A `max_chars` below 5 falls back to [`elide`]. A middle cut never starts on a combining
/// mark, so an ellipsis cannot come out wearing somebody's accent.
#[must_use]
pub fn elide_middle(text: &str, max_chars: usize) -> Cow<'_, str> {
    if text.chars().count() <= max_chars {
        return Cow::Borrowed(text);
    }
    if max_chars < 5 {
        return elide(text, max_chars);
    }

    // One character goes to the ellipsis. The head takes a third and the tail the rest,
    // because the end of a path carries more meaning than its beginning.
    let budget = max_chars - 1;
    let mut head = budget / 3;
    let mut tail = budget - head;
    if let Some(separator) = text.rfind(['/', '\\']) {
        let name = text[separator..].chars().count();
        if name <= tail {
            tail = name;
            head = budget - tail;
        }
    }

    let head_end = trim_trailing_zwj(text, index_after(text, head));
    let tail_start = skip_leading_marks(text, last_chars_start(text, tail));
    if tail_start <= head_end {
        // The two ends met, so there is nothing to elide after all.
        return elide(text, max_chars);
    }

    let mut out = String::with_capacity(head_end + ELLIPSIS.len_utf8() + (text.len() - tail_start));
    out.push_str(&text[..head_end]);
    out.push(ELLIPSIS);
    out.push_str(&text[tail_start..]);
    Cow::Owned(out)
}

/// Make a value one line: every control character and every run of spaces becomes a single
/// space, and the ends are trimmed.
///
/// A table cell cannot be two lines, and the string in it comes from a log line, a receipt or
/// a finding — all of which contain newlines on purpose. A value that is already flat is
/// returned borrowed.
///
/// This removes *structure*; [`safe`] removes *deception*. A row that has to survive both
/// draws `one_line(safe(value))`, and for ordinary text both halves borrow.
#[must_use]
pub fn one_line(text: &str) -> Cow<'_, str> {
    if is_flat(text) {
        return Cow::Borrowed(text);
    }

    let mut out = String::with_capacity(text.len());
    let mut pending_space = false;
    for ch in text.chars() {
        if ch == ' ' || ch.is_control() {
            pending_space = true;
            continue;
        }
        if pending_space && !out.is_empty() {
            out.push(' ');
        }
        pending_space = false;
        out.push(ch);
    }
    Cow::Owned(out)
}

/// Remove the characters that change how the rest of a value is shown.
///
/// A bidirectional override makes `invoice\u{202E}fdp.exe` display as `invoiceexe.pdf`; a
/// zero-width character makes two different names look identical. Both are ordinary
/// characters to a string comparison and a file system, so nothing upstream catches them —
/// the screen is the only place they do their work, and this is the function that undoes it.
///
/// Removed: the bidi embeddings, overrides and isolates (U+202A–U+202E, U+2066–U+2069), the
/// bidi marks (U+200E, U+200F), the zero-width set (U+200B–U+200D, U+2060, U+FEFF), the line
/// and paragraph separators (U+2028, U+2029), and C0/C1 control bytes **except** tab, line
/// feed and carriage return — those three are structure, and [`one_line`] is the function
/// that flattens structure. A value with nothing to remove is returned borrowed.
///
/// The stored string is not modified. Whether a log keeps the raw bytes or the safe ones is
/// the application's decision; this function only guarantees what is drawn.
#[must_use]
pub fn safe(text: &str) -> Cow<'_, str> {
    if !text.chars().any(is_deceptive) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(text.chars().filter(|ch| !is_deceptive(*ch)).collect())
}

/// Write a path under the person's home with `~`, and leave every other path alone.
///
/// The home directory is a parameter, so this stays a text function: no environment variable,
/// no filesystem, and a test that passes `C:\Users\bob` explicitly.
///
/// The prefix is compared **exactly**, and the character after it must be a separator.
/// `/home/bob2/a` is not under `/home/bob`, and shortening it to `~/2/a` would be a lie a
/// person acts on. On a case-insensitive volume the caller passes the spelling that volume
/// itself reports (which is what `Paths` returns), so an exact comparison is also the
/// correct one.
#[must_use]
pub fn shorten_path<'a>(path: &'a str, home: &str) -> Cow<'a, str> {
    let home = home.trim_end_matches(['/', '\\']);
    if home.is_empty() || path == home {
        // An empty home is "unknown" and a root home would make every path a child of `~`.
        return if path == home && !home.is_empty() {
            Cow::Borrowed("~")
        } else {
            Cow::Borrowed(path)
        };
    }
    let Some(rest) = path.strip_prefix(home) else {
        return Cow::Borrowed(path);
    };
    if rest == "/" || rest == "\\" {
        return Cow::Borrowed("~");
    }
    if !rest.starts_with(['/', '\\']) {
        return Cow::Borrowed(path);
    }

    let mut out = String::with_capacity(1 + rest.len());
    out.push('~');
    out.push_str(rest);
    Cow::Owned(out)
}

/// Whether a character is already flat: no control, no leading or trailing space, no run.
fn is_flat(text: &str) -> bool {
    let mut space = false;
    for (index, ch) in text.char_indices() {
        if ch.is_control() {
            return false;
        }
        if ch == ' ' {
            if space || index == 0 {
                return false;
            }
            space = true;
        } else {
            space = false;
        }
    }
    !space
}

/// Whether a character can change how the rest of a value is displayed.
fn is_deceptive(ch: char) -> bool {
    matches!(ch,
        '\u{0}'..='\u{8}'          // C0, except tab, line feed and carriage return
        | '\u{b}'..='\u{c}'
        | '\u{e}'..='\u{1f}'
        | '\u{7f}'..='\u{9f}'      // DEL and C1
        | '\u{200b}'..='\u{200d}'  // zero-width space, non-joiner, joiner
        | '\u{200e}' | '\u{200f}'  // left-to-right and right-to-left marks
        | '\u{202a}'..='\u{202e}'  // the bidi embeddings and overrides
        | '\u{2028}' | '\u{2029}'  // line and paragraph separators
        | '\u{2060}'               // word joiner
        | '\u{2066}'..='\u{2069}'  // the bidi isolates
        | '\u{feff}'               // byte-order mark, also zero width
    )
}

/// Whether a character a cut must not start with: a combining mark, or the joiner.
fn is_mark_or_joiner(ch: char) -> bool {
    matches!(ch,
        '\u{300}'..='\u{36f}'      // combining diacritical marks
        | '\u{1ab0}'..='\u{1aff}'
        | '\u{1dc0}'..='\u{1dff}'
        | '\u{20d0}'..='\u{20ff}'
        | '\u{fe20}'..='\u{fe2f}'  // combining half marks
    ) || ch == ZWJ
}

/// The byte index just past the first `chars` characters.
fn index_after(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(index, _)| index)
}

/// The byte index where the last `chars` characters begin.
fn last_chars_start(text: &str, chars: usize) -> usize {
    let mut start = text.len();
    for _ in 0..chars {
        let Some(ch) = text[..start].chars().next_back() else {
            return 0;
        };
        start -= ch.len_utf8();
    }
    start
}

/// Drop a zero-width joiner the cut left dangling at the end of the kept part.
fn trim_trailing_zwj(text: &str, mut end: usize) -> usize {
    while let Some(ch) = text[..end].chars().next_back() {
        if ch != ZWJ {
            break;
        }
        end -= ch.len_utf8();
    }
    end
}

/// Move a cut forward past combining marks, so the ellipsis cannot wear one.
fn skip_leading_marks(text: &str, mut start: usize) -> usize {
    while let Some(ch) = text[start..].chars().next() {
        if !is_mark_or_joiner(ch) {
            break;
        }
        start += ch.len_utf8();
    }
    start
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_that_fits_is_borrowed() {
        assert!(matches!(elide("invoice.pdf", 40), Cow::Borrowed(_)));
        assert!(matches!(elide("invoice.pdf", 11), Cow::Borrowed(_)));
        assert!(matches!(elide_middle("invoice.pdf", 40), Cow::Borrowed(_)));
        assert!(matches!(one_line("a flat line"), Cow::Borrowed(_)));
        assert!(matches!(safe("invoice.pdf"), Cow::Borrowed(_)));
        assert!(matches!(
            shorten_path("/etc/hosts", "/home/bob"),
            Cow::Borrowed(_)
        ));
    }

    #[test]
    fn a_long_value_is_cut_and_marks_itself() {
        assert_eq!(elide("invoice-2024-03.pdf", 10), "invoice-2…");
        assert_eq!(elide("invoice-2024-03.pdf", 1), "…");
        assert_eq!(elide("invoice-2024-03.pdf", 0), "");
    }

    #[test]
    fn a_cut_lands_on_a_character_boundary() {
        // Four-byte, three-byte and two-byte characters, cut at every width there is.
        let text = "€€ação-2024.pdf";
        for max in 0..=text.chars().count() + 2 {
            let cut = elide(text, max);
            assert!(cut.chars().count() <= max, "{max}: {cut:?}");
        }
    }

    #[test]
    fn a_cut_does_not_leave_a_joiner_dangling() {
        assert_eq!(elide("a\u{200D}bcdef", 3), "a…");
        assert!(!elide("a\u{200D}bcdef", 3).contains('\u{200D}'));
    }

    #[test]
    fn a_middle_cut_keeps_the_file_name() {
        let path = r"C:\Users\luisarandas\AppData\Local\vn\archive\report-2024-03.pdf";
        let cut = elide_middle(path, 40);
        assert!(cut.ends_with("report-2024-03.pdf"), "{cut}");
        assert!(cut.starts_with(r"C:\Users"), "{cut}");
        assert!(cut.contains('…'), "{cut}");
        assert_eq!(cut.chars().count(), 40, "{cut}");
    }

    #[test]
    fn a_middle_cut_of_a_plain_value_keeps_both_ends() {
        assert_eq!(elide_middle("0123456789abcdefghij", 10), "012…efghij");
    }

    #[test]
    fn a_narrow_middle_falls_back_to_an_end_cut() {
        assert_eq!(elide_middle("abcdefgh", 4), "abc…");
        assert_eq!(elide_middle("abcdefgh", 0), "");
    }

    #[test]
    fn a_middle_cut_does_not_start_on_a_combining_mark() {
        // The tail budget lands exactly on the mark, which must not end up under the ellipsis.
        let dangling = "XXXXXXXXXXe\u{0301}1234567";
        let cut = elide_middle(dangling, 12);
        assert!(!cut.contains('\u{0301}'), "{cut}");
        assert_eq!(cut, "XXX…1234567");
    }

    #[test]
    fn a_middle_cut_keeps_an_accent_whose_base_it_keeps() {
        // The base is inside the tail, so the mark belongs to it and stays.
        let kept = "XXXXXXXXXXe\u{0301}123456";
        assert_eq!(elide_middle(kept, 12), "XXX…e\u{0301}123456");
    }

    #[test]
    fn one_line_flattens_structure_and_trims_the_ends() {
        assert_eq!(one_line("  a\r\n\tb  "), "a b");
        assert_eq!(one_line("a\nb"), "a b");
        assert_eq!(one_line("a\u{0}b"), "a b");
        assert_eq!(one_line("   "), "");
    }

    #[test]
    fn safe_removes_what_can_redirect_the_eye() {
        assert_eq!(safe("invoice\u{202E}fdp.exe"), "invoicefdp.exe");
        assert_eq!(safe("a\u{200B}b"), "ab");
        assert_eq!(safe("a\u{2066}b\u{2069}"), "ab");
        assert_eq!(safe("a\u{0000}b"), "ab");
        assert_eq!(safe("\u{FEFF}invoice.pdf"), "invoice.pdf");
    }

    #[test]
    fn safe_keeps_the_structure_one_line_removes() {
        assert_eq!(safe("a\nb"), "a\nb");
        assert_eq!(one_line(&safe(" a\u{202E}\n b ")), "a b");
    }

    #[test]
    fn a_path_under_home_is_written_with_a_tilde() {
        assert_eq!(shorten_path("/home/bob/docs/a.pdf", "/home/bob"), "~/docs/a.pdf");
        assert_eq!(shorten_path("/home/bob", "/home/bob"), "~");
        assert_eq!(shorten_path("/home/bob/", "/home/bob"), "~");
        assert_eq!(shorten_path("/home/bob/docs", "/home/bob/"), "~/docs");
    }

    #[test]
    fn a_sibling_with_the_same_prefix_is_not_shortened() {
        assert_eq!(shorten_path("/home/bob2/a", "/home/bob"), "/home/bob2/a");
        assert!(matches!(
            shorten_path("/home/bob2/a", "/home/bob"),
            Cow::Borrowed(_)
        ));
    }

    #[test]
    fn a_windows_home_is_shortened_the_same_way() {
        assert_eq!(
            shorten_path(r"C:\Users\bob\Documents\a.pdf", r"C:\Users\bob"),
            r"~\Documents\a.pdf"
        );
        assert_eq!(
            shorten_path(r"C:\Users\bob2\Documents\a.pdf", r"C:\Users\bob"),
            r"C:\Users\bob2\Documents\a.pdf"
        );
    }

    #[test]
    fn an_unknown_or_root_home_shortens_nothing() {
        assert_eq!(shorten_path("/home/bob/a", ""), "/home/bob/a");
        assert_eq!(shorten_path("/home/bob/a", "/"), "/home/bob/a");
    }
}
