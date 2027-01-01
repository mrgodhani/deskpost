//! Synthetic accounts and mail for the store tests.
#![allow(dead_code)]

use std::path::Path;

use deskpost_core::model::*;
use deskpost_core::{FileKey, Reading, Store};

pub const NOW: Millis = 1_790_000_000_000;
pub const MINUTE: Millis = 60_000;
pub const ME: &str = "me@studio.example";

pub fn address(email: &str) -> Address {
    Address {
        name: None,
        email: email.into(),
    }
}

pub fn account(id: &str, email: &str, provider: MailProvider) -> Account {
    let server = |host: &str, port| ServerConfig {
        host: host.into(),
        port,
        tls: TlsMode::Implicit,
    };
    Account {
        id: id.into(),
        provider,
        email: email.into(),
        display_name: "Robin Example".into(),
        username: email.into(),
        imap: server("imap.studio.example", 993),
        smtp: server("smtp.studio.example", 465),
        signature: String::new(),
        ai_auto_sort: false,
        ai_auto_sort_provider: None,
        created_at: NOW,
    }
}

pub const DAYS: u32 = 90;

pub fn open(store: &Store, id: &str, name: &str, role: FolderRole, uid_validity: u32) -> Reading {
    store
        .open_folder(id, name, role, uid_validity, DAYS)
        .expect("opens the folder")
}

pub const FOLDERS: [(&str, FolderRole); 6] = [
    ("INBOX", FolderRole::Inbox),
    ("Archive", FolderRole::Archive),
    ("Sent", FolderRole::Sent),
    ("Trash", FolderRole::Trash),
    ("Junk", FolderRole::Junk),
    ("Projects", FolderRole::Other),
];

/// A made-up key. Its file begins with sixteen times `n`.
pub fn file_key(n: u8) -> FileKey {
    FileKey::new([n; 16], [n; 32])
}

/// A second connection, to what `file_key(1)` encrypts.
pub fn opened(path: &std::path::Path) -> rusqlite::Connection {
    let connection = rusqlite::Connection::open(path).expect("opens");
    connection
        .pragma_update(None, "key", format!("x'{}'", "01".repeat(48)))
        .expect("takes the key");
    connection
}

/// Every page of a file made with `file_key(n)`, without the encryption. Pages
/// that are no longer in use are among them, which a copy made with SQL would
/// leave out. SQLCipher keeps random bytes at the end of each page, where any short
/// word can turn up by chance, so they are cleared.
pub fn decrypted(path: &Path, n: u8) -> Vec<u8> {
    let mut connection = rusqlite::Connection::open(path).expect("opens");
    let digits = format!("{n:02x}").repeat(48);
    connection
        .pragma_update(None, "key", format!("x'{digits}'"))
        .expect("takes the key");
    let mut file = connection.serialize("main").expect("reads").to_vec();
    // The header of the file says how many there are. Mail is never stored in them.
    let random = usize::from(file[20]);
    assert_ne!(random, 0, "the file is encrypted");
    for page in file.as_chunks_mut::<4096>().0 {
        page[4096 - random..].fill(0);
    }
    file
}

pub fn contains(bytes: &[u8], word: &[u8]) -> bool {
    bytes
        .windows(word.len())
        .any(|part| part.eq_ignore_ascii_case(word))
}

/// Whether a word is readable in any file of a folder.
pub fn on_disk(folder: &Path, word: &[u8]) -> bool {
    names(folder)
        .iter()
        .any(|name| contains(&std::fs::read(folder.join(name)).expect("reads"), word))
}

pub fn names(folder: impl AsRef<Path>) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .expect("lists")
        .map(|file| file.expect("file").file_name().into_string().expect("text"))
        .collect();
    names.sort();
    names
}

/// A store with account "a" and its folders.
pub fn store_with(provider: MailProvider) -> Store {
    let store = Store::open_in_memory().expect("opens");
    add_account(&store, "a", ME, provider);
    store
}

pub fn store() -> Store {
    store_with(MailProvider::Custom)
}

pub fn add_account(store: &Store, id: &str, email: &str, provider: MailProvider) {
    store
        .insert_account(&account(id, email, provider))
        .expect("adds the account");
    for (name, role) in FOLDERS {
        open(store, id, name, role, 1);
    }
}

pub fn mail(uid: u32, from: &str, subject: &str) -> IncomingMessage {
    IncomingMessage {
        account_id: "a".into(),
        folder: "INBOX".into(),
        uid,
        message_id: Some(format!("<m{uid}@mail.example>")),
        in_reply_to: None,
        references: Vec::new(),
        from: address(from),
        reply_to: Vec::new(),
        to: vec![address(ME)],
        cc: Vec::new(),
        subject: subject.into(),
        date: NOW - 1_000 * MINUTE + Millis::from(uid) * MINUTE,
        text: format!("Text of message {uid}."),
        html: None,
        seen: false,
        flagged: false,
        list_id: None,
        list_unsubscribe: None,
        list_unsubscribe_post: false,
        attachments: Vec::new(),
    }
}

pub fn in_folder(message: IncomingMessage, folder: &str, uid: u32) -> IncomingMessage {
    IncomingMessage {
        folder: folder.into(),
        uid,
        ..message
    }
}

/// Mail the user sent, as found in the Sent folder.
pub fn sent(uid: u32, to: &str, subject: &str) -> IncomingMessage {
    IncomingMessage {
        folder: "Sent".into(),
        message_id: Some(format!("<s{uid}@mail.example>")),
        to: vec![address(to)],
        seen: true,
        ..mail(uid, ME, subject)
    }
}

pub fn ingest(store: &Store, messages: Vec<IncomingMessage>) -> Vec<ThreadId> {
    store
        .ingest(messages, NOW)
        .expect("ingests")
        .new_inbox_threads
}

pub fn ingest_one(store: &Store, message: IncomingMessage) -> ThreadId {
    let threads = ingest(store, vec![message]);
    assert_eq!(threads.len(), 1, "one new inbox thread");
    threads[0]
}

pub fn query(view: View) -> ThreadQuery {
    ThreadQuery {
        view,
        account_id: None,
        category_id: None,
        search: None,
        unread_only: false,
        cursor: None,
        limit: 50,
    }
}

pub fn list(store: &Store, view: View) -> Vec<ThreadId> {
    ids(store, &query(view))
}

pub fn ids(store: &Store, query: &ThreadQuery) -> Vec<ThreadId> {
    store
        .threads(query, NOW)
        .expect("lists")
        .items
        .iter()
        .map(|t| t.id)
        .collect()
}

pub fn search(store: &Store, text: &str) -> Vec<ThreadId> {
    ids(
        store,
        &ThreadQuery {
            search: Some(text.into()),
            ..query(View::Inbox)
        },
    )
}

pub fn summary(store: &Store, id: ThreadId) -> ThreadSummary {
    store.thread(id).expect("has the thread").summary
}

pub fn act(store: &Store, id: ThreadId, action: ThreadAction) -> String {
    let applied = store.apply(&[id], &action, NOW).expect("applies");
    assert_eq!(applied.changed, [id], "{action:?} changes the thread");
    applied.undo_token.expect("can be undone")
}

/// Changes that are due, as (folder, uid, change).
pub fn due(store: &Store, now: Millis) -> Vec<(String, u32, RemoteChange)> {
    store
        .remote_ops("a", now, 100)
        .expect("reads the queue")
        .into_iter()
        .map(|op| (op.folder, op.uid, op.change))
        .collect()
}

/// Plays the server accepting everything that is due.
pub fn finish_due(store: &Store, now: Millis) {
    for op in store.remote_ops("a", now, 100).expect("reads the queue") {
        store.finish_op(op.id).expect("finishes");
    }
}
