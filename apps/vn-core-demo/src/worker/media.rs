//! The worker's media, reader and conversion jobs: opening a PDF, turning pages, downloading
//! and probing media, previewing sources and converting Markdown.

#[cfg(feature = "doc")]
use std::path::{Path, PathBuf};
#[cfg(feature = "pdf")]
use std::sync::atomic::Ordering;
#[cfg(feature = "doc")]
use std::thread;

#[cfg(feature = "doc")]
use crate::domain::docproc::FolderPrompt;
#[cfg(feature = "doc")]
use crate::domain::settings::DocConfig;
use crate::domain::state::Load;
#[cfg(feature = "doc")]
use crate::domain::state::Tone;
use vn_core::output::LogEntry;
#[cfg(feature = "doc")]
use vn_doc::ConvertOptions;

#[cfg(any(feature = "net", feature = "doc"))]
use crate::host::browser;
#[cfg(feature = "doc")]
use crate::host::docproc;
#[cfg(feature = "pdf")]
use crate::host::reader;
#[cfg(feature = "doc")]
use crate::host::store;
#[cfg(feature = "net")]
use crate::host::{downloads, media};

#[cfg(feature = "pdf")]
use super::system::render_width;
use super::*;

impl State {
    /// Open a PDF from `library/` in the reader.
    #[cfg(feature = "pdf")]
    pub(crate) fn open_document(&mut self, rel: String) {
        self.reader_rel = Some(rel.clone());
        self.reader_page = 0;
        self.reader_zoom = 1.0;
        let _ = self.events.send(Event::ReaderDoc(Load::Loading));
        let _ = self.events.send(Event::ReaderImage {
            page: 0,
            zoom: 1.0,
            image: Load::Loading,
        });
        let paths = self.paths.clone();
        let events = self.events.clone();
        let label = format!("Open {rel}");
        self.spawn_job(label, move |cancel, report| {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            match reader::open(&paths, &rel) {
                Ok(document) => {
                    report(LogEntry::Info(format!(
                        "[LIBRARY] {} · {} page(s)",
                        document.title,
                        document.pages.len()
                    )));
                    let _ = events.send(Event::ReaderDoc(Load::Ready(document)));
                    let image = reader::render(&paths, &rel, 0, render_width(1.0));
                    let _ = events.send(Event::ReaderImage {
                        page: 0,
                        zoom: 1.0,
                        image: match image {
                            Ok(image) => Load::Ready(image),
                            Err(error) => Load::Failed(error.to_string()),
                        },
                    });
                }
                Err(error) => {
                    report(LogEntry::Error(format!("[LIBRARY] {error}")));
                    let _ = events.send(Event::ReaderDoc(Load::Failed(error.to_string())));
                }
            }
        });
    }

    #[cfg(feature = "pdf")]
    pub(crate) fn reader_page(&mut self, page: usize) {
        let Some(rel) = self.reader_rel.clone() else {
            return;
        };
        self.reader_page = page;
        self.render_reader_page(rel, page, self.reader_zoom);
    }

    #[cfg(feature = "pdf")]
    pub(crate) fn reader_zoom(&mut self, percent: u16) {
        let zoom = (f32::from(percent) / 100.0).clamp(0.5, 3.0);
        self.reader_zoom = zoom;
        if let Some(rel) = self.reader_rel.clone() {
            self.render_reader_page(rel, self.reader_page, zoom);
        }
    }

    /// Download the media a link points at into `downloads/` beside the executable.
    #[cfg(feature = "net")]
    pub(crate) fn download_media(&mut self, url: &str, variant: Option<usize>, open_after: bool) {
        let folder = self.paths.downloads_dir.clone();
        let paths = self.paths.clone();
        let events = self.events.clone();
        let url = url.to_owned();
        let label = "Download".to_owned();
        let _ = events.send(Event::DownloadStarted);
        self.spawn_job(label, move |cancel, report| {
            let result = media::download(&url, &folder, variant, cancel, &mut |received, total| {
                let _ = events.send(Event::DownloadProgress { received, total });
            });
            match result {
                Ok(path) => {
                    downloads::remember_origin(&paths, &path, &url);
                    report(LogEntry::Info(format!("[DOWNLOADS] saved to {}", path.display())));
                    if open_after {
                        let _ = browser::open_path(&path);
                    }
                    let _ = events.send(Event::DownloadFinished {
                        file: Some(path.display().to_string()),
                        error: None,
                    });
                    let _ = events.send(Event::Downloads(Load::Ready(downloads::scan(&paths))));
                }
                Err(error) => {
                    report(LogEntry::Error(format!("[DOWNLOADS] {error}")));
                    let _ = events.send(Event::DownloadFinished {
                        file: None,
                        error: Some(error.to_string()),
                    });
                }
            }
        });
    }

    /// Inspect a link off the frame: the probe opens sockets and reads a container.
    #[cfg(feature = "net")]
    pub(crate) fn probe_media(&mut self, url: &str) {
        let events = self.events.clone();
        let url = url.to_owned();
        let _ = events.send(Event::Probe(Load::Loading));
        self.spawn_job("Analyze".to_owned(), move |cancel, report| {
            match media::probe(&url, cancel) {
                Ok(report) => {
                    let _ = events.send(Event::Probe(Load::Ready(report)));
                }
                Err(error) => {
                    report(LogEntry::Error(format!("[ANALYZE] {error}")));
                    let _ = events.send(Event::Probe(Load::Failed(error.to_string())));
                }
            }
        });
    }

    /// Read the queued Markdown for the preview, off the frame.
    #[cfg(feature = "doc")]
    pub(crate) fn preview_sources(&mut self, inputs: Vec<String>) {
        let events = self.events.clone();
        thread::spawn(move || {
            let _ = events.send(Event::DocProcSource(Load::Loading));
            let load = match docproc::read_sources(&inputs) {
                Ok(preview) => Load::Ready(preview),
                Err(error) => Load::Failed(error.to_string()),
            };
            let _ = events.send(Event::DocProcSource(load));
        });
    }

    /// Convert a Markdown file or folder to PDF.
    ///
    /// The output is `output/` beside the executable unless the person named a folder. Before
    /// any of the work starts, the folder is asked to take one small file: a folder this
    /// process may not write (a lowered-integrity window, a protected folder, a read-only
    /// drive) refuses the output, and the person is asked where to put the
    /// PDFs instead of reading an error after a conversion that never began.
    #[cfg(feature = "doc")]
    pub(crate) fn convert_markdown(
        &mut self,
        inputs: &[String],
        options: ConvertOptions,
        output: Option<String>,
    ) {
        let root = output
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map_or_else(|| self.paths.output_dir.clone(), PathBuf::from);
        if let Err(error) = docproc::prepare_output_root(&root) {
            let _ = self.events.send(Event::DocProcPrompt(Box::new(FolderPrompt {
                sources: inputs.to_vec(),
                options: options.clone(),
                refused: root.display().to_string(),
                default: self.paths.output_dir.display().to_string(),
                reason: error.to_string(),
                suggested: docproc::suggested_roots(&self.paths),
            })));
            return;
        }
        let _ = self.events.send(Event::DocProcPromptClear);
        // The next launch opens on the choices this conversion used: the template and the
        // overrides are the converter's preferences, so they are written where the settings
        // file keeps them. A refused write is not worth interrupting the job for.
        self.config.doc = DocConfig::from_options(&options);
        if store::save(&self.paths, &self.config).is_ok() {
            let _ = self.events.send(Event::Config(Box::new(self.config.clone())));
        }
        let paths = self.paths.clone();
        let inputs = inputs.to_vec();
        let events = self.events.clone();
        let _ = events.send(Event::DocProc(Load::Loading));
        self.spawn_job(
            "Markdown → PDF".to_owned(),
            move |cancel, report| match docproc::convert(&paths, &inputs, &root, &options, cancel, report) {
                Ok(result) => {
                    let count = result.files.len();
                    let warnings = result.warnings;
                    let folder = result.folder.clone();
                    let _ = events.send(Event::DocProc(Load::Ready(result)));
                    let _ = events.send(Event::Notice(
                        format!("{count} PDF(s) created; {warnings} warning(s)."),
                        Tone::Ok,
                    ));
                    if options.open_after {
                        let _ = browser::open_path(Path::new(&folder));
                    }
                }
                Err(error) => {
                    report(LogEntry::Error(format!("[DOC] {error}")));
                    let _ = events.send(Event::DocProc(Load::Failed(error.to_string())));
                }
            },
        );
    }

    #[cfg(feature = "pdf")]
    pub(crate) fn reader_close(&mut self) {
        self.reader_rel = None;
        self.reader_page = 0;
        self.reader_zoom = 1.0;
        let _ = self.events.send(Event::ReaderDoc(Load::Unknown));
        let _ = self.events.send(Event::ReaderImage {
            page: 0,
            zoom: 1.0,
            image: Load::Unknown,
        });
    }

    #[cfg(feature = "pdf")]
    pub(crate) fn render_reader_page(&mut self, rel: String, page: usize, zoom: f32) {
        let paths = self.paths.clone();
        let events = self.events.clone();
        let _ = events.send(Event::ReaderImage {
            page,
            zoom,
            image: Load::Loading,
        });
        let label = format!("Page {}", page + 1);
        self.spawn_job(label, move |_cancel, report| {
            match reader::render(&paths, &rel, page, render_width(zoom)) {
                Ok(image) => {
                    let _ = events.send(Event::ReaderImage {
                        page,
                        zoom,
                        image: Load::Ready(image),
                    });
                }
                Err(error) => {
                    report(LogEntry::Error(format!("[LIBRARY] {error}")));
                    let _ = events.send(Event::ReaderImage {
                        page,
                        zoom,
                        image: Load::Failed(error.to_string()),
                    });
                }
            }
        });
    }
}
