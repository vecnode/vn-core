//! The product-specific interface for VST Craft Installer.
//!
//! This crate is the upstream home of the installer's visual composition: its rack
//! layout, product theme, controls and dialogs. It draws borrowed view data and returns
//! owned intents; it never reads the machine, downloads a release or decides whether an
//! installation is allowed. Those things remain in the installer.
//!
//! The interface is driven by borrowed display data and returns owned [`Intent`] values;
//! it never reads the machine, downloads a release or decides whether an installation is
//! allowed. The dependency and ownership boundary is in `docs/INSTALLER-UI.md`.
//!
//! The generic suite kit remains `vn-ui`. Nothing about DAWs, plug-in suites or VST
//! Craft belongs in `vn-ui`, `vn-shell` or `vn-core`.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::HashMap;

mod action;
mod rack;
mod ui;
mod view;

pub use action::{FolderSlot, Intent, ThemeChoice};
pub use ui::{ButtonKind, Icon};
pub use view::{
    ActionButton, BannerActionStyle, BannerActionView, BannerTone, BannerView, CatalogView, DawOverlay,
    FolderRow, FoldersView, InstallOverlay, InstallSuiteRow, InstallerView, JobView, LogLine, OverlayView,
    PluginView, PreviewView, RemoveDataView, RemoveOverlay, SetupOverlay, SidebarView, StatusTone,
    StatusView, SuiteView,
};

/// The installer interface's state for one window.
///
/// It owns only transient presentation state: what is selected, what the browser search
/// contains, which drawer is open, and the local choices of a dialog. Installed state,
/// catalogue data, jobs and saved preferences stay in the installer.
#[derive(Debug, Default)]
pub struct InstallerUi {
    selected_suite: Option<String>,
    selected_plugins: HashMap<String, String>,
    plugin_query: String,
    scroll_plugin_into_view: bool,
    focus_plugin: Option<String>,
    search_was_focused: bool,
    folders_open: bool,
    setup_desktop: bool,
    remove_key: Option<String>,
    remove_delete_data: bool,
}

impl InstallerUi {
    /// Create an interface state with its default selections and closed drawers.
    pub fn new() -> Self {
        Self {
            setup_desktop: true,
            ..Self::default()
        }
    }

    /// Install the installer's typeface and both app appearances into `egui`.
    pub fn configure(ctx: &egui::Context) {
        ui::configure(ctx);
    }

    /// Set whether the install-folder drawer starts open.
    ///
    /// Used by the installer to pin a design-review capture to that state.
    pub fn set_folders_open(&mut self, open: bool) {
        self.folders_open = open;
    }

    /// Whether the install-folder drawer is currently open.
    pub fn folders_open(&self) -> bool {
        self.folders_open
    }

    /// The suite currently selected in the sidebar.
    pub fn selected_suite_id(&self) -> Option<&str> {
        self.selected_suite.as_deref()
    }

    /// The plug-in currently selected for a suite.
    pub fn selected_plugin_name(&self, suite_id: &str) -> Option<&str> {
        self.selected_plugins.get(suite_id).map(String::as_str)
    }

    /// The current text in the plug-in browser's search field.
    pub fn plugin_query(&self) -> &str {
        &self.plugin_query
    }

    /// The names of the plug-ins in `suite` that match the current search.
    pub fn visible_plugin_names<'a>(&self, suite: &'a SuiteView) -> Vec<&'a str> {
        self.visible_plugins(suite)
            .into_iter()
            .map(|plugin| plugin.name.as_str())
            .collect()
    }

    /// Draw the whole interface and append its requests to `intents`.
    ///
    /// This is the crate's only drawing entry point. The installer supplies borrowed display
    /// data for the frame and applies the returned intents after drawing.
    pub fn show(&mut self, ui: &mut egui::Ui, view: &InstallerView, intents: &mut Vec<Intent>) {
        rack::show(self, ui, view, intents);
    }

    /// Keep the selected suite and plug-in pointing at entries that exist in the catalogue.
    ///
    /// `requested_*` are development capture hints supplied by the installer; normal launches
    /// pass `None`. Public so the installer can restore selection after loading a catalogue
    /// without duplicating the selection rules.
    pub fn ensure_selection(
        &mut self,
        catalog: &CatalogView,
        requested_suite: Option<&str>,
        requested_plugin: Option<&str>,
    ) {
        if let Some(requested) = requested_suite
            && catalog.suites.iter().any(|suite| suite.id == requested)
        {
            self.selected_suite = Some(requested.to_owned());
        }
        let suite_has_plugins = |suite: &SuiteView| !suite.plugins.is_empty();
        let current_ok = self
            .selected_suite
            .as_deref()
            .and_then(|id| catalog.suites.iter().find(|suite| suite.id == id))
            .filter(|suite| suite_has_plugins(suite));
        let suite_id = current_ok
            .map(|suite| suite.id.clone())
            .or_else(|| {
                catalog
                    .suites
                    .iter()
                    .find(|suite| suite.id == "breakers" && suite_has_plugins(suite))
                    .map(|suite| suite.id.clone())
            })
            .or_else(|| {
                catalog
                    .suites
                    .iter()
                    .find(|suite| suite_has_plugins(suite))
                    .or_else(|| catalog.suites.first())
                    .map(|suite| suite.id.clone())
            });
        self.selected_suite = suite_id.clone();

        let Some(suite_id) = suite_id else {
            return;
        };
        let Some(suite) = catalog.suites.iter().find(|suite| suite.id == suite_id) else {
            return;
        };
        let names = || suite.plugins.iter().map(|plugin| plugin.name.as_str());
        let chosen = self
            .selected_plugins
            .get(&suite_id)
            .filter(|name| names().any(|existing| existing == name.as_str()))
            .cloned()
            .or_else(|| {
                suite
                    .default_plugin
                    .as_deref()
                    .filter(|name| names().any(|existing| existing == *name))
                    .map(str::to_owned)
            })
            .or_else(|| names().next().map(str::to_owned));
        if let Some(name) = chosen {
            self.selected_plugins.insert(suite_id.clone(), name);
        }
        if let Some(requested) = requested_plugin
            && suite.plugins.iter().any(|plugin| plugin.name == requested)
        {
            self.selected_plugins.insert(suite_id, requested.to_owned());
        }
    }

    fn select_suite(&mut self, suite_id: &str, catalog: &CatalogView) {
        if self.selected_suite.as_deref() == Some(suite_id) {
            return;
        }
        self.selected_suite = Some(suite_id.to_owned());
        self.plugin_query.clear();
        self.focus_plugin = None;
        self.ensure_selection(catalog, None, None);
        self.scroll_plugin_into_view = true;
    }

    fn select_plugin(&mut self, suite_id: &str, name: &str, scroll: bool) {
        if self.selected_plugins.get(suite_id).map(String::as_str) == Some(name) {
            return;
        }
        self.selected_plugins.insert(suite_id.to_owned(), name.to_owned());
        if scroll {
            self.scroll_plugin_into_view = true;
        }
    }

    fn visible_plugins<'a>(&self, suite: &'a SuiteView) -> Vec<&'a PluginView> {
        let query = self.plugin_query.trim().to_lowercase();
        let terms: Vec<&str> = query.split_whitespace().collect();
        suite
            .plugins
            .iter()
            .filter(|plugin| {
                if terms.is_empty() {
                    return true;
                }
                let haystack = format!(
                    "{} {} {} {}",
                    plugin.name,
                    plugin.series.as_deref().unwrap_or(""),
                    plugin.role,
                    plugin.description
                )
                .to_lowercase();
                terms.iter().all(|term| haystack.contains(term))
            })
            .collect()
    }

    fn selected_plugin<'a>(&self, suite: &'a SuiteView) -> Option<&'a PluginView> {
        let name = self.selected_plugins.get(&suite.id)?;
        suite.plugins.iter().find(|plugin| &plugin.name == name)
    }

    fn selected_suite<'a>(&self, catalog: &'a CatalogView) -> Option<&'a SuiteView> {
        catalog
            .suites
            .iter()
            .find(|suite| Some(suite.id.as_str()) == self.selected_suite.as_deref())
    }
}
