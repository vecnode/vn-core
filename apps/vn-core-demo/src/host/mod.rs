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

pub mod bib;
pub mod bibscan;
pub mod browser;
pub mod connectivity;
pub mod dependencies;
pub mod docproc;
pub mod downloads;
pub mod git;
pub mod github;
pub mod library;
pub mod media;
pub mod net;
pub mod ollama;
pub mod paths;
pub mod peripherals;
pub mod reader;
pub mod runner;
pub mod sessions;
pub mod store;
pub mod sys;
pub mod tools;
