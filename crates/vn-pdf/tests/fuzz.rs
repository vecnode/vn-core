//! P4: the reader is fuzzed deterministically, in the gate.
//!
//! A real `cargo-fuzz` target lives in `crates/vn-pdf/fuzz/` and needs a nightly toolchain
//! and libFuzzer; this test is the same idea made cheap enough for `cargo xtask ci`: a
//! fixed PRNG mutates a seed corpus and every input must either be refused with a typed
//! error or come back as a document that respects the limits it was given. A panic is the
//! failure.
//!
//! The corpus is **synthesized**, not committed: a real invoice is somebody's data, and
//! this repository does not take user data. The seeds are one of each layout the reader
//! claims to handle, plus the shapes that used to break parsers.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use vn_pdf::{Limits, load};

/// A small deterministic generator: xorshift64*, so a failure is reproducible.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, limit: usize) -> usize {
        if limit == 0 {
            0
        } else {
            (self.next() % limit as u64) as usize
        }
    }
}

/// Write one object with `number 0 obj` around `body`.
fn object(out: &mut Vec<u8>, number: u32, body: &str) {
    out.extend_from_slice(format!("{number} 0 obj\n{body}\nendobj\n").as_bytes());
}

fn stream_object(out: &mut Vec<u8>, number: u32, dict: &str, data: &[u8]) {
    out.extend_from_slice(
        format!("{number} 0 obj\n<< {dict} /Length {} >>\nstream\n", data.len()).as_bytes(),
    );
    out.extend_from_slice(data);
    out.extend_from_slice(b"\nendstream\nendobj\n");
}

/// A one-page document with `content` in an uncompressed stream and a Helvetica font.
fn one_page(content: &[u8]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    object(&mut out, 1, "<< /Type /Catalog /Pages 2 0 R >>");
    object(&mut out, 2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    object(
        &mut out,
        3,
        "<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>",
    );
    stream_object(&mut out, 4, "", content);
    object(
        &mut out,
        5,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    );
    out.extend_from_slice(b"trailer << /Root 1 0 R >>\n%%EOF\n");
    out
}

/// The seeds: one per layout, and the hostile shapes.
fn seeds() -> Vec<Vec<u8>> {
    let mut seeds = Vec::new();

    seeds.push(one_page(b"BT /F1 12 Tf 72 700 Td (hello) Tj ET"));

    // A deflated content stream.
    let compressed = miniz_oxide::deflate::compress_to_vec_zlib(b"BT /F1 12 Tf 72 700 Td (z) Tj ET", 6);
    let mut flate = b"%PDF-1.7\n".to_vec();
    object(&mut flate, 1, "<< /Type /Catalog /Pages 2 0 R >>");
    object(&mut flate, 2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    object(
        &mut flate,
        3,
        "<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>",
    );
    stream_object(&mut flate, 4, "/Filter /FlateDecode", &compressed);
    object(
        &mut flate,
        5,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    );
    flate.extend_from_slice(b"trailer << /Root 1 0 R >>\n%%EOF\n");
    seeds.push(flate);

    // An object stream behind a cross-reference stream.
    let members: Vec<(u32, String)> = vec![
        (2, "<< /Type /Catalog /Pages 3 0 R >>".to_owned()),
        (3, "<< /Type /Pages /Kids [4 0 R] /Count 1 >>".to_owned()),
        (
            4,
            "<< /Type /Page /Parent 3 0 R /Resources << /Font << /F1 6 0 R >> >> /Contents 7 0 R >>"
                .to_owned(),
        ),
        (
            6,
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        ),
    ];
    let mut header = String::new();
    let mut bodies = String::new();
    let mut offset = 0;
    for (number, body) in &members {
        header.push_str(&format!("{number} {offset} "));
        offset += body.len() + 1;
        bodies.push_str(body);
        bodies.push('\n');
    }
    let first = header.len();
    let mut objstm = header.into_bytes();
    objstm.extend_from_slice(bodies.as_bytes());
    let compressed_objstm = miniz_oxide::deflate::compress_to_vec_zlib(&objstm, 6);

    let mut xref = b"%PDF-1.7\n".to_vec();
    stream_object(
        &mut xref,
        1,
        &format!("/Type /ObjStm /N 4 /First {first} /Filter /FlateDecode"),
        &compressed_objstm,
    );
    stream_object(&mut xref, 7, "", b"BT /F1 12 Tf 72 700 Td (streamed) Tj ET");
    let entries = vec![0_u8; 8 * 7];
    let offset = xref.len();
    stream_object(
        &mut xref,
        8,
        "/Type /XRef /Size 9 /W [1 4 2] /Index [0 9] /Root 2 0 R",
        &entries,
    );
    xref.extend_from_slice(format!("startxref\n{offset}\n%%EOF\n").as_bytes());
    seeds.push(xref);

    // A font with an encoding dictionary and differences.
    seeds.push(one_page(b"BT /F1 12 Tf 72 700 Td <4142> Tj ET"));

    // The refusals.
    seeds.push(b"%PDF-1.7\n1 0 obj << /Type /Catalog /Encrypt 2 0 R >> endobj\n%%EOF".to_vec());
    seeds.push(b"%PDF-1.7\ntruncated".to_vec());
    seeds.push(b"not a pdf at all".to_vec());
    // A stream that claims a huge length.
    let mut huge = b"%PDF-1.7\n".to_vec();
    huge.extend_from_slice(
        b"1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
          2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n\
          3 0 obj << /Type /Page /Parent 2 0 R /Contents 4 0 R >> endobj\n\
          4 0 obj << /Length 999999999 >> stream\nBT (x) Tj ET\nendstream endobj\n",
    );
    seeds.push(huge);
    // Nesting deeper than the parser allows.
    let mut deep = b"%PDF-1.7\n1 0 obj ".to_vec();
    deep.extend(std::iter::repeat_n(b'[', 200));
    deep.extend(std::iter::repeat_n(b']', 200));
    deep.extend_from_slice(b" endobj\n%%EOF\n");
    seeds.push(deep);
    // A lying object-stream count.
    let mut lying = b"%PDF-1.7\n".to_vec();
    stream_object(&mut lying, 1, "/Type /ObjStm /N 999999 /First 0", b"2 0 3 5 ");
    lying.extend_from_slice(b"trailer << /Root 2 0 R >>\n%%EOF\n");
    seeds.push(lying);

    seeds
}

fn mutate(bytes: &mut Vec<u8>, rng: &mut Rng) {
    if bytes.is_empty() {
        bytes.push(b'%');
        return;
    }
    match rng.below(6) {
        0 => {
            let at = rng.below(bytes.len());
            bytes[at] ^= 1 << rng.below(8);
        }
        1 => {
            let at = rng.below(bytes.len());
            bytes[at] = [0x00, 0xff, b'/', b'(', b')', b'<', b'>'][rng.below(7)];
        }
        2 => {
            let at = rng.below(bytes.len());
            bytes.truncate(at);
        }
        3 => {
            let at = rng.below(bytes.len());
            let end = (at + 1 + rng.below(16)).min(bytes.len());
            bytes.drain(at..end);
        }
        4 => {
            let at = rng.below(bytes.len());
            let token =
                [b"obj".as_slice(), b"endstream", b"<<", b">>", b"9999999999"].as_slice()[rng.below(5)];
            bytes.splice(at..at, token.iter().copied());
        }
        _ => {
            let at = rng.below(bytes.len());
            let end = (at + 1 + rng.below(64)).min(bytes.len());
            let chunk: Vec<u8> = bytes[at..end].to_vec();
            let insert = rng.below(bytes.len());
            bytes.splice(insert..insert, chunk);
        }
    }
}

#[test]
fn mutated_documents_never_panic_and_respect_their_limits() {
    let seeds = seeds();
    let limits = Limits {
        max_file_bytes: 1024 * 1024,
        max_objects: 5_000,
        max_values: 50_000,
        max_page_depth: 16,
        max_pages: 100,
        max_inflate_bytes: 4 * 1024 * 1024,
        max_text_bytes: 1024 * 1024,
    };

    let mut rng = Rng(0x1234_5678_9abc_def0);
    for iteration in 0..2_000 {
        let seed = rng.below(seeds.len());
        let mut bytes = seeds[seed].clone();
        for _ in 0..1 + rng.below(8) {
            mutate(&mut bytes, &mut rng);
        }
        // A panic here is the failure this test exists to find; a document that comes back
        // must still respect the limits it was read with.
        if let Ok(document) = load(&bytes, &limits) {
            assert!(
                document.pages.len() <= limits.max_pages,
                "iteration {iteration}, seed {seed}: too many pages"
            );
            assert!(
                document.text().len() <= limits.max_text_bytes + limits.max_pages,
                "iteration {iteration}, seed {seed}: too much text"
            );
        }
    }
}

#[test]
fn empty_and_random_bytes_are_refused_without_a_panic() {
    let limits = Limits::default();
    assert!(load(b"", &limits).is_err());
    let mut rng = Rng(7);
    for _ in 0..200 {
        let length = rng.below(512);
        let bytes: Vec<u8> = (0..length).map(|_| rng.next() as u8).collect();
        assert!(load(&bytes, &limits).is_err());
    }
}
