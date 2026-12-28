//! The key to the mail database: made once, kept in the credential store, and
//! found again.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use sortwren_core::model::{AppError, SyncPhase};
use sortwren_core::{DatabaseFile, FileKey, Store};

use super::{Memory, account};
use crate::opening::{Mailbox, first_page, open};
use crate::state::{Core, lock};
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
    let refused = async |start: &str| {
        memory.locked.store(true, Ordering::SeqCst);
        let error = open(&path, &vault).await.unwrap_err();
        assert_eq!(
            (error.code.as_str(), error.retryable),
            ("database_locked", true)
        );
        assert!(error.message.starts_with(start), "{}", error.message);
        assert!(error.message.contains("Nothing was changed."));
        memory.locked.store(false, Ordering::SeqCst);
    };
    // It must not say that mail is encrypted when it is not.
    let not_yet = "Sortwren encrypts your mail with a key";
    // On the first start,
    refused(not_yet).await;
    assert!(names(folder.path()).is_empty() && memory.names().is_empty());
    // with a database that is not encrypted yet,
    unencrypted(&path);
    let before = std::fs::read(&path).unwrap();
    refused(not_yet).await;
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(names(folder.path()), ["mail.db"]);
    // and with one that is.
    drop(open(&path, &vault).await.unwrap());
    refused("Your mail is encrypted, and its key").await;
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
    assert!(error.message.contains("not encrypted, so others may"));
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

/// The app never makes this: an unfinished file has a key of its own.
#[tokio::test]
async fn a_copy_under_the_name_of_an_unfinished_file_does_not_cost_the_key() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let memory = Memory::default();
    let vault = Vault::new(memory.clone());
    drop(open(&path, &vault).await.unwrap());
    let copy = folder.path().join("mail.db.new");
    std::fs::copy(&path, &copy).unwrap();
    for _ in 0..2 {
        drop(open(&path, &vault).await.unwrap());
        assert_eq!(memory.names(), [key_name(&path)]);
        assert!(copy.exists());
    }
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

/// A folder whose newest mail is still in the write-ahead log, as after a crash.
async fn crashed(folder: &Path, vault: &Vault) -> std::path::PathBuf {
    let elsewhere = tempfile::tempdir().unwrap();
    let running = elsewhere.path().join("mail.db");
    let store = open(&running, vault).await.unwrap();
    store.insert_account(&account("old")).unwrap();
    for name in ["mail.db", "mail.db-wal"] {
        std::fs::copy(elsewhere.path().join(name), folder.join(name)).unwrap();
    }
    drop(store);
    folder.join("mail.db")
}

#[tokio::test]
async fn starting_over_keeps_the_old_file_for_when_the_key_turns_up() {
    let folder = tempfile::tempdir().unwrap();
    let memory = Memory::default();
    let vault = Vault::new(memory.clone());
    let path = crashed(folder.path(), &vault).await;
    let old = key_name(&path);
    let key = lock(&memory.items).remove(&old).unwrap();
    let mailbox = Mailbox::new(path.clone(), vault.clone());
    let error = mailbox.open(|_| {}).await.err().unwrap();
    assert_eq!(error.code, "database_key_missing");

    let core = mailbox.start_over(|_| {}).await.unwrap();
    assert!(core.store.accounts().unwrap().is_empty());
    assert_eq!(memory.names(), [key_name(&path)]);
    let aside: Vec<_> = names(folder.path())
        .into_iter()
        .filter(|name| name.starts_with("mail.db.2"))
        .collect();
    let [file, log] = aside.as_slice() else {
        panic!("{aside:?}");
    };
    assert_eq!(*log, format!("{file}-wal"));

    // As the user would do it by hand.
    lock(&memory.items).insert(old, key);
    let again = tempfile::tempdir().unwrap();
    let restored = again.path().join("mail.db");
    std::fs::copy(folder.path().join(file), &restored).unwrap();
    std::fs::copy(folder.path().join(log), again.path().join("mail.db-wal")).unwrap();
    let store = open(&restored, &vault).await.unwrap();
    assert_eq!(store.accounts().unwrap()[0].id, "old");
}

#[tokio::test]
async fn starting_over_replaces_a_damaged_file() {
    for encrypted in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("mail.db");
        let vault = Vault::new(Memory::default());
        unencrypted(&path);
        if encrypted {
            drop(open(&path, &vault).await.unwrap());
        }
        let mut broken = std::fs::read(&path).unwrap();
        broken[100..3_000].fill(7);
        std::fs::write(&path, &broken).unwrap();
        let mailbox = Mailbox::new(path.clone(), vault);
        let error = mailbox.open(|_| {}).await.err().unwrap();
        assert_eq!(error.code, "database_corrupt");
        let core = mailbox.start_over(|_| {}).await.unwrap();
        assert!(core.store.accounts().unwrap().is_empty());
        let names = names(folder.path());
        let aside = names.iter().find(|name| name.starts_with("mail.db.2"));
        let aside = aside.unwrap_or_else(|| panic!("encrypted: {encrypted}, {names:?}"));
        let kept = std::fs::read(folder.path().join(aside)).unwrap();
        assert!(kept == broken, "changed while it was set aside");
    }
}

#[tokio::test]
async fn starting_over_leaves_a_file_alone_that_is_not_lost() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let memory = Memory::default();
    let vault = Vault::new(memory.clone());
    let store = open(&path, &vault).await.unwrap();
    store.insert_account(&account("a")).unwrap();
    drop(store);

    memory.locked.store(true, Ordering::SeqCst);
    let mailbox = Mailbox::new(path.clone(), vault.clone());
    let error = mailbox.start_over(|_| {}).await.err().unwrap();
    assert_eq!(error.code, "database_locked");
    memory.locked.store(false, Ordering::SeqCst);
    assert_eq!(names(folder.path()), ["mail.db"]);

    // The key is there after all, so this is the mail and not an empty mailbox.
    let core = mailbox.start_over(|_| {}).await.unwrap();
    assert_eq!(core.store.accounts().unwrap()[0].id, "a");
    let same = mailbox.start_over(|_| {}).await.unwrap();
    assert!(Arc::ptr_eq(&core, &same));
    drop((core, same, mailbox));

    let newer = tempfile::tempdir().unwrap();
    let path = newer.path().join("mail.db");
    let store = Store::open_unencrypted(&path).unwrap();
    store.pretend_version(9_999).unwrap();
    drop(store);
    let mailbox = Mailbox::new(path, vault);
    assert!(mailbox.start_over(|_| {}).await.is_err());
    let names = names(newer.path());
    assert!(!names.iter().any(|name| name.starts_with("mail.db.2")));
}

/// A mailbox with a message whose text is on a page that no start reads, and
/// where that page is.
async fn with_a_long_message(path: &Path, vault: &Vault) -> usize {
    let store = open(path, vault).await.unwrap();
    store.insert_account(&account("a")).unwrap();
    let core = Core::new(store, vault.clone(), |_| {});
    super::receive(&core, 1, "Hello", Some(&"<p>word</p>".repeat(9_000)));
    core.close().unwrap();
    let sound = std::fs::read(path).unwrap();
    for page in 1..sound.len() / 4096 {
        damage(path, &sound, page);
        let Ok(store) = open(path, vault).await else {
            continue;
        };
        let first = store.threads(&first_page(), 0).unwrap().items[0].id;
        let hidden = store.thread(first).is_err();
        drop(store);
        std::fs::write(path, &sound).unwrap();
        std::fs::remove_file(path.with_extension("db.damaged")).ok();
        if hidden {
            return page;
        }
    }
    panic!("every page is read at the start");
}

fn damage(path: &Path, sound: &[u8], page: usize) {
    let mut broken = sound.to_owned();
    broken[page * 4096 + 100] ^= 1;
    std::fs::write(path, broken).unwrap();
}

/// What a user meets who opens the damaged message.
fn read_message(core: &Core) -> AppError {
    let first = core.store.threads(&first_page(), 0).unwrap().items[0].id;
    core.store.thread(first).unwrap_err()
}

#[tokio::test]
async fn damage_that_shows_later_has_a_way_out_at_the_next_start() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let vault = Vault::new(Memory::default());
    let page = with_a_long_message(&path, &vault).await;
    damage(&path, &std::fs::read(&path).unwrap(), page);
    let mailbox = Mailbox::new(path.clone(), vault.clone());
    let core = mailbox.open(|_| {}).await.unwrap();
    let error = read_message(&core);
    assert_eq!(error.code, "database_corrupt");
    assert!(error.message.contains("Restart Sortwren"));
    drop((core, mailbox));

    let mailbox = Mailbox::new(path.clone(), vault.clone());
    let error = mailbox.open(|_| {}).await.err().unwrap();
    assert_eq!(
        (error.code.as_str(), error.retryable),
        ("database_corrupt", true)
    );
    assert!(error.message.starts_with("Part of the file is damaged."));
    assert!(error.message.ends_with("to copy your drafts, try again."));
    // Trying again opens the rest, to read and to save, until the next start.
    let core = mailbox.open(|_| {}).await.unwrap();
    assert_eq!(core.store.accounts().unwrap().len(), 1);
    core.store.insert_account(&account("c")).unwrap();
    drop((core, mailbox));

    let mailbox = Mailbox::new(path.clone(), vault.clone());
    assert!(mailbox.open(|_| {}).await.is_err());
    let core = mailbox.start_over(|_| {}).await.unwrap();
    assert!(core.store.accounts().unwrap().is_empty());
    let aside = |name: &String| name.starts_with("mail.db.2");
    assert_eq!(
        names(folder.path())
            .iter()
            .filter(|name| aside(name))
            .count(),
        1
    );
    // The new file is not the damaged one.
    core.store.insert_account(&account("b")).unwrap();
    drop((core, mailbox));
    let mailbox = Mailbox::new(path, vault);
    let core = mailbox.open(|_| {}).await.unwrap();
    assert_eq!(core.store.accounts().unwrap()[0].id, "b");
}

/// The window can be loaded again while the app runs.
#[tokio::test]
async fn damage_has_a_way_out_in_an_app_that_is_running() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let vault = Vault::new(Memory::default());
    let page = with_a_long_message(&path, &vault).await;
    let sound = std::fs::read(&path).unwrap();
    damage(&path, &sound, page);
    let mailbox = Mailbox::new(path.clone(), vault);
    let core = mailbox.open(|_| {}).await.unwrap();
    core.start().unwrap();
    lock(&core.remote_allowed).insert(1, Vec::new());
    read_message(&core);
    let error = mailbox.open(|_| {}).await.err().unwrap();
    assert_eq!(error.code, "database_corrupt");
    assert!(
        lock(&core.workers).is_empty(),
        "nothing goes on without mail"
    );

    let fresh = mailbox.start_over(|_| {}).await.unwrap();
    assert!(
        Arc::ptr_eq(&core, &fresh),
        "the window has this one already"
    );
    assert!(core.store.accounts().unwrap().is_empty());
    // The first message in the new file has the number of the old one.
    assert!(lock(&core.remote_allowed).is_empty());
    core.store.insert_account(&account("b")).unwrap();
    core.start().unwrap();
    assert_eq!(lock(&core.workers).len(), 1);
    core.start().unwrap();
    assert!(Arc::ptr_eq(&core, &mailbox.open(|_| {}).await.unwrap()));
    assert_eq!(core.store.accounts().unwrap()[0].id, "b");
}

/// The window was loaded again while the whole file was being read. The answer
/// to the first question went to a page that is gone.
#[tokio::test]
async fn only_a_question_after_the_answer_counts_as_trying_again() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let vault = Vault::new(Memory::default());
    let page = with_a_long_message(&path, &vault).await;
    damage(&path, &std::fs::read(&path).unwrap(), page);
    std::fs::write(path.with_extension("db.damaged"), "").unwrap();
    let mailbox = Mailbox::new(path, vault);
    let (first, second) = tokio::join!(mailbox.open(|_| {}), mailbox.open(|_| {}));
    for answer in [first, second] {
        assert_eq!(answer.err().unwrap().code, "database_corrupt");
    }
    mailbox.open(|_| {}).await.unwrap();
}

/// Storing a new message could be what makes the rest unreadable.
#[tokio::test]
async fn nothing_is_fetched_into_a_damaged_file() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let mailbox = Mailbox::new(path.clone(), Vault::new(Memory::default()));
    let core = mailbox.open(|_| {}).await.unwrap();
    core.store.insert_account(&account("a")).unwrap();
    std::fs::write(path.with_extension("db.damaged"), "").unwrap();
    core.start().unwrap();
    assert!(lock(&core.workers).is_empty());
    let state = &core.sync_states()[0];
    assert_eq!(state.phase, SyncPhase::Error);
    assert!(
        state
            .message
            .as_ref()
            .unwrap()
            .contains("not fetched while")
    );

    // It was not damaged after all, and the window was loaded again.
    let core = mailbox.open(|_| {}).await.unwrap();
    core.start().unwrap();
    assert_eq!(lock(&core.workers).len(), 1);
    core.close().unwrap();
}

/// The reason can pass, as with a network drive, so the file may be sound. A
/// folder in its place stands in for that: it is there, and cannot be read.
#[tokio::test]
async fn a_file_that_cannot_be_read_just_now_is_never_set_aside() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    std::fs::create_dir(&path).unwrap();
    let mailbox = Mailbox::new(path, Vault::new(Memory::default()));
    // Windows does not even open it.
    let expected = if cfg!(windows) {
        "database_access"
    } else {
        "database_unread"
    };
    let opened = mailbox.open(|_| {}).await;
    let started_over = mailbox.start_over(|_| {}).await;
    for answer in [opened, started_over] {
        assert_eq!(answer.err().unwrap().code, expected);
    }
    let left: Vec<_> = std::fs::read_dir(folder.path()).unwrap().collect();
    assert_eq!(left.len(), 1, "{left:?}");
}

/// What failed for a moment was noted as damage. Trying again finds the file
/// sound, so mail is fetched again, without a restart.
#[tokio::test]
async fn trying_again_ends_the_pause_when_the_file_is_sound() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let vault = Vault::new(Memory::default());
    let page = with_a_long_message(&path, &vault).await;
    let sound = std::fs::read(&path).unwrap();
    damage(&path, &sound, page);
    std::fs::write(path.with_extension("db.damaged"), "").unwrap();
    let mailbox = Mailbox::new(path.clone(), vault);
    let error = mailbox.open(|_| {}).await.err().unwrap();
    assert_eq!(error.code, "database_corrupt");
    std::fs::write(&path, sound).unwrap();
    let core = mailbox.open(|_| {}).await.unwrap();
    assert!(!core.store.damage_noted());
    core.start().unwrap();
    assert_eq!(
        lock(&core.workers).len(),
        core.store.accounts().unwrap().len()
    );
    core.close().unwrap();
}

#[tokio::test]
async fn a_file_that_was_closed_is_opened_again() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.db");
    let memory = Memory::default();
    let mailbox = Mailbox::new(path.clone(), Vault::new(memory.clone()));
    let core = mailbox.open(|_| {}).await.unwrap();
    core.store.insert_account(&account("a")).unwrap();
    core.close().unwrap();
    assert_eq!(names(folder.path()), ["mail.db"], "as after quitting");
    memory.locked.store(true, Ordering::SeqCst);
    assert_eq!(
        mailbox.open(|_| {}).await.err().unwrap().code,
        "database_locked"
    );
    memory.locked.store(false, Ordering::SeqCst);
    mailbox.open(|_| {}).await.unwrap();
    assert_eq!(core.store.accounts().unwrap()[0].id, "a");
}
