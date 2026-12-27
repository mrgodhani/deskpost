//! Everything that talks to mail servers: provider presets, IMAP, SMTP, OAuth
//! sign-in, message parsing and building, one-click unsubscribe and remote
//! images. See docs/architecture.md for how it fits with the other crates.
//!
//! Errors are `AppError` with a stable `code`. They never repeat what a server
//! said, because that text can contain addresses, tokens or message content.

mod authres;
mod compose;
mod errors;
mod folders;
mod imap;
pub mod oauth;
mod parse;
mod presets;
mod smtp;
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod testing;
mod tls;
mod web;

pub use compose::{
    ComposeInput, OutgoingAttachment, ReplySource, compose, load_attachments, quoted_original,
};
pub use errors::Consequence;
pub use folders::{RemoteFolder, server_saves_sent_copy, vanished_uid_means_deleted};
pub use imap::{FolderStatus, ImapSession, RENUMBERED};
pub use parse::{ParsedMessage, parse_message};
pub use presets::{preset_for, presets, provider_for_email};
pub use smtp::send;
pub use web::{fetch_remote_image, unsubscribe_one_click};

use log as _;
use sortwren_core::model::{
    Account, CheckResult, ConnectionReport, MailProvider, Secret, ServerConfig,
};

/// How to sign in to a mail server.
#[derive(Debug, Clone)]
pub enum Credential {
    /// An account password or app password.
    Password(Secret),
    /// An OAuth access token, sent with XOAUTH2.
    Bearer(Secret),
}

/// Where and as whom to connect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub username: String,
    pub imap: ServerConfig,
    pub smtp: ServerConfig,
}

impl From<&Account> for Endpoint {
    fn from(account: &Account) -> Self {
        // iCloud wants the full address for SMTP. The IMAP side shortens it.
        let short_icloud_name =
            account.provider == MailProvider::Icloud && !account.username.contains('@');
        let username = if short_icloud_name || account.username.trim().is_empty() {
            &account.email
        } else {
            &account.username
        };
        Self {
            username: username.trim().to_owned(),
            imap: account.imap.clone(),
            smtp: account.smtp.clone(),
        }
    }
}

/// Signs in to both servers and reports on each. Nothing is changed or sent.
pub async fn test_connection(endpoint: &Endpoint, credential: &Credential) -> ConnectionReport {
    test_connection_with(endpoint, credential, &tls::Trust::default()).await
}

async fn test_connection_with(
    endpoint: &Endpoint,
    credential: &Credential,
    trust: &tls::Trust,
) -> ConnectionReport {
    let imap = async {
        let session = ImapSession::connect_with(endpoint, credential, trust).await?;
        session.logout().await;
        Ok(format!(
            "Signed in to {} to receive mail.",
            endpoint.imap.host
        ))
    };
    let smtp = async {
        smtp::check(endpoint, credential, trust).await?;
        Ok(format!("Signed in to {} to send mail.", endpoint.smtp.host))
    };
    let (imap, smtp) = tokio::join!(imap, smtp);
    ConnectionReport {
        imap: check_result(imap),
        smtp: check_result(smtp),
    }
}

fn check_result(result: Result<String, sortwren_core::model::AppError>) -> CheckResult {
    match result {
        Ok(message) => CheckResult { ok: true, message },
        Err(error) => CheckResult {
            ok: false,
            message: error.message,
        },
    }
}
