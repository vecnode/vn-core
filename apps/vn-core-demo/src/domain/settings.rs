//! The configuration file's schema, its defaults and its JSON round trip.
//!
//! Every table is `#[serde(default)]`, so a file written by an older build — including the
//! `config.toml` of the CLI era, once migrated — keeps opening. The loader in `vnp-host`
//! never rewrites an existing file.

use serde::{Deserialize, Serialize};

#[cfg(feature = "doc")]
use vn_doc::{ConvertOptions, LinkColour, Orientation, Paper, Template, TextAlign};

/// The whole configuration file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct AppConfig {
    /// The local Ollama endpoint and the model the chat starts on.
    #[serde(default)]
    pub ollama: OllamaConfig,
    /// Where chat sessions are kept.
    #[serde(default)]
    pub sessions: SessionsConfig,
    /// The system prompt handed to the model.
    #[serde(default)]
    pub prompts: PromptConfig,
    /// The Zotero library this machine syncs from.
    #[serde(default)]
    pub zotero: ZoteroConfig,
    /// The window's own preferences.
    #[serde(default)]
    pub ui: UiConfig,
    /// Where the git repositories live.
    #[serde(default)]
    pub git: GitConfig,
    /// The Markdown converter's template and its overrides.
    #[cfg(feature = "doc")]
    #[serde(default)]
    pub doc: DocConfig,
}

/// Ollama.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OllamaConfig {
    /// A URL such as `http://127.0.0.1:11434`. Plain HTTP only.
    pub host: String,
    /// The default model.
    pub model: String,
    /// Kept for compatibility with the CLI's config file; the window always streams.
    #[serde(default = "default_true")]
    pub stream: bool,
    /// Allow a host that is not loopback. Off by default: this application talks to the
    /// Ollama on this machine, and a remote one would be a different promise.
    #[serde(default)]
    pub allow_remote: bool,
}

const fn default_true() -> bool {
    true
}

impl Default for OllamaConfig {
    fn default() -> Self {
        Self {
            host: "http://127.0.0.1:11434".to_owned(),
            model: "llama3.2".to_owned(),
            stream: true,
            allow_remote: false,
        }
    }
}

/// Sessions.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct SessionsConfig {
    /// An absolute path, or empty for the platform's data directory.
    #[serde(default)]
    pub dir: String,
}

/// Prompts.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PromptConfig {
    /// The system prompt; `None` means the model talks without one.
    #[serde(default)]
    pub system: Option<String>,
}

impl Default for PromptConfig {
    fn default() -> Self {
        Self {
            system: Some(default_system_prompt()),
        }
    }
}

/// Zotero.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ZoteroConfig {
    /// The Zotero data directory; empty means `~/Zotero`.
    #[serde(default)]
    pub data_dir: Option<String>,
    /// The `.bib` to write; empty means the repository's `zotero/references.bib`.
    #[serde(default)]
    pub bib_path: Option<String>,
}

/// The git repositories the System page reads.
///
/// The folder is a preference, not a constant: the machine that keeps its checkout under
/// `~/code` and the one that keeps it under `D:\work` must both be able to say so without
/// rebuilding the window. Empty means the historical default, `~/dev`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitConfig {
    /// A folder, or empty for `~/dev`. A leading `~` means the user's home folder.
    #[serde(default)]
    pub root: String,
}

impl GitConfig {
    /// The folder as the window shows it: the configured one, or the default.
    #[must_use]
    pub fn label(&self) -> &str {
        let root = self.root.trim();
        if root.is_empty() { "~/dev" } else { root }
    }
}

/// The window's preferences.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct UiConfig {
    /// Which palette to draw.
    #[serde(default)]
    pub theme: Theme,
    /// The page the window opens on, by slug; empty means the overview.
    #[serde(default)]
    pub last_page: String,
    /// Which browser an app's URL opens in.
    #[serde(default)]
    pub browser: BrowserPreference,
}

/// The two palettes.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Paper.
    #[default]
    Light,
    /// Ink.
    Dark,
}

impl Theme {
    /// Whether this is the dark palette.
    #[must_use]
    pub fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }

    /// The word the settings page shows.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "claro",
            Self::Dark => "escuro",
        }
    }
}

/// Which browser an app opens in.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum BrowserPreference {
    /// Chrome when it is installed, the system default otherwise.
    #[default]
    Chrome,
    /// Whatever the OS considers the default.
    System,
}

/// The Markdown converter's preferences.
///
/// The template is stored by name, so a configuration file written by one version keeps
/// opening in the next; a template this build does not know falls back to the reading one.
#[cfg(feature = "doc")]
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DocConfig {
    /// The page template.
    #[serde(default)]
    pub template: Template,
    /// The page size.
    #[serde(default)]
    pub paper: Paper,
    /// Which way the page is turned.
    #[serde(default)]
    pub orientation: Orientation,
    /// The body size, in points.
    #[serde(default = "default_body_pt")]
    pub body: u8,
    /// The line height, as a percentage of the body size.
    #[serde(default = "default_leading_percent")]
    pub leading_percent: u16,
    /// The margin, in millimetres.
    #[serde(default = "default_margin_mm")]
    pub margin: u16,
    /// How the body is set; `None` follows the template.
    #[serde(default)]
    pub align: Option<TextAlign>,
    /// The space between two list items, in points; `None` follows the template.
    #[serde(default)]
    pub item_gap: Option<u16>,
    /// The space after a paragraph, in points; `None` follows the template.
    #[serde(default)]
    pub paragraph_gap: Option<u16>,
    /// The space before a heading, in points; `None` follows the template.
    #[serde(default)]
    pub heading_before: Option<u16>,
    /// The headings' scale, as a percentage of the template's own.
    #[serde(default = "default_scale")]
    pub heading_scale: u16,
    /// The code's scale, as a percentage of the template's own.
    #[serde(default = "default_scale")]
    pub mono_scale: u16,
    /// The link colour.
    #[serde(default)]
    pub link_colour: LinkColour,
    /// Draw a page number in the footer.
    #[serde(default = "default_true")]
    pub page_numbers: bool,
    /// Write «3 de 12»; `None` follows the template.
    #[serde(default)]
    pub page_total: Option<bool>,
    /// Draw the running header; `None` follows the template.
    #[serde(default)]
    pub header: Option<bool>,
    /// Make a link clickable in the PDF.
    #[serde(default = "default_true")]
    pub clickable_links: bool,
    /// The title the book opens on; empty takes the Markdown's front matter.
    #[serde(default)]
    pub title: String,
    /// The author the cover names; empty takes the Markdown's front matter.
    #[serde(default)]
    pub author: String,
    /// Open the output folder when the conversion finishes.
    #[serde(default)]
    pub open_after: bool,
    /// Draw the cover; `None` follows the template.
    #[serde(default)]
    pub cover: Option<bool>,
    /// Draw the contents page; `None` follows the template.
    #[serde(default)]
    pub contents: Option<bool>,
    /// Number the sections; `None` follows the template.
    #[serde(default)]
    pub numbered_sections: Option<bool>,
    /// Start every section on a new page; `None` follows the template.
    #[serde(default)]
    pub section_break: Option<bool>,
}

const fn default_leading_percent() -> u16 {
    145
}

const fn default_body_pt() -> u8 {
    11
}

const fn default_margin_mm() -> u16 {
    25
}

const fn default_scale() -> u16 {
    100
}

#[cfg(feature = "doc")]
impl Default for DocConfig {
    fn default() -> Self {
        Self::from_options(&ConvertOptions::default())
    }
}

#[cfg(feature = "doc")]
impl DocConfig {
    /// The conversion the configuration describes.
    #[must_use]
    pub fn to_options(&self) -> ConvertOptions {
        let mut flow = self.template.spec().flow;
        if let Some(cover) = self.cover {
            flow.cover = cover;
        }
        if let Some(contents) = self.contents {
            flow.contents = contents;
        }
        if let Some(numbered) = self.numbered_sections {
            flow.numbered_sections = numbered;
        }
        if let Some(section_break) = self.section_break {
            flow.section_break = section_break;
        }
        ConvertOptions {
            template: self.template,
            flow,
            paper: self.paper,
            orientation: self.orientation,
            font_size: self.body,
            leading_percent: self.leading_percent,
            margin_mm: self.margin,
            align: self.align.unwrap_or(if flow.justified {
                TextAlign::Justified
            } else {
                TextAlign::Left
            }),
            item_gap_pt: self
                .item_gap
                .unwrap_or_else(|| self.template.spec().typeface.item_pt.round() as u16),
            paragraph_gap_pt: self
                .paragraph_gap
                .unwrap_or_else(|| self.template.spec().typeface.para_pt.round() as u16),
            heading_before_pt: self
                .heading_before
                .unwrap_or_else(|| self.template.spec().typeface.h2_before.round() as u16),
            heading_scale_percent: self.heading_scale,
            mono_scale_percent: self.mono_scale,
            link_colour: self.link_colour,
            page_numbers: self.page_numbers,
            page_number_total: self.page_total.unwrap_or(false),
            running_header: self.header.unwrap_or(false),
            clickable_links: self.clickable_links,
            title: self.title.clone(),
            author: self.author.clone(),
            open_after: self.open_after,
        }
    }

    /// The configuration a conversion leaves behind.
    #[must_use]
    pub fn from_options(options: &ConvertOptions) -> Self {
        Self {
            template: options.template,
            paper: options.paper,
            orientation: options.orientation,
            body: options.font_size,
            leading_percent: options.leading_percent,
            margin: options.margin_mm,
            heading_scale: options.heading_scale_percent,
            mono_scale: options.mono_scale_percent,
            link_colour: options.link_colour,
            page_numbers: options.page_numbers,
            page_total: Some(options.page_number_total),
            header: Some(options.running_header),
            clickable_links: options.clickable_links,
            title: options.title.clone(),
            author: options.author.clone(),
            open_after: options.open_after,
            cover: Some(options.flow.cover),
            contents: Some(options.flow.contents),
            numbered_sections: Some(options.flow.numbered_sections),
            section_break: Some(options.flow.section_break),
            align: Some(options.align),
            item_gap: Some(options.item_gap_pt),
            paragraph_gap: Some(options.paragraph_gap_pt),
            heading_before: Some(options.heading_before_pt),
        }
    }
}

/// The prompt a fresh installation starts with.
///
/// It is only written into a *new* `config.toml`; an existing file is never rewritten, so
/// editing this does not change what an install already has.
#[must_use]
pub fn default_system_prompt() -> String {
    "You are the local assistant of a desktop application for documents, downloads and the \
     machine they live on. The model runs on this machine through Ollama. Tools for this \
     machine are available, and every call is a proposal the person must approve before it \
     runs: never invent a result, and say plainly when an answer depends on something you \
     cannot see. Never invent identifiers, ports or statuses."
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_config_without_the_new_tables_still_parses() {
        let old = r#"{
            "ollama": {"host": "http://127.0.0.1:11434", "model": "llama3.2", "stream": true},
            "sessions": {"dir": "C:\\Users\\me\\sessions"},
            "prompts": {"system": "be brief"}
        }"#;
        let config: AppConfig = serde_json::from_str(old).expect("an old config");
        assert_eq!(config.ollama.model, "llama3.2");
        assert_eq!(config.ui.theme, Theme::Light);
        assert_eq!(config.zotero.data_dir, None);
        // A file written before the git table existed keeps the historical default.
        assert_eq!(config.git.root, "");
        assert_eq!(config.git.label(), "~/dev");
        // A file written before the converter had templates opens on Fólio.
        #[cfg(feature = "doc")]
        {
            assert_eq!(config.doc.template, Template::Folio);
            assert_eq!(config.doc.paper, Paper::A4);
            assert_eq!(config.doc.body, 11);
        }
    }

    #[test]
    fn a_minimal_config_is_a_config() {
        let config: AppConfig = serde_json::from_str("{}").expect("an empty object");
        assert_eq!(config.ollama.host, "http://127.0.0.1:11434");
        assert!(!config.ollama.allow_remote);
    }

    #[test]
    fn the_round_trip_keeps_the_theme() {
        let mut config = AppConfig::default();
        config.ui.theme = Theme::Dark;
        config.ui.last_page = "apps".to_owned();
        let text = serde_json::to_string(&config).expect("serialise");
        let back: AppConfig = serde_json::from_str(&text).expect("parse");
        assert_eq!(back.ui.theme, Theme::Dark);
        assert_eq!(back.ui.last_page, "apps");
    }

    #[test]
    fn the_git_root_round_trips_and_empty_means_the_default() {
        let mut config = AppConfig::default();
        config.git.root = "D:\\work".to_owned();
        let text = serde_json::to_string(&config).expect("serialise");
        let back: AppConfig = serde_json::from_str(&text).expect("parse");
        assert_eq!(back.git.root, "D:\\work");
        assert_eq!(back.git.label(), "D:\\work");
        config.git.root = "  ".to_owned();
        assert_eq!(config.git.label(), "~/dev");
    }

    #[cfg(feature = "doc")]
    #[test]
    fn the_document_choice_round_trips_through_the_file() {
        let config = AppConfig {
            doc: DocConfig::from_options(&ConvertOptions::for_template(Template::Report)),
            ..AppConfig::default()
        };
        let text = serde_json::to_string(&config).expect("serialise");
        assert!(text.contains("\"template\":\"report\""), "{text}");
        let back: AppConfig = serde_json::from_str(&text).expect("parse");
        assert_eq!(back.doc.template, Template::Report);
        assert_eq!(back.doc.body, 10, "the report's body size is kept");
        assert_eq!(back.doc.margin, 22);
        assert!(back.doc.page_numbers);
    }

    #[cfg(feature = "doc")]
    #[test]
    fn the_alignment_and_the_three_gaps_round_trip() {
        let mut options = ConvertOptions::for_template(Template::Report);
        options.align = TextAlign::Center;
        options.item_gap_pt = 7;
        options.paragraph_gap_pt = 9;
        options.heading_before_pt = 21;
        let config = AppConfig {
            doc: DocConfig::from_options(&options),
            ..AppConfig::default()
        };
        let text = serde_json::to_string(&config).expect("serialise");
        let back: AppConfig = serde_json::from_str(&text).expect("parse");
        assert_eq!(back.doc.align, Some(TextAlign::Center));
        assert_eq!(back.doc.item_gap, Some(7));
        assert_eq!(back.doc.paragraph_gap, Some(9));
        assert_eq!(back.doc.heading_before, Some(21));
        let again = back.doc.to_options();
        assert_eq!(again.align, TextAlign::Center);
        assert_eq!(again.item_gap_pt, 7);
        assert_eq!(again.paragraph_gap_pt, 9);
        assert_eq!(again.heading_before_pt, 21);
    }

    #[cfg(feature = "doc")]
    #[test]
    fn a_document_with_no_alignment_follows_its_template_not_the_enum_default() {
        // A file written before these keys existed has none of them. The template decides:
        // Fólio justifies, and falling back to `TextAlign::default()` would silently set
        // every reading document ragged.
        let folio: AppConfig =
            serde_json::from_str("{\"doc\":{\"template\":\"folio\"}}").expect("a folio config");
        assert_eq!(folio.doc.align, None);
        assert_eq!(folio.doc.to_options().align, TextAlign::Justified);
        let report: AppConfig =
            serde_json::from_str("{\"doc\":{\"template\":\"report\"}}").expect("a report config");
        assert_eq!(report.doc.to_options().align, TextAlign::Left);
        // And the gaps come from the template's own numbers.
        let options = folio.doc.to_options();
        assert_eq!(options.item_gap_pt, 3);
        assert_eq!(options.paragraph_gap_pt, 6);
        assert_eq!(options.heading_before_pt, 18);
    }

    #[cfg(feature = "doc")]
    #[test]
    fn the_options_a_config_describes_carry_its_flow() {
        let doc = DocConfig {
            template: Template::Report,
            cover: None,
            contents: None,
            numbered_sections: None,
            section_break: None,
            ..DocConfig::default()
        };
        let options = doc.to_options();
        assert_eq!(options.template, Template::Report);
        assert!(options.flow.cover, "the report brings its cover back");
        assert!(options.flow.contents);
    }
}
