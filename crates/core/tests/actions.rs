mod common;

use common::*;
use sortwren_core::Store;
use sortwren_core::model::RemoteChange::{Expunge, MoveTo, SetSeen};
use sortwren_core::model::*;

fn to(role: FolderRole) -> RemoteChange {
    MoveTo { role }
}

/// Everything a person can see about a thread.
fn state(store: &Store, id: ThreadId) -> String {
    let views: Vec<bool> = [
        View::Inbox,
        View::Favourites,
        View::Snoozed,
        View::Sent,
        View::Archive,
        View::Trash,
        View::Junk,
    ]
    .into_iter()
    .map(|view| list(store, view).contains(&id))
    .collect();
    let detail = store.thread(id).expect("reads");
    let rules = store.rules().expect("lists");
    serde_json::to_string(&(views, detail, rules)).expect("serialises")
}

#[test]
fn every_undoable_action_restores_the_exact_state() {
    let actions = [
        ThreadAction::MarkRead,
        ThreadAction::Favourite,
        ThreadAction::Archive,
        ThreadAction::Delete,
        ThreadAction::Junk,
        ThreadAction::Snooze {
            until: NOW + 60 * MINUTE,
        },
        ThreadAction::Categorize {
            category_id: Some("clients".into()),
            learn: true,
        },
        ThreadAction::Categorize {
            category_id: None,
            learn: true,
        },
    ];
    for provider in [MailProvider::Custom, MailProvider::Gmail] {
        for action in &actions {
            for reached_server in [false, true] {
                let store = store_with(provider);
                store
                    .save_rule(Rule {
                        id: 0,
                        field: RuleField::Sender,
                        op: RuleOp::Is,
                        value: "anna@client.example".into(),
                        category_id: "money".into(),
                        enabled: true,
                        position: 0,
                    })
                    .expect("saves");
                let id = ingest_one(&store, mail(1, "anna@client.example", "Hello"));
                let mut reply = sent(1, "anna@client.example", "Re: Hello");
                reply.references = vec!["<m1@mail.example>".into()];
                ingest(&store, vec![reply]);
                let before = state(&store, id);
                let token = act(&store, id, action.clone());
                assert_ne!(state(&store, id), before, "{action:?} does something");
                if reached_server {
                    finish_due(&store, NOW + MINUTE);
                }
                store.undo(&token, NOW).expect("undoes");
                assert_eq!(
                    state(&store, id),
                    before,
                    "{provider:?} {action:?} {reached_server}"
                );
                if !reached_server {
                    assert!(
                        due(&store, NOW + MINUTE).is_empty(),
                        "{action:?} leaves nothing queued"
                    );
                }
                assert_eq!(
                    store.undo(&token, NOW).expect_err("once").code,
                    "undo_expired"
                );
            }
        }
    }
}

#[test]
fn unmarking_actions_can_be_undone_too() {
    let store = store();
    let mut message = mail(1, "anna@client.example", "Hello");
    (message.seen, message.flagged) = (true, true);
    let id = ingest(&store, vec![message])[0];
    for action in [ThreadAction::MarkUnread, ThreadAction::Unfavourite] {
        let before = state(&store, id);
        let token = act(&store, id, action);
        assert_ne!(state(&store, id), before);
        store.undo(&token, NOW).expect("undoes");
        assert_eq!(state(&store, id), before);
    }
    act(
        &store,
        id,
        ThreadAction::Snooze {
            until: NOW + MINUTE,
        },
    );
    let before = state(&store, id);
    let token = act(&store, id, ThreadAction::Unsnooze);
    store.undo(&token, NOW).expect("undoes");
    assert_eq!(state(&store, id), before);
}

#[test]
fn changes_wait_five_seconds_and_name_the_server_copy() {
    let store = store();
    let id = ingest_one(&store, mail(7, "anna@client.example", "Hello"));
    act(&store, id, ThreadAction::MarkRead);
    act(&store, id, ThreadAction::Archive);
    assert!(due(&store, NOW + 4_999).is_empty());
    assert_eq!(
        due(&store, NOW + 5_000),
        [
            ("INBOX".to_owned(), 7, SetSeen { value: true }),
            ("INBOX".to_owned(), 7, to(FolderRole::Archive)),
        ]
    );
}

#[test]
fn undo_after_the_server_moved_it_sends_it_back_once_the_new_uid_is_known() {
    let store = store();
    let message = mail(7, "anna@client.example", "Hello");
    let id = ingest_one(&store, message.clone());
    let token = act(&store, id, ThreadAction::Delete);
    finish_due(&store, NOW + MINUTE);
    store.undo(&token, NOW + MINUTE).expect("undoes");
    assert_eq!(list(&store, View::Inbox), [id]);
    assert!(
        due(&store, NOW + 9 * MINUTE).is_empty(),
        "the UID in Trash is not known yet"
    );
    ingest(&store, vec![in_folder(message.clone(), "Trash", 31)]);
    assert!(
        list(&store, View::Trash).is_empty(),
        "it is already on its way back"
    );
    assert_eq!(
        due(&store, NOW + 9 * MINUTE),
        [("Trash".to_owned(), 31, to(FolderRole::Inbox))]
    );
    finish_due(&store, NOW + 9 * MINUTE);
    ingest(&store, vec![in_folder(message, "INBOX", 8)]);
    act(&store, id, ThreadAction::Archive);
    assert_eq!(
        due(&store, NOW + MINUTE),
        [("INBOX".to_owned(), 8, to(FolderRole::Archive))]
    );
}

#[test]
fn undo_of_a_change_in_flight_queues_the_reverse_after_it() {
    let store = store();
    let id = ingest_one(&store, mail(7, "anna@client.example", "Hello"));
    let token = act(&store, id, ThreadAction::MarkRead);
    let handed_out = store.remote_ops("a", NOW + MINUTE, 10).expect("reads");
    store.undo(&token, NOW + MINUTE).expect("undoes");
    assert!(summary(&store, id).unread);
    assert_eq!(
        due(&store, NOW + 9 * MINUTE)
            .into_iter()
            .map(|op| op.2)
            .collect::<Vec<_>>(),
        [SetSeen { value: true }, SetSeen { value: false }]
    );
    store
        .retry_op(handed_out[0].id, NOW + 9 * MINUTE, false)
        .expect("retries");
    assert!(
        due(&store, NOW + 9 * MINUTE).is_empty(),
        "the reverse never overtakes the original"
    );
}

#[test]
fn a_change_that_may_have_run_is_never_simply_cancelled() {
    let store = store();
    let id = ingest_one(&store, mail(7, "anna@client.example", "Hello"));
    let token = act(&store, id, ThreadAction::MarkRead);
    let mut now = NOW + MINUTE;
    // No answer the first time. A clear refusal later does not settle that.
    for may_have_run in [true, false] {
        let op = store.remote_ops("a", now, 1).expect("reads").remove(0);
        store.retry_op(op.id, now, may_have_run).expect("retries");
        now += 60 * MINUTE;
    }
    store.undo(&token, now).expect("undoes");
    let changes: Vec<_> = due(&store, now + MINUTE)
        .into_iter()
        .map(|op| op.2)
        .collect();
    assert_eq!(changes, [SetSeen { value: true }, SetSeen { value: false }]);
}

#[test]
fn a_change_that_was_refused_can_be_cancelled() {
    let store = store();
    let id = ingest_one(&store, mail(7, "anna@client.example", "Hello"));
    let token = act(&store, id, ThreadAction::MarkRead);
    let now = NOW + MINUTE;
    let op = store.remote_ops("a", now, 1).expect("reads").remove(0);
    store.retry_op(op.id, now, false).expect("retries");
    store.undo(&token, now).expect("undoes");
    assert!(due(&store, now + 60 * MINUTE).is_empty());
}

#[test]
fn retries_back_off() {
    let store = store();
    let id = ingest_one(&store, mail(7, "anna@client.example", "Hello"));
    act(&store, id, ThreadAction::MarkRead);
    let mut now = NOW + 5_000;
    for (attempt, pause) in [(0, 30_000), (1, 60_000), (2, 120_000)] {
        let ops = store.remote_ops("a", now, 10).expect("reads");
        assert_eq!(ops[0].attempts, attempt);
        store.retry_op(ops[0].id, now, false).expect("retries");
        assert!(due(&store, now + pause - 1).is_empty());
        now += pause;
    }
    for _ in 0..40 {
        let ops = store.remote_ops("a", now, 10).expect("reads");
        store.retry_op(ops[0].id, now, false).expect("retries");
        now += 60 * MINUTE;
    }
    assert_eq!(due(&store, now).len(), 1, "never waits more than an hour");
}

#[test]
fn a_newer_change_makes_an_older_undo_void() {
    let store = store();
    let threads = ingest(
        &store,
        vec![mail(1, "a@x.example", "One"), mail(2, "b@x.example", "Two")],
    );
    let both = store
        .apply(&threads, &ThreadAction::Archive, NOW)
        .expect("applies")
        .undo_token
        .expect("token");
    act(&store, threads[0], ThreadAction::Delete);
    let read = act(&store, threads[0], ThreadAction::MarkRead);
    store
        .undo(&both, NOW)
        .expect("undoes what is still current");
    assert_eq!(list(&store, View::Trash), [threads[0]]);
    assert_eq!(list(&store, View::Inbox), [threads[1]]);
    store
        .undo(&read, NOW)
        .expect("a different part of the thread is unaffected");
    let first = act(&store, threads[1], ThreadAction::Archive);
    act(&store, threads[1], ThreadAction::MoveToInbox);
    assert_eq!(
        store.undo(&first, NOW).expect_err("void").code,
        "undo_expired"
    );
}

#[test]
fn delete_forever_works_only_in_trash_and_junk() {
    let store = store();
    let message = mail(1, "a@x.example", "Zebra");
    let threads = ingest(&store, vec![message.clone(), mail(2, "b@x.example", "Two")]);
    act(&store, threads[0], ThreadAction::Delete);
    let refused = store
        .apply(&threads, &ThreadAction::DeleteForever, NOW)
        .expect_err("refuses");
    assert_eq!(refused.code, "not_in_trash");
    assert_eq!(
        list(&store, View::Trash),
        [threads[0]],
        "nothing was deleted"
    );

    let applied = store
        .apply(&threads[..1], &ThreadAction::DeleteForever, NOW)
        .expect("deletes");
    assert!(applied.undo_token.is_none() && applied.changed == threads[..1]);
    assert!(store.thread(threads[0]).is_err() && search(&store, "zebra").is_empty());

    // The server still has to move it before it can be removed there.
    assert_eq!(
        due(&store, NOW + MINUTE),
        [("INBOX".to_owned(), 1, to(FolderRole::Trash))]
    );
    let early = store.ingest(vec![message.clone()], NOW).expect("ingests");
    assert_eq!(early.inserted, 0, "still in the inbox there, but gone here");
    finish_due(&store, NOW + MINUTE);
    let report = store
        .ingest(vec![in_folder(message, "Trash", 5)], NOW)
        .expect("ingests");
    assert_eq!(report.inserted, 0, "deleted mail does not come back");
    assert_eq!(
        due(&store, NOW + MINUTE),
        [("Trash".to_owned(), 5, Expunge)]
    );
}

#[test]
fn restoring_from_trash_puts_each_message_where_it_belongs() {
    let store = store();
    let id = ingest_one(&store, mail(1, "anna@client.example", "Hello"));
    let mut reply = sent(1, "anna@client.example", "Re: Hello");
    reply.in_reply_to = Some("<m1@mail.example>".into());
    ingest(&store, vec![reply]);
    act(&store, id, ThreadAction::Delete);
    assert!(list(&store, View::Sent).is_empty());
    act(&store, id, ThreadAction::MoveToInbox);
    assert_eq!(
        (list(&store, View::Inbox), list(&store, View::Sent)),
        (vec![id], vec![id])
    );
    act(&store, id, ThreadAction::Junk);
    assert_eq!(list(&store, View::Junk), [id]);
    assert_eq!(
        list(&store, View::Sent),
        [id],
        "the user's own reply is not junk"
    );
}

#[test]
fn gmail_labels_move_once_and_keep_all_mail() {
    let store = store_with(MailProvider::Gmail);
    let message = mail(1, "anna@client.example", "Hello");
    let threads = ingest(
        &store,
        vec![in_folder(message.clone(), "Archive", 50), message],
    );
    let id = threads[0];
    act(&store, id, ThreadAction::Archive);
    assert_eq!(
        due(&store, NOW + MINUTE),
        [("INBOX".to_owned(), 1, to(FolderRole::Archive))]
    );
    finish_due(&store, NOW + MINUTE);
    act(&store, id, ThreadAction::MoveToInbox);
    assert_eq!(
        due(&store, NOW + MINUTE),
        [("Archive".to_owned(), 50, to(FolderRole::Inbox))]
    );
    finish_due(&store, NOW + MINUTE);
    act(&store, id, ThreadAction::Delete);
    assert_eq!(list(&store, View::Trash), [id]);
    assert!(list(&store, View::Archive).is_empty());
    assert_eq!(
        due(&store, NOW + MINUTE).len(),
        1,
        "one move clears every label"
    );
}

#[test]
fn a_missing_folder_is_filled_in_when_the_server_reports_it() {
    let store = Store::open_in_memory().expect("opens");
    store
        .insert_account(&account("a", ME, MailProvider::Custom))
        .expect("adds");
    open(&store, "a", "INBOX", FolderRole::Inbox, 1);
    let id = ingest_one(&store, mail(1, "anna@client.example", "Hello"));
    act(&store, id, ThreadAction::Archive);
    assert_eq!(list(&store, View::Archive), [id]);
    assert_eq!(
        store.folder_states("a").expect("reads").len(),
        1,
        "a stand-in is not reported"
    );
    open(&store, "a", "All", FolderRole::Archive, 1);
    ingest(
        &store,
        vec![in_folder(mail(1, "anna@client.example", "Hello"), "All", 3)],
    );
    assert_eq!(list(&store, View::Archive), [id]);
    assert_eq!(summary(&store, id).message_count, 1);
}

#[test]
fn snoozed_mail_leaves_and_returns() {
    let store = store();
    let id = ingest_one(&store, mail(1, "anna@client.example", "Hello"));
    let until = NOW + 10 * MINUTE;
    act(&store, id, ThreadAction::Snooze { until });
    assert!(list(&store, View::Inbox).is_empty());
    assert_eq!(list(&store, View::Snoozed), [id]);
    assert_eq!(store.counts(None, NOW).expect("counts").snoozed, 1);
    assert!(store.wake_snoozed(until - 1).expect("wakes").is_empty());
    let later = store.threads(&query(View::Inbox), until).expect("lists");
    assert_eq!(
        later.items.len(),
        1,
        "due mail shows even before the timer runs"
    );
    assert_eq!(store.wake_snoozed(until).expect("wakes"), [id]);
    assert_eq!(summary(&store, id).snoozed_until, None);

    act(&store, id, ThreadAction::Snooze { until });
    let mut reply = mail(2, "anna@client.example", "Re: Hello");
    reply.in_reply_to = Some("<m1@mail.example>".into());
    assert_eq!(
        ingest(&store, vec![reply]),
        [id],
        "a reply wakes it at once"
    );
    assert_eq!(list(&store, View::Inbox), [id]);

    let past = store
        .apply(&[id], &ThreadAction::Snooze { until: NOW }, NOW)
        .expect_err("refuses");
    assert_eq!(past.code, "invalid_snooze");
    act(&store, id, ThreadAction::Archive);
    let away = store
        .apply(&[id], &ThreadAction::Snooze { until }, NOW)
        .expect_err("refuses");
    assert_eq!(away.code, "not_in_inbox");
}

#[test]
fn actions_that_change_nothing_say_so() {
    let store = store();
    let id = ingest_one(&store, mail(1, "anna@client.example", "Hello"));
    let applied = store
        .apply(&[id, id, 999], &ThreadAction::Unfavourite, NOW)
        .expect("applies");
    assert!(applied.changed.is_empty() && applied.undo_token.is_none());
    let twice = store
        .apply(&[id, id], &ThreadAction::MarkRead, NOW)
        .expect("applies");
    assert_eq!(twice.changed, [id]);
    assert_eq!(
        store
            .apply(&[999], &ThreadAction::Archive, NOW)
            .expect_err("unknown")
            .code,
        "not_found"
    );
    let nothing = store.apply(&[], &ThreadAction::Archive, NOW);
    assert!(nothing.expect("nothing to do").changed.is_empty());
    let bad = ThreadAction::Categorize {
        category_id: Some("nope".into()),
        learn: false,
    };
    assert_eq!(
        store.apply(&[id], &bad, NOW).expect_err("unknown").code,
        "not_found"
    );
    assert_eq!(
        store.undo("made-up", NOW).expect_err("unknown").code,
        "undo_expired"
    );
}

/// Who wrote a message, for `mailbox_of`.
#[derive(Clone, Copy)]
enum By {
    Someone,
    Me,
    MeToMe,
}

/// A store with one conversation: who wrote each message and the folders it is in.
fn mailbox_of(provider: MailProvider, messages: &[(By, &[&str])], snoozed: bool) -> Store {
    let store = store_with(provider);
    open(&store, "a", "Drafts", FolderRole::Drafts, 1);
    let mut uid = 0;
    for (n, (by, folders)) in (1..).zip(messages) {
        let mut message = match by {
            By::Someone => mail(n, "anna@client.example", "Hello"),
            By::Me => sent(n, "anna@client.example", "Hello"),
            By::MeToMe => sent(n, ME, "Hello"),
        };
        if n > 1 {
            message.references = vec!["<first@mail.example>".into()];
        } else {
            message.message_id = Some("<first@mail.example>".into());
        }
        for folder in *folders {
            uid += 1;
            ingest(&store, vec![in_folder(message.clone(), folder, uid)]);
        }
    }
    if snoozed {
        let until = NOW + 10 * MINUTE;
        act(&store, only_thread(&store), ThreadAction::Snooze { until });
    }
    store
}

fn only_thread(store: &Store) -> ThreadId {
    let views = [
        View::Inbox,
        View::Snoozed,
        View::Sent,
        View::Archive,
        View::Trash,
        View::Junk,
    ];
    let mut found: Vec<_> = views.into_iter().flat_map(|v| list(store, v)).collect();
    // Mail to oneself that was archived is in no list, and only a search finds it.
    found.extend(search(store, "hello"));
    found.sort_unstable();
    found.dedup();
    assert_eq!(found.len(), 1, "one conversation");
    found[0]
}

#[test]
fn a_conversation_says_what_can_be_done_exactly_when_that_changes_something() {
    use By::{Me, MeToMe, Someone};
    const INBOX: &str = "INBOX";
    // What can be done: archive, move to the inbox, mark as junk, snooze.
    type Case = (&'static [(By, &'static [&'static str])], bool, &'static str);
    let cases: &[Case] = &[
        (&[(Someone, &[INBOX])], false, "archive junk snooze"),
        (&[(Someone, &[INBOX])], true, "archive inbox junk snooze"),
        (&[(Someone, &["Archive"])], false, "inbox junk"),
        (&[(Someone, &["Projects"])], false, "inbox junk"),
        (&[(Someone, &["Trash"])], false, "archive inbox junk"),
        (&[(Someone, &["Junk"])], false, "archive inbox"),
        // Labels: one message in several folders.
        (
            &[(Someone, &["Archive", INBOX])],
            false,
            "archive junk snooze",
        ),
        (&[(Someone, &["Archive", "Projects"])], false, "inbox junk"),
        (&[(Someone, &["Archive", "Sent"])], false, ""),
        // What the user wrote.
        (&[(Me, &["Sent"])], false, ""),
        (&[(Me, &["Archive"])], false, ""),
        (&[(Me, &["Archive", "Sent"])], false, ""),
        (&[(Me, &[INBOX])], false, "archive snooze"),
        (&[(Me, &["Trash"])], false, "archive inbox"),
        (&[(Me, &["Junk"])], false, "archive inbox"),
        (&[(MeToMe, &["Sent"])], false, ""),
        (&[(MeToMe, &["Sent", INBOX])], false, "archive snooze"),
        (&[(MeToMe, &[INBOX])], false, "archive junk snooze"),
        (&[(MeToMe, &["Archive"])], false, "inbox junk"),
        (&[(MeToMe, &["Trash"])], false, "archive inbox junk"),
        // Conversations with messages in different places.
        (
            &[(Someone, &[INBOX]), (Me, &["Sent"])],
            false,
            "archive junk snooze",
        ),
        (
            &[(Someone, &[INBOX]), (Me, &["Sent"])],
            true,
            "archive inbox junk snooze",
        ),
        (
            &[(Someone, &["Archive"]), (Me, &["Sent"])],
            false,
            "inbox junk",
        ),
        (
            &[(Someone, &["Trash"]), (Me, &["Sent"])],
            false,
            "archive inbox junk",
        ),
        (
            &[(Me, &["Trash"]), (Someone, &["Archive"])],
            false,
            "archive inbox junk",
        ),
        (
            &[(Someone, &["Trash"]), (Someone, &[INBOX])],
            false,
            "archive inbox junk snooze",
        ),
        (
            &[(Someone, &["Junk"]), (Someone, &[INBOX])],
            false,
            "archive inbox junk snooze",
        ),
        (
            &[(Someone, &["Junk"]), (Me, &["Sent"])],
            false,
            "archive inbox",
        ),
        // A draft's copy that the server keeps is not part of it.
        (&[(Me, &["Sent"]), (Me, &["Drafts"])], false, ""),
        (
            &[(Someone, &["Archive"]), (Me, &["Drafts"])],
            false,
            "inbox junk",
        ),
    ];
    let until = NOW + 60 * MINUTE;
    for provider in [MailProvider::Custom, MailProvider::Gmail] {
        for (n, (messages, snoozed, expected)) in cases.iter().enumerate() {
            let fresh = || {
                let store = mailbox_of(provider, messages, *snoozed);
                let id = only_thread(&store);
                (store, id)
            };
            let (store, id) = fresh();
            let can = summary(&store, id).can;
            let mut changing = Vec::new();
            for (name, action, said) in [
                ("archive", ThreadAction::Archive, can.archive),
                ("inbox", ThreadAction::MoveToInbox, can.move_to_inbox),
                ("junk", ThreadAction::Junk, can.junk),
                ("snooze", ThreadAction::Snooze { until }, can.snooze),
            ] {
                let (store, id) = fresh();
                let changes = match store.apply(&[id], &action, NOW) {
                    Ok(applied) => !applied.changed.is_empty(),
                    Err(error) => {
                        assert_eq!(error.code, "not_in_inbox");
                        false
                    }
                };
                assert_eq!(said, changes, "{provider:?}, case {n}, {name}");
                changing.extend(changes.then_some(name));
            }
            assert_eq!(changing.join(" "), *expected, "{provider:?}, case {n}");
        }
    }
}

#[test]
fn only_the_conversations_that_changed_are_named() {
    let store = store();
    let id = ingest_one(&store, mail(1, "anna@client.example", "Hello"));
    ingest(&store, vec![sent(1, "bo@client.example", "Lunch")]);
    let only_sent = list(&store, View::Sent)[0];
    let both = store
        .apply(&[only_sent, id], &ThreadAction::Archive, NOW)
        .expect("applies");
    assert_eq!(both.changed, [id]);
    let none = store
        .apply(&[only_sent], &ThreadAction::Junk, NOW)
        .expect("applies");
    assert!(none.changed.is_empty() && none.undo_token.is_none());
}

#[test]
fn undo_survives_a_deleted_category() {
    let store = store();
    let id = ingest_one(&store, mail(1, "anna@client.example", "Hello"));
    act(
        &store,
        id,
        ThreadAction::Categorize {
            category_id: Some("travel".into()),
            learn: false,
        },
    );
    let token = act(
        &store,
        id,
        ThreadAction::Categorize {
            category_id: Some("money".into()),
            learn: false,
        },
    );
    store.delete_category("travel").expect("deletes");
    store.undo(&token, NOW).expect("undoes");
    assert_eq!(summary(&store, id).category_id, None);
}
