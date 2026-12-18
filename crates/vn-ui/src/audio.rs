//! Pure audio-instrument views for the Audio page.
//!
//! These are control-side drawings, not processors. They take parameter values, borrowed
//! sample slices or a small row list and paint one frame with the kit's theme; they never
//! touch an audio device, an engine callback or a lock. A caller can draw the same values in
//! a headless test, and the audio render path remains exactly what `vn-audio` compiles.
//!
//! The module lives behind the `audio` feature, so a product that does not draw a synthesizer
//! does not compile `vn-audio` into its interface. The views deliberately depend on the
//! public, pure preview helpers in `vn-audio` rather than duplicating the waveform or filter
//! equations a second time.

use egui::{
    Align2, Color32, CursorIcon, FontId, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, Ui, Vec2, pos2,
};
use vn_audio::{
    FORMANT_BAND_COUNT, FORMANT_BAND_LEVEL, FORMANT_BAND_RESONANCE, FORMANT_BAND_TUNE, FORMANT_PARAMETERS,
    FormantTuning, LfoWaveform, ModulationTarget, OscWaveform, ParameterDescriptor, ParameterFormat,
    ParameterKind, ParameterScale, Waveform, filter_response_db_with, formant_bands, formant_response_db,
};

use crate::theme::{self, TextRole};

const PLOT_POINTS: usize = 192;
const DEFAULT_VIEW_HEIGHT: f32 = 64.0;

/// A rotary control with a label, value and a drag/keyboard gesture.
///
/// The knob owns no state: the caller's value is the state and the return value says whether
/// it moved this frame. Dragging vertically changes it, Shift makes the drag fine, the arrow
/// keys change it when focused and a supplied [`Knob::default_value`] is restored by a double
/// click. A logarithmic knob maps its range in log space; a non-positive range falls back to
/// linear so a bad descriptor cannot divide by zero.
pub struct Knob<'a> {
    label: &'a str,
    value: &'a mut f64,
    min: f64,
    max: f64,
    unit: &'a str,
    decimals: usize,
    display_value: Option<&'a str>,
    logarithmic: bool,
    size: f32,
    width: Option<f32>,
    display_label: Option<&'a str>,
    default_value: Option<f64>,
    enabled: bool,
    tone: KnobTone,
    modulation: Option<f64>,
    modulation_menu: Option<ModulationMenu<'a>>,
}

/// The colour family of a knob's value ring.
///
/// The mockup uses the accent ring for ordinary parameters and an amber ring for modulation
/// amounts and expression controls (cross modulation, feedback, resonance, envelope depth,
/// velocity). The tone changes only the ring; the dark dial, pointer and text stay shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KnobTone {
    /// The kit accent: the ordinary parameter ring.
    #[default]
    Accent,
    /// The warning/amber family used for modulation amounts and expression.
    Amber,
}

/// The translucent highlight a modulation destination paints behind its control.
///
/// Helm paints a highlight over every control a selected source reaches. This primitive is the
/// vn-core equivalent: the caller passes the signed depth of the route that reaches the control
/// and the control paints the highlight before its own content. The depth is clamped to
/// `-1..=1` for the fill strength; a non-finite depth paints nothing. Positive routes use the
/// accent colour, negative routes the warning colour. It paints only: it never changes a value,
/// reads an engine or allocates an event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModulationHighlight {
    depth: f64,
}

impl ModulationHighlight {
    /// A highlight for a route that reaches the control with `depth`.
    #[must_use]
    pub fn new(depth: f64) -> Self {
        Self { depth }
    }

    /// Whether this highlight paints anything.
    #[must_use]
    pub fn is_visible(self) -> bool {
        self.depth.is_finite()
    }

    /// Paint the highlight over a rectangular control.
    pub fn paint_rect(self, ui: &Ui, rect: Rect) {
        if !self.is_visible() {
            return;
        }
        let palette = theme::palette(ui.ctx());
        let (fill, stroke) = highlight_colours(self.depth, &palette);
        let painter = ui.painter();
        painter.rect_filled(rect, egui::CornerRadius::same(4), fill);
        painter.rect_stroke(
            rect,
            egui::CornerRadius::same(4),
            Stroke::new(1.0, stroke),
            egui::StrokeKind::Inside,
        );
    }

    /// Paint the highlight behind a circular control such as a knob.
    pub fn paint_ellipse(self, ui: &Ui, center: Pos2, radius: f32) {
        if !self.is_visible() || radius <= 0.0 {
            return;
        }
        let palette = theme::palette(ui.ctx());
        let (fill, stroke) = highlight_colours(self.depth, &palette);
        ui.painter().circle_filled(center, radius, fill);
        ui.painter()
            .circle_stroke(center, radius, Stroke::new(1.0, stroke));
    }
}

fn highlight_colours(depth: f64, palette: &theme::Palette) -> (Color32, Color32) {
    let depth = depth.clamp(-1.0, 1.0);
    let strength = depth.abs() as f32;
    let colour = if depth < 0.0 { palette.warn } else { palette.accent };
    let fill_alpha = (34.0 + 54.0 * strength).round() as u8;
    let stroke_alpha = (90.0 + 90.0 * strength).round() as u8;
    (
        Color32::from_rgba_unmultiplied(colour.r(), colour.g(), colour.b(), fill_alpha),
        Color32::from_rgba_unmultiplied(colour.r(), colour.g(), colour.b(), stroke_alpha),
    )
}

/// One action a control's modulation menu reported.
///
/// The kit never owns the route list. A menu item or a modulation drag queues one of these and
/// the page applies it to its routes after drawing, so the widget stays a pure view over the
/// caller's values and never prepares a graph or touches the engine.
#[derive(Debug, Clone, PartialEq)]
pub enum ModulationMenuAction {
    /// Connect the named source to the target.
    Connect {
        /// The destination control's engine target.
        target: ModulationTarget,
        /// The selected source's display label.
        source: String,
    },
    /// Remove the named source's route to the target.
    Disconnect {
        /// The destination control's engine target.
        target: ModulationTarget,
        /// The selected source's display label.
        source: String,
    },
    /// Remove every route that reaches the target.
    DisconnectAll {
        /// The destination control's engine target.
        target: ModulationTarget,
    },
    /// Add `delta` to the named source's route depth, creating the route when absent.
    Adjust {
        /// The destination control's engine target.
        target: ModulationTarget,
        /// The selected source's display label.
        source: String,
        /// The signed depth change in route units.
        delta: f64,
    },
    /// Arm MIDI learn for this control; the next controller change is assigned to it.
    LearnMidi {
        /// The control that waits for the next MIDI controller.
        target: ModulationTarget,
    },
}

/// The per-control modulation menu and badge for one modulatable control.
///
/// The caller supplies the selected source, whether it already reaches the control, how many
/// routes reach it and whether the pair may be connected. The widget paints a small badge when
/// any route reaches the control, offers connect/disconnect items in the right-click menu and
/// turns a drag into a depth adjustment while a compatible source is selected. It queues a
/// [`ModulationMenuAction`] instead of editing routes itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModulationMenu<'a> {
    target: ModulationTarget,
    source: Option<&'a str>,
    connected: bool,
    routes: usize,
    compatible: bool,
}

impl<'a> ModulationMenu<'a> {
    /// Describe the menu for `target` with the currently selected source.
    ///
    /// `connected` is whether the selected source already reaches the target, `routes` is the
    /// number of routes from every source, and `compatible` says whether a new route from the
    /// selected source to this target would be accepted by the page.
    #[must_use]
    pub fn new(
        target: ModulationTarget,
        source: Option<&'a str>,
        connected: bool,
        routes: usize,
        compatible: bool,
    ) -> Self {
        Self {
            target,
            source,
            connected,
            routes,
            compatible,
        }
    }
}

fn modulation_actions_id() -> egui::Id {
    egui::Id::unique("vn-ui-audio-modulation-actions")
}

fn queue_modulation_action(ui: &Ui, action: ModulationMenuAction) {
    ui.ctx().data_mut(|data| {
        data.get_temp_mut_or_default::<Vec<ModulationMenuAction>>(modulation_actions_id())
            .push(action);
    });
}

/// Take the modulation actions the controls queued since the last call.
///
/// The page calls this once after drawing its controls and applies each action to its route
/// list. Widgets never allocate a route, prepare a graph or touch the engine.
#[must_use]
pub fn take_modulation_menu_actions(ctx: &egui::Context) -> Vec<ModulationMenuAction> {
    ctx.data_mut(|data| {
        data.remove_temp::<Vec<ModulationMenuAction>>(modulation_actions_id())
            .unwrap_or_default()
    })
}

fn paint_modulation_badge(ui: &Ui, rect: Rect, menu: Option<ModulationMenu<'_>>) {
    let Some(menu) = menu else {
        return;
    };
    if menu.routes == 0 {
        return;
    }
    let palette = theme::palette(ui.ctx());
    let center = pos2(rect.right() - 5.0, rect.top() + 5.0);
    let fill = if menu.connected {
        palette.accent
    } else {
        palette.text_4
    };
    ui.painter().circle_filled(center, 3.0, fill);
    ui.painter()
        .circle_stroke(center, 3.0, Stroke::new(1.0, palette.surface));
}

fn modulation_badge_note(menu: Option<ModulationMenu<'_>>, selected_depth: Option<f64>) -> String {
    let Some(menu) = menu else {
        return String::new();
    };
    if menu.routes == 0 || selected_depth.is_some() {
        return String::new();
    }
    format!(
        " ({} modulation {})",
        menu.routes,
        if menu.routes == 1 { "route" } else { "routes" }
    )
}

fn modulation_menu_items(ui: &mut Ui, menu: ModulationMenu<'_>) {
    let target = menu.target.label();
    if let Some(source) = menu.source {
        if menu.connected {
            if ui.button(format!("Disconnect {source} from {target}")).clicked() {
                queue_modulation_action(
                    ui,
                    ModulationMenuAction::Disconnect {
                        target: menu.target,
                        source: source.to_owned(),
                    },
                );
                ui.close();
            }
        } else if menu.compatible {
            if ui.button(format!("Connect {source} to {target}")).clicked() {
                queue_modulation_action(
                    ui,
                    ModulationMenuAction::Connect {
                        target: menu.target,
                        source: source.to_owned(),
                    },
                );
                ui.close();
            }
        } else {
            ui.label(format!("{source} cannot modulate {target}."));
        }
    } else {
        ui.label("Select a modulation source first.");
    }
    if menu.routes > 0
        && ui
            .button(format!("Remove all modulation from {target}"))
            .clicked()
    {
        queue_modulation_action(ui, ModulationMenuAction::DisconnectAll { target: menu.target });
        ui.close();
    }
    ui.separator();
    if ui.button(format!("Learn MIDI Assignment for {target}")).clicked() {
        queue_modulation_action(ui, ModulationMenuAction::LearnMidi { target: menu.target });
        ui.close();
    }
}

/// The shared right-click menu for a parameter control.
///
/// It offers the per-control modulation items when a menu was attached and the reset item
/// when a finite default was supplied. The modulation items queue a [`ModulationMenuAction`];
/// the reset result is returned for the caller to apply to its own value.
fn control_popup(response: &Response, default: Option<f64>, menu: Option<ModulationMenu<'_>>) -> bool {
    let mut reset = false;
    response.context_menu(|ui| {
        if let Some(menu) = menu {
            modulation_menu_items(ui, menu);
            if default.is_some() {
                ui.separator();
            }
        }
        if default.is_some_and(|default| default.is_finite()) && ui.button("Reset to default").clicked() {
            reset = true;
            ui.close();
        }
    });
    reset
}

/// The right-click menu for a two-axis pad: one section per modulation target, then a reset.
fn xy_control_popup(
    response: &Response,
    x: Option<ModulationMenu<'_>>,
    y: Option<ModulationMenu<'_>>,
    default: Option<f64>,
) -> bool {
    let mut reset = false;
    response.context_menu(|ui| {
        let mut any = false;
        for menu in [x, y].into_iter().flatten() {
            modulation_menu_items(ui, menu);
            any = true;
        }
        if any && default.is_some() {
            ui.separator();
        }
        if default.is_some_and(|default| default.is_finite()) && ui.button("Reset to default").clicked() {
            reset = true;
            ui.close();
        }
    });
    reset
}

impl<'a> Knob<'a> {
    /// A knob over `min..=max` with no unit and no default-reset value.
    pub fn new(label: &'a str, value: &'a mut f64, min: f64, max: f64) -> Self {
        Self {
            label,
            value,
            min,
            max,
            unit: "",
            decimals: 0,
            display_value: None,
            logarithmic: false,
            size: 30.0,
            width: None,
            display_label: None,
            default_value: None,
            enabled: true,
            tone: KnobTone::Accent,
            modulation: None,
            modulation_menu: None,
        }
    }

    /// Bind a numeric parameter to its engine descriptor.
    ///
    /// The label, range, unit, decimal places, logarithmic scale and double-click default
    /// all come from the descriptor, so the page cannot drift from the engine's declared
    /// range. Use this for numeric descriptors; choice and switch parameters have their own
    /// controls.
    #[must_use]
    pub fn from_descriptor(descriptor: &'a ParameterDescriptor, value: &'a mut f64) -> Self {
        Self::new(descriptor.name, value, descriptor.min, descriptor.max)
            .unit(descriptor.unit)
            .decimals(usize::from(descriptor.precision))
            .logarithmic(descriptor.scale == ParameterScale::Logarithmic)
            .default_value(descriptor.default)
    }

    /// Replace the display label while keeping the descriptor's range and value text.
    #[must_use]
    pub fn label(mut self, label: &'a str) -> Self {
        self.label = label;
        self
    }

    /// Shorten the painted label while the full name stays in the tooltip and accessible label.
    #[must_use]
    pub fn short_label(mut self, label: &'a str) -> Self {
        self.display_label = Some(label);
        self
    }

    /// The unit appended to the value text, separated by a space.
    #[must_use]
    pub fn unit(mut self, unit: &'a str) -> Self {
        self.unit = unit;
        self
    }

    /// How many decimals the value text shows.
    #[must_use]
    pub fn decimals(mut self, decimals: usize) -> Self {
        self.decimals = decimals;
        self
    }

    /// Show a caller-provided value text, for a knob whose numeric value is an index into a
    /// named list. The range, drag/keyboard behaviour and accessible value still use the real
    /// number.
    #[must_use]
    pub fn display_value(mut self, text: &'a str) -> Self {
        self.display_value = Some(text);
        self
    }

    /// Map the range logarithmically. It is ignored when either bound is not positive.
    #[must_use]
    pub fn logarithmic(mut self, logarithmic: bool) -> Self {
        self.logarithmic = logarithmic;
        self
    }

    /// The diameter of the dial, before the label and value lines.
    #[must_use]
    pub fn size(mut self, size: f32) -> Self {
        self.size = size.clamp(24.0, 96.0);
        self
    }

    /// The preferred slot width, for dense rows where two knobs must share a sub-card.
    ///
    /// Without it the knob reserves at least its dial's 60 px label slot. The width is ignored
    /// when the row has less space, where the normal compact behaviour applies.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width.clamp(24.0, 240.0));
        self
    }

    /// The mockup's compact 25 px dial, for the top bar, LFO rows and step/arp controls.
    #[must_use]
    pub fn small(mut self) -> Self {
        self.size = 25.0;
        self
    }

    /// The colour family of the ring: accent for ordinary controls, amber for amounts.
    #[must_use]
    pub fn tone(mut self, tone: KnobTone) -> Self {
        self.tone = tone;
        self
    }

    /// An amber-ringed knob, the mockup's second knob type for modulation amounts.
    #[must_use]
    pub fn amber(self) -> Self {
        self.tone(KnobTone::Amber)
    }

    /// The value a double click restores.
    #[must_use]
    pub fn default_value(mut self, default: f64) -> Self {
        self.default_value = Some(default);
        self
    }

    /// Whether the knob accepts pointer and keyboard input.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Highlight the knob as a modulation destination with the signed route depth.
    ///
    /// `None` leaves the knob unhighlighted; a non-finite depth is ignored by the highlight.
    /// The value, range and accessible label are unchanged.
    #[must_use]
    pub fn modulation(mut self, depth: Option<f64>) -> Self {
        self.modulation = depth;
        self
    }

    /// Attach the per-control modulation menu, badge and drag gesture.
    ///
    /// While the menu names a compatible selected source, a drag adjusts that source's route
    /// depth instead of the knob's own value, a plain click connects it and a double click
    /// removes it. The right-click menu offers the same connect/disconnect items explicitly.
    #[must_use]
    pub fn modulation_menu(mut self, menu: ModulationMenu<'a>) -> Self {
        self.modulation_menu = Some(menu);
        self
    }

    /// Draw the knob and return whether the caller's value changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        if self.enabled {
            self.show_enabled(ui)
        } else {
            ui.add_enabled_ui(false, |ui| self.show_enabled(ui)).inner
        }
    }

    fn show_enabled(self, ui: &mut Ui) -> bool {
        let palette = theme::palette(ui.ctx());
        // A tight row absorbs the knob's margins before the wrapped layout pushes it to the
        // next line: first the top/side padding and label/value depth shrink, then the dial
        // steps down, never below the 24 px hit target.
        let normal_width = self.width.unwrap_or_else(|| self.size.max(48.0));
        let available = ui.available_width();
        let compact = available.is_finite() && available < normal_width;
        let width = if compact {
            available.clamp(24.0, normal_width)
        } else {
            normal_width
        };
        let top_pad = if compact { 1.0 } else { 2.0 };
        let label_depth = if compact { 20.0 } else { 24.0 };
        let dial_size = if compact {
            self.size.min((width - 4.0).max(24.0))
        } else {
            self.size
        };
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(width, dial_size + label_depth), Sense::click_and_drag());
        let start = *self.value;
        let mut value = if start.is_finite() {
            start.clamp(self.min, self.max)
        } else if self.min.is_finite() {
            self.min
        } else {
            0.0
        };
        let fine = if ui.input(|input| input.modifiers.shift) {
            0.2
        } else {
            1.0
        };
        let menu = self.modulation_menu;
        let modulating = menu.is_some_and(|menu| menu.source.is_some() && menu.compatible);
        let mut fraction = value_fraction(value, self.min, self.max, self.logarithmic);
        let mut changed = false;

        if response.dragged() {
            let delta = -f64::from(response.drag_delta().y) * fine / 160.0;
            if delta != 0.0 {
                if modulating {
                    if let Some(menu) = menu
                        && let Some(source) = menu.source
                    {
                        queue_modulation_action(
                            ui,
                            ModulationMenuAction::Adjust {
                                target: menu.target,
                                source: source.to_owned(),
                                delta,
                            },
                        );
                    }
                } else {
                    fraction = (fraction + delta).clamp(0.0, 1.0);
                    changed = true;
                }
            }
        }
        if response.double_clicked() {
            if modulating
                && let Some(menu) = menu
                && menu.connected
                && let Some(source) = menu.source
            {
                queue_modulation_action(
                    ui,
                    ModulationMenuAction::Disconnect {
                        target: menu.target,
                        source: source.to_owned(),
                    },
                );
            } else if let Some(default) = self.default_value {
                value = if default.is_finite() {
                    default.clamp(self.min, self.max)
                } else {
                    value
                };
                fraction = value_fraction(value, self.min, self.max, self.logarithmic);
                changed = true;
            }
        } else if response.clicked()
            && modulating
            && let Some(menu) = menu
            && !menu.connected
            && let Some(source) = menu.source
        {
            queue_modulation_action(
                ui,
                ModulationMenuAction::Connect {
                    target: menu.target,
                    source: source.to_owned(),
                },
            );
        }
        if response.has_focus() {
            let step = if fine < 1.0 { 0.002 } else { 0.01 };
            let up = ui.input(|input| {
                input.key_pressed(egui::Key::ArrowUp) || input.key_pressed(egui::Key::ArrowRight)
            });
            let down = ui.input(|input| {
                input.key_pressed(egui::Key::ArrowDown) || input.key_pressed(egui::Key::ArrowLeft)
            });
            if up {
                fraction = (fraction + step).clamp(0.0, 1.0);
                changed = true;
            }
            if down {
                fraction = (fraction - step).clamp(0.0, 1.0);
                changed = true;
            }
        }
        if changed {
            value = value_from_fraction(fraction, self.min, self.max, self.logarithmic);
        }
        *self.value = value;
        let text = self
            .display_value
            .map_or_else(|| value_text(value, self.decimals, self.unit), str::to_owned);
        let center = pos2(rect.center().x, rect.top() + top_pad + dial_size * 0.5);
        let radius = dial_size * 0.5;
        let painter = ui.painter().with_clip_rect(rect);
        if let Some(depth) = self.modulation {
            ModulationHighlight::new(depth).paint_ellipse(ui, center, radius + 4.0);
        }
        paint_modulation_badge(ui, rect, menu);
        let ring_colour = match self.tone {
            KnobTone::Accent => palette.accent,
            KnobTone::Amber => palette.warn,
        };
        let inset = if dial_size <= 27.0 { 3.0 } else { 4.0 };
        let start_angle = 135.0_f64.to_radians();
        let sweep = 270.0_f64.to_radians();
        let ring_radius = radius - inset * 0.5;
        draw_arc(
            &painter,
            center,
            ring_radius,
            start_angle,
            start_angle + sweep,
            Stroke::new(inset, palette.border_2),
        );
        draw_arc(
            &painter,
            center,
            ring_radius,
            start_angle,
            start_angle + sweep * fraction,
            Stroke::new(inset, ring_colour),
        );
        let dial_radius = (radius - inset).max(1.0);
        draw_radial_dial(
            &painter,
            center,
            dial_radius,
            palette.surface_3,
            palette.surface_2,
        );
        painter.circle_stroke(center, dial_radius, Stroke::new(1.0, palette.border_2));
        let angle = start_angle + sweep * fraction;
        // The mockup marks the direction with a small dot near the centre and a fixed centre
        // pin; there is no radial line. Keeping the same geometry preserves the 24 px hit target
        // and the existing drag/keyboard semantics.
        painter.circle_filled(center, 2.5, palette.border_2);
        let marker = pos2(
            center.x + dial_size * 0.38 * angle.cos() as f32,
            center.y + dial_size * 0.38 * angle.sin() as f32,
        );
        painter.circle_filled(marker, 2.0, ring_colour);

        let (label_font, value_font) = if compact {
            (
                FontId::new(6.5, egui::FontFamily::Proportional),
                FontId::new(7.5, egui::FontFamily::Monospace),
            )
        } else {
            (
                FontId::new(7.0, egui::FontFamily::Proportional),
                FontId::new(8.0, egui::FontFamily::Monospace),
            )
        };
        let label_gap = if compact { 1.0 } else { 2.0 };
        let value_gap = 1.0;
        let label = self.display_label.unwrap_or(self.label).to_uppercase();
        ui.painter().text(
            pos2(rect.center().x, rect.top() + top_pad + dial_size + label_gap),
            Align2::CENTER_TOP,
            &label,
            label_font,
            palette.text_3,
        );
        ui.painter().text(
            pos2(rect.center().x, rect.bottom() - value_gap),
            Align2::CENTER_BOTTOM,
            &text,
            value_font,
            palette.text,
        );
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }
        if response.clicked() {
            response.request_focus();
        }
        let reset = control_popup(&response, self.default_value, menu);
        if reset && let Some(default) = self.default_value {
            *self.value = default.clamp(self.min, self.max);
            changed = true;
        }
        let modulation_note = self
            .modulation
            .filter(|depth| depth.is_finite())
            .map_or_else(String::new, |depth| format!(" (modulated {depth:+.2})"));
        let badge_note = modulation_badge_note(menu, self.modulation);
        response.widget_info(|| {
            egui::WidgetInfo::slider(
                true,
                value,
                format!("{}: {text}{modulation_note}{badge_note}", self.label),
            )
        });
        response.on_hover_text(format!("{}: {text}{modulation_note}{badge_note}", self.label));
        changed
    }
}

/// A choice control bound to an engine parameter descriptor.
///
/// The choices and the selected label come from the descriptor. The caller owns the value;
/// the widget returns whether the selection changed. A descriptor that is not a choice, or
/// has no labelled choices, draws nothing and returns `false`.
pub struct ParameterSelector<'a> {
    descriptor: &'a ParameterDescriptor,
    value: &'a mut f64,
    salt: &'a str,
    enabled: bool,
    width: f32,
}

impl<'a> ParameterSelector<'a> {
    /// Bind a choice descriptor to the caller's value.
    #[must_use]
    pub fn from_descriptor(descriptor: &'a ParameterDescriptor, value: &'a mut f64, salt: &'a str) -> Self {
        Self {
            descriptor,
            value,
            salt,
            enabled: true,
            width: 120.0,
        }
    }

    /// The widest the closed selector may be, in pixels.
    ///
    /// The mockup's selectors are compact inline controls rather than full-card fields. The
    /// caller can ask for a narrower one for a dense row; the control never exceeds the
    /// available width.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = width.clamp(64.0, 320.0);
        self
    }

    /// Whether the selector accepts pointer and keyboard input.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Draw the selected value and its open list; return whether the selection changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        if self.enabled {
            self.show_enabled(ui)
        } else {
            ui.add_enabled_ui(false, |ui| self.show_enabled(ui)).inner
        }
    }

    fn show_enabled(self, ui: &mut Ui) -> bool {
        if self.descriptor.kind != ParameterKind::Choice || self.descriptor.choices.is_empty() {
            return false;
        }
        let theme = theme::theme(ui.ctx());
        let palette = theme.palette;
        let selected_text = self
            .descriptor
            .choices
            .iter()
            .find(|choice| (choice.value - *self.value).abs() < 1e-9)
            .map_or("", |choice| choice.label);
        let mut changed = false;
        ui.scope(|ui| {
            let visuals = &mut ui.style_mut().visuals;
            visuals.window_fill = palette.surface;
            visuals.window_stroke = Stroke::new(1.0, palette.border);
            visuals.window_corner_radius = egui::CornerRadius::same(2);
            visuals.menu_corner_radius = egui::CornerRadius::same(2);
            visuals.selection.bg_fill = palette.accent_bg;
            visuals.selection.stroke = Stroke::new(1.0, palette.accent_border);
            let widgets = &mut visuals.widgets;
            for widget in [
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
                &mut widgets.open,
            ] {
                widget.weak_bg_fill = palette.surface_3;
                widget.bg_fill = palette.surface_3;
                widget.bg_stroke = Stroke::new(1.0, palette.border_2);
                widget.fg_stroke = Stroke::new(1.0, palette.text_2);
                widget.corner_radius = egui::CornerRadius::same(2);
            }
            for widget in [&mut widgets.hovered, &mut widgets.active, &mut widgets.open] {
                widget.weak_bg_fill = palette.accent_bg;
                widget.bg_fill = palette.accent_bg;
                widget.bg_stroke = Stroke::new(1.0, palette.accent_border);
                widget.fg_stroke = Stroke::new(1.0, palette.text);
            }
            let combo_id = ui.make_persistent_id(self.salt);
            let interaction = egui::ComboBox::from_id_salt(self.salt)
                .width(ui.available_width().min(self.width))
                .truncate()
                .selected_text(RichText::new(selected_text).size(9.5).color(palette.text_2))
                .show_ui(ui, |ui| {
                    for choice in self.descriptor.choices {
                        changed |= ui
                            .selectable_value(
                                self.value,
                                choice.value,
                                RichText::new(choice.label).size(9.5).color(palette.text_2),
                            )
                            .changed();
                    }
                });
            let response = interaction.response;
            if response.clicked() {
                response.request_focus();
            }
            if ui.is_enabled() && response.has_focus() && !egui::ComboBox::is_open(ui.ctx(), combo_id) {
                let len = self.descriptor.choices.len();
                let current = self
                    .descriptor
                    .choices
                    .iter()
                    .position(|choice| (choice.value - *self.value).abs() < 1e-9)
                    .unwrap_or(0);
                let mut target = None;
                ui.input(|input| {
                    if input.key_pressed(egui::Key::ArrowDown) || input.key_pressed(egui::Key::ArrowRight) {
                        target = Some((current + 1) % len);
                    }
                    if input.key_pressed(egui::Key::ArrowUp) || input.key_pressed(egui::Key::ArrowLeft) {
                        target = Some((current + len - 1) % len);
                    }
                    if input.key_pressed(egui::Key::Home) {
                        target = Some(0);
                    }
                    if input.key_pressed(egui::Key::End) {
                        target = Some(len - 1);
                    }
                });
                if let Some(index) = target
                    && let Some(choice) = self.descriptor.choices.get(index)
                    && (choice.value - *self.value).abs() > 1e-9
                {
                    *self.value = choice.value;
                    changed = true;
                }
            }
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::ComboBox,
                    true,
                    format!("{}: {selected_text}", self.descriptor.name),
                )
            });
        });
        changed
    }
}

/// A choice control that cycles instead of opening a list.
///
/// Helm's waveform selectors use a two-gesture button: a primary click advances to the next
/// choice and a secondary click goes back, wrapping at both ends. The selected label and the
/// choices still come from the engine descriptor; the caller owns the value and the widget
/// returns whether it changed. A descriptor that is not a choice, or has no labelled choices,
/// draws nothing and returns `false`.
pub struct ParameterCycler<'a> {
    descriptor: &'a ParameterDescriptor,
    value: &'a mut f64,
    salt: &'a str,
    enabled: bool,
    width: f32,
}

impl<'a> ParameterCycler<'a> {
    /// Bind a choice descriptor to the caller's value.
    #[must_use]
    pub fn from_descriptor(descriptor: &'a ParameterDescriptor, value: &'a mut f64, salt: &'a str) -> Self {
        Self {
            descriptor,
            value,
            salt,
            enabled: true,
            width: 96.0,
        }
    }

    /// The widest the button may be, in pixels.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = width.clamp(64.0, 320.0);
        self
    }

    /// Whether the button accepts pointer and keyboard input.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Draw the current choice and return whether it changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        if self.enabled {
            self.show_enabled(ui)
        } else {
            ui.add_enabled_ui(false, |ui| self.show_enabled(ui)).inner
        }
    }

    fn show_enabled(self, ui: &mut Ui) -> bool {
        if self.descriptor.kind != ParameterKind::Choice || self.descriptor.choices.is_empty() {
            return false;
        }
        let palette = theme::palette(ui.ctx());
        let len = self.descriptor.choices.len();
        let mut current = self
            .descriptor
            .choices
            .iter()
            .position(|choice| (choice.value - *self.value).abs() < 1e-9)
            .unwrap_or(0);
        let width = ui.available_width().min(self.width).max(0.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 18.0), Sense::hover());
        let response = ui.interact(rect, ui.make_persistent_id(self.salt), Sense::click());
        let hovered = response.hovered() || response.has_focus();
        let fill = if hovered {
            palette.accent_bg
        } else {
            palette.surface_3
        };
        let stroke = if hovered {
            palette.accent_border
        } else {
            palette.border_2
        };
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, egui::CornerRadius::same(2), fill);
        painter.rect_stroke(
            rect,
            egui::CornerRadius::same(2),
            Stroke::new(1.0, stroke),
            egui::StrokeKind::Inside,
        );
        let selected = self.descriptor.choices[current].label;
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            selected,
            FontId::new(9.5, egui::FontFamily::Monospace),
            palette.text_2,
        );
        let mut changed = false;
        if ui.is_enabled() {
            let mut target = None;
            if response.clicked() {
                target = Some((current + 1) % len);
                response.request_focus();
            } else if response.secondary_clicked() {
                target = Some((current + len - 1) % len);
                response.request_focus();
            }
            if response.has_focus() {
                ui.input(|input| {
                    if input.key_pressed(egui::Key::ArrowRight) || input.key_pressed(egui::Key::ArrowDown) {
                        target = Some((current + 1) % len);
                    }
                    if input.key_pressed(egui::Key::ArrowLeft) || input.key_pressed(egui::Key::ArrowUp) {
                        target = Some((current + len - 1) % len);
                    }
                    if input.key_pressed(egui::Key::Home) {
                        target = Some(0);
                    }
                    if input.key_pressed(egui::Key::End) {
                        target = Some(len - 1);
                    }
                });
            }
            if let Some(index) = target
                && let Some(choice) = self.descriptor.choices.get(index)
                && (choice.value - *self.value).abs() > 1e-9
            {
                *self.value = choice.value;
                current = index;
                changed = true;
            }
        }
        let shown = self.descriptor.choices[current].label;
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::ComboBox,
                true,
                format!("{}: {shown}", self.descriptor.name),
            )
        });
        response.on_hover_text(format!(
            "{}: {shown} - click for the next choice, right-click for the previous",
            self.descriptor.name
        ));
        changed
    }
}

/// A binary control bound to an engine parameter descriptor.
///
/// The switch label comes from the descriptor and the caller owns the state. A descriptor
/// that is not a switch draws nothing and returns `false`.
pub struct ParameterSwitch<'a> {
    descriptor: &'a ParameterDescriptor,
    on: &'a mut bool,
    enabled: bool,
}

impl<'a> ParameterSwitch<'a> {
    /// Bind a switch descriptor to the caller's state.
    #[must_use]
    pub fn from_descriptor(descriptor: &'a ParameterDescriptor, on: &'a mut bool) -> Self {
        Self {
            descriptor,
            on,
            enabled: true,
        }
    }

    /// Whether the switch accepts pointer input.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Draw the switch and return whether it toggled.
    pub fn show(self, ui: &mut Ui) -> bool {
        if self.enabled {
            self.show_enabled(ui)
        } else {
            ui.add_enabled_ui(false, |ui| self.show_enabled(ui)).inner
        }
    }

    fn show_enabled(self, ui: &mut Ui) -> bool {
        if self.descriptor.kind != ParameterKind::Switch {
            return false;
        }
        let clicked = crate::widgets::switch(ui, *self.on, self.descriptor.name);
        if clicked {
            *self.on = !*self.on;
        }
        clicked
    }
}

/// A horizontal control bound to an engine parameter descriptor.
///
/// The label, range, unit, precision, logarithmic scale and pan formatting come from the
/// descriptor. The caller owns the value; the widget returns whether it changed. A pan
/// parameter uses the centred L/R presentation instead of a plain range.
pub struct ParameterSlider<'a> {
    descriptor: &'a ParameterDescriptor,
    value: &'a mut f64,
    enabled: bool,
}

impl<'a> ParameterSlider<'a> {
    /// Bind a numeric descriptor to the caller's value.
    #[must_use]
    pub fn from_descriptor(descriptor: &'a ParameterDescriptor, value: &'a mut f64) -> Self {
        Self {
            descriptor,
            value,
            enabled: true,
        }
    }

    /// Whether the slider accepts pointer and keyboard input.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Draw the parameter and return whether the value changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        if self.enabled {
            self.show_enabled(ui)
        } else {
            ui.add_enabled_ui(false, |ui| self.show_enabled(ui)).inner
        }
    }

    fn show_enabled(self, ui: &mut Ui) -> bool {
        if self.descriptor.kind != ParameterKind::Number {
            return false;
        }
        if self.descriptor.format == ParameterFormat::Pan {
            return pan_slider(ui, self.descriptor, self.value);
        }
        let suffix = if self.descriptor.unit.is_empty() {
            String::new()
        } else {
            format!(" {}", self.descriptor.unit)
        };
        let decimals = usize::from(self.descriptor.precision);
        match self.descriptor.scale {
            ParameterScale::Linear => crate::widgets::slider_f64_with_default(
                ui,
                self.descriptor.name,
                self.value,
                self.descriptor.min,
                self.descriptor.max,
                &suffix,
                decimals,
                self.descriptor.default,
            ),
            ParameterScale::Logarithmic => crate::widgets::slider_log_f64_with_default(
                ui,
                self.descriptor.name,
                self.value,
                self.descriptor.min,
                self.descriptor.max,
                &suffix,
                decimals,
                self.descriptor.default,
            ),
        }
    }
}

/// A compact horizontal text slider bound to an engine parameter descriptor.
///
/// Helm presents some numeric controls as text sliders rather than knobs. This is the vn-core
/// equivalent: the descriptor supplies the label, range, precision, unit and logarithmic scale;
/// the value is shown as text above a thin track. The caller owns the value and gets whether it
/// moved. A non-finite value reads as the descriptor default clamped to the range, and dragging
/// or the arrow keys clamp to the descriptor bounds. A non-positive range draws nothing.
pub struct TextSlider<'a> {
    descriptor: &'a ParameterDescriptor,
    value: &'a mut f64,
    width: f32,
    display_label: Option<&'a str>,
    stacked: bool,
    compact: bool,
    enabled: bool,
    modulation: Option<f64>,
    modulation_menu: Option<ModulationMenu<'a>>,
}

impl<'a> TextSlider<'a> {
    /// Bind a numeric descriptor to the caller's value.
    #[must_use]
    pub fn from_descriptor(descriptor: &'a ParameterDescriptor, value: &'a mut f64) -> Self {
        Self {
            descriptor,
            value,
            width: 138.0,
            display_label: None,
            stacked: false,
            compact: false,
            enabled: true,
            modulation: None,
            modulation_menu: None,
        }
    }

    /// Shorten the painted label while the full name stays in the tooltip and accessible label.
    #[must_use]
    pub fn short_label(mut self, label: &'a str) -> Self {
        self.display_label = Some(label);
        self
    }

    /// The widest the control may be, in pixels; it never exceeds the available width.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = width.clamp(48.0, 320.0);
        self
    }

    /// Draw one dense envelope-bar row: the label at left, a thin amber fill and the value at
    /// right, matching the Signal Deck's A/D/S/R rows. Dragging, reset, focus and modulation
    /// gestures remain available on the row.
    #[must_use]
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    /// Stack the label, track and value for a narrow cell beside another knob.
    #[must_use]
    pub fn stacked(mut self) -> Self {
        self.stacked = true;
        self
    }

    /// Highlight the slider as a modulation destination with the signed route depth.
    #[must_use]
    pub fn modulation(mut self, depth: Option<f64>) -> Self {
        self.modulation = depth;
        self
    }

    /// Attach the per-control modulation menu, badge and drag gesture.
    ///
    /// The gesture rules match the knob: while a compatible source is selected, a vertical drag
    /// adjusts that source's route depth, a plain click connects it, a double click removes it
    /// and the right-click menu offers the same items plus reset.
    #[must_use]
    pub fn modulation_menu(mut self, menu: ModulationMenu<'a>) -> Self {
        self.modulation_menu = Some(menu);
        self
    }

    /// Whether the slider accepts pointer and keyboard input.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Draw the slider and return whether the value changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        if self.enabled {
            self.show_enabled(ui)
        } else {
            ui.add_enabled_ui(false, |ui| self.show_enabled(ui)).inner
        }
    }

    fn show_enabled(self, ui: &mut Ui) -> bool {
        if self.descriptor.kind != ParameterKind::Number {
            return false;
        }
        let min = self.descriptor.min;
        let max = self.descriptor.max;
        let span = max - min;
        if !span.is_finite() || span <= 0.0 {
            return false;
        }
        let palette = theme::palette(ui.ctx());
        let width = if ui.available_width().is_finite() {
            ui.available_width().clamp(24.0, self.width)
        } else {
            self.width
        };
        let height = if self.compact {
            14.0
        } else if self.stacked {
            42.0
        } else {
            30.0
        };
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click_and_drag());
        let start = *self.value;
        let mut value = if start.is_finite() {
            start.clamp(min, max)
        } else {
            self.descriptor.default.clamp(min, max)
        };
        let logarithmic = self.descriptor.scale == ParameterScale::Logarithmic;
        let mut fraction = value_fraction(value, min, max, logarithmic);
        let mut changed = false;
        let track = if self.compact {
            let left = rect.left() + 32.0;
            let right = (rect.right() - 48.0).max(left + 4.0);
            Rect::from_min_max(
                pos2(left, rect.center().y - 2.0),
                pos2(right, rect.center().y + 2.0),
            )
        } else {
            Rect::from_min_max(
                pos2(
                    rect.left() + 2.0,
                    rect.top() + if self.stacked { 18.0 } else { 20.0 },
                ),
                pos2(
                    rect.right() - 2.0,
                    rect.top() + if self.stacked { 24.0 } else { 26.0 },
                ),
            )
        };
        let menu = self.modulation_menu;
        let modulating = menu.is_some_and(|menu| menu.source.is_some() && menu.compatible);
        if modulating && response.dragged() {
            let delta = -f64::from(response.drag_delta().y) / 120.0;
            if delta != 0.0
                && let Some(menu) = menu
                && let Some(source) = menu.source
            {
                queue_modulation_action(
                    ui,
                    ModulationMenuAction::Adjust {
                        target: menu.target,
                        source: source.to_owned(),
                        delta,
                    },
                );
            }
        }
        if !modulating
            && (response.clicked() || response.dragged())
            && let Some(pointer) = response.interact_pointer_pos()
        {
            fraction = f64::from(((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0));
            changed = true;
        }
        if response.has_focus() {
            let step = if ui.input(|input| input.modifiers.shift) {
                0.002
            } else {
                0.01
            };
            let delta = ui.input(|input| {
                f64::from(
                    i32::from(input.key_pressed(egui::Key::ArrowRight))
                        - i32::from(input.key_pressed(egui::Key::ArrowLeft)),
                ) * step
            });
            if delta != 0.0 {
                fraction = (fraction + delta).clamp(0.0, 1.0);
                changed = true;
            }
        }
        if response.double_clicked() {
            if modulating
                && let Some(menu) = menu
                && menu.connected
                && let Some(source) = menu.source
            {
                queue_modulation_action(
                    ui,
                    ModulationMenuAction::Disconnect {
                        target: menu.target,
                        source: source.to_owned(),
                    },
                );
            } else if self.descriptor.default.is_finite() {
                value = self.descriptor.default.clamp(min, max);
                fraction = value_fraction(value, min, max, logarithmic);
                changed = true;
            }
        } else if response.clicked()
            && modulating
            && let Some(menu) = menu
            && !menu.connected
            && let Some(source) = menu.source
        {
            queue_modulation_action(
                ui,
                ModulationMenuAction::Connect {
                    target: menu.target,
                    source: source.to_owned(),
                },
            );
        }
        let reset = control_popup(&response, Some(self.descriptor.default), menu);
        if reset && self.descriptor.default.is_finite() {
            value = self.descriptor.default.clamp(min, max);
            fraction = value_fraction(value, min, max, logarithmic);
            changed = true;
        }
        if changed {
            value = value_from_fraction(fraction, min, max, logarithmic);
        }
        *self.value = value;
        let text = value_text(
            value,
            usize::from(self.descriptor.precision),
            self.descriptor.unit,
        );
        let painter = ui.painter().with_clip_rect(rect);
        if let Some(depth) = self.modulation {
            ModulationHighlight::new(depth).paint_rect(ui, rect.shrink(1.0));
        }
        paint_modulation_badge(ui, rect, menu);
        let label = if self.compact {
            self.display_label.unwrap_or(self.descriptor.name).to_uppercase()
        } else {
            self.display_label.unwrap_or(self.descriptor.name).to_owned()
        };
        if self.compact {
            painter.text(
                pos2(rect.left(), rect.center().y),
                Align2::LEFT_CENTER,
                &label,
                FontId::new(6.5, egui::FontFamily::Proportional),
                palette.text_3,
            );
            painter.text(
                pos2(rect.right() - 2.0, rect.center().y),
                Align2::RIGHT_CENTER,
                &text,
                FontId::new(7.5, egui::FontFamily::Monospace),
                palette.text_2,
            );
        } else if self.stacked {
            painter.text(
                pos2(rect.center().x, rect.top() + 1.0),
                Align2::CENTER_TOP,
                &label,
                FontId::new(8.0, egui::FontFamily::Monospace),
                palette.text_3,
            );
            painter.text(
                pos2(rect.center().x, rect.bottom() - 1.0),
                Align2::CENTER_BOTTOM,
                &text,
                FontId::new(8.0, egui::FontFamily::Monospace),
                palette.text_2,
            );
        } else {
            painter.text(
                pos2(rect.left(), rect.top() + 1.0),
                Align2::LEFT_TOP,
                &label,
                FontId::new(8.5, egui::FontFamily::Monospace),
                palette.text_3,
            );
            painter.text(
                pos2(rect.right(), rect.top() + 1.0),
                Align2::RIGHT_TOP,
                &text,
                FontId::new(8.5, egui::FontFamily::Monospace),
                palette.text_2,
            );
        }
        painter.rect_filled(track, egui::CornerRadius::same(2), palette.border);
        let handle_x = track.left() + track.width() * fraction as f32;
        if fraction > 0.0 {
            painter.rect_filled(
                Rect::from_min_max(track.min, pos2(handle_x, track.max.y)),
                egui::CornerRadius::same(2),
                if self.compact {
                    palette.warn
                } else {
                    palette.accent
                },
            );
        }
        if !self.compact {
            painter.circle_filled(pos2(handle_x, track.center().y), 5.0, palette.text);
            painter.circle_stroke(
                pos2(handle_x, track.center().y),
                5.0,
                Stroke::new(1.0, palette.accent_2),
            );
        }
        if response.clicked() {
            response.request_focus();
        }
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        let note = modulation_suffix(self.modulation);
        let badge_note = modulation_badge_note(menu, self.modulation);
        response.widget_info(|| {
            egui::WidgetInfo::slider(
                true,
                value,
                format!("{}: {text}{note}{badge_note}", self.descriptor.name),
            )
        });
        response.on_hover_text(format!("{}: {text}{note}{badge_note}", self.descriptor.name));
        changed
    }
}

/// A compact signed strip for one modulation route depth.
///
/// Helm uses a miniature slider for each matrix route. The descriptor supplies the range and
/// precision, the label is optional (the page names it `Depth`), and the strip fills from a
/// centre mark so the sign is readable. Dragging, the arrow keys and a double click follow the
/// same conventions as the knob; a non-finite depth reads as the descriptor default (zero for a
/// route), and the value is clamped to the descriptor range. The value is painted with an
/// explicit sign and exposed as an accessible slider.
pub struct ModulationSlider<'a> {
    descriptor: &'a ParameterDescriptor,
    value: &'a mut f64,
    label: Option<&'a str>,
    width: f32,
    enabled: bool,
}

impl<'a> ModulationSlider<'a> {
    /// Bind a route-depth descriptor to the caller's value.
    #[must_use]
    pub fn from_descriptor(descriptor: &'a ParameterDescriptor, value: &'a mut f64) -> Self {
        Self {
            descriptor,
            value,
            label: None,
            width: 132.0,
            enabled: true,
        }
    }

    /// Replace the strip's label while keeping the descriptor's range, precision and name for
    /// the tooltip and accessibility.
    #[must_use]
    pub fn label(mut self, label: &'a str) -> Self {
        self.label = Some(label);
        self
    }

    /// The widest the strip may be, in pixels; it never exceeds the available width.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = width.clamp(48.0, 320.0);
        self
    }

    /// Whether the strip accepts pointer and keyboard input.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Draw the strip and return whether the depth changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        if self.enabled {
            self.show_enabled(ui)
        } else {
            ui.add_enabled_ui(false, |ui| self.show_enabled(ui)).inner
        }
    }

    fn show_enabled(self, ui: &mut Ui) -> bool {
        if self.descriptor.kind != ParameterKind::Number {
            return false;
        }
        let min = self.descriptor.min;
        let max = self.descriptor.max;
        let span = max - min;
        if !span.is_finite() || span <= 0.0 {
            return false;
        }
        let palette = theme::palette(ui.ctx());
        let width = if ui.available_width().is_finite() {
            ui.available_width().clamp(24.0, self.width)
        } else {
            self.width
        };
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::click_and_drag());
        let start = *self.value;
        let mut value = if start.is_finite() {
            start.clamp(min, max)
        } else {
            self.descriptor.default.clamp(min, max)
        };
        let mut changed = false;
        let track = Rect::from_min_max(
            pos2(rect.left() + 2.0, rect.top() + 16.0),
            pos2(rect.right() - 2.0, rect.top() + 22.0),
        );
        if (response.clicked() || response.dragged())
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let fraction = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0);
            value = min + f64::from(fraction) * span;
            changed = true;
        }
        if response.has_focus() {
            let step = span / 100.0;
            let delta = ui.input(|input| {
                f64::from(
                    i32::from(
                        input.key_pressed(egui::Key::ArrowRight) || input.key_pressed(egui::Key::ArrowUp),
                    ) - i32::from(
                        input.key_pressed(egui::Key::ArrowLeft) || input.key_pressed(egui::Key::ArrowDown),
                    ),
                )
            });
            if delta != 0.0 {
                value = (value + delta * step).clamp(min, max);
                changed = true;
            }
            if ui.input(|input| input.key_pressed(egui::Key::Home)) {
                value = min;
                changed = true;
            }
            if ui.input(|input| input.key_pressed(egui::Key::End)) {
                value = max;
                changed = true;
            }
        }
        if response.double_clicked() && self.descriptor.default.is_finite() {
            value = self.descriptor.default.clamp(min, max);
            changed = true;
        }
        *self.value = value;
        let decimals = usize::from(self.descriptor.precision);
        let shown = format!("{value:+.*}", decimals);
        let name = self.label.unwrap_or(self.descriptor.name);
        let painter = ui.painter().with_clip_rect(rect);
        painter.text(
            pos2(rect.left(), rect.top() + 1.0),
            Align2::LEFT_TOP,
            name,
            FontId::new(8.5, egui::FontFamily::Monospace),
            palette.text_3,
        );
        painter.text(
            pos2(rect.right(), rect.top() + 1.0),
            Align2::RIGHT_TOP,
            &shown,
            FontId::new(8.5, egui::FontFamily::Monospace),
            palette.text_2,
        );
        painter.rect_filled(track, egui::CornerRadius::same(3), palette.border);
        let fraction = ((value - min) / span).clamp(0.0, 1.0) as f32;
        let zero_fraction = ((0.0 - min) / span).clamp(0.0, 1.0) as f32;
        let zero_x = track.left() + track.width() * zero_fraction;
        painter.line_segment(
            [
                pos2(zero_x, track.top() - 2.0),
                pos2(zero_x, track.bottom() + 2.0),
            ],
            Stroke::new(1.0, palette.border_2),
        );
        let handle_x = track.left() + track.width() * fraction;
        let colour = if value < 0.0 { palette.warn } else { palette.accent };
        painter.rect_filled(
            Rect::from_min_max(
                pos2(zero_x.min(handle_x), track.top()),
                pos2(zero_x.max(handle_x), track.bottom()),
            ),
            egui::CornerRadius::same(3),
            colour,
        );
        painter.circle_filled(pos2(handle_x, track.center().y), 4.5, palette.text);
        painter.circle_stroke(pos2(handle_x, track.center().y), 4.5, Stroke::new(1.0, colour));
        if response.clicked() {
            response.request_focus();
        }
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        response.widget_info(|| {
            egui::WidgetInfo::slider(true, value, format!("{}: {shown}", self.descriptor.name))
        });
        response.on_hover_text(format!("{}: {shown}", self.descriptor.name));
        changed
    }
}

fn modulation_suffix(depth: Option<f64>) -> String {
    depth
        .filter(|depth| depth.is_finite())
        .map_or_else(String::new, |depth| format!(" (modulated {depth:+.2})"))
}

fn pan_slider(ui: &mut Ui, description: &ParameterDescriptor, value: &mut f64) -> bool {
    let palette = theme::palette(ui.ctx());
    let mut changed = false;
    if !value.is_finite() {
        *value = description.default;
    }
    let min = description.min;
    let max = description.max;
    let span = max - min;
    if !span.is_finite() || span <= 0.0 {
        return false;
    }
    let width = ui.available_width().max(120.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 52.0), Sense::click_and_drag());
    ui.painter().text(
        pos2(rect.left(), rect.top() + 1.0),
        Align2::LEFT_TOP,
        description.name,
        FontId::proportional(theme::BODY_SMALL),
        palette.text_2,
    );
    let value_text = pan_text(*value);
    let value_galley = ui.painter().layout_no_wrap(
        value_text.clone(),
        FontId::new(theme::CAPTION, egui::FontFamily::Monospace),
        palette.accent,
    );
    let badge_width = value_galley.size().x + 18.0;
    let badge = Rect::from_min_size(
        pos2(rect.right() - badge_width, rect.top() - 1.0),
        Vec2::new(badge_width, 21.0),
    );
    ui.painter()
        .rect_filled(badge, theme::radius_small(), palette.accent_bg);
    ui.painter().galley(
        pos2(
            badge.center().x - value_galley.size().x / 2.0,
            badge.center().y - value_galley.size().y / 2.0,
        ),
        value_galley,
        palette.accent,
    );

    let track_y = rect.top() + 33.0;
    let track = Rect::from_min_max(
        pos2(rect.left() + 2.0, track_y - 3.0),
        pos2(rect.right() - 2.0, track_y + 3.0),
    );
    let fraction = (((*value).clamp(min, max) - min) / span).clamp(0.0, 1.0) as f32;
    let center_x = track.left() + track.width() * 0.5;
    let knob_x = track.left() + track.width() * fraction;
    ui.painter().rect_filled(track, 3.0, palette.border);
    if (knob_x - center_x).abs() > 0.5 {
        let left = center_x.min(knob_x);
        let right = center_x.max(knob_x);
        ui.painter().rect_filled(
            Rect::from_min_max(pos2(left, track.top()), pos2(right, track.bottom())),
            3.0,
            palette.accent,
        );
    }
    ui.painter().line_segment(
        [
            pos2(center_x, track.top() - 4.0),
            pos2(center_x, track.bottom() + 4.0),
        ],
        Stroke::new(1.0, palette.text_3),
    );
    let hot = response.hovered() || response.dragged();
    let radius = if hot { 9.0 } else { 7.5 };
    ui.painter()
        .circle_filled(pos2(knob_x, track_y), radius, Color32::WHITE);
    ui.painter()
        .circle_stroke(pos2(knob_x, track_y), radius, Stroke::new(2.0, palette.accent));
    ui.painter().text(
        pos2(track.left(), rect.bottom() - 1.0),
        Align2::LEFT_BOTTOM,
        "L",
        FontId::proportional(theme::MICRO),
        palette.text_4,
    );
    ui.painter().text(
        pos2(track.right(), rect.bottom() - 1.0),
        Align2::RIGHT_BOTTOM,
        "R",
        FontId::proportional(theme::MICRO),
        palette.text_4,
    );

    let step = 10_f64.powi(-i32::from(description.precision));
    if (response.clicked() || response.dragged())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let fraction = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0);
        let raw = min + f64::from(fraction) * span;
        let next = ((raw / step).round() * step).clamp(min, max);
        if (next - *value).abs() > 1e-12 {
            *value = next;
            changed = true;
        }
    }
    if response.clicked() {
        response.request_focus();
    }
    if response.has_focus() {
        let mut delta = 0.0_f64;
        ui.input(|input| {
            if input.key_pressed(egui::Key::ArrowLeft) || input.key_pressed(egui::Key::ArrowDown) {
                delta -= step;
            }
            if input.key_pressed(egui::Key::ArrowRight) || input.key_pressed(egui::Key::ArrowUp) {
                delta += step;
            }
            if input.key_pressed(egui::Key::PageDown) {
                delta -= step * 10.0;
            }
            if input.key_pressed(egui::Key::PageUp) {
                delta += step * 10.0;
            }
            if input.key_pressed(egui::Key::Home) {
                delta = min - *value;
            }
            if input.key_pressed(egui::Key::End) {
                delta = max - *value;
            }
        });
        if delta != 0.0 {
            let next = (*value + delta).clamp(min, max);
            if (next - *value).abs() > 1e-12 {
                *value = next;
                changed = true;
            }
        }
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            theme::radius_small(),
            Stroke::new(1.0, palette.accent),
            egui::StrokeKind::Inside,
        );
    }
    if ui.is_enabled() && reset_popup(&response, Some(description.default)) && description.default.is_finite()
    {
        let reset = description.default.clamp(min, max);
        if (reset - *value).abs() > 1e-12 {
            *value = reset;
            changed = true;
        }
    }
    response.widget_info(|| {
        egui::WidgetInfo::slider(true, *value, format!("{}: {}", description.name, value_text))
    });
    if response.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    } else if hot || response.has_focus() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
    }
    changed
}

fn pan_text(value: f64) -> String {
    let rounded = value.round() as i64;
    if rounded.abs() < 1 {
        "C".to_owned()
    } else if rounded < 0 {
        format!("L {}", -rounded)
    } else {
        format!("R {rounded}")
    }
}

/// What a [`WaveView`] draws.
#[derive(Clone, Copy)]
enum WaveShape<'a> {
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

struct EnvelopeShape {
    total_ms: f64,
    points: [egui::Pos2; 5],
    handles: [egui::Pos2; 4],
}

fn envelope_shape(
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
struct EnvelopeDragState {
    handle: usize,
    ms_per_pixel: f64,
    percent_per_pixel: f64,
}

fn nearest_handle(handles: &[Pos2; 4], pointer: Pos2, radius: f32) -> Option<usize> {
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

/// One row of a modulation matrix: where it comes from, where it goes and the signed depth.
#[derive(Clone, Copy, Debug)]
pub struct ModMatrixRow<'a> {
    /// The source's display name.
    pub source: &'a str,
    /// The destination's display name.
    pub destination: &'a str,
    /// The signed depth in `-1..=1`.
    pub depth: f64,
    /// Whether the row's source is the selected modulation source.
    pub highlighted: bool,
}

/// A compact matrix of modulation routes, drawn as rows with a signed depth bar.
pub struct ModMatrixView<'a> {
    rows: &'a [ModMatrixRow<'a>],
}

impl<'a> ModMatrixView<'a> {
    /// A view of the rows.
    #[must_use]
    pub fn new(rows: &'a [ModMatrixRow<'a>]) -> Self {
        Self { rows }
    }

    /// Draw the rows. The caller supplies stable source and destination names; the view is
    /// read-only until the matrix has live source/target editing.
    pub fn show(self, ui: &mut Ui) {
        let palette = theme::palette(ui.ctx());
        if self.rows.is_empty() {
            ui.label(
                egui::RichText::new("No modulation rows yet.")
                    .size(theme::CAPTION)
                    .color(palette.text_4),
            );
            return;
        }
        egui::Grid::new("vn-audio-mod-matrix")
            .num_columns(3)
            .spacing(Vec2::new(10.0, 4.0))
            .show(ui, |ui| {
                for (heading, colour) in [
                    ("Source", palette.text_4),
                    ("Destination", palette.text_4),
                    ("Amount", palette.text_4),
                ] {
                    ui.label(
                        egui::RichText::new(heading)
                            .font(FontId::new(8.5, egui::FontFamily::Monospace))
                            .color(colour),
                    );
                }
                ui.end_row();
                for row in self.rows {
                    let source_colour = if row.highlighted {
                        palette.accent
                    } else {
                        palette.accent_2
                    };
                    ui.label(
                        egui::RichText::new(row.source)
                            .font(FontId::new(9.0, egui::FontFamily::Monospace))
                            .color(source_colour),
                    );
                    ui.label(
                        egui::RichText::new(row.destination)
                            .font(FontId::new(9.0, egui::FontFamily::Monospace))
                            .color(palette.warn),
                    );
                    ui.horizontal(|ui| {
                        let width = 74.0;
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
                        draw_signed_depth(ui.painter(), rect, row.depth, &palette);
                        ui.label(
                            egui::RichText::new(format!("{:+.2}", row.depth))
                                .font(FontId::new(8.5, egui::FontFamily::Monospace))
                                .color(palette.text_4),
                        );
                    });
                    ui.end_row();
                }
            });
    }
}

/// A vertical level bar bound to a parameter descriptor.
///
/// This is the Helm-style `LinearBarVertical` control used by the mixer: a narrow filled track
/// whose height is the value, with a short label below. The caller owns the value; dragging
/// anywhere on the track sets it from the pointer height. A non-finite value reads as the
/// declared default when the bar is drawn, and out-of-range values are clamped on interaction.
pub struct LevelBar<'a> {
    descriptor: &'a ParameterDescriptor,
    value: &'a mut f64,
    label: Option<&'a str>,
    width: f32,
    height: f32,
    enabled: bool,
    modulation: Option<f64>,
    modulation_menu: Option<ModulationMenu<'a>>,
}

impl<'a> LevelBar<'a> {
    /// Bind a numeric descriptor to the caller's value.
    #[must_use]
    pub fn from_descriptor(descriptor: &'a ParameterDescriptor, value: &'a mut f64) -> Self {
        Self {
            descriptor,
            value,
            label: None,
            width: 30.0,
            height: 57.0,
            enabled: true,
            modulation: None,
            modulation_menu: None,
        }
    }

    /// Replace the short label under the bar while keeping the descriptor's name for tooltips
    /// and accessibility.
    #[must_use]
    pub fn label(mut self, label: &'a str) -> Self {
        self.label = Some(label);
        self
    }

    /// The width of the bar cell, including its label margin.
    ///
    /// The mixer shrinks its bars toward the 24 px hit target before it wraps, so the four
    /// bars keep the mockup's single row at the reference width and still fit a narrow card.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = width.clamp(24.0, 64.0);
        self
    }

    /// The height of the filled track.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.clamp(24.0, 240.0);
        self
    }

    /// Whether the bar accepts pointer and keyboard input.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Highlight the bar as a modulation destination with the signed route depth.
    #[must_use]
    pub fn modulation(mut self, depth: Option<f64>) -> Self {
        self.modulation = depth;
        self
    }

    /// Attach the per-control modulation menu, badge and drag gesture.
    ///
    /// The gesture rules are the knob's: while a compatible source is selected, a vertical drag
    /// adjusts that source's route depth, a plain click connects it and a double click removes
    /// it. The right-click menu offers connect, disconnect and default-reset items.
    #[must_use]
    pub fn modulation_menu(mut self, menu: ModulationMenu<'a>) -> Self {
        self.modulation_menu = Some(menu);
        self
    }

    /// Draw the bar and return whether the value changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        if self.enabled {
            self.show_enabled(ui)
        } else {
            ui.add_enabled_ui(false, |ui| self.show_enabled(ui)).inner
        }
    }

    fn show_enabled(self, ui: &mut Ui) -> bool {
        if self.descriptor.kind != ParameterKind::Number {
            return false;
        }
        let palette = theme::palette(ui.ctx());
        let min = self.descriptor.min;
        let max = self.descriptor.max;
        let span = max - min;
        if !span.is_finite() || span <= 0.0 {
            return false;
        }
        let width = self.width;
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(width, self.height + 14.0), Sense::click_and_drag());
        let cursor = if response.dragged() {
            CursorIcon::Grabbing
        } else {
            CursorIcon::ResizeVertical
        };
        let response = response.on_hover_cursor(cursor);
        let before = *self.value;
        let mut value = if self.value.is_finite() {
            self.value.clamp(min, max)
        } else {
            self.descriptor.default.clamp(min, max)
        };
        let track = Rect::from_min_size(
            pos2(rect.center().x - 4.5, rect.top() + 1.0),
            Vec2::new(9.0, self.height),
        );
        let pointer = response.interact_pointer_pos();
        let menu = self.modulation_menu;
        let modulating = menu.is_some_and(|menu| menu.source.is_some() && menu.compatible);
        if response.dragged() && modulating {
            let delta = -f64::from(response.drag_delta().y) / 120.0;
            if delta != 0.0
                && let Some(menu) = menu
                && let Some(source) = menu.source
            {
                queue_modulation_action(
                    ui,
                    ModulationMenuAction::Adjust {
                        target: menu.target,
                        source: source.to_owned(),
                        delta,
                    },
                );
            }
        }
        if !modulating
            && (response.clicked() || response.dragged())
            && let Some(pointer) = pointer
        {
            let fraction = ((track.bottom() - pointer.y) / track.height()).clamp(0.0, 1.0);
            let step = 10_f64.powi(-i32::from(self.descriptor.precision));
            let raw = min + f64::from(fraction) * span;
            value = ((raw / step).round() * step).clamp(min, max);
        }
        if response.has_focus() {
            let step = span / 100.0;
            let delta = ui.input(|input| {
                f64::from(
                    i32::from(
                        input.key_pressed(egui::Key::ArrowUp) || input.key_pressed(egui::Key::ArrowRight),
                    ) - i32::from(
                        input.key_pressed(egui::Key::ArrowDown) || input.key_pressed(egui::Key::ArrowLeft),
                    ),
                )
            });
            if delta != 0.0 {
                value = (value + delta * step).clamp(min, max);
            }
            if ui.input(|input| input.key_pressed(egui::Key::Home)) {
                value = min;
            }
            if ui.input(|input| input.key_pressed(egui::Key::End)) {
                value = max;
            }
        }
        if response.double_clicked() {
            if modulating
                && let Some(menu) = menu
                && menu.connected
                && let Some(source) = menu.source
            {
                queue_modulation_action(
                    ui,
                    ModulationMenuAction::Disconnect {
                        target: menu.target,
                        source: source.to_owned(),
                    },
                );
            } else if self.descriptor.default.is_finite() {
                value = self.descriptor.default.clamp(min, max);
            }
        } else if response.clicked()
            && modulating
            && let Some(menu) = menu
            && !menu.connected
            && let Some(source) = menu.source
        {
            queue_modulation_action(
                ui,
                ModulationMenuAction::Connect {
                    target: menu.target,
                    source: source.to_owned(),
                },
            );
        }
        let reset = control_popup(&response, Some(self.descriptor.default), menu);
        if reset && self.descriptor.default.is_finite() {
            value = self.descriptor.default.clamp(min, max);
        }
        let changed = (value - before).abs() > 1e-12;
        if changed {
            *self.value = value;
        }
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(track, egui::CornerRadius::same(3), palette.border);
        if let Some(depth) = self.modulation {
            ModulationHighlight::new(depth).paint_rect(ui, rect.shrink(1.0));
        }
        paint_modulation_badge(ui, rect, menu);
        let fraction = (((value - min) / span).clamp(0.0, 1.0)) as f32;
        if fraction > 0.0 {
            let fill = Rect::from_min_size(
                pos2(track.left(), track.bottom() - track.height() * fraction),
                Vec2::new(track.width(), track.height() * fraction),
            );
            draw_step_bar(&painter, fill, false, &palette);
        }
        painter.text(
            pos2(rect.center().x, rect.bottom() - 1.0),
            Align2::CENTER_BOTTOM,
            self.label.unwrap_or(self.descriptor.name),
            FontId::new(7.5, egui::FontFamily::Monospace),
            palette.text_4,
        );
        let shown = value_text(
            value,
            usize::from(self.descriptor.precision),
            self.descriptor.unit,
        );
        let badge_note = modulation_badge_note(menu, self.modulation);
        response.widget_info(|| {
            egui::WidgetInfo::slider(
                true,
                value,
                format!("{}: {shown}{badge_note}", self.descriptor.name),
            )
        });
        if response.clicked() {
            response.request_focus();
        }
        let _ = response.on_hover_text(format!("{}: {shown}{badge_note}", self.descriptor.name));
        changed
    }
}

/// A mockup-style modulation source button with its live level line.
///
/// The button is a compact grid cell: an uppercase main label, an optional small detail
/// (for example `MOD` over `WHEEL`) and a two-pixel level line whose width follows the latest
/// readback. The caller owns selection and the level; the widget never reads the engine.
pub struct ModSourceButton<'a> {
    label: &'a str,
    detail: &'a str,
    level: f64,
    selected: bool,
}

impl<'a> ModSourceButton<'a> {
    /// A source button with a main label, a secondary label and a `0..=1` level.
    #[must_use]
    pub fn new(label: &'a str, detail: &'a str, level: f64) -> Self {
        Self {
            label,
            detail,
            level,
            selected: false,
        }
    }

    /// Whether this source is the matrix highlight.
    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Draw the button and return its response.
    pub fn show(self, ui: &mut Ui) -> Response {
        let palette = theme::palette(ui.ctx());
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width().max(48.0), 28.0), Sense::click());
        let painter = ui.painter().with_clip_rect(rect);
        let fill = if self.selected {
            palette.accent_bg
        } else {
            palette.surface_3
        };
        let border = if self.selected {
            palette.accent_border
        } else {
            palette.border_2
        };
        painter.rect_filled(rect, egui::CornerRadius::same(2), fill);
        painter.rect_stroke(
            rect,
            egui::CornerRadius::same(2),
            Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
        let main_colour = if self.selected {
            palette.accent_2
        } else {
            palette.text_2
        };
        let detail_colour = if self.selected {
            palette.accent_2
        } else {
            palette.text_4
        };
        painter.text(
            pos2(rect.left() + 6.0, rect.top() + 3.0),
            Align2::LEFT_TOP,
            self.label,
            FontId::new(7.5, egui::FontFamily::Monospace),
            main_colour,
        );
        if !self.detail.is_empty() {
            painter.text(
                pos2(rect.left() + 6.0, rect.top() + 12.0),
                Align2::LEFT_TOP,
                self.detail,
                FontId::new(6.5, egui::FontFamily::Monospace),
                detail_colour,
            );
        }
        let level = if self.level.is_finite() {
            self.level.abs().clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let line = Rect::from_min_size(
            pos2(rect.left() + 6.0, rect.bottom() - 5.0),
            Vec2::new((rect.width() - 12.0).max(1.0), 2.0),
        );
        painter.rect_filled(line, egui::CornerRadius::same(1), palette.border);
        if level > 0.0 {
            painter.rect_filled(
                Rect::from_min_size(line.min, Vec2::new(line.width() * level, 2.0)),
                egui::CornerRadius::same(1),
                palette.accent,
            );
        }
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::Button,
                true,
                self.selected,
                format!("{} {}", self.label, self.detail),
            )
        });
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        response
    }
}

/// One live modulation-source reading.
#[derive(Clone, Copy, Debug)]
pub struct ModMeterRow<'a> {
    /// The source's display name.
    pub label: &'a str,
    /// The signed value in `-1..=1`.
    pub value: f64,
    /// Whether this is the selected source.
    pub highlighted: bool,
}

/// A compact set of signed modulation-source meters.
///
/// The caller supplies the latest values from a control-side readback; the view paints them and
/// never reads the engine itself. A non-finite value draws as zero.
pub struct ModMeterView<'a> {
    rows: &'a [ModMeterRow<'a>],
}

impl<'a> ModMeterView<'a> {
    /// A view of the source rows.
    #[must_use]
    pub fn new(rows: &'a [ModMeterRow<'a>]) -> Self {
        Self { rows }
    }

    /// Draw the meters.
    pub fn show(self, ui: &mut Ui) {
        let palette = theme::palette(ui.ctx());
        if self.rows.is_empty() {
            ui.label(
                egui::RichText::new("No live sources yet.")
                    .size(theme::CAPTION)
                    .color(palette.text_4),
            );
            return;
        }
        for row in self.rows {
            ui.horizontal(|ui| {
                let label_colour = if row.highlighted {
                    palette.accent
                } else {
                    palette.text_3
                };
                ui.allocate_ui_with_layout(
                    Vec2::new(68.0, 12.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_width(68.0);
                        ui.label(
                            egui::RichText::new(row.label)
                                .size(theme::CAPTION)
                                .color(label_colour),
                        );
                    },
                );
                let width = (ui.available_width() - 42.0).max(48.0);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 8.0), Sense::hover());
                draw_signed_depth(ui.painter(), rect, row.value, &palette);
                ui.label(
                    egui::RichText::new(format!("{:+.2}", finite_value(row.value)))
                        .font(FontId::new(theme::CAPTION, egui::FontFamily::Monospace))
                        .color(palette.text_4),
                );
            });
        }
    }
}

fn finite_value(value: f64) -> f64 {
    if value.is_finite() { value } else { 0.0 }
}

/// A compact voice/peak meter: one tick per voice and a peak-level bar.
pub struct VoiceMeter {
    voices: usize,
    capacity: usize,
    peak_db: f64,
}

impl VoiceMeter {
    /// A meter for `voices` of `capacity`, with the latest `peak_db`.
    #[must_use]
    pub fn new(voices: usize, capacity: usize, peak_db: f64) -> Self {
        Self {
            voices,
            capacity: capacity.max(1),
            peak_db,
        }
    }

    /// Draw the meter.
    pub fn show(self, ui: &mut Ui) -> Response {
        let palette = theme::palette(ui.ctx());
        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::hover());
        let painter = ui.painter().with_clip_rect(rect);
        let text_font = FontId::new(theme::CAPTION, egui::FontFamily::Monospace);
        painter.text(
            pos2(rect.left(), rect.top()),
            Align2::LEFT_TOP,
            format!("{} / {} voices", self.voices.min(self.capacity), self.capacity),
            text_font.clone(),
            palette.text_3,
        );
        painter.text(
            pos2(rect.right(), rect.top()),
            Align2::RIGHT_TOP,
            format!("{:.1} dBFS", self.peak_db),
            text_font,
            palette.text_2,
        );
        let ticks = self.capacity.min(32);
        let gap = 2.0;
        let tick_width = ((rect.width() - gap * (ticks as f32 - 1.0)) / ticks as f32).max(1.0);
        let tick_rect =
            Rect::from_min_size(pos2(rect.left(), rect.top() + 18.0), Vec2::new(rect.width(), 6.0));
        for index in 0..ticks {
            let x = tick_rect.left() + (tick_width + gap) * index as f32;
            let bar = Rect::from_min_size(pos2(x, tick_rect.top()), Vec2::new(tick_width, 6.0));
            let on = index < self.voices;
            painter.rect_filled(
                bar,
                egui::CornerRadius::same(1),
                if on { palette.accent } else { palette.border },
            );
        }
        let peak = if self.peak_db.is_finite() {
            ((self.peak_db + 60.0) / 60.0).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let track = Rect::from_min_size(pos2(rect.left(), rect.top() + 30.0), Vec2::new(rect.width(), 5.0));
        painter.rect_filled(track, egui::CornerRadius::same(2), palette.border);
        let filled = Rect::from_min_size(track.min, Vec2::new(track.width() * peak, track.height()));
        painter.rect_filled(filled, egui::CornerRadius::same(2), palette.accent);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Meter,
                true,
                format!(
                    "{} of {} voices, {:.1} dBFS peak",
                    self.voices.min(self.capacity),
                    self.capacity,
                    self.peak_db
                ),
            )
        });
        response
    }
}

/// One note event a [`KeyboardView`] emitted this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum KeyboardEvent {
    /// A key went down.
    NoteOn {
        /// The MIDI note number.
        note: u8,
        /// The keyboard's velocity, clamped to `0..=1`.
        velocity: f64,
    },
    /// A key came up.
    NoteOff {
        /// The MIDI note number.
        note: u8,
    },
}

/// A playable on-screen keyboard.
///
/// The view paints four octaves by default starting at C3 and returns the note events the
/// pointer produced this frame. It owns no note state: the caller applies the events to its
/// allocator and passes the notes that should stay highlighted. A press, a drag to another key
/// and a release produce a note-off before the next note-on, so a caller can apply the events
/// in order without tracking the pointer itself.
pub struct KeyboardView<'a> {
    held: &'a [bool],
    lowest: u8,
    octaves: usize,
    height: f32,
    velocity: f64,
}

const WHITE_INDEX: [Option<usize>; 12] = [
    Some(0),
    None,
    Some(1),
    None,
    Some(2),
    Some(3),
    None,
    Some(4),
    None,
    Some(5),
    None,
    Some(6),
];
const BLACK_ANCHOR: [Option<usize>; 12] = [
    None,
    Some(0),
    None,
    Some(1),
    None,
    None,
    Some(3),
    None,
    Some(4),
    None,
    Some(5),
    None,
];

impl<'a> KeyboardView<'a> {
    /// A keyboard highlighting notes from `held`; index `n` is MIDI note `n`.
    #[must_use]
    pub fn new(held: &'a [bool]) -> Self {
        Self {
            held,
            lowest: 48,
            octaves: 4,
            height: 64.0,
            velocity: 0.8,
        }
    }

    /// Start the keyboard at the C at or below `lowest`.
    #[must_use]
    pub fn lowest(mut self, lowest: u8) -> Self {
        self.lowest = lowest - (lowest % 12);
        self
    }

    /// How many octaves the keyboard spans; clamped to `1..=8` and to the MIDI range.
    #[must_use]
    pub fn octaves(mut self, octaves: usize) -> Self {
        self.octaves = octaves.clamp(1, 8);
        self
    }

    /// The keyboard's height in pixels.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.clamp(28.0, 240.0);
        self
    }

    /// The velocity reported for a new note, clamped to `0..=1`.
    #[must_use]
    pub fn velocity(mut self, velocity: f64) -> Self {
        self.velocity = if velocity.is_finite() {
            velocity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self
    }

    /// Draw the keyboard and return the events this frame produced.
    pub fn show(self, ui: &mut Ui) -> Vec<KeyboardEvent> {
        let palette = theme::palette(ui.ctx());
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), self.height),
            Sense::click_and_drag(),
        );
        let octaves = self.octaves.min((128 - self.lowest) as usize / 12).max(1);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Keyboard,
                true,
                format!(
                    "Keyboard: {octaves} octaves from C{}",
                    (self.lowest / 12) as i32 - 1
                ),
            )
        });
        let _ = response.on_hover_cursor(CursorIcon::PointingHand);
        let white_count = octaves * 7;
        let white_width = rect.width() / white_count as f32;
        let black_height = rect.height() * 0.62;
        let note_rect = |note_index: usize| -> Option<(Rect, bool)> {
            let octave = note_index / 12;
            let semitone = note_index % 12;
            if let Some(anchor) = BLACK_ANCHOR[semitone] {
                let centre = rect.left() + (octave * 7 + anchor + 1) as f32 * white_width;
                let width = white_width * 0.62;
                let key = Rect::from_min_size(
                    pos2(centre - width * 0.5, rect.top()),
                    Vec2::new(width, black_height),
                );
                Some((key, false))
            } else {
                let white = WHITE_INDEX[semitone]?;
                let x = rect.left() + (octave * 7 + white) as f32 * white_width;
                Some((
                    Rect::from_min_size(pos2(x, rect.top()), Vec2::new(white_width, rect.height())),
                    true,
                ))
            }
        };
        let note_count = octaves * 12;
        let held = |note_index: usize| -> bool {
            self.lowest as usize + note_index < 128
                && self
                    .held
                    .get(self.lowest as usize + note_index)
                    .copied()
                    .unwrap_or(false)
        };
        let painter = ui.painter().with_clip_rect(rect);
        for note_index in 0..note_count {
            if WHITE_INDEX[note_index % 12].is_none() {
                continue;
            }
            let Some((key, _)) = note_rect(note_index) else {
                continue;
            };
            let on = held(note_index);
            painter.rect_filled(
                key.shrink(0.5),
                egui::CornerRadius::same(2),
                if on {
                    palette.accent_2
                } else {
                    Color32::from_rgb(0xDA, 0xE3, 0xEF)
                },
            );
            painter.rect_stroke(
                key.shrink(0.5),
                egui::CornerRadius::same(2),
                Stroke::new(1.0, Color32::from_rgb(0x8F, 0xA0, 0xB6)),
                egui::StrokeKind::Inside,
            );
            let semitone = note_index % 12;
            if semitone == 0 {
                let midi = self.lowest as usize + note_index;
                let octave = (midi / 12) as i32 - 1;
                painter.text(
                    pos2(key.center().x, key.bottom() - 10.0),
                    Align2::CENTER_CENTER,
                    format!("C{octave}"),
                    FontId::new(8.5, egui::FontFamily::Monospace),
                    Color32::from_rgb(0x2B, 0x3A, 0x4D),
                );
            }
        }
        for note_index in 0..note_count {
            if BLACK_ANCHOR[note_index % 12].is_none() {
                continue;
            }
            let Some((key, _)) = note_rect(note_index) else {
                continue;
            };
            let on = held(note_index);
            painter.rect_filled(
                key,
                egui::CornerRadius::same(2),
                if on {
                    palette.accent
                } else {
                    Color32::from_rgb(0x1D, 0x29, 0x39)
                },
            );
        }

        let active_id =
            ui.make_persistent_id(("vn-audio-keyboard", self.lowest, octaves, rect.left() as i32));
        let mut active: Option<u8> = ui.ctx().data(|data| data.get_temp(active_id)).unwrap_or(None);
        let mut events = Vec::new();
        let hit = |position: Pos2| -> Option<u8> {
            if !rect.contains(position) {
                return None;
            }
            for note_index in 0..note_count {
                if BLACK_ANCHOR[note_index % 12].is_none() {
                    continue;
                }
                if let Some((key, _)) = note_rect(note_index)
                    && key.contains(position)
                {
                    return Some(self.lowest + note_index as u8);
                }
            }
            for note_index in 0..note_count {
                if WHITE_INDEX[note_index % 12].is_none() {
                    continue;
                }
                if let Some((key, _)) = note_rect(note_index)
                    && key.contains(position)
                {
                    return Some(self.lowest + note_index as u8);
                }
            }
            None
        };
        let down = ui.input(|input| input.pointer.primary_down());
        let next = if down {
            ui.input(|input| input.pointer.interact_pos()).and_then(hit)
        } else {
            None
        };
        if next != active {
            if let Some(previous) = active {
                events.push(KeyboardEvent::NoteOff { note: previous });
            }
            if let Some(note) = next {
                events.push(KeyboardEvent::NoteOn {
                    note,
                    velocity: self.velocity,
                });
            }
            active = next;
            ui.ctx().data_mut(|data| data.insert_temp(active_id, active));
        }
        // A release outside the widget still has to close the note the press opened.
        if !down && active.is_some() {
            if let Some(previous) = active {
                events.push(KeyboardEvent::NoteOff { note: previous });
            }
            active = None;
            ui.ctx().data_mut(|data| data.insert_temp(active_id, active));
        }
        events
    }
}

fn finite_time(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

fn value_fraction(value: f64, min: f64, max: f64, logarithmic: bool) -> f64 {
    if !value.is_finite() || !min.is_finite() || !max.is_finite() || max <= min {
        return 0.0;
    }
    let value = value.clamp(min, max);
    let fraction = if logarithmic && min > 0.0 && max > 0.0 && max > min {
        (value.ln() - min.ln()) / (max.ln() - min.ln())
    } else {
        (value - min) / (max - min)
    };
    if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn value_from_fraction(fraction: f64, min: f64, max: f64, logarithmic: bool) -> f64 {
    if !min.is_finite() || !max.is_finite() || max <= min {
        return min;
    }
    let fraction = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if logarithmic && min > 0.0 && max > 0.0 && max > min {
        (min.ln() + fraction * (max.ln() - min.ln())).exp()
    } else {
        min + fraction * (max - min)
    }
}

fn value_text(value: f64, decimals: usize, unit: &str) -> String {
    let unit = match unit {
        "semitones" => "st",
        "cents" => "ct",
        "milliseconds" => "ms",
        "seconds" => "s",
        other => other,
    };
    let mut text = format!("{value:.decimals$}");
    if !unit.is_empty() {
        if !matches!(unit, "%" | "°") {
            text.push(' ');
        }
        text.push_str(unit);
    }
    text
}

/// The shared right-click reset menu for a parameter control.
///
/// The menu is only offered when the descriptor supplied a finite default. It returns
/// whether the caller should restore that default on this frame.
fn reset_popup(response: &Response, default: Option<f64>) -> bool {
    let Some(default) = default else {
        return false;
    };
    if !default.is_finite() {
        return false;
    }
    let mut reset = false;
    response.context_menu(|ui| {
        if ui.button("Reset to default").clicked() {
            reset = true;
            ui.close();
        }
    });
    reset
}

/// A two-axis vowel pad for the Formant X/Y pair.
///
/// The caller owns both values. Dragging sets them from the pointer position with the vertical
/// axis inverted so the top of the square is `y = 1` (the Helm vowel plane); the arrow keys move
/// the focused pad and Shift makes the step finer. Non-finite inputs start from the centre and
/// every written value is clamped to `0..=1`.
pub struct XyPad<'a> {
    label: &'a str,
    x: &'a mut f64,
    y: &'a mut f64,
    size: f32,
    enabled: bool,
    modulation: (Option<f64>, Option<f64>),
    modulation_menus: (Option<ModulationMenu<'a>>, Option<ModulationMenu<'a>>),
}

impl<'a> XyPad<'a> {
    /// A pad over the two caller-owned axes.
    pub fn new(label: &'a str, x: &'a mut f64, y: &'a mut f64) -> Self {
        Self {
            label,
            x,
            y,
            size: 112.0,
            enabled: true,
            modulation: (None, None),
            modulation_menus: (None, None),
        }
    }

    /// The square's side length in pixels.
    #[must_use]
    pub fn size(mut self, size: f32) -> Self {
        self.size = size.clamp(64.0, 240.0);
        self
    }

    /// Whether the pad accepts pointer and keyboard input.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Highlight the pad's X and Y axes as modulation destinations.
    #[must_use]
    pub fn modulation(mut self, x: Option<f64>, y: Option<f64>) -> Self {
        self.modulation = (x, y);
        self
    }

    /// Attach the per-axis modulation menus and badge.
    ///
    /// The right-click menu offers each axis's connect, disconnect and remove-all items, and a
    /// badge appears when either axis has a route. The pad's own drag still edits its X and Y
    /// values; the menu queues [`ModulationMenuAction`]s for the page to apply.
    #[must_use]
    pub fn modulation_menus(mut self, x: Option<ModulationMenu<'a>>, y: Option<ModulationMenu<'a>>) -> Self {
        self.modulation_menus = (x, y);
        self
    }

    /// Draw the pad and return whether either axis changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        if self.enabled {
            self.show_enabled(ui)
        } else {
            ui.add_enabled_ui(false, |ui| self.show_enabled(ui)).inner
        }
    }

    fn show_enabled(self, ui: &mut Ui) -> bool {
        let palette = theme::palette(ui.ctx());
        let available = ui.available_width();
        let side = if available.is_finite() {
            self.size.min(available.max(24.0))
        } else {
            self.size
        };
        let (outer, response) = ui.allocate_exact_size(Vec2::new(side, side + 30.0), Sense::click_and_drag());
        let cursor = if response.dragged() {
            CursorIcon::Grabbing
        } else {
            CursorIcon::Crosshair
        };
        let response = response.on_hover_cursor(cursor);
        let plot = Rect::from_min_size(outer.min, Vec2::new(side, side));
        let mut x = if self.x.is_finite() {
            self.x.clamp(0.0, 1.0)
        } else {
            0.5
        };
        let mut y = if self.y.is_finite() {
            self.y.clamp(0.0, 1.0)
        } else {
            0.5
        };
        let start_x = x;
        let start_y = y;
        if (response.dragged() || response.clicked())
            && let Some(pointer) = response.interact_pointer_pos()
        {
            x = f64::from(((pointer.x - plot.left()) / plot.width()).clamp(0.0, 1.0));
            y = f64::from((1.0 - (pointer.y - plot.top()) / plot.height()).clamp(0.0, 1.0));
        }
        if response.has_focus() {
            let step = if ui.input(|input| input.modifiers.shift) {
                0.002
            } else {
                0.01
            };
            let moved = ui.input(|input| {
                (
                    i32::from(input.key_pressed(egui::Key::ArrowRight))
                        - i32::from(input.key_pressed(egui::Key::ArrowLeft)),
                    i32::from(input.key_pressed(egui::Key::ArrowUp))
                        - i32::from(input.key_pressed(egui::Key::ArrowDown)),
                )
            });
            x = (x + f64::from(moved.0) * step).clamp(0.0, 1.0);
            y = (y + f64::from(moved.1) * step).clamp(0.0, 1.0);
        }
        if response.clicked() {
            response.request_focus();
        }
        let reset = xy_control_popup(
            &response,
            self.modulation_menus.0,
            self.modulation_menus.1,
            Some(0.5),
        );
        if reset {
            x = 0.5;
            y = 0.5;
        }
        let changed = (x - start_x).abs() > 1e-12 || (y - start_y).abs() > 1e-12;
        *self.x = x;
        *self.y = y;

        let painter = ui.painter().with_clip_rect(outer);
        painter.rect_filled(plot, theme::radius_small(), palette.surface_2);
        for depth in [self.modulation.0, self.modulation.1].into_iter().flatten() {
            ModulationHighlight::new(depth).paint_rect(ui, plot);
        }
        if let Some(menu) = [self.modulation_menus.0, self.modulation_menus.1]
            .into_iter()
            .flatten()
            .find(|menu| menu.routes > 0)
        {
            paint_modulation_badge(ui, outer, Some(menu));
        }
        painter.rect_stroke(
            plot,
            theme::radius_small(),
            Stroke::new(1.0, palette.border_2),
            egui::StrokeKind::Inside,
        );
        draw_grid(&painter, plot, palette.border, palette.border);
        draw_center_line(&painter, plot, palette.border_2);
        let point = pos2(
            plot.left() + plot.width() * x as f32,
            plot.bottom() - plot.height() * y as f32,
        );
        painter.line_segment(
            [pos2(point.x, plot.top()), pos2(point.x, plot.bottom())],
            Stroke::new(1.0, palette.accent.gamma_multiply(0.5)),
        );
        painter.line_segment(
            [pos2(plot.left(), point.y), pos2(plot.right(), point.y)],
            Stroke::new(1.0, palette.accent.gamma_multiply(0.5)),
        );
        painter.circle_filled(point, 5.0, palette.accent);
        painter.circle_stroke(point, 5.0, Stroke::new(1.0, palette.accent_2));
        let value_font = FontId::new(9.5, egui::FontFamily::Monospace);
        ui.painter().text(
            pos2(outer.right() - 2.0, outer.bottom() - 2.0),
            Align2::RIGHT_BOTTOM,
            format!("{x:.2}, {y:.2}"),
            value_font,
            palette.text_2,
        );
        ui.painter().text(
            pos2(outer.left() + 2.0, outer.bottom() - 2.0),
            Align2::LEFT_BOTTOM,
            self.label,
            FontId::proportional(9.5),
            palette.text_3,
        );
        response
            .widget_info(|| egui::WidgetInfo::slider(true, x, format!("{}: x {x:.2}, y {y:.2}", self.label)));
        response.on_hover_text(format!("{}: {x:.2}, {y:.2}", self.label));
        changed
    }
}

/// A four-band formant response drawn from the same equations the node renders.
///
/// The plot shows the complex parallel-band magnitude from 20 Hz to the sample rate's usable
/// top and marks each effective band centre after the X/Y morph and the per-band tuner.
pub struct FormantResponseView {
    x: f64,
    y: f64,
    tuning: FormantTuning,
    sample_rate: f64,
    height: f32,
}

impl FormantResponseView {
    /// A response view for an X/Y position and a per-band tuner.
    pub fn new(x: f64, y: f64, tuning: FormantTuning, sample_rate: f64) -> Self {
        Self {
            x,
            y,
            tuning,
            sample_rate,
            height: DEFAULT_VIEW_HEIGHT,
        }
    }

    /// The height of the plot.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.clamp(32.0, 320.0);
        self
    }

    /// Draw the response curve and four band markers.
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
        let log_span = (upper / lower).ln();
        let points: Vec<f64> = (0..PLOT_POINTS)
            .map(|index| {
                let t = index as f64 / (PLOT_POINTS - 1) as f64;
                let frequency = lower * (upper / lower).powf(t);
                let db = formant_response_db(self.x, self.y, &self.tuning, frequency, sample_rate);
                if db.is_finite() { db } else { -48.0 }
            })
            .collect();
        draw_response_points(&painter, rect, &points, palette.warn);
        let bands = formant_bands(self.x, self.y, &self.tuning);
        for band in bands {
            if !band.frequency_hz.is_finite() || log_span <= 0.0 {
                continue;
            }
            let clamped = band.frequency_hz.clamp(lower, upper);
            let x = rect.left() + rect.width() * ((clamped.ln() - lower.ln()) / log_span) as f32;
            painter.line_segment(
                [pos2(x, rect.top()), pos2(x, rect.bottom())],
                Stroke::new(1.0, palette.warn.gamma_multiply(0.55)),
            );
        }
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Formant response preview"));
        response
    }
}

/// The four-band formant tuner board.
///
/// Helm pairs the formant X/Y morph pad with a dedicated tuner board: one column per band with
/// tune, resonance and level. This widget is that board; the caller keeps [`XyPad`] and
/// [`FormantResponseView`] beside it. Every control stays descriptor-bound to the engine's
/// formant declarations. At the reference width the board is four columns; a narrow card uses
/// two before stacking to one. A slice shorter than [`FORMANT_BAND_COUNT`] draws only its bands,
/// and a non-finite value keeps each knob's own clamp policy.
pub struct FormantTuner<'a> {
    tune: &'a mut [f64],
    resonance: &'a mut [f64],
    level: &'a mut [f64],
}

impl<'a> FormantTuner<'a> {
    /// A tuner over the caller's four per-band control arrays.
    pub fn new(tune: &'a mut [f64], resonance: &'a mut [f64], level: &'a mut [f64]) -> Self {
        Self {
            tune,
            resonance,
            level,
        }
    }

    /// Draw the board and return whether any per-band value changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        let count = self
            .tune
            .len()
            .min(self.resonance.len())
            .min(self.level.len())
            .min(FORMANT_BAND_COUNT);
        if count == 0 {
            return false;
        }
        let palette = theme::palette(ui.ctx());
        let width = ui.available_width();
        let columns = if width >= 4.0 * 114.0 {
            4
        } else if width >= 2.0 * 114.0 {
            2
        } else {
            1
        };
        let Self {
            tune,
            resonance,
            level,
        } = self;
        let mut changed = false;
        ui.columns(columns, |column_uis| {
            for band in 0..count {
                let ui = &mut column_uis[band % columns];
                egui::Frame::new()
                    .fill(palette.surface_2)
                    .stroke(Stroke::new(1.0, palette.border))
                    .corner_radius(egui::CornerRadius::same(4))
                    .inner_margin(egui::Margin::symmetric(3, 3))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new(format!("BAND {}", band + 1))
                                .font(FontId::new(8.0, egui::FontFamily::Monospace))
                                .color(palette.text_4),
                        );
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            for (ids, value) in [
                                (FORMANT_BAND_TUNE, &mut *tune),
                                (FORMANT_BAND_RESONANCE, &mut *resonance),
                                (FORMANT_BAND_LEVEL, &mut *level),
                            ] {
                                if let Some(parameter) = FORMANT_PARAMETERS
                                    .iter()
                                    .find(|parameter| parameter.id == ids[band])
                                {
                                    let short = if ids == FORMANT_BAND_TUNE {
                                        "Tune"
                                    } else if ids == FORMANT_BAND_RESONANCE {
                                        "Res"
                                    } else {
                                        "Lvl"
                                    };
                                    changed |= Knob::from_descriptor(parameter, &mut value[band])
                                        .short_label(short)
                                        .small()
                                        .width(34.0)
                                        .show(ui);
                                }
                            }
                        });
                    });
            }
        });
        changed
    }
}

/// One source route contributing to a selected modulation destination.
#[derive(Debug, Clone, Copy)]
pub struct ModulationOverlayRow<'a> {
    /// The source's label.
    pub source: &'a str,
    /// The signed route depth, clamped to `-1..=1` when drawn.
    pub depth: f64,
}

/// The vn-core destination overlay: every route that reaches one destination.
///
/// Helm draws an overlay on the destination control; the vn-core page has no single widget per
/// engine target, so the selected destination's contributions are shown together. The view
/// borrows the rows and never mutates a route. Zero routes draws the empty state, one and many
/// draw a signed bar per source on a shared scale.
pub struct ModulationOverlay<'a> {
    destination: &'a str,
    rows: &'a [ModulationOverlayRow<'a>],
    height: f32,
}

impl<'a> ModulationOverlay<'a> {
    /// An overlay for one destination and its route rows.
    pub fn new(destination: &'a str, rows: &'a [ModulationOverlayRow<'a>]) -> Self {
        Self {
            destination,
            rows,
            height: 0.0,
        }
    }

    /// The height of the overlay block.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.clamp(20.0, 400.0);
        self
    }

    /// Draw the overlay.
    pub fn show(self, ui: &mut Ui) -> Response {
        let palette = theme::palette(ui.ctx());
        let row_height = 16.0;
        let height = if self.height > 0.0 {
            self.height
        } else {
            22.0 + row_height * self.rows.len().max(1) as f32
        };
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
        let painter = ui.painter().with_clip_rect(rect);
        draw_graph_panel(&painter, rect, &palette);
        painter.text(
            pos2(rect.left() + 6.0, rect.top() + 4.0),
            Align2::LEFT_TOP,
            format!("Destination overlay · {}", self.destination),
            FontId::proportional(10.0),
            palette.text_2,
        );
        if self.rows.is_empty() {
            painter.text(
                pos2(rect.left() + 6.0, rect.top() + 22.0),
                Align2::LEFT_TOP,
                "No routes reach this destination.",
                FontId::monospace(9.5),
                palette.text_4,
            );
        }
        let left = rect.left() + 6.0;
        let label_width = 86.0_f32.min(rect.width() * 0.34);
        let bar_left = left + label_width;
        let bar_right = rect.right() - 44.0;
        let center = (bar_left + bar_right) * 0.5;
        let half = ((bar_right - bar_left) * 0.5).max(1.0);
        for (index, row) in self.rows.iter().enumerate() {
            let y = rect.top() + 22.0 + index as f32 * row_height;
            if y + row_height > rect.bottom() {
                break;
            }
            painter.text(
                pos2(left, y + row_height * 0.5),
                Align2::LEFT_CENTER,
                row.source,
                FontId::monospace(9.5),
                palette.text_3,
            );
            painter.line_segment(
                [pos2(center, y + 2.0), pos2(center, y + row_height - 2.0)],
                Stroke::new(1.0, palette.border_2),
            );
            let depth = if row.depth.is_finite() {
                row.depth.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            let x = center + half * depth as f32;
            let (start, end, color) = if depth >= 0.0 {
                (center, x, palette.accent)
            } else {
                (x, center, palette.warn)
            };
            painter.rect_filled(
                Rect::from_min_max(pos2(start, y + 3.0), pos2(end, y + row_height - 3.0)),
                1.0,
                color,
            );
            painter.text(
                pos2(rect.right() - 4.0, y + row_height * 0.5),
                Align2::RIGHT_CENTER,
                format!("{depth:+.2}"),
                FontId::monospace(9.5),
                palette.text_2,
            );
        }
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Image,
                true,
                format!("Destination overlay for {}", self.destination),
            )
        });
        response
    }
}

/// The text for a parameter value in its descriptor's display form.
///
/// Numeric parameters use their precision and unit; pan parameters use the centred L/R
/// form; choice and switch parameters use the matching descriptor label. A value that does
/// not match a choice is shown as a plain number so an invalid document cannot invent a
/// label.
#[must_use]
pub fn parameter_value_text(descriptor: &ParameterDescriptor, value: f64) -> String {
    if matches!(descriptor.kind, ParameterKind::Choice | ParameterKind::Switch)
        && let Some(choice) = descriptor
            .choices
            .iter()
            .find(|choice| (choice.value - value).abs() < 1e-9)
    {
        return choice.label.to_owned();
    }
    if descriptor.kind == ParameterKind::Number && descriptor.format == ParameterFormat::Pan {
        return pan_text(value);
    }
    value_text(value, usize::from(descriptor.precision), descriptor.unit)
}

fn draw_radial_dial(painter: &egui::Painter, center: Pos2, radius: f32, inner: Color32, outer: Color32) {
    if radius <= 0.0 {
        return;
    }
    let mut mesh = egui::Mesh::default();
    let center_index = mesh.vertices.len() as u32;
    mesh.colored_vertex(center, inner);
    let segments = 24;
    for index in 0..=segments {
        let angle = std::f32::consts::TAU * index as f32 / segments as f32;
        mesh.colored_vertex(
            pos2(center.x + radius * angle.cos(), center.y + radius * angle.sin()),
            outer,
        );
    }
    for index in 0..segments {
        mesh.add_triangle(center_index, center_index + 1 + index, center_index + 2 + index);
    }
    painter.add(Shape::mesh(mesh));
}

fn draw_arc(painter: &egui::Painter, center: Pos2, radius: f32, start: f64, end: f64, stroke: Stroke) {
    if (end - start).abs() < 1e-4 {
        return;
    }
    let segments = 28;
    let mut points = Vec::with_capacity(segments + 1);
    for index in 0..=segments {
        let t = index as f64 / segments as f64;
        let angle = start + (end - start) * t;
        points.push(pos2(
            center.x + radius * angle.cos() as f32,
            center.y + radius * angle.sin() as f32,
        ));
    }
    painter.add(Shape::line(points, stroke));
}

fn draw_graph_panel(painter: &egui::Painter, rect: Rect, palette: &theme::Palette) {
    painter.rect_filled(rect, theme::radius_small(), palette.surface_2);
    painter.rect_stroke(
        rect,
        theme::radius_small(),
        Stroke::new(1.0, palette.border),
        egui::StrokeKind::Inside,
    );
}

fn draw_grid(painter: &egui::Painter, rect: Rect, horizontal: Color32, vertical: Color32) {
    for tick in 1..4 {
        let y = rect.top() + rect.height() * tick as f32 / 4.0;
        painter.line_segment(
            [pos2(rect.left(), y), pos2(rect.right(), y)],
            Stroke::new(1.0, horizontal.gamma_multiply(0.6)),
        );
        let x = rect.left() + rect.width() * tick as f32 / 4.0;
        painter.line_segment(
            [pos2(x, rect.top()), pos2(x, rect.bottom())],
            Stroke::new(1.0, vertical.gamma_multiply(0.45)),
        );
    }
}

fn draw_center_line(painter: &egui::Painter, rect: Rect, colour: Color32) {
    let y = rect.center().y;
    painter.line_segment(
        [pos2(rect.left(), y), pos2(rect.right(), y)],
        Stroke::new(1.0, colour),
    );
}

fn sample_y(sample: f64, top: f32, height: f32) -> f32 {
    let sample = sample.clamp(-1.0, 1.0) as f32;
    top + height * (0.5 - sample * 0.5)
}

fn draw_wave_points(painter: &egui::Painter, rect: Rect, values: &[f64], colour: Color32) {
    if values.is_empty() {
        return;
    }
    let top = rect.top() + 2.0;
    let height = (rect.height() - 4.0).max(1.0);
    let points: Vec<Pos2> = values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let x = if values.len() == 1 {
                rect.center().x
            } else {
                rect.left() + rect.width() * index as f32 / (values.len() - 1) as f32
            };
            pos2(x, sample_y(*value, top, height))
        })
        .collect();
    painter.add(Shape::line(points, Stroke::new(1.5, colour)));
}

fn draw_response_points(painter: &egui::Painter, rect: Rect, values: &[f64], colour: Color32) {
    if values.is_empty() {
        return;
    }
    let top = rect.top() + 2.0;
    let height = (rect.height() - 4.0).max(1.0);
    let points: Vec<Pos2> = values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let x = if values.len() == 1 {
                rect.center().x
            } else {
                rect.left() + rect.width() * index as f32 / (values.len() - 1) as f32
            };
            let db = if value.is_finite() { *value } else { -60.0 };
            let normalised = ((db + 60.0) / 84.0).clamp(0.0, 1.0) as f32;
            pos2(x, top + height * (1.0 - normalised))
        })
        .collect();
    painter.add(Shape::line(points, Stroke::new(1.5, colour)));
}

fn draw_step_bar(painter: &egui::Painter, rect: Rect, playhead: bool, palette: &theme::Palette) {
    if rect.height() <= 0.0 || rect.width() <= 0.0 {
        return;
    }
    let (top, bottom) = if playhead {
        (palette.warn, palette.warn.gamma_multiply(0.62))
    } else {
        (palette.accent, palette.accent.gamma_multiply(0.58))
    };
    painter.rect_filled(rect, egui::CornerRadius::same(1), bottom);
    let highlight = Rect::from_min_size(rect.min, Vec2::new(rect.width(), (rect.height() * 0.55).max(1.0)));
    painter.rect_filled(highlight, egui::CornerRadius::same(1), top);
}

fn draw_step_numbers(painter: &egui::Painter, rect: Rect, count: usize, palette: &theme::Palette) {
    if count == 0 {
        return;
    }
    let gap = 2.0;
    let width = ((rect.width() - gap * (count as f32 - 1.0)) / count as f32).max(1.0);
    let interval = if count > 16 { 8 } else { 4 };
    let last = count - 1;
    let mut indices: Vec<usize> = (0..count).step_by(interval).collect();
    if !last.is_multiple_of(interval) {
        indices.push(last);
    }
    for index in indices {
        let x = rect.left() + (width + gap) * index as f32 + width * 0.5;
        painter.text(
            pos2(x, rect.bottom() - 1.0),
            Align2::CENTER_BOTTOM,
            (index + 1).to_string(),
            FontId::new(6.5, egui::FontFamily::Monospace),
            palette.text_4,
        );
    }
}

fn draw_signed_depth(painter: &egui::Painter, rect: Rect, depth: f64, palette: &theme::Palette) {
    painter.rect_filled(rect, egui::CornerRadius::same(2), palette.border);
    let centre = rect.center().x;
    painter.line_segment(
        [pos2(centre, rect.top()), pos2(centre, rect.bottom())],
        Stroke::new(1.0, palette.border_2),
    );
    let depth = if depth.is_finite() {
        depth.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let half = rect.width() * 0.5;
    let width = (depth.abs() as f32) * half;
    let start = if depth >= 0.0 { centre } else { centre - width };
    let bar = Rect::from_min_size(pos2(start, rect.top()), Vec2::new(width, rect.height()));
    painter.rect_filled(
        bar,
        egui::CornerRadius::same(2),
        if depth >= 0.0 {
            palette.accent
        } else {
            palette.warn
        },
    );
}

/// The text role used by callers that want the same caption size the views use.
#[must_use]
pub fn caption_size(ctx: &egui::Context) -> f32 {
    theme::theme(ctx).size(TextRole::Caption)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vn_audio::{LfoWaveform, OscWaveform, Waveform, filter_response_db};

    fn run(width: f32, height: f32, add: impl FnMut(&mut Ui)) -> egui::FullOutput {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, height));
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

    #[test]
    fn a_knob_paints_and_keeps_idle_state() {
        let mut value = 800.0_f64;
        let output = run(320.0, 180.0, |ui| {
            let changed = Knob::new("Cutoff", &mut value, 20.0, 20_000.0)
                .unit("Hz")
                .logarithmic(true)
                .default_value(800.0)
                .show(ui);
            assert!(!changed, "no gesture, no change");
        });
        assert_eq!(value, 800.0);
        assert!(
            output.shapes.len() > 6,
            "the knob painted: {}",
            output.shapes.len()
        );
        let middle = (20.0_f64 * 20_000.0).sqrt();
        assert!((value_fraction(middle, 20.0, 20_000.0, true) - 0.5).abs() < 1e-12);
        assert!((value_from_fraction(0.0, 20.0, 20_000.0, true) - 20.0).abs() < 1e-9);
        assert!((value_from_fraction(1.0, 20.0, 20_000.0, true) - 20_000.0).abs() < 1e-6);
    }

    fn drag_knob(shift: bool) -> f64 {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let mut value = 50.0;
        {
            let mut frame = |events: Vec<egui::Event>, modifiers: egui::Modifiers| {
                vn_ui_test::step_events_with_modifiers(&context, 200.0, 180.0, modifiers, events, |ui| {
                    let _ = Knob::new("Value", &mut value, 0.0, 100.0).size(40.0).show(ui);
                })
            };
            let center = pos2(30.0, 28.0);
            let _ = frame(Vec::new(), egui::Modifiers::NONE);
            let _ = frame(
                vec![egui::Event::PointerButton {
                    pos: center,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                }],
                egui::Modifiers::NONE,
            );
            let modifiers = if shift {
                egui::Modifiers::SHIFT
            } else {
                egui::Modifiers::NONE
            };
            let _ = frame(
                vec![egui::Event::PointerMoved(pos2(center.x, center.y - 20.0))],
                modifiers,
            );
            let _ = frame(
                vec![egui::Event::PointerButton {
                    pos: pos2(center.x, center.y - 20.0),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                egui::Modifiers::NONE,
            );
        }
        value
    }

    #[test]
    fn a_knob_shift_drag_is_finer_than_a_plain_drag() {
        let plain = drag_knob(false);
        let fine = drag_knob(true);
        assert!(plain > 50.0, "plain drag moved the value: {plain}");
        assert!(fine > 50.0, "fine drag moved the value: {fine}");
        assert!(
            plain > fine,
            "Shift must make the drag finer: plain {plain}, fine {fine}"
        );
    }

    #[test]
    fn disabled_parameter_controls_ignore_pointer_input() {
        let descriptor = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_SYNC)
            .expect("the sync switch descriptor");
        let switch_context = egui::Context::default();
        theme::install(&switch_context, theme::Brand::CORE);
        theme::apply(&switch_context, true);
        let mut on = false;
        {
            let mut frame = |events: Vec<egui::Event>| {
                vn_ui_test::step_events(&switch_context, 320.0, 80.0, events, |ui| {
                    let _ = ParameterSwitch::from_descriptor(descriptor, &mut on)
                        .enabled(false)
                        .show(ui);
                })
            };
            frame(Vec::new());
            let position = pos2(10.0, 12.0);
            frame(vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }]);
            frame(vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }]);
            frame(Vec::new());
        }
        assert!(!on, "a disabled switch does not toggle");

        let knob_context = egui::Context::default();
        theme::install(&knob_context, theme::Brand::CORE);
        theme::apply(&knob_context, true);
        let mut value = 50.0;
        {
            let mut frame = |events: Vec<egui::Event>| {
                vn_ui_test::step_events(&knob_context, 200.0, 180.0, events, |ui| {
                    let _ = Knob::new("Value", &mut value, 0.0, 100.0).enabled(false).show(ui);
                })
            };
            let center = pos2(30.0, 28.0);
            frame(Vec::new());
            frame(vec![egui::Event::PointerButton {
                pos: center,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }]);
            let _ = frame(vec![egui::Event::PointerMoved(pos2(center.x, center.y - 20.0))]);
            frame(vec![egui::Event::PointerButton {
                pos: pos2(center.x, center.y - 20.0),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
        assert_eq!(value, 50.0, "a disabled knob does not move");
    }

    #[test]
    fn a_knob_binds_every_field_from_its_parameter_descriptor() {
        let descriptor = vn_audio::Envelope::PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::ATTACK)
            .expect("the attack descriptor");
        let mut value = 100.0;
        let knob = Knob::from_descriptor(descriptor, &mut value);
        assert_eq!(knob.label, descriptor.name);
        assert_eq!(knob.min, descriptor.min);
        assert_eq!(knob.max, descriptor.max);
        assert_eq!(knob.unit, descriptor.unit);
        assert_eq!(knob.decimals, usize::from(descriptor.precision));
        assert_eq!(
            knob.logarithmic,
            descriptor.scale == vn_audio::ParameterScale::Logarithmic
        );
        assert_eq!(knob.default_value, Some(descriptor.default));
    }

    #[test]
    fn a_knob_right_click_menu_resets_the_default() {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let mut value = 500.0_f64;
        let mut frame = |events: Vec<egui::Event>| {
            vn_ui_test::step_events(&context, 160.0, 120.0, events, |ui| {
                let _ = Knob::new("Cutoff", &mut value, 20.0, 20_000.0)
                    .default_value(800.0)
                    .show(ui);
            })
        };
        let _ = frame(Vec::new());
        let position = pos2(30.0, 25.0);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Secondary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Secondary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        let drawn = frame(Vec::new());
        let item = drawn
            .rect_of("Reset to default")
            .expect("the context menu paints the reset item");
        let position = item.center();
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(Vec::new());
        assert_eq!(value, 800.0);
    }

    #[test]
    fn parameter_value_text_uses_the_descriptor_display_form() {
        let attack = vn_audio::Envelope::PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::ATTACK)
            .expect("the attack descriptor");
        assert_eq!(
            parameter_value_text(attack, attack.default),
            value_text(attack.default, usize::from(attack.precision), attack.unit)
        );
        let waveform = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_WAVEFORM)
            .expect("the waveform descriptor");
        let choice = waveform.choices[0];
        assert_eq!(parameter_value_text(waveform, choice.value), choice.label);
        let pan = vn_audio::ChannelStrip::PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::PAN)
            .expect("the pan descriptor");
        assert_eq!(parameter_value_text(pan, 0.0), "C");
        assert_eq!(parameter_value_text(pan, -30.0), "L 30");
        assert_eq!(parameter_value_text(pan, 42.0), "R 42");
    }

    #[test]
    fn a_parameter_selector_and_switch_bind_their_descriptors() {
        let choice = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_WAVEFORM)
            .expect("the waveform choice descriptor");
        let switch = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_SYNC)
            .expect("the sync switch descriptor");
        let mut value = 0.0;
        let selector = ParameterSelector::from_descriptor(choice, &mut value, "waveform");
        assert_eq!(selector.descriptor, choice);
        assert_eq!(selector.salt, "waveform");
        let mut on = false;
        let switch_control = ParameterSwitch::from_descriptor(switch, &mut on);
        assert_eq!(switch_control.descriptor, switch);

        let output = run(320.0, 140.0, |ui| {
            let mut value = 0.0;
            assert!(
                !ParameterSelector::from_descriptor(choice, &mut value, "waveform").show(ui),
                "no selection, no change"
            );
            let mut on = false;
            assert!(
                !ParameterSwitch::from_descriptor(switch, &mut on).show(ui),
                "no click, no toggle"
            );
            let mut number = 0.0;
            assert!(
                !ParameterSelector::from_descriptor(
                    &vn_audio::Envelope::PARAMETERS[0],
                    &mut number,
                    "number"
                )
                .show(ui),
                "a numeric descriptor draws no choice control"
            );
        });
        assert!(output.shapes.len() > 2, "the selector and switch painted");
    }

    #[test]
    fn a_parameter_selector_cycles_with_arrow_keys_when_focused() {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let descriptor = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_WAVEFORM)
            .expect("the waveform choice descriptor");
        let first = descriptor.choices[0].value;
        let second = descriptor.choices[1].value;
        let mut value = first;
        let mut frame = |events: Vec<egui::Event>| {
            vn_ui_test::step_events(&context, 320.0, 120.0, events, |ui| {
                let _ = ParameterSelector::from_descriptor(descriptor, &mut value, "waveform").show(ui);
            })
        };
        let _ = frame(Vec::new());
        let position = pos2(60.0, 12.0);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(vec![egui::Event::Key {
            key: egui::Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(Vec::new());
        assert_eq!(value, second);
    }

    #[test]
    fn a_parameter_cycler_advances_on_left_click_and_rewinds_on_right_click() {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let descriptor = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_WAVEFORM)
            .expect("the waveform choice descriptor");
        let first = descriptor.choices[0].value;
        let second = descriptor.choices[1].value;
        let last = descriptor.choices[descriptor.choices.len() - 1].value;
        let mut value = first;
        let position = pos2(60.0, 12.0);
        let click = |value: &mut f64, button: egui::PointerButton| {
            let mut frame = |events: Vec<egui::Event>| {
                vn_ui_test::step_events(&context, 320.0, 120.0, events, |ui| {
                    let _ = ParameterCycler::from_descriptor(descriptor, value, "waveform").show(ui);
                })
            };
            let _ = frame(Vec::new());
            let _ = frame(vec![egui::Event::PointerMoved(position)]);
            let _ = frame(vec![egui::Event::PointerButton {
                pos: position,
                button,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }]);
            let _ = frame(vec![egui::Event::PointerButton {
                pos: position,
                button,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }]);
        };
        click(&mut value, egui::PointerButton::Primary);
        assert_eq!(value, second, "a primary click advances the waveform");
        click(&mut value, egui::PointerButton::Secondary);
        assert_eq!(value, first, "a secondary click goes back one waveform");
        click(&mut value, egui::PointerButton::Secondary);
        assert_eq!(value, last, "going back from the first wraps to the last");
    }

    #[test]
    fn a_parameter_slider_right_click_menu_resets_the_default() {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let descriptor = vn_audio::Envelope::PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::ATTACK)
            .expect("the attack descriptor");
        let mut value = descriptor.max;
        let mut frame = |events: Vec<egui::Event>| {
            vn_ui_test::step_events(&context, 320.0, 160.0, events, |ui| {
                let _ = ParameterSlider::from_descriptor(descriptor, &mut value).show(ui);
            })
        };
        let _ = frame(Vec::new());
        let position = pos2(120.0, 20.0);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Secondary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Secondary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        let drawn = frame(Vec::new());
        let item = drawn
            .rect_of("Reset to default")
            .expect("the slider context menu paints the reset item");
        let position = item.center();
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(Vec::new());
        assert_eq!(value, descriptor.default);
    }

    #[test]
    fn a_parameter_slider_binds_pan_and_log_descriptors() {
        let pan = vn_audio::ChannelStrip::PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::PAN)
            .expect("the pan descriptor");
        let attack = vn_audio::Envelope::PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::ATTACK)
            .expect("the attack descriptor");
        let mut value = 0.0;
        let slider = ParameterSlider::from_descriptor(pan, &mut value);
        assert_eq!(slider.descriptor, pan);
        let output = run(320.0, 160.0, |ui| {
            let mut value = 0.0;
            assert!(
                !ParameterSlider::from_descriptor(pan, &mut value).show(ui),
                "no gesture, no change"
            );
            let mut attack_value = 100.0;
            assert!(
                !ParameterSlider::from_descriptor(attack, &mut attack_value).show(ui),
                "no gesture, no change"
            );
        });
        assert!(output.shapes.len() > 2, "the sliders painted");
        assert_eq!(pan_text(0.0), "C");
        assert_eq!(pan_text(-30.0), "L 30");
        assert_eq!(pan_text(42.0), "R 42");
    }

    #[test]
    fn a_parameter_switch_toggles_on_a_headless_click() {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let descriptor = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_SYNC)
            .expect("the sync switch descriptor");
        let mut on = false;
        let mut frame = |events: Vec<egui::Event>| {
            vn_ui_test::step_events(&context, 320.0, 80.0, events, |ui| {
                let _ = ParameterSwitch::from_descriptor(descriptor, &mut on).show(ui);
            })
        };
        let _ = frame(Vec::new());
        let position = pos2(10.0, 12.0);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(Vec::new());
        assert!(on, "the switch toggled");
    }

    #[test]
    fn the_audio_views_expose_accessible_labels() {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let mut attack = 100.0;
        let mut decay = 200.0;
        let mut sustain = 50.0;
        let mut release = 300.0;
        let mut steps = [0.0; 4];
        let held = [false; 128];
        let samples = [0.0; 8];
        let choice = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_WAVEFORM)
            .expect("waveform choice");
        let switch = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_SYNC)
            .expect("sync switch");
        let mut waveform = 0.0;
        let mut sync = false;
        let mut drawn = vn_ui_test::Drawn::default();
        for _ in 0..4 {
            drawn = vn_ui_test::step(&context, 640.0, 720.0, |ui| {
                let _ = Knob::new("Cutoff", &mut attack, 20.0, 20_000.0).show(ui);
                let _ = ParameterSelector::from_descriptor(choice, &mut waveform, "wave").show(ui);
                let _ = ParameterSwitch::from_descriptor(switch, &mut sync).show(ui);
                let _ = WaveView::from_signal(Waveform::Sawtooth).show(ui);
                let _ = FilterResponseView::new(1.0, 1.0, 1_000.0, 0.71, 48_000.0).show(ui);
                let _ = EnvelopeView::new(attack, decay, sustain, release).show(ui);
                let _ = LfoView::new(LfoWaveform::Sine).show(ui);
                let _ = ScopeView::new(&samples).show(ui);
                let _ = StepSequencerView::new(&steps).show(ui);
                let _ = VoiceMeter::new(2, 32, -6.0).show(ui);
                let _ = EnvelopeEditor::new(&mut attack, &mut decay, &mut sustain, &mut release).show(ui);
                let _ = StepSequencerEditor::new(&mut steps).show(ui);
                let _ = KeyboardView::new(&held).show(ui);
            });
        }
        for label in [
            "Cutoff:",
            "Waveform:",
            "Sync",
            "Waveform preview",
            "Filter response preview",
            "Envelope preview",
            "LFO preview",
            "Output scope",
            "Step sequencer pattern",
            "2 of 32 voices",
            "Envelope editor:",
            "Step sequencer:",
            "Keyboard:",
        ] {
            assert!(
                drawn.accessible.iter().any(|(_, text)| text.contains(label)),
                "missing accessible label containing {label:?}; captured: {:?}",
                drawn.accessible
            );
        }
    }

    #[test]
    fn every_wave_and_filter_view_paints_from_pure_previews() {
        let output = run(640.0, 520.0, |ui| {
            WaveView::from_signal(Waveform::Sawtooth).height(60.0).show(ui);
            WaveView::from_oscillator(OscWaveform::ThreePyramid, 50.0)
                .height(60.0)
                .show(ui);
            FilterResponseView::new(1.0, 1.0, 1_000.0, 0.71, 48_000.0)
                .height(80.0)
                .show(ui);
            EnvelopeView::new(5.0, 200.0, 70.0, 100.0).height(70.0).show(ui);
            LfoView::new(LfoWaveform::SampleAndHold).height(50.0).show(ui);
        });
        assert!(
            output.shapes.len() > 8,
            "the views painted: {}",
            output.shapes.len()
        );
        assert!(filter_response_db(100.0, 48_000.0, 1.0, 1.0, 1_000.0, 0.71) > -1.0);

        // The curve is the only mark in these plots: no filled path and no cutoff guide.
        let filled_paths = output
            .shapes
            .iter()
            .filter(
                |clipped| matches!(&clipped.shape, Shape::Path(path) if path.fill != Color32::TRANSPARENT),
            )
            .count();
        assert_eq!(filled_paths, 0, "the previews must not paint filled shadows");
    }

    #[test]
    fn the_envelope_editor_drags_a_handle_and_keeps_the_value_in_range() {
        let ctx = egui::Context::default();
        theme::install(&ctx, theme::Brand::CORE);
        theme::apply(&ctx, true);
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 160.0));
        let editor_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 88.0));
        let mut attack = 100.0_f64;
        let mut decay = 200.0_f64;
        let mut sustain = 50.0_f64;
        let mut release = 300.0_f64;
        let mut frame = |events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(editor_rect)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    let _ = EnvelopeEditor::new(&mut attack, &mut decay, &mut sustain, &mut release)
                        .height(88.0)
                        .show(&mut child);
                },
            );
            output.textures_delta.clear();
            output.shapes.len()
        };
        // With attack 100, decay 200 and release 300 ms the sustain handle sits near x = 320
        // and the sustain level at half height.
        let press = pos2(320.0, 44.0);
        // The widget must exist for one frame before egui can hit-test the press against it.
        assert!(frame(Vec::new()) > 8);
        assert!(
            frame(vec![egui::Event::PointerButton {
                pos: press,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }]) > 8
        );
        assert!(frame(vec![egui::Event::PointerMoved(pos2(320.0, 8.0))]) > 8);
        assert!(sustain > 50.0, "the sustain drag changed it to {sustain}");
        assert!(sustain <= 100.0);
        assert_eq!(attack, 100.0);
        assert_eq!(decay, 200.0);
        assert_eq!(release, 300.0);
    }

    #[test]
    fn the_envelope_release_handle_changes_only_the_release_segment() {
        let ctx = egui::Context::default();
        theme::install(&ctx, theme::Brand::CORE);
        theme::apply(&ctx, true);
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 160.0));
        let editor_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 88.0));
        let mut attack = 100.0_f64;
        let mut decay = 200.0_f64;
        let mut sustain = 50.0_f64;
        let mut release = 300.0_f64;
        let press = envelope_shape(editor_rect, attack, decay, sustain, release).handles[3];
        let mut frame = |events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(editor_rect)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    let _ = EnvelopeEditor::new(&mut attack, &mut decay, &mut sustain, &mut release)
                        .height(88.0)
                        .show(&mut child);
                },
            );
            output.textures_delta.clear();
            output.shapes.len()
        };
        let _ = frame(Vec::new());
        let _ = frame(vec![egui::Event::PointerButton {
            pos: press,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(vec![egui::Event::PointerMoved(pos2(press.x - 40.0, press.y))]);
        assert!(
            release > 300.0,
            "dragging the release start left lengthens it: {release}"
        );
        assert_eq!(attack, 100.0);
        assert_eq!(decay, 200.0);
        assert_eq!(sustain, 50.0);
    }

    #[test]
    fn the_keyboard_paints_and_emits_note_events_for_a_press_and_release() {
        let ctx = egui::Context::default();
        theme::install(&ctx, theme::Brand::CORE);
        theme::apply(&ctx, true);
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 160.0));
        let held = [false; 128];
        let key_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 80.0));
        let position = pos2(120.0, 20.0);
        let run = |ctx: &egui::Context, events: Vec<egui::Event>| {
            let mut released = Vec::new();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(key_rect)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    released = KeyboardView::new(&held).height(80.0).show(&mut child);
                },
            );
            output.textures_delta.clear();
            (released, output.shapes.len())
        };
        let (events, shapes) = run(
            &ctx,
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(events.len(), 1, "one press, one note-on: {events:?}");
        assert!(matches!(events[0], KeyboardEvent::NoteOn { .. }));
        assert!(shapes > 20, "the keyboard painted: {shapes}");
        let (events, _) = run(
            &ctx,
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(events.len(), 1, "one release, one note-off: {events:?}");
        assert!(matches!(events[0], KeyboardEvent::NoteOff { .. }));
    }

    #[test]
    fn the_keyboard_emits_note_off_and_note_on_when_a_drag_changes_key() {
        let ctx = egui::Context::default();
        theme::install(&ctx, theme::Brand::CORE);
        theme::apply(&ctx, true);
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 160.0));
        let held = [false; 128];
        let key_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 80.0));
        let press = pos2(125.7, 70.0);
        let drag = pos2(194.3, 70.0);
        let run = |ctx: &egui::Context, events: Vec<egui::Event>| {
            let mut released = Vec::new();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(key_rect)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    released = KeyboardView::new(&held).height(80.0).show(&mut child);
                },
            );
            output.textures_delta.clear();
            released
        };
        let press_events = run(
            &ctx,
            vec![egui::Event::PointerButton {
                pos: press,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let KeyboardEvent::NoteOn { note: first, .. } = press_events[0] else {
            panic!("expected the press to send NoteOn: {press_events:?}");
        };
        let drag_events = run(&ctx, vec![egui::Event::PointerMoved(drag)]);
        assert_eq!(
            drag_events.len(),
            2,
            "a drag to another key closes the old note and opens the new one: {drag_events:?}"
        );
        assert!(matches!(
            drag_events[0],
            KeyboardEvent::NoteOff { note } if note == first
        ));
        let KeyboardEvent::NoteOn { note: second, .. } = drag_events[1] else {
            panic!("expected the drag to send NoteOn: {drag_events:?}");
        };
        assert_ne!(first, second);
        let release_events = run(
            &ctx,
            vec![egui::Event::PointerButton {
                pos: drag,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(release_events.len(), 1, "release sends one note-off");
        assert!(
            matches!(release_events[0], KeyboardEvent::NoteOff { note } if note == second),
            "release closes the dragged-to note: {release_events:?}"
        );
    }

    #[test]
    fn scope_steps_matrix_and_voice_meter_paint_without_data() {
        let samples = [0.0_f64, 0.25, -0.5, 1.0];
        let steps = [0.2_f64, 0.8, 0.5, 0.0];
        let mut editable = [0.2_f64, -0.4, 0.9, 0.0];
        let rows = [
            ModMatrixRow {
                source: "Velocity",
                destination: "Amp",
                depth: 1.0,
                highlighted: false,
            },
            ModMatrixRow {
                source: "LFO",
                destination: "Cutoff",
                depth: -0.35,
                highlighted: true,
            },
        ];
        let meters = [
            ModMeterRow {
                label: "Velocity",
                value: 0.8,
                highlighted: true,
            },
            ModMeterRow {
                label: "LFO 1",
                value: -0.4,
                highlighted: false,
            },
        ];
        let output = run(640.0, 420.0, |ui| {
            ScopeView::new(&samples).height(60.0).show(ui);
            StepSequencerView::new(&steps).playhead(1).height(60.0).show(ui);
            assert!(
                !StepSequencerEditor::new(&mut editable)
                    .playhead(2)
                    .height(60.0)
                    .show(ui)
            );
            ModMatrixView::new(&rows).show(ui);
            ModMeterView::new(&meters).show(ui);
            VoiceMeter::new(2, 32, -6.0).show(ui);
        });
        assert!(
            output.shapes.len() > 20,
            "the views painted: {}",
            output.shapes.len()
        );

        let empty = run(320.0, 200.0, |ui| {
            ScopeView::new(&[]).show(ui);
            StepSequencerView::new(&[]).show(ui);
            let mut no_steps: [f64; 0] = [];
            assert!(!StepSequencerEditor::new(&mut no_steps).show(ui));
            ModMatrixView::new(&[]).show(ui);
            ModMeterView::new(&[]).show(ui);
            VoiceMeter::new(0, 1, f64::NAN).show(ui);
        });
        assert!(
            empty.shapes.len() > 8,
            "the empty states painted: {}",
            empty.shapes.len()
        );
    }

    #[test]
    fn the_bare_scope_paints_a_centre_line_without_its_own_card() {
        let bare = run(200.0, 40.0, |ui| {
            ScopeView::new(&[]).bare().height(36.0).show(ui);
        });
        let bare_shapes = bare.shapes.len();
        let framed = run(200.0, 40.0, |ui| {
            ScopeView::new(&[]).height(36.0).show(ui);
        });
        assert!(
            bare_shapes >= 1 && bare_shapes < framed.shapes.len(),
            "the bare scope keeps only the centre line: {bare_shapes} vs {}",
            framed.shapes.len()
        );
    }

    #[test]
    fn the_small_amber_knob_is_the_second_knob_type_and_keeps_the_same_contract() {
        let mut value = 0.25_f64;
        let output = run(220.0, 180.0, |ui| {
            assert!(
                !Knob::new("Amount", &mut value, 0.0, 1.0)
                    .small()
                    .amber()
                    .default_value(0.5)
                    .show(ui)
            );
        });
        assert_eq!(value, 0.25);
        assert!(
            output.shapes.len() > 4,
            "the amber knob painted: {}",
            output.shapes.len()
        );
    }

    #[test]
    fn the_level_bar_binds_its_descriptor_and_paints_from_the_value() {
        let descriptor = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_LEVEL)
            .expect("the oscillator level descriptor");
        let mut value = 40.0_f64;
        let output = run(160.0, 160.0, |ui| {
            assert!(
                !LevelBar::from_descriptor(descriptor, &mut value)
                    .label("OSC1")
                    .show(ui)
            );
        });
        assert_eq!(value, 40.0);
        assert!(
            output.shapes.len() > 2,
            "the level bar painted: {}",
            output.shapes.len()
        );
    }

    #[test]
    fn the_envelope_handles_show_a_grab_cursor() {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let mut attack = 100.0_f64;
        let mut decay = 100.0_f64;
        let mut sustain = 50.0_f64;
        let mut release = 100.0_f64;
        let mut frame = |events: Vec<egui::Event>| {
            let drawn = vn_ui_test::step_events(&context, 320.0, 120.0, events, |ui| {
                let _ = EnvelopeEditor::new(&mut attack, &mut decay, &mut sustain, &mut release)
                    .height(80.0)
                    .show(ui);
            });
            drawn
                .output
                .expect("the frame output")
                .platform_output
                .cursor_icon
        };
        let _ = frame(Vec::new());
        let horizontal = frame(vec![egui::Event::PointerMoved(pos2(74.0, 8.0))]);
        assert_eq!(horizontal, CursorIcon::Grab);
        let vertical = frame(vec![egui::Event::PointerMoved(pos2(187.0, 40.0))]);
        assert_eq!(vertical, CursorIcon::Grab);
    }

    #[test]
    fn the_step_editor_shows_a_vertical_resize_cursor() {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let mut steps = [0.25_f64; 8];
        let mut frame = |events: Vec<egui::Event>| {
            let drawn = vn_ui_test::step_events(&context, 320.0, 120.0, events, |ui| {
                let _ = StepSequencerEditor::new(&mut steps).height(80.0).show(ui);
            });
            drawn
                .output
                .expect("the frame output")
                .platform_output
                .cursor_icon
        };
        let _ = frame(Vec::new());
        assert_eq!(
            frame(vec![egui::Event::PointerMoved(pos2(40.0, 40.0))]),
            CursorIcon::ResizeVertical
        );
    }

    #[test]
    fn the_xy_pad_clamps_bad_axes_and_drags_with_the_vertical_axis_inverted() {
        let mut x = f64::NAN;
        let mut y = f64::INFINITY;
        let output = run(180.0, 180.0, |ui| {
            assert!(!XyPad::new("Vowel XY", &mut x, &mut y).size(100.0).show(ui));
        });
        assert_eq!((x, y), (0.5, 0.5));
        assert!(
            output.shapes.len() > 8,
            "the pad painted: {}",
            output.shapes.len()
        );

        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let mut x = 0.2;
        let mut y = 0.8;
        {
            let mut frame = |events: Vec<egui::Event>| {
                let _ = vn_ui_test::step_events_with_modifiers(
                    &context,
                    180.0,
                    180.0,
                    egui::Modifiers::NONE,
                    events,
                    |ui| {
                        let _ = XyPad::new("Vowel XY", &mut x, &mut y).size(100.0).show(ui);
                    },
                );
            };
            frame(Vec::new());
            frame(vec![egui::Event::PointerButton {
                pos: pos2(50.0, 50.0),
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }]);
            frame(vec![egui::Event::PointerMoved(pos2(99.0, 99.0))]);
            frame(vec![egui::Event::PointerButton {
                pos: pos2(99.0, 99.0),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
        assert!(x > 0.9, "the drag moved x: {x}");
        assert!(y < 0.1, "the drag moved y down: {y}");
    }

    #[test]
    fn the_formant_view_and_destination_overlay_paint_their_contracts() {
        let drawn = vn_ui_test::draw(420.0, 380.0, |ui| {
            let mut pad_x = 0.5;
            let mut pad_y = 0.5;
            XyPad::new("Vowel XY", &mut pad_x, &mut pad_y).show(ui);
            FormantResponseView::new(0.5, 0.5, FormantTuning::default(), 48_000.0).show(ui);
            let rows = [
                ModulationOverlayRow {
                    source: "Velocity",
                    depth: 1.0,
                },
                ModulationOverlayRow {
                    source: "LFO 1",
                    depth: -0.4,
                },
                ModulationOverlayRow {
                    source: "Timbre",
                    depth: f64::NAN,
                },
            ];
            ModulationOverlay::new("Cutoff", &rows).show(ui);
            let none: [ModulationOverlayRow<'_>; 0] = [];
            ModulationOverlay::new("Amp gain", &none).show(ui);
        });
        assert!(drawn.contains("Destination overlay · Cutoff"));
        assert!(drawn.contains("Velocity"));
        assert!(drawn.contains("-0.40"));
        assert!(drawn.contains("No routes reach this destination."));
        assert!(
            drawn
                .accessible
                .iter()
                .any(|(role, label)| *role == egui::Role::Image && label == "Formant response preview"),
            "the response view is accessible: {:?}",
            drawn.accessible
        );
        assert!(
            drawn
                .accessible
                .iter()
                .any(|(role, label)| *role == egui::Role::Image && label == "Destination overlay for Cutoff"),
            "the destination overlay is accessible: {:?}",
            drawn.accessible
        );
        assert!(
            drawn
                .accessible
                .iter()
                .any(|(role, label)| *role == egui::Role::Slider && label.starts_with("Vowel XY")),
            "the pad reports its role and label: {:?}",
            drawn.accessible
        );
    }

    #[test]
    fn a_tight_knob_shrinks_its_margins_before_it_exceeds_the_slot() {
        let mut value = 50.0_f64;
        let mut used = Rect::NOTHING;
        let output = run(160.0, 140.0, |ui| {
            let result = ui.allocate_ui_with_layout(
                Vec2::new(44.0, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(44.0);
                    let changed = Knob::new("Cutoff", &mut value, 0.0, 100.0).show(ui);
                    assert!(!changed);
                    ui.min_rect()
                },
            );
            used = result.inner;
        });
        assert!(
            used.width() <= 44.5,
            "the compact knob stays inside its slot: {used:?}"
        );
        assert!(
            used.height() >= 24.0,
            "the compact knob keeps a 24 px hit target: {used:?}"
        );
        assert!(output.shapes.len() > 4, "the compact knob painted");
    }

    #[test]
    fn a_modulation_destination_keeps_its_accessible_label_and_reports_the_depth() {
        let mut value = 1200.0_f64;
        let drawn = vn_ui_test::draw(220.0, 140.0, |ui| {
            let _ = Knob::new("Cutoff", &mut value, 20.0, 20_000.0)
                .modulation(Some(-0.4))
                .show(ui);
        });
        assert_eq!(value, 1200.0, "a highlight paints and never changes the value");
        assert!(
            drawn.accessible.iter().any(|(role, label)| {
                *role == egui::Role::Slider
                    && label.starts_with("Cutoff")
                    && label.contains("modulated -0.40")
            }),
            "the highlight keeps the label and exposes its depth: {:?}",
            drawn.accessible
        );
    }

    #[test]
    fn the_text_slider_binds_its_descriptor_drags_and_clamps_non_finite_values() {
        let descriptor = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_UNISON)
            .expect("the unison descriptor");
        let mut bad = f64::NAN;
        let drawn = vn_ui_test::draw(220.0, 80.0, |ui| {
            let changed = TextSlider::from_descriptor(descriptor, &mut bad)
                .width(160.0)
                .show(ui);
            assert!(!changed, "no gesture, no change");
        });
        assert_eq!(bad, descriptor.default, "a non-finite value reads as the default");
        assert!(
            drawn
                .accessible
                .iter()
                .any(|(role, label)| *role == egui::Role::Slider && label.starts_with("Unison")),
            "the text slider exposes its descriptor name: {:?}",
            drawn.accessible
        );
        assert!(drawn.contains("Unison"));

        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let mut value = 1.0_f64;
        {
            let mut frame = |events: Vec<egui::Event>| {
                let _ = vn_ui_test::step_events(&context, 240.0, 80.0, events, |ui| {
                    let _ = TextSlider::from_descriptor(descriptor, &mut value)
                        .width(160.0)
                        .show(ui);
                });
            };
            frame(Vec::new());
            let at = pos2(150.0, 23.0);
            frame(vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }]);
            frame(vec![egui::Event::PointerMoved(at)]);
            frame(vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
        assert!(value > 1.0, "the drag moved the text slider: {value}");
    }

    #[test]
    fn the_modulation_slider_is_a_signed_strip_with_keyboard_and_pointer_parity() {
        let descriptor = vn_audio::MODULATION_PARAMETERS
            .first()
            .expect("the first route-depth descriptor");
        let mut bad = f64::NAN;
        let drawn = vn_ui_test::draw(240.0, 80.0, |ui| {
            let _ = ModulationSlider::from_descriptor(descriptor, &mut bad)
                .label("Depth")
                .show(ui);
        });
        assert_eq!(bad, 0.0, "a non-finite route depth reads as zero");
        assert!(drawn.contains("Depth"));
        assert!(drawn.contains("+0.00"));
        assert!(
            drawn
                .accessible
                .iter()
                .any(|(role, label)| *role == egui::Role::Slider && label.starts_with("Row 1 depth")),
            "the strip exposes the descriptor role and label: {:?}",
            drawn.accessible
        );

        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let mut value = 0.0_f64;
        {
            let mut frame = |events: Vec<egui::Event>| {
                let _ = vn_ui_test::step_events(&context, 240.0, 80.0, events, |ui| {
                    let _ = ModulationSlider::from_descriptor(descriptor, &mut value)
                        .label("Depth")
                        .width(160.0)
                        .show(ui);
                });
            };
            frame(Vec::new());
            let at = pos2(20.0, 18.0);
            frame(vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }]);
            frame(vec![egui::Event::PointerMoved(at)]);
            frame(vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
        assert!(
            value < 0.0,
            "clicking left of centre sets a negative depth: {value}"
        );
    }

    #[test]
    fn a_knob_modulation_menu_queues_connect_and_disconnect() {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let descriptor = vn_audio::Filter::PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::CUTOFF)
            .expect("the cutoff descriptor");
        let mut value = 500.0_f64;
        let mut frame = |events: Vec<egui::Event>, connected: bool| {
            vn_ui_test::step_events(&context, 240.0, 160.0, events, |ui| {
                let menu = ModulationMenu::new(
                    ModulationTarget::Cutoff,
                    Some("LFO 1"),
                    connected,
                    usize::from(connected),
                    true,
                );
                let _ = Knob::from_descriptor(descriptor, &mut value)
                    .modulation_menu(menu)
                    .show(ui);
            })
        };
        let _ = frame(Vec::new(), false);
        let position = pos2(30.0, 25.0);
        let _ = frame(
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Secondary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            false,
        );
        let _ = frame(
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Secondary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            false,
        );
        let drawn = frame(Vec::new(), false);
        let item = drawn
            .rect_of("Connect LFO 1 to Cutoff")
            .expect("the context menu offers the connection");
        let position = item.center();
        let _ = frame(
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            false,
        );
        let _ = frame(
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            false,
        );
        let _ = frame(Vec::new(), false);
        assert_eq!(
            take_modulation_menu_actions(&context),
            vec![ModulationMenuAction::Connect {
                target: ModulationTarget::Cutoff,
                source: "LFO 1".to_owned(),
            }]
        );

        let _ = frame(Vec::new(), true);
        let knob = pos2(30.0, 25.0);
        let _ = frame(
            vec![egui::Event::PointerButton {
                pos: knob,
                button: egui::PointerButton::Secondary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            true,
        );
        let _ = frame(
            vec![egui::Event::PointerButton {
                pos: knob,
                button: egui::PointerButton::Secondary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            true,
        );
        let drawn = frame(Vec::new(), true);
        let item = drawn
            .rect_of("Disconnect LFO 1 from Cutoff")
            .expect("the context menu offers the removal");
        let position = item.center();
        let _ = frame(
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            true,
        );
        let _ = frame(
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            true,
        );
        let _ = frame(Vec::new(), true);
        assert_eq!(
            take_modulation_menu_actions(&context),
            vec![ModulationMenuAction::Disconnect {
                target: ModulationTarget::Cutoff,
                source: "LFO 1".to_owned(),
            }]
        );
    }

    #[test]
    fn a_knob_modulation_drag_adjusts_depth_instead_of_value() {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let descriptor = vn_audio::Filter::PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::CUTOFF)
            .expect("the cutoff descriptor");
        let mut value = 500.0_f64;
        let mut frame = |events: Vec<egui::Event>| {
            vn_ui_test::step_events(&context, 240.0, 160.0, events, |ui| {
                let menu = ModulationMenu::new(ModulationTarget::Cutoff, Some("LFO 1"), true, 1, true);
                let _ = Knob::from_descriptor(descriptor, &mut value)
                    .modulation_menu(menu)
                    .show(ui);
            })
        };
        let _ = frame(Vec::new());
        let center = pos2(30.0, 28.0);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: center,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(vec![egui::Event::PointerMoved(pos2(center.x, center.y - 20.0))]);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: pos2(center.x, center.y - 20.0),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        let actions = take_modulation_menu_actions(&context);
        assert!(
            actions.iter().any(|action| matches!(
                action,
                ModulationMenuAction::Adjust {
                    target: ModulationTarget::Cutoff,
                    source,
                    delta,
                } if source == "LFO 1" && *delta > 0.0
            )),
            "the drag queues a positive depth adjustment: {actions:?}"
        );
        assert_eq!(value, 500.0, "the knob's own value must not move");
    }

    #[test]
    fn the_formant_tuner_board_keeps_all_four_bands_descriptor_bound() {
        let mut tune = [0.0_f64; FORMANT_BAND_COUNT];
        let mut resonance = [100.0_f64; FORMANT_BAND_COUNT];
        let mut level = [0.0_f64; FORMANT_BAND_COUNT];
        let drawn = vn_ui_test::draw(520.0, 360.0, |ui| {
            let _ = FormantTuner::new(&mut tune, &mut resonance, &mut level).show(ui);
        });
        for band in 1..=FORMANT_BAND_COUNT {
            for control in ["tune", "resonance", "level"] {
                let expected = format!("Band {band} {control}");
                assert!(
                    drawn
                        .accessible
                        .iter()
                        .any(|(role, label)| { *role == egui::Role::Slider && label.starts_with(&expected) }),
                    "missing {expected:?}: {:?}",
                    drawn.accessible
                );
            }
        }
        assert!(
            drawn
                .accessible
                .iter()
                .filter(|(role, label)| *role == egui::Role::Slider && label.starts_with("Band "))
                .count()
                == FORMANT_BAND_COUNT * 3,
            "every band control is an accessible slider: {:?}",
            drawn.accessible
        );
    }
}
