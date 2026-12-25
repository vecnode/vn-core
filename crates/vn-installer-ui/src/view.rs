//! Borrowed display data for one frame of the installer interface.
//!
//! The values here have already been resolved by the installer: labels, versions, paths,
//! availability and policy decisions are display text, not domain objects. The interface
//! never interprets an empty list as loading or decides whether an operation is allowed.

use egui::TextureHandle;

use crate::{ButtonKind, Icon};

/// A button and the intent it asks the installer to handle.
#[derive(Clone, Debug)]
pub struct ActionButton {
    /// Caption drawn on the button.
    pub label: String,
    /// Optional leading icon.
    pub icon: Option<Icon>,
    /// Visual weight.
    pub kind: ButtonKind,
    /// Whether the button can be pressed this frame.
    pub enabled: bool,
    /// The request emitted when pressed.
    pub intent: Intent,
}

use crate::Intent;

/// The visual tone of a suite status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusTone {
    /// New or update-available work.
    Accent,
    /// Installed and current.
    Green,
    /// Unavailable or with missing files.
    Error,
}

/// Resolved status text for one suite.
#[derive(Clone, Debug)]
pub struct StatusView {
    /// Short text in the sidebar.
    pub short: String,
    /// Longer hover explanation.
    pub label: String,
    /// The colour family for the short text.
    pub tone: StatusTone,
}

/// A plug-in shown in the browser and detail pane.
#[derive(Clone, Debug)]
pub struct PluginView {
    /// Stable name, used for selection and search.
    pub name: String,
    /// Optional series group heading.
    pub series: Option<String>,
    /// Short editorial role, empty when no bundled copy exists.
    pub role: String,
    /// Longer editorial description, empty when no bundled copy exists.
    pub description: String,
    /// Embedded preview file name, if this plug-in has one.
    pub preview: Option<String>,
    /// Pre-resolved specification chips such as formats, platforms and guide availability.
    pub specs: Vec<String>,
}

/// One suite and everything the browser needs to draw it.
#[derive(Clone)]
pub struct SuiteView {
    /// Stable id used by intents.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Suite description.
    pub description: String,
    /// Plug-ins built for this machine's platform.
    pub plugins: Vec<PluginView>,
    /// The plug-in selected first when the person has no remembered choice.
    pub default_plugin: Option<String>,
    /// Pre-resolved facts for the row under the suite header.
    pub facts: Vec<String>,
    /// Resolved status.
    pub status: StatusView,
    /// Header buttons, in visual order.
    pub actions: Vec<ActionButton>,
    /// Emblem for the light appearance.
    pub emblem_light: Option<TextureHandle>,
    /// Emblem for the dark appearance.
    pub emblem_dark: Option<TextureHandle>,
}

impl SuiteView {
    pub(crate) fn emblem(&self, dark: bool) -> Option<&TextureHandle> {
        if dark {
            self.emblem_dark.as_ref()
        } else {
            self.emblem_light.as_ref()
        }
    }
}

/// The release catalogue currently on screen.
#[derive(Clone)]
pub struct CatalogView {
    /// Release tag, such as `v0.3.0`.
    pub tag: String,
    /// Release date already formatted for the hover text.
    pub released: String,
    /// Today's date already formatted for the top bar.
    pub today: String,
    /// Suites in catalogue order.
    pub suites: Vec<SuiteView>,
}

/// Summary and batch actions at the top of the sidebar.
#[derive(Clone, Debug)]
pub struct SidebarView {
    /// The sentence below "Plugin library".
    pub summary: String,
    /// "Update all", when at least one update is available.
    pub update_all: Option<ActionButton>,
    /// "Install all new", when at least one new suite is available.
    pub install_new: Option<ActionButton>,
}

/// One finished or failed line in the activity log.
#[derive(Clone, Debug)]
pub struct LogLine {
    /// Whether the line describes a successful step.
    pub ok: bool,
    /// The line itself.
    pub text: String,
}

/// The currently running job, if any.
#[derive(Clone, Debug)]
pub struct JobView {
    /// Job title.
    pub title: String,
    /// Current step text, possibly empty.
    pub step: String,
    /// Bytes downloaded and total bytes, while a download is in progress.
    pub downloaded: Option<(u64, u64)>,
}

/// One install-folder row in the footer drawer.
#[derive(Clone, Debug)]
pub struct FolderRow {
    /// The slot this row edits.
    pub slot: FolderSlot,
    /// The current folder, formatted for display.
    pub path: String,
    /// The platform's standard folder for this slot, formatted for display.
    pub standard: String,
    /// Whether the current folder is the platform standard.
    pub is_standard: bool,
    /// Whether the current folder exists on disk.
    pub exists: bool,
    /// Whether "Copied!" should be shown instead of "Copy path".
    pub just_copied: bool,
}

use crate::FolderSlot;

/// The install-folder drawer's data.
#[derive(Clone, Debug)]
pub struct FoldersView {
    /// Rows in display order.
    pub rows: Vec<FolderRow>,
    /// Whether either plug-in folder differs from the standard.
    pub custom_plugins: bool,
}

/// A loaded or failed embedded plug-in preview.
#[derive(Clone)]
pub struct PreviewView {
    /// The preview's stable file name.
    pub name: String,
    /// The uploaded texture, when decoding succeeded.
    pub texture: Option<TextureHandle>,
    /// The decode failure, when decoding failed.
    pub error: Option<String>,
}

/// A banner's emphasis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerTone {
    /// Informational.
    Info,
    /// Warning.
    Warning,
    /// Error.
    Error,
    /// A small, unframed note.
    Note,
}

/// How a banner action is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerActionStyle {
    /// A normal button.
    Button,
    /// A small inline button.
    Small,
    /// A close chip pinned to the banner's right edge.
    Close,
    /// A hyperlink-styled action.
    Link,
}

/// One action attached to a banner.
#[derive(Clone, Debug)]
pub struct BannerActionView {
    /// Button or link label.
    pub label: String,
    /// Presentation style.
    pub style: BannerActionStyle,
    /// Whether the action can be pressed.
    pub enabled: bool,
    /// Request emitted when pressed.
    pub intent: Intent,
}

/// A resolved banner shown above the page content.
#[derive(Clone, Debug)]
pub struct BannerView {
    /// Visual tone.
    pub tone: BannerTone,
    /// Banner text.
    pub text: String,
    /// Actions in display order.
    pub actions: Vec<BannerActionView>,
}

/// One suite row in the install-confirmation card list.
#[derive(Clone)]
pub struct InstallSuiteRow {
    /// Display name.
    pub name: String,
    /// Number of plug-ins for this platform, already pluralised for display.
    pub plugins_label: String,
    /// Optional emblem for the current appearance.
    pub emblem: Option<TextureHandle>,
}

/// The installer's explicit install/update/reinstall confirmation.
#[derive(Clone)]
pub struct InstallOverlay {
    /// Eyebrow above the title.
    pub eyebrow: String,
    /// Dialog title.
    pub title: String,
    /// Main explanation.
    pub description: String,
    /// Summary line of counts, formats and download size.
    pub details: String,
    /// Caption on the confirmation button.
    pub confirm_label: String,
    /// Suites included in the operation.
    pub rows: Vec<InstallSuiteRow>,
    /// Sentence about where new installs go.
    pub location: String,
}

/// The installer self-install or move-to-Applications prompt.
#[derive(Clone, Debug)]
pub struct SetupOverlay {
    /// Dialog heading.
    pub title: String,
    /// Main paragraphs.
    pub paragraphs: Vec<String>,
    /// Small, weaker notes below the paragraphs.
    pub notes: Vec<String>,
    /// An error left by a previous attempt, if any.
    pub error: Option<String>,
    /// Whether an operation is running and accepts must wait.
    pub busy: bool,
    /// Caption for the accept button; `None` means there is nothing to accept.
    pub accept_label: Option<String>,
    /// Whether to offer the Windows desktop-shortcut checkbox.
    pub show_desktop_checkbox: bool,
    /// Whether to offer opening an already-installed copy.
    pub open_installed: bool,
}

/// One saved-data folder listed in the removal prompt.
#[derive(Clone, Debug)]
pub struct RemoveDataView {
    /// Folder path formatted for display.
    pub path: String,
    /// Folder size in bytes.
    pub size: u64,
}

/// The suite-removal prompt.
#[derive(Clone, Debug)]
pub struct RemoveOverlay {
    /// Stable key used to reset the local checkbox when the prompt changes.
    pub key: String,
    /// Suite display name.
    pub name: String,
    /// Whether plug-ins are installed and will be uninstalled.
    pub plugins: bool,
    /// Saved-data folders offered for deletion or opening.
    pub data: Vec<RemoveDataView>,
}

/// The warning shown when a DAW is running.
#[derive(Clone, Debug)]
pub struct DawOverlay {
    /// Heading, naming the running applications.
    pub title: String,
    /// Caption on the button that proceeds anyway.
    pub confirm_label: String,
}

/// The one app-owned prompt currently shown above the installer.
#[derive(Clone)]
pub enum OverlayView {
    /// Install/update/reinstall confirmation.
    Install(InstallOverlay),
    /// Installer self-install or move offer.
    Setup(SetupOverlay),
    /// Suite removal prompt.
    Remove(RemoveOverlay),
    /// A running DAW needs acknowledgement first.
    Daw(DawOverlay),
}

/// Everything the interface needs to draw one frame.
#[derive(Clone)]
pub struct InstallerView {
    /// Installer version without a leading `v`.
    pub version: String,
    /// Application icon texture in the sidebar.
    pub app_icon: Option<TextureHandle>,
    /// Company wordmark for the current appearance.
    pub company_logo: Option<TextureHandle>,
    /// The release catalogue, once loaded.
    pub catalog: Option<CatalogView>,
    /// Sidebar summary and batch actions.
    pub sidebar: SidebarView,
    /// Whether a catalogue request is in flight.
    pub loading: bool,
    /// Whether a plug-in scan is in flight.
    pub scanning: bool,
    /// The active job, if any.
    pub job: Option<JobView>,
    /// Activity log lines in order.
    pub log: Vec<LogLine>,
    /// Footer error from the installer-update check, if any.
    pub self_update_error: Option<String>,
    /// Banners in display order.
    pub banners: Vec<BannerView>,
    /// The install-folder drawer, when both standard and configured folders resolved.
    pub folders: Option<FoldersView>,
    /// Loaded or failed previews by file name.
    pub previews: Vec<PreviewView>,
    /// App-owned overlays in display order.
    pub overlays: Vec<OverlayView>,
}
