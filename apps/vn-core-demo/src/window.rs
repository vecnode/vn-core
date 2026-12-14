//! The window's own state: what is on screen, not what is true about the machine.
//!
//! Every field here is a control's value — a filter, a composer, the conversion options, the
//! page the reader has open. The facts a page draws live in [`crate::world::World`], and the
//! two are separate on purpose: a render test builds a `World` from a fixture and this struct
//! from `Default`, and neither has to know how the other was made.

#[cfg(feature = "doc")]
use std::collections::hash_map::DefaultHasher;
#[cfg(feature = "doc")]
use std::hash::{Hash, Hasher};

#[cfg(feature = "doc")]
use vn_doc::layout::Page as DocumentPage;
#[cfg(feature = "doc")]
use vn_doc::{ConvertOptions, LinkColour, Orientation, Paper, Template, TextAlign};
use vn_ui::{fonts, theme};

use crate::action::Page;
use crate::domain::settings::AppConfig;
use crate::look::BRAND;
use crate::world::World;

/// One code block a person opened from the conversation.
///
/// The code is editable: the editor is a place to try a change, not a copy of the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet {
    /// The fence's language tag, as the answer wrote it.
    pub language: String,
    /// The code, which the editor writes back to.
    pub code: String,
}

/// Which tab of the assistant's right dock is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AiTab {
    /// The endpoint, the models and the download field.
    #[default]
    Ollama,
    /// The code block the person opened.
    Code,
}

/// The window's own state: what is on screen, not what is true about the machine.
pub struct Window {
    /// Which page is showing.
    pub page: Page,
    /// The palette the settings file asked for.
    pub dark: bool,
    /// The library filter.
    pub library_filter: String,
    /// The bibliography scan's filter.
    pub bib_filter: String,
    /// The chat composer.
    pub chat_input: String,
    /// The conversation a delete button is asking about, before it deletes it.
    pub session_delete: Option<String>,
    /// Whether the assistant's right dock is showing rather than its rail.
    pub ai_dock_open: bool,
    /// Which tab of the dock is showing.
    pub ai_tab: AiTab,
    /// The code blocks opened from the conversation, oldest first.
    pub ai_snippets: Vec<Snippet>,
    /// Which snippet the Code tab is editing.
    pub ai_snippet: usize,
    /// The composer's height as measured last frame, so the transcript leaves room for it.
    pub ai_composer: f32,
    /// The model-download field.
    pub pull_input: String,
    /// The network target field.
    pub net_target: String,
    /// Whether the network page shows the raw scan output.
    pub net_raw: bool,
    /// The accounts the GitHub backup asks for.
    pub github_owners: String,
    /// Whether the activity page follows new lines.
    pub follow: bool,
    /// The configuration being edited on the settings page.
    pub settings: AppConfig,
    settings_loaded: bool,
    /// The reader's last uploaded page.
    pub reader_texture: Option<egui::TextureHandle>,
    /// The document, page and zoom the texture belongs to.
    pub reader_texture_key: Option<(String, usize, u32)>,
    /// Whether the reader shows the page's text beside the image.
    pub reader_text: bool,
    /// The Markdown file or folder to convert.
    #[cfg(feature = "doc")]
    pub docproc_input: String,
    /// The Markdown files the last drop brought in, in the order they arrived.
    #[cfg(feature = "doc")]
    pub docproc_dropped: Vec<String>,
    /// What the last drop refused, in one sentence.
    #[cfg(feature = "doc")]
    pub docproc_drop_note: Option<String>,
    /// The folder typed into the prompt Windows opens when it refuses the output folder.
    #[cfg(feature = "doc")]
    pub docproc_output: String,
    /// Which refused folder the prompt's field was filled for.
    #[cfg(feature = "doc")]
    pub docproc_prompt_for: Option<String>,
    /// The folder the git repositories are read from.
    pub git_root: String,
    /// The page template the converter uses.
    #[cfg(feature = "doc")]
    pub docproc_template: Template,
    /// The title the book opens on.
    #[cfg(feature = "doc")]
    pub docproc_title: String,
    /// The author the cover names.
    #[cfg(feature = "doc")]
    pub docproc_author: String,
    /// The paper size the converter uses.
    #[cfg(feature = "doc")]
    pub docproc_paper: Paper,
    /// Whether the paper is tall or wide.
    #[cfg(feature = "doc")]
    pub docproc_orientation: Orientation,
    /// The body size, in points.
    #[cfg(feature = "doc")]
    pub docproc_font: u8,
    /// The line height, as a percentage of the body size.
    #[cfg(feature = "doc")]
    pub docproc_leading: u16,
    /// The margin, in millimetres.
    #[cfg(feature = "doc")]
    pub docproc_margin: u16,
    /// How the body is set on the page.
    #[cfg(feature = "doc")]
    pub docproc_align: TextAlign,
    /// The space between two list items, in points.
    #[cfg(feature = "doc")]
    pub docproc_item_gap: u16,
    /// The space after a paragraph, in points.
    #[cfg(feature = "doc")]
    pub docproc_paragraph_gap: u16,
    /// The space before a heading, in points.
    #[cfg(feature = "doc")]
    pub docproc_heading_before: u16,
    /// The headings' scale, as a percentage of the template's own.
    #[cfg(feature = "doc")]
    pub docproc_heading_scale: u16,
    /// The code's scale, as a percentage of the template's own.
    #[cfg(feature = "doc")]
    pub docproc_mono_scale: u16,
    /// Whether links print black.
    #[cfg(feature = "doc")]
    pub docproc_black_links: bool,
    /// Whether the PDF draws a page number in the footer.
    #[cfg(feature = "doc")]
    pub docproc_page_numbers: bool,
    /// Whether the footer reads «3 de 12».
    #[cfg(feature = "doc")]
    pub docproc_page_total: bool,
    /// Whether every body page carries the running header.
    #[cfg(feature = "doc")]
    pub docproc_header: bool,
    /// Whether a link in the Markdown is clickable in the PDF.
    #[cfg(feature = "doc")]
    pub docproc_clickable_links: bool,
    /// Whether the cover is drawn.
    #[cfg(feature = "doc")]
    pub docproc_cover: bool,
    /// Whether the contents page is drawn.
    #[cfg(feature = "doc")]
    pub docproc_contents: bool,
    /// Whether sections are numbered.
    #[cfg(feature = "doc")]
    pub docproc_numbered: bool,
    /// Whether every section starts on a new page.
    #[cfg(feature = "doc")]
    pub docproc_section_break: bool,
    /// The folder the PDFs go in; empty is `output/` beside the executable.
    #[cfg(feature = "doc")]
    pub docproc_output_dir: String,
    /// Open the output folder when the conversion finishes.
    #[cfg(feature = "doc")]
    pub docproc_open_after: bool,
    /// Whether the PDF preview modal is open.
    #[cfg(feature = "doc")]
    pub docproc_preview: bool,
    /// Whether the template's own knobs are showing.
    #[cfg(feature = "doc")]
    pub docproc_editor: bool,
    /// Which page of the preview is showing.
    #[cfg(feature = "doc")]
    pub docproc_preview_page: usize,
    /// The preview's pages, and a fingerprint of the options they were laid out from.
    /// The preview's pages, a fingerprint of the options and source they were laid out from,
    /// and why they could not be drawn when they could not.
    #[cfg(feature = "doc")]
    docproc_pages: Option<(u64, Vec<vn_doc::layout::Page>, Option<String>)>,
    /// The queue a source read was last asked for, so one change is one read.
    #[cfg(feature = "doc")]
    pub docproc_source_key: Option<u64>,
    /// The link the downloader will fetch.
    pub download_url: String,
    /// Which HLS variant the inspector's list has selected.
    pub download_variant: Option<usize>,
    /// Open the finished download with the system handler.
    pub download_open_after: bool,
    /// Whether the downloader's rules are open in a modal.
    pub download_info: bool,
    /// The Audio page's controls and its live stream handle.
    #[cfg(feature = "audio")]
    pub audio: crate::audio::AudioUi,
}

impl Window {
    /// Build the window, install the suite's typefaces and keep the log view it was given.
    ///
    /// `logs` is built by the shell from the logger `main` installed: the view reads what the
    /// writer has already written, so a window left on the Log page costs two frames a second
    /// and never opens a file on a paint pass.
    #[must_use]
    pub fn new(ctx: &egui::Context, world: &World) -> Self {
        fonts::install(ctx);
        let dark = world.settings.ui.theme.is_dark();
        theme::install(ctx, BRAND);
        theme::apply(ctx, dark);
        let page = Page::from_slug(&world.settings.ui.last_page).unwrap_or_default();
        // The converter's controls are initialised from the configuration, which is only
        // compiled when the capability is: the fields themselves are absent otherwise.
        #[cfg(feature = "doc")]
        let doc = world.settings.doc.to_options();
        Self {
            page,
            dark,
            library_filter: String::new(),
            bib_filter: String::new(),
            chat_input: String::new(),
            session_delete: None,
            ai_dock_open: false,
            ai_tab: AiTab::default(),
            ai_snippets: Vec::new(),
            ai_snippet: 0,
            ai_composer: 0.0,
            pull_input: String::new(),
            net_target: String::new(),
            net_raw: false,
            github_owners: String::new(),
            follow: true,
            settings: world.settings.clone(),
            settings_loaded: true,
            reader_texture: None,
            reader_texture_key: None,
            reader_text: false,
            git_root: world.settings.git.root.clone(),
            #[cfg(feature = "doc")]
            docproc_input: String::new(),
            #[cfg(feature = "doc")]
            docproc_dropped: Vec::new(),
            #[cfg(feature = "doc")]
            docproc_drop_note: None,
            #[cfg(feature = "doc")]
            docproc_output: String::new(),
            #[cfg(feature = "doc")]
            docproc_prompt_for: None,
            #[cfg(feature = "doc")]
            docproc_template: doc.template,
            #[cfg(feature = "doc")]
            docproc_title: doc.title.clone(),
            #[cfg(feature = "doc")]
            docproc_author: doc.author.clone(),
            #[cfg(feature = "doc")]
            docproc_paper: doc.paper,
            #[cfg(feature = "doc")]
            docproc_orientation: doc.orientation,
            #[cfg(feature = "doc")]
            docproc_font: doc.font_size,
            #[cfg(feature = "doc")]
            docproc_leading: doc.leading_percent,
            #[cfg(feature = "doc")]
            docproc_margin: doc.margin_mm,
            #[cfg(feature = "doc")]
            docproc_align: doc.align,
            #[cfg(feature = "doc")]
            docproc_item_gap: doc.item_gap_pt,
            #[cfg(feature = "doc")]
            docproc_paragraph_gap: doc.paragraph_gap_pt,
            #[cfg(feature = "doc")]
            docproc_heading_before: doc.heading_before_pt,
            #[cfg(feature = "doc")]
            docproc_heading_scale: doc.heading_scale_percent,
            #[cfg(feature = "doc")]
            docproc_mono_scale: doc.mono_scale_percent,
            #[cfg(feature = "doc")]
            docproc_black_links: doc.link_colour == LinkColour::Black,
            #[cfg(feature = "doc")]
            docproc_page_numbers: doc.page_numbers,
            #[cfg(feature = "doc")]
            docproc_page_total: doc.page_number_total,
            #[cfg(feature = "doc")]
            docproc_header: doc.running_header,
            #[cfg(feature = "doc")]
            docproc_clickable_links: doc.clickable_links,
            #[cfg(feature = "doc")]
            docproc_cover: doc.flow.cover,
            #[cfg(feature = "doc")]
            docproc_contents: doc.flow.contents,
            #[cfg(feature = "doc")]
            docproc_numbered: doc.flow.numbered_sections,
            #[cfg(feature = "doc")]
            docproc_section_break: doc.flow.section_break,
            #[cfg(feature = "doc")]
            docproc_output_dir: String::new(),
            #[cfg(feature = "doc")]
            docproc_open_after: doc.open_after,
            #[cfg(feature = "doc")]
            docproc_preview: false,
            #[cfg(feature = "doc")]
            docproc_editor: true,
            #[cfg(feature = "doc")]
            docproc_preview_page: 0,
            #[cfg(feature = "doc")]
            docproc_pages: None,
            #[cfg(feature = "doc")]
            docproc_source_key: None,
            download_url: String::new(),
            download_variant: None,
            download_open_after: false,
            download_info: false,
            #[cfg(feature = "audio")]
            audio: crate::audio::AudioUi::default(),
        }
    }

    /// Show a page without waiting for a click.
    pub fn set_page(&mut self, page: Page) {
        self.page = page;
    }

    /// Open a code block from the conversation in the dock's editor.
    ///
    /// The same block opened twice selects the tab that already holds it rather than
    /// stacking a second copy: a person who presses `abrir` again means "show me that one",
    /// not "open another". The list is bounded, and the oldest leaves when it is full.
    pub fn open_snippet(&mut self, language: Option<&str>, code: &str) {
        let language = language.map_or_else(|| "código".to_owned(), str::to_owned);
        if let Some(index) = self.ai_snippets.iter().position(|snippet| snippet.code == code) {
            self.ai_snippet = index;
        } else {
            self.ai_snippets.push(Snippet {
                language,
                code: code.to_owned(),
            });
            if self.ai_snippets.len() > 12 {
                self.ai_snippets.remove(0);
            }
            self.ai_snippet = self.ai_snippets.len().saturating_sub(1);
        }
        self.ai_tab = AiTab::Code;
        self.ai_dock_open = true;
    }

    /// Close one open snippet, and the Code tab with the last of them.
    pub fn close_snippet(&mut self, index: usize) {
        if index < self.ai_snippets.len() {
            self.ai_snippets.remove(index);
        }
        if self.ai_snippets.is_empty() {
            self.ai_tab = AiTab::Ollama;
            self.ai_snippet = 0;
        } else if self.ai_snippet >= self.ai_snippets.len() {
            self.ai_snippet = self.ai_snippets.len() - 1;
        }
    }

    /// Take the configuration the shell just read or saved.
    pub fn apply_config(&mut self, config: &AppConfig) {
        // The git folder is typed on the System page. A save from anywhere else (a theme
        // switch, say) must not overwrite a path that is half-written there, so the field
        // follows the file only while it is empty or still holding the saved value.
        let previous_git = self.settings.git.root.clone();
        if self.git_root.trim().is_empty() || self.git_root == previous_git {
            self.git_root = config.git.root.clone();
        }
        self.settings = config.clone();
        self.settings_loaded = true;
        // A conversion saves what it used, and the save reaches the window as the
        // configuration it wrote: the chips follow it so the next conversion starts where
        // this one ended instead of on the values the window opened with.
        #[cfg(feature = "doc")]
        {
            let doc = config.doc.to_options();
            self.docproc_template = doc.template;
            self.docproc_title = doc.title.clone();
            self.docproc_author = doc.author.clone();
            self.docproc_paper = doc.paper;
            self.docproc_orientation = doc.orientation;
            self.docproc_font = doc.font_size;
            self.docproc_leading = doc.leading_percent;
            self.docproc_margin = doc.margin_mm;
            self.docproc_align = doc.align;
            self.docproc_item_gap = doc.item_gap_pt;
            self.docproc_paragraph_gap = doc.paragraph_gap_pt;
            self.docproc_heading_before = doc.heading_before_pt;
            self.docproc_heading_scale = doc.heading_scale_percent;
            self.docproc_mono_scale = doc.mono_scale_percent;
            self.docproc_black_links = doc.link_colour == LinkColour::Black;
            self.docproc_page_numbers = doc.page_numbers;
            self.docproc_page_total = doc.page_number_total;
            self.docproc_header = doc.running_header;
            self.docproc_clickable_links = doc.clickable_links;
            self.docproc_cover = doc.flow.cover;
            self.docproc_contents = doc.flow.contents;
            self.docproc_numbered = doc.flow.numbered_sections;
            self.docproc_section_break = doc.flow.section_break;
            self.docproc_open_after = doc.open_after;
        }
        // The theme reaches the chrome on the frame it hears a change; the window only
        // records which palette it is drawing.
        self.dark = config.ui.theme.is_dark();
    }

    /// The conversion the page currently describes.
    #[must_use]
    #[cfg(feature = "doc")]
    pub fn docproc_options(&self) -> ConvertOptions {
        let mut options = ConvertOptions::for_template(self.docproc_template);
        options.flow.cover = self.docproc_cover;
        options.flow.contents = self.docproc_contents;
        options.flow.numbered_sections = self.docproc_numbered;
        options.flow.section_break = self.docproc_section_break;
        options.paper = self.docproc_paper;
        options.orientation = self.docproc_orientation;
        options.font_size = self.docproc_font;
        options.leading_percent = self.docproc_leading;
        options.margin_mm = self.docproc_margin;
        options.align = self.docproc_align;
        options.item_gap_pt = self.docproc_item_gap;
        options.paragraph_gap_pt = self.docproc_paragraph_gap;
        options.heading_before_pt = self.docproc_heading_before;
        options.heading_scale_percent = self.docproc_heading_scale;
        options.mono_scale_percent = self.docproc_mono_scale;
        options.link_colour = if self.docproc_black_links {
            LinkColour::Black
        } else {
            LinkColour::Blue
        };
        options.page_numbers = self.docproc_page_numbers;
        options.page_number_total = self.docproc_page_total;
        options.running_header = self.docproc_header;
        options.clickable_links = self.docproc_clickable_links;
        options.title = self.docproc_title.clone();
        options.author = self.docproc_author.clone();
        options.open_after = self.docproc_open_after;
        options
    }

    /// The pages the preview draws.
    ///
    /// Laid out once per change of the conversion rather than once per frame: the options and
    /// the source text are the key, so every control on the page invalidates it by existing,
    /// and a file read can arrive without a control changing. With no source the specimen is
    /// drawn; with one, the person's own Markdown is. The measure is the fonts the window has
    /// installed, which is what makes the preview and the PDF the same layout.
    #[cfg(feature = "doc")]
    pub fn preview_pages(
        &mut self,
        ctx: &egui::Context,
        source: Option<&crate::domain::docproc::SourcePreview>,
    ) -> &[DocumentPage] {
        let options = self.docproc_options();
        let mut hasher = DefaultHasher::new();
        options.hash(&mut hasher);
        if let Some(source) = source {
            source.text.hash(&mut hasher);
        }
        let key = hasher.finish();
        if self.docproc_pages.as_ref().map(|(cached, _, _)| *cached) != Some(key) {
            let faces = vn_ui::document::Paper::new(ctx);
            let (pages, error) = match source.filter(|source| !source.text.trim().is_empty()) {
                Some(source) => match vn_doc::preview::pages(&source.text, &source.name, &options, &faces) {
                    Ok(preview) => (preview.pages, None),
                    Err(error) => (Vec::new(), Some(error.to_string())),
                },
                None => (vn_doc::specimen::preview_pages(&options, &faces), None),
            };
            self.docproc_pages = Some((key, pages, error));
        }
        self.docproc_pages
            .as_ref()
            .map_or(&[], |(_, pages, _)| pages.as_slice())
    }

    /// Why the last preview could not be drawn, when the document could not be parsed.
    #[must_use]
    #[cfg(feature = "doc")]
    pub fn preview_error(&self) -> Option<&str> {
        self.docproc_pages
            .as_ref()
            .and_then(|(_, _, error)| error.as_deref())
    }
}
