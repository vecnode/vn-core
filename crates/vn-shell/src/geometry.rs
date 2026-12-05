//! Window geometry and the commands that move a window.
//!
//! A window is geometry before it is anything else: a size, a position, a monitor, a
//! maximised flag. Every application in the suite remembered the screen and the palette but
//! not the window, so every launch threw away where the person had put it. This module is
//! the missing value and the pure arithmetic around it.
//!
//! Three rules hold it together:
//!
//! - **The arithmetic is pure.** [`WindowGeometry::resolved`] takes the monitor's rectangle
//!   and the application's limits and returns a geometry that fits. It allocates nothing,
//!   reads no clock and cannot panic on a hostile value: a non-finite size becomes the
//!   minimum, a non-finite position becomes the centre, and a window larger than the monitor
//!   is clamped to it.
//! - **The controller is the only state.** [`WindowState`] holds the last known geometry and
//!   turns it into [`egui::ViewportCommand`]s. The window manager is the authority; the
//!   state is a cache of what it told us, not a second window.
//! - **The file is the application's.** [`GeometryPrefs`] wraps [`vn_platform::store::JsonFile`],
//!   so a corrupt file is a sentence and the default, never a window that does not open.
//!
//! egui reports the current monitor's **size**, not its origin. A single-monitor window is
//! therefore clamped exactly; a window on a second monitor is left where the operating
//! system put it, because moving it to a guessed origin is worse than trusting the OS. A
//! host that can enumerate monitor rectangles can call [`WindowGeometry::resolved`] itself.

use egui::{Context, Pos2, Rect, Vec2, ViewportCommand, ViewportInfo, pos2, vec2};
use serde::{Deserialize, Serialize};
use vn_platform::store::{JsonFile, StoreError};
use vn_ui::theme::Geometry;

/// The window's size, position and state, in egui points.
///
/// `position` is the outer top-left corner, which is what a window manager moves;
/// `size` is the inner content size, which is what a layout is given. A missing position
/// means "let the operating system place it the first time"; after that the observed
/// position is written back. `maximized` and `fullscreen` are stored beside the restore
/// geometry so a window can be un-maximised to the size it had before.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowGeometry {
    /// The outer top-left corner, in monitor space, or `None` before the first observation.
    pub position: Option<[f32; 2]>,
    /// The inner size, in egui points.
    pub size: [f32; 2],
    /// Whether the window is maximised.
    pub maximized: bool,
    /// Whether the window is in borderless fullscreen.
    pub fullscreen: bool,
}

impl Default for WindowGeometry {
    fn default() -> Self {
        Self {
            position: None,
            size: [1_280.0, 800.0],
            maximized: false,
            fullscreen: false,
        }
    }
}

impl WindowGeometry {
    /// The brand's starting geometry, with no position and no state flags.
    #[must_use]
    pub fn from_brand(geometry: &Geometry) -> Self {
        Self {
            position: None,
            size: geometry.window_start,
            maximized: false,
            fullscreen: false,
        }
    }

    /// The size as an egui vector.
    #[must_use]
    pub fn size_vec(self) -> Vec2 {
        vec2(self.size[0], self.size[1])
    }

    /// The position as an egui point, when there is one.
    #[must_use]
    pub fn position_pos(self) -> Option<Pos2> {
        self.position.map(|[x, y]| pos2(x, y))
    }

    /// The geometry the viewport reported, if it reported enough to know.
    ///
    /// A viewport without an inner rectangle is `None`; a viewport without an outer
    /// rectangle (Wayland) keeps the position unknown rather than inventing one.
    #[must_use]
    pub fn from_viewport(info: &ViewportInfo) -> Option<Self> {
        let size = info
            .inner_rect
            .map(|rect| rect.size())
            .or_else(|| info.outer_rect.map(|rect| rect.size()))?;
        if !size.x.is_finite() || !size.y.is_finite() || size.x <= 0.0 || size.y <= 0.0 {
            return None;
        }
        let position = info.outer_rect.map(|rect| [rect.min.x, rect.min.y]);
        Some(Self {
            position,
            size: [size.x, size.y],
            maximized: info.maximized.unwrap_or(false),
            fullscreen: info.fullscreen.unwrap_or(false),
        })
    }

    /// A finite, minimum-sized version of this geometry, with no monitor to clamp to.
    ///
    /// `fallback` is the size a missing or non-finite value takes — the brand's starting
    /// size at launch, the minimum in a running window.
    #[must_use]
    pub fn sanitised(self, limits: &GeometryLimits, fallback: Vec2) -> Self {
        let min = vec2(limits.min.x.max(1.0), limits.min.y.max(1.0));
        let max = limits.max.map(|max| vec2(max.x.max(min.x), max.y.max(min.y)));
        let fallback = vec2(fallback.x.max(min.x), fallback.y.max(min.y));
        let mut size = if self.size[0].is_finite()
            && self.size[1].is_finite()
            && self.size[0] > 0.0
            && self.size[1] > 0.0
        {
            vec2(self.size[0], self.size[1])
        } else {
            fallback
        };
        size = vec2(size.x.max(min.x), size.y.max(min.y));
        if let Some(max) = max {
            size = vec2(size.x.min(max.x), size.y.min(max.y));
        }
        let position = self
            .position
            .filter(|position| position[0].is_finite() && position[1].is_finite());
        Self {
            position,
            size: [size.x, size.y],
            maximized: self.maximized,
            fullscreen: self.fullscreen,
        }
    }

    /// The geometry clamped to a monitor rectangle and the application's limits.
    ///
    /// The result always has a finite position inside `area` enough to grab: a window that
    /// was saved on a monitor that no longer exists is pulled back, and a size larger than
    /// the monitor is reduced to it rather than left half off the screen.
    #[must_use]
    pub fn resolved(self, area: Rect, limits: &GeometryLimits) -> Self {
        let area = sane_area(area);
        let base = self.sanitised(limits, limits.min);
        let area_size = vec2(area.width().max(1.0), area.height().max(1.0));
        let min = vec2(
            limits.min.x.max(1.0).min(area_size.x),
            limits.min.y.max(1.0).min(area_size.y),
        );
        let max = limits.max.unwrap_or(area_size);
        let max = vec2(
            max.x.max(min.x).min(area_size.x),
            max.y.max(min.y).min(area_size.y),
        );
        let size = vec2(base.size[0].clamp(min.x, max.x), base.size[1].clamp(min.y, max.y));
        let margin = limits.margin.max(0.0).min(size.x).min(size.y);
        let proposed = base
            .position_pos()
            .unwrap_or_else(|| pos2(area.center().x - size.x * 0.5, area.center().y - size.y * 0.5));
        let x = clamp_between(proposed.x, area.left() - size.x + margin, area.right() - margin);
        let y = clamp_between(proposed.y, area.top(), area.bottom() - margin);
        Self {
            position: Some([x, y]),
            size: [size.x, size.y],
            maximized: self.maximized,
            fullscreen: self.fullscreen,
        }
    }
}

/// The minimum, maximum and grab margin a window is held to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GeometryLimits {
    /// The smallest inner size the window accepts.
    pub min: Vec2,
    /// The largest inner size, or `None` for the monitor's size.
    pub max: Option<Vec2>,
    /// How much of the window must remain on screen to be grabbed.
    pub margin: f32,
}

impl GeometryLimits {
    /// The suite's limits for a brand: its minimum size, the monitor's maximum, a 48-point
    /// grab margin.
    #[must_use]
    pub fn from_brand(geometry: &Geometry) -> Self {
        Self {
            min: vec2(geometry.window_min[0], geometry.window_min[1]),
            max: None,
            margin: 48.0,
        }
    }
}

/// The last geometry the viewport reported, and the commands that change it.
#[derive(Debug)]
pub struct WindowState {
    geometry: WindowGeometry,
    limits: GeometryLimits,
    dirty: bool,
}

impl WindowState {
    /// A state starting from `geometry` and held to `limits`.
    #[must_use]
    pub fn new(geometry: WindowGeometry, limits: GeometryLimits) -> Self {
        Self {
            geometry,
            limits,
            dirty: false,
        }
    }

    /// The geometry in force.
    #[must_use]
    pub fn geometry(&self) -> WindowGeometry {
        self.geometry
    }

    /// The limits in force.
    #[must_use]
    pub fn limits(&self) -> &GeometryLimits {
        &self.limits
    }

    /// Whether the geometry changed since the last [`Self::take_dirty`].
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Take the changed flag.
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    /// Read the viewport and record what it said.
    ///
    /// A maximised or fullscreen window keeps its restore size: the viewport's rectangle is
    /// the whole screen in that state, and overwriting the stored size would lose the
    /// geometry the person returns to. Returns `true` when the stored geometry changed.
    pub fn observe(&mut self, info: &ViewportInfo) -> bool {
        let maximized = info.maximized.unwrap_or(self.geometry.maximized);
        let fullscreen = info.fullscreen.unwrap_or(self.geometry.fullscreen);
        if maximized || fullscreen {
            if maximized == self.geometry.maximized && fullscreen == self.geometry.fullscreen {
                return false;
            }
            self.geometry.maximized = maximized;
            self.geometry.fullscreen = fullscreen;
            self.dirty = true;
            return true;
        }
        let Some(mut next) = WindowGeometry::from_viewport(info) else {
            return false;
        };
        if next.position.is_none() {
            next.position = self.geometry.position;
        }
        next.maximized = false;
        next.fullscreen = false;
        if next == self.geometry {
            return false;
        }
        self.geometry = next;
        self.dirty = true;
        true
    }

    /// The monitor rectangle egui reports, in points at the origin.
    ///
    /// `None` when the backend has not said yet, which is every frame before the window is
    /// mapped on some platforms.
    #[must_use]
    pub fn area(info: &ViewportInfo) -> Option<Rect> {
        let size = info.monitor_size?;
        if !size.x.is_finite() || !size.y.is_finite() || size.x <= 0.0 || size.y <= 0.0 {
            return None;
        }
        Some(Rect::from_min_size(Pos2::ZERO, size))
    }

    /// Centre the window on the monitor and apply it.
    pub fn center(&mut self, info: &ViewportInfo) -> bool {
        let Some(area) = Self::area(info) else {
            return false;
        };
        let mut geometry = self.geometry.resolved(area, &self.limits);
        geometry.position = Some([
            area.center().x - geometry.size[0] * 0.5,
            area.center().y - geometry.size[1] * 0.5,
        ]);
        self.geometry = geometry;
        self.dirty = true;
        true
    }

    /// Send the stored geometry to the window manager.
    pub fn apply(&self, context: &Context) {
        if !self.geometry.maximized && !self.geometry.fullscreen {
            if let Some(position) = self.geometry.position_pos() {
                context.send_viewport_cmd(ViewportCommand::OuterPosition(position));
            }
            context.send_viewport_cmd(ViewportCommand::InnerSize(self.geometry.size_vec()));
        }
        context.send_viewport_cmd(ViewportCommand::Maximized(self.geometry.maximized));
        context.send_viewport_cmd(ViewportCommand::Fullscreen(self.geometry.fullscreen));
    }

    /// Maximise or restore. Maximising leaves fullscreen; restoring applies the stored
    /// position and size.
    pub fn maximize(&mut self, context: &Context, maximized: bool) {
        self.geometry.maximized = maximized;
        if maximized {
            self.geometry.fullscreen = false;
            context.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        }
        context.send_viewport_cmd(ViewportCommand::Maximized(maximized));
        if !maximized {
            self.apply(context);
        }
        self.dirty = true;
    }

    /// Enter or leave borderless fullscreen.
    pub fn fullscreen(&mut self, context: &Context, fullscreen: bool) {
        self.geometry.fullscreen = fullscreen;
        if fullscreen {
            self.geometry.maximized = false;
            context.send_viewport_cmd(ViewportCommand::Maximized(false));
        }
        context.send_viewport_cmd(ViewportCommand::Fullscreen(fullscreen));
        if !fullscreen {
            self.apply(context);
        }
        self.dirty = true;
    }

    /// Leave maximised and fullscreen and apply the stored geometry.
    pub fn restore(&mut self, context: &Context) {
        self.geometry.maximized = false;
        self.geometry.fullscreen = false;
        self.apply(context);
        self.dirty = true;
    }

    /// Minimise the window.
    pub fn minimize(&self, context: &Context) {
        context.send_viewport_cmd(ViewportCommand::Minimized(true));
    }

    /// Give the window focus.
    pub fn focus(&self, context: &Context) {
        context.send_viewport_cmd(ViewportCommand::Focus);
    }
}

/// The window geometry file and its current value.
#[derive(Debug)]
pub struct GeometryPrefs {
    file: JsonFile<WindowGeometry>,
    value: WindowGeometry,
    warning: Option<String>,
}

impl GeometryPrefs {
    /// Read the geometry at `path`, using `default` when the file is missing or unusable.
    #[must_use]
    pub fn load(path: impl AsRef<std::path::Path>, default: WindowGeometry) -> Self {
        let file = JsonFile::<WindowGeometry>::new(path.as_ref());
        let load = file.load();
        let value = if load.is_loaded() { load.value } else { default };
        Self {
            warning: load.warning().map(str::to_owned),
            value,
            file,
        }
    }

    /// The value in force.
    #[must_use]
    pub fn value(&self) -> &WindowGeometry {
        &self.value
    }

    /// The sentence to show when the file could not be used, if it could not.
    #[must_use]
    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }

    /// Replace the value in memory.
    pub fn set(&mut self, value: WindowGeometry) {
        self.value = value;
    }

    /// Write the value back.
    ///
    /// # Errors
    ///
    /// The file cannot be serialised or replaced.
    pub fn save(&self) -> Result<(), StoreError> {
        self.file.save(&self.value)
    }

    /// The path this file lives at.
    #[must_use]
    pub fn path(&self) -> &std::path::Path {
        self.file.path()
    }
}

fn sane_area(area: Rect) -> Rect {
    if area.min.is_finite() && area.max.is_finite() && area.width() > 1.0 && area.height() > 1.0 {
        area
    } else {
        Rect::from_min_size(Pos2::ZERO, vec2(1.0, 1.0))
    }
}

fn clamp_between(value: f32, low: f32, high: f32) -> f32 {
    if !value.is_finite() {
        return low;
    }
    let low = if low.is_finite() { low } else { 0.0 };
    let high = if high.is_finite() { high.max(low) } else { low };
    value.clamp(low, high)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits() -> GeometryLimits {
        GeometryLimits {
            min: vec2(400.0, 300.0),
            max: None,
            margin: 48.0,
        }
    }

    fn area() -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(1_920.0, 1_080.0))
    }

    #[test]
    fn a_window_that_fits_is_kept() {
        let geometry = WindowGeometry {
            position: Some([100.0, 100.0]),
            size: [800.0, 600.0],
            ..WindowGeometry::default()
        };
        assert_eq!(geometry.resolved(area(), &limits()), geometry);
    }

    #[test]
    fn a_window_off_the_left_edge_keeps_a_grab_margin() {
        let geometry = WindowGeometry {
            position: Some([-1_000.0, 100.0]),
            size: [800.0, 600.0],
            ..WindowGeometry::default()
        };
        let resolved = geometry.resolved(area(), &limits());
        assert_eq!(resolved.position, Some([-800.0 + 48.0, 100.0]));
    }

    #[test]
    fn a_size_below_the_minimum_is_raised() {
        let geometry = WindowGeometry {
            position: Some([0.0, 0.0]),
            size: [100.0, 100.0],
            ..WindowGeometry::default()
        };
        let resolved = geometry.resolved(area(), &limits());
        assert_eq!(resolved.size, [400.0, 300.0]);
    }

    #[test]
    fn a_size_larger_than_the_monitor_is_lowered() {
        let geometry = WindowGeometry {
            position: Some([0.0, 0.0]),
            size: [4_000.0, 3_000.0],
            ..WindowGeometry::default()
        };
        let resolved = geometry.resolved(area(), &limits());
        assert_eq!(resolved.size, [1_920.0, 1_080.0]);
    }

    #[test]
    fn a_non_finite_position_is_centred() {
        let geometry = WindowGeometry {
            position: Some([f32::NAN, f32::INFINITY]),
            size: [800.0, 600.0],
            ..WindowGeometry::default()
        };
        let resolved = geometry.resolved(area(), &limits());
        assert_eq!(resolved.position, Some([560.0, 240.0]));
    }

    #[test]
    fn a_non_finite_size_uses_the_minimum() {
        let geometry = WindowGeometry {
            position: Some([0.0, 0.0]),
            size: [f32::NAN, f32::INFINITY],
            ..WindowGeometry::default()
        };
        let resolved = geometry.resolved(area(), &limits());
        assert_eq!(resolved.size, [400.0, 300.0]);
    }

    #[test]
    fn a_window_larger_than_the_monitor_is_still_grabable() {
        let geometry = WindowGeometry {
            position: Some([-5_000.0, -5_000.0]),
            size: [8_000.0, 8_000.0],
            ..WindowGeometry::default()
        };
        let resolved = geometry.resolved(area(), &limits());
        assert_eq!(resolved.size, [1_920.0, 1_080.0]);
        let position = resolved.position.expect("a position");
        assert!(position[0] + resolved.size[0] >= 48.0);
        assert!(position[0] <= 1_920.0 - 48.0);
        assert!(position[1] + resolved.size[1] >= 48.0);
        assert!(position[1] <= 1_080.0 - 48.0);
    }

    #[test]
    fn an_empty_area_does_not_panic() {
        let geometry = WindowGeometry::default();
        let resolved = geometry.resolved(Rect::from_min_size(Pos2::ZERO, Vec2::ZERO), &limits());
        assert!(resolved.size[0] >= 1.0);
        assert!(resolved.size[1] >= 1.0);
        assert!(resolved.position.is_some());
    }

    #[test]
    fn a_viewport_round_trips_its_rects() {
        let info = ViewportInfo {
            inner_rect: Some(Rect::from_min_size(pos2(10.0, 20.0), vec2(800.0, 600.0))),
            outer_rect: Some(Rect::from_min_size(pos2(5.0, 10.0), vec2(810.0, 630.0))),
            ..ViewportInfo::default()
        };
        let geometry = WindowGeometry::from_viewport(&info).expect("geometry");
        assert_eq!(geometry.position, Some([5.0, 10.0]));
        assert_eq!(geometry.size, [800.0, 600.0]);
    }

    #[test]
    fn a_viewport_without_a_rectangle_is_unknown() {
        assert!(WindowGeometry::from_viewport(&ViewportInfo::default()).is_none());
    }

    #[test]
    fn a_maximised_window_keeps_its_restore_size() {
        let mut state = WindowState::new(
            WindowGeometry {
                position: Some([100.0, 100.0]),
                size: [800.0, 600.0],
                ..WindowGeometry::default()
            },
            limits(),
        );
        let info = ViewportInfo {
            outer_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1_920.0, 1_080.0))),
            inner_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1_920.0, 1_080.0))),
            maximized: Some(true),
            ..ViewportInfo::default()
        };
        assert!(state.observe(&info));
        assert_eq!(state.geometry().size, [800.0, 600.0]);
        assert!(state.geometry().maximized);
    }

    #[test]
    fn a_viewport_without_a_position_keeps_the_stored_one() {
        let mut state = WindowState::new(
            WindowGeometry {
                position: Some([100.0, 100.0]),
                size: [800.0, 600.0],
                ..WindowGeometry::default()
            },
            limits(),
        );
        let info = ViewportInfo {
            inner_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 700.0))),
            ..ViewportInfo::default()
        };
        assert!(state.observe(&info));
        assert_eq!(state.geometry().position, Some([100.0, 100.0]));
        assert_eq!(state.geometry().size, [900.0, 700.0]);
    }

    #[test]
    fn the_file_round_trips() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("window-geometry.json");
        let mut prefs = GeometryPrefs::load(&path, WindowGeometry::default());
        prefs.set(WindowGeometry {
            position: Some([12.0, 24.0]),
            size: [900.0, 700.0],
            maximized: true,
            fullscreen: false,
        });
        prefs.save().expect("save");
        let loaded = GeometryPrefs::load(&path, WindowGeometry::default());
        assert_eq!(loaded.value(), prefs.value());
        assert_eq!(loaded.warning(), None);
    }

    #[test]
    fn a_corrupt_file_is_a_sentence_and_the_default() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("window-geometry.json");
        std::fs::write(&path, b"[[[").expect("write");
        let default = WindowGeometry::from_brand(&Geometry::SPACIOUS);
        let loaded = GeometryPrefs::load(&path, default);
        assert_eq!(loaded.value(), &default);
        assert!(loaded.warning().is_some());
    }
}
