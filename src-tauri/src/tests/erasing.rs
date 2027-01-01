//! Erasing everything, the keys to older copies included.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use deskpost_core::model::*;
use deskpost_core::{DatabaseFile, FileKey, Store};

use super::{Memory, account, app};
use crate::opening::{Mailbox, open};
use crate::state::{Core, lock};
use crate::vault::{Vault, ai_key, database_key, mail_key};

/// A mailbox on disk with an account, its password and an AI key.
struct OnDisk {
    folder: tempfile::TempDir,
    path: PathBuf,
    secrets: Memory,
    core: Arc<Core>,
}

async fn on_disk() -> OnDisk {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let secrets = Memory::default();
    let core = start(&path, &secrets).await;
    core.store.insert_account(&account("a")).unwrap();
    for name in [mail_key("a"), ai_key(AiProvider::Openai)] {
        core.vault.set(name, Secret("s".into())).await.unwrap();
    }
    OnDisk {
        folder,
        path,
        secrets,
        core,
    }
}

async fn start(path: &Path, secrets: &Memory) -> Arc<Core> {
    let mailbox = Mailbox::new(path.to_owned(), Vault::new(secrets.clone()));
    mailbox.open(|_| {}).await.unwrap()
}

fn key_name(path: &Path) -> String {
    match DatabaseFile::at(path).unwrap() {
        DatabaseFile::Encrypted(id) => database_key(id),
        other => panic!("{other:?}"),
    }
}

fn names(folder: &Path) -> Vec<String> {
    let files = std::fs::read_dir(folder).unwrap();
    let mut names: Vec<_> = files
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// A file that was set aside earlier, and its key.
async fn set_aside(here: &OnDisk) -> String {
    let key = FileKey::new([5; 16], [6; 32]);
    let elsewhere = tempfile::tempdir().unwrap();
    let old = elsewhere.path().join("mail.db");
    drop(Store::create(&old, &key).unwrap());
    let aside = here.folder.path().join("mail.db.2026-01-02-030405");
    std::fs::copy(old, &aside).unwrap();
    std::fs::write(here.folder.path().join("mail.db.2026-01-02-030405-wal"), "").unwrap();
    let name = database_key(key.id());
    here.core
        .vault
        .set(name.clone(), key.secret())
        .await
        .unwrap();
    name
}

#[tokio::test]
async fn erasing_leaves_a_new_file_with_a_new_key_and_nothing_else() {
    let here = on_disk().await;
    let old = key_name(&here.path);
    let old_secret = lock(&here.secrets.items)[&old].clone();
    set_aside(&here).await;
    assert_eq!(here.secrets.names().len(), 4);

    here.core.erase_all().await.unwrap();
    assert!(here.core.store.accounts().unwrap().is_empty());
    let new = key_name(&here.path);
    assert_ne!(new, old);
    assert_eq!(here.secrets.names(), [new.as_str()]);
    assert_ne!(lock(&here.secrets.items)[&new], old_secret);
    assert!(here.core.store.secrets_to_delete().unwrap().is_empty());

    // The app goes on without a restart, and finds its mail after one.
    here.core.store.insert_account(&account("b")).unwrap();
    let OnDisk {
        folder,
        path,
        secrets,
        core,
    } = here;
    drop(core);
    assert_eq!(names(folder.path()), ["mail.db"]);
    let core = start(&path, &secrets).await;
    assert_eq!(core.store.accounts().unwrap()[0].id, "b");
    assert_eq!(key_name(&path), new);
}

/// Copies the folder and the credential store before everything that is asked
/// of the store, and starts the app from each copy.
#[tokio::test]
async fn a_cut_off_shows_the_old_mail_or_an_empty_mailbox() {
    let here = on_disk().await;
    let old = key_name(&here.path);
    let aside = set_aside(&here).await;
    let copies: Arc<Mutex<Vec<(tempfile::TempDir, Memory)>>> = Arc::default();
    let copy = {
        let (copies, folder) = (copies.clone(), here.folder.path().to_owned());
        let items = here.secrets.items.clone();
        move || {
            let copy = tempfile::tempdir().unwrap();
            for name in names(&folder) {
                // Made again from the log. Windows does not let others read it.
                if !name.ends_with("-shm") {
                    std::fs::copy(folder.join(&name), copy.path().join(&name)).unwrap();
                }
            }
            let secrets = Memory::default();
            *lock(&secrets.items) = lock(&items).clone();
            lock(&copies).push((copy, secrets));
        }
    };
    copy();
    *lock(&here.secrets.before_each) = Some(Box::new(copy));
    here.core.erase_all().await.unwrap();

    let copies = std::mem::take(&mut *lock(&copies));
    // The new key is written and read, and seven secrets are deleted.
    assert!(copies.len() > 9, "{}", copies.len());
    let (mut kept, mut spare) = (0, BTreeSet::new());
    for (at, (folder, secrets)) in copies.into_iter().enumerate() {
        let path = folder.path().join("mail.db");
        let core = start(&path, &secrets).await;
        if core.store.accounts().unwrap().len() == 1 {
            kept += 1;
            assert_eq!(key_name(&path), old, "{at}");
            assert_eq!(secrets.names().len(), 4, "{at}");
            continue;
        }
        let mut left = secrets.names();
        left.retain(|name| *name != key_name(&path));
        // Saved, but cut off before there was a file for it. It opens nothing.
        for name in [&old, &aside, &mail_key("a"), &ai_key(AiProvider::Openai)] {
            assert!(!left.contains(name) && *name != key_name(&path), "{at}");
        }
        spare.extend(left);
        drop(core);
        assert_eq!(names(folder.path()), ["mail.db"], "{at}");
    }
    assert_eq!(kept, 1, "the mail goes before the first secret does");
    assert_eq!(spare.len(), 1, "one key at most");
}

#[tokio::test]
async fn a_secret_that_stays_is_reported_and_tried_again() {
    let here = on_disk().await;
    let stuck = mail_key("a");
    *lock(&here.secrets.stuck) = Some(stuck.clone());
    let error = here.core.erase_all().await.unwrap_err();
    assert_eq!(error.code, "erase_incomplete");
    assert!(error.message.contains("a saved password or key"));
    assert!(here.core.store.accounts().unwrap().is_empty());
    assert_eq!(here.secrets.names(), [key_name(&here.path), stuck.clone()]);
    let OnDisk {
        folder: _folder,
        path,
        secrets,
        core,
    } = here;
    drop(core);

    // It is still stuck, and the mailbox opens all the same.
    drop(start(&path, &secrets).await);
    assert_eq!(secrets.names().len(), 2);
    *lock(&secrets.stuck) = None;
    let key = key_name(&path);
    let core = start(&path, &secrets).await;
    assert_eq!(secrets.names(), [key]);
    assert!(core.store.secrets_to_delete().unwrap().is_empty());
}

/// By then the account is gone, so only the note knows that it had a password.
#[tokio::test]
async fn erasing_again_finishes_what_the_first_time_could_not() {
    let here = on_disk().await;
    *lock(&here.secrets.stuck) = Some(mail_key("a"));
    here.core.erase_all().await.unwrap_err();
    *lock(&here.secrets.stuck) = None;
    here.core.erase_all().await.unwrap();
    assert_eq!(here.secrets.names(), [key_name(&here.path)]);
}

/// The credential store does not answer, so there can be no new key yet.
#[tokio::test]
async fn mail_is_erased_without_the_credential_store_and_the_rest_follows() {
    let here = on_disk().await;
    super::receive(&here.core, 1, "Zanzibar", None);
    let old = key_name(&here.path);
    here.secrets.locked.store(true, Ordering::SeqCst);
    let error = here.core.erase_all().await.unwrap_err();
    assert_eq!(error.code, "erase_incomplete");
    assert!(here.core.store.accounts().unwrap().is_empty());
    assert_eq!(key_name(&here.path), old);
    here.secrets.locked.store(false, Ordering::SeqCst);
    // What is added before the next start stays.
    here.core.store.insert_account(&account("b")).unwrap();
    let kept = ai_key(AiProvider::Openai);
    let new = Secret("new".into());
    here.core
        .keep_ai_key(AiProvider::Openai, new, here.core.erasures())
        .await
        .unwrap();
    let OnDisk {
        folder,
        path,
        secrets,
        core,
    } = here;
    drop(core);

    let core = start(&path, &secrets).await;
    assert_eq!(core.store.accounts().unwrap()[0].id, "b");
    assert_ne!(key_name(&path), old);
    let mut expected = [key_name(&path), kept];
    expected.sort();
    assert_eq!(secrets.names(), expected);
    drop(core);
    assert_eq!(names(folder.path()), ["mail.db"]);
}

/// As on a full disk. Without its key, the file that stays would be lost.
#[tokio::test]
async fn the_key_in_use_stays_when_there_can_be_no_new_file() {
    let here = on_disk().await;
    let old = key_name(&here.path);
    let in_the_way = here.folder.path().join("mail.db.new");
    std::fs::create_dir_all(in_the_way.join("full")).unwrap();
    let error = here.core.erase_all().await.unwrap_err();
    assert_eq!(error.code, "erase_incomplete");
    assert_eq!(here.secrets.names(), [old.as_str()]);
    assert_eq!(here.core.store.secrets_to_delete().unwrap(), [old.as_str()]);
    here.core.store.insert_account(&account("b")).unwrap();
    std::fs::remove_dir_all(in_the_way).unwrap();
    let OnDisk {
        folder: _folder,
        path,
        secrets,
        core,
    } = here;
    drop(core);

    let core = start(&path, &secrets).await;
    assert_eq!(core.store.accounts().unwrap()[0].id, "b");
    assert_eq!(secrets.names(), [key_name(&path)]);
    assert_ne!(key_name(&path), old);
}

/// Something that cannot be deleted like a file, or opened like one, is at the
/// place of the index of its log, which reading does without, or of the log.
#[tokio::test]
async fn an_older_file_that_stays_is_reported_and_tried_again() {
    for (part, can_be_read) in [("shm", true), ("wal", false)] {
        let here = on_disk().await;
        let key = set_aside(&here).await;
        let blocked = format!("mail.db.2026-01-02-030405-{part}");
        let blocked = here.folder.path().join(blocked);
        std::fs::remove_file(&blocked).ok();
        std::fs::create_dir(&blocked).unwrap();
        let error = here.core.erase_all().await.unwrap_err();
        assert!(error.message.contains("an older mail file"));
        // What is needed to find out which passwords were saved with it stays.
        let mut expected = vec![key_name(&here.path)];
        expected.extend((!can_be_read).then_some(key));
        expected.sort();
        assert_eq!(here.secrets.names(), expected, "{part}");
        std::fs::remove_dir(&blocked).unwrap();
        std::fs::write(&blocked, "").unwrap();
        here.core.close().unwrap();

        let core = start(&here.path, &here.secrets).await;
        assert!(core.store.secrets_to_delete().unwrap().is_empty());
        assert_eq!(here.secrets.names(), [key_name(&here.path)], "{part}");
        core.close().unwrap();
        assert_eq!(names(here.folder.path()), ["mail.db"], "{part}");
    }
}

#[tokio::test]
async fn erasing_leaves_other_folders_alone() {
    let here = on_disk().await;
    let other = tempfile::tempdir().unwrap();
    let real = other.path().join("mail.db");
    let vault = Vault::new(here.secrets.clone());
    let store = open(&real, &vault).await.unwrap();
    store.insert_account(&account("real")).unwrap();
    drop(store);
    here.core.erase_all().await.unwrap();
    let store = open(&real, &vault).await.unwrap();
    assert_eq!(store.accounts().unwrap()[0].id, "real");
}

/// A damaged mailbox with an account "a" and the note that an AI key has to
/// go, which could not be removed yet, and the user started over in it.
async fn started_over(damage: impl Fn(&mut Vec<u8>)) -> (OnDisk, String) {
    let here = on_disk().await;
    let old = key_name(&here.path);
    let noted = [ai_key(AiProvider::Openai)];
    here.core.store.note_secrets(&noted).unwrap();
    *lock(&here.secrets.stuck) = noted.into_iter().next();
    here.core.close().unwrap();
    let mut bytes = std::fs::read(&here.path).unwrap();
    damage(&mut bytes);
    std::fs::write(&here.path, bytes).unwrap();
    std::fs::write(here.path.with_extension("db.damaged"), "").unwrap();
    let mailbox = Mailbox::new(here.path.clone(), here.core.vault.clone());
    assert!(mailbox.open(|_| {}).await.is_err());
    let core = mailbox.start_over(|_| {}).await.unwrap();
    *lock(&here.secrets.stuck) = None;
    assert!(core.store.accounts().unwrap().is_empty());
    assert!(here.secrets.names().contains(&mail_key("a")));
    (OnDisk { core, ..here }, old)
}

/// The page that holds the accounts, and not the first one.
fn page_of_accounts(path: &Path, vault: &Vault) -> usize {
    let sound = std::fs::read(path).unwrap();
    let id = match DatabaseFile::at(path).unwrap() {
        DatabaseFile::Encrypted(id) => id,
        other => panic!("{other:?}"),
    };
    let digits = tauri::async_runtime::block_on(vault.get(database_key(id)));
    let key = FileKey::saved(id, &digits.unwrap().unwrap()).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let copy = folder.path().join("mail.db");
    (1..sound.len() / 4096)
        .find(|page| {
            let mut broken = sound.clone();
            broken[page * 4096 + 100] ^= 1;
            std::fs::write(&copy, broken).unwrap();
            let found = Store::remains(&copy, Some(&key)).unwrap();
            found.damaged && found.accounts.is_empty()
        })
        .unwrap()
}

#[tokio::test]
async fn passwords_of_a_mailbox_that_was_set_aside_are_erased_too() {
    // Somewhere at the end, where the accounts are not.
    let (here, old) = started_over(|bytes| {
        let last = bytes.len() - 100;
        bytes[last] ^= 1;
    })
    .await;
    assert!(here.secrets.names().contains(&old));
    here.core.store.insert_account(&account("b")).unwrap();
    let password = Secret("s".into());
    here.core.vault.set(mail_key("b"), password).await.unwrap();
    here.core.erase_all().await.unwrap();
    assert_eq!(here.secrets.names(), [key_name(&here.path)]);
    here.core.close().unwrap();
    assert_eq!(names(here.folder.path()), ["mail.db"]);
}

/// The names can only be read with the key, so the file waits for it.
#[tokio::test]
async fn a_mailbox_that_was_set_aside_is_kept_until_its_passwords_are_known() {
    let (here, old) = started_over(|bytes| {
        let last = bytes.len() - 100;
        bytes[last] ^= 1;
    })
    .await;
    here.secrets.locked.store(true, Ordering::SeqCst);
    let error = here.core.erase_all().await.unwrap_err();
    assert_eq!(error.code, "erase_incomplete");
    here.secrets.locked.store(false, Ordering::SeqCst);
    assert_eq!(
        names(here.folder.path())
            .iter()
            .filter(|n| n.starts_with("mail.db.2"))
            .count(),
        1
    );
    assert!(here.secrets.names().contains(&old));
    // Entered before the next start, under a name that the old file knows too.
    let new = Secret("new".into());
    let asked = here.core.erasures();
    here.core
        .keep_ai_key(AiProvider::Openai, new, asked)
        .await
        .unwrap();
    here.core.close().unwrap();

    let core = start(&here.path, &here.secrets).await;
    let mut expected = [key_name(&here.path), ai_key(AiProvider::Openai)];
    expected.sort();
    assert_eq!(here.secrets.names(), expected);
    core.close().unwrap();
    assert_eq!(names(here.folder.path()), ["mail.db"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn passwords_that_can_no_longer_be_found_are_said_to_be_left() {
    let here = on_disk().await;
    here.core.close().unwrap();
    let (path, vault) = (here.path.clone(), here.core.vault.clone());
    let page = tokio::task::spawn_blocking(move || page_of_accounts(&path, &vault));
    let page = page.await.unwrap();
    let (here, _) = started_over(|bytes| bytes[page * 4096 + 100] ^= 1).await;
    says_what_may_be_left(&here).await;
    // Everything else is gone, and it is not said again.
    let mut expected = [key_name(&here.path), mail_key("a")];
    expected.sort();
    assert_eq!(here.secrets.names(), expected);
    here.core.erase_all().await.unwrap();
}

/// Erases, and expects the advice to keep only what is in use.
async fn says_what_may_be_left(here: &OnDisk) -> String {
    let error = here.core.erase_all().await.unwrap_err();
    assert_eq!(error.code, "erase_incomplete");
    let keep = format!("every entry except \"{}\"", key_name(&here.path));
    assert!(error.message.contains(&keep), "{}", error.message);
    error.message
}

/// The first bytes are the name of the key. When they are damaged, the key
/// seems to be missing, and it stays with the passwords.
#[tokio::test]
async fn a_file_that_names_another_key_is_not_taken_for_one_without_passwords() {
    let (here, old) = started_over(|bytes| bytes[3] ^= 1).await;
    let text = says_what_may_be_left(&here).await;
    assert!(!text.contains("tries again"), "{text}");
    let mut expected = [key_name(&here.path), old, mail_key("a")];
    expected.sort();
    assert_eq!(here.secrets.names(), expected);
}

/// The next start may find the older file damaged, and has nobody to tell.
#[tokio::test]
async fn what_cannot_be_found_out_yet_is_said_together_with_what_is_tried_again() {
    let (here, _) = started_over(|bytes| bytes[2000] ^= 1).await;
    here.secrets.locked.store(true, Ordering::SeqCst);
    let text = says_what_may_be_left(&here).await;
    assert!(text.contains("tries again each time it starts"), "{text}");
}

/// For example while another program has it open.
#[cfg(unix)]
#[tokio::test]
async fn a_file_that_cannot_be_opened_at_one_start_keeps_its_key() {
    use std::fs::{Permissions, set_permissions};
    use std::os::unix::fs::PermissionsExt;

    // Refused at the erasure itself, and only at the start after it.
    for at_once in [true, false] {
        let (here, old) = started_over(|bytes| {
            let last = bytes.len() - 100;
            bytes[last] ^= 1;
        })
        .await;
        let aside = Store::files_set_aside(&here.path).unwrap().remove(0);
        let refuse = |refused| {
            let mode = if refused { 0 } else { 0o600 };
            set_permissions(&aside, Permissions::from_mode(mode)).unwrap();
        };
        refuse(at_once);
        here.secrets.locked.store(!at_once, Ordering::SeqCst);
        here.core.erase_all().await.unwrap_err();
        here.secrets.locked.store(false, Ordering::SeqCst);
        here.core.close().unwrap();
        refuse(true);
        start(&here.path, &here.secrets).await.close().unwrap();
        assert!(here.secrets.names().contains(&old), "{at_once}");

        refuse(false);
        start(&here.path, &here.secrets).await.close().unwrap();
        assert_eq!(here.secrets.names(), [key_name(&here.path)], "{at_once}");
        assert_eq!(names(here.folder.path()), ["mail.db"]);
    }
}

#[tokio::test]
async fn passwords_of_an_unencrypted_file_that_was_set_aside_are_erased_too() {
    let here = on_disk().await;
    let elsewhere = tempfile::tempdir().unwrap();
    let old = elsewhere.path().join("mail.db");
    let store = Store::open_unencrypted(&old).unwrap();
    store.insert_account(&account("old")).unwrap();
    drop(store);
    let aside = here.folder.path().join("mail.db.2026-01-02-030405");
    std::fs::copy(old, aside).unwrap();
    let password = Secret("s".into());
    here.core
        .vault
        .set(mail_key("old"), password)
        .await
        .unwrap();
    here.core.erase_all().await.unwrap();
    assert_eq!(here.secrets.names(), [key_name(&here.path)]);
}

/// The file can be lost to the app right after the mail was erased, for example
/// when it cannot be opened again under its new key.
#[tokio::test]
async fn erasing_never_sounds_as_if_the_mail_were_still_there() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let secrets = Memory::default();
    let mailbox = Mailbox::new(path.clone(), Vault::new(secrets.clone()));
    let core = mailbox.open(|_| {}).await.unwrap();
    core.store.insert_account(&account("a")).unwrap();
    let password = Secret("s".into());
    core.vault.set(mail_key("a"), password).await.unwrap();
    let old = key_name(&path);
    let store = core.store.clone();
    *lock(&secrets.before_each) = Some(Box::new(move || store.close().unwrap()));
    let error = core.erase_all().await.unwrap_err();
    assert_eq!(error.code, "erase_incomplete");
    *lock(&secrets.before_each) = None;

    // The window is loaded again after that message.
    let same = mailbox.open(|_| {}).await.unwrap();
    assert!(Arc::ptr_eq(&core, &same));
    assert!(core.store.accounts().unwrap().is_empty());
    assert_ne!(key_name(&path), old);
    assert_eq!(secrets.names(), [key_name(&path)]);
}

/// The provider can take long to answer whether the key is right.
#[tokio::test]
async fn a_key_that_was_entered_before_erasing_is_not_saved_after_it() {
    let here = on_disk().await;
    let asked = here.core.erasures();
    here.core.erase_all().await.unwrap();
    let key = || Secret("k".into());
    let late = here.core.keep_ai_key(AiProvider::Openai, key(), asked);
    assert_eq!(late.await.unwrap_err().code, "erased_meanwhile");
    assert_eq!(here.secrets.names(), [key_name(&here.path)]);
    let asked = here.core.erasures();
    let entered_again = here.core.keep_ai_key(AiProvider::Openai, key(), asked);
    entered_again.await.unwrap();
    assert_eq!(here.secrets.names().len(), 2);
}

#[tokio::test]
async fn erasing_works_without_a_file_too() {
    let app = app();
    for name in [mail_key("a"), ai_key(AiProvider::Openai)] {
        app.core.vault.set(name, Secret("s".into())).await.unwrap();
    }
    super::receive(&app.core, 1, "Hello", None);
    app.core.erase_all().await.unwrap();
    assert!(app.secrets.names().is_empty());
    assert!(app.core.store.accounts().unwrap().is_empty());
}
