//! What the app does when a mail server says no, against scripted servers.

use std::time::Duration;

use sortwren_core::model::*;
use sortwren_mail::testing::{Script, Step, TestCert, serve, step};

use super::{App, account, app, draft};
use crate::state::{lock, now};
use crate::{outbox, sync};

/// An account that signs in with a token, which is still good for an hour as
/// far as the app knows.
async fn with_token(app: &App, imap: u16, smtp: u16) {
    let mut account = account("b");
    account.auth = AuthKind::Oauth;
    account.provider = MailProvider::Gmail;
    account.imap.port = imap;
    account.smtp.port = smtp;
    app.core.store.insert_account(&account).unwrap();
    let token = (Secret("synthetic-token".into()), now() + 3_600_000);
    app.core.tokens.lock().await.insert("b".into(), token);
}

async fn has_token(app: &App) -> bool {
    app.core.tokens.lock().await.contains_key("b")
}

async fn bridge(greeting: &str, steps: Vec<Step>) -> Script {
    let cert = TestCert::self_signed("localhost");
    serve(&cert, TlsMode::Loopback, greeting, steps).await
}

#[tokio::test]
async fn a_token_that_imap_refuses_is_not_used_again() {
    let app = app();
    let script = bridge(
        "* OK ready\r\n",
        vec![
            step("STARTTLS", "{tag} OK go\r\n").then_tls(),
            step(
                "CAPABILITY",
                "* CAPABILITY IMAP4rev1 AUTH=XOAUTH2\r\n{tag} OK done\r\n",
            ),
            step("AUTHENTICATE XOAUTH2", "+ \r\n"),
            step("~", "{tag} NO [AUTHENTICATIONFAILED] no\r\n"),
        ],
    )
    .await;
    with_token(&app, script.port, 1).await;
    sync::start(&app.core, "b");
    let refused = async {
        loop {
            let phase = lock(&app.core.states).get("b").map(|state| state.phase);
            if phase == Some(SyncPhase::Error) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), refused)
        .await
        .expect("the refusal is reported");
    sync::stop(&app.core, "b");
    assert!(!has_token(&app).await);
}

#[tokio::test]
async fn a_token_that_smtp_refuses_is_not_used_again() {
    let app = app();
    let script = bridge(
        "220 ready\r\n",
        vec![
            step("~EHLO", "250-localhost\r\n250 STARTTLS\r\n"),
            step("~STARTTLS", "220 go\r\n").then_tls(),
            step("~EHLO", "250-localhost\r\n250 AUTH XOAUTH2\r\n"),
            step("~AUTH", "535 5.7.8 no\r\n"),
        ],
    )
    .await;
    with_token(&app, 1, script.port).await;
    let mut message = draft("Hi");
    message.account_id = "b".into();
    app.core.queue_draft(message, Some(now())).unwrap();
    outbox::turn(&app.core, now()).await.unwrap();
    let kept = &app.core.store.outbox().unwrap()[0];
    assert_eq!(kept.status, OutboxStatus::Failed, "{:?}", kept.error);
    assert!(!has_token(&app).await);
}
