//! The document graph: objects, streams, the page tree, fonts and metadata.
//!
//! This is the half of the reader that knows what a PDF *means*: `N 0 obj … endobj` is an
//! object, `/Type /Page` is a page, `/ToUnicode` turns codes into characters. It is
//! deliberately xref-free — the reference implementation scanned for object headers, and
//! doing so is what lets a file with a broken xref still be read — and every scan is
//! bounded by [`Limits`].

use std::collections::BTreeMap;

use crate::cmap::parse_to_unicode;
use crate::content;
use crate::encoding::{decode_cp1252, decode_text_string, latin1_to_string};
use crate::filter::{InflateError, inflate};
use crate::layout;
use crate::object::{Budget, Cursor, Value, find, read_value, skip_whitespace};
use crate::{Document, Limits, Metadata, Page, PdfError, Problem, TextItem};

/// A4's width in points, used when a page does not say how big it is.
const DEFAULT_WIDTH: f32 = 595.0;

/// A4's height in points.
const DEFAULT_HEIGHT: f32 = 842.0;

/// One object of the file.
struct Object {
    num: u32,
    dict: Value,
    /// The byte range of the stream body, between `stream` and `endstream`.
    stream: Option<(usize, usize)>,
    decoded: Option<Vec<u8>>,
    decode_failed: bool,
}

/// What parsing the object headers produced, and whether a cap stopped it.
struct Parsed {
    objects: Vec<Object>,
    objects_capped: bool,
    values_capped: bool,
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
    // A raw substring is what the reference did, and it is conservative in the right
    // direction: a document whose text happens to contain `/Encrypt` is refused, which
    // costs one false negative and never opens a locked file.
    if find(bytes, b"/Encrypt", 0).is_some() {
        return Err(PdfError::Encrypted);
    }

    let mut problems: Vec<Problem> = Vec::new();
    if find(bytes, b"/ObjStm", 0).is_some() {
        problems.push(Problem::ObjectStreams);
    }

    let parsed = parse_objects(bytes, limits);
    if parsed.objects_capped {
        return Err(PdfError::LimitExceeded {
            what: "objects",
            limit: limits.max_objects,
        });
    }
    if parsed.values_capped {
        return Err(PdfError::LimitExceeded {
            what: "object values",
            limit: limits.max_values,
        });
    }
    if parsed.objects.is_empty() {
        return Err(PdfError::Malformed {
            detail: "no readable objects".to_owned(),
        });
    }
    let mut objects = parsed.objects;
    decode_streams(&mut objects, bytes, limits, &mut problems)?;

    let pages = collect_pages(&objects, limits, &mut problems);
    if pages.is_empty() {
        return Err(PdfError::Malformed {
            detail: "no page could be read".to_owned(),
        });
    }

    let metadata = read_metadata(&objects, bytes);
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

fn parse_objects(data: &[u8], limits: &Limits) -> Parsed {
    let mut objects: Vec<Object> = Vec::new();
    let mut budget = Budget::new(limits.max_values);
    let mut from = 0_usize;
    let mut objects_capped = false;

    while let Some((num, _generation, body_start)) = find_object_header(data, from) {
        if objects.len() >= limits.max_objects {
            objects_capped = true;
            break;
        }
        from = body_start;
        if objects.iter().any(|object| object.num == num) {
            continue;
        }
        let mut cursor = Cursor::new(data, body_start);
        let value = read_value(&mut cursor, 0, &mut budget);
        if !matches!(value, Value::Dict(_)) {
            continue;
        }

        let mut stream = None;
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
            let declared = value
                .dict_get("Length")
                .and_then(Value::as_number)
                .filter(|length| *length >= 0.0)
                .map(|length| start.saturating_add(length as usize));
            let endstream_at = find(data, b"endstream", start).unwrap_or(data.len());
            let end = match declared {
                Some(candidate) if candidate > start && candidate <= endstream_at => candidate,
                _ => endstream_at,
            };
            stream = Some((start, end));
        }
        objects.push(Object {
            num,
            dict: value,
            stream,
            decoded: None,
            decode_failed: false,
        });
    }

    Parsed {
        objects,
        objects_capped,
        values_capped: budget.exhausted(),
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

/// Decode every stream once, remembering which ones refused, within one inflate budget.
fn decode_streams(
    objects: &mut [Object],
    data: &[u8],
    limits: &Limits,
    problems: &mut Vec<Problem>,
) -> Result<(), PdfError> {
    let mut inflate_left = limits.max_inflate_bytes;
    for index in 0..objects.len() {
        let Some((start, end)) = objects[index].stream else {
            continue;
        };
        let filters = filter_names(objects, &objects[index].dict);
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

fn resolve<'a>(objects: &'a [Object], value: &'a Value) -> Option<&'a Value> {
    let mut current = value;
    for _ in 0..32 {
        match current {
            Value::Ref(num, _) => {
                let target = objects.iter().find(|object| object.num == *num)?;
                current = &target.dict;
            }
            other => return Some(other),
        }
    }
    None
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

fn collect_pages(objects: &[Object], limits: &Limits, problems: &mut Vec<Problem>) -> Vec<PageRef> {
    let mut sorted: Vec<&Object> = objects.iter().collect();
    sorted.sort_by_key(|object| object.num);
    let catalog = sorted
        .iter()
        .find(|object| object.dict.dict_get("Type").and_then(Value::as_name) == Some("Catalog"));

    let mut walker = PageWalker {
        objects,
        limits,
        pages: Vec::new(),
        depth_hit: false,
        page_hit: false,
    };
    if let Some(catalog) = catalog {
        walker.visit(catalog.dict.dict_get("Pages"), 0, None, None);
    }

    if walker.pages.is_empty() {
        // No usable page tree: every object that calls itself a page is the best answer a
        // damaged or hand-built file offers, and saying so is part of the answer.
        for object in &sorted {
            if object.dict.dict_get("Type").and_then(Value::as_name) != Some("Page") {
                continue;
            }
            if walker.pages.len() >= limits.max_pages {
                walker.page_hit = true;
                break;
            }
            walker.pages.push(PageRef {
                resources: object.dict.dict_get("Resources").cloned(),
                media_box: object.dict.dict_get("MediaBox").cloned(),
                contents: content_objects(objects, &object.dict),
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
    /// One byte per character.
    Cp1252,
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
            Self::Cp1252 => decode_cp1252(bytes),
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

    FontDecoder::Cp1252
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

fn read_metadata(objects: &[Object], data: &[u8]) -> Metadata {
    let trailer = last_trailer(data);
    let info = trailer
        .as_ref()
        .and_then(|dict| dict.dict_get("Info"))
        .and_then(|value| resolve(objects, value));
    if let Some(info) = info {
        return Metadata {
            title: text_field(objects, info, "Title"),
            author: text_field(objects, info, "Author"),
            producer: text_field(objects, info, "Producer"),
        };
    }
    // A file whose trailer was lost often still has an object that looks like the info
    // dictionary; using it is better than reporting no metadata at all.
    for object in objects {
        if object.dict.dict_get("Producer").is_some() || object.dict.dict_get("Title").is_some() {
            return Metadata {
                title: text_field(objects, &object.dict, "Title"),
                author: text_field(objects, &object.dict, "Author"),
                producer: text_field(objects, &object.dict, "Producer"),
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

/// The last `trailer` dictionary in the file, parsed with a small fixed budget.
fn last_trailer(data: &[u8]) -> Option<Value> {
    let at = data.windows(7).rposition(|window| window == b"trailer")?;
    let mut cursor = Cursor::new(data, at + 7);
    let value = read_value(&mut cursor, 0, &mut Budget::new(1_000));
    matches!(value, Value::Dict(_)).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_indirect_object_is_resolved_once() {
        let objects = vec![Object {
            num: 1,
            dict: Value::Dict(vec![("Type".to_owned(), Value::Name("Page".to_owned()))]),
            stream: None,
            decoded: None,
            decode_failed: false,
        }];
        let reference = Value::Ref(1, 0);
        let resolved = resolve(&objects, &reference).unwrap();
        assert_eq!(resolved.dict_get("Type").and_then(Value::as_name), Some("Page"));
    }

    #[test]
    fn a_reference_chain_that_never_ends_resolves_to_nothing() {
        let objects: Vec<Object> = Vec::new();
        assert!(resolve(&objects, &Value::Ref(9, 0)).is_none());
    }
}
