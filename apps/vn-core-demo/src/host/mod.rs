//! The machine half of the application.
//!
//! Everything that reads a file, starts a program or opens a socket lives here, so a page
//! never does: the pages draw a [`crate::world::World`] and return
//! [`crate::action::Action`]s, and the worker turns those into calls on this module.
//!
//! What the suite already owns is called, not copied. The process runner, the atomic write,
//! the folder policy, the git client, the system snapshot, the PDF reader, the document
//! engine, the media formats, the strict fetch and the model-server client are all crates;
//! what is left here is this product's policy — which file a person may open, which address a
//! pasted link may reach, which folder the converted PDFs go in.
//!
//! A module that needs a capability is compiled only when that capability is: the module list
//! below is the same feature gates the screens use, so a lean build has neither the screen nor
//! the code behind it.

pub mod browser;
pub mod dependencies;
pub mod git;
pub mod library;
pub mod paths;
pub mod runner;
pub mod store;

#[cfg(feature = "doc")]
pub mod bib;
#[cfg(feature = "doc")]
pub mod bibscan;
#[cfg(feature = "doc")]
pub mod docproc;

#[cfg(feature = "net")]
pub mod connectivity;
#[cfg(feature = "net")]
pub mod downloads;
#[cfg(feature = "net")]
pub mod github;
#[cfg(feature = "net")]
pub mod media;
#[cfg(feature = "net")]
pub mod net;
#[cfg(feature = "net")]
pub mod ollama;
#[cfg(feature = "net")]
pub mod sessions;
#[cfg(feature = "net")]
pub mod tools;

#[cfg(feature = "audio")]
pub mod helm;
#[cfg(feature = "audio")]
pub mod patches;

#[cfg(feature = "pdf")]
pub mod reader;

#[cfg(feature = "sys")]
pub mod peripherals;
#[cfg(feature = "sys")]
pub mod sys;
