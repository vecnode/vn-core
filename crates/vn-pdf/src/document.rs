//! The document graph: objects, streams, the page tree, fonts and metadata.
//!
//! This is the half of the reader that knows what a PDF *means*: `N 0 obj … endobj` is an
//! object, `/Type /Page` is a page, `/ToUnicode` turns codes into characters. It is
//! deliberately xref-free for **finding** objects — the reference implementation scanned
//! for object headers, and doing so is what lets a file with a broken xref still be read —
//! and xref-aware for **understanding** the document: the cross-reference stream (or the
//! classic table's trailer) is where `/Root`, `/Info` and `/Prev` live.
//!
//! Modern files put most of their objects in an object stream (`/ObjStm`): a compressed
//! stream whose body is a table of `number offset` pairs followed by the objects
//! themselves. An object found there has no `obj`/`endobj` wrapper, and its effective
//! position in the file is the object stream's position — which is what decides between
//! two versions of one number when a document has been updated in place. That rule is
//! "the definition with the greatest file offset wins", and it is why [`Object::order`]
//! exists: a top-level object is ordered by its header, an object in a stream by the
//! stream's header plus its index.
//!
//! Every scan is bounded by [`Limits`].

use std::collections::BTreeMap;

use crate::cmap::parse_to_unicode;
use crate::content;
use crate::encoding::{BaseEncoding, decode_text_string, glyph_name_to_text, latin1_to_string};
use crate::filter::{InflateError, inflate};
use crate::layout;
use crate::object::{Budget, Cursor, Value, find, read_number_token, read_value, skip_whitespace};
use crate::{Document, Limits, Metadata, Page, PdfError, Problem, TextItem};

/// A4's width in points, used when a page does not say how big it is.
const DEFAULT_WIDTH: f32 = 595.0;

/// A4's height in points.
const DEFAULT_HEIGHT: f32 = 842.0;

/// How many cross-reference sections one `/Prev` chain may have.
const MAX_XREF_SECTIONS: usize = 64;

/// One object of the file.
struct Object {
    num: u32,
    /// Any PDF value: a dictionary, but also the number an indirect /Length names,
    /// or an array a page's /Kids points at.
    value: Value,
    /// The byte range of the stream body, between `stream` and `endstream`.
    stream: Option<StreamRange>,
    decoded: Option<Vec<u8>>,
    decode_failed: bool,
    /// Where the definition sits in the file: the header's offset, and the index inside
    /// an object stream. The greater order wins when a number is defined twice.
    order: (usize, u32),
}

/// Where a stream's bytes are, and how to be sure.
struct StreamRange {
    start: usize,
    end: usize,
    /// An indirect `/Length`, resolved after every object header has been read.
    length_ref: Option<u32>,
}

/// What parsing the object headers produced, and whether a cap stopped it.
struct Parsed {
    objects: Vec<Object>,
    objects_capped: bool,
}

/// What the cross-reference stream or trailer says about the document.
#[derive(Debug, Default)]
struct Trailer {
    root: Option<Value>,
    info: Option<Value>,
    encrypt: bool,
}

/// Read a PDF's text.
pub(crate) fn load(bytes: &[u8], limits: &Limits) -> Result<Document, PdfError> {
    if bytes.len() > limits.max_file_bytes {
        return Err(PdfError::LimitExceeded {
            what: "file bytes",
            limit: limits.max_file_bytes,
        });
    }
    if !crate::looks_like_pdf(bytes) {
        return Err(PdfError::NotPdf);
    }

    // The trailer is read first because it is where `/Encrypt` belongs in a file whose
    // objects are compressed: the raw substring check below is a second net, not the only
    // one.
    let trailer = read_trailer(bytes);
    if trailer.encrypt || find(bytes, b"/Encrypt", 0).is_some() {
        return Err(PdfError::Encrypted);
    }

    let mut problems: Vec<Problem> = Vec::new();
    let mut budget = Budget::new(limits.max_values);

    let parsed = parse_objects(bytes, limits, &mut budget);
    if parsed.objects_capped {
        return Err(PdfError::LimitExceeded {
            what: "objects",
            limit: limits.max_objects,
        });
    }
    if parsed.objects.is_empty() {
        return Err(PdfError::Malformed {
            detail: "no readable objects".to_owned(),
        });
    }
    let mut objects = parsed.objects;
    resolve_length_refs(&mut objects, bytes);
    decode_streams(&mut objects, bytes, limits, &mut problems)?;
    expand_object_streams(&mut objects, limits, &mut budget, &mut problems)?;
    if budget.exhausted() {
        return Err(PdfError::LimitExceeded {
            what: "object values",
            limit: limits.max_values,
        });
    }

    let pages = collect_pages(&objects, trailer.root.as_ref(), limits, &mut problems);
    if pages.is_empty() {
        return Err(PdfError::Malformed {
            detail: "no page could be read".to_owned(),
        });
    }

    let metadata = read_metadata(&objects, &trailer);
    let mut result: Vec<Page> = Vec::new();
    let mut text_left = limits.max_text_bytes;
    let mut text_hit = false;

    for (index, page) in pages.iter().enumerate() {
        let fonts = collect_fonts(&objects, page.resources.as_ref(), limits, &mut problems);
        let mut items: Vec<TextItem> = Vec::new();
        for num in &page.contents {
            if let Some(data) = stream_bytes(&objects, *num) {
                if !content::render(data, &fonts, &mut items, &mut problems, &mut text_left) {
                    text_hit = true;
                    break;
                }
            } else if objects
                .iter()
                .any(|object| object.num == *num && object.decode_failed)
            {
                problems.push(Problem::UndecodableStream);
            }
        }
        let (width, height) = page_size(&objects, page.media_box.as_ref());
        let text = layout::rows(&items).join("\n");
        result.push(Page {
            number: (index + 1) as u32,
            width,
            height,
            items,
            text,
        });
        if text_hit {
            break;
        }
    }

    if text_hit {
        problems.push(Problem::TextLimit);
    }
    if result.iter().all(|page| page.items.is_empty()) {
        problems.push(Problem::NoText);
    }

    Ok(Document {
        pages: result,
        metadata,
        problems: unique(problems),
    })
}

/// `[...new Set(problems)]`: the same complaint twice is the same complaint.
fn unique(problems: Vec<Problem>) -> Vec<Problem> {
    let mut out: Vec<Problem> = Vec::new();
    for problem in problems {
        if !out.contains(&problem) {
            out.push(problem);
        }
    }
    out
}

fn parse_objects(data: &[u8], limits: &Limits, budget: &mut Budget) -> Parsed {
    let mut objects: Vec<Object> = Vec::new();
    let mut from = 0_usize;
    let mut objects_capped = false;

    while let Some((num, _generation, body_start)) = find_object_header(data, from) {
        if objects.len() >= limits.max_objects {
            objects_capped = true;
            break;
        }
        from = body_start;
        let mut cursor = Cursor::new(data, body_start);
        let value = read_value(&mut cursor, 0, budget);

        // A stream is only ever a dictionary followed by the keyword; every other value —
        // the number an indirect `/Length` names, the array a `/Kids` points at — is kept
        // as it is, because a reference may name it.
        let mut stream = None;
        if matches!(value, Value::Dict(_)) {
            let mut probe = Cursor::new(data, cursor.pos);
            skip_whitespace(&mut probe);
            if probe.starts_with(b"stream") {
                let mut start = probe.pos + 6;
                if data.get(start) == Some(&b'\r') {
                    start += 1;
                }
                if data.get(start) == Some(&b'\n') {
                    start += 1;
                }
                let (declared, length_ref) = match value.dict_get("Length") {
                    Some(Value::Number(length)) if *length >= 0.0 => (
                        start
                            .checked_add(*length as usize)
                            .filter(|end| *end <= data.len()),
                        None,
                    ),
                    Some(Value::Ref(number, _)) => (None, Some(*number)),
                    _ => (None, None),
                };
                let endstream = find(data, b"endstream", start).unwrap_or(data.len());
                let end = declared.unwrap_or(endstream);
                stream = Some(StreamRange {
                    start,
                    end,
                    length_ref,
                });
            }
        }

        // Never scan for object headers inside a stream's bytes: compressed data is noise
        // and uncompressed content could spell `12 0 obj` and shadow a real object.
        if let Some(range) = &stream {
            from = from.max(range.end);
        }

        let order = (body_start, 0);
        if let Some(existing) = objects.iter_mut().find(|object| object.num == num) {
            // An incremental update appends a newer definition; the later one wins.
            if existing.order <= order {
                existing.value = value;
                existing.stream = stream;
                existing.decoded = None;
                existing.decode_failed = false;
                existing.order = order;
            }
            continue;
        }
        objects.push(Object {
            num,
            value,
            stream,
            decoded: None,
            decode_failed: false,
            order,
        });
    }

    Parsed {
        objects,
        objects_capped,
    }
}

/// Find the next `N G obj` header at or after `from`.
fn find_object_header(data: &[u8], from: usize) -> Option<(u32, u32, usize)> {
    let mut index = from;
    while index < data.len() {
        // The number, one to nine digits.
        let number_start = index;
        let mut cursor = index;
        let mut digits = 0;
        while cursor < data.len() && data[cursor].is_ascii_digit() && digits < 10 {
            cursor += 1;
            digits += 1;
        }
        if digits == 0 || digits == 10 {
            index += 1;
            continue;
        }
        let Ok(num) = latin1_to_string(&data[number_start..cursor]).parse::<u32>() else {
            index += 1;
            continue;
        };
        // Whitespace, then the generation, at most four digits.
        let mut generation_start = cursor;
        while generation_start < data.len() && crate::encoding::is_pdf_whitespace(data[generation_start]) {
            generation_start += 1;
        }
        if generation_start == cursor {
            index += 1;
            continue;
        }
        let mut generation_end = generation_start;
        let mut generation_digits = 0;
        while generation_end < data.len() && data[generation_end].is_ascii_digit() && generation_digits < 5 {
            generation_end += 1;
            generation_digits += 1;
        }
        if generation_digits == 0 || generation_digits == 5 {
            index += 1;
            continue;
        }
        let generation: u32 = latin1_to_string(&data[generation_start..generation_end])
            .parse()
            .unwrap_or(0);
        // Whitespace, then `obj`.
        let mut keyword = generation_end;
        while keyword < data.len() && crate::encoding::is_pdf_whitespace(data[keyword]) {
            keyword += 1;
        }
        if keyword == generation_end || !data[keyword..].starts_with(b"obj") {
            index += 1;
            continue;
        }
        let after = keyword + 3;
        // `\b` after the keyword: the next byte must not be a word character.
        if data.get(after).copied().is_some_and(is_word_byte) {
            index += 1;
            continue;
        }
        return Some((num, generation, after));
    }
    None
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Resolve every indirect `/Length` now that all headers are known.
fn resolve_length_refs(objects: &mut [Object], data: &[u8]) {
    for index in 0..objects.len() {
        let Some((start, length_ref)) = objects[index]
            .stream
            .as_ref()
            .map(|range| (range.start, range.length_ref))
        else {
            continue;
        };
        let Some(length_number) = length_ref else {
            continue;
        };
        let Some(length) = objects
            .iter()
            .find(|object| object.num == length_number)
            .and_then(|object| object.value.as_number())
        else {
            continue;
        };
        if length < 0.0 {
            continue;
        }
        if let Some(end) = start
            .checked_add(length as usize)
            .filter(|end| *end <= data.len())
            && let Some(range) = objects[index].stream.as_mut()
        {
            range.end = end;
        }
    }
}

/// Decode every stream once, remembering which ones refused, within one inflate budget.
fn decode_streams(
    objects: &mut [Object],
    data: &[u8],
    limits: &Limits,
    problems: &mut Vec<Problem>,
) -> Result<(), PdfError> {
    let mut inflate_left = limits.max_inflate_bytes;
    for index in 0..objects.len() {
        let Some((start, end)) = objects[index]
            .stream
            .as_ref()
            .map(|range| (range.start, range.end))
        else {
            continue;
        };
        let filters = filter_names(objects, &objects[index].value);
        if let Some(name) = filters.iter().find(|name| name.as_str() != "FlateDecode") {
            objects[index].decode_failed = true;
            problems.push(Problem::UnsupportedFilter(name.clone()));
            continue;
        }
        let slice = &data[start.min(data.len())..end.clamp(start, data.len())];
        if filters.is_empty() {
            objects[index].decoded = Some(slice.to_vec());
            continue;
        }
        match inflate(slice, inflate_left) {
            Ok(bytes) => {
                inflate_left = inflate_left.saturating_sub(bytes.len());
                objects[index].decoded = Some(bytes);
            }
            Err(InflateError::TooLarge) => {
                return Err(PdfError::LimitExceeded {
                    what: "inflated bytes",
                    limit: limits.max_inflate_bytes,
                });
            }
            Err(InflateError::Invalid) => objects[index].decode_failed = true,
        }
    }
    Ok(())
}

/// Open every `/ObjStm`, adding the objects it holds to the map.
///
/// The body is a table of `number offset` pairs at the start of the stream, and the
/// objects themselves begin at `/First`. A pair whose offset lands outside the stream is
/// reported and skipped; a table that ends early is reported and the pairs that were read
/// are used. Neither is a reason to lose the rest of the document.
fn expand_object_streams(
    objects: &mut Vec<Object>,
    limits: &Limits,
    budget: &mut Budget,
    problems: &mut Vec<Problem>,
) -> Result<(), PdfError> {
    let streams: Vec<(u32, usize)> = objects
        .iter()
        .filter(|object| object.value.dict_get("Type").and_then(Value::as_name) == Some("ObjStm"))
        .map(|object| (object.num, object.order.0))
        .collect();

    for (stream_num, stream_order) in streams {
        let number_at = |objects: &[Object]| {
            objects
                .iter()
                .find(|object| object.num == stream_num)
                .map(|object| object.value.clone())
        };
        let Some(dict) = number_at(objects) else {
            continue;
        };
        let count = dict
            .dict_get("N")
            .and_then(|value| resolve_number(objects, value));
        let first = dict
            .dict_get("First")
            .and_then(|value| resolve_number(objects, value));
        let (Some(count), Some(first)) = (count, first) else {
            problems.push(Problem::ObjectStream(stream_num));
            continue;
        };
        if count < 0.0 || first < 0.0 {
            problems.push(Problem::ObjectStream(stream_num));
            continue;
        }
        let count = count as usize;
        let first = first as usize;

        let Some(decoded) = objects
            .iter_mut()
            .find(|object| object.num == stream_num)
            .and_then(|object| object.decoded.take())
        else {
            problems.push(Problem::ObjectStream(stream_num));
            continue;
        };
        // A count that cannot fit in the stream is a lie about a stream we already hold;
        // the pairs that are really there are still worth reading.
        if count > limits.max_objects || count > decoded.len() {
            problems.push(Problem::ObjectStream(stream_num));
        }
        if first > decoded.len() {
            problems.push(Problem::ObjectStream(stream_num));
            continue;
        }

        let mut cursor = Cursor::new(&decoded, 0);
        let mut pairs: Vec<(u32, usize)> = Vec::new();
        for _ in 0..count.min(limits.max_objects) {
            skip_whitespace(&mut cursor);
            let Some(number) = read_number_token(&mut cursor) else {
                break;
            };
            skip_whitespace(&mut cursor);
            let Some(offset) = read_number_token(&mut cursor) else {
                break;
            };
            if number < 0.0 || offset < 0.0 {
                break;
            }
            pairs.push((number as u32, offset as usize));
        }
        if pairs.len() != count {
            problems.push(Problem::ObjectStream(stream_num));
        }

        for (index, (num, offset)) in pairs.into_iter().enumerate() {
            if num == stream_num {
                continue;
            }
            let Some(at) = first.checked_add(offset) else {
                continue;
            };
            if at >= decoded.len() {
                continue;
            }
            let mut value_cursor = Cursor::new(&decoded, at);
            let value = read_value(&mut value_cursor, 0, budget);
            if budget.exhausted() {
                return Err(PdfError::LimitExceeded {
                    what: "object values",
                    limit: limits.max_values,
                });
            }
            let order = (stream_order, index as u32 + 1);
            if let Some(existing) = objects.iter_mut().find(|object| object.num == num) {
                if existing.order <= order {
                    existing.value = value;
                    existing.stream = None;
                    existing.decoded = None;
                    existing.decode_failed = false;
                    existing.order = order;
                }
                continue;
            }
            if objects.len() >= limits.max_objects {
                return Err(PdfError::LimitExceeded {
                    what: "objects",
                    limit: limits.max_objects,
                });
            }
            objects.push(Object {
                num,
                value,
                stream: None,
                decoded: None,
                decode_failed: false,
                order,
            });
        }
    }
    Ok(())
}

fn resolve<'a>(objects: &'a [Object], value: &'a Value) -> Option<&'a Value> {
    let mut current = value;
    for _ in 0..32 {
        match current {
            Value::Ref(num, _) => {
                let target = objects.iter().find(|object| object.num == *num)?;
                current = &target.value;
            }
            other => return Some(other),
        }
    }
    None
}

fn resolve_number(objects: &[Object], value: &Value) -> Option<f64> {
    resolve(objects, value).and_then(Value::as_number)
}

fn filter_names(objects: &[Object], dict: &Value) -> Vec<String> {
    let Some(filter) = dict.dict_get("Filter").and_then(|value| resolve(objects, value)) else {
        return Vec::new();
    };
    match filter {
        Value::Name(name) => vec![name.clone()],
        Value::Array(items) => items
            .iter()
            .filter_map(|item| resolve(objects, item).and_then(Value::as_name).map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

fn stream_bytes(objects: &[Object], num: u32) -> Option<&[u8]> {
    objects
        .iter()
        .find(|object| object.num == num)
        .and_then(|object| object.decoded.as_deref())
}

/// One page's resources and content, before it is read.
struct PageRef {
    resources: Option<Value>,
    media_box: Option<Value>,
    contents: Vec<u32>,
}

fn collect_pages(
    objects: &[Object],
    root: Option<&Value>,
    limits: &Limits,
    problems: &mut Vec<Problem>,
) -> Vec<PageRef> {
    let mut sorted: Vec<&Object> = objects.iter().collect();
    sorted.sort_by_key(|object| object.num);

    // `/Root` from the trailer is the document's own answer; a scan for `/Type /Catalog`
    // is the fallback for a file whose xref is broken.
    let catalog = root
        .and_then(|value| resolve(objects, value))
        .filter(|value| value.dict_get("Type").and_then(Value::as_name) == Some("Catalog"))
        .or_else(|| {
            sorted
                .iter()
                .find(|object| object.value.dict_get("Type").and_then(Value::as_name) == Some("Catalog"))
                .map(|object| &object.value)
        });

    let mut walker = PageWalker {
        objects,
        limits,
        pages: Vec::new(),
        depth_hit: false,
        page_hit: false,
    };
    if let Some(catalog) = catalog {
        walker.visit(catalog.dict_get("Pages"), 0, None, None);
    }

    if walker.pages.is_empty() {
        // No usable page tree: every object that calls itself a page is the best answer a
        // damaged or hand-built file offers, and saying so is part of the answer.
        for object in &sorted {
            if object.value.dict_get("Type").and_then(Value::as_name) != Some("Page") {
                continue;
            }
            if walker.pages.len() >= limits.max_pages {
                walker.page_hit = true;
                break;
            }
            walker.pages.push(PageRef {
                resources: object.value.dict_get("Resources").cloned(),
                media_box: object.value.dict_get("MediaBox").cloned(),
                contents: content_objects(objects, &object.value),
            });
        }
        if !walker.pages.is_empty() {
            problems.push(Problem::NoPageTree);
        }
    }

    if walker.depth_hit {
        problems.push(Problem::PageDepth);
    }
    if walker.page_hit {
        problems.push(Problem::PageLimit);
    }
    walker.pages
}

struct PageWalker<'a> {
    objects: &'a [Object],
    limits: &'a Limits,
    pages: Vec<PageRef>,
    depth_hit: bool,
    page_hit: bool,
}

impl PageWalker<'_> {
    fn visit(
        &mut self,
        value: Option<&Value>,
        depth: usize,
        inherited_resources: Option<&Value>,
        inherited_box: Option<&Value>,
    ) {
        let Some(value) = value else {
            return;
        };
        if depth > self.limits.max_page_depth {
            self.depth_hit = true;
            return;
        }
        // The dictionary is copied so the walk can recurse while it is borrowed: a page
        // dictionary is small, and this is the one place where cloning makes the lifetimes
        // readable instead of tangle-prone.
        let Some(resolved) = resolve(self.objects, value).cloned() else {
            return;
        };
        if resolved.as_dict().is_none() {
            return;
        }
        let resources = resolved.dict_get("Resources").or(inherited_resources).cloned();
        let media_box = resolved.dict_get("MediaBox").or(inherited_box).cloned();

        if resolved.dict_get("Type").and_then(Value::as_name) == Some("Page") {
            if self.pages.len() >= self.limits.max_pages {
                self.page_hit = true;
                return;
            }
            self.pages.push(PageRef {
                resources,
                media_box,
                contents: content_objects(self.objects, &resolved),
            });
            return;
        }

        if let Some(Value::Array(kids)) = resolved
            .dict_get("Kids")
            .and_then(|value| resolve(self.objects, value))
            .cloned()
        {
            for kid in &kids {
                self.visit(Some(kid), depth + 1, resources.as_ref(), media_box.as_ref());
            }
        }
    }
}

fn content_objects(objects: &[Object], dict: &Value) -> Vec<u32> {
    // Resolve first: `/Contents` is usually one reference to a stream, but it may be one
    // reference to an ARRAY of streams. When it is not an array, the value to read is the
    // unresolved reference itself — resolving it and looking for a reference again finds a
    // dictionary and silently produces no content at all.
    let raw = dict.dict_get("Contents");
    let resolved = raw.and_then(|value| resolve(objects, value));
    let refs: Vec<&Value> = match resolved {
        Some(Value::Array(items)) => items.iter().collect(),
        _ => raw.into_iter().collect(),
    };
    refs.into_iter()
        .filter_map(|value| match value {
            Value::Ref(num, _) => Some(*num),
            _ => None,
        })
        .filter(|num| objects.iter().any(|object| object.num == *num))
        .collect()
}

fn collect_fonts(
    objects: &[Object],
    resources: Option<&Value>,
    limits: &Limits,
    problems: &mut Vec<Problem>,
) -> BTreeMap<String, FontDecoder> {
    let mut fonts = BTreeMap::new();
    let Some(resources) = resources.and_then(|value| resolve(objects, value)) else {
        return fonts;
    };
    let Some(font_resources) = resources
        .dict_get("Font")
        .and_then(|value| resolve(objects, value))
    else {
        return fonts;
    };
    let Some(entries) = font_resources.as_dict() else {
        return fonts;
    };
    for (name, value) in entries {
        let font_object = resolve(objects, value);
        let decoder = build_font_decoder(objects, font_object, limits, problems, name);
        fonts.insert(name.clone(), decoder);
    }
    fonts
}

/// How to turn a font's bytes into text.
pub(crate) enum FontDecoder {
    /// A character map, with the width of a character code in bytes.
    CMap(BTreeMap<u32, String>, usize),
    /// One byte per code, read through a base encoding and a `/Differences` override.
    SingleByte {
        base: BaseEncoding,
        differences: BTreeMap<u8, String>,
    },
    /// Nothing can be read from this font, and the reason was already reported.
    Silent,
}

impl FontDecoder {
    pub(crate) fn decode(&self, bytes: &[u8]) -> String {
        match self {
            Self::CMap(map, step) => {
                let mut text = String::new();
                let mut index = 0;
                while index + step <= bytes.len() {
                    let code = if *step == 2 {
                        (u32::from(bytes[index]) << 8) | u32::from(bytes[index + 1])
                    } else {
                        u32::from(bytes[index])
                    };
                    if let Some(mapped) = map.get(&code) {
                        text.push_str(mapped);
                    }
                    index += step;
                }
                text
            }
            Self::SingleByte { base, differences } => {
                let mut text = String::with_capacity(bytes.len());
                for byte in bytes {
                    if let Some(mapped) = differences.get(byte) {
                        text.push_str(mapped);
                    } else if let Some(character) = base.decode(*byte) {
                        text.push(character);
                    }
                }
                text
            }
            Self::Silent => String::new(),
        }
    }
}

fn build_font_decoder(
    objects: &[Object],
    font_dict: Option<&Value>,
    limits: &Limits,
    problems: &mut Vec<Problem>,
    font_label: &str,
) -> FontDecoder {
    let two_byte = font_dict
        .and_then(|dict| dict.dict_get("Subtype"))
        .and_then(|value| resolve(objects, value))
        == Some(&Value::Name("Type0".to_owned()));

    if let Some(Value::Ref(num, _)) = font_dict.and_then(|dict| dict.dict_get("ToUnicode"))
        && let Some(cmap) = stream_bytes(objects, *num)
        && cmap.len() <= limits.max_text_bytes
    {
        let map = parse_to_unicode(&latin1_to_string(cmap));
        if !map.is_empty() {
            return FontDecoder::CMap(map, if two_byte { 2 } else { 1 });
        }
    }

    if two_byte {
        // A two-byte font with no character map holds glyph ids, and a glyph id is not a
        // character. Saying so is the only honest answer.
        problems.push(Problem::MissingToUnicode(font_label.to_owned()));
        return FontDecoder::Silent;
    }

    let (base, differences) = single_byte_encoding(objects, font_dict);
    FontDecoder::SingleByte { base, differences }
}

/// A one-byte font's base encoding and its `/Differences` override.
///
/// WinAnsi is the default even where the specification would name the font's built-in
/// encoding: every generator the suite reads writes WinAnsi bytes when it declares nothing,
/// and a Standard default would turn `ç` into a box in the common case.
fn single_byte_encoding(
    objects: &[Object],
    font_dict: Option<&Value>,
) -> (BaseEncoding, BTreeMap<u8, String>) {
    let encoding = font_dict
        .and_then(|dict| dict.dict_get("Encoding"))
        .and_then(|value| resolve(objects, value));
    match encoding {
        Some(Value::Name(name)) => (
            BaseEncoding::from_name(name).unwrap_or(BaseEncoding::WinAnsi),
            BTreeMap::new(),
        ),
        Some(dict @ Value::Dict(_)) => {
            let base = dict
                .dict_get("BaseEncoding")
                .and_then(|value| resolve(objects, value))
                .and_then(Value::as_name)
                .and_then(BaseEncoding::from_name)
                .unwrap_or(BaseEncoding::WinAnsi);
            let differences = dict
                .dict_get("Differences")
                .and_then(|value| resolve(objects, value))
                .and_then(Value::as_array)
                .map(|array| parse_differences(objects, array))
                .unwrap_or_default();
            (base, differences)
        }
        _ => (BaseEncoding::WinAnsi, BTreeMap::new()),
    }
}

/// A `/Differences` array: a code, then one glyph name per code from there on.
fn parse_differences(objects: &[Object], array: &[Value]) -> BTreeMap<u8, String> {
    let mut differences = BTreeMap::new();
    let mut code: i64 = 0;
    // A Differences array is a handful of names; the cap is for a malformed one.
    for item in array.iter().take(1_000) {
        match resolve(objects, item) {
            Some(Value::Number(number)) => code = *number as i64,
            Some(Value::Name(name)) => {
                if (0..=255).contains(&code) {
                    // A code the array defines is no longer the base encoding's character,
                    // even when the glyph name is one this reader does not know: an empty
                    // mapping is the honest answer, not a silent fallback.
                    let text = glyph_name_to_text(name).unwrap_or_default();
                    differences.insert(code as u8, text);
                }
                code += 1;
            }
            _ => {}
        }
    }
    differences
}

fn page_size(objects: &[Object], media_box: Option<&Value>) -> (f32, f32) {
    let Some(array) = media_box
        .and_then(|value| resolve(objects, value))
        .and_then(Value::as_array)
    else {
        return (DEFAULT_WIDTH, DEFAULT_HEIGHT);
    };
    let numbers: Vec<f64> = array
        .iter()
        .filter_map(|value| resolve(objects, value).and_then(Value::as_number))
        .collect();
    if numbers.len() < 4 {
        return (DEFAULT_WIDTH, DEFAULT_HEIGHT);
    }
    let width = (numbers[2] - numbers[0]).abs();
    let height = (numbers[3] - numbers[1]).abs();
    if width.is_finite() && height.is_finite() && width >= 1.0 && height >= 1.0 {
        (width as f32, height as f32)
    } else {
        (DEFAULT_WIDTH, DEFAULT_HEIGHT)
    }
}

fn read_metadata(objects: &[Object], trailer: &Trailer) -> Metadata {
    if let Some(info) = trailer.info.as_ref().and_then(|value| resolve(objects, value)) {
        let metadata = Metadata {
            title: text_field(objects, info, "Title"),
            author: text_field(objects, info, "Author"),
            producer: text_field(objects, info, "Producer"),
        };
        if metadata.title.is_some() || metadata.author.is_some() || metadata.producer.is_some() {
            return metadata;
        }
    }
    // A file whose trailer was lost often still has an object that looks like the info
    // dictionary; using it is better than reporting no metadata at all.
    for object in objects {
        if object.value.dict_get("Producer").is_some() || object.value.dict_get("Title").is_some() {
            return Metadata {
                title: text_field(objects, &object.value, "Title"),
                author: text_field(objects, &object.value, "Author"),
                producer: text_field(objects, &object.value, "Producer"),
            };
        }
    }
    Metadata::default()
}

fn text_field(objects: &[Object], dict: &Value, key: &str) -> Option<String> {
    match resolve(objects, dict.dict_get(key)?)? {
        Value::Str(bytes) => Some(decode_text_string(bytes)),
        _ => None,
    }
}

/// Read the document's trailer keys, following a `/Prev` chain.
///
/// The first keys seen win: the chain runs from the newest section to the oldest, so the
/// newest `/Root`, `/Info` and `/Encrypt` are the ones the document means. Offsets are
/// attacker-controlled, so each is clamped to the file, a chain longer than
/// [`MAX_XREF_SECTIONS`] ends it, and a repeat ends it too.
fn read_trailer(data: &[u8]) -> Trailer {
    let mut trailer = Trailer::default();
    let mut visited: Vec<usize> = Vec::new();
    let mut next = startxref_offset(data);

    while let Some(offset) = next {
        if offset >= data.len() || visited.contains(&offset) || visited.len() >= MAX_XREF_SECTIONS {
            break;
        }
        visited.push(offset);
        let mut cursor = Cursor::new(data, offset);
        skip_whitespace(&mut cursor);
        let at = cursor.pos;

        let dict = if data[at..].starts_with(b"xref") {
            // A classic table: the trailer follows it.
            let Some(trailer_at) = find(data, b"trailer", at) else {
                break;
            };
            let mut cursor = Cursor::new(data, trailer_at + 7);
            read_value(&mut cursor, 0, &mut Budget::new(10_000))
        } else if data[at..].starts_with(b"trailer") {
            let mut cursor = Cursor::new(data, at + 7);
            read_value(&mut cursor, 0, &mut Budget::new(10_000))
        } else {
            // A cross-reference stream: `startxref` names its object header, so the body
            // starts after `N G obj`. The window keeps a bad offset from wandering off.
            let body_start = find_object_header(data, at)
                .map(|(_, _, body)| body)
                .filter(|body| *body >= at && *body <= at + 32)
                .unwrap_or(at);
            let mut cursor = Cursor::new(data, body_start);
            let value = read_value(&mut cursor, 0, &mut Budget::new(10_000));
            if value.dict_get("Type").and_then(Value::as_name) == Some("XRef") {
                value
            } else {
                // `startxref` pointing at neither a table nor a stream: a damaged file
                // often still has a `trailer` keyword somewhere after it.
                let Some(trailer_at) = find(data, b"trailer", offset) else {
                    break;
                };
                let mut cursor = Cursor::new(data, trailer_at + 7);
                read_value(&mut cursor, 0, &mut Budget::new(10_000))
            }
        };

        if !matches!(dict, Value::Dict(_)) {
            break;
        }
        take_keys(&mut trailer, &dict);
        next = dict
            .dict_get("Prev")
            .and_then(Value::as_number)
            .filter(|number| *number >= 0.0)
            .map(|number| number as usize);
    }

    if trailer.root.is_none()
        && trailer.info.is_none()
        && !trailer.encrypt
        && let Some(at) = data.windows(7).rposition(|window| window == b"trailer")
    {
        let mut cursor = Cursor::new(data, at + 7);
        let value = read_value(&mut cursor, 0, &mut Budget::new(10_000));
        take_keys(&mut trailer, &value);
    }
    trailer
}

fn take_keys(trailer: &mut Trailer, dict: &Value) {
    if trailer.root.is_none() {
        trailer.root = dict.dict_get("Root").cloned();
    }
    if trailer.info.is_none() {
        trailer.info = dict.dict_get("Info").cloned();
    }
    if dict.dict_get("Encrypt").is_some() {
        trailer.encrypt = true;
    }
}

/// The offset `startxref` names, from the end of the file.
fn startxref_offset(data: &[u8]) -> Option<usize> {
    let from = data.len().saturating_sub(2048);
    let at = data[from..]
        .windows(9)
        .rposition(|window| window == b"startxref")?
        + from;
    let mut cursor = Cursor::new(data, at + 9);
    skip_whitespace(&mut cursor);
    let offset = read_number_token(&mut cursor)?;
    if offset < 0.0 || offset.is_nan() {
        return None;
    }
    Some(offset as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_indirect_object_is_resolved_once() {
        let objects = vec![Object {
            num: 1,
            value: Value::Dict(vec![("Type".to_owned(), Value::Name("Page".to_owned()))]),
            stream: None,
            decoded: None,
            decode_failed: false,
            order: (0, 0),
        }];
        let reference = Value::Ref(1, 0);
        let resolved = resolve(&objects, &reference).unwrap();
        assert_eq!(resolved.dict_get("Type").and_then(Value::as_name), Some("Page"));
    }

    #[test]
    fn a_reference_that_names_nothing_resolves_to_nothing() {
        let objects: Vec<Object> = Vec::new();
        assert!(resolve(&objects, &Value::Ref(9, 0)).is_none());
    }

    #[test]
    fn a_startxref_offset_is_read_from_the_end_of_the_file() {
        let data = b"%PDF-1.7\nstartxref\n1234\n%%EOF\n";
        assert_eq!(startxref_offset(data), Some(1234));
        assert_eq!(startxref_offset(b"%PDF-1.7\n%%EOF\n"), None);
    }
}
