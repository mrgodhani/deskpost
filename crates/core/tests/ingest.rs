mod common;

use common::*;
use sortwren_core::Store;
use sortwren_core::model::*;

#[test]
fn the_same_message_is_stored_once() {
    let store = store();
    let first = store
        .ingest(vec![mail(1, "anna@client.example", "Hello")], NOW)
        .expect("ingests");
    assert_eq!((first.inserted, first.new_inbox_threads.len()), (1, 1));
    let again = store
        .ingest(vec![mail(1, "anna@client.example", "Hello")], NOW)
        .expect("ingests");
    assert_eq!((again.inserted, again.new_inbox_threads.len()), (0, 0));

    let mut nameless = mail(2, "anna@client.example", "No id");
    nameless.message_id = None;
    ingest(&store, vec![nameless.clone()]);
    let again = store.ingest(vec![nameless], NOW).expect("ingests");
    assert_eq!(again.inserted, 0, "matched by content");
    assert_eq!(list(&store, View::Inbox).len(), 2);
}

#[test]
fn a_move_on_the_server_updates_the_message_instead_of_copying_it() {
    let store = store();
    let id = ingest_one(&store, mail(1, "anna@client.example", "Hello"));
    let moved = store
        .ingest(
            vec![in_folder(
                mail(1, "anna@client.example", "Hello"),
                "Archive",
                40,
            )],
            NOW,
        )
        .expect("ingests");
    assert_eq!(moved.inserted, 0);
    store.retain_uids("a", "INBOX", &[], 1).expect("follows");
    assert!(list(&store, View::Inbox).is_empty());
    assert_eq!(list(&store, View::Archive), [id]);
    assert_eq!(summary(&store, id).message_count, 1);
}

#[test]
fn a_message_seen_leaving_before_it_arrives_keeps_its_category() {
    let store = store();
    let id = ingest_one(&store, mail(1, "anna@client.example", "Hello"));
    act(
        &store,
        id,
        ThreadAction::Categorize {
            category_id: Some("clients".into()),
            learn: false,
        },
    );
    store.retain_uids("a", "INBOX", &[], 1).expect("follows");
    assert_eq!(store.thread(id).expect_err("hidden").code, "not_found");
    assert!(search(&store, "Hello").is_empty());
    ingest(
        &store,
        vec![in_folder(
            mail(1, "anna@client.example", "Hello"),
            "Archive",
            40,
        )],
    );
    assert_eq!(list(&store, View::Archive), [id]);
    assert_eq!(summary(&store, id).category_id.as_deref(), Some("clients"));
}

#[test]
fn a_message_gone_from_the_server_for_a_week_is_deleted() {
    let store = store();
    let id = ingest_one(&store, mail(1, "anna@client.example", "Hello"));
    store.retain_uids("a", "INBOX", &[], 1).expect("follows");
    store.ingest(Vec::new(), NOW).expect("starts the clock");
    store
        .ingest(Vec::new(), NOW + 8 * 24 * 60 * MINUTE)
        .expect("cleans up");
    let back = store
        .ingest(vec![mail(1, "anna@client.example", "Hello")], NOW)
        .expect("ingests");
    assert_eq!(back.inserted, 1);
    assert_ne!(back.new_inbox_threads, [id]);
}

#[test]
fn retain_only_judges_the_range_it_was_given() {
    let store = store();
    ingest(
        &store,
        vec![mail(1, "a@x.example", "Old"), mail(9, "b@x.example", "New")],
    );
    store.retain_uids("a", "INBOX", &[], 5).expect("follows");
    let left = store
        .threads(&query(View::Inbox), NOW)
        .expect("lists")
        .items;
    assert_eq!(
        left.iter().map(|t| t.subject.as_str()).collect::<Vec<_>>(),
        ["Old"]
    );
    store
        .retain_uids("a", "Unknown", &[], 1)
        .expect("ignores a folder it does not know");
}

#[test]
fn replies_join_their_conversation_in_any_order() {
    let store = store();
    let mut reply = mail(3, "anna@client.example", "Re: Plan");
    reply.references = vec!["<m1@mail.example>".into(), "m2@mail.example".into()];
    let late = ingest_one(&store, reply);
    let first = ingest_one(&store, mail(1, "anna@client.example", "Plan"));
    assert_eq!(first, late, "the start joins the reply that came first");
    let mut second = sent(2, "anna@client.example", "Re: Plan");
    second.message_id = Some("<m2@mail.example>".into());
    second.in_reply_to = Some("<m1@mail.example>".into());
    ingest(&store, vec![second]);
    let detail = store.thread(late).expect("reads");
    assert_eq!(detail.messages.len(), 3);
    assert_eq!(detail.summary.subject, "Plan");
    assert!(detail.messages.is_sorted_by_key(|m| m.date));
}

#[test]
fn two_threads_joined_by_a_missing_parent_become_one() {
    let store = store();
    let mut one = mail(2, "anna@client.example", "Re: Plan");
    one.in_reply_to = Some("<m1@mail.example>".into());
    // Refers to its parent only through a message nobody has.
    let mut two = mail(3, "bo@client.example", "Re: Plan");
    two.references = vec!["<gone@mail.example>".into()];
    let mut parent = mail(1, "anna@client.example", "Plan");
    parent.references = vec!["<gone@mail.example>".into()];
    let threads = ingest(&store, vec![one, two]);
    assert_eq!(threads.len(), 2);
    act(
        &store,
        threads[0],
        ThreadAction::Categorize {
            category_id: Some("money".into()),
            learn: false,
        },
    );
    ingest(&store, vec![parent]);
    let left = store
        .threads(&query(View::Inbox), NOW)
        .expect("lists")
        .items;
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].message_count, 3);
    assert_eq!(
        left[0].category_id.as_deref(),
        Some("money"),
        "the user's choice survives"
    );
}

#[test]
fn accounts_do_not_share_threads_or_message_ids() {
    let store = store();
    add_account(&store, "b", "me@other.example", MailProvider::Custom);
    let mut other = mail(1, "anna@client.example", "Hello");
    other.account_id = "b".into();
    let threads = ingest(&store, vec![mail(1, "anna@client.example", "Hello"), other]);
    assert_eq!(threads.len(), 2);
    let only_b = ThreadQuery {
        account_id: Some("b".into()),
        ..query(View::Inbox)
    };
    assert_eq!(ids(&store, &only_b).len(), 1);
}

#[test]
fn a_note_to_self_is_in_both_folders() {
    let store = store();
    let mut note = sent(1, ME, "Remember");
    note.message_id = Some("<note@mail.example>".into());
    ingest(&store, vec![note.clone(), in_folder(note, "INBOX", 1)]);
    assert_eq!(list(&store, View::Inbox).len(), 1);
    assert_eq!(list(&store, View::Sent).len(), 1);
}

#[test]
fn changed_uid_validity_forgets_uids_but_not_mail() {
    let store = store();
    let id = ingest_one(&store, mail(1, "anna@client.example", "Hello"));
    act(&store, id, ThreadAction::Favourite);
    open(&store, "a", "INBOX", FolderRole::Inbox, 2);
    assert_eq!(list(&store, View::Inbox), [id]);
    assert_eq!(
        due(&store, NOW + MINUTE),
        [],
        "the old UID now means another message"
    );
    ingest(
        &store,
        vec![in_folder(
            mail(1, "anna@client.example", "Hello"),
            "INBOX",
            77,
        )],
    );
    assert_eq!(
        due(&store, NOW + MINUTE),
        [("INBOX".into(), 77, RemoteChange::SetFlagged { value: true })]
    );
    assert_eq!(
        store.folder_states("a").expect("reads").len(),
        FOLDERS.len()
    );
}

#[test]
fn remote_flags_are_followed_unless_a_local_change_is_waiting() {
    let store = store();
    let id = ingest_one(&store, mail(1, "anna@client.example", "Hello"));
    let read = FlagState {
        uid: 1,
        seen: true,
        flagged: true,
    };
    store
        .apply_flags(
            "a",
            "INBOX",
            &[
                read,
                FlagState {
                    uid: 99,
                    seen: true,
                    flagged: false,
                },
            ],
        )
        .expect("applies");
    let now = summary(&store, id);
    assert!(!now.unread && now.favourite);

    act(&store, id, ThreadAction::MarkUnread);
    store.apply_flags("a", "INBOX", &[read]).expect("applies");
    assert!(summary(&store, id).unread, "the queued change wins");
    finish_due(&store, NOW + MINUTE);
    store.apply_flags("a", "INBOX", &[read]).expect("applies");
    assert!(!summary(&store, id).unread);
}

#[test]
fn wrong_clocks_cannot_pin_mail_to_the_top() {
    let store = store();
    let mut future = mail(1, "spam@x.example", "From the future");
    future.date = NOW * 2;
    let mut undated = mail(2, "a@x.example", "No date");
    undated.date = 0;
    for id in ingest(&store, vec![future, undated]) {
        assert_eq!(summary(&store, id).last_date, NOW);
    }
}

#[test]
fn an_unknown_account_is_refused_and_nothing_is_saved() {
    let store = store();
    let mut lost = mail(2, "a@x.example", "Lost");
    lost.account_id = "nobody".into();
    let error = store
        .ingest(vec![mail(1, "a@x.example", "Fine"), lost], NOW)
        .expect_err("refuses");
    assert_eq!(error.code, "not_found");
    assert!(list(&store, View::Inbox).is_empty());
}

#[test]
fn removing_an_account_removes_its_mail_everywhere() {
    let store = store();
    ingest(
        &store,
        vec![
            mail(1, "anna@client.example", "Quarterly report"),
            sent(1, "x@y.example", "Hi"),
        ],
    );
    store.remove_account("a").expect("removes");
    assert!(store.accounts().expect("lists").is_empty());
    assert!(list(&store, View::Inbox).is_empty() && search(&store, "quarterly").is_empty());
    assert!(store.contacts("", 10).expect("lists").is_empty());
    assert_eq!(
        store.remove_account("a").expect_err("gone").code,
        "not_found"
    );
}

#[test]
fn accounts_are_saved_patched_and_unique() {
    let store = store();
    let saved = store.account("a").expect("reads");
    assert_eq!(
        (saved.imap.port, saved.provider),
        (993, MailProvider::Custom)
    );
    assert!(!saved.ai_auto_sort);
    let patch = AccountPatch {
        ai_auto_sort: Some(true),
        ai_auto_sort_provider: Some(AiProvider::Openai),
        signature: Some("Robin".into()),
        ..AccountPatch::default()
    };
    let patched = store.patch_account("a", &patch).expect("patches");
    assert!(patched.ai_auto_sort);
    assert_eq!(patched.ai_auto_sort_provider, Some(AiProvider::Openai));
    assert_eq!(
        (patched.signature.as_str(), patched.display_name.as_str()),
        ("Robin", "Robin Example")
    );
    let twin = account("z", "ME@studio.example", MailProvider::Custom);
    assert_eq!(
        store.insert_account(&twin).expect_err("refuses").code,
        "account_exists"
    );
    assert_eq!(
        store
            .insert_account(&account("y", "nope", MailProvider::Custom))
            .expect_err("refuses")
            .code,
        "invalid_account"
    );
    assert_eq!(
        store
            .patch_account("nobody", &patch)
            .expect_err("refuses")
            .code,
        "not_found"
    );
}

#[test]
fn everything_survives_reopening_and_erasing_starts_over() {
    let folder = tempfile::tempdir().expect("temp folder");
    let path = folder.path().join("mail.db");
    let store = Store::create(&path, &file_key(1)).expect("creates");
    add_account(&store, "a", ME, MailProvider::Custom);
    let id = ingest_one(&store, mail(1, "anna@client.example", "Zanzibar"));
    store.delete_category("travel").expect("deletes");
    drop(store);

    let store = Store::open(&path, &file_key(1)).expect("opens again");
    assert_eq!(search(&store, "zanzibar"), [id]);
    assert_eq!(
        store.categories().expect("lists").len(),
        5,
        "categories are seeded once"
    );
    let secrets = ["mail:a", "ai:openai", "mail:a"].map(String::from);
    store.erase_all(&secrets).expect("erases");
    store.compact().expect("compacts");
    assert!(store.accounts().expect("lists").is_empty() && search(&store, "zanzibar").is_empty());
    assert_eq!(store.categories().expect("lists").len(), 6);
    assert!(!contains(&decrypted(&path, 1), b"zanzibar"));
    let noted = || store.secrets_to_delete().expect("lists");
    assert_eq!(noted(), ["ai:openai", "mail:a"]);
    store.secret_done("mail:a").expect("saves");
    assert_eq!(noted(), ["ai:openai"]);
    add_account(&store, "a", ME, MailProvider::Custom);
    ingest_one(&store, mail(1, "anna@client.example", "Hello again"));
}

#[test]
fn deleted_words_do_not_stay_in_the_file() {
    let folder = tempfile::tempdir().expect("temp folder");
    let path = folder.path().join("mail.db");
    let store = Store::create(&path, &file_key(1)).expect("creates");
    add_account(&store, "a", ME, MailProvider::Custom);
    let mut secret = mail(1, "anna@client.example", "Hello");
    secret.text = "The word is xylophonist.".into();
    let id = ingest_one(&store, secret);
    ingest_one(&store, mail(2, "bo@client.example", "Other"));
    act(&store, id, ThreadAction::Delete);
    store
        .apply(&[id], &ThreadAction::DeleteForever, NOW)
        .expect("deletes");
    drop(store);
    let pages = decrypted(&path, 1);
    assert!(contains(&pages, b"bo@client.example"), "the rest is there");
    assert!(!contains(&pages, b"xylophonist"));
}

/// Removing an account goes one of two ways, depending on how much mail stays.
#[test]
fn a_removed_account_leaves_no_words_and_the_rest_can_be_searched() {
    for (going, staying) in [(3, 2), (1, 250)] {
        let folder = tempfile::tempdir().expect("temp folder");
        let path = folder.path().join("mail.db");
        let store = Store::create(&path, &file_key(1)).expect("creates");
        add_account(&store, "a", ME, MailProvider::Custom);
        add_account(&store, "b", "b@studio.example", MailProvider::Custom);
        let texts = |id: &str, count, word: &str| {
            let one = |uid| IncomingMessage {
                account_id: id.into(),
                text: format!("The word is {word}."),
                ..mail(uid, "anna@client.example", "Hello")
            };
            (1..=count).map(one).collect()
        };
        ingest(&store, texts("a", going, "xylophonist"));
        ingest(&store, texts("b", staying, "zanzibar"));

        store.remove_account("a").expect("removes");
        assert!(search(&store, "xylophonist").is_empty());
        let found = search(&store, "zanzibar");
        assert_eq!(found.len(), (staying as usize).min(50));

        // The index still forgets words when a single message goes.
        store
            .apply(&found[..1], &ThreadAction::Delete, NOW)
            .expect("moves to Trash");
        store
            .apply(&found[..1], &ThreadAction::DeleteForever, NOW)
            .expect("deletes");
        let left = store.threads(&query(View::Inbox), NOW).expect("lists");
        assert_eq!(left.items.len(), (staying as usize - 1).min(50));
        store.remove_account("b").expect("removes");
        assert!(search(&store, "zanzibar").is_empty());

        drop(store);
        let pages = decrypted(&path, 1);
        assert!(!contains(&pages, b"xylophonist") && !contains(&pages, b"zanzibar"));
    }
}

/// Deleting goes one of two ways, depending on how much of the mail goes.
#[test]
fn mail_deleted_for_good_leaves_no_words() {
    for (going, staying) in [(30, 20), (1, 450)] {
        let folder = tempfile::tempdir().expect("temp folder");
        let path = folder.path().join("mail.db");
        let store = Store::create(&path, &file_key(1)).expect("creates");
        add_account(&store, "a", ME, MailProvider::Custom);
        // Every message has a word of its own, in letters only.
        let own = |uid: u32| {
            let letter = |n: u32| char::from(b'a' + u8::try_from(n % 26).expect("a letter"));
            let tail = [letter(uid), letter(uid / 26), letter(uid * 7)];
            format!("xylophonist{}", tail.iter().collect::<String>())
        };
        let trash = |uid| IncomingMessage {
            text: format!("The word is {}.", own(uid)),
            folder: "Trash".into(),
            ..mail(uid, "anna@client.example", "Hello")
        };
        let stay = |uid| IncomingMessage {
            text: "The word is zanzibar.".into(),
            ..mail(uid, "anna@client.example", "Hello")
        };
        ingest(&store, (1..=going).map(trash).collect());
        ingest(&store, (1001..=1000 + staying).map(stay).collect());
        let forever = |threads: &[ThreadId]| {
            store
                .apply(threads, &ThreadAction::DeleteForever, NOW)
                .expect("deletes")
        };
        let threads = list(&store, View::Trash);
        assert_eq!(threads.len(), going as usize);
        forever(&threads);
        assert!(list(&store, View::Trash).is_empty());
        assert!(search(&store, "xylophonist").is_empty());
        assert_eq!(search(&store, "zanzibar").len(), (staying as usize).min(50));

        // The index still forgets words when one message goes on its own.
        ingest(&store, vec![trash(900)]);
        forever(&list(&store, View::Trash));
        assert!(search(&store, "xylophonist").is_empty());

        store.close().expect("closes");
        let pages = decrypted(&path, 1);
        assert!(!contains(&pages, b"xylophonist"));
        // The index leaves out what a word shares with the one before it.
        for uid in 1..=going {
            let word = own(uid);
            assert!(!contains(&pages, &word.as_bytes()[4..]), "{word}");
        }
        assert!(contains(&pages, b"zanzibar"));
    }
}

/// The words of mail that expires go the same way.
#[test]
fn expired_mail_leaves_no_words() {
    let folder = tempfile::tempdir().expect("temp folder");
    let path = folder.path().join("mail.db");
    let store = Store::create(&path, &file_key(1)).expect("creates");
    add_account(&store, "a", ME, MailProvider::Custom);
    let word = |uid, word: &str| IncomingMessage {
        text: format!("The word is {word}."),
        ..mail(uid, "anna@client.example", "Hello")
    };
    ingest(&store, (1..=30).map(|n| word(n, "xylophonist")).collect());
    ingest(&store, vec![word(31, "zanzibar")]);
    store.retain_uids("a", "INBOX", &[31], 1).expect("follows");
    let days = |n: i64| NOW + n * 24 * 60 * MINUTE;
    store.ingest(Vec::new(), days(0)).expect("notes the time");
    store.ingest(Vec::new(), days(6)).expect("waits");
    store.ingest(Vec::new(), days(8)).expect("deletes");
    assert_eq!(search(&store, "zanzibar").len(), 1);
    store.close().expect("closes");
    let pages = decrypted(&path, 1);
    assert!(!contains(&pages, b"xylophonist") && contains(&pages, b"zanzibar"));
}

fn auto_sort(on: bool, provider: Option<AiProvider>) -> AccountPatch {
    AccountPatch {
        ai_auto_sort: Some(on),
        ai_auto_sort_provider: provider,
        ..AccountPatch::default()
    }
}

#[test]
fn automatic_sorting_is_agreed_to_for_one_provider() {
    let store = store();
    let error = store.patch_account("a", &auto_sort(true, None));
    assert_eq!(error.expect_err("needs one").code, "ai_provider_missing");
    assert!(!store.account("a").expect("reads").ai_auto_sort);

    let agreed = auto_sort(true, Some(AiProvider::Openai));
    store.patch_account("a", &agreed).expect("switches on");
    store
        .forget_ai_provider(AiProvider::Anthropic)
        .expect("another provider");
    assert!(store.account("a").expect("reads").ai_auto_sort);

    store
        .save_settings(&Settings {
            default_ai_provider: Some(AiProvider::Openai),
            ..Settings::default()
        })
        .expect("saves");
    store
        .forget_ai_provider(AiProvider::Openai)
        .expect("forgets");
    let account = store.account("a").expect("reads");
    assert!(!account.ai_auto_sort && account.ai_auto_sort_provider.is_none());
    assert_eq!(
        store.settings().expect("reads").default_ai_provider,
        None,
        "a new key must not bring it back"
    );
}

const DAY: Millis = 24 * 60 * MINUTE;

/// The folders without "Archive", and with `added`.
fn listed_with(added: Option<&'static str>) -> Vec<(&'static str, FolderRole)> {
    let mut listed = FOLDERS.to_vec();
    listed.retain(|(name, _)| *name != "Archive");
    listed.extend(added.map(|name| (name, FolderRole::Archive)));
    listed
}

fn follow(store: &Store, listed: &[(&str, FolderRole)], now: Millis) -> bool {
    store.retain_folders("a", listed, now).expect("compares")
}

fn archived_mail(store: &Store) -> ThreadId {
    let message = in_folder(mail(2, "a@x.example", "Old"), "Archive", 5);
    ingest(store, vec![message]);
    list(store, View::Archive)[0]
}

#[test]
fn a_renamed_folder_keeps_its_mail() {
    let store = store();
    let id = archived_mail(&store);
    assert!(!follow(&store, &FOLDERS, NOW), "nothing changed");
    assert!(follow(&store, &listed_with(Some("Archiv")), NOW));
    assert_eq!(list(&store, View::Archive), [id]);
    // Long after, although no reading has brought it again.
    store
        .ingest(vec![mail(9, "b@x.example", "New")], NOW + 30 * DAY)
        .expect("ingests");
    assert_eq!(search(&store, "Old"), [id]);
    assert!(!follow(&store, &listed_with(Some("Archiv")), NOW));
}

#[test]
fn a_folder_missing_from_one_list_loses_nothing() {
    let store = store();
    let id = archived_mail(&store);
    follow(&store, &listed_with(None), NOW);
    assert_eq!(list(&store, View::Archive), [id]);
    follow(&store, &FOLDERS, NOW + 6 * DAY);
    // The time starts again, so this is the first day without it.
    follow(&store, &listed_with(None), NOW + 10 * DAY);
    assert_eq!(list(&store, View::Archive), [id]);
    assert!(follow(&store, &listed_with(None), NOW + 18 * DAY));
    assert!(list(&store, View::Archive).is_empty());
    let states = store.folder_states("a").expect("reads");
    assert!(states.iter().all(|state| state.name != "Archive"));
}

#[test]
fn another_folder_takes_over_a_role() {
    let store = store();
    let old = archived_mail(&store);
    let id = ingest_one(&store, mail(1, "anna@client.example", "Hello"));
    act(&store, id, ThreadAction::Archive);
    finish_due(&store, NOW + MINUTE);
    // "Archive" still exists, but the user archives to "Kept" from now on.
    let mut listed = listed_with(Some("Kept"));
    listed.push(("Archive", FolderRole::Other));
    follow(&store, &listed, NOW);
    assert_eq!(list(&store, View::Archive).len(), 2, "both for now");
    act(&store, id, ThreadAction::Delete);
    assert_eq!(
        store.waiting_for_uid("a", "Kept").expect("reads"),
        ["m1@mail.example"],
        "what was on its way is looked for where it went"
    );
    assert!(follow(&store, &listed, NOW + 8 * DAY));
    assert!(!list(&store, View::Archive).contains(&old));
}

#[test]
fn a_folder_can_change_its_role() {
    let store = store();
    let id = archived_mail(&store);
    let mut listed = FOLDERS.to_vec();
    listed[1] = ("Archive", FolderRole::Junk);
    listed.retain(|(name, _)| *name != "Junk");
    assert!(follow(&store, &listed, NOW));
    assert_eq!(list(&store, View::Junk), [id]);
}

#[test]
fn a_waiting_change_is_dropped_only_after_a_search() {
    let store = store();
    let id = ingest_one(&store, mail(1, "anna@client.example", "Hello"));
    let token = act(&store, id, ThreadAction::Delete);
    finish_due(&store, NOW + MINUTE);
    store.undo(&token, NOW + MINUTE).expect("undoes");
    let later = NOW + 8 * DAY;
    store
        .ingest(vec![mail(9, "b@x.example", "New")], later)
        .expect("ingests");
    let waiting = || store.waiting_for_uid("a", "Trash").expect("reads");
    assert_eq!(waiting(), ["m1@mail.example"], "still there after 8 days");

    let give_up = |id, now| store.give_up_waiting("a", "Trash", id, now).expect("runs");
    let message = Some("m1@mail.example");
    assert!(!give_up(message, NOW + 2 * DAY), "too early");
    assert!(!give_up(None, later), "this one can be looked for");
    assert!(!give_up(Some("other@mail.example"), later));
    assert!(give_up(message, later));
    assert!(waiting().is_empty());
}

#[test]
fn mail_on_its_way_to_a_renamed_folder_arrives_there() {
    let store = store();
    let id = ingest_one(&store, mail(1, "anna@client.example", "Hello"));
    act(&store, id, ThreadAction::Archive);
    finish_due(&store, NOW + MINUTE);
    let mut listed = FOLDERS.to_vec();
    listed[1] = ("Archived mail", FolderRole::Archive);
    assert!(follow(&store, &listed, NOW));
    assert_eq!(list(&store, View::Archive), [id], "still there");
    act(&store, id, ThreadAction::MarkRead);
    assert!(due(&store, NOW + MINUTE).is_empty(), "its UID is unknown");
    assert_eq!(
        store.waiting_for_uid("a", "Archived mail").expect("reads"),
        ["m1@mail.example"]
    );
    store
        .found_uid("a", "Archived mail", "m1@mail.example", 44)
        .expect("saves");
    assert_eq!(
        due(&store, NOW + MINUTE),
        [(
            "Archived mail".to_owned(),
            44,
            RemoteChange::SetSeen { value: true }
        )]
    );
}

#[test]
fn keeps_where_answers_should_go() {
    let store = store();
    let id = ingest_one(
        &store,
        IncomingMessage {
            reply_to: vec![address("list@studio.example")],
            ..mail(1, "anna@client.example", "Hello")
        },
    );
    let detail = store.thread(id).expect("reads");
    assert_eq!(
        detail.messages[0].reply_to,
        [address("list@studio.example")]
    );
}

#[test]
fn copies_with_different_flags_do_not_change_back_and_forth() {
    let store = store();
    let one = mail(5, "anna@client.example", "Hello");
    let two = in_folder(one.clone(), "INBOX", 6);
    let id = ingest(&store, vec![one, two])[0];
    let flags = [(5, true), (6, false)].map(|(uid, seen)| FlagState {
        uid,
        seen,
        flagged: false,
    });
    for _ in 0..4 {
        store.apply_flags("a", "INBOX", &flags).expect("applies");
        assert!(summary(&store, id).unread, "the last copy counts");
    }
}
