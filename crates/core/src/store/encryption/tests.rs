//! An unencrypted database becomes an encrypted one, and nothing is lost on
//! the way.

use std::cell::RefCell;

use rusqlite::types::Value;

use super::*;
use crate::model::*;

#[path = "../../../tests/common/mod.rs"]
mod common;
use common::*;

/// Every row of every table that is kept in the file.
type Rows = Vec<(String, Vec<Vec<Value>>)>;

fn everything(connection: &Connection) -> Rows {
    let tables = super::super::collect(
        connection,
        "SELECT name FROM sqlite_schema WHERE type = 'table' AND rootpage > 0 ORDER BY name",
        [],
        |row| Ok(row.get::<_, String>(0)?),
    );
    let rows = |name: String| {
        let mut table = connection
            .prepare(&format!("SELECT * FROM \"{name}\""))
            .unwrap();
        let columns = table.column_count();
        let rows = table.query_map([], |row| (0..columns).map(|n| row.get(n)).collect());
        let rows = rows.unwrap().collect::<rusqlite::Result<_>>().unwrap();
        (name, rows)
    };
    tables.unwrap().into_iter().map(rows).collect()
}

/// An unencrypted database with something of everything in it.
fn fill(path: &Path) -> Store {
    let store = Store::open_unencrypted(path).unwrap();
    add_account(&store, "a", ME, MailProvider::Custom);
    let mut long = mail(1, "anna@client.example", "Zanzibar");
    long.text = "The word is xylophonist. ".repeat(3_000);
    long.attachments = vec![IncomingAttachment {
        filename: "plan.pdf".into(),
        mime_type: "application/pdf".into(),
        content_id: None,
        inline: false,
        data: [0, 159, 146, 150].repeat(5_000),
    }];
    let id = ingest_one(&store, long);
    act(&store, id, ThreadAction::Archive);
    ingest_one(&store, mail(2, "bo@client.example", "Other"));
    store.delete_category("travel").unwrap();
    store
        .save_draft(
            Draft {
                id: 0,
                account_id: "a".into(),
                to: vec![address("carla@client.example")],
                cc: Vec::new(),
                bcc: Vec::new(),
                subject: "Not sent yet".into(),
                body: "A draft".into(),
                source_message_id: None,
                kind: DraftKind::New,
                attachments: Vec::new(),
                updated_at: NOW,
            },
            NOW,
        )
        .unwrap();
    store.save_settings(&Settings::default()).unwrap();
    store.kv_set("key", "value").unwrap();
    store
}

/// Copies a folder as it is, like a cut-off at this moment would leave it.
fn freeze(folder: &Path) -> tempfile::TempDir {
    let frozen = tempfile::tempdir().unwrap();
    for name in names(folder) {
        std::fs::copy(folder.join(&name), frozen.path().join(&name)).unwrap();
    }
    frozen
}

/// A folder as after a crash, where the latest mail is only in the log.
fn after_a_crash() -> (tempfile::TempDir, Rows) {
    let folder = tempfile::tempdir().unwrap();
    let store = fill(&folder.path().join("mail.db"));
    let rows = store.read(|c| Ok(everything(c))).unwrap();
    assert!(rows.iter().filter(|(_, rows)| !rows.is_empty()).count() > 15);
    let frozen = freeze(folder.path());
    let size = |name| std::fs::metadata(frozen.path().join(name)).unwrap().len();
    assert!(size("mail.db") < 5_000 && size("mail.db-wal") > 100_000);
    (frozen, rows)
}

fn bytes(folder: &Path) -> Vec<(String, Vec<u8>)> {
    let read = |name: String| (name.clone(), std::fs::read(folder.join(name)).unwrap());
    // Opening a database makes an index of its log, and an empty log if it has none.
    let kept = names(folder).into_iter().filter(|n| n != "mail.db-shm");
    kept.map(read)
        .filter(|(name, bytes)| name != "mail.db-wal" || !bytes.is_empty())
        .collect()
}

#[test]
fn everything_is_kept_also_what_was_only_in_the_log() {
    let (folder, before) = after_a_crash();
    let path = folder.path().join("mail.db");
    let store = Store::encrypt(&path, &file_key(3)).unwrap();
    assert_eq!(store.read(|c| Ok(everything(c))).unwrap(), before);
    assert_eq!(search(&store, "other").len(), 1);
    assert_eq!(store.drafts().unwrap().len(), 1);
    // The next number is not one that a deleted row had.
    ingest_one(&store, mail(3, "anna@client.example", "New"));
    drop(store);
    assert_eq!(names(folder.path()), ["mail.db"]);
    assert_eq!(
        DatabaseFile::at(&path).unwrap(),
        DatabaseFile::Encrypted(file_key(3).id())
    );
    for word in ["zanzibar", "xylophonist", "carla", "plan.pdf"] {
        assert!(!on_disk(folder.path(), word.as_bytes()), "{word}");
    }
}

#[test]
fn a_database_from_the_first_version_is_encrypted_and_upgraded() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let first = super::super::tests::first_version();
    first
        .execute("VACUUM INTO ?1", [path.to_str().unwrap()])
        .unwrap();
    let store = Store::encrypt(&path, &file_key(3)).unwrap();
    assert_eq!(store.accounts().unwrap()[0].email, "me@x.example");
    assert_eq!(store.folder_states("a").unwrap()[0].last_uid, 40);
    assert_eq!(store.ai_log(None, 10).unwrap().len(), 1);
}

#[test]
fn a_cut_off_at_any_step_loses_nothing() {
    let (folder, before) = after_a_crash();
    let path = folder.path().join("mail.db");
    let frozen = RefCell::new(Vec::new());
    convert(&path, &file_key(3), &|step| {
        frozen.borrow_mut().push((step, freeze(folder.path())));
    })
    .unwrap();

    let frozen = frozen.into_inner();
    let steps: Vec<_> = frozen.iter().map(|(step, _)| *step).collect();
    use Step::{Checked, Copied, InPlace, LogClosed, Started};
    assert_eq!(steps, [Started, Copied, Checked, LogClosed, InPlace]);
    for (step, folder) in frozen {
        let path = folder.path().join("mail.db");
        let new = folder.path().join("mail.db.new");
        assert_eq!(new.exists(), step < InPlace, "{step:?}");
        if new.exists() {
            let copy = std::fs::read(&new).unwrap();
            assert!(!contains(&copy, b"zanzibar"), "{step:?}");
        }
        let store = match DatabaseFile::at(&path).unwrap() {
            // The next start makes another key.
            DatabaseFile::Unencrypted => Store::encrypt(&path, &file_key(4)),
            _ => Store::open(&path, &file_key(3)),
        }
        .unwrap();
        assert_eq!(
            store.read(|c| Ok(everything(c))).unwrap(),
            before,
            "{step:?}"
        );
        drop(store);
        assert_eq!(names(folder.path()), ["mail.db"], "{step:?}");
    }
}

/// Runs a conversion that fails, and makes sure that it changed nothing.
fn refused(folder: &Path) -> AppError {
    let before = bytes(folder);
    let error = Store::encrypt(&folder.join("mail.db"), &file_key(3)).unwrap_err();
    assert!(bytes(folder) == before, "the original is as it was");
    error
}

#[test]
fn a_damaged_original_is_left_alone() {
    let (folder, _) = after_a_crash();
    let path = folder.path().join("mail.db");
    drop(Store::open_unencrypted(&path).unwrap());
    let sound = std::fs::read(&path).unwrap();
    // The first page, and one that holds mail.
    let mail = sound.windows(11).position(|w| w == b"xylophonist").unwrap();
    for at in [100, mail / 4096 * 4096] {
        let mut broken = sound.clone();
        broken[at..at + 60].fill(0xff);
        std::fs::write(&path, broken).unwrap();
        assert_eq!(refused(folder.path()).code, "database_corrupt", "{at}");
    }
}

#[test]
fn a_newer_original_is_left_alone() {
    let (folder, _) = after_a_crash();
    let newer = Connection::open(folder.path().join("mail.db")).unwrap();
    newer.execute_batch("PRAGMA user_version = 999").unwrap();
    // With the change, and all mail, still in the log.
    let folder = freeze(folder.path());
    assert_eq!(refused(folder.path()).code, "database_newer");
}

#[test]
fn an_original_in_use_is_left_alone() {
    let (folder, _) = after_a_crash();
    let path = folder.path().join("mail.db");
    let other = Store::open_unencrypted(&path).unwrap();
    assert_eq!(refused(folder.path()).code, "database_busy");
    convert(&path, &file_key(3), &|step| {
        panic!("{step:?}, while something could still be added")
    })
    .unwrap_err();
    drop(other);
    Store::encrypt(&path, &file_key(3)).unwrap();
}

/// SQLCipher gives a full disk no code of its own, so this fails when its text
/// changes.
#[test]
fn too_little_space_is_recognised() {
    let (folder, _) = after_a_crash();
    let path = folder.path().join("mail.db");
    let original = Connection::open(&path).unwrap();
    attach(&original, &Store::unfinished(&path), &file_key(3)).unwrap();
    original
        .query_row(&format!("PRAGMA {COPY}.max_page_count = 5"), [], |_| Ok(()))
        .unwrap();
    assert_eq!(copy(&original).unwrap_err().code, "disk_full");

    let error = no_room(&path);
    assert_eq!(error.code, "disk_full");
    assert!(error.retryable && error.message.contains("about 1 MB"));
}

#[test]
fn a_copy_that_lacks_a_row_is_noticed() {
    let (folder, _) = after_a_crash();
    let path = folder.path().join("mail.db");
    let original = Connection::open(&path).unwrap();
    attach(&original, &Store::unfinished(&path), &file_key(3)).unwrap();
    copy(&original).unwrap();
    let same = || contents(&original, "main").unwrap() == contents(&original, COPY).unwrap();
    assert!(same());
    original
        .execute_batch(&format!(
            "DELETE FROM {COPY}.message_fts_docsize WHERE id = 1"
        ))
        .unwrap();
    assert!(!same());
}

#[test]
fn another_key_takes_over_while_the_database_is_open() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    drop(fill(&path));
    let store = Store::encrypt(&path, &file_key(3)).unwrap();
    ingest_one(&store, mail(3, "anna@client.example", "Only in the log"));
    let before = store.read(|c| Ok(everything(c))).unwrap();
    let old = freeze(folder.path());
    let frozen = RefCell::new(Vec::new());
    let sharer = store.clone();
    store
        .move_to(&file_key(4), &|step| {
            frozen.borrow_mut().push((step, freeze(folder.path())));
        })
        .unwrap();

    // Whoever had the database before goes on with the new file.
    assert_eq!(sharer.read(|c| Ok(everything(c))).unwrap(), before);
    ingest_one(&sharer, mail(4, "anna@client.example", "Written after it"));
    assert_eq!(search(&store, "written").len(), 1);
    assert_eq!(sharer.path().unwrap().file_name(), path.file_name());
    drop((store, sharer));
    assert_eq!(names(folder.path()), ["mail.db"]);
    assert!(Store::open(&path, &file_key(3)).is_err());
    Store::open(&path, &file_key(4)).unwrap();
    // The old key still opens an old copy, so it has to be deleted.
    Store::open(&old.path().join("mail.db"), &file_key(3)).unwrap();

    let frozen = frozen.into_inner();
    assert_eq!(frozen.len(), 5);
    for (step, folder) in frozen {
        let path = folder.path().join("mail.db");
        let id = match DatabaseFile::at(&path).unwrap() {
            DatabaseFile::Encrypted(id) => id,
            other => panic!("{step:?}: {other:?}"),
        };
        let key = if step < Step::InPlace { 3 } else { 4 };
        assert_eq!(id, file_key(key).id(), "{step:?}");
        let store = Store::open(&path, &file_key(key)).unwrap();
        assert_eq!(store.read(|c| Ok(everything(c))).unwrap(), before);
    }
}

#[test]
fn a_change_of_keys_that_fails_changes_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let store = Store::create(&path, &file_key(3)).unwrap();
    add_account(&store, "a", ME, MailProvider::Custom);
    // Something is in the way of the new file.
    let new = Store::unfinished(&path);
    std::fs::create_dir_all(new.join("full")).unwrap();
    assert!(store.change_key(&file_key(4)).is_err());
    assert_eq!(store.accounts().unwrap().len(), 1);
    add_account(&store, "b", "b@x.example", MailProvider::Custom);
    std::fs::remove_dir_all(new).unwrap();
    store.change_key(&file_key(4)).unwrap();
    assert_eq!(store.accounts().unwrap().len(), 2);

    let nowhere = Store::open_in_memory().unwrap();
    assert!(nowhere.path().is_none() && nowhere.change_key(&file_key(4)).is_err());
}
