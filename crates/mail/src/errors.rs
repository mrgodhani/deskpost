//! Turns failures into messages a person can act on. Text from a server is
//! only ever inspected here, never passed on.

use sortwren_core::model::{AppError, MailProvider};

use crate::presets::provider_for_host;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Service {
    Imap,
    Smtp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SignIn {
    Password,
    Oauth,
}

/// What a failure means for what was asked of the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consequence {
    /// The network did not lead to a server, so nothing was carried out.
    NotReached,
    /// No mail bridge is running on this computer. Nothing was carried out.
    NoBridge,
    /// The server was reached and then went silent. What was asked of it may
    /// have been carried out.
    NoAnswer,
    /// The server takes nothing at the moment.
    Busy,
    /// The password or token is no good.
    SignInRefused,
    /// Anything else. Trying the same again leads to the same.
    Refused,
}

impl Consequence {
    /// The one place that reads the codes of this crate for their meaning.
    pub fn of(error: &AppError) -> Self {
        match error.code.as_str() {
            "cannot_connect" | "unknown_host" | "sign_in_unreachable" => Self::NotReached,
            "bridge_not_running" => Self::NoBridge,
            "timeout" | "connection_lost" | "delivery_uncertain" => Self::NoAnswer,
            "server_busy" => Self::Busy,
            "sign_in_failed" | "sign_in_expired" => Self::SignInRefused,
            _ => Self::Refused,
        }
    }

    /// The network is the problem, not the account.
    pub fn is_offline(self) -> bool {
        matches!(self, Self::NotReached | Self::NoAnswer)
    }

    /// Surely not carried out, so that asking again cannot do it twice.
    pub fn never_left(self) -> bool {
        matches!(self, Self::NotReached | Self::NoBridge)
    }
}

pub(crate) fn cannot_reach(host: &str, port: u16) -> AppError {
    AppError::retryable(
        "cannot_connect",
        format!(
            "Could not reach {host} on port {port}. Check your internet connection and the server details, then try again."
        ),
    )
}

pub(crate) fn unknown_host(host: &str) -> AppError {
    AppError::retryable(
        "unknown_host",
        format!(
            "Could not find a server called {host}. Check your internet connection and the server name, then try again."
        ),
    )
}

pub(crate) fn timed_out(host: &str) -> AppError {
    AppError::retryable(
        "timeout",
        format!("{host} took too long to answer. Try again in a moment."),
    )
}

pub(crate) fn connection_lost(host: &str) -> AppError {
    AppError::retryable(
        "connection_lost",
        format!("The connection to {host} was lost. Check your internet connection and try again."),
    )
}

pub(crate) fn no_encryption(host: &str) -> AppError {
    AppError::new(
        "encryption_unavailable",
        format!(
            "{host} did not offer an encrypted connection, so your password was not sent. Check the port and security setting with your provider."
        ),
    )
}

pub(crate) fn unsupported_sign_in(host: &str) -> AppError {
    if provider_for_host(host) == Some(MailProvider::Outlook) {
        return AppError::new(
            "sign_in_unsupported",
            "Microsoft no longer accepts passwords here. Remove this account and add it again with Sign in with Microsoft.",
        );
    }
    AppError::new(
        "sign_in_unsupported",
        format!(
            "{host} does not accept this way of signing in. Check with your provider which sign-in method mail apps should use."
        ),
    )
}

/// Explains a refused sign-in. `detail` is the server's own text; it chooses
/// the explanation and is then dropped.
pub(crate) fn sign_in_refused(
    host: &str,
    service: Service,
    sign_in: SignIn,
    detail: &str,
) -> AppError {
    let provider = provider_for_host(host);
    let detail = detail.to_ascii_lowercase();
    let says = |phrases: &[&str]| phrases.iter().any(|phrase| detail.contains(phrase));

    if service == Service::Smtp
        && says(&[
            "smtpclientauthentication is disabled",
            "smtp auth is disabled",
        ])
    {
        return AppError::new(
            "smtp_disabled",
            "Your organisation has switched off sending from mail apps. Ask your Microsoft 365 administrator to allow authenticated SMTP for your mailbox.",
        );
    }
    if service == Service::Imap
        && says(&[
            "not enabled for imap",
            "imap access is disabled",
            "imap is disabled",
            "imap disabled",
            "enable imap",
            "imap access is not enabled",
            "authenticated but not connected",
        ])
    {
        return imap_switched_off(host, provider);
    }
    if says(&[
        "[unavailable]",
        "[inuse]",
        "[limit]",
        "too many",
        "temporar",
        "try again later",
        "rate limit",
    ]) {
        return AppError::retryable(
            "server_busy",
            format!(
                "{host} is not accepting sign-ins at the moment. Wait a few minutes, then try again."
            ),
        );
    }
    if sign_in == SignIn::Oauth {
        let name = match provider {
            Some(MailProvider::Gmail) => "Google",
            Some(MailProvider::Outlook) => "Microsoft",
            _ => host,
        };
        return AppError::new(
            "sign_in_expired",
            format!(
                "{name} did not accept the saved sign-in for this account. Sign in again to keep syncing. If it still fails, check that you chose the same address and that IMAP is switched on."
            ),
        );
    }
    AppError::new("sign_in_failed", password_advice(host, provider))
}

fn password_advice(host: &str, provider: Option<MailProvider>) -> String {
    match provider {
        Some(MailProvider::Gmail) => "Google did not accept this password. Your normal Google password does not work here: turn on 2-Step Verification, create an app password in your Google Account, and paste that instead.".into(),
        Some(MailProvider::Icloud) => "Apple did not accept this password. Create an app-specific password at account.apple.com and paste that instead of your Apple Account password.".into(),
        Some(MailProvider::Yahoo) => "Yahoo did not accept this password. Create an app password in your Yahoo account security settings and paste that instead of your normal password.".into(),
        Some(MailProvider::Aol) => "AOL did not accept this password. Create an app password in your AOL account security settings and paste that instead of your normal password.".into(),
        Some(MailProvider::Fastmail) => "Fastmail did not accept this password. Create an app password in Settings, Privacy & Security, and paste that instead of your normal password. Basic plans do not include IMAP.".into(),
        Some(MailProvider::Proton) => "Proton Mail Bridge did not accept this password. Copy the username and password from Bridge's mailbox details; your Proton password does not work here.".into(),
        Some(MailProvider::Zoho) => "Zoho did not accept this sign-in. Check that IMAP is switched on in Zoho Mail settings, and use an application-specific password if you have two-factor authentication.".into(),
        Some(MailProvider::Gmx) => "GMX did not accept this sign-in. Check that POP3 & IMAP access is switched on in GMX settings, and use an app-specific password if you have two-factor authentication.".into(),
        Some(MailProvider::Outlook) => "Microsoft no longer accepts passwords here. Remove this account and add it again with Sign in with Microsoft.".into(),
        Some(MailProvider::Custom) | None => format!("{host} did not accept this username and password. Check both, and ask your provider whether mail apps need an app password."),
    }
}

fn imap_switched_off(host: &str, provider: Option<MailProvider>) -> AppError {
    let message = match provider {
        Some(MailProvider::Gmail) => "IMAP is switched off for this Google account. If it is a work or school account, ask your administrator to allow IMAP, then try again.".into(),
        Some(MailProvider::Outlook) => "IMAP is switched off for this mailbox. On Outlook.com, turn it on in Settings, Mail, Forwarding and IMAP. For a work or school account, ask your Microsoft 365 administrator.".into(),
        Some(MailProvider::Zoho) => "IMAP is switched off for this account. Turn it on in Zoho Mail under Settings, Mail Accounts, IMAP Access, then try again.".into(),
        Some(MailProvider::Gmx) => "IMAP is switched off for this account. Turn it on in GMX under Settings, POP3 & IMAP, then try again.".into(),
        _ => format!("IMAP is switched off for this account on {host}. Turn it on in your provider's settings, then try again."),
    };
    AppError::new("imap_disabled", message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_refusals_name_the_right_fix() {
        for (host, expected) in [
            ("imap.gmail.com", "app password"),
            ("imap.mail.me.com", "app-specific password"),
            ("imap.mail.yahoo.com", "app password"),
            ("imap.aol.com", "app password"),
            ("imap.fastmail.com", "app password"),
            ("127.0.0.1", "Bridge"),
            ("outlook.office365.com", "Sign in with Microsoft"),
            ("mail.example.com", "mail.example.com"),
        ] {
            let error = sign_in_refused(
                host,
                Service::Imap,
                SignIn::Password,
                "[AUTHENTICATIONFAILED] Invalid credentials",
            );
            assert_eq!(error.code, "sign_in_failed", "{host}");
            assert!(
                error.message.contains(expected),
                "{host}: {}",
                error.message
            );
            assert!(!error.retryable);
        }
    }

    #[test]
    fn imap_switched_off_is_told_apart_from_a_bad_password() {
        let gmail = sign_in_refused(
            "imap.gmail.com",
            Service::Imap,
            SignIn::Password,
            "[ALERT] Your account is not enabled for IMAP use. Please visit your Gmail settings page",
        );
        assert_eq!(gmail.code, "imap_disabled");
        let outlook = sign_in_refused(
            "outlook.office365.com",
            Service::Imap,
            SignIn::Oauth,
            "User is authenticated but not connected.",
        );
        assert_eq!(outlook.code, "imap_disabled");
        assert!(outlook.message.contains("Forwarding and IMAP"));
    }

    #[test]
    fn organisation_blocks_and_throttling_have_their_own_codes() {
        let blocked = sign_in_refused(
            "smtp.office365.com",
            Service::Smtp,
            SignIn::Oauth,
            "535 5.7.139 Authentication unsuccessful, SmtpClientAuthentication is disabled for the Tenant.",
        );
        assert_eq!(blocked.code, "smtp_disabled");
        assert!(blocked.message.contains("administrator"));
        let busy = sign_in_refused(
            "imap.gmail.com",
            Service::Imap,
            SignIn::Oauth,
            "[ALERT] Too many simultaneous connections.",
        );
        assert_eq!(busy.code, "server_busy");
        assert!(busy.retryable);
    }

    #[test]
    fn server_text_never_reaches_the_message() {
        let error = sign_in_refused(
            "mail.example.com",
            Service::Imap,
            SignIn::Password,
            "bad password hunter2 for ada@example.com",
        );
        assert!(!error.message.contains("hunter2"));
        assert!(!error.message.contains("ada@"));
    }
}
