//! SQLite leaves copies of rows that it moved in the unused part of a page. None may
//! outlast the mail they came from.

mod common;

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

fn opened(path: &Path) -> rusqlite::Connection {
    let connection = rusqlite::Connection::open(path).expect("opens");
    connection
        .pragma_update(None, "key", format!("x'{}'", "01".repeat(48)))
        .expect("takes the key");
    connection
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
