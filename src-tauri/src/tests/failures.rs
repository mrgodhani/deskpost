//! What the app does when a mail server says no, against scripted servers.

use std::time::Duration;

use deskpost_core::model::*;
use deskpost_mail::testing::{Script, Step, TestCert, serve, step};

use super::{App, account, app, draft};
use crate::state::{lock, now};
use crate::vault::mail_key;
use crate::{outbox, sync};

/// An account whose password is saved.
async fn with_password(app: &App, imap: u16, smtp: u16) {
    let mut account = account("b");
    account.imap.port = imap;
    account.smtp.port = smtp;
    app.core.store.insert_account(&account).unwrap();
    let password = Secret("synthetic-password".into());
    app.core.vault.set(mail_key("b"), password).await.unwrap();
}

async fn bridge(greeting: &str, steps: Vec<Step>) -> Script {
    let cert = TestCert::self_signed("localhost");
    serve(&cert, TlsMode::Loopback, greeting, steps).await
}

#[tokio::test]
async fn a_password_that_imap_refuses_is_reported_and_kept() {
    let app = app();
    let script = bridge(
        "* OK ready\r\n",
        vec![
            step("STARTTLS", "{tag} OK go\r\n").then_tls(),
            step(
                "CAPABILITY",
                "* CAPABILITY IMAP4rev1 AUTH=PLAIN\r\n{tag} OK done\r\n",
            ),
            step("AUTHENTICATE PLAIN", "+ \r\n"),
            step("~", "{tag} NO [AUTHENTICATIONFAILED] no\r\n"),
        ],
    )
    .await;
    with_password(&app, script.port, 1).await;
    sync::start(&app.core, "b");
    let refused = async {
        loop {
            let state = lock(&app.core.states).get("b").cloned();
            if let Some(state) = state.filter(|state| state.phase == SyncPhase::Error) {
                break state.message.unwrap();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let message = tokio::time::timeout(Duration::from_secs(10), refused)
        .await
        .expect("the refusal is reported");
    sync::stop(&app.core, "b");
    assert!(message.contains("did not accept"), "{message}");
    assert!(!message.contains("synthetic-password"));
    assert_eq!(app.secrets.names(), [mail_key("b")]);
}

#[tokio::test]
async fn a_message_stays_in_the_outbox_when_smtp_refuses_the_password() {
    let app = app();
    let script = bridge(
        "220 ready\r\n",
        vec![
            step("~EHLO", "250-localhost\r\n250 STARTTLS\r\n"),
            step("~STARTTLS", "220 go\r\n").then_tls(),
            step("~EHLO", "250-localhost\r\n250 AUTH PLAIN\r\n"),
            step("~AUTH", "535 5.7.8 no\r\n"),
        ],
    )
    .await;
    with_password(&app, 1, script.port).await;
    let mut message = draft("Hi");
    message.account_id = "b".into();
    app.core.queue_draft(message, Some(now())).unwrap();
    outbox::turn(&app.core, now()).await.unwrap();
    let kept = &app.core.store.outbox().unwrap()[0];
    assert_eq!(kept.status, OutboxStatus::Failed, "{:?}", kept.error);
    assert_eq!(app.secrets.names(), [mail_key("b")]);
}

/// Its number then belongs to the first message that is written afterwards.
#[tokio::test]
async fn a_message_that_was_erased_while_it_went_out_leaves_the_next_one_alone() {
    // Without a password the message fails. With one it would have to wait,
    // because the server cannot be reached.
    for password in [false, true] {
        erased_while_it_went_out(password).await;
    }
}

async fn erased_while_it_went_out(password: bool) {
    let app = app();
    if password {
        let password = Secret("synthetic-password".into());
        app.core.vault.set(mail_key("a"), password).await.unwrap();
    }
    for subject in ["Old", "Also old"] {
        app.core.queue_draft(draft(subject), Some(now())).unwrap();
    }
    let (core, erased) = (app.core.clone(), account("a"));
    // Between taking it from the outbox and the server's answer.
    let erase = move || {
        core.store.erase_all(&[]).unwrap();
        core.count_erasure();
        core.store.insert_account(&erased).unwrap();
        core.queue_draft(draft("New"), Some(now())).unwrap();
    };
    *lock(&app.secrets.during_read) = Some((0, Box::new(erase)));
    outbox::turn(&app.core, now()).await.unwrap();
    let kept = app.core.store.outbox().unwrap();
    let [new] = kept.as_slice() else {
        panic!("{kept:?}");
    };
    assert_eq!((new.id, new.draft.subject.as_str()), (1, "New"));
    assert_eq!(new.status, OutboxStatus::Waiting, "{:?}", new.error);
    assert!(app.notices().is_empty(), "{:?}", app.notices());
}

#[tokio::test]
async fn an_account_removed_during_a_send_does_not_hold_up_the_others() {
    // As above: without a password the message fails, with one it has to wait.
    for (password, status, said) in [
        (false, OutboxStatus::Failed, "\"Second\" was not sent."),
        (
            true,
            OutboxStatus::Waiting,
            "\"Second\" has not been sent yet.",
        ),
    ] {
        let app = app();
        app.core.store.insert_account(&account("b")).unwrap();
        for id in ["a", "b"] {
            if password {
                let password = Secret("synthetic-password".into());
                app.core.vault.set(mail_key(id), password).await.unwrap();
            }
        }
        app.core.queue_draft(draft("First"), Some(now())).unwrap();
        let second = Draft {
            account_id: "b".into(),
            ..draft("Second")
        };
        app.core.queue_draft(second, Some(now())).unwrap();
        let core = app.core.clone();
        let remove = move || core.store.remove_account("a").unwrap();
        *lock(&app.secrets.during_read) = Some((0, Box::new(remove)));
        outbox::turn(&app.core, now()).await.unwrap();
        let kept = app.core.store.outbox().unwrap();
        let [second] = kept.as_slice() else {
            panic!("{kept:?}");
        };
        assert_eq!(second.draft.subject, "Second");
        assert_eq!(second.status, status, "{:?}", second.error);
        let notices = app.notices();
        let last = notices.last().unwrap();
        assert!(last.starts_with(said), "{notices:?}");
        // Nothing waits in the Outbox for an account that is gone.
        let waits = |notice: &String| notice.starts_with("\"First\" has not been sent yet.");
        assert!(!notices.iter().any(waits), "{notices:?}");
    }
}

#[tokio::test]
async fn a_message_that_cannot_be_put_back_in_the_queue_is_reported() {
    let app = app();
    let password = Secret("synthetic-password".into());
    app.core.vault.set(mail_key("a"), password).await.unwrap();
    app.core.queue_draft(draft("Hi"), Some(now())).unwrap();
    let core = app.core.clone();
    // The database then refuses everything.
    let close = move || core.store.close().unwrap();
    *lock(&app.secrets.during_read) = Some((0, Box::new(close)));
    let error = outbox::turn(&app.core, now()).await.unwrap_err();
    assert_eq!(error.code, "database", "{error:?}");
}
