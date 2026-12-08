//! A laid-out document, drawn on an egui painter.
//!
//! The engine in [`vn_doc`] produces pages of placed runs, fills, hairlines and pictures in
//! points. This module is the other half: it turns one of those pages into pixels at
//! whatever rectangle a card gives it, without measuring anything twice. The scale factor
//! is the rectangle's width over the paper's, so a thumbnail and a full-size preview are the
//! same drawing at two factors, and a control that changes the layout changes the picture by
//! construction.
//!
//! [`Paper`] is the measurement side: it implements [`vn_doc::layout::Metrics`] through the
//! fonts egui already has installed, so a preview that is laid out here agrees with the PDF
//! the writer produces from the same font bytes. The two shapers are not identical — egui
//! shapes with its own stack — but they read the same files; `vn_doc::font` is the one to
//! measure with when a byte-for-byte match matters.
//!
//! Nothing here reads a file or opens a socket: the caller lays the document out and hands
//! over the pages.

use egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Stroke, Vec2};

use vn_doc::layout::{Colour, Face, Frame, Metrics, Page};

/// The fonts egui has installed, as a measurement for [`vn_doc::layout`].
///
/// A `Context` is cheap to clone and is what owns the font atlas, so the value borrows one
/// for a single layout call; it is not stored.
pub struct Paper<'a> {
    ctx: &'a egui::Context,
}

impl<'a> Paper<'a> {
    /// Measure through `ctx`'s installed fonts.
    #[must_use]
    pub fn new(ctx: &'a egui::Context) -> Self {
        Self { ctx }
    }
}

impl Metrics for Paper<'_> {
    fn advance(&self, face: Face, size: f32, text: &str) -> f32 {
        let font = FontId::new(size, family(face));
        self.ctx.fonts_mut(|fonts| {
            fonts
                .layout_no_wrap(text.to_owned(), font, Color32::BLACK)
                .size()
                .x
        })
    }

    fn ascent(&self, _face: Face, size: f32) -> f32 {
        size * 0.8
    }

    fn descent(&self, _face: Face, size: f32) -> f32 {
        -size * 0.2
    }

    fn line_gap(&self, _face: Face, _size: f32) -> f32 {
        0.0
    }
}

/// Draw one laid-out page into `rect`.
///
/// `rect` is the page: its width is the paper's, so the factor between the two is the whole
/// of the scaling, and every run keeps the position the engine gave it. A page smaller than
/// 1.5 pt of type is not drawn, because a word below that is a smudge rather than a word.
pub fn draw(painter: &Painter, rect: Rect, page: &Page, frame: &Frame) {
    let factor = rect.width() / frame.width;
    painter.rect_filled(rect, 2.0, Color32::WHITE);
    painter.rect_stroke(
        rect,
        2.0,
        Stroke::new(1.0, Color32::from_rgb(0xcf, 0xd6, 0xe0)),
        egui::StrokeKind::Inside,
    );
    for fill in &page.fills {
        painter.rect_filled(
            Rect::from_min_size(
                Pos2::new(
                    rect.left() + fill.rect.x * factor,
                    rect.top() + fill.rect.y * factor,
                ),
                Vec2::new(fill.rect.width * factor, fill.rect.height * factor),
            ),
            0.0,
            colour(fill.colour),
        );
    }
    for picture in &page.pictures {
        // The engine places the picture; the bytes are the caller's and are not in a
        // `Layout`. A placeholder says "a picture is here, this wide" rather than leaving a
        // hole that looks like a layout mistake.
        let area = Rect::from_min_size(
            Pos2::new(
                rect.left() + picture.rect.x * factor,
                rect.top() + picture.rect.y * factor,
            ),
            Vec2::new(picture.rect.width * factor, picture.rect.height * factor),
        );
        painter.rect_filled(area, 1.0, Color32::from_rgb(0xee, 0xf1, 0xf5));
        painter.rect_stroke(
            area,
            1.0,
            Stroke::new(1.0, Color32::from_rgb(0xd5, 0xdb, 0xe4)),
            egui::StrokeKind::Inside,
        );
        let label = picture
            .src
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(picture.src.as_str());
        let size = (area.height() * 0.12).clamp(6.0, 10.0);
        painter.text(
            area.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::new(size, FontFamily::Proportional),
            Color32::from_rgb(0x8a, 0x93, 0xa0),
        );
    }
    for rule in &page.rules {
        let y = rect.top() + rule.y * factor;
        painter.line_segment(
            [
                Pos2::new(rect.left() + rule.from * factor, y),
                Pos2::new(rect.left() + rule.to * factor, y),
            ],
            Stroke::new((rule.thickness * factor).max(0.5), colour(rule.colour)),
        );
    }
    for run in &page.runs {
        let size = run.size * factor;
        if size < 1.5 {
            continue;
        }
        // `Placed::y` is the baseline, and a text box is aligned by its bottom: the
        // descender is what sits between the two, and 0.22 of the size is the Inter
        // descender to within a rounding error.
        painter.text(
            Pos2::new(
                rect.left() + run.x * factor,
                rect.top() + run.y * factor + size * 0.22,
            ),
            Align2::LEFT_BOTTOM,
            &run.text,
            FontId::new(size, family(run.face)),
            colour(run.colour),
        );
    }
}

/// The font family a face is drawn in.
#[must_use]
pub fn family(face: Face) -> FontFamily {
    match face {
        Face::Regular => FontFamily::Proportional,
        Face::Semibold => crate::fonts::semibold(),
        Face::Mono => FontFamily::Monospace,
    }
}

/// A layout colour as a pixel colour.
#[must_use]
pub fn colour(value: Colour) -> Color32 {
    Color32::from_rgb(
        (value.red * 255.0).round().clamp(0.0, 255.0) as u8,
        (value.green * 255.0).round().clamp(0.0, 255.0) as u8,
        (value.blue * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use vn_doc::ConvertOptions;
    use vn_doc::Template;
    use vn_doc::layout::layout;
    use vn_doc::specimen::Specimen;

    fn context() -> egui::Context {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let mut output = ctx.run_pass(egui::RawInput::default(), |_| {});
        output.textures_delta.clear();
        ctx
    }

    fn page() -> (Page, Frame) {
        let ctx = context();
        let options = ConvertOptions::for_template(Template::Report);
        let frame = options.layout_frame();
        let specimen = Specimen::of(&options.title, &options.author, &options.flow);
        let mut document = specimen.front;
        document.extend(specimen.body);
        let paper = Paper::new(&ctx);
        let laid = layout(
            &document,
            &frame,
            &options.layout_scale(),
            &options.layout_palette(),
            &paper,
        );
        (laid.pages[0].clone(), frame)
    }

    #[test]
    fn a_page_draws_into_the_rectangle_it_is_given() {
        let ctx = context();
        let (page, frame) = page();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let rect = egui::Rect::from_min_size(egui::Pos2::new(0.0, 0.0), egui::Vec2::new(300.0, 424.0));
            draw(ui.painter(), rect, &page, &frame);
        });
        // A pass hands back texture deltas; nothing draws them here, and dropping one
        // unapplied is a panic inside epaint.
        output.textures_delta.clear();
        assert!(
            output.shapes.len() >= 4,
            "a page produced {} shapes",
            output.shapes.len()
        );
        let texts = output
            .shapes
            .iter()
            .filter(|clipped| matches!(clipped.shape, egui::Shape::Text(_)))
            .count();
        assert!(texts > 0, "the cover's words are painted");
    }

    #[test]
    fn the_frame_has_a_width_and_a_height_to_scale_from() {
        let (_, frame) = page();
        assert!(frame.width > 0.0);
        assert!(frame.height > 0.0);
    }

    #[test]
    fn a_colour_rounds_to_a_pixel() {
        let pixel = colour(Colour {
            red: 0.5,
            green: 0.0,
            blue: 1.0,
        });
        assert_eq!(pixel, Color32::from_rgb(128, 0, 255));
    }
}
