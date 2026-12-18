//! Read-only instrument views: waveform, filter response, envelope, LFO, scope and step
//! sequencer. These are the pictures a parameter model draws, not the controls that edit it.

use crate::theme::{self};
use egui::{Align2, CursorIcon, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, pos2};
use vn_audio::{LfoWaveform, OscWaveform, Waveform, filter_response_db_with};

use super::support::*;

pub(super) const PLOT_POINTS: usize = 192;

pub(super) const DEFAULT_VIEW_HEIGHT: f32 = 64.0;

/// What a [`WaveView`] draws.
#[derive(Clone, Copy)]
pub(super) enum WaveShape<'a> {
    Signal(Waveform),
    Oscillator { waveform: OscWaveform, pulse_width: f64 },
    Samples(&'a [f64]),
}

/// One cycle of a waveform, a Signal shape or a set of samples, drawn as a line.
///
/// The Signal and Oscillator variants use the pure `preview` helpers in `vn-audio`; the
/// Samples variant is for a short window a caller already owns, such as the output tap. The
/// view never starts a generator or holds a history.
pub struct WaveView<'a> {
    shape: WaveShape<'a>,
    height: f32,
}

impl<'a> WaveView<'a> {
    /// A preview of a [`Waveform`] (the Signal source's shapes).
    #[must_use]
    pub fn from_signal(waveform: Waveform) -> Self {
        Self {
            shape: WaveShape::Signal(waveform),
            height: DEFAULT_VIEW_HEIGHT,
        }
    }

    /// A preview of an [`OscWaveform`] using the pulse width of the render path.
    #[must_use]
    pub fn from_oscillator(waveform: OscWaveform, pulse_width: f64) -> Self {
        Self {
            shape: WaveShape::Oscillator {
                waveform,
                pulse_width,
            },
            height: DEFAULT_VIEW_HEIGHT,
        }
    }

    /// A view of borrowed samples, normally in `-1..=1`.
    #[must_use]
    pub fn from_samples(samples: &'a [f64]) -> Self {
        Self {
            shape: WaveShape::Samples(samples),
            height: DEFAULT_VIEW_HEIGHT,
        }
    }

    /// The height of the plot.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.clamp(32.0, 320.0);
        self
    }

    /// Draw the waveform.
    pub fn show(self, ui: &mut Ui) -> Response {
        let palette = theme::palette(ui.ctx());
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), self.height), Sense::hover());
        let painter = ui.painter().with_clip_rect(rect);
        draw_graph_panel(&painter, rect, &palette);

        let points = if let WaveShape::Samples(samples) = self.shape {
            samples
                .iter()
                .copied()
                .filter(|sample| sample.is_finite())
                .collect::<Vec<_>>()
        } else {
            (0..PLOT_POINTS)
                .map(|index| {
                    let phase = index as f64 / PLOT_POINTS as f64;
                    match self.shape {
                        WaveShape::Signal(waveform) => waveform.preview(phase),
                        WaveShape::Oscillator {
                            waveform,
                            pulse_width,
                        } => waveform.preview(phase, pulse_width),
                        WaveShape::Samples(_) => 0.0,
                    }
                })
                .collect()
        };
        if points.len() > PLOT_POINTS {
            let stride = points.len().div_ceil(PLOT_POINTS).max(1);
            let sampled: Vec<f64> = points.iter().copied().step_by(stride).collect();
            draw_wave_points(&painter, rect, &sampled, palette.accent);
        } else {
            draw_wave_points(&painter, rect, &points, palette.accent);
        }
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Waveform preview"));
        response
    }
}

/// A magnitude response computed from the filter's target parameters.
///
/// The curve is drawn on a logarithmic frequency axis from 20 Hz to 20 kHz and a fixed
/// `-60..+24 dB` vertical range. The caller's sample rate clamps the upper frequency and the
/// filter's own maximum cutoff; the view does not depend on a prepared graph.
pub struct FilterResponseView {
    filter_type: f64,
    form: f64,
    cutoff_hz: f64,
    q: f64,
    blend: f64,
    shelf_gain_db: f64,
    sample_rate: f64,
    height: f32,
}

impl FilterResponseView {
    /// A response view for the target filter values.
    pub fn new(filter_type: f64, form: f64, cutoff_hz: f64, q: f64, sample_rate: f64) -> Self {
        Self {
            filter_type,
            form,
            cutoff_hz,
            q,
            blend: 0.0,
            shelf_gain_db: 0.0,
            sample_rate,
            height: DEFAULT_VIEW_HEIGHT,
        }
    }

    /// The pass blend for the blended response types.
    #[must_use]
    pub fn blend(mut self, blend: f64) -> Self {
        self.blend = blend;
        self
    }

    /// The shelf gain in decibels for the shelf response types.
    #[must_use]
    pub fn shelf_gain_db(mut self, decibels: f64) -> Self {
        self.shelf_gain_db = decibels;
        self
    }

    /// The height of the plot.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.clamp(32.0, 320.0);
        self
    }

    /// Draw the response curve.
    pub fn show(self, ui: &mut Ui) -> Response {
        let palette = theme::palette(ui.ctx());
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), self.height), Sense::hover());
        let painter = ui.painter().with_clip_rect(rect);
        draw_graph_panel(&painter, rect, &palette);

        let sample_rate = if self.sample_rate.is_finite() && self.sample_rate > 0.0 {
            self.sample_rate
        } else {
            48_000.0
        };
        let upper = (sample_rate * 0.45).clamp(100.0, 20_000.0);
        let lower = 20.0_f64.min(upper * 0.99);
        let points: Vec<f64> = (0..PLOT_POINTS)
            .map(|index| {
                let t = index as f64 / (PLOT_POINTS - 1) as f64;
                let frequency = lower * (upper / lower).powf(t);
                let db = filter_response_db_with(
                    frequency,
                    sample_rate,
                    self.filter_type,
                    self.form,
                    self.cutoff_hz,
                    self.q,
                    self.blend,
                    self.shelf_gain_db,
                );
                if db.is_finite() { db } else { -60.0 }
            })
            .collect();
        draw_response_points(&painter, rect, &points, palette.accent);
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Filter response preview"));
        response
    }
}

/// An ADSR envelope drawn from the same milliseconds and percent values the node uses.
///
/// The sustain segment is drawn for a demonstrative hold of the moving part; the node's own
/// gate opens and closes the envelope, so this is a shape view, not a timeline.
pub struct EnvelopeView {
    attack_ms: f64,
    decay_ms: f64,
    sustain_percent: f64,
    release_ms: f64,
    height: f32,
}

impl EnvelopeView {
    /// An envelope view with the node's attack, decay, sustain and release values.
    pub fn new(attack_ms: f64, decay_ms: f64, sustain_percent: f64, release_ms: f64) -> Self {
        Self {
            attack_ms,
            decay_ms,
            sustain_percent,
            release_ms,
            height: DEFAULT_VIEW_HEIGHT,
        }
    }

    /// The height of the plot.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.clamp(32.0, 320.0);
        self
    }

    /// Draw the envelope.
    pub fn show(self, ui: &mut Ui) -> Response {
        let palette = theme::palette(ui.ctx());
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), self.height), Sense::hover());
        let painter = ui.painter().with_clip_rect(rect);
        draw_graph_panel(&painter, rect, &palette);

        let attack = finite_time(self.attack_ms);
        let decay = finite_time(self.decay_ms);
        let release = finite_time(self.release_ms);
        let sustain = if self.sustain_percent.is_finite() {
            self.sustain_percent.clamp(0.0, 100.0) / 100.0
        } else {
            0.0
        };
        let moving = attack + decay + release;
        let total = moving + moving.max(1.0) * 0.35;
        let top = rect.top() + 4.0;
        let bottom = rect.bottom() - 4.0;
        let height = (bottom - top).max(1.0);
        let x = |fraction: f64| rect.left() + rect.width() * fraction as f32;
        let attack_x = attack / total;
        let decay_x = (attack + decay) / total;
        let sustain_x = ((attack + decay) + moving.max(1.0) * 0.35) / total;
        let points = vec![
            pos2(x(0.0), bottom),
            pos2(x(attack_x), top),
            pos2(x(decay_x), bottom - height * sustain as f32),
            pos2(x(sustain_x), bottom - height * sustain as f32),
            pos2(x(1.0), bottom),
        ];
        painter.add(Shape::line(points, Stroke::new(1.7, palette.warn)));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Envelope preview"));
        response
    }
}

pub(super) struct EnvelopeShape {
    pub(super) total_ms: f64,
    pub(super) points: [egui::Pos2; 5],
    pub(super) handles: [egui::Pos2; 4],
}

pub(super) fn envelope_shape(
    rect: Rect,
    attack_ms: f64,
    decay_ms: f64,
    sustain_percent: f64,
    release_ms: f64,
) -> EnvelopeShape {
    let attack = finite_time(attack_ms);
    let decay = finite_time(decay_ms);
    let release = finite_time(release_ms);
    let sustain = if sustain_percent.is_finite() {
        sustain_percent.clamp(0.0, 100.0) / 100.0
    } else {
        0.0
    };
    let moving = attack + decay + release;
    let pad = moving.max(1.0) * 0.35;
    let total = (moving + pad).max(1.0);
    let top = rect.top() + 4.0;
    let bottom = rect.bottom() - 4.0;
    let height = (bottom - top).max(1.0);
    let x = |time: f64| rect.left() + rect.width() * (time / total) as f32;
    let level_y = bottom - height * sustain as f32;
    let points = [
        pos2(rect.left(), bottom),
        pos2(x(attack), top),
        pos2(x(attack + decay), level_y),
        pos2(x(attack + decay + pad), level_y),
        pos2(rect.right(), bottom),
    ];
    let sustain_y = level_y;
    let handles = [
        pos2(x(attack), top),
        pos2(x(attack + decay), level_y),
        pos2(x(attack + decay + pad * 0.5), sustain_y),
        pos2(x(attack + decay + pad), sustain_y),
    ];
    EnvelopeShape {
        total_ms: total,
        points,
        handles,
    }
}

/// A draggable ADSR envelope: horizontal drags change the three times, a vertical drag changes
/// sustain.
///
/// The four handles are the attack peak, the decay endpoint, the middle of the sustain segment
/// and the start of the release segment. Dragging uses per-frame pointer deltas against the
/// graph scale captured when the drag began, so changing one segment never makes the other
/// handles jump or re-scales the pointer mid-drag. Shift makes a drag finer. A dragged value is
/// clamped to the node's declared ranges (`0..=5000 ms`, `0..=100 %`), so the control side can
/// send the result straight to an [`Envelope`](vn_audio::Envelope) parameter target.
pub struct EnvelopeEditor<'a> {
    attack_ms: &'a mut f64,
    decay_ms: &'a mut f64,
    sustain_percent: &'a mut f64,
    release_ms: &'a mut f64,
    height: f32,
}

impl<'a> EnvelopeEditor<'a> {
    /// An editor borrowing the four envelope values it changes.
    pub fn new(
        attack_ms: &'a mut f64,
        decay_ms: &'a mut f64,
        sustain_percent: &'a mut f64,
        release_ms: &'a mut f64,
    ) -> Self {
        Self {
            attack_ms,
            decay_ms,
            sustain_percent,
            release_ms,
            height: 88.0,
        }
    }

    /// The height of the plot.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.clamp(48.0, 320.0);
        self
    }

    /// Draw the envelope and apply any active handle drag.
    pub fn show(self, ui: &mut Ui) -> Response {
        let palette = theme::palette(ui.ctx());
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), self.height),
            Sense::click_and_drag(),
        );
        let plot_height = (rect.height() - 8.0).max(1.0);
        let pointer = ui.input(|input| input.pointer.interact_pos());
        let holding = response.dragged() || response.is_pointer_button_down_on();
        let mut shape = envelope_shape(
            rect,
            *self.attack_ms,
            *self.decay_ms,
            *self.sustain_percent,
            *self.release_ms,
        );
        let mut drag = if holding {
            ui.ctx()
                .memory(|memory| memory.data.get_temp::<EnvelopeDragState>(response.id))
        } else {
            ui.ctx()
                .memory_mut(|memory| memory.data.remove::<EnvelopeDragState>(response.id));
            None
        };
        if holding
            && drag.is_none()
            && let Some(handle) = pointer.and_then(|position| nearest_handle(&shape.handles, position, 22.0))
        {
            let state = EnvelopeDragState {
                handle,
                ms_per_pixel: shape.total_ms / f64::from(rect.width().max(1.0)),
                percent_per_pixel: 100.0 / f64::from(plot_height),
            };
            ui.ctx()
                .memory_mut(|memory| memory.data.insert_temp(response.id, state));
            drag = Some(state);
        }
        if let Some(state) = drag
            && response.dragged()
        {
            let fine = if ui.input(|input| input.modifiers.shift) {
                0.2
            } else {
                1.0
            };
            let delta = response.drag_delta();
            let time_delta = f64::from(delta.x) * state.ms_per_pixel * fine;
            match state.handle {
                0 => *self.attack_ms = (*self.attack_ms + time_delta).clamp(0.0, 5_000.0),
                1 => *self.decay_ms = (*self.decay_ms + time_delta).clamp(0.0, 5_000.0),
                2 => {
                    let percent_delta = f64::from(delta.y) * state.percent_per_pixel * fine;
                    *self.sustain_percent = (*self.sustain_percent - percent_delta).clamp(0.0, 100.0);
                }
                _ => *self.release_ms = (*self.release_ms - time_delta).clamp(0.0, 5_000.0),
            }
            shape = envelope_shape(
                rect,
                *self.attack_ms,
                *self.decay_ms,
                *self.sustain_percent,
                *self.release_ms,
            );
            ui.ctx().request_repaint();
        }

        let painter = ui.painter().with_clip_rect(rect);
        draw_graph_panel(&painter, rect, &palette);
        painter.add(Shape::line(shape.points.to_vec(), Stroke::new(1.7, palette.warn)));
        let hover_handle = pointer.and_then(|position| nearest_handle(&shape.handles, position, 22.0));
        let active_handle = drag.map(|state| state.handle);
        for (index, handle) in shape.handles.into_iter().enumerate() {
            let highlighted =
                active_handle == Some(index) || (active_handle.is_none() && hover_handle == Some(index));
            let radius = if highlighted { 5.5 } else { 4.5 };
            painter.circle_filled(handle, radius, palette.accent);
            painter.circle_stroke(handle, radius, Stroke::new(1.0, palette.surface));
        }
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Slider,
                true,
                format!(
                    "Envelope editor: {:.0} ms attack, {:.0} ms decay, {:.0}% sustain, {:.0} ms release",
                    *self.attack_ms, *self.decay_ms, *self.sustain_percent, *self.release_ms
                ),
            )
        });
        let cursor = if response.dragged() {
            CursorIcon::Grabbing
        } else if active_handle.is_some() || hover_handle.is_some() {
            CursorIcon::Grab
        } else {
            CursorIcon::Default
        };
        response.on_hover_cursor(cursor)
    }
}

#[derive(Clone, Copy)]
pub(super) struct EnvelopeDragState {
    handle: usize,
    ms_per_pixel: f64,
    percent_per_pixel: f64,
}

pub(super) fn nearest_handle(handles: &[Pos2; 4], pointer: Pos2, radius: f32) -> Option<usize> {
    handles
        .iter()
        .enumerate()
        .filter(|(_, handle)| handle.distance(pointer) <= radius)
        .min_by(|(_, left), (_, right)| left.distance(pointer).total_cmp(&right.distance(pointer)))
        .map(|(index, _)| index)
}

/// A small LFO shape preview.
pub struct LfoView {
    waveform: LfoWaveform,
    cycles: usize,
    depth_percent: f64,
    height: f32,
}

impl LfoView {
    /// A preview of `waveform`; the default draws two cycles at full depth.
    #[must_use]
    pub fn new(waveform: LfoWaveform) -> Self {
        Self {
            waveform,
            cycles: 2,
            depth_percent: 100.0,
            height: 40.0,
        }
    }

    /// How many cycles to draw. The default is two; sample-and-hold uses the cycle index.
    #[must_use]
    pub fn cycles(mut self, cycles: usize) -> Self {
        self.cycles = cycles.clamp(1, 16);
        self
    }

    /// Scale the waveform by a depth percentage.
    #[must_use]
    pub fn depth_percent(mut self, percent: f64) -> Self {
        self.depth_percent = percent.clamp(0.0, 100.0);
        self
    }

    /// The height of the plot.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.clamp(24.0, 240.0);
        self
    }

    /// Draw the preview.
    pub fn show(self, ui: &mut Ui) -> Response {
        let palette = theme::palette(ui.ctx());
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), self.height), Sense::hover());
        let painter = ui.painter().with_clip_rect(rect);
        draw_graph_panel(&painter, rect, &palette);
        let depth = self.depth_percent / 100.0;
        let points: Vec<f64> = (0..PLOT_POINTS)
            .map(|index| {
                let phase = self.cycles as f64 * index as f64 / (PLOT_POINTS - 1) as f64;
                self.waveform.preview(phase) * depth
            })
            .collect();
        draw_wave_points(&painter, rect, &points, palette.warn);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "LFO preview"));
        response
    }
}

/// An output oscilloscope over a borrowed slice of samples in `-1..=1`.
pub struct ScopeView<'a> {
    samples: &'a [f64],
    height: f32,
    bare: bool,
}

impl<'a> ScopeView<'a> {
    /// A scope over the samples.
    #[must_use]
    pub fn new(samples: &'a [f64]) -> Self {
        Self {
            samples,
            height: 72.0,
            bare: false,
        }
    }

    /// Draw only the trace, on the caller's surface.
    ///
    /// The instrument bar's output monitor draws its own surface, so a second card and a
    /// centred empty-state word there would read as a nested box. Without samples the bare
    /// scope paints the centre line, which is also the honest picture of a closed output.
    #[must_use]
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// The height of the plot.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.clamp(32.0, 320.0);
        self
    }

    /// Draw the scope.
    pub fn show(self, ui: &mut Ui) -> Response {
        let palette = theme::palette(ui.ctx());
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), self.height), Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Output scope"));
        let painter = ui.painter().with_clip_rect(rect);
        if !self.bare {
            draw_graph_panel(&painter, rect, &palette);
        }
        if self.samples.is_empty() {
            if self.bare {
                painter.hline(
                    rect.x_range(),
                    rect.center().y,
                    Stroke::new(1.0, palette.border_2),
                );
            } else {
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "No samples yet",
                    FontId::proportional(theme::CAPTION),
                    palette.text_4,
                );
            }
            return response;
        }
        let columns = rect.width().max(1.0).floor() as usize;
        let columns = columns.clamp(1, PLOT_POINTS * 2);
        let stride = self.samples.len().div_ceil(columns).max(1);
        let top = rect.top() + 2.0;
        let bottom = rect.bottom() - 2.0;
        let height = (bottom - top).max(1.0);
        let mut points = Vec::with_capacity(columns);
        for column in 0..columns {
            let start = column * stride;
            if start >= self.samples.len() {
                break;
            }
            let end = (start + stride).min(self.samples.len());
            let mut low = f64::INFINITY;
            let mut high = f64::NEG_INFINITY;
            for sample in &self.samples[start..end] {
                if sample.is_finite() {
                    low = low.min(*sample);
                    high = high.max(*sample);
                }
            }
            if !low.is_finite() || !high.is_finite() {
                continue;
            }
            let x = rect.left() + rect.width() * (column as f32 + 0.5) / columns as f32;
            points.push(pos2(x, sample_y(low, top, height)));
            points.push(pos2(x, sample_y(high, top, height)));
        }
        if !points.is_empty() {
            painter.add(Shape::line(points, Stroke::new(1.0, palette.accent)));
        }
        response
    }
}

/// A bar view of a step-sequencer pattern.
pub struct StepSequencerView<'a> {
    steps: &'a [f64],
    playhead: Option<usize>,
    height: f32,
}

impl<'a> StepSequencerView<'a> {
    /// A view of the step values, normally `0..=1`.
    #[must_use]
    pub fn new(steps: &'a [f64]) -> Self {
        Self {
            steps,
            playhead: None,
            height: 64.0,
        }
    }

    /// The step currently sounding, if a clock is running.
    #[must_use]
    pub fn playhead(mut self, playhead: usize) -> Self {
        self.playhead = Some(playhead);
        self
    }

    /// The height of the plot.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.clamp(24.0, 240.0);
        self
    }

    /// Draw the steps.
    pub fn show(self, ui: &mut Ui) -> Response {
        let palette = theme::palette(ui.ctx());
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), self.height), Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Step sequencer pattern"));
        let painter = ui.painter().with_clip_rect(rect);
        draw_graph_panel(&painter, rect, &palette);
        if self.steps.is_empty() {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "No steps yet",
                FontId::proportional(theme::CAPTION),
                palette.text_4,
            );
            return response;
        }
        let steps = &self.steps[..self.steps.len().min(64)];
        let gap = 2.0;
        let width = ((rect.width() - gap * (steps.len() as f32 - 1.0)) / steps.len() as f32).max(1.0);
        let top = rect.top() + 4.0;
        let height = (rect.height() - 15.0).max(1.0);
        for (index, step) in steps.iter().enumerate() {
            let value = if step.is_finite() {
                step.clamp(0.0, 1.0)
            } else {
                0.0
            } as f32;
            let x = rect.left() + (width + gap) * index as f32;
            let bar = Rect::from_min_size(
                pos2(x, top + height * (1.0 - value)),
                Vec2::new(width, (height * value).max(1.0)),
            );
            draw_step_bar(&painter, bar, self.playhead == Some(index), &palette);
        }
        draw_step_numbers(&painter, rect, steps.len(), &palette);
        response
    }
}

/// An editable bar view of a signed step-sequencer pattern.
///
/// The caller owns the step array. Clicking or dragging inside the plot writes the step under
/// the pointer to the vertical value at the pointer, in `-1..=1`. A value outside that range
/// is clamped; a non-finite value is shown as zero. The view returns whether it changed the
/// caller's array this frame.
pub struct StepSequencerEditor<'a> {
    steps: &'a mut [f64],
    playhead: Option<usize>,
    height: f32,
}

impl<'a> StepSequencerEditor<'a> {
    /// An editor over the caller's signed steps.
    #[must_use]
    pub fn new(steps: &'a mut [f64]) -> Self {
        Self {
            steps,
            playhead: None,
            height: 64.0,
        }
    }

    /// The step currently sounding, if the engine published one.
    #[must_use]
    pub fn playhead(mut self, playhead: usize) -> Self {
        self.playhead = Some(playhead);
        self
    }

    /// The height of the plot.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.clamp(24.0, 240.0);
        self
    }

    /// Draw and edit the steps.
    pub fn show(self, ui: &mut Ui) -> bool {
        let palette = theme::palette(ui.ctx());
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), self.height),
            Sense::click_and_drag(),
        );
        let step_count = self.steps.len().min(64);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Slider,
                true,
                format!("Step sequencer: {step_count} steps"),
            )
        });
        let cursor = if response.dragged() {
            CursorIcon::Grabbing
        } else {
            CursorIcon::ResizeVertical
        };
        let response = response.on_hover_cursor(cursor);
        let painter = ui.painter().with_clip_rect(rect);
        draw_graph_panel(&painter, rect, &palette);
        if self.steps.is_empty() {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "No steps yet",
                FontId::proportional(theme::CAPTION),
                palette.text_4,
            );
            return false;
        }
        let count = self.steps.len().min(64);
        let gap = 2.0;
        let width = ((rect.width() - gap * (count as f32 - 1.0)) / count as f32).max(1.0);
        let top = rect.top() + 4.0;
        let height = (rect.height() - 15.0).max(1.0);
        let mid = top + height * 0.5;
        painter.line_segment(
            [pos2(rect.left(), mid), pos2(rect.right(), mid)],
            Stroke::new(1.0, palette.border),
        );
        let mut changed = false;
        if (response.dragged() || response.clicked())
            && let Some(pointer) = response.interact_pointer_pos()
            && rect.contains(pointer)
        {
            let index = (((pointer.x - rect.left()) / (width + gap)).floor() as usize).min(count - 1);
            let value = ((mid - pointer.y) / (height * 0.5)).clamp(-1.0, 1.0) as f64;
            if self.steps[index] != value {
                self.steps[index] = value;
                changed = true;
            }
        }
        for (index, step) in self.steps.iter().take(count).enumerate() {
            let value = if step.is_finite() {
                step.clamp(-1.0, 1.0) as f32
            } else {
                0.0
            };
            let x = rect.left() + (width + gap) * index as f32;
            let bar_height = (height * 0.5 * value.abs()).max(1.0);
            let y = if value >= 0.0 { mid - bar_height } else { mid };
            let bar = Rect::from_min_size(pos2(x, y), Vec2::new(width, bar_height));
            draw_step_bar(&painter, bar, self.playhead == Some(index), &palette);
        }
        draw_step_numbers(&painter, rect, count, &palette);
        changed
    }
}
