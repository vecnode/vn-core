//! The window's chrome: top bar, rail, page header, notice, and the keyboard.
//!
//! The shell owns *where* everything goes and *how* it looks; the application owns what a
//! screen means. The page is a callback that returns the application's own actions, so
//! the shell never matches on them and a new screen never touches this file.
//!
//! What the chrome guarantees, because four applications each got one of these wrong:
//!
//! - the theme is applied on the frame the preference changes, and the native title bar
//!   is told on the first active frames (`vn_ui::theme::refresh_window_theme`);
//! - a screen change resets the scroll to the top, for the few frames the new page needs
//!   to settle;
//! - `Ctrl/Cmd+1..9` selects the first nine screens in [`Screen::ALL`], the same order
//!   the rail shows;
//! - a notice is drawn once, in one place, and dismissed by one event.

use egui::{Align, Align2, Layout, RichText, Sense, Ui, Vec2};
use vn_core::notice::{Notice, Tone};
use vn_ui::labels::Labels;
use vn_ui::{icons, theme, widgets};

use crate::meta::AppMeta;
use crate::prefs::WindowPrefs;
use crate::screen::Screen;

/// What the chrome itself wants done, as opposed to what a page wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellEvent<S> {
    /// The person chose a screen.
    SetScreen(S),
    /// The person switched the palette.
    SetDark(bool),
    /// The person dismissed the notice.
    DismissNotice,
}

/// One frame, split into what the shell asked for and what the page asked for.
#[derive(Debug)]
pub struct FrameOutput<S, A> {
    /// The chrome's own events.
    pub events: Vec<ShellEvent<S>>,
    /// The actions the page returned, forwarded unchanged.
    pub actions: Vec<A>,
}

/// What the chrome needs to know about the current frame that is not its own state.
pub struct View<'a, S: Screen> {
    /// A badge count for a screen, or `None` for no badge.
    pub badges: Option<&'a dyn Fn(S) -> Option<usize>>,
    /// Something drawn at the right of the top bar — a status dot, a connection state.
    pub status: Option<&'a dyn Fn(&mut Ui)>,
    /// Something drawn at the right of the page header — a search field, a button.
    pub header_tools: Option<&'a dyn Fn(&mut Ui)>,
    /// Whether work is in progress, which shows a spinner in the top bar.
    pub busy: bool,
    /// The notice to show, if there is one.
    ///
    /// Owned rather than borrowed so a page callback can hold `&mut` on the application's
    /// own notice field in the same frame.
    pub notice: Option<Notice>,
}

impl<S: Screen> Default for View<'_, S> {
    fn default() -> Self {
        Self {
            badges: None,
            status: None,
            header_tools: None,
            busy: false,
            notice: None,
        }
    }
}

/// The chrome's own state: what is on screen, not what is true about the machine.
pub struct Chrome {
    meta: AppMeta,
    screen: dyn_screen::ScreenValue,
    dark: bool,
    applied_dark: Option<bool>,
    last_screen: Option<String>,
    reset_scroll: u8,
    focus_mode: bool,
    labels: Labels,
}

/// A small type-erasure helper so `Chrome` can hold any `Screen` value.
///
/// The alternative — a second generic parameter on `Chrome` — would force every caller to
/// name the type twice, and there is exactly one screen enum per application.
mod dyn_screen {
    use crate::screen::Screen;

    /// A boxed screen, compared by its slug.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct ScreenValue {
        slug: &'static str,
    }

    impl ScreenValue {
        pub(crate) fn of<S: Screen>(screen: S) -> Self {
            Self { slug: screen.slug() }
        }

        pub(crate) fn as_str(&self) -> &'static str {
            self.slug
        }
    }
}

impl Chrome {
    /// Build the chrome, opening on the screen the preferences name (or `initial`).
    ///
    /// The chrome's words are English; an application whose window speaks another
    /// language calls [`Chrome::with_labels`] instead.
    #[must_use]
    pub fn new<S: Screen>(meta: AppMeta, initial: S, prefs: &WindowPrefs) -> Self {
        Self::with_labels(meta, initial, prefs, Labels::ENGLISH)
    }

    /// Build the chrome with the application's own words.
    #[must_use]
    pub fn with_labels<S: Screen>(meta: AppMeta, initial: S, prefs: &WindowPrefs, labels: Labels) -> Self {
        let screen = S::from_slug(&prefs.screen).unwrap_or(initial);
        Self {
            meta,
            screen: dyn_screen::ScreenValue::of(screen),
            dark: prefs.dark,
            applied_dark: None,
            last_screen: None,
            reset_scroll: 4,
            focus_mode: false,
            labels,
        }
    }

    /// Move to a screen without waiting for a click.
    ///
    /// A page that asks for another one — a "go to Settings" button, `--page` at launch —
    /// uses this instead of rebuilding the chrome; the scroll resets exactly as it does
    /// for a rail click.
    pub fn set_screen<S: Screen>(&mut self, screen: S) {
        self.screen = dyn_screen::ScreenValue::of(screen);
        self.reset_scroll = 4;
    }

    /// The screen currently showing.
    #[must_use]
    pub fn screen_slug(&self) -> &'static str {
        self.screen.as_str()
    }

    /// Whether the dark palette is in force.
    #[must_use]
    pub fn is_dark(&self) -> bool {
        self.dark
    }

    /// Show or hide the shell rail and top bar for a focus surface.
    ///
    /// A focus mode is the application's own decision: the page keeps a control that turns it
    /// back off, and the shell only leaves out its own chrome while it is on. The screen and
    /// the page callback are unchanged, so the surface still receives the full window.
    pub fn set_focus_mode(&mut self, focus: bool) {
        self.focus_mode = focus;
    }

    /// Switch the palette without rebuilding the chrome.
    ///
    /// The application decides when the theme changes — a settings page, a keyboard shortcut,
    /// a configuration file — and the chrome applies it on the next frame it draws. Rebuilding
    /// the chrome to change one flag loses the screen it was on and the scroll it was at.
    pub fn set_dark(&mut self, dark: bool) {
        self.dark = dark;
    }

    /// The preferences to persist.
    #[must_use]
    pub fn prefs(&self) -> WindowPrefs {
        WindowPrefs {
            screen: self.screen.as_str().to_owned(),
            dark: self.dark,
        }
    }

    /// Draw one frame.
    ///
    /// `page` receives each screen as the *caller's* type: it is called with the screen
    /// that is showing, which the shell resolved from `Screen::ALL`.
    pub fn show<A, S: Screen>(
        &mut self,
        root: &mut Ui,
        view: &View<'_, S>,
        page: &mut dyn FnMut(&mut Ui, S) -> Vec<A>,
    ) -> FrameOutput<S, A> {
        let context = root.ctx().clone();
        if self.applied_dark != Some(self.dark) {
            theme::apply(&context, self.dark);
            self.applied_dark = Some(self.dark);
        }
        theme::refresh_window_theme(&context);

        let mut events = Vec::new();
        let page_changed = self.last_screen.as_deref() != Some(self.screen.as_str());
        if page_changed {
            self.last_screen = Some(self.screen.as_str().to_owned());
            self.reset_scroll = 4;
        }

        if !self.focus_mode {
            self.top_bar(root, view, &mut events);
            self.rail(root, view, &mut events);
        }

        let actions = self.content(root, view, page);
        self.notice(&context, view, &mut events);
        if let Some(screen) = self.keyboard(&context, S::ALL) {
            self.screen = dyn_screen::ScreenValue::of(screen);
            events.push(ShellEvent::SetScreen(screen));
        }

        FrameOutput { events, actions }
    }

    fn top_bar<S: Screen>(&mut self, root: &mut Ui, view: &View<'_, S>, events: &mut Vec<ShellEvent<S>>) {
        let palette = theme::palette(root.ctx());
        let geometry = self.meta.brand.geometry;
        egui::Panel::top("vn-top")
            .exact_size(geometry.top_bar)
            .frame(
                egui::Frame::new()
                    .fill(palette.surface)
                    .inner_margin(egui::Margin::symmetric(18, 8)),
            )
            .show(root, |ui| {
                ui.horizontal_centered(|ui| {
                    vn_ui::brand::tile_inline(ui, 32.0, &self.meta.brand.mark);
                    ui.add_space(9.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(
                            RichText::new(self.meta.brand.name)
                                .size(15.0)
                                .family(vn_ui::fonts::semibold())
                                .color(palette.text),
                        );
                        ui.label(
                            RichText::new(self.meta.brand.tagline)
                                .size(10.5)
                                .color(palette.text_3),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let theme_label = if self.dark {
                            self.labels.theme_light
                        } else {
                            self.labels.theme_dark
                        };
                        if widgets::chip(ui, false, theme_label).clicked() {
                            self.dark = !self.dark;
                            events.push(ShellEvent::SetDark(self.dark));
                        }
                        if view.busy {
                            ui.add_space(8.0);
                            ui.spinner();
                        }
                        if let Some(status) = view.status {
                            ui.add_space(10.0);
                            status(ui);
                        }
                    });
                });
            });
    }

    fn rail<S: Screen>(&mut self, root: &mut Ui, view: &View<'_, S>, events: &mut Vec<ShellEvent<S>>) {
        let palette = theme::palette(root.ctx());
        let geometry = self.meta.brand.geometry;
        egui::Panel::left("vn-rail")
            .resizable(false)
            .exact_size(geometry.sidebar_width)
            .frame(
                egui::Frame::new()
                    .fill(palette.surface)
                    .inner_margin(egui::Margin::ZERO),
            )
            .show(root, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                self.rail_foot(ui, &palette);

                // A product adds pages, a window keeps its minimum height, and the two meet
                // here: the rows scroll and the foot stays pinned, so a rail longer than the
                // window is still a rail and not a column that runs off the bottom.
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let mut previous_group = "";
                        for &screen in S::ALL {
                            if screen.group() != previous_group {
                                ui.add_space(12.0);
                                ui.horizontal(|ui| {
                                    ui.add_space(18.0);
                                    widgets::micro_label(ui, screen.group(), palette.text_4);
                                });
                                ui.add_space(2.0);
                                previous_group = screen.group();
                            }
                            let count = view.badges.and_then(|badges| badges(screen));
                            let selected = self.screen.as_str() == screen.slug();
                            let (_response, activated) = self.nav(ui, screen, selected, count);
                            if activated {
                                self.screen = dyn_screen::ScreenValue::of(screen);
                                events.push(ShellEvent::SetScreen(screen));
                            }
                        }
                    });
            });
    }

    fn rail_foot(&self, ui: &mut Ui, palette: &theme::Palette) {
        let height = theme::theme(ui.ctx()).geometry.rail_foot;
        egui::Panel::bottom("vn-rail-foot")
            .exact_size(height)
            .frame(
                egui::Frame::new()
                    .fill(palette.surface)
                    .inner_margin(egui::Margin::symmetric(18, 12)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    icons::inline(ui, icons::Icon::Lock, 13.0, palette.ok);
                    ui.label(
                        RichText::new(self.labels.privacy)
                            .size(theme::CAPTION)
                            .color(palette.text_3),
                    );
                });
                ui.add_space(2.0);
                ui.label(
                    RichText::new(format!(
                        "v{} \u{00B7} {}",
                        self.meta.version, self.labels.telemetry
                    ))
                    .size(theme::CAPTION)
                    .color(palette.text_4),
                );
            });
    }

    fn nav(
        &self,
        ui: &mut Ui,
        screen: impl Screen,
        selected: bool,
        count: Option<usize>,
    ) -> (egui::Response, bool) {
        let palette = theme::palette(ui.ctx());
        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click());
        // A painted row is still a control: without this the accessibility tree has no
        // rail at all, and a screen reader reads the window as a title and a blank side.
        response
            .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, screen.label()));
        // Sense::click makes the row focusable, so Tab reaches it. Enter and Space are the
        // two keys a button answers to; the pointer is the third.
        let activated = response.clicked()
            || (response.has_focus()
                && ui.input(|input| {
                    input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Space)
                }));
        if selected {
            ui.painter()
                .rect_filled(rect, egui::CornerRadius::ZERO, palette.accent_bg);
            ui.painter().rect_filled(
                egui::Rect::from_min_size(rect.min, Vec2::new(3.0, rect.height())),
                egui::CornerRadius::ZERO,
                palette.accent,
            );
        } else if response.hovered() {
            ui.painter()
                .rect_filled(rect, egui::CornerRadius::ZERO, palette.surface_2);
        }
        let colour = if selected { palette.accent } else { palette.text_2 };
        icons::draw(
            ui.painter(),
            egui::Rect::from_min_size(
                egui::pos2(rect.left() + 18.0, rect.center().y - 7.5),
                Vec2::splat(15.0),
            ),
            if selected { palette.accent } else { palette.text_4 },
            screen.icon(),
        );
        ui.painter().text(
            egui::pos2(rect.left() + 43.0, rect.center().y),
            Align2::LEFT_CENTER,
            screen.label(),
            egui::FontId::proportional(13.0),
            colour,
        );
        if let Some(count) = count.filter(|count| *count > 0) {
            let galley = ui.painter().layout_no_wrap(
                count.to_string(),
                egui::FontId::proportional(theme::MICRO),
                palette.text_3,
            );
            let size = galley.size() + Vec2::new(14.0, 4.0);
            let badge = egui::Rect::from_min_size(
                egui::pos2(rect.right() - 18.0 - size.x, rect.center().y - size.y / 2.0),
                size,
            );
            ui.painter()
                .rect_filled(badge, egui::CornerRadius::same(10), palette.surface_3);
            ui.painter()
                .galley(badge.min + Vec2::new(7.0, 2.0), galley, palette.text_3);
        }
        // A focus ring is the only sign a keyboard user has that Tab landed here.
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect,
                egui::CornerRadius::ZERO,
                egui::Stroke::new(2.0, palette.accent),
                egui::StrokeKind::Inside,
            );
        }
        (response.on_hover_text(screen.subtitle()), activated)
    }

    fn content<A, S: Screen>(
        &mut self,
        root: &mut Ui,
        view: &View<'_, S>,
        page: &mut dyn FnMut(&mut Ui, S) -> Vec<A>,
    ) -> Vec<A> {
        let palette = theme::palette(root.ctx());
        let geometry = self.meta.brand.geometry;
        let screen = self.screen.as_str();
        let screen = S::from_slug(screen).unwrap_or_else(|| S::ALL[0]);
        let mut actions = Vec::new();
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette.bg)
                    .inner_margin(egui::Margin::symmetric(geometry.content_margin as i8, 16)),
            )
            .show(root, |ui| {
                // A page that is its own surface takes the width the window has; a page
                // of prose keeps the measure that makes a line readable. A surface also
                // keeps its own scrolling — a conversation scrolls its transcript, not the
                // page — so the shell does not wrap it in a second, empty scroll area.
                let available = ui.available_width();
                let limit = if screen.fills_width() {
                    available
                } else {
                    available.min(geometry.content_max_width)
                };
                if screen.shows_header() {
                    let mut scroll = egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .id_salt(screen.slug());
                    if self.reset_scroll > 0 {
                        scroll = scroll.vertical_scroll_offset(0.0);
                        self.reset_scroll -= 1;
                    }
                    scroll.show(ui, |ui| {
                        ui.set_max_width(limit);
                        self.page_header(ui, screen, view, &palette);
                        actions.extend(page(ui, screen));
                    });
                } else {
                    ui.set_max_width(limit);
                    actions.extend(page(ui, screen));
                }
            });
        actions
    }

    fn page_header<S: Screen>(&self, ui: &mut Ui, screen: S, view: &View<'_, S>, palette: &theme::Palette) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(
                    RichText::new(screen.label())
                        .size(theme::PAGE_HEADING)
                        .family(vn_ui::fonts::semibold())
                        .color(palette.text),
                );
                ui.label(
                    RichText::new(screen.subtitle())
                        .size(theme::PAGE_SUBTITLE)
                        .color(palette.text_3),
                );
            });
            if let Some(tools) = view.header_tools {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.set_max_height(40.0);
                    tools(ui);
                });
            }
        });
        ui.add_space(10.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
        ui.painter().hline(
            rect.x_range(),
            rect.center().y,
            egui::Stroke::new(1.0, palette.border),
        );
        ui.add_space(16.0);
    }

    fn notice<S: Screen>(
        &self,
        context: &egui::Context,
        view: &View<'_, S>,
        events: &mut Vec<ShellEvent<S>>,
    ) {
        let Some(notice) = view.notice.as_ref() else {
            return;
        };
        let palette = theme::palette(context);
        let (foreground, background, border) = widget_tone(notice.tone, &palette);
        egui::Area::new(egui::Id::unique("vn-notice"))
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-18.0, -18.0))
            .order(egui::Order::Foreground)
            .show(context, |ui| {
                egui::Frame::new()
                    .fill(background)
                    .stroke(egui::Stroke::new(1.0, border))
                    .corner_radius(theme::radius())
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(420.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&notice.text)
                                    .size(theme::BODY_SMALL)
                                    .color(foreground),
                            );
                            if widgets::chip(ui, false, self.labels.dismiss).clicked() {
                                events.push(ShellEvent::DismissNotice);
                            }
                        });
                    });
            });
    }

    fn keyboard<S: Screen>(&self, context: &egui::Context, screens: &'static [S]) -> Option<S> {
        let pressed = context.input(|input| {
            (1..=9).find(|number| input.modifiers.command && input.key_pressed(key_for(*number)))
        });
        pressed.and_then(|index| screens.get(index - 1).copied())
    }
}

fn key_for(number: usize) -> egui::Key {
    match number {
        1 => egui::Key::Num1,
        2 => egui::Key::Num2,
        3 => egui::Key::Num3,
        4 => egui::Key::Num4,
        5 => egui::Key::Num5,
        6 => egui::Key::Num6,
        7 => egui::Key::Num7,
        8 => egui::Key::Num8,
        _ => egui::Key::Num9,
    }
}

/// The foreground, background and border of a tone.
fn widget_tone(tone: Tone, palette: &theme::Palette) -> (egui::Color32, egui::Color32, egui::Color32) {
    widgets::colours(tone, palette)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vn_ui::icons::Icon;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum TestScreen {
        One,
        Two,
        Three,
    }

    impl Screen for TestScreen {
        const ALL: &'static [Self] = &[Self::One, Self::Two, Self::Three];

        fn slug(self) -> &'static str {
            match self {
                Self::One => "one",
                Self::Two => "two",
                Self::Three => "three",
            }
        }

        fn label(self) -> &'static str {
            match self {
                Self::One => "First",
                Self::Two => "Second",
                Self::Three => "Third",
            }
        }

        fn subtitle(self) -> &'static str {
            "A test screen."
        }

        fn group(self) -> &'static str {
            "Tests"
        }

        fn icon(self) -> Icon {
            Icon::Dashboard
        }
    }

    fn chrome() -> Chrome {
        let meta = AppMeta {
            brand: vn_ui::theme::Brand::CORE,
            app_id: "vn-core-test",
            version: "0.1.0",
        };
        Chrome::new(meta, TestScreen::One, &WindowPrefs::default())
    }

    #[test]
    fn the_rail_draws_every_screen_its_group_and_the_foot() {
        let mut chrome = chrome();
        let drawn = vn_ui_test::draw(1_200.0, 800.0, |ui| {
            let view = View::<TestScreen>::default();
            let _ = chrome.show(ui, &view, &mut |_ui, _screen| Vec::<()>::new());
        });
        assert!(drawn.contains("First"), "{}", drawn.transcript());
        assert!(drawn.contains("Second"), "{}", drawn.transcript());
        assert!(drawn.contains("TESTS"), "the rail group heading");
        assert!(drawn.contains("Data stays"), "the foot");
    }

    #[test]
    fn focus_mode_keeps_the_page_and_hides_the_rail_and_top_bar() {
        let mut chrome = chrome();
        chrome.set_focus_mode(true);
        let drawn = vn_ui_test::draw(1_200.0, 800.0, |ui| {
            let view = View::<TestScreen>::default();
            let _ = chrome.show(ui, &view, &mut |ui, _screen| {
                ui.label("focus body");
                Vec::<()>::new()
            });
        });
        assert!(drawn.contains("focus body"), "{}", drawn.transcript());
        assert!(
            !drawn.contains("Data stays"),
            "the rail is not painted in focus mode: {}",
            drawn.transcript()
        );
        assert!(
            !drawn.contains("Third"),
            "the rail rows are not painted in focus mode: {}",
            drawn.transcript()
        );
    }

    #[test]
    fn a_rail_taller_than_the_window_keeps_its_foot_and_scrolls_the_rows() {
        // A product adds pages; the window keeps its minimum height. Three rows do not fit in
        // this one, so the rows scroll inside the rail and the foot stays pinned — and the
        // row that is scrolled out is painted with a clip that excludes it, which is what
        // `visible` reads.
        let mut chrome = chrome();
        let drawn = vn_ui_test::draw(900.0, 170.0, |ui| {
            let view = View::<TestScreen>::default();
            let _ = chrome.show(ui, &view, &mut |_ui, _screen| Vec::<()>::new());
        });
        let visible = drawn.visible();
        assert!(
            visible.iter().any(|text| text.contains("Data stays")),
            "the foot stays pinned: {visible:?}"
        );
        assert!(
            !visible.iter().any(|text| text.contains("Third")),
            "the row past the height is scrolled out: {visible:?}"
        );
    }

    #[test]
    fn the_page_callback_is_handed_the_screen_that_is_showing() {
        let mut chrome = chrome();
        let mut seen = None;
        let _ = vn_ui_test::draw(1_200.0, 800.0, |ui| {
            let view = View::<TestScreen>::default();
            let _ = chrome.show(ui, &view, &mut |_ui, screen| {
                seen = Some(screen);
                Vec::<()>::new()
            });
        });
        assert_eq!(seen, Some(TestScreen::One));
    }

    #[test]
    fn setting_the_screen_moves_the_page_callback() {
        let mut chrome = chrome();
        chrome.set_screen(TestScreen::Two);
        assert_eq!(chrome.screen_slug(), "two");
        let mut seen = None;
        let _ = vn_ui_test::draw(1_200.0, 800.0, |ui| {
            let view = View::<TestScreen>::default();
            let _ = chrome.show(ui, &view, &mut |_ui, screen| {
                seen = Some(screen);
                Vec::<()>::new()
            });
        });
        assert_eq!(seen, Some(TestScreen::Two));
    }

    #[test]
    fn the_rail_is_in_the_accessibility_tree() {
        // A rail drawn with a painter is a picture of a rail: without widget info it has no
        // role, no label and no focus, and a screen reader reads the window as a title and
        // a blank side. The tree is the proof that the rows are controls.
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut chrome = chrome();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1_200.0, 800.0),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            let view = View::<TestScreen>::default();
            let _ = chrome.show(ui, &view, &mut |_ui, _screen| Vec::<()>::new());
        });
        output.textures_delta.clear();
        let update = output
            .platform_output
            .accesskit_update
            .expect("egui builds an accesskit tree when it is enabled");
        let labels: Vec<String> = update
            .nodes
            .iter()
            .filter_map(|(_, node)| node.label().map(str::to_owned))
            .collect();
        assert!(
            labels.iter().any(|label| label == "First"),
            "the rail rows carry their labels: {labels:?}"
        );
        assert!(
            labels.iter().any(|label| label == "Second"),
            "every row, not just the first: {labels:?}"
        );
    }

    #[test]
    fn a_window_that_speaks_portuguese_draws_its_own_words() {
        // The chrome owns the frame, not the language: a `Labels` value is the whole
        // translation surface, and the English default must not leak through.
        let meta = AppMeta {
            brand: vn_ui::theme::Brand::CORE,
            app_id: "vn-core-test",
            version: "0.1.0",
        };
        let labels = Labels {
            theme_light: "claro",
            theme_dark: "escuro",
            dismiss: "fechar",
            close: "fechar",
            privacy: "Os dados ficam neste computador",
            telemetry: "sem telemetria",
        };
        let mut chrome = Chrome::with_labels(meta, TestScreen::One, &WindowPrefs::default(), labels);
        let drawn = vn_ui_test::draw(1_200.0, 800.0, |ui| {
            let view = View::<TestScreen>::default();
            let _ = chrome.show(ui, &view, &mut |_ui, _screen| Vec::<()>::new());
        });
        assert!(drawn.contains("Os dados ficam"), "{}", drawn.transcript());
        assert!(drawn.contains("sem telemetria"), "{}", drawn.transcript());
        assert!(!drawn.contains("Data stays"), "the English default leaked");
    }

    #[test]
    fn the_preferences_carry_the_screen_and_the_palette() {
        let mut chrome = chrome();
        let _ = vn_ui_test::draw(800.0, 600.0, |ui| {
            let view = View::<TestScreen>::default();
            let _ = chrome.show(ui, &view, &mut |_ui, _screen| Vec::<()>::new());
        });
        let prefs = chrome.prefs();
        assert_eq!(prefs.screen, "one");
        assert!(prefs.dark, "a new profile opens dark");
    }

    /// Every filled rectangle painted, with its fill. A panel is a `RectShape`; the
    /// search walks the nested vectors epaint uses for a composed frame.
    fn fills(shapes: &[egui::epaint::ClippedShape], out: &mut Vec<(egui::Rect, egui::Color32)>) {
        fn walk(shape: &egui::Shape, out: &mut Vec<(egui::Rect, egui::Color32)>) {
            match shape {
                egui::Shape::Rect(rect) => out.push((rect.rect, rect.fill)),
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        walk(shape, out);
                    }
                }
                _ => {}
            }
        }
        for clipped in shapes {
            walk(&clipped.shape, out);
        }
    }

    #[test]
    fn the_top_bar_is_painted_in_the_palette_of_its_first_frame() {
        // The other reading of "the top bar starts dark": the strip inside the window,
        // not the native caption. It is painted by this crate, so a headless frame can
        // assert the fill it used. The first frame is the one that matters.
        for dark in [true, false] {
            let context = egui::Context::default();
            vn_ui::theme::install(&context, vn_ui::theme::Brand::CORE);
            let prefs = WindowPrefs {
                screen: String::new(),
                dark,
            };
            let meta = AppMeta {
                brand: vn_ui::theme::Brand::CORE,
                app_id: "vn-core-test",
                version: "0.1.0",
            };
            let mut chrome = Chrome::new(meta, TestScreen::One, &prefs);
            let drawn = vn_ui_test::step(&context, 1_400.0, 900.0, |ui| {
                let view = View::<TestScreen>::default();
                let _ = chrome.show(ui, &view, &mut |_ui, _screen| Vec::<()>::new());
            });
            let palette = vn_ui::theme::palette(&context);
            assert_eq!(vn_ui::theme::is_dark(&context), dark, "the palette in force");
            let expected = palette.surface;
            let mut painted = Vec::new();
            fills(
                &drawn.output.as_ref().expect("a drawn frame").shapes,
                &mut painted,
            );
            let top = painted
                .iter()
                .find(|(rect, _)| rect.width() >= 1_390.0 && rect.height() >= 50.0 && rect.min.y <= 1.0);
            let (_, fill) = top.expect("the top bar is painted");
            assert_eq!(*fill, expected, "dark = {dark}: the top bar's own fill");
        }
    }
}
