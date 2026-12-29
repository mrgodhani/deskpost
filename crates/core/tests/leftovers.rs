//! SQLite leaves copies of rows that it moved in the unused part of a page. None may
//! outlast the mail they came from.

mod common;

use std::collections::HashSet;
use std::path::Path;

use common::*;
use sortwren_core::Store;
use sortwren_core::model::*;

/// The pages that have something between their list of cells and their first cell.
fn leftovers(path: &Path) -> Vec<usize> {
    let file = decrypted(path, 1);
    let used = |number: usize, page: &[u8]| {
        let start = if number == 1 { 100 } else { 0 };
        let short = |at| usize::from(u16::from_be_bytes([page[at], page[at + 1]]));
        let list = match page[start] {
            2 | 5 => start + 12,
            10 | 13 => start + 8,
            _ => return false,
        };
        // Other pages can start with the same byte.
        page.get(list + 2 * short(start + 3)..short(start + 5))
            .is_some_and(|unused| unused.iter().any(|byte| *byte != 0))
    };
    (1..)
        .zip(file.chunks(4096))
        .filter(|(number, page)| used(*number, page))
        .map(|(number, _)| number)
        .collect()
}

fn sound(path: &Path) {
    let result: String = opened(path)
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .expect("checks");
    assert_eq!(result, "ok");
}

/// Mail of different lengths, so that rows move. Every third is in Trash.
fn fill(store: &Store, account: &str) {
    let one = |uid: u32| {
        let words = |count: u32| format!("word{uid} ").repeat(count as usize);
        IncomingMessage {
            account_id: account.into(),
            subject: words(1 + uid * 7 % 12),
            text: words(1 + uid * 13 % 60),
            folder: if uid.is_multiple_of(3) {
                "Trash"
            } else {
                "INBOX"
            }
            .into(),
            ..mail(uid, "anna@client.example", "")
        }
    };
    for batch in 0..8 {
        ingest(store, (batch * 60 + 1..=batch * 60 + 60).map(one).collect());
    }
}

/// Fills a file, and says what is left in it after `work`.
fn after(work: impl FnOnce(&Store)) -> Vec<usize> {
    let folder = tempfile::tempdir().expect("temp folder");
    let path = folder.path().join("mail.db");
    let store = Store::create(&path, &file_key(1)).expect("creates");
    add_account(&store, "a", ME, MailProvider::Custom);
    add_account(&store, "b", "b@studio.example", MailProvider::Custom);
    fill(&store, "a");
    fill(&store, "b");
    work(&store);
    store.close().expect("closes");
    sound(&path);
    leftovers(&path)
}

#[test]
fn sqlite_leaves_copies_of_rows_it_moved() {
    // Proves that the tests below would find them.
    assert_ne!(after(|_| ()), Vec::<usize>::new());
}

#[test]
fn mail_deleted_for_good_leaves_no_copies() {
    let left = after(|store| {
        let trash = list(store, View::Trash);
        assert!(!trash.is_empty());
        store
            .apply(&trash, &ThreadAction::DeleteForever, NOW)
            .expect("deletes");
    });
    assert_eq!(left, Vec::<usize>::new());
}

/// So little goes that the index is changed instead of made anew, and it writes its
/// changes down late.
#[test]
fn a_message_deleted_from_a_conversation_that_stays_leaves_no_copies() {
    let left = after(|store| {
        let words = |n: u32| {
            let letter = |n: u32| char::from(b'a' + u8::try_from(n % 26).expect("a letter"));
            [letter(n * 7), letter(n / 26), letter(n * 3), letter(n)]
        };
        let old = IncomingMessage {
            text: (0..400)
                .map(|n| String::from_iter(words(n)) + " ")
                .collect(),
            folder: "Trash".into(),
            ..mail(1_001, "anna@client.example", "Plan")
        };
        let answer = IncomingMessage {
            references: vec!["<m1001@mail.example>".into()],
            ..mail(1_002, "anna@client.example", "Plan")
        };
        let id = ingest(store, vec![old, answer])[0];
        assert_eq!(summary(store, id).message_count, 2);
        store
            .apply(&[id], &ThreadAction::DeleteForever, NOW)
            .expect("deletes");
        assert_eq!(summary(store, id).message_count, 1);
    });
    assert_eq!(left, Vec::<usize>::new());
}

/// The search index lists the word that each of its pages starts with.
#[test]
fn the_list_of_pages_of_the_search_index_keeps_no_deleted_word() {
    let folder = tempfile::tempdir().expect("temp folder");
    let path = folder.path().join("mail.db");
    let store = Store::create(&path, &file_key(1)).expect("creates");
    add_account(&store, "a", ME, MailProvider::Custom);
    fill(&store, "a");
    // In the index, a word that goes is always between two that stay.
    let numbers = |odd: u32| (0..3_000).map(move |n| format!("w{}", 10_000 + 2 * n + odd));
    let long = |uid, folder: &str, odd| IncomingMessage {
        text: numbers(odd).collect::<Vec<_>>().join(" "),
        folder: folder.into(),
        ..mail(uid, "anna@client.example", &format!("Numbers {uid}"))
    };
    ingest(
        &store,
        vec![long(1_001, "Trash", 0), long(1_002, "INBOX", 1)],
    );
    let found = |view, word: String| {
        let query = ThreadQuery {
            search: Some(word),
            ..query(view)
        };
        ids(&store, &query)
    };
    let going = found(View::Trash, "w10000".into());
    assert_eq!(going.len(), 1);
    let ask_index = |what: &str| {
        opened(&path)
            .execute("INSERT INTO message_fts (message_fts) VALUES (?1)", [what])
            .expect("does it");
    };
    // The words of both now share pages, as they do after a while.
    ask_index("optimize");
    let deleted: HashSet<_> = numbers(0).collect();
    let listed = || {
        let connection = opened(&path);
        let mut rows = connection
            .prepare("SELECT substr(term, 2) FROM message_fts_idx WHERE length(term) > 1")
            .expect("prepares");
        rows.query_map([], |row| row.get::<_, Vec<u8>>(0))
            .expect("reads")
            .map(|term| String::from_utf8(term.expect("reads")).expect("is text"))
            .filter(|term| deleted.contains(term))
            .count()
    };
    assert_ne!(listed(), 0, "the test would find them");

    store
        .apply(&going, &ThreadAction::DeleteForever, NOW)
        .expect("deletes");
    assert_eq!(listed(), 0);
    let mut gone = numbers(0).step_by(50);
    assert!(gone.all(|word| found(View::Trash, word).is_empty()));
    let mut kept = numbers(1).step_by(10);
    assert!(kept.all(|word| found(View::Inbox, word).len() == 1));
    ask_index("integrity-check");
}

/// FTS5 joins the parts of its index in small steps, and mail can go between any two.
#[test]
fn an_index_that_is_being_merged_keeps_no_deleted_word() {
    let folder = tempfile::tempdir().expect("temp folder");
    let ask_index = |path: &Path, what: &str, pages: i64| {
        opened(path)
            .execute(
                "INSERT INTO message_fts (message_fts, rank) VALUES (?1, ?2)",
                rusqlite::params![what, pages],
            )
            .expect("does it");
    };
    for step in 1..=12 {
        let path = folder.path().join(format!("{step}.db"));
        let store = Store::create(&path, &file_key(1)).expect("creates");
        add_account(&store, "a", ME, MailProvider::Custom);
        ingest(
            &store,
            (1..=220)
                .map(|uid| mail(uid, "zoe@client.example", &format!("Note {uid}")))
                .collect(),
        );
        // Cyrillic comes after Latin, so the part with the words that go is used up first.
        let going: Vec<_> = (0..3_000).map(|n| format!("aqz{n}")).collect();
        let letters = || 'а'..='и';
        let staying: Vec<_> = letters()
            .flat_map(|a| {
                letters().flat_map(move |b| ('а'..='я').map(move |c| format!("{a}{b}{c}")))
            })
            .collect();
        for (uid, folder, words) in [(1_001, "Trash", &going), (1_002, "INBOX", &staying)] {
            let long = IncomingMessage {
                text: words.join(" "),
                folder: folder.into(),
                ..mail(uid, "zoe@client.example", &format!("Words {uid}"))
            };
            ingest(&store, vec![long]);
        }
        let pages: i64 = opened(&path)
            .query_row("SELECT COUNT(*) FROM message_fts_idx", [], |row| row.get(0))
            .expect("counts");
        // Less than nothing means all parts, not only those that are due.
        ask_index(&path, "merge", -pages * step / 12);

        let trash = list(&store, View::Trash);
        assert_eq!(trash.len(), 1);
        store
            .apply(&trash, &ThreadAction::DeleteForever, NOW)
            .expect("deletes");
        store.close().expect("closes");
        let file = decrypted(&path, 1);
        let left = file.windows(3).filter(|bytes| bytes == b"aqz").count();
        assert_eq!(left, 0, "after {step} of 12 steps");

        ask_index(&path, "integrity-check", 0);
        ask_index(&path, "merge", -10 * pages);
        ask_index(&path, "integrity-check", 0);
        let store = Store::open(&path, &file_key(1)).expect("opens");
        for word in staying.iter().step_by(200) {
            let query = ThreadQuery {
                search: Some(word.clone()),
                ..query(View::Inbox)
            };
            assert_eq!(ids(&store, &query).len(), 1, "{word}");
        }
    }
}

/// With much to take out of the index, FTS5 would do it in several goes. A shortcut to
/// the pages of one word that the first go broke then made it miss the word before.
#[test]
fn long_mail_that_is_deleted_together_leaves_no_word_in_the_index() {
    let folder = tempfile::tempdir().expect("temp folder");
    let path = folder.path().join("mail.db");
    let store = Store::create(&path, &file_key(1)).expect("creates");
    add_account(&store, "a", ME, MailProvider::Custom);
    let one = |uid: u32| {
        let (text, folder) = match uid {
            1 => ("secret".into(), "INBOX"),
            11 => ("secrets ".repeat(12_000), "Trash"),
            12 => {
                let others = (0..25_000).map(|n| format!("w{}x ", n * 7_919));
                let text = "secrets ".repeat(20_000) + &others.collect::<String>();
                (text, "Trash")
            }
            13 => ("secret".into(), "Trash"),
            _ => (format!("Text of message {uid}."), "INBOX"),
        };
        IncomingMessage {
            text,
            folder: folder.into(),
            ..mail(uid, "anna@client.example", &format!("Note {uid}"))
        }
    };
    for batch in 0..18 {
        ingest(
            &store,
            (batch * 50 + 1..=batch * 50 + 50).map(one).collect(),
        );
    }
    let mail_with = |word: &str| {
        let connection = opened(&path);
        connection
            .execute_batch(
                "CREATE VIRTUAL TABLE temp.words USING fts5vocab(main, message_fts, instance)",
            )
            .expect("lists the words");
        connection
            .query_row(
                "SELECT COUNT(DISTINCT doc) FROM temp.words WHERE term = ?1",
                [word],
                |row| row.get::<_, i64>(0),
            )
            .expect("counts")
    };
    assert_eq!((mail_with("secret"), mail_with("secrets")), (2, 2));

    let trash = list(&store, View::Trash);
    assert_eq!(trash.len(), 3);
    store
        .apply(&trash, &ThreadAction::DeleteForever, NOW)
        .expect("deletes");
    assert_eq!((mail_with("secret"), mail_with("secrets")), (1, 0));
}

#[test]
fn a_removed_account_leaves_no_copies() {
    let left = after(|store| store.remove_account("a").expect("removes"));
    assert_eq!(left, Vec::<usize>::new());
}

#[test]
fn expired_mail_leaves_no_copies() {
    let left = after(|store| {
        store.retain_uids("a", "INBOX", &[1, 2], 1).expect("notes");
        store.ingest(Vec::new(), NOW).expect("waits");
        let week = 8 * 24 * 60 * MINUTE;
        store.ingest(Vec::new(), NOW + week).expect("forgets");
    });
    assert_eq!(left, Vec::<usize>::new());
}

/// Only the mail being written is looked through here, so other pages may have some.
#[test]
fn deleted_drafts_leave_no_copies() {
    let folder = tempfile::tempdir().expect("temp folder");
    let path = folder.path().join("mail.db");
    let store = Store::create(&path, &file_key(1)).expect("creates");
    add_account(&store, "a", ME, MailProvider::Custom);
    let text = |n: usize| "xylophonist ".repeat(5 + n * 37 % 60);
    let draft = |n: usize| Draft {
        id: 0,
        account_id: "a".into(),
        to: vec![address("anna@client.example")],
        cc: Vec::new(),
        bcc: Vec::new(),
        subject: "Hello".into(),
        body: text(n),
        source_message_id: None,
        kind: DraftKind::New,
        attachments: Vec::new(),
        updated_at: 0,
        written_by: None,
    };
    let mut drafts: Vec<_> = (0..60)
        .map(|n| store.save_draft(draft(n), NOW).expect("saves"))
        .collect();
    // Rows that grow make others move, as when a draft is saved while it is written.
    for round in 1..=6 {
        for (n, draft) in drafts.iter_mut().enumerate() {
            draft.body = text(n * round + 31);
            *draft = store.save_draft(draft.clone(), NOW).expect("saves");
        }
    }
    // Some stay, or SQLite would clear whole pages.
    drafts.truncate(40);
    let sent = drafts.split_off(20);
    for draft in drafts {
        store.delete_draft(draft.id).expect("deletes");
    }
    for draft in sent {
        let item = store.enqueue(draft, NOW).expect("queues");
        store.finish_send(item.id).expect("finishes");
    }
    store.close().expect("closes");
    sound(&path);

    let connection = opened(&path);
    let mut pages = connection
        .prepare("SELECT pageno FROM dbstat WHERE name IN ('drafts', 'outbox')")
        .expect("lists");
    let pages: Vec<usize> = pages
        .query_map([], |row| row.get::<_, u32>(0))
        .expect("lists")
        .map(|page| page.expect("reads") as usize)
        .collect();
    assert!(pages.len() > 2, "{pages:?}");
    let left = leftovers(&path);
    assert!(!pages.iter().any(|page| left.contains(page)), "{left:?}");
}
