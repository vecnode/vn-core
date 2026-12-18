//! The worker's machine side: library/download refresh, system and git snapshots, dependency
//! and peripheral checks, GitHub sync, file scans and connectivity checks.

#[cfg(feature = "net")]
use std::sync::Arc;
#[cfg(feature = "net")]
use std::sync::atomic::AtomicBool;
use std::thread;

use crate::domain::settings::AppConfig;
#[cfg(feature = "net")]
use crate::domain::state::AiStatus;
#[cfg(feature = "doc")]
use crate::domain::state::BibState;
use crate::domain::state::{Load, Tone};
use vn_core::output::LogEntry;

#[cfg(feature = "doc")]
use crate::host::bib;
#[cfg(feature = "sys")]
use crate::host::peripherals;
#[cfg(feature = "net")]
use crate::host::store;
#[cfg(feature = "sys")]
use crate::host::sys;
use crate::host::{browser, dependencies, git, library};
#[cfg(feature = "net")]
use crate::host::{downloads, github, net};

use super::*;

#[cfg(feature = "net")]
use super::chat::fetch_ai;

impl State {
    pub(crate) fn refresh_static(&mut self) {
        let _ = self.events.send(Event::Library(Load::Loading));
        #[cfg(feature = "net")]
        let _ = self.events.send(Event::Downloads(Load::Loading));
        let library = library::scan(&self.paths);
        self.line(LogEntry::Info(format!(
            "[LIBRARY] {} document(s) in {}",
            library.docs.len(),
            library.folder.as_deref().unwrap_or("—")
        )));
        let _ = self.events.send(Event::Library(Load::Ready(library)));
        #[cfg(feature = "net")]
        {
            let downloads = downloads::scan(&self.paths);
            self.line(LogEntry::Info(format!(
                "[DOWNLOADS] {} media file(s) in downloads/",
                downloads.files.len()
            )));
            let _ = self.events.send(Event::Downloads(Load::Ready(downloads)));
        }
        #[cfg(feature = "doc")]
        {
            let bib_state = bib::status(&self.config, &self.paths);
            if let BibState::Ready(report) = &bib_state {
                self.line(LogEntry::Info(format!(
                    "[BIB] {} entry(ies); {} citekey(s)",
                    report.entries, report.citekeys
                )));
            }
            let _ = self.events.send(Event::Bib(bib_state));
        }
    }

    pub(crate) fn refresh_async(&self) {
        #[cfg(feature = "sys")]
        {
            let events = self.events.clone();
            thread::spawn(move || {
                let _ = events.send(Event::Sys(Load::Loading));
                let _ = events.send(Event::Sys(Load::Ready(sys::facts())));
            });
        }
        let events = self.events.clone();
        let paths = self.paths.clone();
        let root = git_root(&self.config, &self.paths.home);
        thread::spawn(move || {
            let _ = events.send(Event::Git(Load::Loading));
            let report = git::status(root, &paths.home).map_err(|error| error.to_string());
            let _ = events.send(Event::Git(match report {
                Ok(report) => {
                    let _ = events.send(Event::Line(LogEntry::Info(format!(
                        "[GIT] {} repository(ies) in {}",
                        report.repos.len(),
                        report.root
                    ))));
                    Load::Ready(report)
                }
                Err(reason) => {
                    let _ = events.send(Event::Line(LogEntry::Error(format!("[GIT] {reason}"))));
                    Load::Failed(reason)
                }
            }));
        });
        #[cfg(feature = "net")]
        {
            let events = self.events.clone();
            let config = self.config.clone();
            thread::spawn(move || {
                let _ = fetch_ai(events, config);
            });
        }
    }

    pub(crate) fn git_status(&self) {
        let events = self.events.clone();
        let home = self.paths.home.clone();
        let root = git_root(&self.config, &home);
        thread::spawn(move || {
            let _ = events.send(Event::Git(Load::Loading));
            let report = git::status(root, &home).map_err(|error| error.to_string());
            let _ = events.send(Event::Git(match report {
                Ok(report) => Load::Ready(report),
                Err(reason) => Load::Failed(reason),
            }));
        });
    }

    pub(crate) fn git_sync(&mut self) {
        let events = self.events.clone();
        let home = self.paths.home.clone();
        let root = git_root(&self.config, &home);
        self.spawn_job("git pull --ff-only".to_owned(), move |_cancel, report| {
            if let Err(error) = git::sync(root, &home, &mut |entry| report(entry)) {
                report(LogEntry::Error(error.to_string()));
            }
            let _ = events;
        });
    }

    /// Run a task that lives in the process.
    pub(crate) fn run_native(&mut self, task: crate::domain::tasks::NativeTask) {
        use crate::domain::tasks::NativeTask;
        match task {
            NativeTask::Dependencies => self.check_dependencies(),
            NativeTask::Peripherals => {
                #[cfg(feature = "sys")]
                self.check_peripherals();
            }
            NativeTask::OllamaCheck => {
                #[cfg(feature = "net")]
                self.check_ollama();
            }
        }
    }

    pub(crate) fn check_dependencies(&mut self) {
        let events = self.events.clone();
        self.spawn_job("Dependencies".to_owned(), move |_cancel, report| {
            let found = dependencies::check();
            let mut missing = Vec::new();
            for dependency in &found {
                report(LogEntry::Info(dependency.line()));
                if dependency.is_problem() {
                    missing.push(dependency.program);
                }
            }
            let _ = events.send(Event::Dependencies(found));
            if missing.is_empty() {
                let _ = events.send(Event::Notice(
                    "All dependencies are installed.".to_owned(),
                    Tone::Ok,
                ));
            } else {
                let _ = events.send(Event::Notice(
                    format!(
                        "Missing: {}. Install with `winget install` or the system's package manager.",
                        missing.join(", ")
                    ),
                    Tone::Danger,
                ));
            }
        });
    }

    #[cfg(feature = "sys")]
    pub(crate) fn check_peripherals(&mut self) {
        let events = self.events.clone();
        self.spawn_job(
            "Peripherals".to_owned(),
            move |_cancel, report| match peripherals::check() {
                Ok(devices) if devices.is_empty() => {
                    report(LogEntry::Info("[PERIPH] no peripheral connected".to_owned()));
                    let _ = events.send(Event::Peripherals(devices));
                }
                Ok(devices) => {
                    for (kind, names) in vn_sys::devices::grouped(&devices) {
                        report(LogEntry::Info(format!(
                            "[PERIPH] {}: {}",
                            device_kind_label(kind),
                            names.join(", ")
                        )));
                    }
                    let _ = events.send(Event::Peripherals(devices));
                }
                Err(error) => report(LogEntry::Error(format!("[PERIPH] {error}"))),
            },
        );
    }

    #[cfg(feature = "net")]
    pub(crate) fn check_ollama(&self) {
        let events = self.events.clone();
        let config = self.config.clone();
        thread::spawn(move || {
            let status = fetch_ai(events.clone(), config);
            let (text, tone) = match &status {
                AiStatus::Ready { host, models } => (
                    format!("Ollama is answering at {host} · {} model(s).", models.len()),
                    Tone::Ok,
                ),
                AiStatus::Off { reason } => (format!("Ollama is not answering: {reason}"), Tone::Danger),
                AiStatus::Unknown => ("Ollama did not answer.".to_owned(), Tone::Slate),
            };
            let _ = events.send(Event::Notice(text, tone));
        });
    }

    #[cfg(feature = "net")]
    pub(crate) fn github_sync(&mut self, owners: &str) {
        let names: Vec<String> = owners
            .split(|character: char| character == ',' || character.is_whitespace())
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect();
        if names.is_empty() {
            self.notice(
                "Enter the GitHub account or organization.".to_owned(),
                Tone::Danger,
            );
            return;
        }
        let target = self
            .paths
            .desktop
            .join(format!("git-backup-{}", store::now_unix()));
        let label = format!("GitHub: {}", names.join(", "));
        let target_for_job = target.clone();
        let events = self.events.clone();
        self.spawn_job(label, move |cancel, report| {
            if let Err(error) = std::fs::create_dir_all(&target_for_job) {
                report(LogEntry::Error(format!(
                    "[GIT] could not create {}: {error}",
                    target_for_job.display()
                )));
                return;
            }
            match github::sync(&names, &target_for_job, cancel, &mut *report) {
                Ok(summary) => {
                    report(LogEntry::Info(format!(
                        "[GIT] {} cloned, {} updated, {} failed in {}",
                        summary.cloned,
                        summary.pulled,
                        summary.failed,
                        target_for_job.display()
                    )));
                    let _ = events.send(Event::Notice(
                        format!(
                            "GitHub: {} cloned, {} updated in {}.",
                            summary.cloned,
                            summary.pulled,
                            target_for_job.display()
                        ),
                        if summary.failed == 0 {
                            Tone::Ok
                        } else {
                            Tone::Danger
                        },
                    ));
                }
                Err(error) => {
                    report(LogEntry::Error(format!("[GIT] {error}")));
                    let _ = events.send(Event::Notice(error.to_string(), Tone::Danger));
                }
            }
        });
    }

    #[cfg(feature = "net")]
    pub(crate) fn scan(&mut self, target: String) {
        let target = target.trim().to_owned();
        let cancel = Arc::new(AtomicBool::new(false));
        self.net_cancel = Some(cancel.clone());
        self.net_lines.clear();
        let _ = self.events.send(Event::Net {
            lines: Vec::new(),
            hosts: Vec::new(),
            running: true,
        });
        let events = self.events.clone();
        let scan_target = (!target.is_empty()).then_some(target);
        self.spawn_job("Port scan".to_owned(), move |cancel, report| {
            let mut lines = Vec::new();
            let found = events.clone();
            let result = net::scan(
                scan_target,
                &mut |entry| {
                    report(entry.clone());
                    lines.push(entry.text().to_owned());
                    let _ = events.send(Event::NetLine(entry.text().to_owned()));
                },
                &|host: &vn_net::scan::Found| {
                    // A host that answered is known minutes before the last dead one times
                    // out: the page gets it now, and the raw view gets its line with it.
                    let _ = found.send(Event::NetHost(host.clone()));
                    let list = host
                        .ports
                        .iter()
                        .map(u16::to_string)
                        .collect::<Vec<_>>()
                        .join(",");
                    let _ = found.send(Event::NetLine(format!("{} -> [{list}]", host.host)));
                },
                cancel,
            );
            let hosts = match result {
                Ok((hosts, _outcome)) => hosts,
                Err(error) => {
                    report(LogEntry::Error(error.to_string()));
                    let _ = events.send(Event::Notice(error.to_string(), Tone::Danger));
                    Vec::new()
                }
            };
            let _ = events.send(Event::Net {
                lines,
                hosts,
                running: false,
            });
        });
    }

    /// Open a file or a folder, and say what happened.
    ///
    /// A success is worth a notice as much as a failure is: the operating system's opener
    /// returns success even when nothing appears, so without an answer the person cannot
    /// tell a click that worked from a button that does nothing.
    pub(crate) fn open_path(&self, path: &str) {
        match browser::open_path(std::path::Path::new(path)) {
            Ok(()) => self.notice(format!("Opening {}.", name_of(path)), Tone::Ok),
            Err(error) => self.notice(error.to_string(), Tone::Danger),
        }
    }

    /// Run the internet check off the frame: the name lookup and the probes block.
    #[cfg(feature = "net")]
    pub(crate) fn check_internet(&self) {
        let _ = self.events.send(Event::NetChecking(true));
        let events = self.events.clone();
        thread::spawn(move || {
            let report = crate::host::connectivity::check();
            let reach = report.probes.iter().find(|probe| probe.ok).map_or_else(
                || "no reach".to_owned(),
                |probe| format!("{} in {} ms", probe.target, probe.milliseconds),
            );
            let names = report.dns.as_ref().map_or_else(
                || "no names".to_owned(),
                |dns| {
                    format!(
                        "{} → {} address(es) in {} ms",
                        dns.host,
                        dns.addresses.len(),
                        dns.milliseconds
                    )
                },
            );
            let _ = events.send(Event::Line(LogEntry::Info(format!(
                "[NET] Internet: {} · {reach} · {names} · {} adapter(s) with an address",
                verdict_sentence(report.verdict()),
                report.connected_adapters()
            ))));
            let _ = events.send(Event::NetCheck(report));
        });
    }
}

/// The folder the git repositories are read from, when the configuration names one.
///
/// Empty is not a folder: it is the historical default of `~/dev`, which `git` owns.
pub(crate) fn git_root(config: &AppConfig, home: &std::path::Path) -> Option<std::path::PathBuf> {
    let root = config.git.root.trim();
    (!root.is_empty()).then(|| git::expand(root, home))
}

/// The word the peripheral log uses for a device kind.
#[cfg(feature = "sys")]
pub(crate) fn device_kind_label(kind: vn_sys::devices::Kind) -> &'static str {
    match kind {
        vn_sys::devices::Kind::Monitor => "Monitor",
        vn_sys::devices::Kind::Mouse => "Mouse",
        vn_sys::devices::Kind::Keyboard => "Keyboard",
        vn_sys::devices::Kind::Camera => "Camera",
        vn_sys::devices::Kind::Audio => "Audio",
        vn_sys::devices::Kind::Printer => "Printer",
        vn_sys::devices::Kind::Bluetooth => "Bluetooth",
        vn_sys::devices::Kind::Storage => "Storage",
        vn_sys::devices::Kind::Usb => "USB",
    }
}

/// The pixel width a page is rendered at, for a zoom.
#[cfg(feature = "pdf")]
pub(crate) fn render_width(zoom: f32) -> u32 {
    (760.0 * zoom).clamp(400.0, 2400.0) as u32
}

/// The last component of a path, for a sentence a person reads.
pub(crate) fn name_of(value: &str) -> String {
    std::path::Path::new(value)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(value)
        .to_owned()
}

/// The verdict as one sentence: the suite names the bucket and the window writes the words.
#[cfg(feature = "net")]
pub(crate) fn verdict_sentence(verdict: vn_net::connectivity::Verdict) -> &'static str {
    match verdict {
        vn_net::connectivity::Verdict::Online => "Connected to the internet.",
        vn_net::connectivity::Verdict::DnsOnly => "Names resolve, but nothing answers: firewall or routing.",
        vn_net::connectivity::Verdict::ReachOnly => "The network answers, but names do not resolve: DNS.",
        vn_net::connectivity::Verdict::Offline => "No internet connection.",
    }
}
