//! Brings the mail database and its key together. The key is in the credential
//! store, under a name that the file itself gives.
//!
//! A new key is saved, and read back, before anything is encrypted with it. So
//! there is never a file whose key was not stored.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sortwren_core::model::{AppError, ThreadQuery, View};
use sortwren_core::{DatabaseFile, FileKey, Store};
use tokio::sync::OnceCell;

use crate::erasing;
use crate::state::{Core, Event, no_randomness, now};
use crate::vault::{Vault, advice, database_key};

/// The mail on this computer, which is opened when the window asks for it. The
/// system may want a password first, and the user has to see who is asking.
pub struct Mailbox {
    pub path: PathBuf,
    vault: Vault,
    core: OnceCell<Arc<Core>>,
}

impl Mailbox {
    pub fn new(path: PathBuf, vault: Vault) -> Self {
        Self {
            path,
            vault,
            core: OnceCell::new(),
        }
    }

    /// Opens the mail once, however often and from wherever it is asked for.
    /// After a failure it can be asked for again.
    pub async fn open(
        &self,
        emit: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Arc<Core>, AppError> {
        self.once(open(&self.path, &self.vault), emit).await
    }

    /// Makes an empty mailbox in place of a file that is lost: its key is gone,
    /// or it is damaged. The file is set aside. In every other case this is the
    /// same as `open`, so a key that turned up again still opens the mail.
    pub async fn start_over(
        &self,
        emit: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Arc<Core>, AppError> {
        let fresh = async {
            match open(&self.path, &self.vault).await {
                Err(error) if is_lost(&error) => {
                    let path = self.path.clone();
                    on_disk(move || Store::set_aside(&path, now())).await?;
                    open(&self.path, &self.vault).await
                }
                other => other,
            }
        };
        self.once(fresh, emit).await
    }

    async fn once(
        &self,
        store: impl Future<Output = Result<Store, AppError>>,
        emit: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Arc<Core>, AppError> {
        let core = self
            .core
            .get_or_try_init(|| async { Ok(Core::new(store.await?, self.vault.clone(), emit)) });
        core.await.cloned()
    }
}

fn is_lost(error: &AppError) -> bool {
    matches!(
        error.code.as_str(),
        "database_key_missing" | "database_corrupt"
    )
}

/// Opens the mail database. Makes it on the first start, and encrypts one from
/// a version that did not.
pub async fn open(path: &Path, vault: &Vault) -> Result<Store, AppError> {
    let database = path.to_owned();
    let found = on_disk(move || DatabaseFile::at(&database))
        .await
        .map_err(|error| damaged(error, "Sortwren cannot read the file."))?;
    clear_leftovers(path, vault).await;
    let store = match found {
        DatabaseFile::Encrypted(id) => {
            let saved = vault.get(database_key(id)).await.map_err(without_store)?;
            let key = saved
                .and_then(|digits| FileKey::saved(id, &digits))
                .ok_or_else(key_missing)?;
            on_disk_with(path, key, Store::open)
                .await
                .map_err(unreadable)?
        }
        DatabaseFile::Unencrypted => with_new_key(path, vault, Store::encrypt)
            .await
            .map_err(|error| damaged(error, "Sortwren cannot read the file."))?,
        DatabaseFile::Missing => with_new_key(path, vault, Store::create).await?,
    };
    let store = on_disk(move || {
        // A message cut off by the last exit is shown as failed, never sent twice.
        store.recover_outbox()?;
        read_first(&store)?;
        Ok(store)
    })
    .await
    .map_err(unreadable)?;
    // The user was told when it happened. The mailbox can be used meanwhile.
    if let Err(error) = erasing::finish(&store, vault).await {
        eprintln!("{}", error.message);
    }
    Ok(store)
}

/// Reads what the window shows first. If that part of the file is damaged, the
/// user hears of it here, where there is something to do about it.
fn read_first(store: &Store) -> Result<(), AppError> {
    store.settings()?;
    store.accounts()?;
    store.categories()?;
    store.drafts()?;
    store.outbox()?;
    store.counts(None, now())?;
    store.threads(&first_page(), now())?;
    Ok(())
}

pub fn first_page() -> ThreadQuery {
    ThreadQuery {
        view: View::Inbox,
        account_id: None,
        category_id: None,
        search: None,
        unread_only: false,
        cursor: None,
        limit: 60,
    }
}

/// Makes a file with a new key. If that fails, the key goes again, unless the
/// file at `path` already needs it.
pub async fn with_new_key<T: Send + 'static>(
    path: &Path,
    vault: &Vault,
    make: impl FnOnce(&Path, &FileKey) -> Result<T, AppError> + Send + 'static,
) -> Result<T, AppError> {
    let key = new_key(vault).await?;
    let made = on_disk_with(path, key.clone(), make).await;
    if made.is_err() {
        let unused =
            DatabaseFile::at(path).is_ok_and(|file| file != DatabaseFile::Encrypted(key.id()));
        // A key without a file opens nothing, so the first error is what counts.
        if unused && let Err(error) = vault.delete(database_key(key.id())).await {
            eprintln!("An unused key could not be removed: {}", error.message);
        }
    }
    made
}

/// A cut-off right after this leaves a key that opens nothing. The other order
/// could leave a file that nothing opens.
async fn new_key(vault: &Vault) -> Result<FileKey, AppError> {
    let (mut id, mut bytes) = ([0; 16], [0; 32]);
    getrandom::fill(&mut id).map_err(no_randomness)?;
    getrandom::fill(&mut bytes).map_err(no_randomness)?;
    let key = FileKey::new(id, bytes);
    let name = database_key(key.id());
    vault
        .set(name.clone(), key.secret())
        .await
        .map_err(without_store)?;
    match vault.get(name).await.map_err(without_store)? {
        Some(saved) if saved.0 == key.secret().0 => Ok(key),
        _ => Err(locked()),
    }
}

/// Removes what a cut-off left beside the database, with its key. The key goes
/// first: without the file nothing would know its name. If the credential store
/// does not answer, both stay for the next start.
async fn clear_leftovers(path: &Path, vault: &Vault) {
    let new = Store::unfinished(path);
    let Ok(DatabaseFile::Encrypted(id)) = DatabaseFile::at(&new) else {
        return;
    };
    let cleared = match vault.delete(database_key(id)).await {
        Ok(()) => on_disk(move || Store::remove(&new)).await,
        Err(error) => Err(error),
    };
    if let Err(error) = cleared {
        eprintln!("An unfinished database is still there: {}", error.message);
    }
}

async fn on_disk_with<T: Send + 'static>(
    path: &Path,
    key: FileKey,
    work: impl FnOnce(&Path, &FileKey) -> Result<T, AppError> + Send + 'static,
) -> Result<T, AppError> {
    let path: PathBuf = path.to_owned();
    on_disk(move || work(&path, &key)).await
}

/// Encrypting can take a while, so it runs on a thread made for that.
pub async fn on_disk<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, AppError> + Send + 'static,
) -> Result<T, AppError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .unwrap_or_else(|_| {
            Err(AppError::retryable(
                "database",
                "Something went wrong while opening the mail database. Try again.",
            ))
        })
}

/// What the credential store reports is about saving a password. Here nothing
/// was saved, and the mail is what cannot be reached.
fn without_store(error: AppError) -> AppError {
    match error.code.as_str() {
        "credential_store" => locked(),
        "credential_damaged" => key_missing(),
        _ => error,
    }
}

fn locked() -> AppError {
    AppError::retryable(
        "database_locked",
        format!(
            "Your mail is encrypted, and its key is in your system's credential store, which could not be reached. Nothing was changed. {}",
            advice()
        ),
    )
}

fn key_missing() -> AppError {
    AppError::retryable(
        "database_key_missing",
        "Your mail is encrypted, and its key is no longer in your system's credential store. This can happen after a login password was reset, or when the file came from another computer. Without the key nobody can read the file, and we cannot restore it.",
    )
}

fn unreadable(error: AppError) -> AppError {
    damaged(error, "Sortwren has the key but cannot read the file.")
}

/// Other errors have their own advice.
fn damaged(error: AppError, what: &str) -> AppError {
    if error.code != "database_corrupt" {
        return error;
    }
    AppError::retryable(
        "database_corrupt",
        format!(
            "{what} If you have a backup of it, quit Sortwren and put the backup in its place."
        ),
    )
}
