//! The key to the mail database: made once, kept in the credential store, and
//! found again.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use sortwren_core::{DatabaseFile, FileKey, Store};

use super::{Memory, account};
use crate::opening::{Mailbox, first_page, open};
use crate::state::lock;
use crate::vault::{Vault, database_key};

fn names(folder: &Path) -> Vec<String> {
    let files = std::fs::read_dir(folder).unwrap();
    let mut names: Vec<_> = files
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// The name of the key that the file asks for.
fn key_name(path: &Path) -> String {
    match DatabaseFile::at(path).unwrap() {
        DatabaseFile::Encrypted(id) => database_key(id),
        other => panic!("{other:?}"),
    }
}

fn unencrypted(path: &Path) {
    let store = Store::open_unencrypted(path).unwrap();
    store.insert_account(&account("old")).unwrap();
}

#[tokio::test]
async fn the_first_start_makes_a_key_and_the_next_one_finds_it() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("new/mail.db");
    let memory = Memory::default();
    let vault = Vault::new(memory.clone());
    let store = open(&path, &vault).await.unwrap();
    store.insert_account(&account("a")).unwrap();
    drop(store);
    assert_eq!(memory.names(), [key_name(&path)]);
    let key = lock(&memory.items)[&key_name(&path)].clone();
    assert_eq!(key.len(), 64);
    // A key made of a repeated byte would mean that nothing random went in.
    assert!(key.chunks(2).any(|byte| byte != &key[..2]));

    let store = open(&path, &vault).await.unwrap();
    assert_eq!(store.accounts().unwrap()[0].id, "a");
    assert_eq!(memory.names().len(), 1);
}

#[tokio::test]
async fn an_unencrypted_database_is_encrypted_at_the_next_start() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let memory = Memory::default();
    let vault = Vault::new(memory.clone());
    unencrypted(&path);
    let store = open(&path, &vault).await.unwrap();
    assert_eq!(store.accounts().unwrap()[0].id, "old");
    drop(store);
    assert_eq!(names(folder.path()), ["mail.db"]);
    assert_eq!(memory.names(), [key_name(&path)]);
}

#[tokio::test]
async fn nothing_happens_without_the_credential_store() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let memory = Memory::default();
    let vault = Vault::new(memory.clone());
    let refused = async || {
        memory.locked.store(true, Ordering::SeqCst);
        let error = open(&path, &vault).await.unwrap_err();
        assert_eq!(
            (error.code.as_str(), error.retryable),
            ("database_locked", true)
        );
        assert!(error.message.contains("Nothing was changed."));
        memory.locked.store(false, Ordering::SeqCst);
    };
    // On the first start,
    refused().await;
    assert!(names(folder.path()).is_empty() && memory.names().is_empty());
    // with a database that is not encrypted yet,
    unencrypted(&path);
    let before = std::fs::read(&path).unwrap();
    refused().await;
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(names(folder.path()), ["mail.db"]);
    // and with one that is.
    drop(open(&path, &vault).await.unwrap());
    refused().await;
    let store = open(&path, &vault).await.unwrap();
    assert_eq!(store.accounts().unwrap().len(), 1);
}

#[tokio::test]
async fn a_key_that_did_not_arrive_is_never_used() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let memory = Memory::default();
    memory.forgets.store(true, Ordering::SeqCst);
    unencrypted(&path);
    let error = open(&path, &Vault::new(memory.clone())).await.unwrap_err();
    assert_eq!(error.code, "database_locked");
    assert_eq!(DatabaseFile::at(&path).unwrap(), DatabaseFile::Unencrypted);
}

#[tokio::test]
async fn a_missing_key_is_not_taken_for_a_damaged_file() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let memory = Memory::default();
    let vault = Vault::new(memory.clone());
    drop(open(&path, &vault).await.unwrap());
    let before = std::fs::read(&path).unwrap();
    let name = key_name(&path);

    let key = lock(&memory.items).remove(&name).unwrap();
    let error = open(&path, &vault).await.unwrap_err();
    assert_eq!(error.code, "database_key_missing");
    assert!(memory.names().is_empty(), "no other key takes its place");
    lock(&memory.items).insert(name.clone(), b"not a key".to_vec());
    let error = open(&path, &vault).await.unwrap_err();
    assert_eq!(error.code, "database_key_missing");
    lock(&memory.items).insert(name, key);

    let mut broken = before.clone();
    broken[2_000] ^= 1;
    std::fs::write(&path, broken).unwrap();
    let error = open(&path, &vault).await.unwrap_err();
    assert_eq!(error.code, "database_corrupt");
    assert!(error.message.starts_with("Sortwren has the key but cannot"));

    std::fs::write(&path, before).unwrap();
    open(&path, &vault).await.unwrap();
}

#[tokio::test]
async fn a_damaged_unencrypted_database_is_kept_and_leaves_no_key_behind() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let memory = Memory::default();
    let mut broken = b"SQLite format 3\0".to_vec();
    broken.extend("not a database ".repeat(900).bytes());
    std::fs::write(&path, &broken).unwrap();
    let error = open(&path, &Vault::new(memory.clone())).await.unwrap_err();
    assert_eq!(error.code, "database_corrupt");
    assert!(error.message.starts_with("Sortwren cannot read the file."));
    assert_eq!(std::fs::read(&path).unwrap(), broken);
    assert!(memory.names().is_empty());
}

/// The file is encrypted by then, so its key has to stay whatever comes next.
#[tokio::test]
async fn a_failure_after_encrypting_keeps_the_key() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let memory = Memory::default();
    let vault = Vault::new(memory.clone());
    let odd = Store::open_unencrypted(&path).unwrap();
    // The next upgrade will not find what it wants to change.
    odd.pretend_version(4).unwrap();
    drop(odd);
    let first = open(&path, &vault).await.unwrap_err();
    assert_eq!(memory.names(), [key_name(&path)]);
    let second = open(&path, &vault).await.unwrap_err();
    assert_eq!((first.code, first.message), (second.code, second.message));
}

#[tokio::test]
async fn two_folders_have_two_keys() {
    let (real, throwaway) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let vault = Vault::new(Memory::default());
    let path = real.path().join("mail.db");
    let other = throwaway.path().join("mail.db");
    let store = open(&path, &vault).await.unwrap();
    store.insert_account(&account("real")).unwrap();
    drop(store);
    drop(open(&other, &vault).await.unwrap());
    assert_ne!(key_name(&path), key_name(&other));
    let store = open(&path, &vault).await.unwrap();
    assert_eq!(store.accounts().unwrap()[0].id, "real");
}

#[tokio::test]
async fn what_a_cut_off_left_is_removed_with_its_key() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let new = folder.path().join("mail.db.new");
    let memory = Memory::default();
    let vault = Vault::new(memory.clone());
    drop(open(&path, &vault).await.unwrap());
    let half = FileKey::new([5; 16], [6; 32]);
    vault
        .set(database_key(half.id()), half.secret())
        .await
        .unwrap();
    drop(Store::create(&new, &half).unwrap());
    assert_eq!(memory.names().len(), 2);

    drop(open(&path, &vault).await.unwrap());
    assert_eq!(memory.names(), [key_name(&path)]);
    assert_eq!(names(folder.path()), ["mail.db"]);
}

#[tokio::test]
async fn the_key_is_in_no_file_and_no_error() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let memory = Memory::default();
    let vault = Vault::new(memory.clone());
    let store = open(&path, &vault).await.unwrap();
    let digits = lock(&memory.items)[&key_name(&path)].clone();
    let digits = String::from_utf8(digits).unwrap();
    let key: Vec<u8> = (0..64)
        .step_by(2)
        .map(|at| u8::from_str_radix(&digits[at..at + 2], 16).unwrap())
        .collect();
    for name in names(folder.path()) {
        let bytes = std::fs::read(folder.path().join(&name)).unwrap();
        let has = |part: &[u8]| bytes.windows(part.len()).any(|w| w == part);
        assert!(!has(digits.as_bytes()) && !has(&key), "{name}");
    }
    drop(store);
    std::fs::write(
        &path,
        [&std::fs::read(&path).unwrap()[..16], &[1; 9_000]].concat(),
    )
    .unwrap();
    let error = open(&path, &vault).await.unwrap_err();
    assert!(!format!("{error:?}").contains(&digits));
}

#[tokio::test]
async fn asking_twice_opens_once_and_a_failure_can_be_repeated() {
    let folder = tempfile::tempdir().unwrap();
    let memory = Memory::default();
    let path = folder.path().join("mail.db");
    let mailbox = Mailbox::new(path.clone(), Vault::new(memory.clone()));
    memory.locked.store(true, Ordering::SeqCst);
    let (a, b) = tokio::join!(mailbox.open(|_| {}), mailbox.open(|_| {}));
    assert!(a.is_err() && b.is_err());
    memory.locked.store(false, Ordering::SeqCst);

    let (a, b) = tokio::join!(mailbox.open(|_| {}), mailbox.open(|_| {}));
    let (a, b) = (a.unwrap(), b.unwrap());
    assert!(Arc::ptr_eq(&a, &b));
    assert_eq!(memory.names(), [key_name(&path)]);
}

/// Damage deep in the file does not keep SQLite from opening it. The window
/// has to hear about it on opening if it is in what it shows first.
#[tokio::test]
async fn what_the_window_shows_first_can_be_read_or_the_file_counts_as_damaged() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let vault = Vault::new(Memory::default());
    let store = open(&path, &vault).await.unwrap();
    store.insert_account(&account("a")).unwrap();
    drop(store);
    let sound = std::fs::read(&path).unwrap();
    let pages = sound.len() / 4096;
    let mut damaged = 0;
    for page in 0..pages {
        let mut broken = sound.clone();
        broken[page * 4096 + 100] ^= 1;
        std::fs::write(&path, broken).unwrap();
        match open(&path, &vault).await {
            Ok(store) => {
                assert_eq!(store.accounts().unwrap()[0].id, "a");
                store.settings().unwrap();
                store.categories().unwrap();
                store.drafts().unwrap();
                store.outbox().unwrap();
                store.counts(None, 0).unwrap();
                store.threads(&first_page(), 0).unwrap();
            }
            Err(error) => {
                assert_eq!(error.code, "database_corrupt", "page {page}");
                assert!(error.message.starts_with("Sortwren has the key but cannot"));
                damaged += 1;
            }
        }
    }
    assert!(0 < damaged && damaged < pages, "{damaged} of {pages}");
}
