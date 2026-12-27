//! The format of an encrypted database. A file from one system has to open on
//! the others, and a later SQLCipher must not change the format unnoticed.

use std::path::{Path, PathBuf};
use std::sync::Once;

use rusqlite::Connection;

/// Made up, like the mail in the recorded file. The last 32 digits are what
/// the file begins with.
const KEY: &str = "x'5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e000102030405060708090a0b0c0d0e0f'";
const BEGINNING: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

fn recorded() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/format/sqlcipher-4.db")
}

fn open(path: &Path) -> Connection {
    // The first connection sets up the encryption, and the others wait for it.
    static FIRST: Once = Once::new();
    FIRST.call_once(|| drop(Connection::open_in_memory()));
    let connection = Connection::open(path).expect("opens");
    connection
        .pragma_update(None, "key", KEY)
        .expect("takes the key");
    connection
}

fn write_mail(path: &Path) {
    open(path)
        .execute_batch(
            "CREATE TABLE mail (id INTEGER PRIMARY KEY, subject TEXT NOT NULL);
             CREATE VIRTUAL TABLE words USING fts5(body);
             INSERT INTO mail VALUES (1, 'Lunch on Friday');
             INSERT INTO words (rowid, body) VALUES (1, 'The harbour café at noon?');",
        )
        .expect("writes");
}

fn assert_mail(connection: &Connection) {
    let subject: String = connection
        .query_row(
            "SELECT subject FROM mail JOIN words ON words.rowid = mail.id WHERE words MATCH 'harbour'",
            [],
            |row| row.get(0),
        )
        .expect("finds the message");
    assert_eq!(subject, "Lunch on Friday");
}

/// The recorded file was written on macOS, with SQLCipher 4.20.
#[test]
fn the_recorded_file_opens_on_every_system() {
    let folder = tempfile::tempdir().expect("temp folder");
    let path = folder.path().join("mail.db");
    std::fs::copy(recorded(), &path).expect("copies");

    let connection = open(&path);
    assert_mail(&connection);
    let problems = connection
        .prepare("PRAGMA cipher_integrity_check")
        .and_then(|mut check| check.query([])?.next().map(|row| row.is_some()))
        .expect("checks");
    assert!(!problems, "every page has its check value");
}

/// Reads a new file with the settings of version 4 instead of the defaults, so
/// this fails when a later version has other defaults.
#[test]
fn a_new_file_has_the_same_format() {
    let folder = tempfile::tempdir().expect("temp folder");
    let path = folder.path().join("mail.db");
    write_mail(&path);
    let bytes = std::fs::read(&path).expect("reads");
    assert_eq!(bytes[..16], BEGINNING, "the file begins as chosen");

    let connection = open(&path);
    connection
        .pragma_update(None, "cipher_compatibility", 4)
        .expect("sets");
    assert_mail(&connection);
}

/// A stray `OPENSSL_DIR` on a Mac would change this without a word.
#[test]
fn each_system_uses_the_cryptography_it_should() {
    let folder = tempfile::tempdir().expect("temp folder");
    let provider: String = open(&folder.path().join("mail.db"))
        .query_row("PRAGMA cipher_provider", [], |row| row.get(0))
        .expect("names its cryptography");
    let expected = if cfg!(target_vendor = "apple") {
        "commoncrypto"
    } else {
        "openssl"
    };
    assert_eq!(provider, expected);
}

/// Run by hand, once. Files people already have cannot be recorded again, so
/// this never replaces the recorded one.
#[test]
#[ignore = "writes the recorded file"]
fn record() {
    assert!(!recorded().exists(), "already recorded");
    write_mail(&recorded());
}
