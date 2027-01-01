use deskpost_core::model::*;
use tauri::Url;
use tauri::http::{Request, StatusCode};

use super::{app, draft, receive};
use crate::auth::preset_for_address;
use crate::state::lock;
use crate::state::now;
use crate::vault::mail_key;
use crate::{mailview, outbox};

#[tokio::test]
async fn a_message_waits_for_the_undo_delay_or_its_time() {
    let app = app();
    let before = now();
    let soon = app.core.queue_draft(draft("Soon"), None).unwrap();
    assert!((before + 10_000..=now() + 10_000).contains(&soon.send_at));
    assert!(outbox::has_unsent(&app.core));
    app.core.store.cancel_send(soon.id, now()).unwrap();
    let tomorrow = now() + 86_400_000;
    let later = app
        .core
        .queue_draft(draft("Later"), Some(tomorrow))
        .unwrap();
    assert_eq!(later.send_at, tomorrow);
    assert!(!outbox::has_unsent(&app.core), "closing need not wait");
    outbox::turn(&app.core, now()).await.unwrap();
    assert_eq!(
        app.core.store.outbox().unwrap()[0].status,
        OutboxStatus::Waiting
    );
}

#[tokio::test]
async fn a_message_that_never_left_is_tried_again() {
    let app = app();
    app.core
        .vault
        .set(mail_key("a"), Secret("p".into()))
        .await
        .unwrap();
    let queued = app.core.queue_draft(draft("Hi"), Some(now())).unwrap();
    let before = now();
    outbox::turn(&app.core, before).await.unwrap();
    let waiting = app.core.store.outbox().unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].id, queued.id);
    // Among the drafts it would have been given a number of its own.
    assert_eq!(waiting[0].draft.id, queued.draft.id);
    assert!(app.core.store.drafts().unwrap().is_empty());
    assert_eq!(
        waiting[0].status,
        OutboxStatus::Waiting,
        "{:?}",
        waiting[0].error
    );
    assert_eq!(waiting[0].error, None);
    assert!((before + 60_000..=now() + 60_000).contains(&waiting[0].send_at));
    let notices = app.notices();
    assert_eq!(notices.len(), 1);
    assert!(notices[0].starts_with("\"Hi\" has not been sent yet."));
    assert!(notices[0].ends_with("It stays in the Outbox and is tried again every minute."));

    // Said once, not every minute.
    outbox::turn(&app.core, now() + 61_000).await.unwrap();
    let waiting = app.core.store.outbox().unwrap();
    assert_eq!((waiting.len(), waiting[0].id), (1, queued.id));
    assert_eq!(app.notices().len(), 1);
}

#[tokio::test]
async fn a_message_that_cannot_be_sent_is_kept_and_reported() {
    let app = app();
    // There is no saved password.
    app.core.queue_draft(draft("Invoice"), Some(now())).unwrap();
    outbox::turn(&app.core, now()).await.unwrap();
    let failed = &app.core.store.outbox().unwrap()[0];
    assert_eq!(failed.status, OutboxStatus::Failed);
    assert!(failed.error.is_some());
    assert!(app.notices()[0].starts_with("\"Invoice\" was not sent."));
}

/// As the Outbox lists it, so that it can be found there.
#[tokio::test]
async fn a_message_without_a_subject_has_a_name_too() {
    for (password, said) in [
        (false, "\"No subject\" was not sent."),
        (true, "\"No subject\" has not been sent yet."),
    ] {
        let app = app();
        if password {
            let password = Secret("p".into());
            app.core.vault.set(mail_key("a"), password).await.unwrap();
        }
        app.core.queue_draft(draft(" "), Some(now())).unwrap();
        outbox::turn(&app.core, now()).await.unwrap();
        let notices = app.notices();
        assert!(notices[0].starts_with(said), "{notices:?}");
    }
}

#[tokio::test]
async fn a_missing_attachment_stops_the_message() {
    let app = app();
    let mut message = draft("Files");
    message.attachments.push(DraftAttachment {
        path: "/nowhere/report.pdf".into(),
        filename: "report.pdf".into(),
        size: 1,
    });
    app.core.queue_draft(message, Some(now())).unwrap();
    outbox::turn(&app.core, now()).await.unwrap();
    assert_eq!(
        app.core.store.outbox().unwrap()[0].status,
        OutboxStatus::Failed
    );
}

#[test]
fn notifications_name_one_sender_or_count_many() {
    let app = app();
    let first = receive(&app.core, 1, "Lunch", None);
    let (title, body) = app.core.notification(&[first]).unwrap().unwrap();
    assert_eq!(
        (title.as_str(), body.as_str()),
        ("them@them.example", "Lunch")
    );
    let second = receive(&app.core, 2, "Dinner", None);
    let (_, body) = app.core.notification(&[first, second]).unwrap().unwrap();
    assert_eq!(body, "2 new conversations");
    // Read since, or gone: nothing to announce.
    app.core
        .store
        .apply(&[first], &ThreadAction::MarkRead, now())
        .unwrap();
    assert!(app.core.notification(&[first, 999]).unwrap().is_none());
    let quiet = Settings {
        notifications: false,
        ..Settings::default()
    };
    app.core.store.save_settings(&quiet).unwrap();
    assert!(app.core.notification(&[second]).unwrap().is_none());
}

#[test]
fn addresses_always_go_to_the_composer() {
    let app = app();
    let page = Url::parse("https://a.example").unwrap();
    let person = Url::parse("mailto:a@b.example").unwrap();
    assert!(app.core.asks_before_links(&page), "asks by default");
    let direct = Settings {
        confirm_links: false,
        ..Settings::default()
    };
    app.core.store.save_settings(&direct).unwrap();
    assert!(!app.core.asks_before_links(&page));
    assert!(app.core.asks_before_links(&person));
}

#[tokio::test]
async fn the_mail_frame_serves_clean_pages_and_holds_back_images() {
    let app = app();
    let html = "<p>Hi</p><script>alert(1)</script><img src=\"https://track.example/p.png\">";
    let thread = receive(&app.core, 1, "News", Some(html));
    let id = app.core.store.thread(thread).unwrap().messages[0].id;
    let get = |path: String| {
        let request = Request::builder()
            .uri(format!("mailview://localhost/{path}"))
            .body(Vec::new())
            .unwrap();
        mailview::serve(app.core.clone(), request)
    };
    let frame = app.core.message_frame(id, false).unwrap();
    assert_eq!(frame.blocked_remote, 1);
    let page = get(format!("message/{id}/local")).await;
    assert_eq!(page.status(), StatusCode::OK);
    assert!(page.headers().contains_key("content-security-policy"));
    let body = String::from_utf8(page.into_body()).unwrap();
    assert!(body.contains("<p>Hi</p>"));
    assert!(!body.contains("<script") && !body.contains("track.example"));

    // Asking for the image, or the page that has it, does not grant it.
    let asked = get(format!("message/{id}/all")).await.into_body();
    assert!(!String::from_utf8(asked).unwrap().contains("/remote/"));
    for path in [
        format!("remote/{id}/0"),
        "remote/x/0".to_owned(),
        "message/x/local".to_owned(),
        format!("cid/{id}/%zz"),
        "../../etc/passwd".to_owned(),
        String::new(),
    ] {
        let answer = get(path.clone()).await;
        assert_eq!(answer.status(), StatusCode::NOT_FOUND, "{path}");
    }
    let missing = get("message/999/local".into()).await;
    assert_ne!(missing.status(), StatusCode::OK);

    app.core.message_frame(id, true).unwrap();
    let agreed = get(format!("message/{id}/all")).await.into_body();
    assert!(String::from_utf8(agreed).unwrap().contains("/remote/"));
    let kept = || lock(&app.core.remote_allowed).get(&id).cloned();
    assert_eq!(kept().unwrap(), ["https://track.example/p.png"]);
    app.core.message_frame(id, false).unwrap();
    assert_eq!(kept(), None);
}

#[test]
fn an_address_leads_to_its_own_provider_and_servers() {
    let found = |email, provider| {
        let preset = preset_for_address(email, provider).unwrap();
        (preset.provider, preset.imap.map(|server| server.host))
    };
    let host = |host: &str| Some(host.to_owned());
    use MailProvider::{Custom, Gmail, Gmx};
    assert_eq!(found("a@gmx.de", None), (Gmx, host("imap.gmx.net")));
    assert_eq!(found(" a@gmx.com\n", None), (Gmx, host("imap.gmx.com")));
    // Nothing tells who runs a company's mail, and nobody is asked.
    assert_eq!(found("a@okafor.example", None), (Custom, None));
    // Then the person chooses, also against what the address says.
    assert_eq!(
        found("a@okafor.example", Some(Gmail)),
        (Gmail, host("imap.gmail.com"))
    );
    assert_eq!(found("a@gmx.de", Some(Custom)), (Custom, None));
}

#[test]
fn something_that_is_not_an_address_leads_nowhere() {
    for text in ["", "  ", "gmx.de", "@gmx.de", "a@", "a@gmx\u{0}.de"] {
        for provider in [None, Some(MailProvider::Gmx)] {
            let error = preset_for_address(text, provider).unwrap_err();
            assert_eq!(error.code, "invalid_account", "{text:?}");
        }
    }
}

#[test]
fn a_microsoft_address_is_refused_whatever_provider_is_chosen() {
    for email in [
        "sam@outlook.com",
        "sam@hotmail.co.uk",
        "sam@live.com.au",
        " sam@msn.com ",
    ] {
        for provider in [None, Some(MailProvider::Custom), Some(MailProvider::Gmail)] {
            let error = preset_for_address(email, provider).unwrap_err();
            assert_eq!(error.code, "microsoft_unsupported", "{email}");
        }
    }
}

/// The other server is one that would notice being called.
#[tokio::test]
async fn microsoft_servers_are_refused_before_anything_is_sent() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let watched = ServerConfig {
        host: "127.0.0.1".into(),
        port: listener.local_addr().unwrap().port(),
        tls: TlsMode::Loopback,
    };
    let microsoft = |host: &str| ServerConfig {
        host: host.into(),
        port: 993,
        tls: TlsMode::Implicit,
    };
    let app = app();
    for (email, imap, smtp) in [
        (
            "sam@okafor.example",
            microsoft("outlook.office365.com"),
            watched.clone(),
        ),
        (
            "sam@okafor.example",
            watched.clone(),
            microsoft("SMTP.office365.com."),
        ),
        ("sam@outlook.com", watched.clone(), watched.clone()),
    ] {
        let input = AccountInput {
            provider: MailProvider::Custom,
            email: email.into(),
            display_name: String::new(),
            username: String::new(),
            password: Secret("synthetic".into()),
            imap,
            smtp,
        };
        let tested = app.core.test_account(&input).await.unwrap_err();
        assert_eq!(tested.code, "microsoft_unsupported");
        let added = app.core.add_account(input).await.unwrap_err();
        assert_eq!(added.code, "microsoft_unsupported");
    }
    assert!(listener.accept().is_err(), "no connection was opened");
    assert!(app.secrets.names().is_empty());
    assert_eq!(app.core.store.accounts().unwrap().len(), 1);
}

/// A script with the old name would otherwise open the real mailbox unnoticed.
#[cfg(debug_assertions)]
#[test]
fn a_throwaway_folder_is_used_and_its_old_name_is_refused() {
    use crate::throwaway_folder;

    let set = |name: &'static str| move |asked: &str| (asked == name).then(|| "/tmp/mail".into());
    assert_eq!(
        throwaway_folder(set("DESKPOST_DATA_DIR")),
        Some("/tmp/mail".into())
    );
    assert_eq!(throwaway_folder(|_| None), None);
    assert!(std::panic::catch_unwind(|| throwaway_folder(set("SORTWREN_DATA_DIR"))).is_err());
}
