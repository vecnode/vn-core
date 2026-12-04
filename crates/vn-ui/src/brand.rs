//! The suite's girdled crystal, drawn rather than shipped.
//!
//! The same 24-unit geometry is used by every application in the suite; only the inlay
//! changes. It is a vector drawing, so the header mark is sharp at any size and the
//! window icon is rasterised from the same numbers instead of being a second asset that
//! can drift from the first.

use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, Vec2, epaint::Vertex};

use crate::theme::Mark;

/// The suite's ink.
pub const INK: Color32 = Color32::from_rgb(0x0B, 0x0D, 0x10);
/// Paper, for the linework on ink.
pub const PAPER: Color32 = Color32::WHITE;
/// A square texture size the icon is built at.
pub const ICON_SIDE: u32 = 64;

const HEXAGON: [(f32, f32); 6] = [
    (12.0, 2.8),
    (20.8, 7.4),
    (20.8, 16.6),
    (12.0, 21.2),
    (3.2, 16.6),
    (3.2, 7.4),
];

const RIDGES: [&[(f32, f32)]; 3] = [
    &[(3.2, 7.4), (12.0, 12.0), (20.8, 7.4)],
    &[(12.0, 12.0), (12.0, 21.2)],
    &[(12.0, 2.8), (12.0, 12.0)],
];

const GIRDLES: [&[(f32, f32)]; 2] = [&[(12.0, 15.4), (3.2, 16.6)], &[(12.0, 15.4), (20.8, 16.6)]];

/// The colour of the inlay at a height in the 24-unit grid.
#[must_use]
pub fn inlay_at(mark: &Mark, y: f32) -> Color32 {
    let t = ((y - 2.8) / (21.2 - 2.8)).clamp(0.0, 1.0);
    let (from, to, local) = if t < 0.55 {
        (mark.highlight, mark.mid, t / 0.55)
    } else {
        (mark.mid, mark.deep, (t - 0.55) / 0.45)
    };
    lerp_colour(from, to, local)
}

fn lerp_colour(from: Color32, to: Color32, t: f32) -> Color32 {
    let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    Color32::from_rgb(
        mix(from.r(), to.r()),
        mix(from.g(), to.g()),
        mix(from.b(), to.b()),
    )
}

/// Paint the crystal into `rect`, with ink linework.
pub fn paint(painter: &Painter, rect: Rect, mark: &Mark) {
    paint_with(painter, rect, mark, INK);
}

/// Paint the crystal into `rect`, with linework in `line`.
pub fn paint_with(painter: &Painter, rect: Rect, mark: &Mark, line: Color32) {
    let point = |(x, y): (f32, f32)| {
        Pos2::new(
            rect.left() + rect.width() * x / 24.0,
            rect.top() + rect.height() * y / 24.0,
        )
    };

    // The inlay, as horizontal strips so the gradient follows the grid's own vertical
    // direction. A flat fill would lose the facet light; a fan from the centre would make
    // the light radial, which is the wrong picture.
    let mut mesh = Mesh::default();
    let steps = 28;
    for step in 0..steps {
        let y0 = 2.8 + (21.2 - 2.8) * step as f32 / steps as f32;
        let y1 = 2.8 + (21.2 - 2.8) * (step + 1) as f32 / steps as f32;
        let Some((left0, right0)) = span_at(y0) else {
            continue;
        };
        let Some((left1, right1)) = span_at(y1) else {
            continue;
        };
        let top_left = point((left0, y0));
        let top_right = point((right0, y0));
        let bottom_left = point((left1, y1));
        let bottom_right = point((right1, y1));
        let top = inlay_at(mark, y0);
        let bottom = inlay_at(mark, y1);
        let base = mesh.vertices.len() as u32;
        mesh.vertices.push(Vertex {
            pos: top_left,
            uv: Pos2::ZERO,
            color: top,
        });
        mesh.vertices.push(Vertex {
            pos: top_right,
            uv: Pos2::ZERO,
            color: top,
        });
        mesh.vertices.push(Vertex {
            pos: bottom_right,
            uv: Pos2::ZERO,
            color: bottom,
        });
        mesh.vertices.push(Vertex {
            pos: bottom_left,
            uv: Pos2::ZERO,
            color: bottom,
        });
        mesh.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    painter.add(Shape::mesh(mesh));

    // The linework. The stroke is 2.914 units of 24, and the caps are round in the source;
    // egui's line shapes have no caps, which is invisible at a header size.
    let width = 2.914 / 24.0 * rect.width().min(rect.height());
    let stroke = Stroke::new(width, line);
    let mut outline: Vec<Pos2> = HEXAGON.iter().map(|&corner| point(corner)).collect();
    outline.push(outline[0]);
    painter.add(Shape::line(outline, stroke));
    for ridge in RIDGES {
        painter.add(Shape::line(ridge.iter().map(|&p| point(p)).collect(), stroke));
    }
    for girdle in GIRDLES {
        painter.add(Shape::line(girdle.iter().map(|&p| point(p)).collect(), stroke));
    }
}

/// The horizontal extent of the hexagon at a height in the 24-unit grid.
fn span_at(y: f32) -> Option<(f32, f32)> {
    let mut left = f32::INFINITY;
    let mut right = f32::NEG_INFINITY;
    for index in 0..HEXAGON.len() {
        let (x0, y0) = HEXAGON[index];
        let (x1, y1) = HEXAGON[(index + 1) % HEXAGON.len()];
        if (y0 - y).abs() < f32::EPSILON {
            left = left.min(x0);
            right = right.max(x0);
            continue;
        }
        let (low, high) = if y0 < y1 { (y0, y1) } else { (y1, y0) };
        if y < low || y > high {
            continue;
        }
        let t = (y - y0) / (y1 - y0);
        let x = x0 + (x1 - x0) * t;
        left = left.min(x);
        right = right.max(x);
    }
    (left.is_finite() && right.is_finite() && right >= left).then_some((left, right))
}

/// The 64 × 64 unmultiplied RGBA of the application tile, for `egui::IconData`.
///
/// The tile is ink with a white crystal and the brand's inlay: it holds its own on a
/// light taskbar and on a dark one. Rasterised here rather than shipped as a file so the
/// geometry, the gradient and the icon are one definition.
#[must_use]
pub fn icon_rgba(mark: &Mark) -> Vec<u8> {
    const SIDE: usize = ICON_SIDE as usize;
    const SAMPLES: usize = 3;
    let mut out = vec![0_u8; SIDE * SIDE * 4];
    for py in 0..SIDE {
        for px in 0..SIDE {
            let mut sums = [0_u32; 4];
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let x = (px as f32 + (sx as f32 + 0.5) / SAMPLES as f32) / SIDE as f32;
                    let y = (py as f32 + (sy as f32 + 0.5) / SAMPLES as f32) / SIDE as f32;
                    let colour = tile_at(mark, x, y);
                    sums[0] += u32::from(colour[0]);
                    sums[1] += u32::from(colour[1]);
                    sums[2] += u32::from(colour[2]);
                    sums[3] += u32::from(colour[3]);
                }
            }
            let count = (SAMPLES * SAMPLES) as u32;
            let offset = (py * SIDE + px) * 4;
            for channel in 0..4 {
                out[offset + channel] = (sums[channel] / count) as u8;
            }
        }
    }
    out
}

/// One point of the tile, in 0..1 coordinates.
fn tile_at(mark: &Mark, x: f32, y: f32) -> [u8; 4] {
    // The ink rounded square, radius 308/1024 of the side.
    let radius = 308.0 / 1024.0;
    if !rounded_square(x, y, radius) {
        return [0, 0, 0, 0];
    }
    // The crystal: 22.73/1024 wide, translated 239.25/1024.
    let scale = 22.73 / 1024.0;
    let offset = 239.25 / 1024.0;
    let gx = (x - offset) / scale;
    let gy = (y - offset) / scale;
    if !(0.0..=24.0).contains(&gx) || !(0.0..=24.0).contains(&gy) {
        return [INK.r(), INK.g(), INK.b(), 255];
    }
    let width = 2.914 / 24.0;
    if near_any_line(gx, gy, width / 2.0) {
        return [PAPER.r(), PAPER.g(), PAPER.b(), 255];
    }
    if !inside_hexagon(gx, gy) {
        return [INK.r(), INK.g(), INK.b(), 255];
    }
    let colour = inlay_at(mark, gy);
    [colour.r(), colour.g(), colour.b(), 255]
}

fn rounded_square(x: f32, y: f32, radius: f32) -> bool {
    let inner = 1.0 - radius;
    let cx = x.clamp(radius, inner);
    let cy = y.clamp(radius, inner);
    let dx = x - cx;
    let dy = y - cy;
    dx * dx + dy * dy <= radius * radius
}

fn inside_hexagon(x: f32, y: f32) -> bool {
    let mut inside = false;
    let mut previous = HEXAGON.len() - 1;
    for (current, &(xi, yi)) in HEXAGON.iter().enumerate() {
        let (xj, yj) = HEXAGON[previous];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        previous = current;
    }
    inside
}

fn near_any_line(x: f32, y: f32, half_width: f32) -> bool {
    let segments: [(usize, usize); 6] = [(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 0)];
    for (a, b) in segments {
        if distance_to_segment(x, y, HEXAGON[a], HEXAGON[b]) <= half_width {
            return true;
        }
    }
    for ridge in RIDGES {
        for pair in ridge.windows(2) {
            if distance_to_segment(x, y, pair[0], pair[1]) <= half_width {
                return true;
            }
        }
    }
    for girdle in GIRDLES {
        if distance_to_segment(x, y, girdle[0], girdle[1]) <= half_width {
            return true;
        }
    }
    false
}

fn distance_to_segment(x: f32, y: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (ax, ay) = a;
    let (bx, by) = b;
    let dx = bx - ax;
    let dy = by - ay;
    let length_squared = dx * dx + dy * dy;
    if length_squared <= f32::EPSILON {
        return ((x - ax).powi(2) + (y - ay).powi(2)).sqrt();
    }
    let t = (((x - ax) * dx + (y - ay) * dy) / length_squared).clamp(0.0, 1.0);
    let px = ax + t * dx;
    let py = ay + t * dy;
    ((x - px).powi(2) + (y - py).powi(2)).sqrt()
}

/// A convenience for the top bar: the mark in a square of `size`.
pub fn inline(ui: &mut egui::Ui, size: f32, mark: &Mark, line: Color32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    paint_with(ui.painter(), rect, mark, line);
    response
}

/// The application tile: the suite's ink square with the crystal inside it.
///
/// One picture for both palettes, so the header does not swap artwork when the theme
/// changes; the ink fill is what keeps a white crystal readable on paper.
pub fn tile_inline(ui: &mut egui::Ui, size: f32, mark: &Mark) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let radius = (size * 0.30).round() as u8;
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(radius), INK);
    paint_with(ui.painter(), rect.shrink(size * 0.18), mark, PAPER);
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gradient_runs_from_highlight_to_deep() {
        let mark = Mark::TEAL;
        assert_eq!(inlay_at(&mark, 2.8), mark.highlight);
        assert_eq!(inlay_at(&mark, 2.8 + (21.2 - 2.8) * 0.55), mark.mid);
        assert_eq!(inlay_at(&mark, 21.2), mark.deep);
    }

    #[test]
    fn every_row_of_the_hexagon_has_a_span() {
        for step in 0..=20 {
            let y = 2.8 + (21.2 - 2.8) * step as f32 / 20.0;
            assert!(span_at(y).is_some(), "no span at {y}");
        }
    }

    #[test]
    fn the_icon_is_the_size_egui_asks_for() {
        let rgba = icon_rgba(&Mark::AZURE);
        assert_eq!(rgba.len(), 64 * 64 * 4);
        assert!(rgba.chunks(4).any(|pixel| pixel[3] == 255));
        assert!(rgba.chunks(4).any(|pixel| pixel[3] == 0));
    }
}
