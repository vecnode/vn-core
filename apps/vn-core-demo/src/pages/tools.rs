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
            widgets::caption(ui, "A ler o .bib…");
        }
        BibState::NoLibrary(reason) => {
            widgets::accented_card(ui, Tone::Warn, |ui| {
                ui.label(RichText::new("Não encontrei o .bib").size(theme::BODY).strong());
                widgets::caption(ui, "Também não encontrei a biblioteca do Zotero nesta máquina.");
                ui.add_space(4.0);
                widgets::caption(ui, reason);
                ui.add_space(8.0);
                if widgets::button(ui, "Tentar outra vez").clicked() {
                    actions.push(Action::BibStatus);
                }
            });
        }
        BibState::Ready(report) => {
            let palette = theme::palette(ui.ctx());
            let count = match report.entries {
                0 => "nenhuma entrada".to_owned(),
                1 => "1 entrada".to_owned(),
                total => format!("{total} entradas"),
            };
            ui.horizontal(|ui| {
                widgets::micro_label(ui, "Bibliografia", palette.text_4);
                ui.add_space(4.0);
                ui.label(
                    RichText::new(&count)
                        .size(theme::BODY)
                        .strong()
                        .color(palette.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if report.has_library {
                        widgets::pill(ui, "Zotero presente", Tone::Ok);
                    } else {
                        widgets::pill(ui, "só o .bib", Tone::Warn);
                    }
                });
            });
            ui.add_space(12.0);
            widgets::card(ui, |ui| {
                widgets::micro_label(ui, "Ficheiro", palette.text_4);
                widgets::path(ui, report.path.as_deref().unwrap_or("—"));
                ui.add_space(4.0);
                widgets::caption(ui, &report.note);
                ui.add_space(10.0);
                if widgets::button_with(
                    ui,
                    widgets::ButtonKind::Secondary,
                    Some(crate::icons::Icon::Refresh),
                    "Atualizar",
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
                    "Sem entradas para mostrar",
                    "Não li um .bib com referências. O cartão acima diz onde procurei.",
                );
            } else {
                let columns = [
                    Column::new("Chave"),
                    Column::new("Título"),
                    Column::new("Autores").optional(),
                    Column::at("Ano", 56.0).right(),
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
            if widgets::chip(ui, show_text, "ver texto").clicked() {
                show_text = !show_text;
            }
            ui.ctx().data_mut(|data| {
                *data.get_temp_mut_or_default::<bool>(text_id) = show_text;
            });
            if show_text {
                ui.add_space(10.0);
                widgets::card(ui, |ui| {
                    if report.source.is_empty() {
                        widgets::caption(ui, "Não há texto do .bib para mostrar.");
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
                                    "Mostro as primeiras {shown} linhas de {}. O resto fica no .bib.",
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
                "O .bib é lido tal como está no disco. Esta janela ainda não o escreve nem \
                 exporta do Zotero: uma referência que saia do Zotero continua no ficheiro até \
                 alguém a apagar à mão.",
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
    let hint = count.map(|count| format!("{count} encontrada(s)"));
    widgets::section(
        ui,
        "Bibliotecas no computador",
        hint.as_deref(),
        Some(
            "Procura o Zotero, o Mendeley e o EndNote nas pastas em que guardam as bibliotecas, \
             e os .bib e .ris em Documentos e no Desktop. Não abre nenhuma base de dados.",
        ),
    );
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            if widgets::button_with(
                ui,
                widgets::ButtonKind::Secondary,
                Some(crate::icons::Icon::Search),
                "Procurar bibliotecas",
                true,
            )
            .clicked()
            {
                actions.push(Action::BibScan);
            }
            if matches!(world.bib_libraries, Load::Loading) {
                ui.spinner();
                widgets::caption(ui, "A procurar…");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if count.is_some() {
                    widgets::search_field(ui, &mut window.bib_filter, "filtrar por gestor ou caminho", 260.0);
                }
            });
        });
        ui.add_space(10.0);
        match &world.bib_libraries {
            Load::Unknown => {
                widgets::caption(
                    ui,
                    "Ainda não procurei. O botão acima varre as pastas dos gestores, Documentos \
                     e o Desktop.",
                );
            }
            Load::Loading => {
                widgets::caption(ui, "A ler as pastas…");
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
                        "Não encontrei nenhuma biblioteca. Se tiveres o Zotero, abre-o uma vez e \
                         volta a procurar.",
                    );
                } else if visible.is_empty() {
                    widgets::caption(ui, "Nenhuma biblioteca corresponde ao filtro.");
                } else {
                    let columns = [
                        Column::at("Gestor", 96.0),
                        Column::at("Ficheiro", 230.0),
                        Column::at("Tipo", 100.0),
                        Column::at("Entradas", 76.0).right(),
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
                                        && widgets::button(ui, "usar").clicked()
                                    {
                                        actions.push(Action::BibUse(library.path.clone()));
                                    }
                                    if let Some(parent) = Path::new(&library.path).parent()
                                        && widgets::button(ui, "pasta").clicked()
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
                widgets::caption(ui, "A verificar a ligação…");
            } else if widgets::button(ui, "Verificar a internet").clicked() {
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
                        widgets::caption(ui, &format!("· verificado em {} ms", report.elapsed_ms));
                    }
                });
                ui.add_space(8.0);

                widgets::micro_label(ui, "Alcance", palette.text_4);
                probe_rows(ui, report);
                ui.add_space(8.0);

                fact(ui, "Nomes", &dns_summary(report));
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
                    "Adaptadores",
                    &format!("{} com endereço", report.connected_adapters()),
                );
                adapter_table(ui, report);
                ui.add_space(8.0);

                fact(ui, "Tráfego", &traffic_summary(report));
                fact(ui, "Pacotes", &packet_summary(report));
                ui.add_space(8.0);
                if widgets::chip(ui, false, "copiar relatório").clicked() {
                    actions.push(Action::CopyText(report_text(report)));
                }
            }
            None => {
                ui.add_space(4.0);
                widgets::caption(
                    ui,
                    "Liga-se a 1.1.1.1 e a 8.8.8.8 para ver se há internet e se os nomes \
                     resolvem. Não envia dados nem usa um script.",
                );
            }
        }
    });

    ui.add_space(16.0);
    widgets::section(ui, "Rede local", None, None);
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            if world.net.running {
                ui.spinner();
                widgets::caption(ui, "A varrer…");
                if widgets::button(ui, "Parar").clicked() {
                    actions.push(Action::NetCancel);
                }
            } else {
                if widgets::primary_button(ui, "Digitalizar a rede").clicked() {
                    actions.push(Action::NetScan(String::new()));
                }
                if widgets::button(ui, "Este computador · todas as portas").clicked() {
                    actions.push(Action::NetScan("127.0.0.1".to_owned()));
                }
            }
        });
        ui.add_space(6.0);
        widgets::caption(
            ui,
            "Um clique varre os portos comuns de toda a rede local em segundos. «Este \
             computador» varre as 65535 portas da própria máquina.",
        );
    });

    ui.add_space(10.0);
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            widgets::micro_label(ui, "Outro alvo", palette.text_4);
            ui.add(
                egui::TextEdit::singleline(&mut window.net_target)
                    .hint_text("IP, CIDR ou host")
                    .desired_width(260.0)
                    .margin(egui::Margin::symmetric(9, 5)),
            );
            let target = window.net_target.trim().to_owned();
            let enabled = !target.is_empty() && !world.net.running;
            if widgets::button_enabled(ui, "65535 portas", enabled).clicked() {
                actions.push(Action::NetScan(target));
            }
        });
    });

    ui.add_space(14.0);
    if world.net.lines.is_empty() {
        widgets::empty(
            ui,
            "Ainda não há resultados",
            "Escolhe um dos botões acima. Os hosts que responderem aparecem aqui com as \
             portas abertas, e as linhas do varrimento ficam em «ver saída».",
        );
        return actions;
    }

    let hosts = &world.net.hosts;
    if hosts.is_empty() {
        widgets::caption(ui, "Ainda não há portas abertas.");
    } else {
        widgets::section(
            ui,
            "Portas abertas",
            Some(&format!("{} host(s)", hosts.len())),
            None,
        );
        for host in hosts {
            host_card(ui, host);
            ui.add_space(10.0);
        }
        widgets::footnote(
            ui,
            "Uma porta que aceitou a ligação está aberta. O nome ao lado é o serviço que \
             costuma ouvi-la, não uma impressão digital: a janela não envia um pedido para o \
             confirmar, e uma porta sem nome pode ser qualquer coisa.",
        );
    }

    if widgets::chip(ui, window.net_raw, "ver saída").clicked() {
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
                widgets::caption(ui, &format!("{} porta(s) · {} com nome", host.ports.len(), named));
            });
        });
        ui.add_space(8.0);
        let columns = [
            Column::at("Porta", 64.0),
            Column::at("Serviço", 132.0),
            Column::new("O que costuma responder"),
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
                    name: "desconhecido",
                    note: "sem nome convencional; pode ser qualquer coisa que escute.",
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
        "ftp" => "Transferência de ficheiros sem cifra. Hoje é raro num equipamento atualizado.",
        "ssh" => "Acesso remoto cifrado. É o serviço que esperas, se foste tu que o abriste.",
        "telnet" => "Terminal sem cifra. Só faz sentido em equipamento antigo.",
        "smtp" => "Envio de correio. Um servidor aberto pode ser usado para relaying.",
        "domain" => "DNS: o resolver da rede local. Um resolver aberto pode ser envenenado.",
        "http" => "Web sem TLS. Num router, impressora ou NAS é a página de administração.",
        "pop3" => "Correio recebido, sem cifra.",
        "sunrpc" => "RPC de Sun; é por aqui que se anunciam NFS e NIS.",
        "msrpc" => "RPC da Microsoft; o Windows usa-o para gerir o sistema.",
        "netbios-ssn" => "NetBIOS, a partilha de ficheiros antiga do Windows.",
        "imap" => "Correio recebido, sem cifra.",
        "snmp" => "Gestão de equipamento. As versões antigas levam uma community em claro.",
        "ldap" => "Directório, sem cifra.",
        "https" => "Web com TLS.",
        "microsoft-ds" => {
            "SMB, a partilha de ficheiros do Windows. Um 445 aberto fora de casa merece uma pergunta."
        }
        "submission" => "Submissão de correio, normalmente com autenticação.",
        "ldaps" => "Directório com TLS.",
        "imaps" => "Correio recebido com TLS.",
        "pop3s" => "Correio recebido com TLS.",
        "ms-sql-s" => "SQL Server. Não devia estar aberto à rede inteira.",
        "pptp" => "VPN antiga, com falhas conhecidas.",
        "mqtt" => "Mensagens de sensores. Sem TLS, tudo passa em claro.",
        "nfs" => "Sistema de ficheiros em rede. Exposto, é uma porta de entrada.",
        "mdns" => "Descoberta de serviços na rede local.",
        "development" => "Servidor de desenvolvimento. Confirma se ainda precisas dele.",
        "mysql" | "postgresql" | "mongodb" => "Base de dados. Não devia estar aberta à rede inteira.",
        "ms-wbt-server" => "Ambiente de trabalho remoto do Windows.",
        "redis" => "Cache em memória, sem autenticação por omissão.",
        "memcache" => "Cache em memória, sem autenticação.",
        "kibana" | "elasticsearch" => "Pesquisa e visualização de registos, muitas vezes sem autenticação.",
        "vnc" => "Ambiente de trabalho remoto sem cifra.",
        "php-fpm" => "Processador PHP; pode executar código se estiver exposto.",
        "metrics" => "Métricas de um serviço, muitas vezes sem autenticação.",
        "http-alt" => "Web alternativa, normalmente sem TLS.",
        "https-alt" => "Web com TLS numa porta alternativa.",
        "ollama" => "Modelo local do Ollama. Só devia ouvir em loopback.",
        _ => "Um serviço TCP; o nome é o convencional para esta porta.",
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
        Verdict::Online => "Ligado à internet.",
        Verdict::DnsOnly => "Os nomes resolvem, mas nada responde: firewall ou encaminhamento.",
        Verdict::ReachOnly => "A rede responde, mas os nomes não resolvem: DNS.",
        Verdict::Offline => "Sem ligação à internet.",
    }
}

/// The pill the connectivity verdict reads as.
#[cfg(feature = "net")]
fn verdict_pill(verdict: vn_net::connectivity::Verdict) -> (&'static str, Tone) {
    match verdict {
        Verdict::Online => ("ligado", Tone::Ok),
        Verdict::DnsOnly => ("só nomes", Tone::Warn),
        Verdict::ReachOnly => ("sem nomes", Tone::Warn),
        Verdict::Offline => ("sem ligação", Tone::Danger),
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
        widgets::caption(ui, "não houve sondas");
        return;
    }
    let palette = theme::palette(ui.ctx());
    for probe in &report.probes {
        ui.horizontal_wrapped(|ui| {
            let (label, tone) = if probe.ok {
                ("respondeu", Tone::Ok)
            } else {
                ("sem resposta", Tone::Slate)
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
        widgets::caption(ui, "Nenhum adaptador com endereço nem tráfego.");
        return;
    }
    let columns = [
        Column::new("Adaptador"),
        Column::new("Endereços").optional(),
        Column::at("Estado", 76.0),
        Column::at("MTU", 56.0).right(),
        Column::at("Recebido", 92.0).right(),
        Column::at("Enviado", 92.0).right(),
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
                cells.pill("ligado", Tone::Ok);
            } else {
                cells.pill("parado", Tone::Slate);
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
        "nenhum com endereço".to_owned()
    } else {
        up.join("  ·  ")
    }
}

#[cfg(feature = "net")]
fn reach_summary(report: &vn_net::connectivity::Connectivity) -> String {
    match report.probes.iter().find(|probe| probe.ok) {
        Some(probe) => format!("{} respondeu em {} ms", probe.target, probe.milliseconds),
        None => "nada respondeu em 1.1.1.1:443, 8.8.8.8:53 ou 1.1.1.1:53".to_owned(),
    }
}

#[cfg(feature = "net")]
fn dns_summary(report: &vn_net::connectivity::Connectivity) -> String {
    match &report.dns {
        Some(answer) => format!(
            "{} → {} endereço(s) em {} ms",
            answer.host,
            answer.addresses.len(),
            answer.milliseconds
        ),
        None => "nenhum nome resolveu".to_owned(),
    }
}

#[cfg(feature = "net")]
fn traffic_summary(report: &vn_net::connectivity::Connectivity) -> String {
    format!(
        "{} recebidos · {} enviados desde o arranque",
        format_bytes(report.received),
        format_bytes(report.transmitted)
    )
}

#[cfg(feature = "net")]
fn packet_summary(report: &vn_net::connectivity::Connectivity) -> String {
    format!(
        "{} recebidos · {} enviados · {} erro(s) desde o arranque",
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
        format!("Alcance: {}", reach_summary(report)),
    ];
    for probe in &report.probes {
        lines.push(format!(
            "  {} · {} ms · {}",
            probe.target,
            probe.milliseconds,
            if probe.ok { "respondeu" } else { "sem resposta" }
        ));
    }
    lines.push(format!("Nomes: {}", dns_summary(report)));
    if let Some(answer) = &report.dns {
        for address in &answer.addresses {
            lines.push(format!("  {address}"));
        }
    }
    lines.push(format!("Adaptadores: {}", adapters_summary(report)));
    for adapter in &report.adapters {
        lines.push(format!(
            "  {} · {} · {} · {} MTU · ↓ {} · ↑ {} · {}",
            adapter.name,
            adapter.addresses.join(", "),
            if adapter.up { "ligado" } else { "parado" },
            adapter.mtu,
            format_bytes(adapter.received),
            format_bytes(adapter.transmitted),
            adapter.mac
        ));
    }
    lines.push(format!("Tráfego: {}", traffic_summary(report)));
    lines.push(format!("Pacotes: {}", packet_summary(report)));
    lines.push(format!("Verificação: {} ms", report.elapsed_ms));
    lines.join("\n")
}

/// The machine and its git repositories.
pub fn system(window: &mut Window, ui: &mut Ui, world: &World) -> Vec<Action> {
    let mut actions = Vec::new();
    match &world.system {
        Load::Unknown | Load::Loading => {
            widgets::caption(ui, "A ler a máquina…");
        }
        Load::Failed(reason) => {
            widgets::accented_card(ui, Tone::Danger, |ui| {
                ui.label(
                    RichText::new("Não consegui ler a máquina")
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
        "Repositórios git",
        root,
        Some(
            "O estado de cada repositório na pasta escolhida, e um `git pull --ff-only` \
             quando pedires.",
        ),
    );
    widgets::card(ui, |ui| {
        widgets::micro_label(ui, "Pasta dos repositórios", theme::palette(ui.ctx()).text_4);
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut window.git_root)
                    .hint_text(world.settings.git.label())
                    .desired_width(360.0)
                    .margin(egui::Margin::symmetric(9, 5)),
            );
            let wanted = window.git_root.trim().to_owned();
            let saved = world.settings.git.root.trim().to_owned();
            if widgets::button_enabled(ui, "Usar esta pasta", wanted != saved).clicked() {
                actions.push(Action::SetGitRoot(wanted));
            }
            if widgets::button(ui, "Predefinido").clicked() {
                window.git_root.clear();
                actions.push(Action::SetGitRoot(String::new()));
            }
        });
        widgets::caption(
            ui,
            "Cada subpasta com .git/ é um repositório. Vazio significa ~/dev; um ~ no início \
             é a tua pasta de utilizador.",
        );
    });
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if widgets::primary_button(ui, "Atualizar estado").clicked() {
            actions.push(Action::GitStatus);
        }
        if widgets::button(ui, "Sincronizar todos").clicked() {
            actions.push(Action::GitSync);
        }
    });
    ui.add_space(10.0);
    match &world.git {
        Load::Unknown | Load::Loading => widgets::caption(ui, "A ler os repositórios…"),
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
        "Backup do GitHub",
        None,
        Some(
            "Clona ou actualiza todos os repositórios públicos de uma conta ou organização. \
             Guarda em <Ambiente de Trabalho>/git-backup-<…>; precisa de git e de internet.",
        ),
    );
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut window.github_owners)
                    .hint_text("conta ou organização, separadas por espaços")
                    .desired_width(340.0)
                    .margin(egui::Margin::symmetric(9, 5)),
            );
            let enabled = !window.github_owners.trim().is_empty() && !world.busy();
            if widgets::primary_button_enabled(ui, "Descarregar repositórios", enabled).clicked() {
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
                label: "Máquina",
                value: facts.host.as_str(),
                text: true,
                support: Some(facts.os.as_str()),
                foot: Some(&format!("kernel {}", facts.kernel)),
            },
            Kpi {
                label: "Processadores",
                value: &facts.cpu_cores.to_string(),
                text: false,
                support: Some("núcleos lógicos"),
                foot: None,
            },
            Kpi {
                label: "Memória",
                value: &format_bytes(facts.ram_used),
                text: false,
                support: Some(&format!(
                    "de {} · {}%",
                    format_bytes(facts.ram_total),
                    percent(facts.ram_used, facts.ram_total)
                )),
                foot: None,
            },
            Kpi {
                label: "Disco",
                value: &format_bytes(facts.disk_available),
                text: false,
                support: Some(&format!(
                    "livres de {} · {}% usado",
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
            "Nenhum repositório encontrado",
            &format!(
                "Procurei em {}. Um repositório é uma pasta com .git/.",
                report.root
            ),
        );
        return;
    }
    let columns = [
        Column::new("Repositório"),
        Column::at("Ramo", 180.0).optional(),
        Column::at("Alterações", 100.0).right(),
        Column::at("Estado", 100.0),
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
                cells.pill("erro", Tone::Danger);
            } else if repo.changes == 0 {
                cells.pill("limpo", Tone::Ok);
            } else {
                cells.pill("por gravar", Tone::Warn);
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
        "Tudo corre dentro da janela. Não há scripts, ficheiros de shell nem caminhos \
         arbitrários: cada linha é um módulo Rust.",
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
                        if widgets::primary_button(ui, "Executar").clicked() {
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
    let hint = format!("{running} em curso");
    widgets::section(
        ui,
        "Trabalhos",
        Some(&hint),
        Some("Cada trabalho corre no seu thread. Cancelar pede-lhe para parar no próximo passo."),
    );
    if world.jobs.is_empty() {
        widgets::caption(ui, "Nada a correr e nada terminado nesta sessão.");
        return;
    }
    ui.horizontal(|ui| {
        if widgets::button_with(
            ui,
            widgets::ButtonKind::Ghost,
            Some(crate::icons::Icon::Trash),
            "limpar concluídos",
            true,
        )
        .clicked()
        {
            actions.push(Action::ClearFinished);
        }
        widgets::caption(ui, "Linhas terminadas saem da lista; o registo fica no Registo.");
    });
    ui.add_space(8.0);
    let columns = [
        Column::new("Trabalho"),
        Column::at("Estado", 110.0),
        Column::new("Progresso").optional(),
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
                None => cells.pill("a correr", Tone::Accent),
                Some(outcome) if outcome.is_failure() => cells.pill("falhou", Tone::Danger),
                Some(JobOutcome::Cancelled) => cells.pill("cancelado", Tone::Slate),
                Some(_) => cells.pill("concluído", Tone::Ok),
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
                if job.is_running() && widgets::button(ui, "cancelar").clicked() {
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
                Some((format!("ligado · {} modelo(s)", models.len()), Tone::Ok))
            }
            AiStatus::Off { .. } => Some(("desligado".to_owned(), Tone::Danger)),
            AiStatus::Unknown => Some(("por verificar".to_owned(), Tone::Slate)),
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
                Column::new("Programa"),
                Column::new("Versão").optional(),
                Column::at("Estado", 100.0),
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
                            widgets::pill(ui, "em falta", Tone::Danger);
                        } else {
                            widgets::pill(ui, "opcional", Tone::Slate);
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
                    widgets::caption(ui, "Nenhum periférico ligado.");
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
        assert_eq!(reach_summary(&report), "1.1.1.1:443 respondeu em 18 ms");
        assert_eq!(dns_summary(&report), "www.microsoft.com → 2 endereço(s) em 12 ms");
        assert!(traffic_summary(&report).contains("recebidos"));
        assert!(traffic_summary(&report).contains("enviados desde o arranque"));
        assert!(packet_summary(&report).contains("12000 recebidos"));
    }

    #[test]
    fn the_copied_report_holds_every_number_the_page_shows() {
        let text = report_text(&report());
        assert!(text.contains("Ligado à internet."));
        assert!(text.contains("1.1.1.1:443 · 18 ms · respondeu"));
        assert!(text.contains("8.8.8.8:53 · 1500 ms · sem resposta"));
        assert!(text.contains("20.76.201.171"));
        assert!(text.contains("Ethernet"));
        assert!(text.contains("1500 MTU"));
        assert!(text.contains("aa:bb:cc:dd:ee:ff"));
        assert!(text.contains("Verificação: 250 ms"));
    }

    #[test]
    fn a_silent_network_says_so_instead_of_showing_zero() {
        let report = Connectivity::default();
        assert_eq!(adapters_summary(&report), "nenhum com endereço");
        assert!(reach_summary(&report).contains("nada respondeu"));
        assert_eq!(dns_summary(&report), "nenhum nome resolveu");
    }

    #[test]
    fn every_verdict_has_a_pill_with_a_meaning() {
        assert_eq!(verdict_pill(Verdict::Online), ("ligado", Tone::Ok));
        assert_eq!(verdict_pill(Verdict::DnsOnly), ("só nomes", Tone::Warn));
        assert_eq!(verdict_pill(Verdict::ReachOnly), ("sem nomes", Tone::Warn));
        assert_eq!(verdict_pill(Verdict::Offline), ("sem ligação", Tone::Danger));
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
            Some(("ligado · 0 modelo(s)".to_owned(), Tone::Ok))
        );
        world.ai.status = AiStatus::Off {
            reason: "off".to_owned(),
        };
        assert_eq!(
            native_status(NativeTask::OllamaCheck, &world),
            Some(("desligado".to_owned(), Tone::Danger))
        );
    }
}
