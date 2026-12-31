//! Shared model, local store and local sorting rules for Sortwren.
//! This crate never touches the network.

// Lets tests in here share the made-up mail of the tests outside.
#[cfg(test)]
extern crate self as sortwren_core;

mod error;
pub mod model;
mod reply;
mod sanitize;
mod search;
mod sorter;
mod store;
mod text;

pub use reply::{Reply, ReplyKind, reply};
pub use sanitize::MAIL_CSP;
pub use store::{
    AGENT_LIMITS, AgentLimits, DatabaseFile, FOLDER_CHANGED, FOLDER_CHANGED_TEXT, FileId, FileKey,
    IngestReport, LookedAt, Part, Reading, Remains, ReplyContext, SNIPPET_FROM, Store,
    UnsubscribeTarget,
};
