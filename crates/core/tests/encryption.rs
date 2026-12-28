//! The database file: it opens with its own key only, and holds no readable mail.

mod common;

use common::*;
use rusqlite::Connection;
use sortwren_core::model::*;
use sortwren_core::{DatabaseFile, FileKey, Store};

/// Words of the message that `filled` stores.
/// Long ones, as a short one can be in an encrypted file by chance.
const WORDS: [&str; 4] = [
    "zanzibar",
    "xylophonist",
    "anna@client.example",
    "robin example",
];

fn filled(path: &std::path::Path, n: u8) -> Store {
    let store = Store::create(path, &file_key(n)).expect("creates");
    add_account(&store, "a", ME, MailProvider::Custom);
    let mut message = mail(1, "anna@client.example", "Zanzibar");
    message.text = "The word is xylophonist.".into();
    ingest_one(&store, message);
    store
}

#[test]
fn it_opens_with_its_key_and_nothing_else() {
    let folder = tempfile::tempdir().expect("temp folder");
    let path = folder.path().join("nested/mail.db");
    drop(filled(&path, 1));

    let store = Store::open(&path, &file_key(1)).expect("opens again");
    assert_eq!(search(&store, "zanzibar").len(), 1);
    drop(store);

    let before = std::fs::read(&path).expect("reads");
    let error = Store::open(&path, &file_key(2)).expect_err("another key");
    assert_eq!(error.code, "database_corrupt");
    let plain = Connection::open(&path).expect("opens lazily");
    let read = plain.query_row("SELECT count(*) FROM accounts", [], |row| {
        row.get::<_, i64>(0)
    });
    assert!(read.is_err(), "not an ordinary SQLite file");
    drop(plain);
    assert_eq!(std::fs::read(&path).expect("reads"), before);
    assert_eq!(names(folder.path().join("nested")), ["mail.db"]);
}

#[test]
fn no_word_of_a_message_is_in_any_file() {
    let folder = tempfile::tempdir().expect("temp folder");
    let path = folder.path().join("mail.db");
    let store = filled(&path, 1);
    assert_eq!(
        names(folder.path()),
        ["mail.db", "mail.db-shm", "mail.db-wal"]
    );
    let log = std::fs::metadata(folder.path().join("mail.db-wal")).expect("exists");
    assert!(log.len() > 100_000, "the log holds the mail");
    let readable = |word: &&str| on_disk(folder.path(), word.as_bytes());
    assert_eq!(WORDS.iter().find(|word| readable(word)), None);
    drop(store);
    assert_eq!(WORDS.iter().find(|word| readable(word)), None);

    // Proves that the search above would have found them.
    let pages = decrypted(&path, 1);
    for word in WORDS {
        assert!(contains(&pages, word.as_bytes()), "{word}");
    }
}

#[test]
fn a_changed_file_is_reported_and_not_shown() {
    let folder = tempfile::tempdir().expect("temp folder");
    let path = folder.path().join("mail.db");
    drop(filled(&path, 1));
    let mut bytes = std::fs::read(&path).expect("reads");
    bytes[2_000] ^= 1;
    std::fs::write(&path, bytes).expect("writes");
    let error = Store::open(&path, &file_key(1)).expect_err("refuses");
    assert_eq!(error.code, "database_corrupt");
}

#[test]
fn a_look_at_the_file_tells_what_it_is() {
    let folder = tempfile::tempdir().expect("temp folder");
    let path = folder.path().join("mail.db");
    let look = || DatabaseFile::at(&path);
    assert_eq!(look().expect("looks"), DatabaseFile::Missing);
    std::fs::write(&path, b"").expect("writes");
    assert_eq!(look().expect("looks"), DatabaseFile::Missing);

    drop(filled(&path, 7));
    let id = file_key(7).id();
    assert_eq!(id.to_string(), "07".repeat(16));
    assert_eq!(look().expect("looks"), DatabaseFile::Encrypted(id));

    std::fs::remove_file(&path).expect("removes");
    let plain = Connection::open(&path).expect("opens");
    plain
        .execute_batch("CREATE TABLE mail (x)")
        .expect("writes");
    drop(plain);
    assert_eq!(look().expect("looks"), DatabaseFile::Unencrypted);

    std::fs::write(&path, b"cut off").expect("writes");
    assert_eq!(look().expect_err("reports").code, "database_corrupt");
}

#[test]
fn a_new_file_never_replaces_mail() {
    let folder = tempfile::tempdir().expect("temp folder");
    let path = folder.path().join("mail.db");
    drop(filled(&path, 1));
    let error = Store::create(&path, &file_key(2)).expect_err("refuses");
    assert_eq!(error.code, "database_exists");
    let store = Store::open(&path, &file_key(1)).expect("is still there");
    assert_eq!(search(&store, "zanzibar").len(), 1);
}

/// What a cut-off leaves: half a new file, or the log of a file that is gone.
#[test]
fn leftovers_do_not_get_in_the_way() {
    let folder = tempfile::tempdir().expect("temp folder");
    let path = folder.path().join("mail.db");
    for name in [
        "mail.db.new",
        "mail.db.new-wal",
        "mail.db-wal",
        "mail.db-shm",
    ] {
        std::fs::write(folder.path().join(name), "half a file ".repeat(900)).expect("writes");
    }
    drop(filled(&path, 1));
    assert_eq!(names(folder.path()), ["mail.db"]);
    let store = Store::open(&path, &file_key(1)).expect("opens");
    assert_eq!(search(&store, "zanzibar").len(), 1);
}

#[test]
fn a_key_survives_being_saved_and_never_shows() {
    let key = FileKey::new([1; 16], [0xab; 32]);
    let saved = key.secret();
    assert_eq!(saved.0, "ab".repeat(32));
    let again = FileKey::saved(key.id(), &saved).expect("is a key");
    assert_eq!(again.secret().0, saved.0);
    assert!(!format!("{key:?}").contains("abab"));
    for text in ["", "ab", &"ag".repeat(32), &"ab".repeat(33)] {
        assert!(
            FileKey::saved(key.id(), &Secret(text.into())).is_none(),
            "{text}"
        );
    }
}

#[cfg(unix)]
#[test]
fn every_file_is_private_to_its_owner() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().expect("temp folder");
    let _store = filled(&folder.path().join("mail.db"), 1);
    for name in names(folder.path()) {
        let file = std::fs::metadata(folder.path().join(&name)).expect("exists");
        assert_eq!(file.permissions().mode() & 0o777, 0o600, "{name}");
    }
}

#[test]
fn a_file_set_aside_never_replaces_another() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let mut kept = Vec::new();
    for text in ["one", "two", "three"] {
        std::fs::write(&path, text).unwrap();
        std::fs::write(folder.path().join("mail.db-shm"), "rebuilt when needed").unwrap();
        kept.push((Store::set_aside(&path, 0).unwrap(), text));
        assert!(!path.exists());
    }
    for (file, text) in &kept {
        assert_eq!(std::fs::read_to_string(file).unwrap(), *text);
        let name = file.file_name().unwrap().to_str().unwrap();
        // The date is that of the user's own clock.
        assert!(name.starts_with("mail.db.19"), "{name}");
    }
    assert_eq!(names(folder.path()).len(), 3);

    // They are found again by their names, and nothing else is.
    for other in [
        "mail.db",
        "mail.db.new",
        "mail.db.bak",
        "mail.db.2026",
        "mail.db.2026-12-27",
        "mail.db.2026-12-27-1200 old",
        "mail.db.2026-12-27-120000-copy",
        "mail.db.2026-12-27-120000-",
        "other.db.2026-12-27-120000",
    ] {
        std::fs::write(folder.path().join(other), "").unwrap();
    }
    let lone = folder.path().join("mail.db.2026-12-27-120000-3");
    std::fs::write(folder.path().join("mail.db.2026-12-27-120000-3-wal"), "").unwrap();
    let mut expected: Vec<_> = kept.into_iter().map(|(file, _)| file).collect();
    expected.push(lone);
    expected.sort();
    assert_eq!(Store::files_set_aside(&path).unwrap(), expected);
}

/// A log without its database would be lost when the next one is made.
#[test]
fn a_log_stays_with_its_database_when_setting_aside_fails() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    std::fs::write(folder.path().join("mail.db-wal"), "newest mail").unwrap();
    assert!(Store::set_aside(&path, 0).is_err());
    assert_eq!(names(folder.path()), ["mail.db-wal"]);
}
