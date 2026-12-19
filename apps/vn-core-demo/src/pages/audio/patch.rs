//! Patch navigation and exchange: the patch mark, catalogue, browser, folder grouping and
//! the Helm JSON / bank import-export entry points.

use egui::{RichText, Ui};

use crate::action::Action;
use crate::audio::{AudioUi, HelmIo, HelmIoKind, PatchBank, PatchEntry};
use crate::icons::{self, Icon};
use crate::theme;
use crate::widgets::{self, ButtonKind};

use super::*;

pub(crate) fn patch_initials(name: &str) -> String {
    let mut initials = String::new();
    for word in name.split_whitespace() {
        if let Some(character) = word.chars().next() {
            initials.extend(character.to_uppercase());
            if initials.chars().count() == 2 {
                break;
            }
        }
    }
    if initials.chars().count() < 2 {
        initials = name
            .chars()
            .filter(|character| character.is_alphanumeric())
            .take(2)
            .flat_map(char::to_uppercase)
            .collect();
    }
    if initials.is_empty() {
        "IN".to_owned()
    } else {
        initials
    }
}

pub(crate) fn patch_mark(ui: &mut Ui, initials: &str) {
    let palette = theme::palette(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(40.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, egui::CornerRadius::same(6), palette.surface_2);
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(6),
        egui::Stroke::new(1.0, palette.border_2),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        initials,
        egui::FontId::new(11.0, egui::FontFamily::Monospace),
        palette.text_2,
    );
}

/// A compact ghost button in the command bar's 7.5 px uppercase language.
pub(crate) fn deck_button(ui: &mut Ui, label: &str, width: f32) -> bool {
    let palette = theme::palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::new(width, 22.0), egui::Sense::click());
    let hovered = response.hovered();
    let foreground = if hovered { palette.accent_2 } else { palette.text_2 };
    let fill = if hovered {
        palette.accent_bg
    } else {
        egui::Color32::TRANSPARENT
    };
    let stroke = if hovered {
        palette.accent_border
    } else {
        palette.border_2
    };
    let galley = ui.painter().layout_no_wrap(
        label.to_uppercase(),
        egui::FontId::new(7.5, vn_ui::fonts::semibold()),
        foreground,
    );
    ui.painter().rect(
        rect,
        egui::CornerRadius::same(4),
        fill,
        egui::Stroke::new(1.0, stroke),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        egui::pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        foreground,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// A compact chevron button for the patch name row.
pub(crate) fn deck_arrow(ui: &mut Ui, icon: Icon, tooltip: &str, enabled: bool) -> egui::Response {
    let palette = theme::palette(ui.ctx());
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(20.0), sense);
    if ui.is_rect_visible(rect) {
        if enabled && (response.hovered() || response.is_pointer_button_down_on()) {
            ui.painter()
                .rect_filled(rect, egui::CornerRadius::same(4), palette.surface_2);
        }
        let colour = if !enabled {
            palette.text_4
        } else if response.hovered() {
            palette.text
        } else {
            palette.text_3
        };
        icons::draw(ui.painter(), rect.shrink(3.0), colour, icon);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tooltip));
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    response.on_hover_text(tooltip)
}

pub(crate) fn patch_meta(audio: &AudioUi) -> String {
    let count = if audio.patch_entries.is_empty() {
        audio.patch_names.len()
    } else {
        audio.patch_entries.len()
    };
    let Some(entry) = audio
        .patch_entries
        .iter()
        .find(|entry| entry.name.trim() == audio.patch_name.trim())
    else {
        return if count == 0 {
            "vn-core bank · no patches yet".to_owned()
        } else {
            format!("vn-core bank · {count} patches")
        };
    };
    let (source, noun, patch_count) = match (entry.factory, entry.user) {
        (true, false) => (
            "factory",
            "original patches",
            audio.patch_entries.iter().filter(|entry| entry.factory).count(),
        ),
        (true, true) => ("factory + user", "patches", count),
        (false, true) => (
            "user",
            "patches",
            audio.patch_entries.iter().filter(|entry| entry.user).count(),
        ),
        (false, false) => ("bank", "patches", count),
    };
    let folder = patch_folder(
        entry,
        if entry.user {
            PatchBank::User
        } else {
            PatchBank::Factory
        },
    );
    format!("vn-core {source} · {folder} · {patch_count} {noun}")
}

/// The patch viewer in the instrument bar: mark, name, bank meta and the patch actions.
pub(crate) fn synth_patch_block(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>, width: f32) {
    let palette = theme::palette(ui.ctx());
    let previous = patch_neighbor_name(&audio.patch_entries, &audio.patch_name, false);
    let next = patch_neighbor_name(&audio.patch_entries, &audio.patch_name, true);
    let meta = patch_meta(audio);
    let initials = patch_initials(&audio.patch_name);
    let action_width = 52.0;
    let mark_width = 40.0;
    let arrow_width = 20.0;
    let gap = 6.0;
    let copy_width = (width - action_width - mark_width - gap * 2.0).max(90.0);
    ui.allocate_ui_with_layout(
        egui::Vec2::new(width, INSTRUMENT_BLOCK_HEIGHT),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = gap;
            patch_mark(ui, &initials);
            ui.allocate_ui_with_layout(
                egui::Vec2::new(copy_width, INSTRUMENT_BLOCK_HEIGHT),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(copy_width);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    // The copy row holds a name and one meta line; these ten pixels centre it
                    // against the 60 px band so the name sits near the monitor's header.
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        if deck_arrow(ui, Icon::ChevronLeft, "Previous patch", previous.is_some()).clicked()
                            && let Some(name) = &previous
                        {
                            actions.push(Action::AudioPatchLoad { name: name.clone() });
                        }
                        let name_width = (copy_width - arrow_width * 2.0).max(48.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut audio.patch_name)
                                .frame(egui::Frame::NONE)
                                .hint_text("patch name")
                                .desired_width(name_width)
                                .font(egui::FontId::new(14.0, vn_ui::fonts::semibold())),
                        );
                        if deck_arrow(ui, Icon::ChevronRight, "Next patch", next.is_some()).clicked()
                            && let Some(name) = &next
                        {
                            actions.push(Action::AudioPatchLoad { name: name.clone() });
                        }
                    });
                    mono_caption(ui, &meta, palette.text_3);
                },
            );
            ui.allocate_ui_with_layout(
                egui::Vec2::new(action_width, 0.0),
                egui::Layout::top_down(egui::Align::Center),
                |ui| {
                    ui.set_width(action_width);
                    ui.spacing_mut().item_spacing.y = 4.0;
                    if deck_button(ui, "Browse", action_width) {
                        audio.patch_browser_open = true;
                    }
                    if deck_button(ui, "Save", action_width) {
                        actions.push(Action::AudioPatchSave {
                            name: audio.patch_name.clone(),
                        });
                    }
                },
            );
        },
    );
}

/// The patch before or after the current name in the browser's catalogue.
///
/// Arrows wrap at both ends; a name the catalogue does not hold (an edited or unsaved name)
/// lands on the first patch going forward and the last patch going back.
pub(crate) fn patch_neighbor_name(entries: &[PatchEntry], current: &str, forward: bool) -> Option<String> {
    if entries.is_empty() {
        return None;
    }
    let current_index = entries.iter().position(|entry| entry.name == current);
    let index = match (current_index, forward) {
        (Some(index), true) => (index + 1) % entries.len(),
        (Some(index), false) => (index + entries.len() - 1) % entries.len(),
        (None, true) => 0,
        (None, false) => entries.len() - 1,
    };
    entries.get(index).map(|entry| entry.name.clone())
}

pub(crate) const FACTORY_FOLDERS: &[&str] = &["Pads", "Leads", "Bass", "Keys", "Rhythmic"];

/// The Helm-like folder this factory patch belongs to, when it is one of the shipped names.
pub(crate) fn factory_patch_folder(name: &str) -> Option<&'static str> {
    match name {
        "Glass Horizon" | "Glass Choir" | "Tape String" | "PWM Drift" | "Formant Ghost" | "Deep Pad" => {
            Some("Pads")
        }
        "Neon Reed" | "Copper Flute" | "Shimmer Lead" | "Hard Sync" | "Soft Horn" | "Air Synth" => {
            Some("Leads")
        }
        "Rubber Bass" | "Submerge" | "Drop Bass" => Some("Bass"),
        "Bellwether" | "Pluck Circuit" | "Velocity Keys" | "Arcade Stairs" => Some("Keys"),
        "Stutter Machine" | "Random Walk" | "Sequencer Pulse" | "Night Arp" | "Metal Scrape" => {
            Some("Rhythmic")
        }
        _ => None,
    }
}

/// The catalogue the browser draws: the host's bank entries, or a name-only fallback for tests.
pub(crate) fn patch_catalogue(audio: &AudioUi) -> Vec<PatchEntry> {
    if !audio.patch_entries.is_empty() {
        let mut entries = audio.patch_entries.clone();
        entries.sort_by(|left, right| left.name.cmp(&right.name));
        return entries;
    }
    audio
        .patch_names
        .iter()
        .map(|name| PatchEntry {
            name: name.clone(),
            factory: true,
            user: true,
            folder: String::new(),
        })
        .collect()
}

pub(crate) fn patch_in_bank(entry: &PatchEntry, bank: PatchBank) -> bool {
    match bank {
        PatchBank::Factory => entry.factory,
        PatchBank::User => entry.user,
    }
}

pub(crate) fn patch_folder(entry: &PatchEntry, bank: PatchBank) -> &str {
    match bank {
        PatchBank::Factory => factory_patch_folder(&entry.name).unwrap_or("Other"),
        PatchBank::User => {
            if entry.folder.trim().is_empty() {
                "Saved"
            } else {
                entry.folder.as_str()
            }
        }
    }
}

pub(crate) fn bank_folders(catalogue: &[PatchEntry], bank: PatchBank) -> Vec<(String, usize)> {
    match bank {
        PatchBank::Factory => {
            let mut folders: Vec<(String, usize)> = FACTORY_FOLDERS
                .iter()
                .map(|folder| {
                    let count = catalogue
                        .iter()
                        .filter(|entry| entry.factory && factory_patch_folder(&entry.name) == Some(*folder))
                        .count();
                    ((*folder).to_owned(), count)
                })
                .filter(|(_, count)| *count > 0)
                .collect();
            let other = catalogue
                .iter()
                .filter(|entry| entry.factory && factory_patch_folder(&entry.name).is_none())
                .count();
            if other > 0 {
                folders.push(("Other".to_owned(), other));
            }
            folders
        }
        PatchBank::User => {
            let mut folders: Vec<(String, usize)> = Vec::new();
            for entry in catalogue.iter().filter(|entry| entry.user) {
                let folder = patch_folder(entry, bank).to_owned();
                if let Some((_, count)) = folders.iter_mut().find(|(name, _)| name == &folder) {
                    *count += 1;
                } else {
                    folders.push((folder, 1));
                }
            }
            folders.sort_by(|left, right| left.0.cmp(&right.0));
            folders
        }
    }
}

pub(crate) fn synth_patch_browser(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>) {
    if !audio.patch_browser_open {
        return;
    }
    let labels = vn_ui::labels::Labels::ENGLISH;
    let shown = vn_ui::modal::show_with(
        ui.ctx(),
        "audio-patch-browser",
        "Patch browser",
        vn_ui::modal::Size::window(),
        &labels,
        |ui| {
            ui.set_min_height((ui.ctx().content_rect().height() - 2.0 * vn_ui::modal::EDGE).max(300.0));
            let catalogue = patch_catalogue(audio);
            if catalogue.is_empty() {
                caption(ui, "No patches in the bank; name this one and press Save.");
                return;
            }
            let palette = theme::palette(ui.ctx());
            let width = ui.available_width();
            let init_width = 76.0;
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut audio.patch_search)
                        .hint_text("search patches")
                        .desired_width((width - init_width - 8.0).max(120.0)),
                );
                // Init is the default patch rather than a bank entry, so its reset lives with
                // the patch-level actions in the browser instead of taking a third row in the
                // command bar's patch block.
                if widgets::button(ui, "Init patch").clicked() {
                    audio.patch_notice = Some(match audio.load_init_patch() {
                        Ok(()) => "Loaded Init.".to_owned(),
                        Err(error) => error,
                    });
                    audio.patch_browser_open = false;
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                micro_label(ui, "Helm exchange", palette.text_4);
                if widgets::button(ui, "Import .helm").clicked() {
                    open_helm_io(audio, HelmIoKind::ImportPatch);
                }
                if widgets::button(ui, "Export .helm").clicked() {
                    open_helm_io(audio, HelmIoKind::ExportPatch);
                }
                if widgets::button(ui, "Import .helmbank").clicked() {
                    open_helm_io(audio, HelmIoKind::ImportBank);
                }
                if widgets::button(ui, "Export .helmbank").clicked() {
                    open_helm_io(audio, HelmIoKind::ExportBank);
                }
            });
            ui.add_space(4.0);
            let needle = audio.patch_search.trim().to_lowercase();
            ui.columns(4, |columns| {
                // 1. Banks.
                columns[0].set_width(columns[0].available_width());
                micro_label(&mut columns[0], "Banks", palette.text_4);
                for bank in [PatchBank::Factory, PatchBank::User] {
                    let count = catalogue
                        .iter()
                        .filter(|entry| patch_in_bank(entry, bank))
                        .count();
                    let selected = audio.patch_bank == bank;
                    if widgets::chip(&mut columns[0], selected, &format!("{} ({count})", bank.label()))
                        .clicked()
                        && audio.patch_bank != bank
                    {
                        audio.patch_bank = bank;
                        audio.patch_folders.clear();
                    }
                }

                // 2. Folders in the selected bank; any number may be selected.
                columns[1].set_width(columns[1].available_width());
                micro_label(&mut columns[1], "Folders", palette.text_4);
                if widgets::chip(&mut columns[1], audio.patch_folders.is_empty(), "All").clicked() {
                    audio.patch_folders.clear();
                }
                for (folder, count) in bank_folders(&catalogue, audio.patch_bank) {
                    let selected = audio.patch_folders.iter().any(|name| name == &folder);
                    if widgets::chip(&mut columns[1], selected, &format!("{folder} ({count})")).clicked() {
                        if let Some(position) = audio.patch_folders.iter().position(|name| name == &folder) {
                            audio.patch_folders.remove(position);
                        } else {
                            audio.patch_folders.push(folder);
                        }
                    }
                }

                // 3. Patches matching the bank, folders and search.
                columns[2].set_width(columns[2].available_width());
                micro_label(&mut columns[2], "Patches", palette.text_4);
                let matches: Vec<&PatchEntry> = catalogue
                    .iter()
                    .filter(|entry| patch_in_bank(entry, audio.patch_bank))
                    .filter(|entry| {
                        audio.patch_folders.is_empty()
                            || audio
                                .patch_folders
                                .iter()
                                .any(|folder| folder.as_str() == patch_folder(entry, audio.patch_bank))
                    })
                    .filter(|entry| needle.is_empty() || entry.name.to_lowercase().contains(&needle))
                    .collect();
                if matches.is_empty() {
                    caption(&mut columns[2], "No patches match that search.");
                }
                egui::ScrollArea::vertical()
                    .id_salt("patch-browser-list")
                    .max_height((columns[2].available_height() - 10.0).max(120.0))
                    .show(&mut columns[2], |ui| {
                        for entry in matches {
                            let selected = audio.patch_name.trim() == entry.name;
                            ui.horizontal_wrapped(|ui| {
                                if widgets::chip(ui, selected, &entry.name).clicked() {
                                    actions.push(Action::AudioPatchLoad {
                                        name: entry.name.clone(),
                                    });
                                }
                                if widgets::button_with(ui, ButtonKind::Ghost, None, "Delete", true).clicked()
                                {
                                    actions.push(Action::AudioPatchDelete {
                                        name: entry.name.clone(),
                                    });
                                }
                            });
                        }
                    });

                // 4. Info for the currently loaded patch.
                columns[3].set_width(columns[3].available_width());
                micro_label(&mut columns[3], "Patch info", palette.text_4);
                if let Some(entry) = catalogue
                    .iter()
                    .find(|entry| entry.name.trim() == audio.patch_name.trim())
                {
                    caption(&mut columns[3], &entry.name);
                    caption(
                        &mut columns[3],
                        match (entry.factory, entry.user) {
                            (true, true) => "Factory + user copy",
                            (true, false) => "Factory bank (read-only)",
                            (false, true) => "User bank",
                            (false, false) => "Unlisted",
                        },
                    );
                    caption(
                        &mut columns[3],
                        &format!("Folder: {}", patch_folder(entry, audio.patch_bank)),
                    );
                    let field_width = (columns[3].available_width() - 8.0).max(90.0);
                    columns[3].label(RichText::new("Save folder").size(9.0).color(palette.text_3));
                    columns[3].add(
                        egui::TextEdit::singleline(&mut audio.patch_folder)
                            .hint_text("Saved")
                            .desired_width(field_width)
                            .font(egui::FontId::proportional(11.0)),
                    );
                    columns[3].label(RichText::new("Author").size(9.0).color(palette.text_3));
                    columns[3].add(
                        egui::TextEdit::singleline(&mut audio.patch_author)
                            .hint_text("not stored")
                            .desired_width(field_width)
                            .font(egui::FontId::proportional(11.0)),
                    );
                    columns[3].label(RichText::new("License").size(9.0).color(palette.text_3));
                    columns[3].add(
                        egui::TextEdit::singleline(&mut audio.patch_license)
                            .hint_text("not stored")
                            .desired_width(field_width)
                            .font(egui::FontId::proportional(11.0)),
                    );
                } else {
                    caption(
                        &mut columns[3],
                        "Load or save a patch to see its bank and folder.",
                    );
                }
            });
        },
    );
    if shown.closed {
        audio.patch_browser_open = false;
    }
}

pub(crate) fn helm_safe_stem(name: &str) -> String {
    let mut stem = String::new();
    for character in name.trim().chars() {
        if character.is_alphanumeric() || matches!(character, ' ' | '-' | '_') {
            stem.push(character);
        } else {
            stem.push('_');
        }
    }
    let stem = stem.trim();
    if stem.is_empty() {
        "patch".to_owned()
    } else {
        stem.to_owned()
    }
}

pub(crate) fn helm_default_path(audio: &AudioUi, kind: HelmIoKind) -> String {
    let file = match kind {
        HelmIoKind::ImportPatch => "patch.helm".to_owned(),
        HelmIoKind::ExportPatch => format!("{}.helm", helm_safe_stem(&audio.patch_name)),
        HelmIoKind::ImportBank | HelmIoKind::ExportBank => "user.helmbank".to_owned(),
    };
    let dir = audio.helm_io_dir.trim();
    if dir.is_empty() {
        file
    } else {
        std::path::Path::new(dir).join(file).display().to_string()
    }
}

/// The WAV destination beside the Helm exchange files: downloads, or the data folder.
pub(crate) fn wav_export_path(audio: &AudioUi, stem: &str) -> String {
    let file = format!("{stem}.wav");
    let dir = audio.helm_io_dir.trim();
    if dir.is_empty() {
        file
    } else {
        std::path::Path::new(dir).join(file).display().to_string()
    }
}

pub(crate) fn open_helm_io(audio: &mut AudioUi, kind: HelmIoKind) {
    let path = helm_default_path(audio, kind);
    audio.helm_io = Some(HelmIo { kind, path });
    audio.patch_browser_open = false;
}

pub(crate) fn synth_helm_io(ui: &mut Ui, audio: &mut AudioUi, actions: &mut Vec<Action>) {
    let Some(io) = audio.helm_io.clone() else {
        return;
    };
    let (title, description, action_label) = match io.kind {
        HelmIoKind::ImportPatch => (
            "Import Helm patch",
            "Load a .helm document into the Synth controls. Save the patch to keep it in the user bank.",
            "Import",
        ),
        HelmIoKind::ExportPatch => (
            "Export Helm patch",
            "Write the current Synth patch as a .helm document.",
            "Export",
        ),
        HelmIoKind::ImportBank => (
            "Import Helm bank",
            "Merge every .helm document in a .helmbank ZIP into the user bank, preserving its folder paths.",
            "Import",
        ),
        HelmIoKind::ExportBank => (
            "Export Helm bank",
            "Write the user bank as a .helmbank ZIP, preserving its folder hierarchy.",
            "Export",
        ),
    };
    let labels = vn_ui::labels::Labels::ENGLISH;
    let mut path = io.path.clone();
    let mut submit = false;
    let mut cancel = false;
    let mut error: Option<&'static str> = None;
    let shown = vn_ui::modal::show_with(
        ui.ctx(),
        "audio-helm-io",
        title,
        vn_ui::modal::Size::fixed(560.0, 210.0),
        &labels,
        |ui| {
            caption(ui, description);
            ui.add_space(4.0);
            ui.add(
                egui::TextEdit::singleline(&mut path)
                    .hint_text("file path")
                    .desired_width(ui.available_width())
                    .font(egui::FontId::proportional(12.0)),
            );
            caption(ui, "Relative paths resolve under your home folder.");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, action_label).clicked() {
                    if path.trim().is_empty() {
                        error = Some("Enter a file path.");
                    } else {
                        submit = true;
                    }
                }
                if widgets::button(ui, "Cancel").clicked() {
                    cancel = true;
                }
            });
            if let Some(message) = error {
                caption(ui, message);
            }
        },
    );
    if let Some(state) = audio.helm_io.as_mut() {
        state.path = path.clone();
    }
    if shown.closed || cancel {
        audio.helm_io = None;
        return;
    }
    if submit {
        let path = path.trim().to_owned();
        actions.push(match io.kind {
            HelmIoKind::ImportPatch => Action::AudioHelmPatchImport { path },
            HelmIoKind::ExportPatch => Action::AudioHelmPatchExport { path },
            HelmIoKind::ImportBank => Action::AudioHelmBankImport { path },
            HelmIoKind::ExportBank => Action::AudioHelmBankExport { path },
        });
        audio.helm_io = None;
    }
}
