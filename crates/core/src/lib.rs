//! Shared model, local store and local sorting rules for Sortwren.
//! This crate never touches the network.

mod error;
pub mod model;
mod sanitize;
mod search;
mod sorter;
mod store;
mod text;

pub use sanitize::MAIL_CSP;
pub use store::{
    DatabaseFile, FileId, FileKey, IngestReport, Part, Reading, ReplyContext, Store,
    UnsubscribeTarget,
};
