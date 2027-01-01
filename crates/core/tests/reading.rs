mod common;

use common::*;
use sortwren_core::Store;
use sortwren_core::model::*;

#[test]
fn pages_are_complete_and_stable_while_mail_arrives() {
    let store = store();
    let mut messages: Vec<_> = (1..=25)
        .map(|uid| mail(uid, "a@x.example", "Hello"))
        .collect();
    for message in &mut messages[..10] {
        message.date = NOW - 5_000 * MINUTE;
    }
    ingest(&store, messages);
    let mut seen = Vec::new();
    let mut request = ThreadQuery {
        limit: 7,
        ..query(View::Inbox)
    };
    loop {
        let page = store.threads(&request, NOW).expect("lists");
        seen.extend(page.items.iter().map(|t| t.id));
        ingest(
            &store,
            vec![mail(100 + seen.len() as u32, "new@x.example", "Newer")],
        );
        match page.next_cursor {
            Some(cursor) => request.cursor = Some(cursor),
            None => break,
        }
    }
    let mut unique = seen.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!((seen.len(), unique.len()), (25, 25));
    request.cursor = Some("junk".into());
    assert_eq!(
        store.threads(&request, NOW).expect_err("refuses").code,
        "invalid_cursor"
    );
}

#[test]
fn search_finds_words_people_and_operators() {
    let store = store();
    let mut lease = mail(1, "anna@client.example", "Lease renewal");
    lease.from.name = Some("Anna Bérg".into());
    lease.text = "Please sign the quarterly report.".into();
    lease.attachments = vec![IncomingAttachment {
        filename: "lease.pdf".into(),
        mime_type: "application/pdf".into(),
        content_id: None,
        inline: false,
        data: vec![1, 2, 3],
    }];
    let mut other = mail(2, "bo@client.example", "Lunch");
    other.cc = vec![address("anna@client.example")];
    (other.seen, other.flagged) = (true, true);
    let ids = ingest(&store, vec![lease, other]);
    let (lease, lunch) = (ids[0], ids[1]);

    for (text, expected) in [
        ("quarter", vec![lease]),
        ("SIGN quarterly", vec![lease]),
        ("\"quarterly report\"", vec![lease]),
        ("\"report quarterly\"", vec![]),
        ("berg", vec![lease]),
        ("from:anna", vec![lease]),
        ("to:anna", vec![lunch]),
        ("subject:lunch", vec![lunch]),
        ("subject:quarterly", vec![]),
        ("has:attachment", vec![lease]),
        ("is:unread", vec![lease]),
        ("is:favourite", vec![lunch]),
        ("anna is:favourite", vec![lunch]),
        ("client.example", vec![lunch, lease]),
        ("", vec![lunch, lease]),
        ("!!!", vec![]),
    ] {
        assert_eq!(search(&store, text), expected, "{text}");
    }
}

#[test]
fn inbox_search_reaches_the_archive_but_not_trash_or_junk() {
    let store = store();
    let ids = ingest(
        &store,
        (1..=3)
            .map(|uid| mail(uid, "a@x.example", "Walnut"))
            .collect(),
    );
    act(&store, ids[0], ThreadAction::Archive);
    act(&store, ids[1], ThreadAction::Delete);
    assert_eq!(search(&store, "walnut"), [ids[2], ids[0]]);
    let in_trash = ThreadQuery {
        search: Some("walnut".into()),
        ..query(View::Trash)
    };
    assert_eq!(common::ids(&store, &in_trash), [ids[1]]);
}

#[test]
fn no_search_text_can_break_the_query() {
    let store = store();
    ingest_one(&store, mail(1, "a@x.example", "Hello"));
    let pieces = [
        "\"",
        "'",
        "*",
        "(",
        ")",
        "NEAR(",
        "AND",
        "OR",
        "NOT",
        "^",
        "-",
        "+",
        ":",
        "{",
        "}",
        "a",
        "from:",
        "to:*",
        "subject:\"",
        "\0",
        "\u{202e}",
        "é",
        "漢字",
        "Ⓐ",
        "\\",
        ";--",
        "%",
        "_",
        "body:x",
        "rowid:1",
        "😀",
        "\u{301}",
        " ",
    ];
    for one in pieces {
        for two in pieces {
            for three in ["", "\"", "a", "*"] {
                let text = format!("{one}{two}{three}");
                for text in [text.clone(), format!("{one} {two} {three}")] {
                    let query = ThreadQuery {
                        search: Some(text.clone()),
                        ..query(View::Inbox)
                    };
                    store
                        .threads(&query, NOW)
                        .unwrap_or_else(|error| panic!("{text:?}: {error}"));
                }
            }
        }
    }
}

#[test]
fn counts_follow_accounts_categories_and_snoozes() {
    let store = store();
    add_account(&store, "b", "me@other.example", MailProvider::Custom);
    let mut elsewhere = mail(1, "x@y.example", "Hi");
    elsewhere.account_id = "b".into();
    let ids = ingest(
        &store,
        vec![
            mail(1, "no-reply@shop.example", "Hi"),
            mail(2, "x@y.example", "Hi"),
            elsewhere,
        ],
    );
    act(&store, ids[1], ThreadAction::Favourite);
    let all = store.counts(None, NOW).expect("counts");
    assert_eq!(
        (all.inbox_unread, all.favourites, all.snoozed, all.drafts),
        (3, 1, 0, 0)
    );
    assert_eq!(
        all.categories.into_iter().collect::<Vec<_>>(),
        [("updates".to_owned(), 1)]
    );
    act(
        &store,
        ids[1],
        ThreadAction::Snooze {
            until: NOW + MINUTE,
        },
    );
    let mine = store.counts(Some("a"), NOW).expect("counts");
    assert_eq!((mine.inbox_unread, mine.snoozed), (1, 1));
    act(&store, ids[1], ThreadAction::Delete);
    assert_eq!(
        store.counts(None, NOW).expect("counts").favourites,
        0,
        "not in Trash"
    );
}

#[test]
fn list_filters_combine() {
    let store = store();
    let ids = ingest(
        &store,
        vec![
            mail(1, "no-reply@shop.example", "Hi"),
            mail(2, "no-reply@shop.example", "Hi"),
        ],
    );
    act(&store, ids[0], ThreadAction::MarkRead);
    let updates = ThreadQuery {
        category_id: Some("updates".into()),
        ..query(View::Inbox)
    };
    assert_eq!(common::ids(&store, &updates).len(), 2);
    assert_eq!(
        common::ids(
            &store,
            &ThreadQuery {
                unread_only: true,
                ..updates
            }
        ),
        [ids[1]]
    );
}

#[test]
fn listed_agrees_with_the_list() {
    let store = store();
    add_account(&store, "b", "b@studio.example", MailProvider::Custom);
    let mut messages: Vec<_> = (1..=12)
        .map(|uid| {
            let mut message = mail(uid, "a@x.example", ["Lease", "Lunch"][uid as usize % 2]);
            (message.seen, message.flagged) = (uid % 3 == 0, uid % 4 == 0);
            message
        })
        .collect();
    messages.extend((1..=3).map(|uid| sent(uid, "bo@client.example", "Lease")));
    messages.push(IncomingMessage {
        account_id: "b".into(),
        ..mail(20, "c@x.example", "Lease")
    });
    let all = ingest(&store, messages);
    let until = NOW + MINUTE;
    for (id, action) in all.iter().zip([
        ThreadAction::Archive,
        ThreadAction::Archive,
        ThreadAction::Delete,
        ThreadAction::Junk,
        ThreadAction::Snooze { until },
        ThreadAction::Categorize {
            category_id: Some("clients".into()),
            learn: false,
        },
    ]) {
        act(&store, *id, action);
    }
    let asked: Vec<ThreadId> = (1..=40).collect();
    let mut found = 0;
    for view in [
        View::Inbox,
        View::Favourites,
        View::Snoozed,
        View::Sent,
        View::Archive,
        View::Trash,
        View::Junk,
    ] {
        for search in [None, Some("lease"), Some("is:unread lunch"), Some("\"")] {
            for account_id in [None, Some("a"), Some("b")] {
                for category_id in [None, Some("clients")] {
                    for unread_only in [false, true] {
                        let query = ThreadQuery {
                            account_id: account_id.map(Into::into),
                            category_id: category_id.map(Into::into),
                            search: search.map(Into::into),
                            unread_only,
                            ..query(view)
                        };
                        for now in [NOW, until] {
                            let page = store.threads(&query, now).expect("lists");
                            let mut shown: Vec<_> = page.items.iter().map(|t| t.id).collect();
                            let mut listed = store
                                .listed(&query.list(), &asked, now)
                                .expect("looks them up");
                            shown.sort_unstable();
                            listed.sort_unstable();
                            assert_eq!(listed, shown, "{query:?}");
                            found += listed.len();
                        }
                    }
                }
            }
        }
    }
    assert!(found > 100, "the lists are not all empty");

    let inbox = query(View::Inbox).list();
    let listed = |ids: &[ThreadId]| store.listed(&inbox, ids, NOW).expect("looks them up");
    let there = list(&store, View::Inbox)[0];
    assert_eq!(listed(&[there, 999, there]), [there]);
    assert!(listed(&[]).is_empty());
}

#[test]
fn html_attachments_and_images_are_served_safely() {
    let store = store();
    let mut message = mail(1, "news@press.example", "Pictures");
    message.text = String::new();
    message.html = Some(
        "<p>Hello &amp; welcome</p><script>steal()</script><img src='cid:logo@press'>\
         <img src='https://t.example/a.png'><img src='https://t.example/b.png'>"
            .into(),
    );
    message.list_unsubscribe = Some("<https://press.example/u>, <mailto:u@press.example>".into());
    message.list_unsubscribe_post = true;
    let part = |filename: &str, mime: &str, cid: Option<&str>| IncomingAttachment {
        filename: filename.into(),
        mime_type: mime.into(),
        content_id: cid.map(Into::into),
        inline: cid.is_some(),
        data: vec![9; 4],
    };
    message.attachments = vec![
        part("logo.png", "image/PNG", Some("<logo@press>")),
        part("evil.svg", "image/svg+xml", Some("<evil@press>")),
        part("../../run.sh", "text/plain", None),
    ];
    let thread = ingest_one(&store, message);
    let shown = store.thread(thread).expect("reads").messages.remove(0);
    assert_eq!(shown.text, "Hello & welcome");
    assert!(shown.has_html && shown.can_unsubscribe);
    assert_eq!(shown.attachments[2].filename, "run.sh");

    let page = store
        .message_html(shown.id, false, "mailview://localhost")
        .expect("renders");
    assert_eq!(page.blocked_remote, 2);
    assert!(!page.html.contains("steal") && !page.html.contains("t.example"));
    assert!(page.html.contains(&format!(
        "mailview://localhost/cid/{}/logo%40press",
        shown.id
    )));
    let page = store
        .message_html(shown.id, true, "mailview://localhost")
        .expect("renders");
    assert!(
        page.html
            .contains(&format!("mailview://localhost/remote/{}/1", shown.id))
    );

    assert_eq!(page.remote.len(), 2);
    assert_eq!(page.remote[1], "https://t.example/b.png");
    let image = store.inline_image(shown.id, "logo@press").expect("reads");
    assert_eq!(image, Some(("image/png".into(), vec![9; 4])));
    assert_eq!(
        store.inline_image(shown.id, "evil@press").expect("reads"),
        None,
        "never SVG"
    );
    let (attachment, data) = store.attachment(shown.attachments[2].id).expect("reads");
    assert_eq!((attachment.size, data.len()), (4, 4));
    let target = store
        .unsubscribe_target(shown.id)
        .expect("reads")
        .expect("has one");
    assert!(target.one_click && target.mailto.is_some());

    assert_eq!(
        store.attachment(999).expect_err("unknown").code,
        "not_found"
    );
    assert_eq!(
        store
            .message_html(999, false, "x")
            .expect_err("unknown")
            .code,
        "not_found"
    );
}

#[test]
fn unreadable_html_falls_back_to_text() {
    let store = store();
    let mut message = mail(1, "a@x.example", "Deep");
    message.html = Some("<div>".repeat(50_000));
    let thread = ingest_one(&store, message);
    let id = store.thread(thread).expect("reads").messages[0].id;
    let page = store
        .message_html(id, false, "mailview://localhost")
        .expect("renders");
    assert!(page.html.contains("Text of message 1."));
}

/// For a word in very much mail, FTS5 keeps a shortcut to the pages of its index. It
/// followed that to a page which a deletion had emptied, and on into the next word.
#[test]
fn a_search_for_two_words_finds_only_mail_with_both_after_a_deletion() {
    let folder = tempfile::tempdir().expect("temp folder");
    // The usual size of a page, and one so small that the shortcut has many parts.
    for size in [4_050, 100] {
        let path = folder.path().join(format!("{size}.db"));
        let store = Store::create(&path, &file_key(1)).expect("creates");
        add_account(&store, "a", ME, MailProvider::Custom);
        opened(&path)
            .execute(
                "INSERT INTO message_fts (message_fts, rank) VALUES ('pgsz', ?1)",
                [size],
            )
            .expect("sets");
        let one = |uid: u32| {
            let (text, folder) = match uid {
                1 => ("often oftenz".into(), "INBOX"),
                2..=11 => ("often ".repeat(3_000), "INBOX"),
                12..=13 => ("often ".repeat(3_000), "Trash"),
                _ => ("oftenz ".repeat(50), "INBOX"),
            };
            IncomingMessage {
                text,
                folder: folder.into(),
                ..mail(uid, "anna@client.example", &format!("Note {uid}"))
            }
        };
        ingest(&store, (1..=450).map(one).collect());
        let both = ThreadQuery {
            search: Some("often oftenz".into()),
            ..query(View::Inbox)
        };
        let before = ids(&store, &both);
        assert_eq!(before.len(), 1, "with pages of {size}");

        let trash = list(&store, View::Trash);
        assert_eq!(trash.len(), 2);
        store
            .apply(&trash, &ThreadAction::DeleteForever, NOW)
            .expect("deletes");
        assert_eq!(ids(&store, &both), before, "with pages of {size}");
    }
}
