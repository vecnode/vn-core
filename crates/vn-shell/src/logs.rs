//! The window's log: live, filtered, bounded, and never in the way of a frame.
//!
//! The logger writes on its own thread; this view reads what it already wrote with
//! `try_recv`, keeps a bounded [`Window`] of it, and draws that. Nothing here opens a
//! file on a paint pass, and nothing here waits for a record: a window left open on the
//! Log page is a few hundred `try_recv` calls and a table of text.
//!
//! The filter is over the `log` target — the module path — so `vn_net::http` can be
//! quietened while `vn_platform` stays at debug. The search folds case and Portuguese
//! accents through [`vn_core::search`], which is the same rule every list in the suite
//! uses: typing `acao` finds `ação`.

use egui::{Align, RichText, Ui};
use vn_core::log::{Level, Record};
use vn_core::search::{self, Query};
use vn_core::window::Window;
use vn_platform::log::LogHandle;
use vn_ui::{theme, widgets};

/// How many records the view keeps.
pub const CAPACITY: usize = 5_000;

/// How many rows are drawn in one frame. The window may hold more; a person reads the
/// newest, and a frame that draws five thousand rows is a frame that lost its budget.
pub const VISIBLE: usize = 400;

/// One record as the view keeps it: the owned record and the clock it was written with.
#[derive(Debug, Clone)]
struct Entry {
    record: Record,
    clock: String,
}

/// The live log view.
///
/// An application builds it once, from the [`LogHandle`] its `main` installed, and draws
/// it on its Log screen. A caller that is reading a file instead of the live stream
/// pushes records with [`Logs::push`] — the rest of the view is the same.
#[derive(Debug)]
pub struct Logs {
    handle: Option<LogHandle>,
    window: Window<Entry>,
    floor: Level,
    target: String,
    needle: String,
    follow: bool,
    newest_first: bool,
    paused: bool,
    error: Option<String>,
}

impl Logs {
    /// A view over `handle`, opening on everything from `Info` up and following.
    #[must_use]
    pub fn new(handle: Option<LogHandle>) -> Self {
        Self {
            handle,
            window: Window::new(CAPACITY),
            floor: Level::Info,
            target: String::new(),
            needle: String::new(),
            follow: true,
            newest_first: false,
            paused: false,
            error: None,
        }
    }

    /// The file this view is following, when it has one.
    #[must_use]
    pub fn path(&self) -> Option<&std::path::Path> {
        self.handle.as_ref().map(|handle| handle.path.as_path())
    }

    /// How many records the view holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.window.len()
    }

    /// Whether the view holds nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.window.is_empty()
    }

    /// How many records the writer dropped because it could not keep up.
    #[must_use]
    pub fn dropped(&self) -> u64 {
        self.handle.as_ref().map_or(0, LogHandle::dropped)
    }

    /// Keep one record. This is also the door for a caller reading a file.
    pub fn push(&mut self, record: Record) {
        let clock = clock_of(&record);
        self.window.push(Entry { record, clock });
    }

    /// Take what the writer has produced since the last frame.
    pub fn pump(&mut self) {
        if self.paused {
            return;
        }
        let Some(handle) = self.handle.as_mut() else {
            return;
        };
        // The queue is bounded at the writer, so taking it whole is one bounded batch:
        // a window that was on another page for a while returns to the newest records,
        // not to a backlog that would take a minute to catch up.
        for record in handle.drain(vn_platform::log::CHANNEL_CAPACITY) {
            self.push(record);
        }
    }

    /// Draw the view inside a page.
    pub fn show(&mut self, ui: &mut Ui) {
        self.pump();
        let palette = theme::palette(ui.ctx());
        self.toolbar(ui, &palette);
        ui.add_space(6.0);

        if self.is_empty() {
            widgets::empty(
                ui,
                "Nothing logged yet",
                "Start a job on the Tasks page; its start, progress and outcome arrive here as \
                 they happen.",
            );
        } else {
            let needle = Query::new(&self.needle);
            let module = self.target.trim();
            let shown = if self.newest_first {
                self.rows(ui, true, &needle, module, &palette)
            } else {
                self.rows(ui, false, &needle, module, &palette)
            };
            if shown == 0 {
                widgets::empty(
                    ui,
                    "No record matches",
                    "The level, the module and the search are combined; clear one of them.",
                );
            }
            ui.add_space(6.0);
            widgets::caption(
                ui,
                &format!(
                    "{shown} of {} shown · {} dropped · {}",
                    self.window.len(),
                    self.dropped(),
                    self.path()
                        .map(|path| path.display().to_string())
                        .unwrap_or_else(|| "no file".to_owned())
                ),
            );
        }

        if let Some(error) = &self.error {
            ui.add_space(6.0);
            ui.label(RichText::new(error).size(theme::BODY_SMALL).color(palette.danger));
        }

        // A window on this page is a window watching a stream: two frames a second is
        // enough to feel live and cheap enough to leave open. A paused view still
        // repaints so its own buttons answer.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));
    }

    fn toolbar(&mut self, ui: &mut Ui, palette: &theme::Palette) {
        ui.horizontal_wrapped(|ui| {
            for level in Level::ALL {
                if widgets::chip(ui, self.floor == level, chip_label(level)).clicked() {
                    self.floor = level;
                }
            }
            ui.add_space(8.0);
            if widgets::chip(ui, self.paused, if self.paused { "resume" } else { "pause" }).clicked() {
                self.paused = !self.paused;
            }
            if widgets::chip(ui, self.follow, "follow").clicked() {
                self.follow = !self.follow;
            }
            if widgets::chip(ui, self.newest_first, "newest").clicked() {
                self.newest_first = !self.newest_first;
            }
            if widgets::chip(ui, false, "clear").clicked() {
                self.window.clear();
            }
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("module").size(theme::MICRO).color(palette.text_4));
            ui.add(
                egui::TextEdit::singleline(&mut self.target)
                    .hint_text("vn_net::http")
                    .desired_width(180.0),
            );
            ui.add_space(8.0);
            ui.label(RichText::new("search").size(theme::MICRO).color(palette.text_4));
            ui.add(
                egui::TextEdit::singleline(&mut self.needle)
                    .hint_text("a word")
                    .desired_width(200.0),
            );
            ui.add_space(8.0);
            let path = self.handle.as_ref().map(|handle| handle.path.clone());
            if let Some(path) = path
                && widgets::button(ui, "Reveal file").clicked()
                && let Err(error) = vn_platform::open::reveal(&path)
            {
                self.error = Some(format!("could not reveal the log: {error}"));
            }
        });
    }

    /// Draw the matching rows, newest first or oldest first. Returns how many were drawn.
    fn rows(
        &self,
        ui: &mut Ui,
        newest_first: bool,
        needle: &Query,
        module: &str,
        palette: &theme::Palette,
    ) -> usize {
        let mut shown = 0;
        if newest_first {
            for entry in self.window.iter().rev() {
                if shown >= VISIBLE {
                    break;
                }
                if self.matches(entry, needle, module) {
                    row(ui, entry, palette);
                    shown += 1;
                }
            }
        } else {
            for entry in self.window.iter() {
                if shown >= VISIBLE {
                    break;
                }
                if self.matches(entry, needle, module) {
                    row(ui, entry, palette);
                    shown += 1;
                }
            }
            if self.follow && !self.paused {
                // The page's scroll area is the chrome's; asking for the cursor is how a
                // view that did not create that area says "the newest line is here".
                ui.scroll_to_cursor(Some(Align::BOTTOM));
            }
        }
        shown
    }

    fn matches(&self, entry: &Entry, needle: &Query, module: &str) -> bool {
        if entry.record.level > self.floor {
            return false;
        }
        // A module filter is a target prefix at a `::` boundary, so `vn_net` covers
        // `vn_net::http` and not `vn_network`. The search field is the folded one.
        if !module.is_empty() && !vn_core::log::target_matches(module, &entry.record.target) {
            return false;
        }
        needle.is_empty()
            || search::find(&entry.record.message, needle).is_some()
            || search::find(&entry.record.target, needle).is_some()
    }
}

/// One row: clock, level, module, message, all monospace so the columns line up.
fn row(ui: &mut Ui, entry: &Entry, palette: &theme::Palette) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 9.0;
        ui.label(
            RichText::new(&entry.clock)
                .monospace()
                .size(theme::MONO)
                .color(palette.text_4),
        );
        ui.label(
            RichText::new(entry.record.level.as_str())
                .monospace()
                .size(theme::MONO)
                .color(level_colour(entry.record.level, palette)),
        );
        ui.add(
            egui::Label::new(
                RichText::new(&entry.record.target)
                    .monospace()
                    .size(theme::MONO)
                    .color(palette.text_3),
            )
            .truncate(),
        );
        ui.add(
            egui::Label::new(
                RichText::new(&entry.record.message)
                    .monospace()
                    .size(theme::MONO)
                    .color(palette.text),
            )
            .truncate(),
        );
    });
}

/// The colour a level carries: error is the alarm, warn the caution, info the accent.
fn level_colour(level: Level, palette: &theme::Palette) -> egui::Color32 {
    match level {
        Level::Error => palette.danger,
        Level::Warn => palette.warn,
        Level::Info => palette.accent,
        Level::Debug | Level::Trace => palette.text_3,
    }
}

/// The lower-case word a chip shows.
fn chip_label(level: Level) -> &'static str {
    match level {
        Level::Error => "error",
        Level::Warn => "warn",
        Level::Info => "info",
        Level::Debug => "debug",
        Level::Trace => "trace",
    }
}

/// The clock part of the timestamp, `HH:MM:SS.mmm`, computed once when the record arrives.
fn clock_of(record: &Record) -> String {
    let stamp = record.timestamp();
    stamp.get(11..23).map_or(stamp.clone(), str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(level: Level, target: &str, message: &str) -> Record {
        Record::new(1_766_000_000_123, level, target, message)
    }

    #[test]
    fn the_clock_is_the_time_of_day_to_the_millisecond() {
        let entry = record(Level::Info, "vn_test", "hello");
        assert_eq!(clock_of(&entry), "19:33:20.123");
    }

    #[test]
    fn a_pushed_record_is_drawn_with_its_module_and_message() {
        let mut logs = Logs::new(None);
        logs.push(record(Level::Info, "vn_net::http", "GET /x ok"));
        let drawn = vn_ui_test::draw(1_200.0, 800.0, |ui| logs.show(ui));
        assert!(drawn.contains("GET /x ok"), "{}", drawn.transcript());
        assert!(drawn.contains("vn_net::http"));
    }

    #[test]
    fn the_level_floor_hides_less_severe_records() {
        let mut logs = Logs::new(None);
        logs.push(record(Level::Info, "vn_test", "ordinary"));
        logs.push(record(Level::Error, "vn_test", "broken"));
        logs.floor = Level::Warn;
        let drawn = vn_ui_test::draw(1_200.0, 800.0, |ui| logs.show(ui));
        assert!(!drawn.contains("ordinary"));
        assert!(drawn.contains("broken"));
    }

    #[test]
    fn the_module_filter_matches_a_prefix_and_not_a_lookalike() {
        let mut logs = Logs::new(None);
        logs.push(record(Level::Info, "vn_net::http", "inside"));
        logs.push(record(Level::Info, "vn_network", "outside"));
        logs.target = "vn_net".to_owned();
        let drawn = vn_ui_test::draw(1_200.0, 800.0, |ui| logs.show(ui));
        assert!(drawn.contains("inside"));
        assert!(!drawn.contains("outside"));
    }

    #[test]
    fn the_search_folds_accents() {
        let mut logs = Logs::new(None);
        logs.push(record(Level::Info, "vn_test", "Ação concluída"));
        logs.needle = "acao".to_owned();
        let drawn = vn_ui_test::draw(1_200.0, 800.0, |ui| logs.show(ui));
        assert!(drawn.contains("Ação concluída"), "{}", drawn.transcript());
    }

    #[test]
    fn an_empty_view_says_so() {
        let mut logs = Logs::new(None);
        let drawn = vn_ui_test::draw(1_200.0, 800.0, |ui| logs.show(ui));
        assert!(drawn.contains("Nothing logged yet"));
    }
}
