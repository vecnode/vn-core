//! The PDF writer: a laid-out document becomes bytes.
//!
//! A linear PDF — one object table, one content stream per page, one xref, one trailer. No
//! incremental update, no object streams, no encryption. Everything the writer needs is in
//! the [`Layout`] value: the runs, the hairlines, the fills, the pictures, the link
//! rectangles and the page each heading starts on.
//!
//! Coordinates arrive top-down, because that is how a page is laid out, and are flipped
//! once, here.

use std::collections::BTreeMap;

use crate::layout::{Face, Frame, Layout, Link, Page, Rect};

use crate::font::{Faces, Font};

/// An object id, 1-based, as PDF numbers them.
type Id = u32;

/// One object: a dictionary, and the stream bytes when it has any.
struct Object {
    dict: String,
    stream: Option<Vec<u8>>,
}

/// The object table.
struct Pdf {
    objects: Vec<Option<Object>>,
}

impl Pdf {
    fn new() -> Self {
        Self { objects: Vec::new() }
    }

    fn reserve(&mut self) -> Id {
        self.objects.push(Some(Object {
            dict: "null".to_owned(),
            stream: None,
        }));
        self.objects.len() as Id
    }

    fn put(&mut self, id: Id, dict: String, stream: Option<Vec<u8>>) {
        if let Some(slot) = self.objects.get_mut(id as usize - 1) {
            *slot = Some(Object { dict, stream });
        }
    }

    fn add(&mut self, dict: String, stream: Option<Vec<u8>>) -> Id {
        let id = self.reserve();
        self.put(id, dict, stream);
        id
    }

    /// The file: header, objects, xref, trailer.
    fn save(&self, root: Id, info: Option<Id>) -> Vec<u8> {
        let mut out = Vec::with_capacity(64 * 1024);
        // The four bytes above 127 in the comment are the marker every reader uses to
        // decide the file is binary and must not be line-ending translated.
        out.extend_from_slice(b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n");
        let mut offsets = Vec::with_capacity(self.objects.len());
        for (index, object) in self.objects.iter().enumerate() {
            let id = index as Id + 1;
            offsets.push(out.len() as u64);
            let Some(object) = object else { continue };
            out.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
            out.extend_from_slice(object.dict.as_bytes());
            if let Some(stream) = &object.stream {
                out.extend_from_slice(b"\nstream\n");
                out.extend_from_slice(stream);
                out.extend_from_slice(b"\nendstream");
            }
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len() as u64;
        out.extend_from_slice(format!("xref\n0 {}\n", self.objects.len() + 1).as_bytes());
        out.extend_from_slice(b"0000000000 65535 f \n");
        for offset in &offsets {
            // An xref entry is exactly twenty bytes, so the offsets stay addressable by
            // every reader, including the ones that seek by fixed width.
            out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!("trailer\n<< /Size {} /Root {root} 0 R", self.objects.len() + 1).as_bytes(),
        );
        if let Some(info) = info {
            out.extend_from_slice(format!(" /Info {info} 0 R").as_bytes());
        }
        out.extend_from_slice(format!(" >>\nstartxref\n{xref}\n%%EOF\n").as_bytes());
        out
    }
}

/// A number as PDF wants it: three decimals at most, no exponent, no negative zero.
fn number(value: f32) -> String {
    let value = if value.is_finite() { value } else { 0.0 };
    let text = format!("{value:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() || text == "-0" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

/// A text string in the two forms PDF has: literal ASCII, or UTF-16BE with a byte-order
/// mark. Accented titles take the second form; everything else takes the first.
fn text(value: &str) -> String {
    if value.chars().all(|c| c.is_ascii() && !c.is_control()) {
        let mut out = String::from("(");
        for character in value.chars() {
            if matches!(character, '(' | ')' | '\\') {
                out.push('\\');
            }
            out.push(character);
        }
        out.push(')');
        out
    } else {
        let mut out = String::from("<FEFF");
        for unit in value.encode_utf16() {
            out.push_str(&format!("{unit:04X}"));
        }
        out.push('>');
        out
    }
}

/// A bitmap the writer can embed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// RGB, three bytes a pixel, row by row.
    pub rgb: Vec<u8>,
}

impl Image {
    /// The size the model lays the picture out at: its own pixels.
    #[must_use]
    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}

/// What the document says about itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Metadata {
    /// The title.
    pub title: String,
    /// The author.
    pub author: String,
}

/// Compress a stream with zlib, which is what `/FlateDecode` reads.
fn deflate(data: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec_zlib(data, 6)
}

/// Write the document.
pub fn render(
    layout: &Layout,
    frame: &Frame,
    fonts: &Faces,
    images: &BTreeMap<String, Image>,
    metadata: &Metadata,
) -> Vec<u8> {
    // Every glyph the document draws, per face, so the ToUnicode map covers exactly what
    // is on the page and nothing else.
    let mut used: [BTreeMap<u16, char>; 3] = std::array::from_fn(|_| BTreeMap::new());
    for page in &layout.pages {
        for run in &page.runs {
            let face = run.face;
            let font = fonts.get(face);
            for (character, glyph) in run.text.chars().zip(font.glyphs(&run.text)) {
                used[face as usize % 3].entry(glyph).or_insert(character);
            }
        }
    }

    let mut pdf = Pdf::new();
    let mut font_ids: [Option<Id>; 3] = [None; 3];
    for (index, glyphs) in used.iter().enumerate() {
        if glyphs.is_empty() {
            continue;
        }
        if let Some(face) = face_of(index) {
            font_ids[index] = Some(embed(&mut pdf, fonts.get(face), glyphs));
        }
    }
    let mut image_ids: BTreeMap<&str, Id> = BTreeMap::new();
    for page in &layout.pages {
        for picture in &page.pictures {
            if image_ids.contains_key(picture.src.as_str()) {
                continue;
            }
            if let Some(image) = images.get(&picture.src) {
                let id = embed_image(&mut pdf, image);
                image_ids.insert(picture.src.as_str(), id);
            }
        }
    }

    let pages_id = pdf.reserve();
    let mut kids = Vec::new();
    for (index, page) in layout.pages.iter().enumerate() {
        let content = content(page, frame, &image_ids, fonts);
        let stream = deflate(content.as_bytes());
        let content_id = pdf.add(
            format!("<< /Length {} /Filter /FlateDecode >>", stream.len()),
            Some(stream),
        );
        let mut fonts = String::new();
        for (slot, id) in font_ids.iter().enumerate() {
            if let Some(id) = id {
                fonts.push_str(&format!("/F{slot} {id} 0 R "));
            }
        }
        let mut xobjects = String::new();
        for (slot, id) in image_ids.values().enumerate() {
            xobjects.push_str(&format!("/Im{slot} {id} 0 R "));
        }
        let mut annots = String::new();
        for link in &page.links {
            if let Some(id) = annotation(&mut pdf, link, frame) {
                annots.push_str(&format!("{id} 0 R "));
            }
        }
        let annots = if annots.is_empty() {
            String::new()
        } else {
            format!(" /Annots [{annots}]")
        };
        let page_id = pdf.add(
            format!(
                "<< /Type /Page /Parent {pages_id} 0 R /MediaBox [0 0 {} {}] \
                 /Resources << /Font << {fonts}>> /XObject << {xobjects}>> >> \
                 /Contents {content_id} 0 R{annots} >>",
                number(frame.width),
                number(frame.height),
            ),
            None,
        );
        let _ = index;
        kids.push(page_id);
    }
    let kids_refs: String = kids.iter().map(|id| format!("{id} 0 R ")).collect::<String>();
    pdf.put(
        pages_id,
        format!(
            "<< /Type /Pages /Kids [{kids_refs}] /Count {} >>",
            layout.pages.len()
        ),
        None,
    );

    let outline = outline(&mut pdf, layout, &kids);
    let info = pdf.add(
        format!(
            "<< /Title {} /Author {} /Creator (vn-personal) /Producer (vn-personal) >>",
            text(&metadata.title),
            text(&metadata.author),
        ),
        None,
    );
    let catalog = match outline {
        Some(outline) => format!("<< /Type /Catalog /Pages {pages_id} 0 R /Outlines {outline} 0 R >>"),
        None => format!("<< /Type /Catalog /Pages {pages_id} 0 R >>"),
    };
    let catalog = pdf.add(catalog, None);
    pdf.save(catalog, Some(info))
}

/// The face behind a slot.
fn face_of(slot: usize) -> Option<Face> {
    match slot {
        0 => Some(Face::Regular),
        1 => Some(Face::Semibold),
        2 => Some(Face::Mono),
        _ => None,
    }
}

/// The operators of one page.
///
/// Ordered by what paints over what: the fills first, then the pictures, then the
/// hairlines, and the text last. A background drawn after its words covers them.
fn content(page: &Page, frame: &Frame, images: &BTreeMap<&str, Id>, fonts: &Faces) -> String {
    let height = frame.height;
    let mut out = String::with_capacity(4 * 1024);
    for fill in &page.fills {
        out.push_str(&format!(
            "{} {} {} rg\n{} {} {} {} re\nf\n",
            number(fill.colour.red),
            number(fill.colour.green),
            number(fill.colour.blue),
            number(fill.rect.x),
            number(height - fill.rect.y - fill.rect.height),
            number(fill.rect.width),
            number(fill.rect.height),
        ));
    }
    for picture in &page.pictures {
        if !images.contains_key(picture.src.as_str()) {
            continue;
        }
        let slot = images.keys().position(|key| key == &picture.src).unwrap_or(0);
        out.push_str(&format!(
            "q\n{} 0 0 {} {} {} cm\n/Im{slot} Do\nQ\n",
            number(picture.rect.width),
            number(picture.rect.height),
            number(picture.rect.x),
            number(height - picture.rect.y - picture.rect.height),
        ));
    }
    for rule in &page.rules {
        out.push_str(&format!(
            "{} {} {} RG\n{} w\n{} {} m {} {} l\nS\n",
            number(rule.colour.red),
            number(rule.colour.green),
            number(rule.colour.blue),
            number(rule.thickness),
            number(rule.from),
            number(height - rule.y),
            number(rule.to),
            number(height - rule.y),
        ));
    }
    for run in &page.runs {
        let font = match run.face {
            Face::Regular => "F0",
            Face::Semibold => "F1",
            Face::Mono => "F2",
        };
        let ids = fonts.get(run.face).glyphs(&run.text);
        let mut glyphs = String::with_capacity(ids.len() * 4);
        for id in ids {
            glyphs.push_str(&format!("{id:04X}"));
        }
        if glyphs.is_empty() {
            continue;
        }
        out.push_str(&format!(
            "BT\n/{font} {} Tf\n{} {} {} rg\n1 0 0 1 {} {} Tm\n<{}> Tj\nET\n",
            number(run.size),
            number(run.colour.red),
            number(run.colour.green),
            number(run.colour.blue),
            number(run.x),
            number(height - run.y),
            glyphs,
        ));
    }
    out
}

/// One link, as an annotation, when the address is one a reader can open.
fn annotation(pdf: &mut Pdf, link: &Link, frame: &Frame) -> Option<Id> {
    let address = clickable(&link.url)?;
    let rect = Rect {
        x: link.rect.x,
        y: frame.height - link.rect.y - link.rect.height,
        width: link.rect.width,
        height: link.rect.height,
    };
    Some(pdf.add(
        format!(
            "<< /Type /Annot /Subtype /Link /Rect [{} {} {} {}] /Border [0 0 0] \
             /A << /S /URI /URI {} >> >>",
            number(rect.x),
            number(rect.y),
            number(rect.x + rect.width),
            number(rect.y + rect.height),
            text(&address),
        ),
        None,
    ))
}

/// The address a clickable link should open, when the destination can open one.
///
/// An absolute `http`, `https` or `mailto` address is taken as it is; a bare address such
/// as `l.pintoarandas@arts.ac.uk` — which is how a CV writes an email — becomes `mailto:`,
/// because that is what a reader means by clicking it. A relative page has no address to
/// open and stays plain text: a link the reader cannot follow is worse than no link.
fn clickable(destination: &str) -> Option<String> {
    let destination = destination.trim();
    if destination.starts_with("http://")
        || destination.starts_with("https://")
        || destination.starts_with("mailto:")
    {
        return Some(destination.to_owned());
    }
    let (local, domain) = destination.split_once('@')?;
    let looks_like_email = !local.is_empty()
        && domain.contains('.')
        && !destination.contains('/')
        && !destination.chars().any(char::is_whitespace);
    looks_like_email.then(|| format!("mailto:{destination}"))
}

/// The outline: one bookmark per heading, flat, in reading order.
fn outline(pdf: &mut Pdf, layout: &Layout, kids: &[Id]) -> Option<Id> {
    let mut marks = Vec::new();
    for (index, page) in layout.pages.iter().enumerate() {
        for heading in &page.headings {
            marks.push((index, heading));
        }
    }
    if marks.is_empty() {
        return None;
    }
    let root = pdf.reserve();
    let mut ids = Vec::with_capacity(marks.len());
    for _ in &marks {
        ids.push(pdf.reserve());
    }
    for (position, (page, heading)) in marks.iter().enumerate() {
        let next = ids
            .get(position + 1)
            .map_or_else(String::new, |id| format!(" /Next {id} 0 R"));
        let previous = position
            .checked_sub(1)
            .and_then(|index| ids.get(index))
            .map_or_else(String::new, |id| format!(" /Prev {id} 0 R"));
        let page_id = kids.get(*page).copied().unwrap_or(0);
        pdf.put(
            ids[position],
            format!(
                "<< /Title {} /Parent {root} 0 R /Dest [{page_id} 0 R /XYZ 0 800 null]{previous}{next} >>",
                text(&heading.title),
            ),
            None,
        );
    }
    let first = ids.first().copied().unwrap_or(0);
    let last = ids.last().copied().unwrap_or(0);
    pdf.put(
        root,
        format!(
            "<< /Type /Outlines /First {first} 0 R /Last {last} 0 R /Count {} >>",
            ids.len()
        ),
        None,
    );
    Some(root)
}

/// A font, embedded whole: Type0, Identity-H, a CIDFontType2 descendant and a ToUnicode
/// map so the text can be selected and searched.
fn embed(pdf: &mut Pdf, font: &Font, used: &BTreeMap<u16, char>) -> Id {
    let file = deflate(font.bytes);
    let file_id = pdf.add(
        format!(
            "<< /Length {} /Filter /FlateDecode /Length1 {} >>",
            file.len(),
            font.bytes.len()
        ),
        Some(file),
    );
    let descriptor = pdf.add(
        format!(
            "<< /Type /FontDescriptor /FontName /{} /Flags 32 /FontBBox [{} {} {} {}] \
             /ItalicAngle 0 /Ascent {} /Descent {} /CapHeight {} /StemV 80 /FontFile2 {file_id} 0 R >>",
            font.name,
            number(font.bbox[0]),
            number(font.bbox[1]),
            number(font.bbox[2]),
            number(font.bbox[3]),
            number(font.ascent),
            number(font.descent),
            number(font.cap_height),
        ),
        None,
    );
    let mut widths = String::with_capacity(font.widths.len() * 4);
    for glyph in 0..font.widths.len() {
        if glyph > 0 {
            widths.push(' ');
        }
        widths.push_str(&number(font.advance(glyph as u16)));
    }
    let cid = pdf.add(
        format!(
            "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{} \
             /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> \
             /FontDescriptor {descriptor} 0 R /DW 1000 /W [0 [{widths}]] /CIDToGIDMap /Identity >>",
            font.name,
        ),
        None,
    );
    let map = to_unicode(used);
    let map_id = pdf.add(format!("<< /Length {} >>", map.len()), Some(map));
    pdf.add(
        format!(
            "<< /Type /Font /Subtype /Type0 /BaseFont /{} /Encoding /Identity-H \
             /DescendantFonts [{cid} 0 R] /ToUnicode {map_id} 0 R >>",
            font.name,
        ),
        None,
    )
}

/// The `ToUnicode` CMap: glyph id to the character it stands for, in UTF-16BE.
fn to_unicode(used: &BTreeMap<u16, char>) -> Vec<u8> {
    let mut out = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def /CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let entries: Vec<(&u16, &char)> = used.iter().collect();
    for chunk in entries.chunks(100) {
        out.push_str(&format!("{} beginbfchar\n", chunk.len()));
        for (glyph, character) in chunk {
            let mut units = String::new();
            let mut buffer = [0_u16; 2];
            for unit in character.encode_utf16(&mut buffer) {
                units.push_str(&format!("{unit:04X}"));
            }
            out.push_str(&format!("<{glyph:04X}> <{units}>\n"));
        }
        out.push_str("endbfchar\n");
    }
    out.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    out.into_bytes()
}

/// One image, as an XObject.
fn embed_image(pdf: &mut Pdf, image: &Image) -> Id {
    let stream = deflate(&image.rgb);
    pdf.add(
        format!(
            "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB \
             /BitsPerComponent 8 /Length {} /Filter /FlateDecode >>",
            image.width,
            image.height,
            stream.len()
        ),
        Some(stream),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{Palette, Scale, layout};
    use crate::model;

    fn frame() -> Frame {
        Frame {
            width: 595.28,
            height: 841.89,
            margin: 72.0,
        }
    }

    fn scale() -> Scale {
        Scale::default()
    }

    const MARKDOWN: &str = "# Um capítulo\n\nUm parágrafo com **forte**, *ênfase*, \
        `código` e um [link](https://example.com).\n\n\
        - um\n- dois\n\n> uma citação\n\n```rust\nlet bytes = document.save();\n```\n\n\
        ## Uma secção\n\n| a | b |\n|:--|--:|\n| 1 | 2 |\n\n\
        Texto final com ação, coração e ç.\n";

    fn laid(fonts: &Faces) -> Layout {
        let document = model::from_markdown(MARKDOWN, &BTreeMap::new()).expect("parses");
        layout(&document.blocks, &frame(), &scale(), &Palette::default(), fonts)
    }

    fn metadata() -> Metadata {
        Metadata {
            title: "Um capítulo — um teste".to_owned(),
            author: "vecnode".to_owned(),
        }
    }

    fn rendered(fonts: &Faces, images: &BTreeMap<String, Image>) -> Vec<u8> {
        render(&laid(fonts), &frame(), fonts, images, &metadata())
    }

    /// The bytes of a PDF, as text: enough to assert what the writer put in it.
    fn text(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    #[test]
    fn a_document_becomes_a_pdf_with_one_page_per_laid_page() {
        let fonts = Faces::bundled().expect("the faces");
        let laid = laid(&fonts);
        let bytes = render(&laid, &frame(), &fonts, &BTreeMap::new(), &metadata());
        assert!(bytes.starts_with(b"%PDF-1.7"), "no header");
        assert!(bytes.ends_with(b"%%EOF\n"), "no trailer");
        let text = text(&bytes);
        assert!(text.contains("/Type /Catalog"), "no catalog");
        assert!(text.contains("/Type /Pages"), "no page tree");
        assert!(
            text.contains(&format!("/Count {}", laid.pages.len())),
            "the page tree counts what was laid out"
        );
        assert!(
            text.contains("/MediaBox [0 0 595.28 841.89]"),
            "the frame is the page"
        );
        assert!(text.contains("xref"), "no cross-reference table");
        assert!(text.contains("startxref"), "no start pointer");
    }

    #[test]
    fn the_text_carries_its_to_unicode_map_and_the_outline_its_headings() {
        let fonts = Faces::bundled().expect("the faces");
        let bytes = rendered(&fonts, &BTreeMap::new());
        let text = text(&bytes);
        assert!(text.contains("/ToUnicode"), "no ToUnicode map");
        assert!(text.contains("beginbfchar"), "no characters in the map");
        assert!(text.contains("/Type /Outlines"), "no outline");
        assert!(text.contains("/Dest ["), "a bookmark has no destination");
        assert!(text.contains("/Filter /FlateDecode"), "nothing was compressed");
    }

    #[test]
    fn an_image_the_document_names_becomes_an_xobject() {
        let fonts = Faces::bundled().expect("the faces");
        let mut images = BTreeMap::new();
        images.insert(
            "figura.png".to_owned(),
            Image {
                width: 8,
                height: 8,
                rgb: vec![180; 8 * 8 * 3],
            },
        );
        let document = model::from_markdown(
            "![a figura](figura.png)\n",
            &BTreeMap::from([("figura.png".to_owned(), (8, 8))]),
        )
        .expect("parses");
        let laid = layout(&document.blocks, &frame(), &scale(), &Palette::default(), &fonts);
        let bytes = render(&laid, &frame(), &fonts, &images, &metadata());
        let text = text(&bytes);
        assert!(text.contains("/Subtype /Image"), "no image XObject");
        assert!(text.contains("/Width 8 /Height 8"), "the bitmap keeps its size");
        assert!(text.contains("/XObject"), "the page names its resources");
    }

    #[test]
    fn only_an_address_a_reader_can_open_becomes_an_annotation() {
        assert_eq!(
            clickable("https://example.com/").as_deref(),
            Some("https://example.com/")
        );
        assert_eq!(clickable("mailto:a@b.test").as_deref(), Some("mailto:a@b.test"));
        assert_eq!(
            clickable("l.pintoarandas@arts.ac.uk").as_deref(),
            Some("mailto:l.pintoarandas@arts.ac.uk"),
            "a bare email address is what a CV means by a click"
        );
        assert_eq!(clickable("#award"), None, "a relative page has no address");
        assert_eq!(clickable("not an address"), None);
    }

    #[test]
    fn a_link_is_written_where_the_layout_put_its_rectangle() {
        let fonts = Faces::bundled().expect("the faces");
        let document = model::from_markdown("A [site](https://example.com/) inline.\n", &BTreeMap::new())
            .expect("parses");
        let laid = layout(&document.blocks, &frame(), &scale(), &Palette::default(), &fonts);
        let bytes = render(&laid, &frame(), &fonts, &BTreeMap::new(), &metadata());
        let text = text(&bytes);
        assert!(text.contains("/Subtype /Link"), "no link annotation");
        assert!(
            text.contains("/URI (https://example.com/)"),
            "the address is lost"
        );
        assert!(text.contains("/Annots ["), "the page does not list it");
    }

    #[test]
    fn two_writes_of_one_layout_are_byte_identical() {
        let fonts = Faces::bundled().expect("the faces");
        let first = rendered(&fonts, &BTreeMap::new());
        let second = rendered(&fonts, &BTreeMap::new());
        assert_eq!(
            first, second,
            "the writer must not depend on a map's iteration luck"
        );
    }

    #[test]
    fn a_non_ascii_title_is_written_as_utf16() {
        let fonts = Faces::bundled().expect("the faces");
        let bytes = render(
            &laid(&fonts),
            &frame(),
            &fonts,
            &BTreeMap::new(),
            &Metadata {
                title: "Ação".to_owned(),
                author: "vecnode".to_owned(),
            },
        );
        assert!(
            text(&bytes).contains("<FEFF004100E700E3006F>"),
            "an accented title is not literal ASCII and needs the UTF-16 form"
        );
    }
}
