//! The line icons the sidebar and the status lines use.
//!
//! The panel drew these with inline SVG at 15 px and a 1.3 stroke. egui has no SVG,
//! and a glyph font would be a megabyte for eleven shapes, so each one is a short
//! polyline drawn into the rectangle the caller reserved — the same geometry, half a
//! page of code and no dependency.

use egui::{Color32, Painter, Pos2, Rect, Stroke, Vec2};

/// Which shape to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// The dashboard: four small squares.
    Dashboard,
    /// The agenda: a calendar.
    Calendar,
    /// The ledger: a document with a folded corner.
    Invoice,
    /// Segurança Social: a shield.
    Shield,
    /// IVA: a percentage sign.
    Percent,
    /// IRS: a form.
    Form,
    /// The vault: a padlock.
    Lock,
    /// The law: an open book.
    Book,
    /// About: an information mark.
    Info,
    /// The profile: a head over a pair of shoulders.
    Person,
    /// Settings: two sliders.
    Sliders,
    /// Show or hide: an eye.
    Eye,
    /// Activity: a pulse line.
    Activity,
    /// Applications: four tiles.
    Apps,
    /// Docker: a container box.
    Container,
    /// A document: a page with lines.
    Document,
    /// Downloads: an arrow into a tray.
    Download,
    /// The assistant: a spark.
    Spark,
    /// The network: three connected nodes.
    Network,
    /// The machine: a chip.
    Chip,
    /// Tasks: a checklist.
    Checklist,
    /// MCP: a plug.
    Plug,
    /// Open in another program: an arrow leaving a box.
    External,
    /// Run.
    Play,
    /// Stop.
    Stop,
}

/// Draw an icon centred in `rect`.
///
/// The shapes are authored on a 16 × 16 grid and scaled to whatever rectangle the
/// caller reserved, so the same call works at 15 px in the rail and at 20 px in a
/// header.
pub fn draw(painter: &Painter, rect: Rect, colour: Color32, icon: Icon) {
    let scale = rect.width().min(rect.height()) / 16.0;
    let origin = rect.min;
    let point = |x: f32, y: f32| Pos2::new(origin.x + x * scale, origin.y + y * scale);
    let stroke = Stroke::new((1.3 * scale).max(1.0), colour);
    let line = |points: &[(f32, f32)]| {
        let positions: Vec<Pos2> = points.iter().map(|(x, y)| point(*x, *y)).collect();
        painter.add(egui::Shape::line(positions, stroke));
    };
    let square = |x: f32, y: f32, size: f32| {
        painter.rect_stroke(
            Rect::from_min_size(point(x, y), Vec2::splat(size * scale)),
            egui::CornerRadius::same(1),
            stroke,
            egui::StrokeKind::Middle,
        );
    };

    match icon {
        Icon::Dashboard => {
            for (x, y) in [(2.0, 2.0), (9.0, 2.0), (2.0, 9.0), (9.0, 9.0)] {
                square(x, y, 5.0);
            }
        }
        Icon::Calendar => {
            painter.rect_stroke(
                Rect::from_min_max(point(2.0, 3.0), point(14.0, 14.0)),
                egui::CornerRadius::same(1),
                stroke,
                egui::StrokeKind::Middle,
            );
            line(&[(2.0, 6.6), (14.0, 6.6)]);
            line(&[(5.6, 1.6), (5.6, 4.4)]);
            line(&[(10.4, 1.6), (10.4, 4.4)]);
        }
        Icon::Invoice => {
            line(&[
                (3.6, 1.6),
                (9.0, 1.6),
                (12.4, 5.0),
                (12.4, 14.4),
                (3.6, 14.4),
                (3.6, 1.6),
            ]);
            line(&[(8.8, 1.6), (8.8, 5.2), (12.4, 5.2)]);
            line(&[(5.6, 8.6), (10.4, 8.6)]);
            line(&[(5.6, 11.0), (8.6, 11.0)]);
        }
        Icon::Shield => {
            line(&[
                (8.0, 1.6),
                (13.4, 3.6),
                (13.4, 8.6),
                (8.0, 14.7),
                (2.6, 8.6),
                (2.6, 3.6),
                (8.0, 1.6),
            ]);
        }
        Icon::Percent => {
            painter.circle_stroke(point(5.0, 5.0), 2.0 * scale, stroke);
            painter.circle_stroke(point(11.0, 11.0), 2.0 * scale, stroke);
            line(&[(12.6, 3.4), (3.4, 12.6)]);
        }
        Icon::Form => {
            painter.rect_stroke(
                Rect::from_min_max(point(3.0, 1.6), point(13.0, 14.4)),
                egui::CornerRadius::same(1),
                stroke,
                egui::StrokeKind::Middle,
            );
            line(&[(5.4, 4.6), (10.6, 4.6)]);
            line(&[(5.4, 8.0), (7.0, 8.0)]);
            line(&[(9.0, 8.0), (10.6, 8.0)]);
            line(&[(5.4, 10.8), (7.0, 10.8)]);
            line(&[(9.0, 10.8), (10.6, 10.8)]);
        }
        Icon::Lock => {
            painter.rect_stroke(
                Rect::from_min_max(point(3.0, 7.0), point(13.0, 14.0)),
                egui::CornerRadius::same(1),
                stroke,
                egui::StrokeKind::Middle,
            );
            line(&[(5.6, 7.0), (5.6, 5.2)]);
            painter.circle_stroke(point(8.0, 4.4), 1.2 * scale, stroke);
            line(&[(10.4, 7.0), (10.4, 5.2)]);
        }
        Icon::Book => {
            line(&[
                (8.0, 3.6),
                (6.5, 2.0),
                (3.0, 2.0),
                (3.0, 13.0),
                (6.5, 13.0),
                (8.0, 14.6),
                (9.5, 13.0),
                (13.0, 13.0),
                (13.0, 2.0),
                (9.5, 2.0),
                (8.0, 3.6),
            ]);
            line(&[(8.0, 3.6), (8.0, 14.6)]);
        }
        Icon::Info => {
            painter.circle_stroke(point(8.0, 8.0), 6.2 * scale, stroke);
            line(&[(8.0, 7.2), (8.0, 11.4)]);
            painter.circle_filled(point(8.0, 5.0), 0.8 * scale, colour);
        }
        Icon::Person => {
            painter.circle_stroke(point(8.0, 5.0), 2.9 * scale, stroke);
            // The shoulders: a semicircle, sampled, because egui has no arc primitive
            // and a stroked path of twelve segments is indistinguishable from one.
            let mut shoulders = Vec::with_capacity(13);
            for step in 0..=12 {
                let angle = std::f32::consts::PI * (1.0 + step as f32 / 12.0);
                shoulders.push(point(8.0 + 4.8 * angle.cos(), 14.8 + 4.8 * angle.sin()));
            }
            painter.add(egui::Shape::line(shoulders, stroke));
        }
        Icon::Sliders => {
            // Two tracks with a knob on each, offset so the shape reads as controls
            // rather than as an equals sign.
            line(&[(2.4, 5.4), (13.6, 5.4)]);
            painter.circle_filled(point(6.2, 5.4), 1.9 * scale, colour);
            line(&[(2.4, 10.6), (13.6, 10.6)]);
            painter.circle_filled(point(9.8, 10.6), 1.9 * scale, colour);
        }
        Icon::Eye => {
            line(&[
                (1.4, 8.0),
                (3.8, 4.4),
                (8.0, 3.2),
                (12.2, 4.4),
                (14.6, 8.0),
                (12.2, 11.6),
                (8.0, 12.8),
                (3.8, 11.6),
                (1.4, 8.0),
            ]);
            painter.circle_stroke(point(8.0, 8.0), 1.9 * scale, stroke);
        }
        Icon::Activity => {
            line(&[
                (1.8, 8.6),
                (4.6, 8.6),
                (6.2, 5.0),
                (8.2, 12.0),
                (10.2, 7.4),
                (11.6, 8.6),
                (14.2, 8.6),
            ]);
        }
        Icon::Apps => {
            for (x, y) in [(2.0, 2.0), (9.0, 2.0), (2.0, 9.0), (9.0, 9.0)] {
                painter.rect_filled(
                    Rect::from_min_size(point(x, y), Vec2::splat(5.0 * scale)),
                    egui::CornerRadius::same(1),
                    colour,
                );
            }
        }
        Icon::Container => {
            painter.rect_stroke(
                Rect::from_min_max(point(2.2, 4.4), point(13.8, 13.6)),
                egui::CornerRadius::same(1),
                stroke,
                egui::StrokeKind::Middle,
            );
            line(&[(2.2, 7.4), (13.8, 7.4)]);
            line(&[(5.6, 4.4), (5.6, 2.2)]);
            line(&[(10.4, 4.4), (10.4, 2.2)]);
        }
        Icon::Document => {
            line(&[
                (4.0, 1.8),
                (9.2, 1.8),
                (12.4, 5.0),
                (12.4, 14.2),
                (4.0, 14.2),
                (4.0, 1.8),
            ]);
            line(&[(9.0, 1.8), (9.0, 5.2), (12.4, 5.2)]);
            line(&[(6.0, 8.4), (10.4, 8.4)]);
            line(&[(6.0, 11.0), (9.0, 11.0)]);
        }
        Icon::Download => {
            line(&[(8.0, 2.0), (8.0, 10.2)]);
            line(&[(5.0, 7.4), (8.0, 10.4), (11.0, 7.4)]);
            line(&[(2.6, 12.6), (13.4, 12.6)]);
        }
        Icon::Spark => {
            line(&[
                (8.0, 1.8),
                (9.3, 6.7),
                (14.2, 8.0),
                (9.3, 9.3),
                (8.0, 14.2),
                (6.7, 9.3),
                (1.8, 8.0),
                (6.7, 6.7),
                (8.0, 1.8),
            ]);
        }
        Icon::Network => {
            painter.circle_stroke(point(8.0, 3.0), 1.8 * scale, stroke);
            painter.circle_stroke(point(3.2, 12.2), 1.8 * scale, stroke);
            painter.circle_stroke(point(12.8, 12.2), 1.8 * scale, stroke);
            line(&[(7.2, 4.6), (4.2, 10.5)]);
            line(&[(8.8, 4.6), (11.8, 10.5)]);
            line(&[(5.0, 12.2), (11.0, 12.2)]);
        }
        Icon::Chip => {
            painter.rect_stroke(
                Rect::from_min_max(point(4.0, 4.0), point(12.0, 12.0)),
                egui::CornerRadius::same(1),
                stroke,
                egui::StrokeKind::Middle,
            );
            for offset in [6.0_f32, 10.0] {
                line(&[(4.0, offset), (1.8, offset)]);
                line(&[(12.0, offset), (14.2, offset)]);
                line(&[(offset, 4.0), (offset, 1.8)]);
                line(&[(offset, 12.0), (offset, 14.2)]);
            }
        }
        Icon::Checklist => {
            painter.rect_stroke(
                Rect::from_min_max(point(2.4, 2.2), point(6.0, 5.8)),
                egui::CornerRadius::same(1),
                stroke,
                egui::StrokeKind::Middle,
            );
            painter.rect_stroke(
                Rect::from_min_max(point(2.4, 10.2), point(6.0, 13.8)),
                egui::CornerRadius::same(1),
                stroke,
                egui::StrokeKind::Middle,
            );
            line(&[(7.6, 4.0), (13.6, 4.0)]);
            line(&[(7.6, 12.0), (13.6, 12.0)]);
        }
        Icon::Plug => {
            line(&[(5.0, 1.8), (5.0, 5.2)]);
            line(&[(11.0, 1.8), (11.0, 5.2)]);
            painter.rect_stroke(
                Rect::from_min_max(point(3.0, 5.2), point(13.0, 9.6)),
                egui::CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Middle,
            );
            line(&[(8.0, 9.6), (8.0, 14.2)]);
        }
        Icon::External => {
            line(&[(8.6, 2.2), (13.8, 2.2), (13.8, 7.4)]);
            line(&[(13.6, 2.4), (8.4, 7.6)]);
            line(&[(11.0, 9.0), (11.0, 13.6), (2.4, 13.6), (2.4, 5.0), (7.0, 5.0)]);
        }
        Icon::Play => {
            line(&[(4.6, 2.8), (13.0, 8.0), (4.6, 13.2), (4.6, 2.8)]);
        }
        Icon::Stop => {
            painter.rect_filled(
                Rect::from_min_max(point(4.2, 4.2), point(11.8, 11.8)),
                egui::CornerRadius::same(1),
                colour,
            );
        }
    }
}

/// Reserve a square of `size` beside the text that follows, and draw an icon in it.
pub fn inline(ui: &mut egui::Ui, icon: Icon, size: f32, colour: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    draw(ui.painter(), rect, colour, icon);
}
