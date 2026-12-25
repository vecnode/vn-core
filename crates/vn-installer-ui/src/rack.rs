//! The rack-faceplate layout, painted from display data supplied by the installer.

use egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Id, Key, Label, Layout, Margin, Pos2, Rect,
    Response, ScrollArea, Sense, Stroke, StrokeKind, TextFormat, Ui, Vec2, text::LayoutJob,
};

use crate::ui::{self, ButtonKind, Icon, Palette, Weight};
use crate::view::*;
use crate::{InstallerUi, Intent, ThemeChoice};

const SUITE_ROW_HEIGHT: f32 = 54.0;
const PLUGIN_ROW_HEIGHT: f32 = 47.0;
const FOLDERS_ROW_HEIGHT: f32 = 49.0;
const APP_ICON_HEIGHT: f32 = 37.0;
const BRAND_HEIGHT: f32 = 25.0;

#[derive(Default)]
struct SearchEvents {
    changed: bool,
    focus_first: bool,
}

/// Draw the rack page and every app-owned overlay for one frame.
pub(crate) fn show(app: &mut InstallerUi, ui: &mut Ui, view: &InstallerView, intents: &mut Vec<Intent>) {
    app.rack_ui(ui, view, intents);
    app.overlays(ui.ctx(), view, intents);
}

impl InstallerUi {
    fn rack_ui(&mut self, ui: &mut Ui, view: &InstallerView, intents: &mut Vec<Intent>) {
        let ctx = ui.ctx().clone();
        let dark = ui.visuals().dark_mode;
        if let Some(catalog) = view.catalog.as_ref() {
            self.ensure_selection(catalog, None, None);
        }
        let pal = Palette::for_dark(dark);
        let width = ui.available_width();
        let metrics = ui::metrics(width);
        let catalog = view.catalog.as_ref();

        egui::Panel::left("sidebar")
            .exact_size(metrics.sidebar)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(pal.sidebar)
                    .inner_margin(Margin::symmetric(18, 24)),
            )
            .show(ui, |ui| {
                self.sidebar(ui, &pal, view, intents);
            });

        let top = egui::Panel::top("top")
            .exact_size(60.0)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(pal.bg)
                    .inner_margin(Margin::symmetric(metrics.padding as i8, 0)),
            )
            .show(ui, |ui| {
                self.top_bar(ui, &pal, view, intents);
            });
        let top_rect = top.response.rect;
        ui.painter().hline(
            top_rect.x_range(),
            top_rect.bottom() - 0.5,
            Stroke::new(1.0, pal.line),
        );

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(pal.bg)
                    .inner_margin(Margin::symmetric(metrics.padding as i8, 0)),
            )
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut footer = egui::Panel::bottom("main-footer")
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(egui::Frame::new().fill(pal.bg).inner_margin(Margin {
                        left: 0,
                        right: 0,
                        top: 0,
                        bottom: 19,
                    }));
                if self.folders_open {
                    footer = footer.exact_size(expanded_folders_height(ctx.content_rect().height()));
                }
                footer.show(ui, |ui| {
                    self.footer(ui, &pal, view, intents);
                });

                ui.add_space(22.0);
                draw_banners(ui, &view.banners, intents);

                if let Some(catalog) = catalog {
                    if let Some(suite) = self.selected_suite(catalog) {
                        self.suite_header(ui, &pal, suite, intents);
                        ui.add_space(16.0);
                        self.suite_facts(ui, &pal, suite);
                        ui.add_space(14.0);
                        self.plugin_browser(ui, &pal, &metrics, suite, view, intents);
                    }
                } else {
                    self.loading_placeholder(ui, &pal, view.loading);
                }
            });
    }

    // ------------------------------------------------------------------ sidebar

    fn sidebar(&mut self, ui: &mut Ui, pal: &Palette, view: &InstallerView, intents: &mut Vec<Intent>) {
        let catalog = view.catalog.as_ref();
        ui.set_width(ui.available_width());

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 11.0;
            if let Some(texture) = &view.app_icon {
                let size = texture.size_vec2() * (APP_ICON_HEIGHT / texture.size_vec2().y);
                ui.add(
                    egui::Image::from_texture((texture.id(), size))
                        .fit_to_exact_size(size)
                        .corner_radius(9.0),
                );
            } else {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(APP_ICON_HEIGHT), Sense::hover());
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(9), pal.accent_soft);
                ui.painter()
                    .circle_stroke(rect.center(), 15.0, Stroke::new(2.0, pal.accent));
            }
            ui.vertical(|ui| {
                ui.add_space(1.0);
                ui.label(ui::text("VSTCraft", 16.0, Weight::Semibold, pal.text));
                ui.add(egui::Label::new(ui::tracked(
                    "INSTALLER",
                    11.2,
                    Weight::Semibold,
                    pal.text_faint,
                    0.85,
                )));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                egui::Frame::new()
                    .stroke(Stroke::new(1.0, pal.line))
                    .corner_radius(CornerRadius::same(13))
                    .inner_margin(Margin::symmetric(8, 2))
                    .show(ui, |ui| {
                        ui.label(ui::text(
                            format!("v{}", view.version),
                            12.0,
                            Weight::Medium,
                            pal.text_faint,
                        ));
                    });
            });
        });

        ui.add_space(31.0);
        ui.label(ui::text("Plugin library", 27.0, Weight::Semibold, pal.text));
        ui.add_space(7.0);

        ui.add(
            egui::Label::new(ui::text(
                view.sidebar.summary.clone(),
                12.0,
                Weight::Regular,
                pal.text_muted,
            ))
            .wrap(),
        );
        ui.add_space(16.0);

        let mut first_button = true;
        if let Some(button) = &view.sidebar.update_all {
            let response = ui::button_full(ui, pal, &button.label, button.icon, button.kind, button.enabled);
            if ui::clicked(ui, &response) {
                intents.push(button.intent.clone());
            }
            first_button = false;
        }
        if let Some(button) = &view.sidebar.install_new {
            if !first_button {
                ui.add_space(7.0);
            }
            let response = ui::button_full(ui, pal, &button.label, button.icon, button.kind, button.enabled);
            if ui::clicked(ui, &response) {
                intents.push(button.intent.clone());
            }
        }

        ui.add_space(22.0);
        ui.horizontal(|ui| {
            ui.add(Label::new(ui::tracked(
                "SUITES",
                11.2,
                Weight::Semibold,
                pal.text_faint,
                0.85,
            )));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let count = catalog.map(|catalog| catalog.suites.len()).unwrap_or(0);
                ui.label(ui::text(count.to_string(), 12.0, Weight::Regular, pal.text_faint));
            });
        });
        ui.add_space(6.0);

        let footer_height = 49.0;
        let list_height = (ui.available_height() - footer_height).max(0.0);
        if let Some(catalog) = catalog {
            ScrollArea::vertical()
                .id_salt("suite-list")
                .max_height(list_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for suite in &catalog.suites {
                        let selected = self.selected_suite.as_deref() == Some(suite.id.as_str());
                        let response = self.suite_row(ui, pal, suite, selected);
                        if ui::clicked(ui, &response) {
                            response.request_focus();
                            self.select_suite(&suite.id, catalog);
                        }
                    }
                });
        }

        let remaining = ui.available_height();
        if remaining > 0.0 {
            ui.add_space((remaining - footer_height).max(0.0));
        }
        ui.add_space(12.0);
        ui::rule(ui, pal.line);
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add(Label::new(ui::tracked(
                "MADE BY",
                11.0,
                Weight::Semibold,
                pal.text_faint,
                0.75,
            )));
            if let Some(texture) = view.company_logo.as_ref() {
                let size = texture.size_vec2() * (BRAND_HEIGHT / texture.size_vec2().y);
                ui.add(
                    egui::Image::from_texture((texture.id(), size))
                        .fit_to_exact_size(size)
                        .tint(pal.text),
                );
            } else {
                ui.label(ui::text("Crafted Audio", 12.0, Weight::Medium, pal.text_faint));
            }
        });
    }

    fn suite_row(&self, ui: &mut Ui, pal: &Palette, suite: &SuiteView, selected: bool) -> Response {
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), SUITE_ROW_HEIGHT), Sense::click());
        let hovered = response.hovered();
        let painter = ui.painter().with_clip_rect(rect.expand(1.0));

        if selected {
            painter.rect_filled(rect, CornerRadius::same(10), pal.selected_bg);
            painter.rect_stroke(
                rect,
                CornerRadius::same(10),
                Stroke::new(1.0, pal.selected_border),
                StrokeKind::Inside,
            );
        } else if hovered {
            painter.rect_filled(rect, CornerRadius::same(10), pal.surface_hover);
        }
        if response.has_focus() {
            painter.rect_stroke(
                rect.expand(2.0),
                CornerRadius::same(12),
                Stroke::new(2.0, pal.accent),
                StrokeKind::Outside,
            );
        }

        let avatar = Rect::from_center_size(
            Pos2::new(rect.left() + 9.0 + 19.0, rect.center().y),
            Vec2::splat(38.0),
        );
        if let Some(texture) = suite.emblem(pal.dark) {
            let size = texture.size_vec2() * (avatar.width() / texture.size_vec2().x);
            egui::Image::from_texture((texture.id(), size))
                .fit_to_exact_size(Vec2::splat(avatar.width()))
                .corner_radius(9.0)
                .paint_at(ui, avatar);
        } else {
            painter.rect_filled(avatar, CornerRadius::same(9), pal.surface_hover);
            let initial = suite.name.chars().next().unwrap_or('?').to_string();
            painter.text(
                avatar.center(),
                Align2::CENTER_CENTER,
                initial,
                Weight::Semibold.font(18.0),
                pal.text,
            );
        }

        let text_x = avatar.right() + 10.0;
        let clip = Rect::from_min_max(
            Pos2::new(text_x, rect.top()),
            Pos2::new(rect.right() - 28.0, rect.bottom()),
        );
        let text_painter = ui.painter().with_clip_rect(clip);
        text_painter.text(
            Pos2::new(text_x, rect.top() + 9.5),
            Align2::LEFT_TOP,
            &suite.name,
            Weight::Semibold.font(12.5),
            pal.text,
        );
        let (color, halo) = match suite.status.tone {
            StatusTone::Accent => (pal.led, pal.led_halo),
            StatusTone::Green => (pal.green, pal.green_halo),
            StatusTone::Error => (pal.error, pal.error.gamma_multiply(0.2)),
        };
        let meta = format!(
            "{} · {}",
            suite.status.short,
            plural(suite.plugins.len(), "plug-in", "plug-ins")
        );
        ui::paint_meta_dot_text(
            &text_painter,
            text_x,
            rect.top() + 34.0,
            color,
            halo,
            &meta,
            Weight::Regular.font(12.0),
        );

        if selected || hovered {
            let arrow =
                Rect::from_center_size(Pos2::new(rect.right() - 18.0, rect.center().y), Vec2::splat(13.0));
            ui::paint_icon(
                &painter,
                arrow,
                Icon::ArrowRight,
                if selected { pal.accent } else { pal.text_faint },
            );
        }
        if hovered {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let name = suite.name.clone();
        response.widget_info(move || {
            egui::WidgetInfo::selected(egui::accesskit::Role::Button, true, selected, name.clone())
        });
        response
    }

    // ------------------------------------------------------------------ top bar

    fn top_bar(&mut self, ui: &mut Ui, pal: &Palette, view: &InstallerView, intents: &mut Vec<Intent>) {
        ui.horizontal_centered(|ui| {
            let (led_rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
            ui::paint_led(ui.painter(), led_rect.center(), pal.green, pal.green_halo, 3.0);
            ui.label(ui::text("Latest release", 12.0, Weight::Regular, pal.text_muted));
            if let Some(catalog) = view.catalog.as_ref() {
                ui.label(ui::text(catalog.tag.clone(), 12.0, Weight::Semibold, pal.text))
                    .on_hover_text(format!("Released {}", catalog.released));
                ui.label(ui::text(
                    format!("·  Today, {}", catalog.today),
                    12.0,
                    Weight::Regular,
                    pal.text_faint,
                ));
            } else {
                ui.label(ui::text("Loading…", 12.0, Weight::Regular, pal.text_faint));
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                let enabled = !view.loading && view.job.is_none();
                let response = ui::button_small(
                    ui,
                    pal,
                    "Check for updates",
                    Some(Icon::Refresh),
                    ButtonKind::Quiet,
                    enabled,
                );
                if ui::clicked(ui, &response) {
                    intents.push(Intent::RefreshCatalog);
                }
                let dark = ui.visuals().dark_mode;
                let (icon, next, tip) = if dark {
                    (Icon::Sun, ThemeChoice::Light, "Switch to light theme")
                } else {
                    (Icon::Moon, ThemeChoice::Dark, "Switch to dark theme")
                };
                let response = ui::icon_button(ui, pal, icon, true, tip);
                if ui::clicked(ui, &response) {
                    intents.push(Intent::SetTheme(next));
                }
                if view.loading || view.scanning {
                    ui.add(egui::Spinner::new().size(15.0).color(pal.accent));
                }
            });
        });
    }

    // ------------------------------------------------------------------ main top

    fn loading_placeholder(&self, ui: &mut Ui, pal: &Palette, loading: bool) {
        ui.add_space(72.0);
        ui.vertical_centered(|ui| {
            if loading {
                ui.add(egui::Spinner::new().size(22.0).color(pal.accent));
                ui.add_space(10.0);
                ui.label(ui::text(
                    "Reading the latest release…",
                    14.0,
                    Weight::Medium,
                    pal.text_muted,
                ));
            } else {
                ui.label(ui::text(
                    "No release loaded. Use Check for updates to try again.",
                    14.0,
                    Weight::Medium,
                    pal.text_muted,
                ));
            }
        });
    }

    fn suite_header(&mut self, ui: &mut Ui, pal: &Palette, suite: &SuiteView, intents: &mut Vec<Intent>) {
        let buttons = &suite.actions;
        let button_gap = 7.0;
        let actions_width = if buttons.is_empty() {
            0.0
        } else {
            buttons
                .iter()
                .map(|button| ui::button_width(ui, &button.label, button.icon, 40.0, 12.0))
                .sum::<f32>()
                + button_gap * (buttons.len() - 1) as f32
        };
        let content_width = ui.available_width();
        let text_width = (content_width - 58.0 - 15.0 - actions_width - 15.0).max(170.0);
        let description_font = Weight::Regular.font(14.0);
        let description_height = ui
            .painter()
            .layout(
                suite.description.clone(),
                description_font.clone(),
                pal.text_muted,
                ui::ch_width(ui, description_font, pal.text_muted, 68.0).min(text_width),
            )
            .size()
            .y;
        let title_height = ui
            .painter()
            .layout_no_wrap(suite.name.clone(), Weight::Semibold.font(25.0), pal.text)
            .size()
            .y;
        // Keep the designed header height for normal copy, but let unusually long suite
        // descriptions grow instead of spilling into the facts row.
        let base_height: f32 = if content_width < 760.0 { 92.0 } else { 78.0 };
        let header_height = base_height.max(title_height + 6.0 + description_height + 4.0);

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 15.0;
            if let Some(texture) = suite.emblem(pal.dark) {
                let size = texture.size_vec2() * (58.0 / texture.size_vec2().x);
                let response = ui.allocate_exact_size(Vec2::splat(58.0), Sense::hover()).1;
                egui::Image::from_texture((texture.id(), size))
                    .fit_to_exact_size(Vec2::splat(58.0))
                    .corner_radius(13.0)
                    .paint_at(ui, response.rect);
                let painter = ui.painter();
                painter.rect_stroke(
                    response.rect,
                    CornerRadius::same(13),
                    Stroke::new(1.0, pal.line),
                    StrokeKind::Inside,
                );
            } else {
                let response = ui.allocate_exact_size(Vec2::splat(58.0), Sense::hover()).1;
                ui.painter()
                    .rect_filled(response.rect, CornerRadius::same(13), pal.surface_hover);
                let initial = suite.name.chars().next().unwrap_or('?').to_string();
                ui.painter().text(
                    response.rect.center(),
                    Align2::CENTER_CENTER,
                    initial,
                    Weight::Semibold.font(25.0),
                    pal.text,
                );
            }

            ui.allocate_ui_with_layout(
                Vec2::new(text_width, header_height),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(text_width);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        ui.label(ui::text(suite.name.as_str(), 25.0, Weight::Semibold, pal.text));
                        let (fg, bg, border, led) = match suite.status.tone {
                            StatusTone::Accent => {
                                (pal.accent_text, pal.accent_soft, pal.accent_border, pal.led)
                            }
                            StatusTone::Green => (
                                pal.green,
                                Color32::from_rgba_unmultiplied(46, 122, 73, 25),
                                pal.green,
                                pal.green,
                            ),
                            StatusTone::Error => (
                                pal.error,
                                pal.error.gamma_multiply(0.14),
                                pal.error.gamma_multiply(0.4),
                                pal.error,
                            ),
                        };
                        let pill_response = ui::pill(ui, pal, &suite.status.short, fg, bg, border, led);
                        pill_response.on_hover_text(&suite.status.label);
                    });
                    ui.add_space(6.0);
                    let width = ui::ch_width(ui, Weight::Regular.font(14.0), pal.text_muted, 68.0)
                        .min(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.set_width(width);
                        ui.add(
                            Label::new(ui::text(
                                suite.description.clone(),
                                14.0,
                                Weight::Regular,
                                pal.text_muted,
                            ))
                            .wrap(),
                        );
                    });
                },
            );
            if !buttons.is_empty() {
                ui.allocate_ui_with_layout(
                    Vec2::new(actions_width, header_height),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = button_gap;
                        for button in buttons.iter().rev() {
                            let response =
                                ui::button(ui, pal, &button.label, button.icon, button.kind, button.enabled);
                            if ui::clicked(ui, &response) {
                                intents.push(button.intent.clone());
                            }
                        }
                    },
                );
            }
        });
    }

    fn suite_facts(&self, ui: &mut Ui, pal: &Palette, suite: &SuiteView) {
        ui::rule(ui, pal.line);
        ui.add_space(10.0);
        ui.add(
            Label::new(ui::text(
                suite.facts.join("  ·  "),
                12.0,
                Weight::Regular,
                pal.text_muted,
            ))
            .wrap(),
        );
        ui.add_space(10.0);
        ui::rule(ui, pal.line);
    }

    // ------------------------------------------------------------------ plug-in browser

    fn plugin_browser(
        &mut self,
        ui: &mut Ui,
        pal: &Palette,
        metrics: &ui::Metrics,
        suite: &SuiteView,
        view: &InstallerView,
        intents: &mut Vec<Intent>,
    ) {
        let area = ui.available_size();
        ui.spacing_mut().item_spacing.x = metrics.gap;
        ui.horizontal_top(|ui| {
            let list_width = metrics.list.min((area.x - 230.0 - metrics.gap).max(160.0));
            ui.allocate_ui_with_layout(
                Vec2::new(list_width, area.y),
                Layout::top_down(Align::Min),
                |ui| {
                    self.plugin_browser_list(ui, pal, suite);
                },
            );
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width().max(0.0), area.y),
                Layout::top_down(Align::Min),
                |ui| {
                    ScrollArea::vertical()
                        .id_salt("plugin-detail")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            self.plugin_detail(ui, pal, suite, area.y, view, intents);
                        });
                },
            );
        });
    }

    fn plugin_browser_list(&mut self, ui: &mut Ui, pal: &Palette, suite: &SuiteView) {
        let total = suite.plugins.len();
        ui.horizontal(|ui| {
            ui.label(ui::text("Browse plug-ins", 15.0, Weight::Semibold, pal.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let count = if self.plugin_query.trim().is_empty() {
                    total.to_string()
                } else {
                    format!("{} of {}", self.visible_plugins(suite).len(), total)
                };
                ui.label(ui::text(count, 12.0, Weight::Regular, pal.text_faint));
            });
        });
        ui.add_space(9.0);
        let events = self.plugin_search_field(ui, pal, total);
        let visible = self.visible_plugins(suite);
        if events.changed {
            let current_still_visible = self
                .selected_plugins
                .get(&suite.id)
                .is_some_and(|name| visible.iter().any(|plugin| &plugin.name == name));
            if !current_still_visible && let Some(first) = visible.first() {
                self.selected_plugins.insert(suite.id.clone(), first.name.clone());
            }
        }
        if events.focus_first {
            self.focus_plugin = visible.first().map(|plugin| plugin.name.clone());
        }
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical()
            .id_salt("plugin-list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if visible.is_empty() {
                    ui.add_space(16.0);
                    let message = if total == 0 {
                        "No plug-ins are available for this platform in this release.".to_owned()
                    } else if !self.plugin_query.trim().is_empty() {
                        format!(
                            "No plug-ins match “{}”. Try a name, role, or description.",
                            self.plugin_query.trim()
                        )
                    } else {
                        "No plug-ins in this suite.".to_owned()
                    };
                    ui.add(Label::new(ui::text(message, 12.5, Weight::Regular, pal.text_muted)).wrap());
                    return;
                }

                let grouped = suite.plugins.iter().any(|plugin| plugin.series.is_some());
                let mut last_series: Option<&str> = None;
                let mut ids: Vec<(String, Id)> = Vec::new();
                let mut click_target: Option<String> = None;
                let mut nav_target: Option<usize> = None;
                let scroll = self.scroll_plugin_into_view;
                let mut focus_for = self.focus_plugin.clone();

                for (index, plugin) in visible.iter().enumerate() {
                    if grouped && plugin.series.as_deref() != last_series {
                        if let Some(series) = plugin.series.as_deref() {
                            let count = visible
                                .iter()
                                .filter(|other| other.series.as_deref() == Some(series))
                                .count();
                            self.series_header(ui, pal, series, count);
                        }
                        last_series = plugin.series.as_deref();
                    }
                    let selected = self
                        .selected_plugins
                        .get(&suite.id)
                        .is_some_and(|name| name == &plugin.name);
                    let response = self.plugin_row(ui, pal, plugin, selected);
                    if selected && scroll {
                        response.scroll_to_me(Some(Align::Center));
                    }
                    if focus_for.as_deref() == Some(plugin.name.as_str()) {
                        response.request_focus();
                        focus_for = None;
                    }
                    if ui::clicked(ui, &response) {
                        response.request_focus();
                        click_target = Some(plugin.name.clone());
                    }
                    if response.has_focus() {
                        let (down, up, home, end) = ui.input(|input| {
                            (
                                input.key_pressed(Key::ArrowDown),
                                input.key_pressed(Key::ArrowUp),
                                input.key_pressed(Key::Home),
                                input.key_pressed(Key::End),
                            )
                        });
                        if down {
                            nav_target = Some((index + 1).min(visible.len() - 1));
                        } else if up {
                            nav_target = Some(index.saturating_sub(1));
                        } else if home {
                            nav_target = Some(0);
                        } else if end {
                            nav_target = Some(visible.len() - 1);
                        }
                    }
                    ids.push((plugin.name.clone(), response.id));
                }

                self.scroll_plugin_into_view = false;
                self.focus_plugin = focus_for;
                if let Some(target) = click_target {
                    self.select_plugin(&suite.id, &target, false);
                }
                if let Some(target) = nav_target
                    && let Some(plugin) = visible.get(target)
                {
                    let name = plugin.name.clone();
                    if let Some((_, id)) = ids.iter().find(|(existing, _)| existing == &name) {
                        ui.memory_mut(|memory| memory.request_focus(*id));
                    }
                    self.focus_plugin = Some(name.clone());
                    self.select_plugin(&suite.id, &name, true);
                }
            });
    }

    fn plugin_search_field(&mut self, ui: &mut Ui, pal: &Palette, total: usize) -> SearchEvents {
        let hint = format!("Search {}", plural(total, "plug-in", "plug-ins"));
        let has_query = !self.plugin_query.is_empty();
        let field = egui::Frame::new()
            .fill(pal.surface)
            .stroke(Stroke::new(1.0, pal.line))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(Margin::symmetric(10, 0))
            .show(ui, |ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), 36.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                        ui::paint_icon(ui.painter(), icon_rect, Icon::Search, pal.text_faint);
                        let search_id = ui.make_persistent_id(egui::IdSalt::new("plugin-search"));
                        let had_focus = ui.memory(|memory| memory.has_focus(search_id));
                        if (had_focus || self.search_was_focused)
                            && ui.input(|input| input.key_pressed(Key::Escape))
                            && !self.plugin_query.is_empty()
                        {
                            self.plugin_query.clear();
                        }
                        let has_query = !self.plugin_query.is_empty();
                        let width = (ui.available_width() - if has_query { 23.0 } else { 0.0 }).max(20.0);
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut self.plugin_query)
                                .id_salt("plugin-search")
                                .frame(egui::Frame::new())
                                .margin(Margin::ZERO)
                                .font(Weight::Regular.font(12.5))
                                .text_color(pal.text)
                                .hint_text(hint)
                                .align(egui::Align2::LEFT_CENTER)
                                .desired_width(width),
                        );
                        if has_query {
                            let (clear_rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                            let clear_id = ui.make_persistent_id("plugin-search-clear");
                            let clear = ui.interact(clear_rect, clear_id, Sense::click());
                            clear.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, "Clear search")
                            });
                            let color = if clear.hovered() { pal.text } else { pal.text_faint };
                            ui::paint_icon(ui.painter(), clear_rect.shrink(5.0), Icon::Close, color);
                            if clear.clicked() {
                                self.plugin_query.clear();
                            }
                        }
                        (response, had_focus)
                    },
                )
                .inner
            });
        let (response, had_focus) = field.inner;
        let focused = response.has_focus() || had_focus;
        self.search_was_focused = response.has_focus();
        if focused {
            ui.painter().rect_stroke(
                field.response.rect,
                CornerRadius::same(9),
                Stroke::new(1.0, pal.accent),
                StrokeKind::Inside,
            );
        }
        SearchEvents {
            changed: response.changed() || (has_query && self.plugin_query.is_empty()),
            focus_first: focused && ui.input(|input| input.key_pressed(Key::ArrowDown)),
        }
    }

    fn series_header(&self, ui: &mut Ui, pal: &Palette, series: &str, count: usize) {
        ui.add_space(7.0);
        ui.horizontal(|ui| {
            ui.add(Label::new(ui::tracked(
                &series.to_uppercase(),
                11.0,
                Weight::Semibold,
                pal.text_faint,
                0.85,
            )));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(ui::text(count.to_string(), 12.0, Weight::Regular, pal.text_faint));
            });
        });
        ui.add_space(4.0);
    }

    fn plugin_row(&self, ui: &mut Ui, pal: &Palette, plugin: &PluginView, selected: bool) -> Response {
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), PLUGIN_ROW_HEIGHT), Sense::click());
        let hovered = response.hovered();
        let painter = ui.painter().with_clip_rect(rect.expand(1.0));
        if selected {
            painter.rect_filled(rect, CornerRadius::same(8), pal.selected_bg);
            painter.rect_stroke(
                rect,
                CornerRadius::same(8),
                Stroke::new(1.0, pal.selected_border),
                StrokeKind::Inside,
            );
        } else if hovered {
            painter.rect_filled(rect, CornerRadius::same(8), pal.surface_hover);
        }
        if response.has_focus() {
            painter.rect_stroke(
                rect.expand(2.0),
                CornerRadius::same(10),
                Stroke::new(2.0, pal.accent),
                StrokeKind::Outside,
            );
        }

        let text_x = rect.left() + 9.0;
        let clip = Rect::from_min_max(
            Pos2::new(text_x, rect.top()),
            Pos2::new(rect.right() - 27.0, rect.bottom()),
        );
        let text_painter = ui.painter().with_clip_rect(clip);
        let role = plugin.role.as_str();
        text_painter.text(
            Pos2::new(text_x, rect.top() + 8.0),
            Align2::LEFT_TOP,
            &plugin.name,
            Weight::Semibold.font(12.5),
            pal.text,
        );
        if !role.is_empty() {
            text_painter.text(
                Pos2::new(text_x, rect.top() + 25.0),
                Align2::LEFT_TOP,
                role,
                Weight::Regular.font(12.0),
                pal.text_faint,
            );
        }
        if selected || hovered {
            let arrow =
                Rect::from_center_size(Pos2::new(rect.right() - 19.0, rect.center().y), Vec2::splat(13.0));
            ui::paint_icon(
                &painter,
                arrow,
                Icon::ArrowRight,
                if selected { pal.accent } else { pal.text_faint },
            );
        }
        if hovered {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let name = plugin.name.clone();
        response.widget_info(move || {
            egui::WidgetInfo::selected(egui::accesskit::Role::Button, true, selected, name.clone())
        });
        response
    }

    // ------------------------------------------------------------------ detail pane

    fn plugin_detail(
        &mut self,
        ui: &mut Ui,
        pal: &Palette,
        suite: &SuiteView,
        viewport_height: f32,
        view: &InstallerView,
        intents: &mut Vec<Intent>,
    ) {
        let detail_top = ui.cursor().top();
        let visible_count = suite.plugins.len();
        let Some(plugin) = self.selected_plugin(suite) else {
            ui.add_space(30.0);
            let message = if visible_count == 0 {
                "No plug-ins are available for this platform in this release."
            } else {
                "Select a plug-in to see its interface and details."
            };
            ui.add(Label::new(ui::text(message, 14.0, Weight::Regular, pal.text_muted)).wrap());
            return;
        };
        let preview = plugin.preview.as_deref();
        let preview_view = preview.and_then(|name| view.previews.iter().find(|preview| preview.name == name));
        if let Some(name) = preview
            && preview_view.is_none()
        {
            intents.push(Intent::PreviewRequested {
                name: name.to_owned(),
            });
        }
        let texture = preview_view
            .and_then(|preview| preview.texture.as_ref())
            .map(|texture| (texture.id(), texture.size_vec2()));
        let preview_error = preview_view.and_then(|preview| preview.error.clone());

        let viewport = ui.ctx().content_rect().height();
        // The mockup is a 100vh page with a 20-point margin around the window, so its
        // `clamp(246px, 35vh, 344px)` stage is 14 points taller than 35% of our client rect.
        let stage_height = (viewport * 0.35 + 14.0).clamp(246.0, 344.0);
        let (stage, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), stage_height), Sense::hover());
        let painter = ui.painter().with_clip_rect(stage);
        painter.rect_filled(stage, CornerRadius::same(12), pal.preview_bg);
        painter.rect_stroke(
            stage,
            CornerRadius::same(12),
            Stroke::new(1.0, pal.preview_line),
            StrokeKind::Inside,
        );

        if let Some((texture_id, texture_size)) = texture {
            let inner = stage.shrink(18.0);
            let scale = (inner.width() / texture_size.x)
                .min(inner.height() / texture_size.y)
                .max(0.01);
            let size = texture_size * scale;
            let image_rect = Rect::from_center_size(stage.center(), size);
            painter.rect_filled(
                image_rect.translate(Vec2::new(0.0, 7.0)).expand(2.0),
                CornerRadius::same(5),
                Color32::from_black_alpha(72),
            );
            egui::Image::from_texture((texture_id, texture_size))
                .fit_to_exact_size(size)
                .corner_radius(3.0)
                .paint_at(ui, image_rect);
        } else if let Some(error) = &preview_error {
            painter.text(
                stage.center() - Vec2::new(0.0, 8.0),
                Align2::CENTER_CENTER,
                "Preview unavailable",
                Weight::Semibold.font(13.0),
                pal.text_muted,
            );
            painter.text(
                stage.center() + Vec2::new(0.0, 12.0),
                Align2::CENTER_CENTER,
                error,
                Weight::Regular.font(11.5),
                pal.text_faint,
            );
        } else if preview.is_some() {
            ui.put(stage, egui::Spinner::new().size(18.0).color(pal.accent));
        } else {
            painter.text(
                stage.center() - Vec2::new(0.0, 8.0),
                Align2::CENTER_CENTER,
                "No preview for this plug-in yet",
                Weight::Semibold.font(13.0),
                pal.text_muted,
            );
            painter.text(
                stage.center() + Vec2::new(0.0, 12.0),
                Align2::CENTER_CENTER,
                "The bundled browser will include one when it is available.",
                Weight::Regular.font(11.5),
                pal.text_faint,
            );
        }

        ui.add_space(15.0);
        ui.horizontal(|ui| {
            ui.label(ui::text(&plugin.name, 23.0, Weight::Semibold, pal.text));
            if !plugin.role.is_empty() {
                ui.label(ui::text(&plugin.role, 12.5, Weight::Medium, pal.accent_text));
            }
        });
        ui.add_space(3.0);
        let current = &suite.plugins;
        let index = current
            .iter()
            .position(|candidate| candidate.name == plugin.name)
            .unwrap_or(0);
        let mut parts = Vec::new();
        if let Some(series) = plugin.series.as_deref() {
            parts.push(series.to_owned());
        }
        parts.push(format!("Plug-in {} of {}", index + 1, current.len()));
        ui.label(ui::text(parts.join(" · "), 12.0, Weight::Regular, pal.text_faint));
        if !plugin.description.is_empty() {
            ui.add_space(9.0);
            let width =
                ui::ch_width(ui, Weight::Regular.font(14.5), pal.text, 68.0).min(ui.available_width());
            ui.horizontal(|ui| {
                ui.set_width(width);
                ui.add(
                    Label::new(ui::text(
                        plugin.description.as_str(),
                        14.5,
                        Weight::Regular,
                        pal.text,
                    ))
                    .wrap(),
                );
            });
        }
        let specs = &plugin.specs;
        if !specs.is_empty() {
            ui.add_space(10.0);
            ui.add(
                Label::new(ui::text(
                    specs.join("  ·  "),
                    12.0,
                    Weight::Regular,
                    pal.text_muted,
                ))
                .wrap(),
            );
        }

        let total = current.len();
        let mut job = LayoutJob::default();
        job.append(
            "Included in ",
            0.0,
            TextFormat {
                font_id: Weight::Regular.font(12.0),
                color: pal.text_muted,
                ..Default::default()
            },
        );
        job.append(
            &suite.name,
            0.0,
            TextFormat {
                font_id: Weight::Semibold.font(12.0),
                color: pal.text,
                ..Default::default()
            },
        );
        job.append(
            &format!(
                " — installed with all {} and their user guides.",
                plural(total, "plug-in", "plug-ins")
            ),
            0.0,
            TextFormat {
                font_id: Weight::Regular.font(12.0),
                color: pal.text_muted,
                ..Default::default()
            },
        );
        let used = ui.cursor().top() - detail_top;
        let remaining = viewport_height - used;
        ui.add_space((remaining - 42.0).max(11.0));
        ui.horizontal_top(|ui| {
            ui.set_width(
                ui::ch_width(ui, Weight::Regular.font(12.0), pal.text_muted, 68.0).min(ui.available_width()),
            );
            ui.add_space(2.0);
            let (dot, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
            ui::paint_led(ui.painter(), dot.center(), pal.led, pal.led_halo, 2.5);
            ui.add(Label::new(job).wrap());
        });
    }

    // ------------------------------------------------------------------ footer

    fn footer(&mut self, ui: &mut Ui, pal: &Palette, view: &InstallerView, intents: &mut Vec<Intent>) {
        if let Some(job) = &view.job {
            let title = job.title.clone();
            let step = job.step.clone();
            let downloaded = job.downloaded;
            ui.add_space(6.0);
            egui::Frame::new()
                .fill(pal.surface)
                .stroke(Stroke::new(1.0, pal.line))
                .corner_radius(CornerRadius::same(9))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(15.0).color(pal.accent));
                        ui.label(ui::text(&title, 12.5, Weight::Semibold, pal.text));
                        if !step.is_empty() {
                            ui.label(ui::text(&step, 12.0, Weight::Regular, pal.text_muted));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add_enabled(true, egui::Button::new("Cancel")).clicked() {
                                intents.push(Intent::CancelJob);
                            }
                        });
                    });
                    if let Some((done, total)) = downloaded {
                        let fraction = if total > 0 {
                            done as f32 / total as f32
                        } else {
                            0.0
                        };
                        ui.add(egui::ProgressBar::new(fraction).desired_height(8.0).text(format!(
                            "{} / {}",
                            human_size(done),
                            human_size(total)
                        )));
                    }
                });
        }

        if !view.log.is_empty() {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(ui::text("Activity", 12.0, Weight::Regular, pal.text_muted));
                if ui.small_button("Clear").clicked() {
                    intents.push(Intent::ClearLog);
                }
            });
            ScrollArea::vertical()
                .id_salt("activity-log")
                .max_height(70.0)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for line in &view.log {
                        let color = if line.ok { pal.text_muted } else { pal.error };
                        ui.add(Label::new(ui::text(&line.text, 12.0, Weight::Regular, color)).wrap());
                    }
                });
        }

        self.install_folders(ui, pal, view, intents);

        if let Some(error) = &view.self_update_error {
            ui.add_space(4.0);
            ui.add(
                Label::new(ui::text(
                    format!("Installer update check: {error}"),
                    12.0,
                    Weight::Regular,
                    pal.text_faint,
                ))
                .wrap(),
            );
        }
    }

    fn install_folders(
        &mut self,
        ui: &mut Ui,
        pal: &Palette,
        view: &InstallerView,
        intents: &mut Vec<Intent>,
    ) {
        let Some(folders) = view.folders.as_ref() else {
            return;
        };
        let idle = view.job.is_none();

        ui.add_space(if self.folders_open { 8.0 } else { 12.0 });
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), FOLDERS_ROW_HEIGHT),
            Sense::click(),
        );
        let hovered = response.hovered();
        let painter = ui.painter().with_clip_rect(rect.expand(1.0));
        painter.rect_filled(rect, CornerRadius::same(10), pal.ghost_bg);
        painter.rect_stroke(
            rect,
            CornerRadius::same(10),
            Stroke::new(1.0, if hovered { pal.line_strong } else { pal.line }),
            StrokeKind::Inside,
        );
        if hovered {
            painter.rect_filled(rect, CornerRadius::same(10), pal.surface_hover);
        }
        if response.has_focus() {
            painter.rect_stroke(
                rect.expand(2.0),
                CornerRadius::same(12),
                Stroke::new(2.0, pal.accent),
                StrokeKind::Outside,
            );
        }

        let icon_box = Rect::from_center_size(
            Pos2::new(rect.left() + 12.0 + 14.5, rect.center().y),
            Vec2::splat(29.0),
        );
        painter.rect_filled(icon_box, CornerRadius::same(8), pal.surface_hover);
        ui::paint_icon(&painter, icon_box.shrink(7.0), Icon::Folder, pal.text_muted);
        let text_x = icon_box.right() + 11.0;
        let text_painter = ui.painter().with_clip_rect(Rect::from_min_max(
            Pos2::new(text_x, rect.top()),
            Pos2::new(rect.right() - 30.0, rect.bottom()),
        ));
        text_painter.text(
            Pos2::new(text_x, rect.top() + 9.0),
            Align2::LEFT_TOP,
            "Install folders",
            Weight::Semibold.font(12.0),
            pal.text,
        );
        let subtitle = if self.folders_open {
            "New installs go here; installed suites update in place"
        } else {
            "Folders for VST3, CLAP and user guides"
        };
        text_painter.text(
            Pos2::new(text_x, rect.top() + 26.0),
            Align2::LEFT_TOP,
            subtitle,
            Weight::Regular.font(12.0),
            pal.text_faint,
        );
        let chevron =
            Rect::from_center_size(Pos2::new(rect.right() - 20.0, rect.center().y), Vec2::splat(14.0));
        ui::paint_icon(&painter, chevron, Icon::ChevronDown, pal.text_faint);
        if hovered {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if ui::clicked(ui, &response) {
            response.request_focus();
            self.folders_open = !self.folders_open;
        }
        let open = self.folders_open;
        response.widget_info(move || {
            egui::WidgetInfo::selected(egui::accesskit::Role::Button, true, open, "Install folders")
        });

        if !self.folders_open {
            return;
        }

        ui.add_space(6.0);
        egui::Frame::new()
            .fill(pal.surface)
            .stroke(Stroke::new(1.0, pal.line))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("folder-settings-scroll")
                    .max_height(ui.available_height().max(0.0))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Grid::new("folders")
                            .num_columns(3)
                            .min_row_height(26.0)
                            .spacing([12.0, 4.0])
                            .show(ui, |ui| {
                                for row in &folders.rows {
                                    let kind = row.slot;
                                    let dir = &row.path;
                                    let is_standard = row.is_standard;
                                    ui.label(ui::text(kind.label(), 12.0, Weight::Regular, pal.text_muted));
                                    ui.add(
                                        Label::new(ui::text(
                                            dir.clone(),
                                            12.0,
                                            Weight::Regular,
                                            pal.text_muted,
                                        ))
                                        .extend(),
                                    )
                                    .on_hover_text(if is_standard {
                                        "The standard folder"
                                    } else {
                                        "Your folder"
                                    });
                                    ui.horizontal(|ui| {
                                        if ui
                                            .add_enabled(idle, egui::Button::new("Change…").small())
                                            .on_hover_text("Pick another folder, or make a new one")
                                            .clicked()
                                        {
                                            intents.push(Intent::PickFolder { slot: kind });
                                        }
                                        if row.exists && ui.small_button("Open").clicked() {
                                            intents.push(Intent::OpenFolder { slot: kind });
                                        }
                                        let label = if row.just_copied { "Copied!" } else { "Copy path" };
                                        if ui
                                            .small_button(label)
                                            .on_hover_text(
                                                "Copy this folder's path, to paste into your DAW's \
                                                 plug-in folder settings",
                                            )
                                            .clicked()
                                        {
                                            intents.push(Intent::CopyPath { slot: kind });
                                        }
                                        if !is_standard
                                            && ui
                                                .add_enabled(idle, egui::Button::new("Use default").small())
                                                .on_hover_text(row.standard.clone())
                                                .clicked()
                                        {
                                            intents.push(Intent::ResetFolder { slot: kind });
                                        }
                                    });
                                    ui.end_row();
                                }
                            });

                        if folders.custom_plugins {
                            ui.add_space(4.0);
                            ui.add(
                                Label::new(ui::text(
                                    "You're using your own plug-in folder. Your DAW won't find these \
                                     plug-ins until you add the folder to its plug-in locations \
                                     (usually under Preferences or Plug-in Manager), using \"Copy \
                                     path\" above, then rescan.",
                                    12.0,
                                    Weight::Regular,
                                    pal.warn,
                                ))
                                .wrap(),
                            );
                        }
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.add(
                                Label::new(ui::text(
                                    "Pro Tools loads only AAX plug-ins. To use these plug-ins there, \
                                 load their VST3 versions inside a free host plug-in such as ",
                                    12.0,
                                    Weight::Regular,
                                    pal.text_muted,
                                ))
                                .wrap(),
                            );
                            ui.hyperlink_to(
                                ui::text("Plugin Buddy", 12.0, Weight::Regular, pal.accent_text),
                                "https://www.modalics.com/products/plugin-buddy-free",
                            );
                            ui.add(
                                Label::new(ui::text(
                                    " (AAX, Windows and macOS).",
                                    12.0,
                                    Weight::Regular,
                                    pal.text_muted,
                                ))
                                .wrap(),
                            );
                        });
                    });
            });
    }

    // ------------------------------------------------------------------ overlays

    fn overlays(&mut self, ctx: &egui::Context, view: &InstallerView, intents: &mut Vec<Intent>) {
        let mut setup_shown = false;
        let mut remove_shown = false;
        for overlay in &view.overlays {
            match overlay {
                OverlayView::Install(install) => install_overlay(ctx, install, intents),
                OverlayView::Setup(setup) => {
                    setup_shown = true;
                    self.setup_overlay(ctx, setup, intents);
                }
                OverlayView::Remove(remove) => {
                    remove_shown = true;
                    self.remove_overlay(ctx, remove, intents);
                }
                OverlayView::Daw(daw) => draw_daw_overlay(ctx, daw, intents),
            }
        }
        if !setup_shown {
            self.setup_desktop = true;
        }
        if !remove_shown {
            self.remove_key = None;
        }
    }

    fn setup_overlay(&mut self, ctx: &egui::Context, setup: &SetupOverlay, intents: &mut Vec<Intent>) {
        let pal = Palette::for_dark(ctx.theme() == egui::Theme::Dark);
        let modal = egui::Modal::new(egui::Id::unique("setup-offer"))
            .frame(ui::modal_frame(&pal))
            .backdrop_color(ui::modal_backdrop(&pal))
            .show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.heading(&setup.title);
                for paragraph in &setup.paragraphs {
                    ui.label(paragraph);
                }
                if setup.show_desktop_checkbox {
                    ui.add_space(4.0);
                    ui.checkbox(&mut self.setup_desktop, "Add a shortcut to the desktop");
                }
                for note in &setup.notes {
                    ui.label(egui::RichText::new(note).weak().small());
                }
                if let Some(error) = &setup.error {
                    ui.label(egui::RichText::new(error).color(ui.visuals().error_fg_color));
                }
                if setup.busy {
                    ui.label(
                        egui::RichText::new("Wait for the current download or install to finish first.")
                            .weak()
                            .small(),
                    );
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if let Some(label) = &setup.accept_label
                        && ui.add_enabled(!setup.busy, egui::Button::new(label)).clicked()
                    {
                        intents.push(Intent::SetupAccept {
                            desktop: self.setup_desktop,
                        });
                    }
                    if setup.open_installed
                        && ui
                            .add_enabled(!setup.busy, egui::Button::new("Open the installed one"))
                            .clicked()
                    {
                        intents.push(Intent::SetupOpenInstalled);
                    }
                    if ui.button("Not now").clicked() {
                        intents.push(Intent::SetupLater);
                    }
                });
            });
        if modal.should_close() {
            intents.push(Intent::SetupLater);
        }
    }

    fn remove_overlay(&mut self, ctx: &egui::Context, remove: &RemoveOverlay, intents: &mut Vec<Intent>) {
        if self.remove_key.as_deref() != Some(remove.key.as_str()) {
            self.remove_key = Some(remove.key.clone());
            self.remove_delete_data = !remove.plugins;
        }
        let pal = Palette::for_dark(ctx.theme() == egui::Theme::Dark);
        let modal = egui::Modal::new(egui::Id::unique("remove-suite"))
            .frame(ui::modal_frame(&pal))
            .backdrop_color(ui::modal_backdrop(&pal))
            .show(ctx, |ui| {
                ui.set_max_width(460.0);
                if remove.plugins {
                    ui.heading(format!("Uninstall {}?", remove.name));
                    ui.label(format!(
                        "This uninstalls the {} plug-ins (VST3 and CLAP) and their user guides. \
                         Projects that use them will open without them until you install them again.",
                        remove.name
                    ));
                } else {
                    ui.heading(format!("Delete saved files for {}?", remove.name));
                    ui.label(format!(
                        "The {} plug-ins aren't installed, but they left files.",
                        remove.name
                    ));
                }
                ui.add_space(6.0);

                if remove.data.is_empty() {
                    ui.label(
                        egui::RichText::new(format!("No saved files were found for {}.", remove.name)).weak(),
                    );
                } else {
                    if remove.plugins {
                        ui.checkbox(
                            &mut self.remove_delete_data,
                            "Also delete my presets and saved files",
                        );
                    }
                    ui.label(
                        egui::RichText::new(
                            "Your own presets, settings, drum kits, grooves and recorded audio \
                             that the plug-ins saved, in:",
                        )
                        .weak()
                        .small(),
                    );
                    for (index, item) in remove.data.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("{}  ({})", item.path, human_size(item.size)))
                                    .monospace()
                                    .small(),
                            );
                            if ui.small_button("Open").clicked() {
                                intents.push(Intent::OpenSavedData { index });
                            }
                        });
                    }
                    if self.remove_delete_data {
                        ui.label(
                            egui::RichText::new(
                                "These files can't be recovered. Projects that use your own presets \
                                 or recordings from these plug-ins may not load as they did. Copy \
                                 anything you want to keep first.",
                            )
                            .color(ui.visuals().warn_fg_color),
                        );
                    } else if remove.plugins {
                        ui.label(
                            egui::RichText::new(
                                "Leave this off to keep them, for example when you're moving the \
                                 plug-ins to another folder: they'll still be there after you \
                                 install again.",
                            )
                            .weak()
                            .small(),
                        );
                    }
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let label = match (remove.plugins, self.remove_delete_data) {
                        (true, false) => "Uninstall",
                        (true, true) => "Uninstall and delete files",
                        (false, _) => "Delete files",
                    };
                    let can = remove.plugins || !remove.data.is_empty();
                    if ui.add_enabled(can, egui::Button::new(label)).clicked() {
                        intents.push(Intent::RemoveConfirmed {
                            delete_data: self.remove_delete_data && !remove.data.is_empty(),
                        });
                    }
                    if ui.button("Cancel").clicked() {
                        intents.push(Intent::RemoveCancelled);
                    }
                });
            });
        if modal.should_close() {
            intents.push(Intent::RemoveCancelled);
        }
    }
}

fn install_overlay(ctx: &egui::Context, install: &InstallOverlay, intents: &mut Vec<Intent>) {
    let dark = ctx.theme() == egui::Theme::Dark;
    let pal = Palette::for_dark(dark);
    let modal = egui::Modal::new(egui::Id::unique("install-confirm"))
        .frame(ui::modal_frame(&pal))
        .backdrop_color(ui::modal_backdrop(&pal))
        .show(ctx, |ui| {
            ui.set_width(540.0);
            ui.spacing_mut().item_spacing.y = 0.0;

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                let (tile, _) = ui.allocate_exact_size(Vec2::splat(46.0), Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(tile, CornerRadius::same(12), pal.accent_soft);
                painter.rect_stroke(
                    tile,
                    CornerRadius::same(12),
                    Stroke::new(1.0, pal.accent_border),
                    StrokeKind::Inside,
                );
                ui::paint_icon(painter, tile.shrink(13.0), Icon::Download, pal.accent_text);

                ui.vertical(|ui| {
                    ui.add_space(1.0);
                    ui.add(Label::new(ui::tracked(
                        &install.eyebrow,
                        10.5,
                        Weight::Semibold,
                        pal.accent_text,
                        1.1,
                    )));
                    ui.add_space(3.0);
                    ui.add(Label::new(ui::text(
                        install.title.clone(),
                        24.0,
                        Weight::Semibold,
                        pal.text,
                    )));
                });
                ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                    let close = ui::icon_button(ui, &pal, Icon::Close, true, "Close install prompt");
                    if ui::clicked(ui, &close) {
                        intents.push(Intent::CancelInstall);
                    }
                });
            });
            ui.add_space(15.0);
            ui.add(
                Label::new(ui::text(
                    install.description.clone(),
                    14.0,
                    Weight::Regular,
                    pal.text_muted,
                ))
                .wrap(),
            );
            ui.add_space(6.0);
            ui.add(
                Label::new(ui::text(
                    install.details.clone(),
                    13.0,
                    Weight::Regular,
                    pal.text_muted,
                ))
                .wrap(),
            );
            ui.add_space(16.0);

            egui::Frame::new()
                .fill(pal.bg)
                .stroke(Stroke::new(1.0, pal.line))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    for (index, row) in install.rows.iter().enumerate() {
                        if index > 0 {
                            ui.add_space(4.0);
                            ui::rule(ui, pal.line);
                            ui.add_space(4.0);
                        }
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            let (rect, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                            if let Some(texture) = &row.emblem {
                                let size = texture.size_vec2() * (30.0 / texture.size_vec2().x.max(1.0));
                                egui::Image::from_texture((texture.id(), size))
                                    .fit_to_exact_size(Vec2::splat(30.0))
                                    .corner_radius(7.0)
                                    .paint_at(ui, rect);
                            } else {
                                let painter = ui.painter();
                                painter.rect_filled(rect, CornerRadius::same(7), pal.surface_hover);
                                painter.text(
                                    rect.center(),
                                    Align2::CENTER_CENTER,
                                    row.name.chars().next().unwrap_or('?'),
                                    Weight::Semibold.font(13.0),
                                    pal.text,
                                );
                            }
                            ui.label(ui::text(row.name.clone(), 13.0, Weight::Semibold, pal.text));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(ui::text(
                                    row.plugins_label.clone(),
                                    11.5,
                                    Weight::Regular,
                                    pal.text_faint,
                                ));
                            });
                        });
                    }
                });

            ui.add_space(13.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                ui::paint_icon(ui.painter(), rect, Icon::Folder, pal.text_faint);
                ui.add(
                    Label::new(ui::text(
                        install.location.clone(),
                        12.0,
                        Weight::Regular,
                        pal.text_muted,
                    ))
                    .wrap(),
                );
            });
            ui.add_space(5.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                ui::paint_led(ui.painter(), rect.center(), pal.green, pal.green_halo, 2.5);
                ui.label(ui::text(
                    "Downloads are SHA-256 verified before anything is installed.",
                    12.0,
                    Weight::Regular,
                    pal.text_muted,
                ));
            });

            ui.add_space(20.0);
            ui::rule(ui, pal.line);
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.label(ui::text(
                    "Nothing downloads until you confirm.",
                    12.0,
                    Weight::Regular,
                    pal.text_faint,
                ));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let confirm = ui::button(
                        ui,
                        &pal,
                        &install.confirm_label,
                        Some(Icon::Download),
                        ButtonKind::Primary,
                        true,
                    );
                    if ui::clicked(ui, &confirm) {
                        intents.push(Intent::ConfirmInstall);
                    }
                    ui.add_space(7.0);
                    let cancel = ui::button(ui, &pal, "Cancel", None, ButtonKind::Ghost, true);
                    if ui::clicked(ui, &cancel) {
                        intents.push(Intent::CancelInstall);
                    }
                });
            });
        });
    if modal.should_close() {
        intents.push(Intent::CancelInstall);
    }
}

fn draw_daw_overlay(ctx: &egui::Context, daw: &DawOverlay, intents: &mut Vec<Intent>) {
    let pal = Palette::for_dark(ctx.theme() == egui::Theme::Dark);
    let modal = egui::Modal::new(egui::Id::unique("daw-confirm"))
        .frame(ui::modal_frame(&pal))
        .backdrop_color(ui::modal_backdrop(&pal))
        .show(ctx, |ui| {
            ui.set_max_width(380.0);
            ui.heading(&daw.title);
            ui.label(
                "Plugins that are loaded in a DAW can't be replaced, and the DAW won't see new \
                 plugins until it rescans. Close the DAW first if you can.",
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(&daw.confirm_label).clicked() {
                    intents.push(Intent::ConfirmWithDaw);
                }
                if ui.button("Cancel").clicked() {
                    intents.push(Intent::CancelWithDaw);
                }
            });
        });
    if modal.should_close() {
        intents.push(Intent::CancelWithDaw);
    }
}

fn draw_banners(ui: &mut Ui, banners: &[BannerView], intents: &mut Vec<Intent>) {
    for banner in banners {
        if banner.tone == BannerTone::Note {
            ui.label(egui::RichText::new(&banner.text).weak().small());
            continue;
        }
        let color = match banner.tone {
            BannerTone::Info => ui.visuals().hyperlink_color,
            BannerTone::Warning => ui.visuals().warn_fg_color,
            BannerTone::Error => ui.visuals().error_fg_color,
            BannerTone::Note => unreachable!(),
        };
        egui::Frame::new()
            .fill(color.gamma_multiply(0.18))
            .stroke(Stroke::new(1.0, color))
            .corner_radius(8.0)
            .inner_margin(8.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if let Some(close) = banner
                    .actions
                    .iter()
                    .find(|action| action.style == BannerActionStyle::Close)
                {
                    let pal = Palette::for_dark(ui.visuals().dark_mode);
                    let (_, clicked) = egui::containers::Sides::new()
                        .height(36.0)
                        .shrink_left()
                        .wrap()
                        .show(
                            ui,
                            |ui| {
                                ui.add(egui::Label::new(&banner.text).wrap());
                            },
                            |ui| ui::icon_button(ui, &pal, Icon::Close, true, &close.label).clicked(),
                        );
                    if clicked {
                        intents.push(close.intent.clone());
                    }
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(&banner.text);
                        for action in &banner.actions {
                            let clicked = match action.style {
                                BannerActionStyle::Button => ui
                                    .add_enabled(action.enabled, egui::Button::new(&action.label))
                                    .clicked(),
                                BannerActionStyle::Small => ui
                                    .add_enabled(action.enabled, egui::Button::new(&action.label).small())
                                    .clicked(),
                                BannerActionStyle::Link => ui.link(&action.label).clicked() && action.enabled,
                                BannerActionStyle::Close => false,
                            };
                            if clicked {
                                intents.push(action.intent.clone());
                            }
                        }
                    });
                }
            });
        ui.add_space(4.0);
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn human_size(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1.0 {
        format!("{mb:.1} MB")
    } else {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    }
}

/// The open install-folder drawer takes a quarter of the window, with a floor that keeps all
/// three folder rows readable at the minimum supported window height.
fn expanded_folders_height(window_height: f32) -> f32 {
    (window_height * 0.25).max(190.0)
}

#[cfg(test)]
mod tests {
    use super::expanded_folders_height;

    #[test]
    fn the_open_folder_drawer_is_sized_to_the_window() {
        assert_eq!(expanded_folders_height(860.0), 215.0);
        assert_eq!(expanded_folders_height(1040.0), 260.0);
        // At the minimum window height the floor keeps all three folder rows visible.
        assert_eq!(expanded_folders_height(680.0), 190.0);
    }
}
