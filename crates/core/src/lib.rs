//! Shared model, local store and local sorting rules for Sortwren.
//! This crate never touches the network.

// Lets tests in here share the made-up mail of the tests outside.
#[cfg(test)]
extern crate self as sortwren_core;

mod error;
pub mod model;
mod sanitize;
mod search;
mod sorter;
mod store;
mod text;

pub use sanitize::MAIL_CSP;
pub use store::{
    DatabaseFile, FileId, FileKey, IngestReport, Part, Reading, Remains, ReplyContext, Store,
    UnsubscribeTarget,
};
