//! Drawing one page, behind the `render` feature.
//!
//! [`crate::load`] turns bytes into facts — text, page sizes, what it could not read. This
//! module is the other half: bytes in, pixels out, for a window that shows the document rather
//! than describing it.
//!
//! The renderer is `hayro`'s, and it is behind a feature because of its size: an application
//! that reads a PDF's text should not compile a rasteriser, and the suite's no-network crates
//! prove their purity from what they link. Everything about the *policy* — which file may be
//! opened, how many bytes are read — stays in the application; this crate is handed bytes.
//!
//! The bounds are the same kind `load` enforces: the requested width is clamped, and the
//! scale is clamped, so a caller asking for a ten-metre page gets a four-times page instead of
//! an allocation. A page is drawn on white, because that is what a reader expects to see and
//! because a transparent background would show the window's dark theme through the paper.

use std::sync::Arc;

/// The widest page image this renderer will produce.
pub const MAX_WIDTH: f32 = 2_400.0;

/// The tallest page image this renderer will produce.
pub const MAX_HEIGHT: f32 = 3_600.0;

/// The narrowest width a caller may ask for: below this a page is not readable.
pub const MIN_WIDTH: u32 = 200;

/// How far a page may be scaled up from its own size in points.
pub const MAX_SCALE: f32 = 4.0;

/// One drawn page, as premultiplied RGBA8 on white.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Raster {
    /// The page number, one-based, as a document prints it.
    pub page: u32,
    /// The image width in pixels.
    pub width: u32,
    /// The image height in pixels.
    pub height: u32,
    /// Premultiplied RGBA8, four bytes per pixel, row-major.
    pub rgba: Vec<u8>,
}

impl Raster {
    /// The colour of one pixel, when the coordinates are inside the image.
    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let index = usize::try_from((y * self.width + x) * 4).ok()?;
        let slice = self.rgba.get(index..index + 4)?;
        Some([slice[0], slice[1], slice[2], slice[3]])
    }

    /// Whether the page has anything on it at all.
    ///
    /// A blank page is a legitimate answer — a PDF may hold one — but a page that was asked
    /// for and came back blank is the shape a broken renderer has, so a caller can ask.
    #[must_use]
    pub fn has_ink(&self) -> bool {
        self.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[0] != 255 || pixel[1] != 255 || pixel[2] != 255)
    }
}

/// Why a page could not be drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderError {
    /// The bytes are not a document the renderer can read.
    Parse(String),
    /// The document has no such page; the number is one-based.
    NoPage(u32),
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(message) => write!(formatter, "the document could not be drawn: {message}"),
            Self::NoPage(number) => write!(formatter, "the document has no page {number}"),
        }
    }
}

impl std::error::Error for RenderError {}

/// Draw page `page` (zero-based) at roughly `width` pixels wide.
///
/// The result is clamped in both directions: a width below [`MIN_WIDTH`] is raised to it, and
/// the scale never exceeds [`MAX_SCALE`] or the [`MAX_WIDTH`]/[`MAX_HEIGHT`] budget, so the
/// allocation is bounded before it happens.
///
/// # Errors
///
/// The bytes cannot be parsed, or the page does not exist.
pub fn render(bytes: &[u8], page: usize, width: u32) -> Result<Raster, RenderError> {
    let pdf = hayro::hayro_syntax::Pdf::new(bytes.to_vec())
        .map_err(|error| RenderError::Parse(format!("{error:?}")))?;
    let pages = pdf.pages();
    let number = u32::try_from(page + 1).unwrap_or(u32::MAX);
    let Some(page_ref) = pages.get(page) else {
        return Err(RenderError::NoPage(number));
    };
    let (page_width, page_height) = page_ref.render_dimensions();
    let page_width = page_width.max(1.0);
    let page_height = page_height.max(1.0);
    let requested = width.max(MIN_WIDTH) as f32;
    let scale = (requested / page_width)
        .min(MAX_WIDTH / page_width)
        .min(MAX_HEIGHT / page_height)
        .clamp(0.1, MAX_SCALE);

    let cache = hayro::RenderCache::new();
    let settings = hayro::RenderSettings::default();
    let pixmap_settings = hayro::PixmapSettings {
        x_scale: scale,
        y_scale: scale,
        bg_color: hayro::vello_cpu::color::palette::css::WHITE,
    };
    let interpreter = hayro::hayro_interpret::InterpreterSettings {
        font_resolver: Arc::new(|query| match query {
            hayro::hayro_interpret::font::FontQuery::Standard(font) => Some(font.get_font_data()),
            hayro::hayro_interpret::font::FontQuery::Fallback(fallback) => {
                Some(fallback.pick_standard_font().get_font_data())
            }
        }),
        ..Default::default()
    };
    let pixmap = hayro::render(page_ref, &cache, &interpreter, &settings, &pixmap_settings);
    Ok(Raster {
        page: number,
        width: u32::from(pixmap.width()),
        height: u32::from(pixmap.height()),
        rgba: pixmap.data_as_u8_slice().to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-page document with a correct cross-reference table.
    ///
    /// The renderer reads the table, so the fixture is a real PDF rather than the
    /// xref-free shape the text tests use. The offsets are computed as the bytes are
    /// written, which is the part a hand-written fixture gets wrong.
    fn a_pdf() -> Vec<u8> {
        let content = "BT /F1 24 Tf 20 40 Td (Hello) Tj ET";
        let objects: [String; 5] = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] \
             /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>"
                .to_owned(),
            format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        ];
        let mut bytes = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (index, body) in objects.iter().enumerate() {
            offsets.push(bytes.len());
            bytes.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
            bytes.extend_from_slice(body.as_bytes());
            bytes.extend_from_slice(b"\nendobj\n");
        }
        let xref_at = bytes.len();
        bytes.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
        bytes.extend_from_slice(b"0000000000 65535 f \n");
        for offset in &offsets {
            bytes.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        bytes.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        bytes
    }

    #[test]
    fn a_page_is_drawn_at_the_width_it_was_asked_for() {
        let raster = render(&a_pdf(), 0, 200).expect("a page");
        assert_eq!(raster.page, 1);
        assert_eq!(raster.width, 200);
        assert_eq!(raster.height, 100);
        assert_eq!(raster.rgba.len(), 200 * 100 * 4);
        assert!(raster.has_ink(), "the words must be drawn");
    }

    #[test]
    fn a_page_has_white_where_nothing_was_drawn() {
        let raster = render(&a_pdf(), 0, 200).expect("a page");
        assert_eq!(raster.pixel(199, 0), Some([255, 255, 255, 255]));
        assert_eq!(raster.pixel(200, 0), None, "outside the image");
    }

    #[test]
    fn a_width_beyond_the_budget_is_clamped_rather_than_allocated() {
        // 200 pt wide, asked for 10 000 px: the scale stops at MAX_SCALE.
        let raster = render(&a_pdf(), 0, 10_000).expect("a page");
        assert_eq!(raster.width, 800);
        assert_eq!(raster.height, 400);
    }

    #[test]
    fn a_page_that_is_not_there_is_an_error() {
        assert_eq!(render(&a_pdf(), 7, 200), Err(RenderError::NoPage(8)));
    }

    #[test]
    fn bytes_that_are_not_a_document_are_an_error() {
        assert!(matches!(render(b"not a pdf", 0, 200), Err(RenderError::Parse(_))));
    }
}
