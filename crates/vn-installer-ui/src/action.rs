//! Things the interface can ask the installer to do.

/// The light or dark appearance the person picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeChoice {
    /// The light appearance.
    Light,
    /// The dark appearance.
    Dark,
}

/// One of the three install-folder slots the footer can edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderSlot {
    /// VST3 plug-ins.
    Vst3,
    /// CLAP plug-ins.
    Clap,
    /// User guides.
    Guides,
}

impl FolderSlot {
    /// Every slot, in the order the folder drawer presents them.
    pub const ALL: [Self; 3] = [Self::Vst3, Self::Clap, Self::Guides];

    /// The short label the interface gives this slot.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Vst3 => "VST3",
            Self::Clap => "CLAP",
            Self::Guides => "User guides",
        }
    }
}

/// One request from the interface, applied by the installer after the frame is drawn.
///
/// These are requests, not authorization. The installer checks each one against its current
/// state and decides whether any work follows. In particular, [`Self::RequestInstall`] opens
/// the installer-owned confirmation step; it never starts a download itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intent {
    /// Refresh the release catalogue.
    RefreshCatalog,
    /// Ask for installation or update of these suite ids.
    RequestInstall {
        /// The suites the person asked to install, update or reinstall.
        suites: Vec<String>,
    },
    /// Ask to open the removal prompt for this suite.
    RequestRemove {
        /// The suite whose prompt should open.
        suite: String,
    },
    /// Confirm the currently presented installation prompt.
    ConfirmInstall,
    /// Dismiss the currently presented installation prompt.
    CancelInstall,
    /// Run the operation after the running-DAW warning was accepted.
    ConfirmWithDaw,
    /// Dismiss the running-DAW warning.
    CancelWithDaw,
    /// Confirm the removal prompt.
    RemoveConfirmed {
        /// Whether the person also asked to delete the suite's saved files.
        delete_data: bool,
    },
    /// Dismiss the removal prompt.
    RemoveCancelled,
    /// Ask the installer to open one of the saved-data folders listed in the removal prompt.
    OpenSavedData {
        /// The index of the folder in the removal view's data list.
        index: usize,
    },
    /// Accept the installer self-install or move offer.
    SetupAccept {
        /// Whether the Windows self-install should also add a desktop shortcut.
        desktop: bool,
    },
    /// Open the already-installed copy described by the setup prompt.
    SetupOpenInstalled,
    /// Hide the setup prompt for now.
    SetupLater,
    /// Show the setup prompt again.
    SetupShow,
    /// Stop offering this copy's setup.
    SetupDismiss,
    /// Start installing the available installer update.
    SelfUpdate,
    /// Switch to the selected appearance; the installer persists the choice.
    SetTheme(ThemeChoice),
    /// Open the user guides for this suite.
    OpenUserGuides {
        /// The suite whose guides should open.
        suite: String,
    },
    /// Choose a different folder for this slot.
    PickFolder {
        /// The slot being changed.
        slot: FolderSlot,
    },
    /// Return a folder slot to the platform's standard folder.
    ResetFolder {
        /// The slot being reset.
        slot: FolderSlot,
    },
    /// Copy the current folder path for this slot to the clipboard.
    CopyPath {
        /// The slot whose path should be copied.
        slot: FolderSlot,
    },
    /// Open the current folder for this slot.
    OpenFolder {
        /// The slot whose folder should open.
        slot: FolderSlot,
    },
    /// Clear the activity log.
    ClearLog,
    /// Dismiss the preferences error currently displayed.
    DismissSettingsError,
    /// Ask the installer to stop the running job.
    CancelJob,
    /// Open an external address from a banner.
    OpenUrl {
        /// The URL supplied by the installer, never constructed by the interface.
        url: String,
    },
    /// Ask the installer to start loading this embedded preview.
    PreviewRequested {
        /// The preview's stable file name from the catalogue view.
        name: String,
    },
}
