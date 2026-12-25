//! The product-specific interface for VST Craft Installer.
//!
//! This crate is the upstream home of the installer's visual composition: its rack
//! layout, product theme, controls and dialogs. It draws borrowed view data and returns
//! owned intents; it never reads the machine, downloads a release or decides whether an
//! installation is allowed. Those things remain in the installer.
//!
//! This release establishes the package and the boundary in `docs/INSTALLER-UI.md`. It
//! deliberately exposes no renderer yet: Phase 3 adds the view and action types with the
//! first real surface, so their shape comes from a consumer rather than from a guess.
//!
//! The generic suite kit remains `vn-ui`. Nothing about DAWs, plug-in suites or VST
//! Craft belongs in `vn-ui`, `vn-shell` or `vn-core`.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
