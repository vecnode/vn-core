//! End-to-end reads of constructed documents, through the public API only.
//!
//! Each fixture is a real PDF written by this test: an object graph, a page tree, a
//! content stream and a font dictionary. The parser is xref-free by design, so a document
//! without an xref table is exactly what it expects — and building one by hand keeps every
//! field visible in the assertion that follows.

// An integration test is a separate crate, so the library's `cfg_attr(test, ...)` does not
// reach it, and panicking is exactly how a test asserts. The lints stay denied everywhere
// the shipped code lives.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use vn_pdf::{Document, Limits, PdfError, Problem, load};

/// A PDF under construction.
struct Pdf {
    bytes: Vec<u8>,
    next: u32,
}

impl Pdf {
    fn new() -> Self {
        Self {
            bytes: b"%PDF-1.7\n".to_vec(),
            next: 1,
        }
    }

    /// Add an object and return its number.
    fn object(&mut self, body: &[u8]) -> u32 {
        let number = self.next;
        self.next += 1;
        self.bytes
            .extend_from_slice(format!("{number} 0 obj\n").as_bytes());
        self.bytes.extend_from_slice(body);
        self.bytes.extend_from_slice(b"\nendobj\n");
        number
    }

    /// Add a stream object; `extra` is appended to the stream's dictionary.
    fn stream(&mut self, extra: &str, data: &[u8]) -> u32 {
        let head = format!("<< /Length {}{extra} >>\nstream\n", data.len());
        let number = self.next;
        self.next += 1;
        self.bytes
            .extend_from_slice(format!("{number} 0 obj\n").as_bytes());
        self.bytes.extend_from_slice(head.as_bytes());
        self.bytes.extend_from_slice(data);
        self.bytes.extend_from_slice(b"\nendstream\nendobj\n");
        number
    }

    fn finish(self) -> Vec<u8> {
        let mut bytes = self.bytes;
        bytes.extend_from_slice(b"trailer << /Root 1 0 R >>\n%%EOF\n");
        bytes
    }
}

/// A one-page document whose content stream is `content`, uncompressed.
fn one_page(content: &str) -> Vec<u8> {
    let mut pdf = Pdf::new();
    let catalog = pdf.object(b"<< /Type /Catalog /Pages 2 0 R >>");
    let pages = pdf.object(b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    let page = pdf.object(
        format!(
            "<< /Type /Page /Parent {pages} 0 R /Resources << /Font << /F1 5 0 R >> >> \
             /MediaBox [0 0 595 842] /Contents 4 0 R >>"
        )
        .as_bytes(),
    );
    let contents = pdf.stream("", content.as_bytes());
    pdf.object(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>");
    assert_eq!((catalog, pages, page, contents), (1, 2, 3, 4));
    pdf.finish()
}

fn read(bytes: &[u8]) -> Document {
    load(bytes, &Limits::default()).expect("a readable document")
}

#[test]
fn a_minimal_document_reads_its_own_text() {
    let bytes = one_page("BT /F1 12 Tf 72 700 Td (Fatura 123) Tj ET");
    let document = read(&bytes);

    assert_eq!(document.pages.len(), 1);
    assert_eq!(document.pages[0].number, 1);
    assert_eq!(document.pages[0].text, "Fatura 123");
    assert_eq!(document.text(), "Fatura 123");
    assert_eq!(document.pages[0].width, 595.0);
    assert_eq!(document.pages[0].height, 842.0);
    assert!(document.problems.is_empty(), "{:?}", document.problems);
    assert!(document.is_complete());

    let item = &document.pages[0].items[0];
    assert_eq!(item.font, "F1");
    assert_eq!(item.size, 12.0);
    assert_eq!(item.x, 72.0);
    assert_eq!(item.y, 700.0);
}

#[test]
fn a_flate_compressed_content_stream_is_inflated() {
    let content = b"BT /F1 12 Tf 72 700 Td (Recibo 7) Tj ET";
    let compressed = miniz_oxide::deflate::compress_to_vec_zlib(content, 6);

    let mut pdf = Pdf::new();
    pdf.object(b"<< /Type /Catalog /Pages 2 0 R >>");
    pdf.object(b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    pdf.object(b"<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>");
    pdf.stream(" /Filter /FlateDecode", &compressed);
    pdf.object(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>");

    let document = read(&pdf.finish());
    assert_eq!(document.pages[0].text, "Recibo 7");
    assert!(document.problems.is_empty(), "{:?}", document.problems);
}

#[test]
fn a_type0_font_is_decoded_through_its_to_unicode_map() {
    let mut pdf = Pdf::new();
    pdf.object(b"<< /Type /Catalog /Pages 2 0 R >>");
    pdf.object(b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    pdf.object(b"<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>");
    pdf.stream("", b"BT /F1 12 Tf 72 700 Td <000100020003> Tj ET");
    pdf.object(b"<< /Type /Font /Subtype /Type0 /BaseFont /Test /ToUnicode 6 0 R >>");
    pdf.stream(
        "",
        b"1 beginbfchar <0001> <0041> <0002> <0042> <0003> <0043> endbfchar",
    );

    let document = read(&pdf.finish());
    assert_eq!(document.pages[0].text, "ABC");
    assert!(document.problems.is_empty(), "{:?}", document.problems);
}

#[test]
fn a_two_byte_font_without_a_map_is_reported_and_left_unread() {
    let mut pdf = Pdf::new();
    pdf.object(b"<< /Type /Catalog /Pages 2 0 R >>");
    pdf.object(b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    pdf.object(b"<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>");
    pdf.stream("", b"BT /F1 12 Tf 72 700 Td <00010002> Tj ET");
    pdf.object(b"<< /Type /Font /Subtype /Type0 /BaseFont /Test >>");

    let document = read(&pdf.finish());
    assert_eq!(document.pages[0].text, "");
    assert!(
        document
            .problems
            .iter()
            .any(|problem| matches!(problem, Problem::MissingToUnicode(font) if font == "F1")),
        "{:?}",
        document.problems
    );
}

#[test]
fn a_document_that_does_not_begin_with_a_header_is_refused() {
    assert_eq!(
        load(b"just some bytes", &Limits::default()),
        Err(PdfError::NotPdf)
    );
}

#[test]
fn an_encrypted_document_is_named_rather_than_half_read() {
    let bytes =
        b"%PDF-1.7\n1 0 obj << /Type /Catalog /Encrypt 2 0 R >> endobj\ntrailer << /Root 1 0 R >>\n%%EOF";
    assert_eq!(load(bytes, &Limits::default()), Err(PdfError::Encrypted));
}

#[test]
fn a_truncated_document_is_malformed() {
    let bytes = b"%PDF-1.7\nnada aqui\n%%EOF";
    assert!(matches!(
        load(bytes, &Limits::default()),
        Err(PdfError::Malformed { .. })
    ));
}

#[test]
fn an_inflate_bomb_hits_the_budget_instead_of_the_memory() {
    let zeros = vec![b'A'; 1024 * 1024];
    let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&zeros, 9);

    let mut pdf = Pdf::new();
    pdf.object(b"<< /Type /Catalog /Pages 2 0 R >>");
    pdf.object(b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    pdf.object(b"<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>");
    pdf.stream(" /Filter /FlateDecode", &compressed);
    pdf.object(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>");

    let limits = Limits {
        max_inflate_bytes: 4096,
        ..Limits::default()
    };
    assert!(matches!(
        load(&pdf.finish(), &limits),
        Err(PdfError::LimitExceeded {
            what: "inflated bytes",
            ..
        })
    ));
}

#[test]
fn more_pages_than_the_cap_are_truncated_and_said_so() {
    let mut pdf = Pdf::new();
    pdf.object(b"<< /Type /Catalog /Pages 2 0 R >>");
    pdf.object(b"<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 >>");
    for number in 1..=3 {
        pdf.object(
            format!(
                "<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 9 0 R >> >> \
                 /Contents {} 0 R >>",
                number + 5
            )
            .as_bytes(),
        );
    }
    for text in ["one", "two", "three"] {
        pdf.stream("", format!("BT /F1 12 Tf 72 700 Td ({text}) Tj ET").as_bytes());
    }
    pdf.object(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>");

    let limits = Limits {
        max_pages: 2,
        ..Limits::default()
    };
    let document = load(&pdf.finish(), &limits).expect("a readable document");

    assert_eq!(document.pages.len(), 2);
    assert_eq!(document.pages[0].text, "one");
    assert_eq!(document.pages[1].text, "two");
    assert!(
        document.problems.contains(&Problem::PageLimit),
        "{:?}",
        document.problems
    );
}

#[test]
fn a_page_tree_deeper_than_the_cap_falls_back_to_the_page_objects() {
    let mut pdf = Pdf::new();
    pdf.object(b"<< /Type /Catalog /Pages 2 0 R >>");
    pdf.object(b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    pdf.object(b"<< /Type /Pages /Kids [4 0 R] /Count 1 >>");
    pdf.object(b"<< /Type /Pages /Kids [5 0 R] /Count 1 >>");
    pdf.object(b"<< /Type /Page /Parent 4 0 R /Resources << /Font << /F1 7 0 R >> >> /Contents 6 0 R >>");
    pdf.stream("", b"BT /F1 12 Tf 72 700 Td (deep) Tj ET");
    pdf.object(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>");

    let limits = Limits {
        max_page_depth: 1,
        ..Limits::default()
    };
    let document = load(&pdf.finish(), &limits).expect("a readable document");

    assert_eq!(document.pages.len(), 1);
    assert_eq!(document.pages[0].text, "deep");
    assert!(
        document.problems.contains(&Problem::PageDepth),
        "{:?}",
        document.problems
    );
}

#[test]
fn the_text_budget_cuts_the_run_and_says_so() {
    let bytes = one_page("BT /F1 12 Tf 72 700 Td (abcdef) Tj ET");
    let limits = Limits {
        max_text_bytes: 3,
        ..Limits::default()
    };
    let document = load(&bytes, &limits).expect("a readable document");

    assert_eq!(document.pages[0].text, "abc");
    assert!(
        document.problems.contains(&Problem::TextLimit),
        "{:?}",
        document.problems
    );
}

#[test]
fn the_media_box_sets_the_page_size() {
    let mut pdf = Pdf::new();
    pdf.object(b"<< /Type /Catalog /Pages 2 0 R >>");
    pdf.object(b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    pdf.object(
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 400] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>",
    );
    pdf.stream("", b"BT /F1 10 Tf 10 10 Td (small) Tj ET");
    pdf.object(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>");

    let document = read(&pdf.finish());
    assert_eq!(document.pages[0].width, 300.0);
    assert_eq!(document.pages[0].height, 400.0);
}

#[test]
fn metadata_is_read_from_the_info_dictionary() {
    let mut pdf = Pdf::new();
    pdf.object(b"<< /Type /Catalog /Pages 2 0 R >>");
    pdf.object(b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    pdf.object(b"<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>");
    pdf.stream("", b"BT /F1 12 Tf 72 700 Td (x) Tj ET");
    pdf.object(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>");
    let info = pdf.object(b"<< /Title (Recibo 42) /Author (Ana) /Producer (vn-finance) >>");

    let mut bytes = pdf.finish();
    let text = format!("trailer << /Root 1 0 R /Info {info} 0 R >>\n%%EOF\n");
    // Replace the trailer the builder wrote with one that names the info dictionary.
    let trailer_at = bytes
        .windows(7)
        .rposition(|window| window == b"trailer")
        .expect("a trailer");
    bytes.truncate(trailer_at);
    bytes.extend_from_slice(text.as_bytes());

    let document = read(&bytes);
    assert_eq!(document.metadata.title.as_deref(), Some("Recibo 42"));
    assert_eq!(document.metadata.author.as_deref(), Some("Ana"));
    assert_eq!(document.metadata.producer.as_deref(), Some("vn-finance"));
    assert_eq!(document.pages[0].text, "x");
}

#[test]
fn a_document_with_no_text_says_so_instead_of_being_empty() {
    let mut pdf = Pdf::new();
    pdf.object(b"<< /Type /Catalog /Pages 2 0 R >>");
    pdf.object(b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    pdf.object(b"<< /Type /Page /Parent 2 0 R /Resources << >> /Contents 4 0 R >>");
    pdf.stream("", b"0 0 100 100 re f");

    let document = read(&pdf.finish());
    assert_eq!(document.pages[0].text, "");
    assert!(
        document.problems.contains(&Problem::NoText),
        "{:?}",
        document.problems
    );
}
