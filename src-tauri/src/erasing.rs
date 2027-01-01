//! Deletes everything Deskpost keeps on this computer: the mail, the secrets,
//! and what would still open an older copy of the mail.
//!
//! The mail goes first, in one step that also notes what is left to do. That is
//! done right after it, and again at the next start if it was cut off or failed.

use std::path::Path;
use std::sync::Arc;

use deskpost_core::model::AppError;
use deskpost_core::{DatabaseFile, FileKey, Store};

use crate::auth::AI_PROVIDERS;
use crate::opening::{on_disk, with_new_key};
use crate::state::{Core, Event};
use crate::sync;
use crate::vault::{Vault, ai_key, database_key, in_snap, mail_key};

/// How the names of keys to a mail database begin, and those of passwords.
const DATABASE: &str = "database:";
const MAIL: &str = "mail:";

impl Core {
    /// Everything Deskpost keeps on this computer, secrets included. The mail
    /// goes even if a secret cannot be deleted, and that is then reported.
    pub async fn erase_all(self: &Arc<Self>) -> Result<(), AppError> {
        let accounts = self.store.accounts()?;
        let mut names: Vec<String> = accounts
            .iter()
            .map(|account| mail_key(&account.id))
            .collect();
        names.extend(AI_PROVIDERS.map(ai_key));
        // What an earlier attempt could not delete.
        names.extend(self.store.secrets_to_delete()?);
        if let Some(path) = self.store.path() {
            names.extend(key_of(&path)?);
            for file in Store::files_set_aside(&path)? {
                // Some of these are here because they are damaged.
                names.extend(key_of(&file).unwrap_or_default());
            }
        }
        for account in &accounts {
            sync::stop(self, &account.id);
        }
        // No agent is in the middle of a call while the mail goes. Afterwards
        // agent access is off, so nothing starts this again.
        // The switch waits meanwhile: turned on between the two steps, it
        // would leave a listener beside a switch that is stored as off.
        let erased = {
            let _one = self.switching();
            self.turn_agents_away();
            let erased = self.store.erase_all(&names);
            // Nothing was erased, so agents may go on too. Not where they are
            // kept out: Deskpost may be closing or installing an update.
            if erased.is_err()
                && let Err(error) = self.open_to_agents()
            {
                self.emit(Event::Notice(error.message));
            }
            erased
        };
        if let Err(error) = erased {
            // Nothing was erased, so the accounts have to go on working.
            for account in &accounts {
                sync::start(self, &account.id);
            }
            return Err(error);
        }
        self.count_erasure();
        self.forget();
        finish(&self.store, &self.vault).await
    }
}

/// Does what an erasure has left to do, if there was one. It can be repeated.
pub async fn finish(store: &Store, vault: &Vault) -> Result<(), AppError> {
    let names = store.secrets_to_delete()?;
    if names.is_empty() {
        return Ok(());
    }
    // The mail is gone by now, so no failure may sound as if it were not.
    let left = follow_up(store, vault, names).await;
    left.unwrap_or_else(Left::secret).report()
}

/// Goes on after a failure where it can. An error means that the rest was not
/// tried.
async fn follow_up(store: &Store, vault: &Vault, mut names: Vec<String>) -> Result<Left, AppError> {
    let mut left = Left::default();
    // Keys to files that still have to be read.
    let mut needed = Vec::new();
    let mut in_use = None;
    let mut files_gone = true;
    if let Some(path) = store.path() {
        in_use = key_of(&path)?;
        if in_use.as_ref().is_some_and(|name| names.contains(name)) {
            // This key still opens older copies of the file, in a backup for example.
            let open = store.clone();
            let changed = with_new_key(&path, vault, move |_, key| open.change_key(key)).await;
            if let Err(error) = changed {
                left = Left::secret(error);
                shrink(store).await;
            }
            in_use = key_of(&path)?;
        }
        for file in Store::files_set_aside(&path)? {
            // Nothing else knows the names of the passwords that were saved with
            // it, so they are noted before it goes.
            let (found, all) = match secrets_of(&file, vault).await {
                Ok(found) => found,
                Err(error) => {
                    match key_of(&file) {
                        Ok(key) => needed.extend(key),
                        // Any of them can be the one.
                        Err(_) => {
                            needed.extend(names.iter().filter(|n| n.starts_with(DATABASE)).cloned())
                        }
                    }
                    left.failed = Some((FILE, error));
                    left.unread = true;
                    files_gone = false;
                    continue;
                }
            };
            store.note_secrets(&found)?;
            names.extend(found);
            left.unread |= !all;
            if let Err(error) = on_disk(move || Store::remove(&file)).await {
                left.failed = Some((FILE, error));
                files_gone = false;
            }
        }
    }
    // What was set aside may hold a key to an older copy of the mail. This comes
    // before the names go, because without one the next start would not try again.
    let mut nothing_aside = files_gone;
    if files_gone && let Err(error) = vault.remove_lost().await {
        left.failed = Some((SECRET, error));
        nothing_aside = false;
    }
    for name in names {
        if in_use.as_ref() == Some(&name) || needed.contains(&name) {
            continue;
        }
        match vault.delete(name.clone()).await {
            // Its name stays as the reminder that there is a file to delete.
            Ok(()) if name.starts_with(DATABASE) && !nothing_aside => {}
            Ok(()) => store.secret_done(&name)?,
            Err(error) => left.failed = Some((SECRET, error)),
        }
    }
    left.in_use = in_use;
    Ok(left)
}

/// The names of the secrets that a file that was set aside belongs with, its
/// key included, and whether these are all.
async fn secrets_of(file: &Path, vault: &Vault) -> Result<(Vec<String>, bool), AppError> {
    let mut names = Vec::new();
    let key = match DatabaseFile::at(file) {
        Ok(DatabaseFile::Encrypted(id)) => {
            names.push(database_key(id));
            let saved = match vault.get(database_key(id)).await {
                Err(error) if error.code != "credential_damaged" => return Err(error),
                saved => saved.ok().flatten(),
            };
            match saved.and_then(|digits| FileKey::saved(id, &digits)) {
                // It is lost, or these bytes are damaged and name another one.
                None => return Ok((names, false)),
                key => key,
            }
        }
        Ok(DatabaseFile::Unencrypted) => None,
        // Only its log is there.
        Ok(DatabaseFile::Missing) => return Ok((names, true)),
        Err(error) if error.code == "database_corrupt" => return Ok((names, false)),
        Err(error) => return Err(error),
    };
    let file = file.to_owned();
    let found = on_disk(move || Store::remains(&file, key.as_ref())).await?;
    names.extend(found.accounts.iter().map(|id| mail_key(id)));
    // Not the AI keys: they have the same name in every mailbox, and one that
    // was noted there may have been entered again since.
    let noted = found.secrets.into_iter();
    names.extend(noted.filter(|name| name.starts_with(DATABASE) || name.starts_with(MAIL)));
    Ok((names, !found.damaged))
}

/// The erased file stays in use, so what is left in its log has to go.
async fn shrink(store: &Store) {
    let store = store.clone();
    if let Err(error) = on_disk(move || store.compact()).await {
        eprintln!(
            "The erased database could not be made smaller: {}",
            error.message
        );
    }
}

const SECRET: &str = "a saved password or key could not be removed";
const FILE: &str = "an older mail file could not be removed";

/// What an erasure left behind.
#[derive(Default)]
struct Left {
    /// What could not be deleted, and why. The next start tries again.
    failed: Option<(&'static str, AppError)>,
    /// A file that was set aside did not say which passwords were saved with
    /// it. The next start may not find out either, and nobody would hear of it.
    unread: bool,
    /// The name of the key that has to stay.
    in_use: Option<String>,
}

impl Left {
    fn secret(error: AppError) -> Self {
        Self {
            failed: Some((SECRET, error)),
            ..Self::default()
        }
    }

    fn report(self) -> Result<(), AppError> {
        let mut text = "Your mail and settings were erased, but ".to_owned();
        if let Some((what, reason)) = &self.failed {
            eprintln!("Erasing is not complete: {}", reason.message);
            text += what;
            text += ". Deskpost tries again each time it starts.";
        }
        if self.unread {
            text += match self.failed {
                Some(_) => " Also, an",
                None => "an",
            };
            text += " older mail file could not be read.";
        }
        if self.unread && in_snap() {
            text += " Passwords that were saved with it, and its key, may be left in Deskpost's own encrypted password file. Uninstalling Deskpost deletes that file.";
        } else if self.unread {
            text += " Passwords that were saved with it, and its key, may be left in your system's credential store. To check, open it and search for app.deskpost.desktop.";
            if let Some(key) = &self.in_use {
                text += &format!(
                    " You can delete every entry except \"{key}\", which Deskpost still needs."
                );
            }
            // Only a developer has them, and one of them can be for real mail.
            if cfg!(debug_assertions) {
                text += " Keep those of other data folders too.";
            }
        }
        if self.failed.is_none() && !self.unread {
            return Ok(());
        }
        Err(AppError::new("erase_incomplete", text))
    }
}

fn key_of(path: &Path) -> Result<Option<String>, AppError> {
    Ok(match DatabaseFile::at(path)? {
        DatabaseFile::Encrypted(id) => Some(database_key(id)),
        DatabaseFile::Missing | DatabaseFile::Unencrypted => None,
    })
}
