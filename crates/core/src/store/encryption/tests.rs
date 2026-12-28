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
    // Long ones, as a short one can be in an encrypted file by chance.
    for word in [
        "zanzibar",
        "xylophonist",
        "carla@client.example",
        "plan.pdf",
    ] {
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

/// SQLite says nothing when it could not delete a log. It would then be taken
/// for the log of the file that comes next, and ruin it.
#[test]
fn a_log_that_was_left_behind_does_no_harm_to_the_next_file() {
    let (folder, before) = after_a_crash();
    let path = folder.path().join("mail.db");
    let log = folder.path().join("mail.db-wal");
    let left = std::fs::read(&log).unwrap();
    convert(&path, &file_key(3), &|step| {
        if step == Step::LogClosed {
            std::fs::write(&log, &left).unwrap();
        }
    })
    .unwrap();
    let store = Store::open(&path, &file_key(3)).unwrap();
    assert_eq!(store.read(|c| Ok(everything(c))).unwrap(), before);

    ingest_one(&store, mail(3, "anna@client.example", "Only in the log"));
    let before = store.read(|c| Ok(everything(c))).unwrap();
    let left = std::fs::read(&log).unwrap();
    assert!(!left.is_empty());
    store
        .move_to(&file_key(4), &|step| {
            if step == Step::LogClosed {
                std::fs::write(&log, &left).unwrap();
            }
        })
        .unwrap();
    assert_eq!(store.read(|c| Ok(everything(c))).unwrap(), before);
    drop(store);
    let store = Store::open(&path, &file_key(4)).unwrap();
    assert_eq!(store.read(|c| Ok(everything(c))).unwrap(), before);
}

/// Puts something at the place of the log that cannot be deleted like a file.
fn block(log: &Path) {
    std::fs::create_dir_all(log.join("full")).unwrap();
}

#[test]
fn a_log_that_cannot_be_removed_keeps_the_old_file_in_its_place() {
    let (folder, before) = after_a_crash();
    let path = folder.path().join("mail.db");
    let log = folder.path().join("mail.db-wal");
    let blocked = |step| {
        if step == Step::LogClosed {
            block(&log);
        }
    };
    convert(&path, &file_key(3), &blocked).unwrap_err();
    assert_eq!(DatabaseFile::at(&path).unwrap(), DatabaseFile::Unencrypted);
    std::fs::remove_dir_all(&log).unwrap();
    let store = Store::encrypt(&path, &file_key(3)).unwrap();
    assert_eq!(store.read(|c| Ok(everything(c))).unwrap(), before);

    store.move_to(&file_key(4), &blocked).unwrap_err();
    // Not even the old file can be opened beside that, and this says so.
    assert!(store.path().is_none());
    std::fs::remove_dir_all(&log).unwrap();
    let store = Store::open(&path, &file_key(3)).unwrap();
    assert_eq!(store.read(|c| Ok(everything(c))).unwrap(), before);
}

#[test]
fn the_old_file_stays_in_use_when_the_new_one_cannot_take_its_place() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    drop(fill(&path));
    let store = Store::encrypt(&path, &file_key(3)).unwrap();
    let sharer = store.clone();
    let before = store.read(|c| Ok(everything(c))).unwrap();
    store
        .move_to(&file_key(4), &|step| {
            if step == Step::LogClosed {
                Store::remove(&Store::unfinished(&path)).unwrap();
            }
        })
        .unwrap_err();
    assert_eq!(sharer.read(|c| Ok(everything(c))).unwrap(), before);
    assert_eq!(sharer.path().unwrap().file_name(), path.file_name());
    ingest_one(&sharer, mail(3, "anna@client.example", "Written after it"));
    // It can be tried again without opening the file anew.
    store.change_key(&file_key(4)).unwrap();
    assert_eq!(search(&sharer, "written").len(), 1);
    drop((store, sharer));
    assert_eq!(names(folder.path()), ["mail.db"]);
    Store::open(&path, &file_key(4)).unwrap();
}

#[test]
fn closing_leaves_one_file_and_another_store_can_take_over() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let store = Store::create(&path, &file_key(3)).unwrap();
    add_account(&store, "a", ME, MailProvider::Custom);
    assert_eq!(names(folder.path()).len(), 3, "with a log and its index");
    store.close().unwrap();
    assert_eq!(names(folder.path()), ["mail.db"]);
    assert!(store.path().is_none() && store.accounts().is_err());

    let sharer = store.clone();
    store.take_over(Store::open(&path, &file_key(3)).unwrap());
    assert_eq!(sharer.accounts().unwrap().len(), 1);
    // The key came along.
    sharer.change_key(&file_key(4)).unwrap();
    assert_eq!(store.accounts().unwrap().len(), 1);
}

/// Damages one page after the other, and uses everything until it is found.
#[test]
fn damage_that_shows_later_is_noted_and_found_again() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    drop(fill(&path));
    drop(Store::encrypt(&path, &file_key(3)).unwrap());
    let sound = std::fs::read(&path).unwrap();
    let use_everything = |store: &Store| -> Result<()> {
        for item in store.threads(&query(View::Archive), NOW)?.items {
            store.thread(item.id)?;
        }
        store.attachment(1)?;
        store.threads(
            &ThreadQuery {
                search: Some("xylophonist".into()),
                ..query(View::Archive)
            },
            NOW,
        )?;
        store.save_settings(&Settings::default())
    };
    let mut found = 0;
    for page in 1..sound.len() / 4096 {
        let mut broken = sound.clone();
        broken[page * 4096 + 100] ^= 1;
        std::fs::write(&path, broken).unwrap();
        // Damage to what every start reads is reported on opening.
        let Ok(store) = Store::open(&path, &file_key(3)) else {
            continue;
        };
        assert!(!store.damage_noted());
        let Err(error) = use_everything(&store) else {
            store.check().unwrap();
            continue;
        };
        found += 1;
        assert_eq!(error.code, "database_corrupt", "page {page}");
        assert!(store.damage_noted(), "page {page}");
        // From then on nothing else works either.
        assert_eq!(store.kv_set("a", "b").unwrap_err().code, "database_corrupt");
        assert_eq!(store.erase_all(&[]).unwrap_err().code, "database_corrupt");
        drop(store);

        // A restart, where the first things read are fine.
        let store = Store::open(&path, &file_key(3)).unwrap();
        assert!(store.damage_noted());
        assert_eq!(store.check().unwrap_err().code, "database_corrupt");
        assert!(store.damage_noted(), "until the file is another one");
        drop(store);

        // A backup was put in its place.
        std::fs::write(&path, &sound).unwrap();
        let store = Store::open(&path, &file_key(3)).unwrap();
        store.check().unwrap();
        assert!(!store.damage_noted());
        drop(store);
        assert_eq!(names(folder.path()), ["mail.db"]);
    }
    assert!(found > 5, "{found} of {}", sound.len() / 4096);
}

#[test]
fn a_new_file_does_not_inherit_the_note() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let store = Store::create(&path, &file_key(3)).unwrap();
    note_damage(&path);
    assert!(store.damage_noted());
    store.change_key(&file_key(4)).unwrap();
    assert!(!store.damage_noted());
    note_damage(&path);
    drop(store);
    Store::set_aside(&path, NOW).unwrap();
    assert!(!Store::create(&path, &file_key(5)).unwrap().damage_noted());
    assert!(!Store::open_in_memory().unwrap().damage_noted());
}

#[test]
fn a_file_that_is_not_in_use_says_which_secrets_belong_to_it() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let store = fill(&path);
    let names = ["mail:gone".to_owned(), "ai:openai".to_owned()];
    store.note_secrets(&names).unwrap();
    drop(store);
    let expected = Remains {
        accounts: vec!["a".into()],
        secrets: vec!["ai:openai".into(), "mail:gone".into()],
        damaged: false,
    };
    assert_eq!(Store::remains(&path, None).unwrap(), expected);
    drop(Store::encrypt(&path, &file_key(3)).unwrap());
    let key = file_key(3);
    assert_eq!(Store::remains(&path, Some(&key)).unwrap(), expected);

    // With the first page gone, and with only a later one.
    let sound = std::fs::read(&path).unwrap();
    let mut found = Vec::new();
    for page in 0..sound.len() / 4096 {
        let mut broken = sound.clone();
        broken[page * 4096 + 100] ^= 1;
        std::fs::write(&path, broken).unwrap();
        found.push(Store::remains(&path, Some(&key)).unwrap());
    }
    assert!(found[0].damaged && found[0].accounts.is_empty());
    assert!(found.contains(&expected), "most pages hold something else");
    let part = |found: &Remains| found.damaged && !found.accounts.is_empty();
    assert!(
        found.iter().any(part),
        "the notes are lost, the accounts not"
    );

    std::fs::remove_file(&path).unwrap();
    assert!(Store::remains(&path, Some(&key)).is_err());
}

#[test]
fn a_file_of_the_first_version_says_it_too() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    super::super::tests::first_version()
        .execute("VACUUM INTO ?1", [path.to_str().unwrap()])
        .unwrap();
    let found = Store::remains(&path, None).unwrap();
    assert_eq!(
        (found.accounts, found.damaged),
        (vec!["a".to_owned()], false)
    );
}

#[test]
fn only_some_reasons_mean_that_the_disk_has_lost_something() {
    let lost = |reason| is_lost(&std::io::Error::from_raw_os_error(reason));
    // A bad sector, and a drive that did not answer in time.
    let (gone, late) = if cfg!(windows) { (23, 121) } else { (5, 60) };
    assert!(lost(gone));
    assert!(!lost(late));
    assert!(!is_lost(&ErrorKind::TimedOut.into()));
}

/// A page was not written, for example in a power cut, and the older one is
/// still there. Every page looks right by itself.
#[test]
fn an_original_that_lacks_a_write_is_damaged_and_not_a_copy_to_try_again() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    drop(fill(&path));
    let before = std::fs::read(&path).unwrap();
    let store = Store::open_unencrypted(&path).unwrap();
    let draft = store.drafts().unwrap().remove(0);
    store.enqueue(draft, NOW).unwrap();
    drop(store);
    let after = std::fs::read(&path).unwrap();
    let mut seen = Vec::new();
    for page in 1..before.len() / 4096 {
        let place = page * 4096..(page + 1) * 4096;
        if before[place.clone()] == after[place.clone()] {
            continue;
        }
        let mut mixed = after.clone();
        mixed[place.clone()].copy_from_slice(&before[place]);
        std::fs::write(&path, &mixed).unwrap();
        // Some pages are only a little out of date, and still fit the others.
        let Err(error) = Store::encrypt(&path, &file_key(3)) else {
            continue;
        };
        seen.push(error.code);
        assert_eq!(std::fs::read(&path).unwrap(), mixed);
    }
    assert!(!seen.is_empty());
    assert!(
        seen.iter().all(|code| code == "database_corrupt"),
        "{seen:?}"
    );
}

#[test]
fn a_check_that_could_not_read_a_page_does_not_mean_damage() {
    let code = |answer: &str| verdict(answer).unwrap_err().code;
    let page =
        |number| format!("Tree 5 page 7: unable to get the page. error code={number}\nand so on");
    assert_eq!(code(&page(266)), "database_unread");
    // What the disk has lost, and what the encryption refuses.
    assert_eq!(code(&page(8458)), "database_corrupt");
    assert_eq!(code(&page(1)), "database_corrupt");
    assert_eq!(
        code("wrong # of entries in index outbox_due"),
        "database_corrupt"
    );
    assert!(verdict("ok").is_ok());
}
