//! With made-up secrets in place of the portal's.

use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use oo7::Secret as Bytes;
use sortwren_core::model::*;

use super::account;
use crate::keyfile::{KeyFile, beside};
use crate::opening::Mailbox;
use crate::state::lock;
use crate::vault::{Backend, Vault, mail_key, unavailable};

/// What the portal answers: another secret for every number. 0 is none at all,
/// and 255 is a portal that is not there.
fn file(folder: &Path, answer: &Arc<AtomicU8>) -> KeyFile {
    let answer = answer.clone();
    KeyFile::with(beside(&folder.join("mail.db")), move || {
        match answer.load(Ordering::SeqCst) {
            0 => Ok(Bytes::blob([])),
            255 => Err(unavailable()),
            other => Ok(Bytes::blob([other; 64])),
        }
    })
}

fn names(folder: &Path) -> Vec<String> {
    let files = std::fs::read_dir(folder).unwrap();
    let mut names: Vec<_> = files
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn keeps_secrets_encrypted_over_a_restart() {
    let folder = tempfile::tempdir().unwrap();
    let answer = Arc::new(AtomicU8::new(1));
    let here = file(folder.path(), &answer);
    assert_eq!(here.read("mail:a").unwrap(), None);
    here.write("mail:a", b"made-up password").unwrap();
    here.write("mail:b", &[7; 2_400]).unwrap();
    here.write("mail:a", b"newer").unwrap();

    let again = file(folder.path(), &answer);
    assert_eq!(again.read("mail:a").unwrap().unwrap(), b"newer");
    assert_eq!(again.read("mail:b").unwrap().unwrap(), [7; 2_400]);
    again.delete("mail:a").unwrap();
    again.delete("mail:a").unwrap();
    assert_eq!(again.read("mail:a").unwrap(), None);
    assert_eq!(again.read("mail:b").unwrap().unwrap(), [7; 2_400]);

    let path = folder.path().join("passwords.keyring");
    let bytes = std::fs::read(&path).unwrap();
    assert!(!bytes.windows(5).any(|part| part == b"newer"));
    assert!(!bytes.windows(6).any(|part| part == b"mail:b"));
    use std::os::unix::fs::PermissionsExt;
    let mode = path.metadata().unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert_eq!(
        names(folder.path()),
        ["passwords.keyring"],
        "nothing beside it"
    );
}

#[test]
fn another_secret_changes_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let answer = Arc::new(AtomicU8::new(1));
    let here = file(folder.path(), &answer);
    here.write("mail:a", b"password").unwrap();
    let before = std::fs::read(folder.path().join("passwords.keyring")).unwrap();
    for (other, code) in [
        (2, "credential_damaged"),
        (0, "credential_store"),
        (255, "credential_store"),
    ] {
        answer.store(other, Ordering::SeqCst);
        assert_eq!(here.read("mail:a").unwrap_err().code, code);
        assert_eq!(here.write("mail:a", b"x").unwrap_err().code, code);
        assert_eq!(here.delete("mail:a").unwrap_err().code, code);
    }
    let after = std::fs::read(folder.path().join("passwords.keyring")).unwrap();
    assert!(before == after);
    answer.store(1, Ordering::SeqCst);
    assert_eq!(here.read("mail:a").unwrap().unwrap(), b"password");
}

#[test]
fn a_damaged_file_is_reported_and_left_alone() {
    let folder = tempfile::tempdir().unwrap();
    let here = file(folder.path(), &Arc::new(AtomicU8::new(1)));
    here.write("mail:a", b"password").unwrap();
    let path = folder.path().join("passwords.keyring");
    let whole = std::fs::read(&path).unwrap();
    for broken in [&whole[..0], &whole[..whole.len() / 2], b"something else"] {
        std::fs::write(&path, broken).unwrap();
        assert_eq!(here.read("mail:a").unwrap_err().code, "credential_damaged");
        assert_eq!(
            here.write("mail:a", b"x").unwrap_err().code,
            "credential_damaged"
        );
        assert!(std::fs::read(&path).unwrap() == broken);
    }
}

#[test]
fn a_cut_off_write_leaves_the_old_file() {
    let folder = tempfile::tempdir().unwrap();
    let here = file(folder.path(), &Arc::new(AtomicU8::new(1)));
    here.write("mail:a", b"password").unwrap();
    std::fs::write(folder.path().join(".tmpkeyring0011"), b"half").unwrap();
    assert_eq!(here.read("mail:a").unwrap().unwrap(), b"password");
}

/// A desktop that gives another secret each time must not be trusted with the
/// only key to the mail.
#[tokio::test]
async fn a_portal_that_forgets_is_noticed_before_there_is_mail() {
    let folder = tempfile::tempdir().unwrap();
    let count = Mutex::new(0);
    let store = KeyFile::with(beside(&folder.path().join("mail.db")), move || {
        let mut count = lock(&count);
        *count += 1;
        Ok(Bytes::blob([*count; 64]))
    });
    let mailbox = Mailbox::new(folder.path().join("mail.db"), Vault::new(store));
    let error = mailbox.open(|_| {}).await.err().unwrap();
    assert_eq!(error.code, "database_locked");
    assert!(error.message.contains("a different secret each time"));
    // The file that this left is no reason to give up when the portal works again.
    assert!(mailbox.open(|_| {}).await.is_err());
    let error = mailbox.start_over(|_| {}).await.err().unwrap();
    assert_eq!(error.code, "database_locked");
    assert!(!folder.path().join("mail.db").exists());
}

#[tokio::test]
async fn starting_over_keeps_the_old_secrets_until_everything_is_erased() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let answer = Arc::new(AtomicU8::new(1));
    let mailbox = || Mailbox::new(path.clone(), Vault::new(file(folder.path(), &answer)));
    let first = mailbox();
    let core = first.open(|_| {}).await.unwrap();
    core.store.insert_account(&account("a")).unwrap();
    core.vault
        .set(mail_key("a"), Secret("password".into()))
        .await
        .unwrap();
    drop((core, first));

    answer.store(2, Ordering::SeqCst);
    let second = mailbox();
    let error = second.open(|_| {}).await.err().unwrap();
    assert_eq!(error.code, "database_key_missing");
    let is_old = |name: &&String| name.starts_with("passwords.keyring.");
    assert_eq!(names(folder.path()).iter().filter(is_old).count(), 0);
    let core = second.start_over(|_| {}).await.unwrap();
    assert!(core.store.accounts().unwrap().is_empty());
    assert_eq!(names(folder.path()).iter().filter(is_old).count(), 1);

    std::fs::write(folder.path().join(".tmpkeyring0011"), b"cut off").unwrap();
    // It says that the older file could not be read. Its key is gone all the same.
    let _ = core.erase_all().await;
    assert_eq!(names(folder.path()).iter().filter(is_old).count(), 0);
    assert!(!folder.path().join(".tmpkeyring0011").exists());
}

#[tokio::test]
async fn an_old_password_file_that_stays_is_removed_at_the_next_start() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let answer = Arc::new(AtomicU8::new(1));
    let mailbox = || Mailbox::new(path.clone(), Vault::new(file(folder.path(), &answer)));
    let first = mailbox();
    let core = first.open(|_| {}).await.unwrap();
    // A folder cannot be deleted as a file.
    let old = folder.path().join("passwords.keyring.1");
    std::fs::create_dir(&old).unwrap();
    let error = core.erase_all().await.unwrap_err();
    assert_eq!(error.code, "erase_incomplete");
    drop((core, first));

    std::fs::remove_dir(&old).unwrap();
    std::fs::write(&old, b"old").unwrap();
    let core = mailbox().open(|_| {}).await.unwrap();
    assert!(!old.exists());
    assert!(core.store.secrets_to_delete().unwrap().is_empty());
}

#[tokio::test]
async fn erasing_leaves_no_key_to_the_old_mail() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let answer = Arc::new(AtomicU8::new(1));
    let mailbox = Mailbox::new(path.clone(), Vault::new(file(folder.path(), &answer)));
    let core = mailbox.open(|_| {}).await.unwrap();
    core.store.insert_account(&account("a")).unwrap();
    // As snapd copies it.
    let copy = tempfile::tempdir().unwrap();
    core.store.compact().unwrap();
    std::fs::copy(&path, copy.path().join("mail.db")).unwrap();
    core.erase_all().await.unwrap();
    std::fs::copy(
        folder.path().join("passwords.keyring"),
        copy.path().join("passwords.keyring"),
    )
    .unwrap();
    let old = Mailbox::new(
        copy.path().join("mail.db"),
        Vault::new(file(copy.path(), &answer)),
    );
    let error = old.open(|_| {}).await.err().unwrap();
    assert_eq!(error.code, "database_key_missing");
}
