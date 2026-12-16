//! Charts the kit's pages draw: a line, a bar series and a sparkline.
//!
//! The four applications have charts of their own — a monthly total, a scan timeline, a
//! download rate — and each one is a hundred lines of painter calls with its own axis
//! arithmetic. This module is the shared version: a borrowed series of points, one
//! projection, one grid, and the palette's colours.
//!
//! Two properties are deliberate:
//!
//! - **Bounded.** A series is capped at [`MAX_POINTS`] and a bar chart at [`MAX_BARS`]; a
//!   point that is not finite is skipped, not drawn at a nonsense coordinate and not a
//!   division by zero. The paint pass allocates only the small scratch vectors the shape
//!   API asks for.
//! - **No state.** A chart is a value built for one frame. The caller owns the data and the
//!   range; the module owns no cache, no clock and no file.
//!
//! A chart is not a page. It draws in the rectangle the caller gives it and returns the
//! [`Response`] egui allocated, so a card can put a title above it and a tooltip on it.

use egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, epaint::Mesh,
    pos2, vec2,
};
use vn_core::text::elide;

use crate::theme::{self, TextRole, Theme};

/// The most points one line is asked to draw. A longer series is sampled evenly.
pub const MAX_POINTS: usize = 4_096;

/// The most bars one chart is asked to draw. A longer series is sampled evenly.
pub const MAX_BARS: usize = 512;

/// One point in a line series.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    /// The horizontal coordinate, in the series' own units.
    pub x: f64,
    /// The vertical coordinate, in the series' own units.
    pub y: f64,
}

impl Point {
    /// A point at `(x, y)`.
    #[must_use]
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// One line: a label, its points and an optional colour.
///
/// A colour of `None` takes [`ChartStyle::line`] for the first series and the next palette
/// colour for the others, so a caller that does not care about colour gets a readable
/// chart.
#[derive(Clone, Copy, Debug)]
pub struct Series<'a> {
    /// The series' name. It is not drawn automatically; a card above the chart usually
    /// owns the legend.
    pub label: &'a str,
    /// The points, in the order they are joined.
    pub points: &'a [Point],
    /// The line colour, or `None` for the style's next colour.
    pub colour: Option<Color32>,
}

impl<'a> Series<'a> {
    /// A series with the style's colour.
    #[must_use]
    pub const fn new(label: &'a str, points: &'a [Point]) -> Self {
        Self {
            label,
            points,
            colour: None,
        }
    }

    /// A series with an explicit colour.
    #[must_use]
    pub const fn with_colour(mut self, colour: Color32) -> Self {
        self.colour = Some(colour);
        self
    }
}

/// The colours, sizes and font a chart draws with.
///
/// [`ChartStyle::from_theme`] is the suite's look; a page that needs a taller chart changes
/// [`ChartStyle::height`] rather than passing six arguments to the builder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartStyle {
    /// The total height of the chart, including its axes and title.
    pub height: f32,
    /// The gap between the chart's content and its outer rectangle.
    pub padding: f32,
    /// The line width of a series.
    pub line_width: f32,
    /// The size of the axis and title text.
    pub font_size: f32,
    /// The grid's hairline.
    pub grid: Color32,
    /// The axis line.
    pub axis: Color32,
    /// The axis and title text.
    pub text: Color32,
    /// The first series' colour.
    pub line: Color32,
    /// The area below a line when [`LineChart::fill`] is on.
    pub fill: Color32,
    /// The colours of a second, third and fourth series.
    pub series: [Color32; 4],
}

impl ChartStyle {
    /// The suite's chart look for one theme.
    #[must_use]
    pub fn from_theme(theme: &Theme) -> Self {
        let palette = theme.palette;
        Self {
            height: 180.0,
            padding: 8.0,
            line_width: 1.5,
            font_size: theme.size(TextRole::Caption),
            grid: palette.border,
            axis: palette.border_2,
            text: palette.text_3,
            line: palette.accent,
            fill: palette.accent.gamma_multiply(0.14),
            series: [palette.accent, palette.tool, palette.ok, palette.warn],
        }
    }

    /// The suite's chart look for the context in force.
    #[must_use]
    pub fn from_context(context: &egui::Context) -> Self {
        Self::from_theme(&theme::theme(context))
    }

    /// The colour of the `index`-th series.
    #[must_use]
    pub fn colour(&self, index: usize) -> Color32 {
        if index == 0 {
            self.line
        } else {
            self.series[index % self.series.len()]
        }
    }
}

/// What a chart drew, for a caller that wants to place a tooltip or a legend.
#[derive(Debug)]
pub struct ChartResponse {
    /// The response egui allocated for the chart's rectangle.
    pub response: Response,
    /// The vertical range the chart used.
    pub y_range: (f64, f64),
    /// How many points or bars were actually drawn.
    pub points: usize,
}

/// A line chart over one or more series.
#[derive(Clone, Copy, Debug)]
pub struct LineChart<'a> {
    series: &'a [Series<'a>],
    style: Option<ChartStyle>,
    height: f32,
    title: Option<&'a str>,
    y_range: Option<(f64, f64)>,
    show_axes: bool,
    fill: bool,
}

impl<'a> LineChart<'a> {
    /// A chart of `series`, with the suite's axes and no fill.
    #[must_use]
    pub fn new(series: &'a [Series<'a>]) -> Self {
        Self {
            series,
            style: None,
            height: 180.0,
            title: None,
            y_range: None,
            show_axes: true,
            fill: false,
        }
    }

    /// The suite's style for the context in force.
    #[must_use]
    pub fn style(mut self, style: ChartStyle) -> Self {
        self.height = style.height.max(48.0);
        self.style = Some(style);
        self
    }

    /// A title drawn above the plot.
    #[must_use]
    pub fn title(mut self, title: &'a str) -> Self {
        self.title = Some(title);
        self
    }

    /// A fixed vertical range. A range that is not finite or not increasing is ignored.
    #[must_use]
    pub fn y_range(mut self, min: f64, max: f64) -> Self {
        self.y_range = Some((min, max));
        self
    }

    /// Whether to draw the grid, the axis and its labels. On by default.
    #[must_use]
    pub fn axes(mut self, show: bool) -> Self {
        self.show_axes = show;
        self
    }

    /// Whether to fill the area under the first series.
    #[must_use]
    pub fn fill(mut self, fill: bool) -> Self {
        self.fill = fill;
        self
    }

    /// The chart's height, including its axes and title.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.max(48.0);
        self
    }

    /// Draw the chart in the available width.
    pub fn show(self, ui: &mut Ui) -> ChartResponse {
        let style = resolved_style(ui, self.style, self.height);
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), style.height), Sense::hover());
        let Some(bounds) = line_bounds(self.series, self.y_range) else {
            draw_no_data(ui, rect, style, self.title);
            return ChartResponse {
                response,
                y_range: (0.0, 1.0),
                points: 0,
            };
        };
        let Some(plot) = plot_rect(rect, style, self.show_axes, self.title.is_some()) else {
            draw_no_data(ui, rect, style, self.title);
            return ChartResponse {
                response,
                y_range: (bounds.y_min, bounds.y_max),
                points: 0,
            };
        };
        let painter = ui.painter().with_clip_rect(rect);
        draw_title(&painter, rect, Some(plot), style, self.title);
        if self.show_axes {
            draw_y_axis(&painter, plot, bounds, style);
            draw_x_axis(&painter, plot, style);
        }
        let mut plotted = 0;
        for (index, series) in self.series.iter().enumerate() {
            let colour = series.colour.unwrap_or_else(|| style.colour(index));
            let points = project_points(series.points, bounds, plot);
            plotted += points.len();
            if points.is_empty() {
                continue;
            }
            if self.fill && index == 0 && points.len() > 1 {
                painter.add(filled_area(&points, plot.bottom(), style.fill));
            }
            if points.len() == 1 {
                painter.circle_filled(points[0], style.line_width + 1.0, colour);
            } else {
                painter.add(Shape::line(points, Stroke::new(style.line_width, colour)));
            }
        }
        ChartResponse {
            response,
            y_range: (bounds.y_min, bounds.y_max),
            points: plotted,
        }
    }
}

/// A bar chart of one value per category.
#[derive(Clone, Copy, Debug)]
pub struct BarChart<'a> {
    values: &'a [f64],
    labels: Option<&'a [&'a str]>,
    style: Option<ChartStyle>,
    height: f32,
    title: Option<&'a str>,
    y_range: Option<(f64, f64)>,
    show_axes: bool,
}

impl<'a> BarChart<'a> {
    /// A bar chart of `values`.
    #[must_use]
    pub fn new(values: &'a [f64]) -> Self {
        Self {
            values,
            labels: None,
            style: None,
            height: 180.0,
            title: None,
            y_range: None,
            show_axes: true,
        }
    }

    /// The suite's style for the context in force.
    #[must_use]
    pub fn style(mut self, style: ChartStyle) -> Self {
        self.height = style.height.max(48.0);
        self.style = Some(style);
        self
    }

    /// A title drawn above the plot.
    #[must_use]
    pub fn title(mut self, title: &'a str) -> Self {
        self.title = Some(title);
        self
    }

    /// One label per bar. Labels are drawn at the bottom, sampled when they do not fit.
    #[must_use]
    pub fn labels(mut self, labels: &'a [&'a str]) -> Self {
        self.labels = Some(labels);
        self
    }

    /// A fixed vertical range. A range that is not finite or not increasing is ignored.
    #[must_use]
    pub fn y_range(mut self, min: f64, max: f64) -> Self {
        self.y_range = Some((min, max));
        self
    }

    /// Whether to draw the grid, the axis and its labels. On by default.
    #[must_use]
    pub fn axes(mut self, show: bool) -> Self {
        self.show_axes = show;
        self
    }

    /// The chart's height, including its axes and title.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.max(48.0);
        self
    }

    /// Draw the chart in the available width.
    pub fn show(self, ui: &mut Ui) -> ChartResponse {
        let style = resolved_style(ui, self.style, self.height);
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), style.height), Sense::hover());
        let Some(bounds) = bar_bounds(self.values, self.y_range) else {
            draw_no_data(ui, rect, style, self.title);
            return ChartResponse {
                response,
                y_range: (0.0, 1.0),
                points: 0,
            };
        };
        let Some(plot) = plot_rect(rect, style, self.show_axes, self.title.is_some()) else {
            draw_no_data(ui, rect, style, self.title);
            return ChartResponse {
                response,
                y_range: (bounds.y_min, bounds.y_max),
                points: 0,
            };
        };
        let painter = ui.painter().with_clip_rect(rect);
        draw_title(&painter, rect, Some(plot), style, self.title);
        if self.show_axes {
            draw_y_axis(&painter, plot, bounds, style);
            draw_x_axis(&painter, plot, style);
        }
        let zero = project_y(0.0, bounds, plot);
        let stride = self.values.len().div_ceil(MAX_BARS).max(1);
        let count = self.values.len().div_ceil(stride);
        let slot = plot.width() / count.max(1) as f32;
        let width = (slot * 0.72).max(1.0).min(slot);
        let mut plotted = 0;
        for (index, value) in self.values.iter().step_by(stride).enumerate() {
            if !value.is_finite() {
                continue;
            }
            let x = plot.left() + (index as f32 + 0.5) * slot;
            let y = project_y(*value, bounds, plot);
            let top = y.min(zero);
            let bottom = y.max(zero);
            painter.rect_filled(
                Rect::from_min_max(pos2(x - width * 0.5, top), pos2(x + width * 0.5, bottom)),
                CornerRadius::same(2),
                style.line,
            );
            plotted += 1;
            if let Some(labels) = self.labels
                && labels.len() == self.values.len()
            {
                let label_step = labels.len().div_ceil(8).max(1);
                if index % label_step == 0
                    && let Some(label) = labels.get(index * stride)
                {
                    painter.text(
                        pos2(x, plot.bottom() + 6.0),
                        Align2::CENTER_TOP,
                        elide(label, 12).as_ref(),
                        FontId::proportional(style.font_size),
                        style.text,
                    );
                }
            }
        }
        ChartResponse {
            response,
            y_range: (bounds.y_min, bounds.y_max),
            points: plotted,
        }
    }
}

/// A small line with no axes, for a KPI or a table cell.
#[derive(Clone, Copy, Debug)]
pub struct Sparkline<'a> {
    values: &'a [f64],
    style: Option<ChartStyle>,
    height: f32,
    fill: bool,
}

impl<'a> Sparkline<'a> {
    /// A sparkline of `values`.
    #[must_use]
    pub fn new(values: &'a [f64]) -> Self {
        Self {
            values,
            style: None,
            height: 28.0,
            fill: false,
        }
    }

    /// The suite's style for the context in force.
    #[must_use]
    pub fn style(mut self, style: ChartStyle) -> Self {
        self.style = Some(style);
        self
    }

    /// The sparkline's height.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.max(16.0);
        self
    }

    /// Whether to fill the area under the line.
    #[must_use]
    pub fn fill(mut self, fill: bool) -> Self {
        self.fill = fill;
        self
    }

    /// Draw the sparkline in the available width.
    pub fn show(self, ui: &mut Ui) -> Response {
        let style = resolved_style(ui, self.style, self.height);
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), style.height), Sense::hover());
        let Some(bounds) = spark_bounds(self.values) else {
            return response;
        };
        let plot = rect.shrink(style.padding.min(3.0));
        if plot.width() <= 1.0 || plot.height() <= 1.0 {
            return response;
        }
        let points = project_points_indexed(self.values, bounds, plot);
        if points.is_empty() {
            return response;
        }
        let painter = ui.painter().with_clip_rect(rect);
        if self.fill && points.len() > 1 {
            painter.add(filled_area(&points, plot.bottom(), style.fill));
        }
        if points.len() == 1 {
            painter.circle_filled(points[0], style.line_width + 1.0, style.line);
        } else {
            painter.add(Shape::line(points, Stroke::new(style.line_width, style.line)));
        }
        response
    }
}

/// A sparkline with the suite's style.
pub fn sparkline(ui: &mut Ui, values: &[f64]) -> Response {
    Sparkline::new(values).show(ui)
}

/// A logarithmic-frequency spectrum plot fed by dBFS bin values.
///
/// The chart is a view of data, not an analyzer: it takes one dBFS value per bin and draws a
/// log-frequency line, a dB grid and optional peak marker. Empty, non-finite or malformed input
/// draws the suite's "No data" state instead of inventing a shape.
#[derive(Clone, Copy, Debug)]
pub struct SpectrumChart<'a> {
    values: &'a [f64],
    bin_hz: f64,
    style: Option<ChartStyle>,
    height: f32,
    min_hz: f64,
    max_hz: Option<f64>,
    min_db: f64,
    max_db: f64,
    marker: Option<(f64, f64)>,
    marker_label: Option<&'a str>,
}

impl<'a> SpectrumChart<'a> {
    /// A spectrum plot of `values`, where `values[k]` is the dBFS value of bin `k`.
    #[must_use]
    pub fn new(values: &'a [f64], bin_hz: f64) -> Self {
        Self {
            values,
            bin_hz,
            style: None,
            height: 220.0,
            min_hz: 20.0,
            max_hz: None,
            min_db: -120.0,
            max_db: 0.0,
            marker: None,
            marker_label: None,
        }
    }

    /// The suite's style for the context in force.
    #[must_use]
    pub fn style(mut self, style: ChartStyle) -> Self {
        self.height = style.height.max(64.0);
        self.style = Some(style);
        self
    }

    /// The chart's height, including its axes.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.max(64.0);
        self
    }

    /// The frequency range drawn, in hertz. The minimum must be positive and the maximum
    /// greater than it; otherwise the chart falls back to its default range.
    #[must_use]
    pub fn frequency_range(mut self, min_hz: f64, max_hz: f64) -> Self {
        if min_hz.is_finite() && max_hz.is_finite() && min_hz > 0.0 && max_hz > min_hz {
            self.min_hz = min_hz;
            self.max_hz = Some(max_hz);
        }
        self
    }

    /// The vertical range, in dBFS. A malformed range falls back to -120..0.
    #[must_use]
    pub fn db_range(mut self, min_db: f64, max_db: f64) -> Self {
        if min_db.is_finite() && max_db.is_finite() && max_db > min_db {
            self.min_db = min_db;
            self.max_db = max_db;
        }
        self
    }

    /// A peak marker at `frequency_hz` and `db`; out-of-range or non-finite values are ignored.
    #[must_use]
    pub fn marker(mut self, frequency_hz: f64, db: f64) -> Self {
        self.marker = Some((frequency_hz, db));
        self
    }

    /// A label drawn at the top of the peak marker, elided if it would leave the plot.
    #[must_use]
    pub fn marker_label(mut self, label: &'a str) -> Self {
        self.marker_label = Some(label);
        self
    }

    /// Draw the spectrum in the available width.
    pub fn show(self, ui: &mut Ui) -> ChartResponse {
        let style = resolved_style(ui, self.style, self.height);
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), style.height), Sense::hover());
        let y_range = (self.min_db, self.max_db);
        let max_hz = self
            .max_hz
            .unwrap_or_else(|| self.bin_hz * self.values.len().saturating_sub(1) as f64);
        let bounds = spectrum_bounds(self.min_hz, max_hz, self.min_db, self.max_db);
        let Some(bounds) = bounds else {
            draw_no_data(ui, rect, style, Some("Espectro"));
            return ChartResponse {
                response,
                y_range,
                points: 0,
            };
        };
        let plot = Rect::from_min_max(
            pos2(rect.left() + 46.0, rect.top() + style.padding + 12.0),
            pos2(rect.right() - style.padding, rect.bottom() - 18.0),
        );
        if plot.width() <= 1.0 || plot.height() <= 1.0 {
            draw_no_data(ui, rect, style, Some("Espectro"));
            return ChartResponse {
                response,
                y_range,
                points: 0,
            };
        }
        let painter = ui.painter().with_clip_rect(rect);
        painter.text(
            pos2(rect.left() + 4.0, rect.top() + 2.0),
            Align2::LEFT_TOP,
            "dBFS",
            FontId::proportional(style.font_size),
            style.text,
        );
        draw_spectrum_grid(&painter, plot, bounds, style);
        let points = project_spectrum(self.values, self.bin_hz, bounds, plot);
        if points.is_empty() {
            draw_no_data(ui, rect, style, Some("Espectro"));
            return ChartResponse {
                response,
                y_range,
                points: 0,
            };
        }
        if points.len() > 1 {
            painter.add(filled_area(&points, plot.bottom(), style.fill));
            painter.add(Shape::line(
                points.clone(),
                Stroke::new(style.line_width, style.line),
            ));
        } else {
            painter.circle_filled(points[0], style.line_width + 1.0, style.line);
        }
        if let Some((frequency, db)) = self.marker
            && frequency.is_finite()
            && db.is_finite()
            && frequency >= self.min_hz
            && frequency <= 10.0_f64.powf(bounds.x_max)
            && db >= self.min_db
            && db <= self.max_db
        {
            let x = frequency.log10();
            let marker = style.series[3];
            if let Some(point) = project(x, db, bounds, plot) {
                painter.line_segment(
                    [pos2(point.x, plot.top()), pos2(point.x, plot.bottom())],
                    Stroke::new(1.0, marker),
                );
                painter.circle_filled(point, style.line_width + 2.0, marker);
                if let Some(label) = self.marker_label
                    && !label.is_empty()
                {
                    let at = if point.x + 126.0 > plot.right() {
                        (pos2(point.x - 6.0, plot.top() + 2.0), Align2::RIGHT_TOP)
                    } else {
                        (pos2(point.x + 6.0, plot.top() + 2.0), Align2::LEFT_TOP)
                    };
                    painter.text(
                        at.0,
                        at.1,
                        elide(label, 32).as_ref(),
                        FontId::proportional(style.font_size),
                        marker,
                    );
                }
            }
        }
        ChartResponse {
            response,
            y_range,
            points: points.len(),
        }
    }
}

/// A spectrum chart with the suite's style.
pub fn spectrum(ui: &mut Ui, values: &[f64], bin_hz: f64) -> ChartResponse {
    SpectrumChart::new(values, bin_hz).show(ui)
}

fn spectrum_bounds(min_hz: f64, max_hz: f64, min_db: f64, max_db: f64) -> Option<Bounds> {
    if !min_hz.is_finite()
        || !max_hz.is_finite()
        || !min_db.is_finite()
        || !max_db.is_finite()
        || min_hz <= 0.0
        || max_hz <= min_hz
        || max_db <= min_db
    {
        return None;
    }
    Some(Bounds {
        x_min: min_hz.log10(),
        x_max: max_hz.log10(),
        y_min: min_db,
        y_max: max_db,
    })
}

fn draw_spectrum_grid(painter: &egui::Painter, plot: Rect, bounds: Bounds, style: ChartStyle) {
    for tick in 0..=4 {
        let value = bounds.y_min + (bounds.y_max - bounds.y_min) * f64::from(tick) / 4.0;
        let y = project_y(value, bounds, plot);
        painter.line_segment(
            [pos2(plot.left(), y), pos2(plot.right(), y)],
            Stroke::new(1.0, style.grid),
        );
        painter.text(
            pos2(plot.left() - 8.0, y),
            Align2::RIGHT_CENTER,
            format!("{value:.0}"),
            FontId::proportional(style.font_size),
            style.text,
        );
    }
    for (frequency, label) in [
        (20.0, "20 Hz"),
        (100.0, "100 Hz"),
        (1_000.0, "1 kHz"),
        (10_000.0, "10 kHz"),
        (20_000.0, "20 kHz"),
    ] {
        if frequency <= 10.0_f64.powf(bounds.x_min) || frequency >= 10.0_f64.powf(bounds.x_max) {
            continue;
        }
        let x = project(frequency.log10(), bounds.y_min, bounds, plot).map_or(plot.left(), |point| point.x);
        painter.line_segment(
            [pos2(x, plot.top()), pos2(x, plot.bottom())],
            Stroke::new(1.0, style.grid),
        );
        let align = if x > plot.right() - 26.0 {
            Align2::RIGHT_TOP
        } else if x < plot.left() + 26.0 {
            Align2::LEFT_TOP
        } else {
            Align2::CENTER_TOP
        };
        painter.text(
            pos2(x, plot.bottom() + 2.0),
            align,
            label,
            FontId::proportional(style.font_size),
            style.text,
        );
    }
    painter.line_segment(
        [plot.left_top(), plot.left_bottom()],
        Stroke::new(1.0, style.axis),
    );
    painter.line_segment(
        [plot.left_bottom(), plot.right_bottom()],
        Stroke::new(1.0, style.axis),
    );
}

fn project_spectrum(values: &[f64], bin_hz: f64, bounds: Bounds, plot: Rect) -> Vec<Pos2> {
    if values.len() < 2 || !bin_hz.is_finite() || bin_hz <= 0.0 {
        return Vec::new();
    }
    let min_frequency = 10.0_f64.powf(bounds.x_min);
    let max_frequency = 10.0_f64.powf(bounds.x_max);
    let start = ((min_frequency / bin_hz).ceil() as usize).max(1);
    let end = ((max_frequency / bin_hz).floor() as usize).min(values.len() - 1);
    if start > end {
        return Vec::new();
    }
    let span = end - start + 1;
    let buckets = span.min(MAX_POINTS);
    let chunk = span.div_ceil(buckets).max(1);
    let mut points = Vec::with_capacity(buckets);
    for first in (start..=end).step_by(chunk) {
        let last = (first + chunk - 1).min(end);
        let mut best = f64::NEG_INFINITY;
        let mut best_bin = first;
        for (offset, value) in values[first..=last].iter().enumerate() {
            if value.is_finite() && *value > best {
                best = *value;
                best_bin = first + offset;
            }
        }
        if best.is_finite() {
            let frequency = best_bin as f64 * bin_hz;
            if let Some(point) = project(frequency.log10(), best, bounds, plot) {
                points.push(point);
            }
        }
    }
    points
}

/// The vertical and horizontal range a chart uses.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Bounds {
    x_min: f64,
    x_max: f64,
    y_min: f64,
    y_max: f64,
}

fn resolved_style(ui: &Ui, style: Option<ChartStyle>, height: f32) -> ChartStyle {
    let style = style.unwrap_or_else(|| ChartStyle::from_context(ui.ctx()));
    ChartStyle {
        height: height.max(16.0),
        ..style
    }
}

fn line_bounds(series: &[Series<'_>], range: Option<(f64, f64)>) -> Option<Bounds> {
    let mut x_min = f64::INFINITY;
    let mut x_max = f64::NEG_INFINITY;
    let mut y_min = f64::INFINITY;
    let mut y_max = f64::NEG_INFINITY;
    let mut any = false;
    for series in series {
        for point in series.points {
            if !point.x.is_finite() || !point.y.is_finite() {
                continue;
            }
            any = true;
            x_min = x_min.min(point.x);
            x_max = x_max.max(point.x);
            y_min = y_min.min(point.y);
            y_max = y_max.max(point.y);
        }
    }
    if !any {
        return None;
    }
    let (y_min, y_max) = fixed_or_padded_y(range, y_min, y_max);
    let (x_min, x_max) = padded(x_min, x_max);
    Some(Bounds {
        x_min,
        x_max,
        y_min,
        y_max,
    })
}

fn bar_bounds(values: &[f64], range: Option<(f64, f64)>) -> Option<Bounds> {
    let mut y_min = f64::INFINITY;
    let mut y_max = f64::NEG_INFINITY;
    let mut any = false;
    for value in values {
        if !value.is_finite() {
            continue;
        }
        any = true;
        y_min = y_min.min(*value);
        y_max = y_max.max(*value);
    }
    if !any {
        return None;
    }
    y_min = y_min.min(0.0);
    y_max = y_max.max(0.0);
    // Bars grow from zero, so zero stays on the baseline; only the far side gets headroom.
    let (y_min, y_max) = if let Some((min, max)) = range
        && min.is_finite()
        && max.is_finite()
        && max > min
    {
        (min, max)
    } else {
        let pad = if y_max > y_min {
            (y_max - y_min) * 0.08
        } else {
            1.0
        };
        let low = if y_min < 0.0 { y_min - pad } else { y_min };
        (low, y_max + pad)
    };
    Some(Bounds {
        x_min: 0.0,
        x_max: values.len().max(1) as f64,
        y_min,
        y_max,
    })
}

fn spark_bounds(values: &[f64]) -> Option<Bounds> {
    let mut y_min = f64::INFINITY;
    let mut y_max = f64::NEG_INFINITY;
    let mut any = false;
    for value in values {
        if !value.is_finite() {
            continue;
        }
        any = true;
        y_min = y_min.min(*value);
        y_max = y_max.max(*value);
    }
    if !any {
        return None;
    }
    let (y_min, y_max) = padded(y_min, y_max);
    Some(Bounds {
        x_min: 0.0,
        x_max: values.len().max(1) as f64,
        y_min,
        y_max,
    })
}

fn fixed_or_padded_y(range: Option<(f64, f64)>, y_min: f64, y_max: f64) -> (f64, f64) {
    if let Some((min, max)) = range
        && min.is_finite()
        && max.is_finite()
        && max > min
    {
        return (min, max);
    }
    padded(y_min, y_max)
}

fn padded(min: f64, max: f64) -> (f64, f64) {
    if !min.is_finite() || !max.is_finite() {
        return (0.0, 1.0);
    }
    if max > min {
        // Headroom, so a line at the top of its data is not drawn on the frame itself.
        let pad = (max - min) * 0.08;
        let low = min - pad;
        let high = max + pad;
        if low.is_finite() && high.is_finite() && high > low {
            return (low, high);
        }
        return (min, max);
    }
    let pad = if min.abs() > f64::EPSILON {
        (min.abs() * 0.1).max(1.0)
    } else {
        1.0
    };
    let low = min - pad;
    let high = max + pad;
    if low.is_finite() && high.is_finite() && high > low {
        (low, high)
    } else {
        (0.0, 1.0)
    }
}

fn plot_rect(rect: Rect, style: ChartStyle, axes: bool, title: bool) -> Option<Rect> {
    // The gutter is part of the chart, not dead space: the y labels sit in it, the x labels
    // below the plot, and the title above the plot rather than over the labels.
    const AXIS_LEFT: f32 = 52.0;
    const AXIS_BOTTOM: f32 = 26.0;
    let left = if axes { AXIS_LEFT } else { style.padding };
    let bottom = if axes { AXIS_BOTTOM } else { style.padding };
    let top = if title {
        style.font_size + 22.0
    } else {
        style.padding.max(12.0)
    };
    let right = style.padding + 4.0;
    let plot = Rect::from_min_max(
        pos2(rect.left() + left, rect.top() + top),
        pos2(rect.right() - right, rect.bottom() - bottom),
    );
    (plot.width() > 2.0 && plot.height() > 2.0).then_some(plot)
}

fn draw_title(
    painter: &egui::Painter,
    rect: Rect,
    plot: Option<Rect>,
    style: ChartStyle,
    title: Option<&str>,
) {
    if let Some(title) = title {
        let at = match plot {
            Some(plot) => pos2(plot.left(), plot.top() - 8.0),
            None => pos2(rect.left() + style.padding, rect.top() + 2.0),
        };
        painter.text(
            at,
            Align2::LEFT_BOTTOM,
            elide(title, 64).as_ref(),
            FontId::proportional(style.font_size),
            style.text,
        );
    }
}

fn draw_no_data(ui: &mut Ui, rect: Rect, style: ChartStyle, title: Option<&str>) {
    let painter = ui.painter().with_clip_rect(rect);
    draw_title(&painter, rect, None, style, title);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        "No data",
        FontId::proportional(style.font_size),
        style.text,
    );
}

fn draw_y_axis(painter: &egui::Painter, plot: Rect, bounds: Bounds, style: ChartStyle) {
    let step = nice_step(bounds.y_max - bounds.y_min, 6);
    let mut value = (bounds.y_min / step).ceil() * step;
    let mut labels = 0;
    while value <= bounds.y_max + step * 1e-9 && labels < 12 {
        let y = project_y(value, bounds, plot);
        painter.line_segment(
            [pos2(plot.left(), y), pos2(plot.right(), y)],
            Stroke::new(1.0, style.grid),
        );
        painter.text(
            pos2(plot.left() - 9.0, y),
            Align2::RIGHT_CENTER,
            tick_text(value),
            FontId::proportional(style.font_size),
            style.text,
        );
        value += step;
        labels += 1;
    }
    painter.line_segment(
        [plot.left_top(), plot.left_bottom()],
        Stroke::new(1.0, style.axis),
    );
}

fn draw_x_axis(painter: &egui::Painter, plot: Rect, style: ChartStyle) {
    painter.line_segment(
        [plot.left_bottom(), plot.right_bottom()],
        Stroke::new(1.0, style.axis),
    );
}

fn filled_area(points: &[Pos2], bottom: f32, colour: Color32) -> Shape {
    let mut mesh = Mesh::default();
    for pair in points.windows(2) {
        if let [a, b] = pair {
            let base = mesh.vertices.len() as u32;
            mesh.colored_vertex(*a, colour);
            mesh.colored_vertex(*b, colour);
            mesh.colored_vertex(pos2(b.x, bottom), colour);
            mesh.colored_vertex(pos2(a.x, bottom), colour);
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base, base + 2, base + 3);
        }
    }
    Shape::mesh(mesh)
}

fn project_points(points: &[Point], bounds: Bounds, plot: Rect) -> Vec<Pos2> {
    let step = points.len().div_ceil(MAX_POINTS).max(1);
    let mut projected = Vec::with_capacity(points.len().div_ceil(step));
    for point in points.iter().step_by(step) {
        if let Some(pos) = project(point.x, point.y, bounds, plot) {
            projected.push(pos);
        }
    }
    projected
}

fn project_points_indexed(values: &[f64], bounds: Bounds, plot: Rect) -> Vec<Pos2> {
    let step = values.len().div_ceil(MAX_POINTS).max(1);
    let mut projected = Vec::with_capacity(values.len().div_ceil(step));
    for (index, value) in values.iter().enumerate().step_by(step) {
        if let Some(pos) = project(index as f64, *value, bounds, plot) {
            projected.push(pos);
        }
    }
    projected
}

fn project(x: f64, y: f64, bounds: Bounds, plot: Rect) -> Option<Pos2> {
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    let width = bounds.x_max - bounds.x_min;
    let height = bounds.y_max - bounds.y_min;
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let fx = ((x - bounds.x_min) / width) as f32;
    let fy = ((y - bounds.y_min) / height) as f32;
    Some(pos2(
        plot.left() + fx * plot.width(),
        plot.bottom() - fy * plot.height(),
    ))
}

fn project_y(y: f64, bounds: Bounds, plot: Rect) -> f32 {
    let height = bounds.y_max - bounds.y_min;
    if !y.is_finite() || height <= 0.0 {
        return plot.bottom();
    }
    let fy = ((y - bounds.y_min) / height) as f32;
    (plot.bottom() - fy * plot.height()).clamp(plot.top(), plot.bottom())
}

/// The nearest round step (1, 2, 2.5 or 5 x 10^n) that gives about `target` ticks.
fn nice_step(span: f64, target: usize) -> f64 {
    if !span.is_finite() || span <= 0.0 {
        return 1.0;
    }
    let raw = span / target.max(1) as f64;
    let base = 10f64.powf(raw.log10().floor());
    let fraction = raw / base;
    let nice = if fraction <= 1.0 {
        1.0
    } else if fraction <= 2.0 {
        2.0
    } else if fraction <= 2.5 {
        2.5
    } else if fraction <= 5.0 {
        5.0
    } else {
        10.0
    };
    (nice * base).max(f64::MIN_POSITIVE)
}

/// `value` at `decimals` places, without a tail of zeros ("5.0" reads as "5").
fn trimmed(value: f64, decimals: usize) -> String {
    let mut text = format!("{value:.decimals$}");
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    text
}

fn tick_text(value: f64) -> String {
    let magnitude = value.abs();
    if magnitude == 0.0 {
        "0".to_owned()
    } else if magnitude >= 1_000_000.0 {
        format!("{}M", trimmed(value / 1_000_000.0, 1))
    } else if magnitude >= 1_000.0 {
        format!("{}k", trimmed(value / 1_000.0, 1))
    } else if magnitude >= 10.0 {
        trimmed(value, 0)
    } else if magnitude >= 1.0 {
        trimmed(value, 1)
    } else {
        trimmed(value, 2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::epaint::ClippedShape;

    const POINTS: [Point; 4] = [
        Point::new(0.0, 1.0),
        Point::new(1.0, 3.0),
        Point::new(2.0, 2.0),
        Point::new(3.0, 5.0),
    ];

    fn run(width: f32, height: f32, add: impl FnMut(&mut Ui)) -> egui::FullOutput {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(width, height));
        let mut output = context.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            add,
        );
        output.textures_delta.clear();
        output
    }

    fn painted_text(shapes: &[ClippedShape]) -> Vec<String> {
        fn collect(shape: &Shape, out: &mut Vec<String>) {
            match shape {
                Shape::Text(text) => out.push(text.galley.text().to_owned()),
                Shape::Vec(shapes) => {
                    for shape in shapes {
                        collect(shape, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for clipped in shapes {
            collect(&clipped.shape, &mut out);
        }
        out
    }

    #[test]
    fn a_line_chart_paints_its_title_and_its_line() {
        let output = run(600.0, 360.0, |ui| {
            let series = [Series::new("Revenue", &POINTS)];
            let chart = LineChart::new(&series).title("Revenue").height(220.0);
            let response = chart.show(ui);
            assert_eq!(response.points, 4);
        });
        let text = painted_text(&output.shapes);
        assert!(text.iter().any(|line| line.contains("Revenue")));
        assert!(output.shapes.len() > 5);
    }

    #[test]
    fn an_empty_line_chart_says_it_has_no_data() {
        let output = run(500.0, 260.0, |ui| {
            let series = [Series::new("Empty", &[])];
            let response = LineChart::new(&series).show(ui);
            assert_eq!(response.points, 0);
        });
        assert!(
            painted_text(&output.shapes)
                .iter()
                .any(|line| line.contains("No data"))
        );
    }

    #[test]
    fn a_non_finite_point_is_skipped_rather_than_drawn() {
        let points = [
            Point::new(0.0, f64::NAN),
            Point::new(1.0, f64::INFINITY),
            Point::new(2.0, 3.0),
        ];
        let output = run(500.0, 260.0, |ui| {
            let series = [Series::new("Hostile", &points)];
            let response = LineChart::new(&series).show(ui);
            assert_eq!(response.points, 1);
        });
        assert!(!output.shapes.is_empty());
    }

    #[test]
    fn a_flat_series_does_not_divide_by_zero() {
        let points = [Point::new(0.0, 1.0), Point::new(1.0, 1.0)];
        let output = run(500.0, 260.0, |ui| {
            let series = [Series::new("Flat", &points)];
            let response = LineChart::new(&series).show(ui);
            assert_eq!(response.points, 2);
            assert!(response.y_range.1 > response.y_range.0);
        });
        assert!(!output.shapes.is_empty());
    }

    #[test]
    fn a_bar_chart_paints_its_title_and_its_bars() {
        let values = [4.0, 7.0, 2.0, 9.0];
        let output = run(600.0, 360.0, |ui| {
            let response = BarChart::new(&values).title("Per day").show(ui);
            assert_eq!(response.points, 4);
        });
        let text = painted_text(&output.shapes);
        assert!(text.iter().any(|line| line.contains("Per day")));
        assert!(output.shapes.len() > 5);
    }

    #[test]
    fn a_bar_chart_with_a_negative_value_crosses_zero() {
        let values = [-2.0, 4.0, -1.0];
        let output = run(600.0, 360.0, |ui| {
            let response = BarChart::new(&values).show(ui);
            assert_eq!(response.points, 3);
        });
        assert!(!output.shapes.is_empty());
    }

    #[test]
    fn a_spectrum_chart_paints_its_axes_and_bins() {
        let mut values = vec![-120.0; 513];
        values[100] = -6.0;
        let output = run(700.0, 360.0, |ui| {
            let response = SpectrumChart::new(&values, 48_000.0 / 1_024.0)
                .height(220.0)
                .marker(4_687.5, -6.0)
                .marker_label("pico -6 dBFS")
                .show(ui);
            assert!(response.points > 100);
            assert!(response.y_range.1 > response.y_range.0);
        });
        let text = painted_text(&output.shapes);
        assert!(text.iter().any(|line| line.contains("dBFS")));
        assert!(text.iter().any(|line| line.contains("1 kHz")));
        assert!(text.iter().any(|line| line.contains("pico -6 dBFS")));
        assert!(output.shapes.len() > 10);
    }

    #[test]
    fn an_empty_or_malformed_spectrum_says_it_has_no_data() {
        let output = run(600.0, 320.0, |ui| {
            let response = SpectrumChart::new(&[], 46.875).show(ui);
            assert_eq!(response.points, 0);
        });
        assert!(
            painted_text(&output.shapes)
                .iter()
                .any(|line| line.contains("No data"))
        );

        let values = [0.0, 1.0, 2.0];
        let output = run(600.0, 320.0, |ui| {
            let response = SpectrumChart::new(&values, 0.0).show(ui);
            assert_eq!(response.points, 0);
        });
        assert!(
            painted_text(&output.shapes)
                .iter()
                .any(|line| line.contains("No data"))
        );
    }

    #[test]
    fn a_long_spectrum_is_sampled_to_the_cap() {
        let values = vec![-120.0; 10_000];
        let output = run(700.0, 360.0, |ui| {
            let response = SpectrumChart::new(&values, 1.0).show(ui);
            assert!(response.points > 0);
            assert!(response.points <= MAX_POINTS);
        });
        assert!(!output.shapes.is_empty());
    }

    #[test]
    fn a_non_finite_spectrum_bin_is_skipped() {
        let mut values = vec![-120.0; 100];
        values[50] = f64::NAN;
        run(700.0, 360.0, |ui| {
            let response = SpectrumChart::new(&values, 100.0).show(ui);
            assert!(response.points > 0);
            assert!(response.points < values.len());
        });
    }

    #[test]
    fn a_sparkline_paints_in_its_own_height() {
        let values = [1.0, 4.0, 2.0, 8.0, 5.0];
        let mut height = 0.0;
        let output = run(300.0, 100.0, |ui| {
            let response = Sparkline::new(&values).height(36.0).show(ui);
            height = response.rect.height();
        });
        assert!((height - 36.0).abs() < 0.5, "height was {height}");
        assert!(!output.shapes.is_empty());
    }

    #[test]
    fn a_long_series_is_sampled_to_the_cap() {
        let points: Vec<Point> = (0..10_000)
            .map(|index| Point::new(index as f64, (index % 17) as f64))
            .collect();
        let series = [Series::new("Long", &points)];
        let chart = LineChart::new(&series).axes(false);
        // The projection is capped; the chart's response reports what it drew.
        let bounds = line_bounds(&series, None).expect("finite points");
        let plot = Rect::from_min_size(Pos2::ZERO, vec2(100.0, 100.0));
        assert!(project_points(&points, bounds, plot).len() <= MAX_POINTS);
        let _ = chart;
    }

    #[test]
    fn the_y_range_pads_a_flat_series() {
        let (min, max) = padded(3.0, 3.0);
        assert!(min < 3.0);
        assert!(max > 3.0);
    }

    #[test]
    fn a_line_gets_headroom_above_its_highest_point() {
        let series = [Series::new("Rising", &POINTS)];
        let bounds = line_bounds(&series, None).expect("bounds");
        assert!(bounds.y_max > 5.0, "the top point is not on the frame");
        assert!(bounds.y_min < 1.0, "the bottom point is not on the frame");
    }

    #[test]
    fn nice_steps_read_as_round_numbers() {
        assert_eq!(nice_step(11.0, 5), 2.5);
        assert_eq!(nice_step(9.0, 5), 2.0);
        assert_eq!(nice_step(0.0, 5), 1.0);
        assert_eq!(tick_text(5.0), "5");
        assert_eq!(tick_text(2.5), "2.5");
    }

    #[test]
    fn a_fixed_range_is_used_when_it_is_valid() {
        let (min, max) = fixed_or_padded_y(Some((0.0, 10.0)), 2.0, 3.0);
        assert_eq!((min, max), (0.0, 10.0));
    }

    #[test]
    fn an_invalid_range_is_ignored() {
        let (min, max) = fixed_or_padded_y(Some((10.0, 0.0)), 2.0, 3.0);
        assert!(
            min < 2.0 && max > 3.0,
            "the data still gets headroom: {min}..{max}"
        );
    }

    #[test]
    fn a_tick_reads_at_every_scale() {
        assert_eq!(tick_text(0.0), "0");
        assert_eq!(tick_text(1.5), "1.5");
        assert_eq!(tick_text(12.0), "12");
        assert_eq!(tick_text(1_500.0), "1.5k");
        assert_eq!(tick_text(2_500_000.0), "2.5M");
    }
}
