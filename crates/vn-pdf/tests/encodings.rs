//! P3: a one-byte font's encoding — base tables and `/Differences` glyph names.
//!
//! The fixtures are one-page documents whose font dictionary is the subject; the content
//! stream is a hex string, so the codes are exactly the bytes the test means.

// An integration test is a separate crate, so the library's `cfg_attr(test, ...)` does not
// reach it, and panicking is exactly how a test asserts. The lints stay denied everywhere
// the shipped code lives.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use vn_pdf::extract_text;

fn push(out: &mut Vec<u8>, number: u32, body: &str) {
    out.extend_from_slice(format!("{number} 0 obj\n{body}\nendobj\n").as_bytes());
}

/// A one-page document with `font` as object 5 and `extras` as objects 6, 7, …
fn document(font: &str, extras: &[String], content: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"%PDF-1.7\n");
    push(&mut out, 1, "<< /Type /Catalog /Pages 2 0 R >>");
    push(&mut out, 2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    push(
        &mut out,
        3,
        "<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>",
    );
    let content_body = format!(
        "<< /Length {} >>\nstream\n{}\nendstream",
        content.len(),
        String::from_utf8_lossy(content)
    );
    push(&mut out, 4, &content_body);
    push(&mut out, 5, font);
    for (index, extra) in extras.iter().enumerate() {
        push(&mut out, 6 + index as u32, extra);
    }
    out.extend_from_slice(b"trailer << /Root 1 0 R >>\n%%EOF\n");
    out
}

fn text_of(font: &str, extras: &[String], content: &[u8]) -> String {
    let bytes = document(font, extras, content);
    let document = extract_text(&bytes).expect("a readable document");
    document.pages[0].text.clone()
}

#[test]
fn differences_override_the_base_encoding() {
    let font = "<< /Type /Font /Subtype /Type1 /BaseFont /Test \
                /Encoding << /BaseEncoding /WinAnsiEncoding \
                /Differences [65 /Euro 66 /eacute] >> >>";
    assert_eq!(text_of(font, &[], b"BT /F1 12 Tf 72 700 Td <4142> Tj ET"), "€é");
}

#[test]
fn macroman_is_read_when_a_font_declares_it() {
    let font = "<< /Type /Font /Subtype /Type1 /BaseFont /Test /Encoding /MacRomanEncoding >>";
    assert_eq!(text_of(font, &[], b"BT /F1 12 Tf 72 700 Td <8E> Tj ET"), "é");
}

#[test]
fn the_standard_encoding_has_its_own_quotes() {
    let font = "<< /Type /Font /Subtype /Type1 /BaseFont /Test /Encoding /StandardEncoding >>";
    assert_eq!(text_of(font, &[], b"BT /F1 12 Tf 72 700 Td <27A5> Tj ET"), "’¥");
}

#[test]
fn a_glyph_name_may_be_a_unicode_escape() {
    let font = "<< /Type /Font /Subtype /Type1 /BaseFont /Test \
                /Encoding << /Differences [1 /uni20AC 2 /u00E9] >> >>";
    assert_eq!(text_of(font, &[], b"BT /F1 12 Tf 72 700 Td <0102> Tj ET"), "€é");
}

#[test]
fn an_unknown_glyph_name_is_skipped_without_losing_its_neighbours() {
    let font = "<< /Type /Font /Subtype /Type1 /BaseFont /Test \
                /Encoding << /Differences [1 /notaglyph 2 /A] >> >>";
    assert_eq!(text_of(font, &[], b"BT /F1 12 Tf 72 700 Td <0102> Tj ET"), "A");
}

#[test]
fn a_font_with_no_encoding_stays_winansi() {
    let font = "<< /Type /Font /Subtype /Type1 /BaseFont /Test >>";
    assert_eq!(text_of(font, &[], b"BT /F1 12 Tf 72 700 Td <80> Tj ET"), "€");
}

#[test]
fn an_encoding_dictionary_may_be_an_indirect_reference() {
    let font = "<< /Type /Font /Subtype /Type1 /BaseFont /Test /Encoding 6 0 R >>";
    let encoding = "<< /BaseEncoding /WinAnsiEncoding /Differences [65 /Euro] >>".to_owned();
    assert_eq!(
        text_of(font, &[encoding], b"BT /F1 12 Tf 72 700 Td <41> Tj ET"),
        "€"
    );
}

#[test]
fn a_to_unicode_map_wins_over_the_encoding() {
    let cmap = b"1 beginbfchar <0041> <005A> endbfchar";
    let extra = format!(
        "<< /Length {} >>\nstream\n{}\nendstream",
        cmap.len(),
        String::from_utf8_lossy(cmap)
    );
    let font = "<< /Type /Font /Subtype /Type1 /BaseFont /Test /ToUnicode 6 0 R \
                /Encoding << /Differences [65 /Euro] >> >>";
    assert_eq!(text_of(font, &[extra], b"BT /F1 12 Tf 72 700 Td <41> Tj ET"), "Z");
}
