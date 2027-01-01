//! Brings the mail database and its key together. The key is in the credential
//! store, under a name that the file itself gives.
//!
//! A new key is saved, and read back, before anything is encrypted with it. So
//! there is never a file whose key was not stored.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use deskpost_core::model::{AppError, ThreadQuery, UpdatePlace, View};
use deskpost_core::{DatabaseFile, FileKey, Store};
use tokio::sync::Mutex;

use crate::agents::listener::Place;
use crate::erasing;
use crate::state::{Core, Event, no_randomness, now};
use crate::vault::{Vault, advice, database_key, in_snap};

/// The mail on this computer, which is opened when the window asks for it. The
/// system may want a password first, and the user has to see who is asking.
pub struct Mailbox {
    pub path: PathBuf,
    vault: Vault,
    /// The same one until the app ends. If its file has to be opened again, or
    /// another one takes its place, everyone who has this goes on with that.
    core: Mutex<Option<Arc<Core>>>,
    /// The last answer was that not all of the file can be read. Whoever asks
    /// again after it wants what can.
    told: AtomicBool,
    /// Where agents would connect to this mail, and in which package.
    agents: Option<(UpdatePlace, Place)>,
}

impl Mailbox {
    pub fn new(path: PathBuf, vault: Vault) -> Self {
        Self {
            path,
            vault,
            core: Mutex::default(),
            told: AtomicBool::new(false),
            agents: None,
        }
    }

    /// Without this, nothing ever listens for agents.
    #[must_use]
    pub(crate) fn for_agents(mut self, here: UpdatePlace, place: Place) -> Self {
        self.agents = Some((here, place));
        self
    }

    /// Opens the mail once, however often and from wherever it is asked for.
    /// After a failure it can be asked for again.
    pub async fn open(
        &self,
        emit: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Arc<Core>, AppError> {
        self.once(false, emit).await
    }

    /// Makes an empty mailbox in place of a file that is lost: its key is gone,
    /// or it is damaged. The file is set aside. In every other case this is the
    /// same as `open`, so a key that turned up again still opens the mail.
    pub async fn start_over(
        &self,
        emit: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Arc<Core>, AppError> {
        self.once(true, emit).await
    }

    async fn once(
        &self,
        fresh: bool,
        emit: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Arc<Core>, AppError> {
        // Before waiting: a window that was loaded again during a long check has
        // not been told anything.
        let all = fresh || !self.told.load(Ordering::SeqCst);
        let mut opened = self.core.lock().await;
        if let Some(core) = &*opened {
            if is_sound(core).await {
                return Ok(core.clone());
            }
            let core = core.clone();
            if let Err(error) = on_disk(move || core.close()).await {
                eprintln!("The mail database was not closed: {}", error.message);
            }
        }
        let store = match self.read(all).await {
            Err(error) if fresh && is_lost(&error) => {
                // First, as it can fail when the keyring is locked by now.
                let made = self.vault.set_lost_aside().await;
                made.map_err(|error| without_store(error, KEY_IS_NEW))?;
                let path = self.path.clone();
                on_disk(move || match DatabaseFile::at(&path) {
                    Ok(DatabaseFile::Missing) => Ok(()),
                    _ => Store::set_aside(&path, now()).map(drop),
                })
                .await?;
                self.read(true).await
            }
            other => other,
        };
        let told = store.as_ref().is_err_and(|error| {
            matches!(error.code.as_str(), "database_corrupt" | "database_unread")
        });
        self.told.store(told, Ordering::SeqCst);
        let store = store?;
        if let Some(core) = &*opened {
            core.store.take_over(store);
            return Ok(core.clone());
        }
        let core = Core::new(store, self.vault.clone(), emit);
        if let Some((here, place)) = &self.agents {
            core.agents_at(*here, place.clone());
        }
        *opened = Some(core.clone());
        Ok(core)
    }

    /// `all` also refuses a file in which damage was found that does not show
    /// at the start.
    async fn read(&self, all: bool) -> Result<Store, AppError> {
        let store = open(&self.path, &self.vault).await?;
        let file = store.clone();
        match on_disk(move || file.check()).await {
            Ok(()) => Ok(store),
            Err(error) if all => {
                let mut error = damaged(error, "Part of the file is damaged.");
                if error.code == "database_corrupt" {
                    error.message += " To open what can still be read, for example to copy your drafts, try again.";
                }
                Err(error)
            }
            Err(_) => {
                // Finding the damage has made this one useless.
                drop(store);
                open(&self.path, &self.vault).await
            }
        }
    }
}

/// Damage makes a file that is open useless, and opening it anew can help.
async fn is_sound(core: &Core) -> bool {
    let store = core.store.clone();
    on_disk(move || read_first(&store).map(|()| !store.damage_noted()))
        .await
        .unwrap_or(false)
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
        .map_err(|error| damaged(error, "Deskpost cannot read the file."))?;
    clear_leftovers(path, found, vault).await;
    let store = match found {
        DatabaseFile::Encrypted(id) => {
            let saved = vault
                .get(database_key(id))
                .await
                .map_err(|error| without_store(error, KEY_IS_THERE))?;
            let key = saved
                .and_then(|digits| FileKey::saved(id, &digits))
                .ok_or_else(key_missing)?;
            on_disk_with(path, key, Store::open)
                .await
                .map_err(unreadable)?
        }
        DatabaseFile::Unencrypted => with_new_key(path, vault, Store::encrypt)
            .await
            .map_err(|error| {
                damaged(
                    error,
                    "Deskpost cannot read the file. It is from an earlier version and not encrypted, so others may be able to read it until you delete it.",
                )
            })?,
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
        if store.path().is_none() {
            return Err(AppError::retryable(
                "database_access",
                "Deskpost could not open its mail database again after giving it a new key. Try again.",
            ));
        }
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
    let refused = |error| without_store(error, KEY_IS_NEW);
    if let Err(error) = vault.get(name.clone()).await {
        return Err(match error.code.as_str() {
            "credential_damaged" => AppError::retryable(
                "database_key_missing",
                "Deskpost saves its passwords and keys in an encrypted file, and your system's keyring no longer gives the secret that opens it. This can happen after a login password was reset.",
            ),
            _ => refused(error),
        });
    }
    let saved = match vault.set(name.clone(), key.secret()).await {
        Ok(()) => vault.get(name).await,
        Err(error) => Err(error),
    };
    match saved {
        Ok(Some(saved)) if saved.0 == key.secret().0 => Ok(key),
        Ok(_) => Err(locked(KEY_IS_NEW)),
        // It could be opened a moment ago.
        Err(error) if error.code == "credential_damaged" => Err(AppError::retryable(
            "database_locked",
            "Your system's keyring gave Deskpost a different secret each time, so your mail could not be opened again later. Nothing was encrypted with it. Restart the computer and try again. If this comes back, your desktop's keyring does not work with snaps. The .deb package of Deskpost does not need this.",
        )),
        Err(error) => Err(refused(error)),
    }
}

/// Removes what a cut-off left beside the database, with its key. The key goes
/// first: without the file nothing would know its name. If the credential store
/// does not answer, both stay for the next start.
async fn clear_leftovers(path: &Path, found: DatabaseFile, vault: &Vault) {
    let new = Store::unfinished(path);
    let Ok(DatabaseFile::Encrypted(id)) = DatabaseFile::at(&new) else {
        return;
    };
    // Somebody's copy of the database, which needs the same key.
    if found == DatabaseFile::Encrypted(id) {
        return;
    }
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

const KEY_IS_THERE: &str =
    "Your mail is encrypted, and its key is protected by your system's credential store";
/// For the first start, and for mail that is not encrypted yet.
const KEY_IS_NEW: &str =
    "Deskpost encrypts your mail with a key that your system's credential store protects";

/// What the credential store reports is about saving a password. Here nothing
/// was saved, and the mail is what cannot be reached.
fn without_store(error: AppError, key: &str) -> AppError {
    match error.code.as_str() {
        "credential_store" => locked(key),
        "credential_damaged" if in_snap() => AppError::retryable(
            "database_key_missing",
            "Your mail is encrypted, and your system's keyring gave a secret that does not open its key. Nothing was changed. Log out and in again, then try again. If that does not help, for example because a login password was reset, nobody can read the file, and we cannot restore it.",
        ),
        "credential_damaged" => key_missing(),
        _ => error,
    }
}

fn locked(key: &str) -> AppError {
    AppError::retryable(
        "database_locked",
        format!(
            "{key}, which could not be reached. Nothing was changed. {}",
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
    damaged(error, "Deskpost has the key but cannot read the file.")
}

/// Other errors have their own advice.
fn damaged(error: AppError, what: &str) -> AppError {
    if error.code != "database_corrupt" {
        return error;
    }
    AppError::retryable(
        "database_corrupt",
        format!(
            "{what} If you have a backup of it, quit Deskpost and put the backup in its place."
        ),
    )
}
