//! P2: object streams, cross-reference streams, `/Prev` chains and indirect lengths.
//!
//! These fixtures are built the way modern producers write: the catalog, page tree and
//! fonts live inside a compressed `/ObjStm`, the table is an `/XRef` stream, and
//! `startxref` points at that stream's object header.

// An integration test is a separate crate, so the library's `cfg_attr(test, ...)` does not
// reach it, and panicking is exactly how a test asserts. The lints stay denied everywhere
// the shipped code lives.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use vn_pdf::{Problem, extract_text};

/// A PDF under construction, with the file offset of every object it writes.
struct Pdf {
    bytes: Vec<u8>,
    next: u32,
    /// Indexed by object number; `0` means "not written at the top level".
    offsets: Vec<usize>,
}

impl Pdf {
    fn new() -> Self {
        Self {
            bytes: b"%PDF-1.7\n".to_vec(),
            next: 1,
            offsets: vec![0],
        }
    }

    /// Reserve `count` object numbers and return the first.
    fn reserve(&mut self, count: u32) -> u32 {
        let first = self.next;
        self.next += count;
        self.offsets.resize(self.next as usize, 0);
        first
    }

    fn write(&mut self, number: u32, body: &str) {
        self.offsets[number as usize] = self.bytes.len();
        self.bytes
            .extend_from_slice(format!("{number} 0 obj\n{body}\nendobj\n").as_bytes());
    }

    /// A stream object, with `/Length` added to `extra`.
    fn write_stream(&mut self, number: u32, extra: &str, data: &[u8]) {
        let dict = format!("/Length {}{extra}", data.len());
        self.write_stream_with_dict(number, &dict, data);
    }

    /// A stream object whose dictionary is given whole, for an indirect `/Length`.
    fn write_stream_with_dict(&mut self, number: u32, dict: &str, data: &[u8]) {
        self.offsets[number as usize] = self.bytes.len();
        self.bytes
            .extend_from_slice(format!("{number} 0 obj\n<< {dict} >>\nstream\n").as_bytes());
        self.bytes.extend_from_slice(data);
        self.bytes.extend_from_slice(b"\nendstream\nendobj\n");
    }

    /// A classic trailer and `%%EOF`, returning the trailer's offset (a `/Prev` target).
    fn finish_classic(self, root: u32) -> (Vec<u8>, usize) {
        let mut bytes = self.bytes;
        let trailer_offset = bytes.len();
        bytes.extend_from_slice(format!("trailer << /Root {root} 0 R >>\n%%EOF\n").as_bytes());
        (bytes, trailer_offset)
    }

    /// A complete cross-reference stream and `startxref`.
    ///
    /// `compressed` names each object stream and the objects it holds, so the type-2
    /// entries are the ones a real writer would produce. The reader does not consume the
    /// entries — it scans and expands — but a fixture that lies about its table would be
    /// testing the wrong thing.
    fn finish_xref(mut self, root: u32, info: Option<u32>, compressed: &[(u32, Vec<u32>)]) -> Vec<u8> {
        let xref_number = self.next;
        self.next += 1;
        self.offsets.resize(self.next as usize, 0);
        let xref_offset = self.bytes.len();
        self.offsets[xref_number as usize] = xref_offset;
        let size = self.next;

        let mut entries = Vec::with_capacity(size as usize * 7);
        for number in 0..size {
            let (kind, field2, field3) = if number == 0 {
                (0_u8, 0_u32, 0_u16)
            } else if self.offsets[number as usize] != 0 {
                (1, self.offsets[number as usize] as u32, 0)
            } else if let Some((stream, index)) = compressed.iter().find_map(|(stream, members)| {
                members
                    .iter()
                    .position(|member| *member == number)
                    .map(|index| (*stream, index as u16))
            }) {
                (2, stream, index)
            } else {
                (0, 0, 0)
            };
            entries.push(kind);
            entries.extend_from_slice(&field2.to_be_bytes());
            entries.extend_from_slice(&field3.to_be_bytes());
        }

        let dict = format!(
            "/Type /XRef /Size {size} /W [1 4 2] /Index [0 {size}] /Root {root} 0 R{} /Length {}",
            info.map(|number| format!(" /Info {number} 0 R"))
                .unwrap_or_default(),
            entries.len()
        );
        self.write_stream_with_dict(xref_number, &dict, &entries);
        self.bytes
            .extend_from_slice(format!("startxref\n{xref_offset}\n%%EOF\n").as_bytes());
        self.bytes
    }
}

/// The body of an object stream and its `/First` value.
fn objstm_body(entries: &[(u32, String)]) -> (Vec<u8>, usize) {
    let mut header = String::new();
    let mut bodies = String::new();
    let mut offset = 0_usize;
    for (number, body) in entries {
        header.push_str(&format!("{number} {offset} "));
        offset += body.len() + 1;
        bodies.push_str(body);
        bodies.push('\n');
    }
    let first = header.len();
    let mut out = header.into_bytes();
    out.extend_from_slice(bodies.as_bytes());
    (out, first)
}

/// One page whose catalog is inside an object stream, read through the xref stream.
fn streamed_document(info: Option<&str>) -> Vec<u8> {
    let mut pdf = Pdf::new();
    let objstm = pdf.reserve(1);
    let catalog = pdf.reserve(1);
    let pages = pdf.reserve(1);
    let page = pdf.reserve(1);
    let content = pdf.reserve(1);
    let font = pdf.reserve(1);
    let info_number = info.map(|_| pdf.reserve(1));

    let mut members = vec![
        (catalog, format!("<< /Type /Catalog /Pages {pages} 0 R >>")),
        (pages, format!("<< /Type /Pages /Kids [{page} 0 R] /Count 1 >>")),
        (
            page,
            format!(
                "<< /Type /Page /Parent {pages} 0 R /Resources << /Font << /F1 {font} 0 R >> >> \
                 /Contents {content} 0 R >>"
            ),
        ),
        (
            font,
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        ),
    ];
    if let (Some(title), Some(number)) = (info, info_number) {
        members.push((number, format!("<< /Title ({title}) >>")));
    }

    let (body, first) = objstm_body(&members);
    let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&body, 6);
    pdf.write_stream(
        objstm,
        &format!(
            "/Type /ObjStm /N {} /First {first} /Filter /FlateDecode",
            members.len()
        ),
        &compressed,
    );
    pdf.write_stream(content, "", b"BT /F1 12 Tf 72 700 Td (Streamed 9) Tj ET");

    pdf.finish_xref(
        catalog,
        info_number,
        &[(objstm, members.iter().map(|(number, _)| *number).collect())],
    )
}

#[test]
fn a_catalog_inside_an_object_stream_is_found_through_the_xref_stream() {
    let bytes = streamed_document(None);
    let document = extract_text(&bytes).expect("a readable document");

    assert_eq!(document.pages[0].text, "Streamed 9");
    assert!(document.problems.is_empty(), "{:?}", document.problems);
    assert!(document.metadata.title.is_none());
}

#[test]
fn metadata_can_live_in_the_xref_stream_dictionary() {
    let bytes = streamed_document(Some("Fatura 7"));
    let document = extract_text(&bytes).expect("a readable document");

    assert_eq!(document.metadata.title.as_deref(), Some("Fatura 7"));
    assert_eq!(document.pages[0].text, "Streamed 9");
}

#[test]
fn a_prev_chain_finds_the_root_in_an_older_section() {
    let mut pdf = Pdf::new();
    let catalog = pdf.reserve(1);
    let pages = pdf.reserve(1);
    let page = pdf.reserve(1);
    let content = pdf.reserve(1);
    let font = pdf.reserve(1);

    pdf.write(catalog, &format!("<< /Type /Catalog /Pages {pages} 0 R >>"));
    pdf.write(pages, &format!("<< /Type /Pages /Kids [{page} 0 R] /Count 1 >>"));
    pdf.write(
        page,
        &format!(
            "<< /Type /Page /Parent {pages} 0 R /Resources << /Font << /F1 {font} 0 R >> >> \
             /Contents {content} 0 R >>"
        ),
    );
    pdf.write_stream(content, "", b"BT /F1 12 Tf 72 700 Td (Older root) Tj ET");
    pdf.write(font, "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>");

    let (base, trailer_offset) = pdf.finish_classic(catalog);

    // An incremental section that updates nothing and points back at the classic trailer
    // for the keys it does not repeat.
    let mut bytes = base;
    let section_offset = bytes.len();
    let entries = [0_u8; 7];
    let dict = format!("/Type /XRef /Size 7 /W [1 4 2] /Index [0 1] /Prev {trailer_offset} /Length 7");
    bytes.extend_from_slice(format!("6 0 obj\n<< {dict} >>\nstream\n").as_bytes());
    bytes.extend_from_slice(&entries);
    bytes.extend_from_slice(b"\nendstream\nendobj\n");
    bytes.extend_from_slice(format!("startxref\n{section_offset}\n%%EOF\n").as_bytes());

    let document = extract_text(&bytes).expect("a readable document");
    assert_eq!(document.pages[0].text, "Older root");
}

#[test]
fn a_prev_cycle_ends_and_the_document_still_reads() {
    let header = b"%PDF-1.7\n";
    let a_template = "1 0 obj\n<< /Type /XRef /Size 8 /W [1 4 2] /Index [0 1] /Root 3 0 R /Prev 0000000000 /Length 7 >>\nstream\n0000000\nendstream\nendobj\n";
    let b_template = "2 0 obj\n<< /Type /XRef /Size 8 /W [1 4 2] /Index [0 1] /Prev 0000000000 /Length 7 >>\nstream\n0000000\nendstream\nendobj\n";

    let a_offset = header.len();
    let b_offset = a_offset + a_template.len();
    let a = a_template.replace("0000000000", &format!("{b_offset:010}"));
    let b = b_template.replace("0000000000", &format!("{a_offset:010}"));

    let mut bytes = header.to_vec();
    bytes.extend_from_slice(a.as_bytes());
    bytes.extend_from_slice(b.as_bytes());
    bytes.extend_from_slice(b"3 0 obj\n<< /Type /Catalog /Pages 4 0 R >>\nendobj\n");
    bytes.extend_from_slice(b"4 0 obj\n<< /Type /Pages /Kids [5 0 R] /Count 1 >>\nendobj\n");
    bytes.extend_from_slice(
        b"5 0 obj\n<< /Type /Page /Parent 4 0 R /Resources << /Font << /F1 7 0 R >> >> /Contents 6 0 R >>\nendobj\n",
    );
    let content = b"BT /F1 12 Tf 72 700 Td (Cycled once) Tj ET";
    bytes.extend_from_slice(
        format!(
            "6 0 obj\n<< /Length {} >>\nstream\n{}\nendstream\nendobj\n",
            content.len(),
            String::from_utf8_lossy(content)
        )
        .as_bytes(),
    );
    bytes.extend_from_slice(b"7 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n");
    bytes.extend_from_slice(format!("startxref\n{a_offset}\n%%EOF\n").as_bytes());

    // The cycle must end at the visited set, not run to the section cap or for ever.
    let document = extract_text(&bytes).expect("a readable document");
    assert_eq!(document.pages[0].text, "Cycled once");
}

#[test]
fn an_indirect_length_reads_past_a_literal_endstream() {
    let content = b"BT /F1 12 Tf 72 700 Td (before endstream after) Tj ET";

    let mut pdf = Pdf::new();
    let catalog = pdf.reserve(1);
    let pages = pdf.reserve(1);
    let page = pdf.reserve(1);
    let content_object = pdf.reserve(1);
    let font = pdf.reserve(1);
    let length_object = pdf.reserve(1);

    pdf.write(catalog, &format!("<< /Type /Catalog /Pages {pages} 0 R >>"));
    pdf.write(pages, &format!("<< /Type /Pages /Kids [{page} 0 R] /Count 1 >>"));
    pdf.write(
        page,
        &format!(
            "<< /Type /Page /Parent {pages} 0 R /Resources << /Font << /F1 {font} 0 R >> >> \
             /Contents {content_object} 0 R >>"
        ),
    );
    pdf.write_stream_with_dict(content_object, &format!("/Length {length_object} 0 R"), content);
    pdf.write(font, "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>");
    pdf.write(length_object, &content.len().to_string());

    let (bytes, _) = pdf.finish_classic(catalog);
    let document = extract_text(&bytes).expect("a readable document");
    assert_eq!(document.pages[0].text, "before endstream after");
}

#[test]
fn a_broken_object_stream_is_reported_and_the_rest_is_read() {
    let mut pdf = Pdf::new();
    let objstm = pdf.reserve(1);
    let catalog = pdf.reserve(1);
    let pages = pdf.reserve(1);
    let page = pdf.reserve(1);
    let content = pdf.reserve(1);
    let font = pdf.reserve(1);

    let members = vec![
        (catalog, format!("<< /Type /Catalog /Pages {pages} 0 R >>")),
        (pages, format!("<< /Type /Pages /Kids [{page} 0 R] /Count 1 >>")),
        (
            page,
            format!(
                "<< /Type /Page /Parent {pages} 0 R /Resources << /Font << /F1 {font} 0 R >> >> \
                 /Contents {content} 0 R >>"
            ),
        ),
        (
            font,
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        ),
    ];
    let (body, first) = objstm_body(&members);
    let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&body, 6);
    // `/N` claims more objects than the body holds: the pairs that are there still work.
    pdf.write_stream(
        objstm,
        &format!("/Type /ObjStm /N 99 /First {first} /Filter /FlateDecode"),
        &compressed,
    );
    pdf.write_stream(content, "", b"BT /F1 12 Tf 72 700 Td (Partial) Tj ET");

    let bytes = pdf.finish_xref(
        catalog,
        None,
        &[(objstm, members.iter().map(|(number, _)| *number).collect())],
    );
    let document = extract_text(&bytes).expect("a readable document");

    assert_eq!(document.pages[0].text, "Partial");
    assert!(
        document
            .problems
            .iter()
            .any(|problem| matches!(problem, Problem::ObjectStream(number) if *number == objstm)),
        "{:?}",
        document.problems
    );
}

#[test]
fn a_top_level_update_overrides_the_version_in_an_object_stream() {
    let mut pdf = Pdf::new();
    let objstm = pdf.reserve(1);
    let catalog = pdf.reserve(1);
    let pages = pdf.reserve(1);
    let page = pdf.reserve(1);
    let old_content = pdf.reserve(1);
    let font = pdf.reserve(1);

    let members = vec![
        (catalog, format!("<< /Type /Catalog /Pages {pages} 0 R >>")),
        (pages, format!("<< /Type /Pages /Kids [{page} 0 R] /Count 1 >>")),
        (
            page,
            format!(
                "<< /Type /Page /Parent {pages} 0 R /Resources << /Font << /F1 {font} 0 R >> >> \
                 /Contents {old_content} 0 R >>"
            ),
        ),
        (
            font,
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        ),
    ];
    let (body, first) = objstm_body(&members);
    let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&body, 6);
    pdf.write_stream(
        objstm,
        &format!(
            "/Type /ObjStm /N {} /First {first} /Filter /FlateDecode",
            members.len()
        ),
        &compressed,
    );
    pdf.write_stream(old_content, "", b"BT /F1 12 Tf 72 700 Td (old) Tj ET");

    // The update: a newer page with the same number, written after the object stream, and
    // a new content stream for it.
    let new_content = pdf.reserve(1);
    pdf.write(
        page,
        &format!(
            "<< /Type /Page /Parent {pages} 0 R /Resources << /Font << /F1 {font} 0 R >> >> \
             /Contents {new_content} 0 R >>"
        ),
    );
    pdf.write_stream(new_content, "", b"BT /F1 12 Tf 72 700 Td (new) Tj ET");

    let bytes = pdf.finish_xref(
        catalog,
        None,
        &[(objstm, members.iter().map(|(number, _)| *number).collect())],
    );
    let document = extract_text(&bytes).expect("a readable document");
    assert_eq!(document.pages[0].text, "new");
}
