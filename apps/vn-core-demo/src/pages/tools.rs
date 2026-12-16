//! Bibliografia, Rede, Sistema and Tarefas.

use std::path::Path;
#[cfg(feature = "net")]
use vn_net::connectivity::Verdict;

use egui::{RichText, Ui};

use crate::domain::state::{
    AiStatus, BibLibrary, BibLibraryKind, BibState, GitReport, JobOutcome, Load, SysFacts,
};
use vn_core::bytes::{format_bytes, percent};

use crate::action::Action;
use crate::theme;
use crate::widgets::{self, Column, Kpi, Tone};
use crate::window::Window;
use crate::world::World;

/// Zotero and the bibliography.
///
/// The `.bib` is read as it is: a machine with no Zotero still has a bibliography, and the
/// note says which of the two was found. The scan under it looks for the managers themselves,
/// because a person who installed Zotero a year ago may not remember where the `.bib` went.
pub fn bibliography(window: &mut Window, ui: &mut Ui, world: &World) -> Vec<Action> {
    let mut actions = Vec::new();
    match &world.bib {
        BibState::Unknown => {
            widgets::caption(ui, "Reading the .bib…");
        }
        BibState::NoLibrary(reason) => {
            widgets::accented_card(ui, Tone::Warn, |ui| {
                ui.label(
                    RichText::new("Could not find the .bib")
                        .size(theme::BODY)
                        .strong(),
                );
                widgets::caption(ui, "Also did not find the Zotero library on this machine.");
                ui.add_space(4.0);
                widgets::caption(ui, reason);
                ui.add_space(8.0);
                if widgets::button(ui, "Try again").clicked() {
                    actions.push(Action::BibStatus);
                }
            });
        }
        BibState::Ready(report) => {
            let palette = theme::palette(ui.ctx());
            let count = match report.entries {
                0 => "no entries".to_owned(),
                1 => "1 entry".to_owned(),
                total => format!("{total} entries"),
            };
            ui.horizontal(|ui| {
                widgets::micro_label(ui, "Bibliography", palette.text_4);
                ui.add_space(4.0);
                ui.label(
                    RichText::new(&count)
                        .size(theme::BODY)
                        .strong()
                        .color(palette.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if report.has_library {
                        widgets::pill(ui, "Zotero present", Tone::Ok);
                    } else {
                        widgets::pill(ui, ".bib only", Tone::Warn);
                    }
                });
            });
            ui.add_space(12.0);
            widgets::card(ui, |ui| {
                widgets::micro_label(ui, "File", palette.text_4);
                widgets::path(ui, report.path.as_deref().unwrap_or("—"));
                ui.add_space(4.0);
                widgets::caption(ui, &report.note);
                ui.add_space(10.0);
                if widgets::button_with(
                    ui,
                    widgets::ButtonKind::Secondary,
                    Some(crate::icons::Icon::Refresh),
                    "Update",
                    true,
                )
                .clicked()
                {
                    actions.push(Action::BibStatus);
                }
            });
            ui.add_space(14.0);
            if report.citations.is_empty() {
                widgets::empty(
                    ui,
                    "No entries to show",
                    "No .bib with references was read. The card above says where I looked.",
                );
            } else {
                let columns = [
                    Column::new("Key"),
                    Column::new("Title"),
                    Column::new("Authors").optional(),
                    Column::at("Year", 56.0).right(),
                ];
                widgets::table(
                    ui,
                    &columns,
                    &report.citations,
                    |_| false,
                    |cells, entry| {
                        cells.mono(&entry.key);
                        if entry.title.is_empty() {
                            cells.muted("—");
                        } else {
                            cells.text(&entry.title);
                        }
                        if entry.authors.is_empty() {
                            cells.muted("—");
                        } else {
                            cells.text(&entry.authors);
                        }
                        if entry.year.is_empty() {
                            cells.muted("—");
                        } else {
                            cells.total(&entry.year);
                        }
                    },
                );
            }
            ui.add_space(12.0);
            let text_id = egui::Id::unique(("bibliography", "source-open"));
            let mut show_text = ui
                .ctx()
                .data_mut(|data| *data.get_temp_mut_or_default::<bool>(text_id));
            if widgets::chip(ui, show_text, "view source").clicked() {
                show_text = !show_text;
            }
            ui.ctx().data_mut(|data| {
                *data.get_temp_mut_or_default::<bool>(text_id) = show_text;
            });
            if show_text {
                ui.add_space(10.0);
                widgets::card(ui, |ui| {
                    if report.source.is_empty() {
                        widgets::caption(ui, "There is no .bib text to show.");
                    } else {
                        const MAX_LINES: usize = 200;
                        let lines: Vec<&str> = report.source.lines().collect();
                        let shown = lines.len().min(MAX_LINES);
                        egui::ScrollArea::vertical()
                            .max_height(320.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(lines[..shown].join("\n"))
                                            .size(theme::MONO)
                                            .monospace()
                                            .color(palette.text_2),
                                    )
                                    .wrap()
                                    .selectable(true),
                                );
                            });
                        if lines.len() > shown {
                            ui.add_space(6.0);
                            widgets::caption(
                                ui,
                                &format!(
                                    "Showing the first {shown} lines of {}. The rest stays in the .bib.",
                                    lines.len()
                                ),
                            );
                        }
                    }
                });
            }
            ui.add_space(12.0);
            widgets::footnote(
                ui,
                "The .bib is read as it is on disk. This window does not write it or export from Zotero yet: a reference removed from Zotero stays in the file until someone deletes it by hand.",
            );
        }
    }
    ui.add_space(20.0);
    scan_section(window, ui, world, &mut actions);
    actions
}

/// The managers on the machine: one scan, a filter, and a way to use a `.bib`.
fn scan_section(window: &mut Window, ui: &mut Ui, world: &World, actions: &mut Vec<Action>) {
    let palette = theme::palette(ui.ctx());
    let count = match &world.bib_libraries {
        Load::Ready(list) => Some(list.len()),
        _ => None,
    };
    let hint = count.map(|count| format!("{count} found"));
    widgets::section(
        ui,
        "Libraries on this computer",
        hint.as_deref(),
        Some(
            "Searches Zotero, Mendeley and EndNote in the folders where they store libraries, and .bib and .ris files in Documents and on the Desktop. Opens no database.",
        ),
    );
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            if widgets::button_with(
                ui,
                widgets::ButtonKind::Secondary,
                Some(crate::icons::Icon::Search),
                "Search for libraries",
                true,
            )
            .clicked()
            {
                actions.push(Action::BibScan);
            }
            if matches!(world.bib_libraries, Load::Loading) {
                ui.spinner();
                widgets::caption(ui, "Searching…");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if count.is_some() {
                    widgets::search_field(ui, &mut window.bib_filter, "filter by manager or path", 260.0);
                }
            });
        });
        ui.add_space(10.0);
        match &world.bib_libraries {
            Load::Unknown => {
                widgets::caption(
                    ui,
                    "Not searched yet. The button above scans the managers' folders, Documents and the Desktop.",
                );
            }
            Load::Loading => {
                widgets::caption(ui, "Reading the folders…");
            }
            Load::Failed(reason) => {
                widgets::caption(ui, reason);
            }
            Load::Ready(list) => {
                let filter = window.bib_filter.trim().to_lowercase();
                let visible: Vec<&BibLibrary> = list
                    .iter()
                    .filter(|library| {
                        filter.is_empty()
                            || library.manager.label().to_lowercase().contains(&filter)
                            || library.path.to_lowercase().contains(&filter)
                    })
                    .collect();
                if list.is_empty() {
                    widgets::caption(
                        ui,
                        "No library found. If you have Zotero, open it once and search again.",
                    );
                } else if visible.is_empty() {
                    widgets::caption(ui, "No library matches the filter.");
                } else {
                    let columns = [
                        Column::at("Manager", 96.0),
                        Column::at("File", 230.0),
                        Column::at("Type", 100.0),
                        Column::at("Entries", 76.0).right(),
                        Column::at("", 132.0),
                    ];
                    widgets::table(
                        ui,
                        &columns,
                        &visible,
                        |_| false,
                        |cells, library| {
                            cells.strong(library.manager.label());
                            cells.custom(|ui| {
                                let name = Path::new(&library.path)
                                    .file_name()
                                    .and_then(|name| name.to_str())
                                    .unwrap_or(&library.path);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(name)
                                            .size(theme::MONO)
                                            .monospace()
                                            .color(palette.text_2),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&library.path);
                            });
                            cells.muted(library.kind.label());
                            match library.entries {
                                Some(entries) => cells.total(&entries.to_string()),
                                None => cells.muted("—"),
                            }
                            cells.custom(|ui| {
                                ui.horizontal(|ui| {
                                    if library.kind == BibLibraryKind::Bib
                                        && widgets::button(ui, "use").clicked()
                                    {
                                        actions.push(Action::BibUse(library.path.clone()));
                                    }
                                    if let Some(parent) = Path::new(&library.path).parent()
                                        && widgets::button(ui, "folder").clicked()
                                    {
                                        actions.push(Action::RevealPath(parent.display().to_string()));
                                    }
                                });
                            });
                        },
                    );
                }
            }
        }
    });
}
/// The local network.
///
/// Two questions: is this machine on the internet, and what answers on this network. Both
/// are answered in the process — no script, no shell and no external scanner.
#[cfg(feature = "net")]
pub fn network(window: &mut Window, ui: &mut Ui, world: &World) -> Vec<Action> {
    let mut actions = Vec::new();
    let palette = theme::palette(ui.ctx());

    widgets::section(ui, "Internet", None, None);
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            if world.net.checking {
                ui.spinner();
                widgets::caption(ui, "Checking the connection…");
            } else if widgets::button(ui, "Check the internet").clicked() {
                actions.push(Action::NetCheck);
            }
            if let Some(report) = &world.net.internet {
                let (label, tone) = verdict_pill(report.verdict());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    widgets::pill(ui, label, tone);
                });
            }
        });
        match &world.net.internet {
            Some(report) => {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    widgets::caption(ui, verdict_sentence(report.verdict()));
                    if report.elapsed_ms > 0 {
                        widgets::caption(ui, &format!("· checked in {} ms", report.elapsed_ms));
                    }
                });
                ui.add_space(8.0);

                widgets::micro_label(ui, "Reach", palette.text_4);
                probe_rows(ui, report);
                ui.add_space(8.0);

                fact(ui, "Names", &dns_summary(report));
                if let Some(answer) = &report.dns {
                    ui.add(
                        egui::Label::new(
                            RichText::new(answer.addresses.join("  ·  "))
                                .size(theme::MONO)
                                .monospace()
                                .color(palette.text_2),
                        )
                        .wrap(),
                    );
                }
                ui.add_space(8.0);

                fact(
                    ui,
                    "Adapters",
                    &format!("{} with an address", report.connected_adapters()),
                );
                adapter_table(ui, report);
                ui.add_space(8.0);

                fact(ui, "Traffic", &traffic_summary(report));
                fact(ui, "Packets", &packet_summary(report));
                ui.add_space(8.0);
                if widgets::chip(ui, false, "copy report").clicked() {
                    actions.push(Action::CopyText(report_text(report)));
                }
            }
            None => {
                ui.add_space(4.0);
                widgets::caption(
                    ui,
                    "Connects to 1.1.1.1 and 8.8.8.8 to see whether there is internet and whether names resolve. Sends no data and uses no script.",
                );
            }
        }
    });

    ui.add_space(16.0);
    widgets::section(ui, "Local network", None, None);
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            if world.net.running {
                ui.spinner();
                widgets::caption(ui, "Scanning…");
                if widgets::button(ui, "Stop").clicked() {
                    actions.push(Action::NetCancel);
                }
            } else {
                if widgets::primary_button(ui, "Scan the network").clicked() {
                    actions.push(Action::NetScan(String::new()));
                }
                if widgets::button(ui, "This computer · all ports").clicked() {
                    actions.push(Action::NetScan("127.0.0.1".to_owned()));
                }
            }
        });
        ui.add_space(6.0);
        widgets::caption(
            ui,
            "One click scans the common ports of the whole local network in seconds. This computer scans all 65535 ports of this machine.",
        );
    });

    ui.add_space(10.0);
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            widgets::micro_label(ui, "Another target", palette.text_4);
            ui.add(
                egui::TextEdit::singleline(&mut window.net_target)
                    .hint_text("IP, CIDR or host")
                    .desired_width(260.0)
                    .margin(egui::Margin::symmetric(9, 5)),
            );
            let target = window.net_target.trim().to_owned();
            let enabled = !target.is_empty() && !world.net.running;
            if widgets::button_enabled(ui, "65535 ports", enabled).clicked() {
                actions.push(Action::NetScan(target));
            }
        });
    });

    ui.add_space(14.0);
    if world.net.lines.is_empty() {
        widgets::empty(
            ui,
            "No results yet",
            "Choose one of the buttons above. Hosts that answer appear here with their open ports, and the scan lines are under view output.",
        );
        return actions;
    }

    let hosts = &world.net.hosts;
    if hosts.is_empty() {
        widgets::caption(ui, "No open ports yet.");
    } else {
        widgets::section(ui, "Open ports", Some(&format!("{} host(s)", hosts.len())), None);
        for host in hosts {
            host_card(ui, host);
            ui.add_space(10.0);
        }
        widgets::footnote(
            ui,
            "A port that accepted the connection is open. The name beside it is the service that usually listens on it, not a fingerprint: the window sends no request to confirm it, and an unnamed port can be anything.",
        );
    }

    if widgets::chip(ui, window.net_raw, "view output").clicked() {
        window.net_raw = !window.net_raw;
    }
    if window.net_raw {
        ui.add_space(6.0);
        widgets::card(ui, |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(world.net.lines.join("\n"))
                        .size(theme::MONO)
                        .monospace()
                        .color(palette.text_2),
                )
                .wrap()
                .selectable(true),
            );
        });
    }
    actions
}

/// One host that answered, its ports, and what conventionally listens on each.
///
/// A subnet sweep answers with a handful of ports per host, so one card per host reads
/// better than one wide row: the address, the count, and a line per port with the name and
/// the sentence that says what it usually is. A full scan of this machine can answer with
/// dozens, which is why the list scrolls inside the card instead of growing the page.
#[cfg(feature = "net")]
fn host_card(ui: &mut Ui, host: &vn_net::scan::Found) {
    let palette = theme::palette(ui.ctx());
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(host.host.to_string())
                    .size(theme::FIGURE_ROW)
                    .strong()
                    .monospace()
                    .color(palette.text),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let named = host
                    .ports
                    .iter()
                    .filter(|port| vn_net::service(**port).is_some())
                    .count();
                widgets::caption(ui, &format!("{} port(s) · {} named", host.ports.len(), named));
            });
        });
        ui.add_space(8.0);
        let columns = [
            Column::at("Port", 64.0),
            Column::at("Service", 132.0),
            Column::new("What usually answers"),
        ];
        let rows: Vec<PortRow> = host
            .ports
            .iter()
            .map(|port| match vn_net::service(*port) {
                Some(service) => PortRow {
                    port: *port,
                    name: service.name,
                    note: description(service.name),
                },
                None => PortRow {
                    port: *port,
                    name: "unknown",
                    note: "no conventional name; it can be anything that listens.",
                },
            })
            .collect();
        if rows.len() > 16 {
            egui::ScrollArea::vertical()
                .id_salt(("vn-net-ports", host.host))
                .max_height(240.0)
                .auto_shrink([false, true])
                .show(ui, |ui| port_table(ui, &columns, &rows));
        } else {
            port_table(ui, &columns, &rows);
        }
    });
}

/// One port of a scan, as the catalogue knows it.
struct PortRow {
    port: u16,
    name: &'static str,
    note: &'static str,
}

/// What usually answers on that port, in the page's language.
///
/// The catalogue's own note is English because it is a crate's API, and the window's copy is
/// Portuguese. The mapping is by the conventional name, not by the port number, so the two
/// tables cannot disagree about which service a row is about.
#[cfg(feature = "net")]
fn description(name: &str) -> &'static str {
    match name {
        "ftp" => "Unencrypted file transfer. Rare on an up-to-date machine today.",
        "ssh" => "Encrypted remote access. It is the service you expect if you opened it yourself.",
        "telnet" => "Unencrypted terminal. Only makes sense on old equipment.",
        "smtp" => "Mail submission. An open server can be used for relaying.",
        "domain" => "DNS: the local network's resolver. An open resolver can be poisoned.",
        "http" => "Web without TLS. On a router, printer or NAS it is the admin page.",
        "pop3" => "Incoming mail, unencrypted.",
        "sunrpc" => "Sun RPC; NFS and NIS announce themselves through it.",
        "msrpc" => "Microsoft RPC; Windows uses it to manage the system.",
        "netbios-ssn" => "NetBIOS, Windows' old file sharing.",
        "imap" => "Incoming mail, unencrypted.",
        "snmp" => "Device management. Old versions send a community in clear text.",
        "ldap" => "Directory, unencrypted.",
        "https" => "Web with TLS.",
        "microsoft-ds" => "SMB, Windows' file sharing. A 445 open outside the home deserves a question.",
        "submission" => "Mail submission, usually with authentication.",
        "ldaps" => "Directory with TLS.",
        "imaps" => "Incoming mail with TLS.",
        "pop3s" => "Incoming mail with TLS.",
        "ms-sql-s" => "SQL Server. It should not be open to the whole network.",
        "pptp" => "Old VPN, with known flaws.",
        "mqtt" => "Sensor messages. Without TLS, everything passes in clear text.",
        "nfs" => "Network file system. Exposed, it is a way in.",
        "mdns" => "Local network service discovery.",
        "development" => "Development server. Check whether you still need it.",
        "mysql" | "postgresql" | "mongodb" => "Database. It should not be open to the whole network.",
        "ms-wbt-server" => "Windows remote desktop.",
        "redis" => "In-memory cache, no authentication by default.",
        "memcache" => "In-memory cache, no authentication.",
        "kibana" | "elasticsearch" => "Search and log visualisation, often without authentication.",
        "vnc" => "Remote desktop without encryption.",
        "php-fpm" => "PHP processor; it can execute code if exposed.",
        "metrics" => "Service metrics, often without authentication.",
        "http-alt" => "Alternative web, usually without TLS.",
        "https-alt" => "Web with TLS on an alternative port.",
        "ollama" => "Local Ollama model. It should listen only on loopback.",
        _ => "A TCP service; the name is the conventional one for this port.",
    }
}

/// The port table of one card.
#[cfg(feature = "net")]
fn port_table(ui: &mut Ui, columns: &[Column], rows: &[PortRow]) {
    widgets::table(
        ui,
        columns,
        rows,
        |_| false,
        |cells, row| {
            cells.mono(&row.port.to_string());
            cells.strong(row.name);
            cells.muted(row.note);
        },
    );
}

/// The verdict as one sentence. The wording is the window's: the suite names the bucket and
/// leaves the language to the page.
#[cfg(feature = "net")]
fn verdict_sentence(verdict: vn_net::connectivity::Verdict) -> &'static str {
    match verdict {
        Verdict::Online => "Connected to the internet.",
        Verdict::DnsOnly => "Names resolve, but nothing answers: firewall or routing.",
        Verdict::ReachOnly => "The network answers, but names do not resolve: DNS.",
        Verdict::Offline => "No internet connection.",
    }
}

/// The pill the connectivity verdict reads as.
#[cfg(feature = "net")]
fn verdict_pill(verdict: vn_net::connectivity::Verdict) -> (&'static str, Tone) {
    match verdict {
        Verdict::Online => ("connected", Tone::Ok),
        Verdict::DnsOnly => ("names only", Tone::Warn),
        Verdict::ReachOnly => ("no names", Tone::Warn),
        Verdict::Offline => ("no connection", Tone::Danger),
    }
}

/// One labelled fact under the verdict, wrapping rather than overflowing.
fn fact(ui: &mut Ui, label: &str, value: &str) {
    let palette = theme::palette(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(label)
                .size(theme::BODY_SMALL)
                .strong()
                .color(palette.text_3),
        );
        ui.label(RichText::new(value).size(theme::BODY_SMALL).color(palette.text_2));
    });
}

/// One row per probe: what answered, what did not, and how long each one took.
#[cfg(feature = "net")]
fn probe_rows(ui: &mut Ui, report: &vn_net::connectivity::Connectivity) {
    if report.probes.is_empty() {
        widgets::caption(ui, "no probes");
        return;
    }
    let palette = theme::palette(ui.ctx());
    for probe in &report.probes {
        ui.horizontal_wrapped(|ui| {
            let (label, tone) = if probe.ok {
                ("answered", Tone::Ok)
            } else {
                ("no answer", Tone::Slate)
            };
            widgets::pill(ui, label, tone);
            ui.label(
                RichText::new(&probe.target)
                    .size(theme::MONO)
                    .monospace()
                    .color(palette.text_2),
            );
            widgets::caption(ui, &format!("{} ms", probe.milliseconds));
        });
    }
}

/// Every interface the machine holds, with what it carries and how much went through it.
#[cfg(feature = "net")]
fn adapter_table(ui: &mut Ui, report: &vn_net::connectivity::Connectivity) {
    if report.adapters.is_empty() {
        widgets::caption(ui, "No adapter with an address or traffic.");
        return;
    }
    let columns = [
        Column::new("Adapter"),
        Column::new("Addresses").optional(),
        Column::at("State", 76.0),
        Column::at("MTU", 56.0).right(),
        Column::at("Received", 92.0).right(),
        Column::at("Sent", 92.0).right(),
    ];
    widgets::table(
        ui,
        &columns,
        &report.adapters,
        |_| false,
        |cells, adapter| {
            cells.strong(&adapter.name);
            if adapter.addresses.is_empty() {
                cells.muted("—");
            } else {
                cells.mono(&adapter.addresses.join(", "));
            }
            if adapter.up {
                cells.pill("connected", Tone::Ok);
            } else {
                cells.pill("stopped", Tone::Slate);
            }
            cells.total(&adapter.mtu.to_string());
            cells.total(&format_bytes(adapter.received));
            cells.total(&format_bytes(adapter.transmitted));
        },
    );
}

#[cfg(feature = "net")]
fn adapters_summary(report: &vn_net::connectivity::Connectivity) -> String {
    let up: Vec<String> = report
        .adapters
        .iter()
        .filter_map(|adapter| {
            adapter
                .primary()
                .map(|address| format!("{} · {address}", adapter.name))
        })
        .collect();
    if up.is_empty() {
        "none with an address".to_owned()
    } else {
        up.join("  ·  ")
    }
}

#[cfg(feature = "net")]
fn reach_summary(report: &vn_net::connectivity::Connectivity) -> String {
    match report.probes.iter().find(|probe| probe.ok) {
        Some(probe) => format!("{} answered in {} ms", probe.target, probe.milliseconds),
        None => "nothing answered on 1.1.1.1:443, 8.8.8.8:53 or 1.1.1.1:53".to_owned(),
    }
}

#[cfg(feature = "net")]
fn dns_summary(report: &vn_net::connectivity::Connectivity) -> String {
    match &report.dns {
        Some(answer) => format!(
            "{} → {} address(es) in {} ms",
            answer.host,
            answer.addresses.len(),
            answer.milliseconds
        ),
        None => "no name resolved".to_owned(),
    }
}

#[cfg(feature = "net")]
fn traffic_summary(report: &vn_net::connectivity::Connectivity) -> String {
    format!(
        "{} received · {} sent since launch",
        format_bytes(report.received),
        format_bytes(report.transmitted)
    )
}

#[cfg(feature = "net")]
fn packet_summary(report: &vn_net::connectivity::Connectivity) -> String {
    format!(
        "{} received · {} sent · {} error(s) since launch",
        report.packets_received, report.packets_transmitted, report.errors
    )
}

/// The same answer as one block of text, for the clipboard.
///
/// A person reporting a network problem should not have to retype six numbers from a
/// table, and a copied report carries the addresses the window actually saw.
#[cfg(feature = "net")]
fn report_text(report: &vn_net::connectivity::Connectivity) -> String {
    let mut lines = vec![
        format!("vn-personal · {}", verdict_sentence(report.verdict())),
        format!("Reach: {}", reach_summary(report)),
    ];
    for probe in &report.probes {
        lines.push(format!(
            "  {} · {} ms · {}",
            probe.target,
            probe.milliseconds,
            if probe.ok { "answered" } else { "no answer" }
        ));
    }
    lines.push(format!("Names: {}", dns_summary(report)));
    if let Some(answer) = &report.dns {
        for address in &answer.addresses {
            lines.push(format!("  {address}"));
        }
    }
    lines.push(format!("Adapters: {}", adapters_summary(report)));
    for adapter in &report.adapters {
        lines.push(format!(
            "  {} · {} · {} · {} MTU · ↓ {} · ↑ {} · {}",
            adapter.name,
            adapter.addresses.join(", "),
            if adapter.up { "connected" } else { "stopped" },
            adapter.mtu,
            format_bytes(adapter.received),
            format_bytes(adapter.transmitted),
            adapter.mac
        ));
    }
    lines.push(format!("Traffic: {}", traffic_summary(report)));
    lines.push(format!("Packets: {}", packet_summary(report)));
    lines.push(format!("Check: {} ms", report.elapsed_ms));
    lines.join("\n")
}

/// The machine and its git repositories.
pub fn system(window: &mut Window, ui: &mut Ui, world: &World) -> Vec<Action> {
    let mut actions = Vec::new();
    match &world.system {
        Load::Unknown | Load::Loading => {
            widgets::caption(ui, "Reading the machine…");
        }
        Load::Failed(reason) => {
            widgets::accented_card(ui, Tone::Danger, |ui| {
                ui.label(
                    RichText::new("Could not read the machine")
                        .size(theme::BODY)
                        .strong(),
                );
                widgets::caption(ui, reason);
            });
        }
        Load::Ready(facts) => facts_block(ui, facts),
    }
    ui.add_space(18.0);
    let root = match &world.git {
        Load::Ready(report) => Some(report.root.as_str()),
        _ => None,
    };
    widgets::section(
        ui,
        "Git repositories",
        root,
        Some("The state of each repository in the chosen folder, and a `git pull --ff-only` when you ask."),
    );
    widgets::card(ui, |ui| {
        widgets::micro_label(ui, "Repositories folder", theme::palette(ui.ctx()).text_4);
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut window.git_root)
                    .hint_text(world.settings.git.label())
                    .desired_width(360.0)
                    .margin(egui::Margin::symmetric(9, 5)),
            );
            let wanted = window.git_root.trim().to_owned();
            let saved = world.settings.git.root.trim().to_owned();
            if widgets::button_enabled(ui, "Use this folder", wanted != saved).clicked() {
                actions.push(Action::SetGitRoot(wanted));
            }
            if widgets::button(ui, "Default").clicked() {
                window.git_root.clear();
                actions.push(Action::SetGitRoot(String::new()));
            }
        });
        widgets::caption(
            ui,
            "Each subfolder with .git/ is a repository. Empty means ~/dev; a leading ~ is your user folder.",
        );
    });
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if widgets::primary_button(ui, "Update status").clicked() {
            actions.push(Action::GitStatus);
        }
        if widgets::button(ui, "Sync all").clicked() {
            actions.push(Action::GitSync);
        }
    });
    ui.add_space(10.0);
    match &world.git {
        Load::Unknown | Load::Loading => widgets::caption(ui, "Reading the repositories…"),
        Load::Failed(reason) => {
            widgets::accented_card(ui, Tone::Warn, |ui| {
                widgets::caption(ui, reason);
            });
        }
        Load::Ready(report) => git_table(ui, report),
    }

    ui.add_space(18.0);
    widgets::section(
        ui,
        "GitHub backup",
        None,
        Some(
            "Clones or updates every public repository of an account or organisation. Saves to <Desktop>/git-backup-<…>; needs git and internet.",
        ),
    );
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut window.github_owners)
                    .hint_text("account or organisation, separated by spaces")
                    .desired_width(340.0)
                    .margin(egui::Margin::symmetric(9, 5)),
            );
            let enabled = !window.github_owners.trim().is_empty() && !world.busy();
            if widgets::primary_button_enabled(ui, "Download repositories", enabled).clicked() {
                actions.push(Action::GithubSync(window.github_owners.trim().to_owned()));
            }
        });
    });
    actions
}

fn facts_block(ui: &mut Ui, facts: &SysFacts) {
    widgets::kpi_tiles(
        ui,
        &[
            Kpi {
                label: "Machine",
                value: facts.host.as_str(),
                text: true,
                support: Some(facts.os.as_str()),
                foot: Some(&format!("kernel {}", facts.kernel)),
            },
            Kpi {
                label: "Processors",
                value: &facts.cpu_cores.to_string(),
                text: false,
                support: Some("logical cores"),
                foot: None,
            },
            Kpi {
                label: "Memory",
                value: &format_bytes(facts.ram_used),
                text: false,
                support: Some(&format!(
                    "of {} · {}%",
                    format_bytes(facts.ram_total),
                    percent(facts.ram_used, facts.ram_total)
                )),
                foot: None,
            },
            Kpi {
                label: "Disk",
                value: &format_bytes(facts.disk_available),
                text: false,
                support: Some(&format!(
                    "free of {} · {}% used",
                    format_bytes(facts.disk_total),
                    percent(
                        facts.disk_total.saturating_sub(facts.disk_available),
                        facts.disk_total
                    )
                )),
                foot: None,
            },
        ],
        4,
    );
}

fn git_table(ui: &mut Ui, report: &GitReport) {
    if report.repos.is_empty() {
        widgets::empty(
            ui,
            "No repositories found",
            &format!("Looked in {}. A repository is a folder with .git/.", report.root),
        );
        return;
    }
    let columns = [
        Column::new("Repository"),
        Column::at("Branch", 180.0).optional(),
        Column::at("Changes", 100.0).right(),
        Column::at("State", 100.0),
    ];
    widgets::table(
        ui,
        &columns,
        &report.repos,
        |_| false,
        |cells, repo| {
            cells.strong(
                Path::new(&repo.path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(&repo.path),
            );
            cells.mono(&repo.branch);
            cells.total(&repo.changes.to_string());
            if let Some(problem) = &repo.problem {
                let _ = problem;
                cells.pill("error", Tone::Danger);
            } else if repo.changes == 0 {
                cells.pill("clean", Tone::Ok);
            } else {
                cells.pill("unsaved", Tone::Warn);
            }
        },
    );
}

/// The native checks and launches. There is no script and no shell here.
///
/// A task shows what its last run found, right under the row — the dependency table, the
/// peripherals or the Ollama state — instead of leaving the answer in the activity log.
pub fn tasks(_window: &mut Window, ui: &mut Ui, world: &World) -> Vec<Action> {
    let mut actions = Vec::new();
    let windows = cfg!(windows);
    let shown: Vec<&crate::domain::tasks::Task> = crate::domain::tasks::TASKS
        .iter()
        .filter(|task| task.hosts_allows(windows))
        .collect();
    widgets::footnote(
        ui,
        "Everything runs inside the window. There are no scripts, shell files or arbitrary paths: each line is a Rust module.",
    );
    ui.add_space(10.0);
    let mut groups: Vec<&'static str> = Vec::new();
    for task in &shown {
        if !groups.contains(&task.group) {
            groups.push(task.group);
        }
    }
    for group in groups {
        widgets::section(ui, group, None, None);
        for task in shown.iter().filter(|task| task.group == group) {
            widgets::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(task.label)
                                .size(theme::BODY)
                                .strong()
                                .color(theme::palette(ui.ctx()).text),
                        );
                        widgets::caption(ui, task.native.description());
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::primary_button(ui, "Run").clicked() {
                            actions.push(Action::RunNative(task.native));
                        }
                        if let Some((text, tone)) = native_status(task.native, world) {
                            widgets::pill(ui, &text, tone);
                        }
                    });
                });
                native_result(ui, task.native, world);
            });
            ui.add_space(6.0);
        }
        ui.add_space(8.0);
    }
    ui.add_space(18.0);
    jobs_section(ui, world, &mut actions);
    actions
}

/// The job board: what is running, what finished, and the one control a running job needs.
fn jobs_section(ui: &mut Ui, world: &World, actions: &mut Vec<Action>) {
    let running = world.running_jobs();
    let hint = format!("{running} running");
    widgets::section(
        ui,
        "Jobs",
        Some(&hint),
        Some("Each job runs on its own thread. Cancel asks it to stop at the next step."),
    );
    if world.jobs.is_empty() {
        widgets::caption(ui, "Nothing running and nothing finished in this session.");
        return;
    }
    ui.horizontal(|ui| {
        if widgets::button_with(
            ui,
            widgets::ButtonKind::Ghost,
            Some(crate::icons::Icon::Trash),
            "clear finished",
            true,
        )
        .clicked()
        {
            actions.push(Action::ClearFinished);
        }
        widgets::caption(ui, "Finished rows leave the list; the record stays in the log.");
    });
    ui.add_space(8.0);
    let columns = [
        Column::new("Job"),
        Column::at("State", 110.0),
        Column::new("Progress").optional(),
        Column::at("", 100.0),
    ];
    widgets::table(
        ui,
        &columns,
        &world.jobs,
        |_| false,
        |cells, job| {
            cells.strong(&job.label);
            match &job.outcome {
                None => cells.pill("running", Tone::Accent),
                Some(outcome) if outcome.is_failure() => cells.pill("falhou", Tone::Danger),
                Some(JobOutcome::Cancelled) => cells.pill("cancelled", Tone::Slate),
                Some(_) => cells.pill("done", Tone::Ok),
            }
            match &job.progress {
                Some(progress) => {
                    let percent = progress
                        .fraction
                        .map(|fraction| format!(" · {:.0}%", fraction * 100.0))
                        .unwrap_or_default();
                    cells.text(&format!("{}{percent}", progress.label));
                }
                None => cells.muted("—"),
            }
            cells.custom(|ui| {
                if job.is_running() && widgets::button(ui, "cancel").clicked() {
                    actions.push(Action::CancelJob(job.id));
                }
            });
        },
    );
}

/// The state a native launch is already in, before it is run.
fn native_status(native: crate::domain::tasks::NativeTask, world: &World) -> Option<(String, Tone)> {
    use crate::domain::tasks::NativeTask;
    match native {
        NativeTask::OllamaCheck => match &world.ai.status {
            AiStatus::Ready { models, .. } => {
                Some((format!("connected · {} model(s)", models.len()), Tone::Ok))
            }
            AiStatus::Off { .. } => Some(("disconnected".to_owned(), Tone::Danger)),
            AiStatus::Unknown => Some(("not checked".to_owned(), Tone::Slate)),
        },
        NativeTask::Dependencies | NativeTask::Peripherals => None,
    }
}

/// What a check found, drawn inside its own row.
fn native_result(ui: &mut Ui, native: crate::domain::tasks::NativeTask, world: &World) {
    use crate::domain::tasks::NativeTask;
    match native {
        NativeTask::Dependencies => {
            let Some(found) = &world.dependencies else {
                return;
            };
            ui.add_space(8.0);
            let columns = [
                Column::new("Program"),
                Column::new("Version").optional(),
                Column::at("State", 100.0),
            ];
            widgets::table(
                ui,
                &columns,
                found,
                |_| false,
                |cells, dependency| {
                    cells.strong(dependency.program);
                    cells.muted(&dependency.version);
                    cells.custom(|ui| {
                        if dependency.present {
                            widgets::pill(ui, "ok", Tone::Ok);
                        } else if dependency.required {
                            widgets::pill(ui, "missing", Tone::Danger);
                        } else {
                            widgets::pill(ui, "optional", Tone::Slate);
                        }
                    });
                },
            );
        }
        NativeTask::Peripherals => {
            // The device table is part of the machine module; a build without it still
            // runs the check, it simply has nothing to list.
            #[cfg(feature = "sys")]
            {
                let Some(devices) = &world.peripherals else {
                    return;
                };
                ui.add_space(8.0);
                if devices.is_empty() {
                    widgets::caption(ui, "No peripheral connected.");
                    return;
                }
                for (kind, names) in vn_sys::devices::grouped(devices) {
                    fact(ui, kind.label(), &names.join(" · "));
                }
            }
        }
        NativeTask::OllamaCheck => {}
    }
}

trait TaskHosts {
    fn hosts_allows(&self, windows: bool) -> bool;
}

impl TaskHosts for crate::domain::tasks::Task {
    fn hosts_allows(&self, windows: bool) -> bool {
        match self.hosts {
            crate::domain::tasks::Hosts::Any => true,
            crate::domain::tasks::Hosts::Windows => windows,
            crate::domain::tasks::Hosts::Unix => !windows,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vn_net::connectivity::{Adapter, Connectivity, DnsAnswer, Probe, Verdict};

    fn report() -> Connectivity {
        Connectivity {
            adapters: vec![Adapter {
                name: "Ethernet".to_owned(),
                addresses: vec!["192.168.1.92".to_owned(), "fe80::c0de".to_owned()],
                up: true,
                mtu: 1500,
                mac: "aa:bb:cc:dd:ee:ff".to_owned(),
                received: 1_000_000,
                transmitted: 200_000,
            }],
            dns: Some(DnsAnswer {
                host: "www.microsoft.com".to_owned(),
                addresses: vec!["20.76.201.171".to_owned(), "20.76.201.172".to_owned()],
                milliseconds: 12,
            }),
            probes: vec![
                Probe {
                    target: "1.1.1.1:443".to_owned(),
                    ok: true,
                    milliseconds: 18,
                },
                Probe {
                    target: "8.8.8.8:53".to_owned(),
                    ok: false,
                    milliseconds: 1500,
                },
            ],
            received: 1_500_000,
            transmitted: 300_000,
            packets_received: 12_000,
            packets_transmitted: 8_000,
            errors: 0,
            elapsed_ms: 250,
        }
    }

    #[test]
    fn the_facts_name_what_answered_and_what_did_not() {
        let report = report();
        assert_eq!(adapters_summary(&report), "Ethernet · 192.168.1.92");
        assert_eq!(reach_summary(&report), "1.1.1.1:443 answered in 18 ms");
        assert_eq!(dns_summary(&report), "www.microsoft.com → 2 address(es) in 12 ms");
        assert!(traffic_summary(&report).contains("received"));
        assert!(traffic_summary(&report).contains("sent since launch"));
        assert!(packet_summary(&report).contains("12000 received"));
    }

    #[test]
    fn the_copied_report_holds_every_number_the_page_shows() {
        let text = report_text(&report());
        assert!(text.contains("Connected to the internet."));
        assert!(text.contains("1.1.1.1:443 · 18 ms · answered"));
        assert!(text.contains("8.8.8.8:53 · 1500 ms · no answer"));
        assert!(text.contains("20.76.201.171"));
        assert!(text.contains("Ethernet"));
        assert!(text.contains("1500 MTU"));
        assert!(text.contains("aa:bb:cc:dd:ee:ff"));
        assert!(text.contains("Check: 250 ms"));
    }

    #[test]
    fn a_silent_network_says_so_instead_of_showing_zero() {
        let report = Connectivity::default();
        assert_eq!(adapters_summary(&report), "none with an address");
        assert!(reach_summary(&report).contains("nothing answered"));
        assert_eq!(dns_summary(&report), "no name resolved");
    }

    #[test]
    fn every_verdict_has_a_pill_with_a_meaning() {
        assert_eq!(verdict_pill(Verdict::Online), ("connected", Tone::Ok));
        assert_eq!(verdict_pill(Verdict::DnsOnly), ("names only", Tone::Warn));
        assert_eq!(verdict_pill(Verdict::ReachOnly), ("no names", Tone::Warn));
        assert_eq!(verdict_pill(Verdict::Offline), ("no connection", Tone::Danger));
    }

    #[test]
    fn the_native_rows_show_the_state_they_are_already_in() {
        use crate::domain::tasks::NativeTask;
        let mut world = World::default();
        assert!(native_status(NativeTask::Dependencies, &world).is_none());

        world.ai.status = AiStatus::Ready {
            host: "http://127.0.0.1:11434".to_owned(),
            models: Vec::new(),
        };
        assert_eq!(
            native_status(NativeTask::OllamaCheck, &world),
            Some(("connected · 0 model(s)".to_owned(), Tone::Ok))
        );
        world.ai.status = AiStatus::Off {
            reason: "off".to_owned(),
        };
        assert_eq!(
            native_status(NativeTask::OllamaCheck, &world),
            Some(("disconnected".to_owned(), Tone::Danger))
        );
    }
}
