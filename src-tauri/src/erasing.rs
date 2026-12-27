//! Deletes everything Sortwren keeps on this computer: the mail, the secrets,
//! and what would still open an older copy of the mail.
//!
//! The mail goes first, in one step that also notes what is left to do. That is
//! done right after it, and again at the next start if it was cut off or failed.

use std::path::Path;
use std::sync::Arc;

use sortwren_core::model::AppError;
use sortwren_core::{DatabaseFile, FileKey, Store};

use crate::auth::AI_PROVIDERS;
use crate::opening::{on_disk, with_new_key};
use crate::state::Core;
use crate::sync;
use crate::vault::{Vault, ai_key, database_key, mail_key};

/// How the names of keys to a mail database begin, and those of passwords.
const DATABASE: &str = "database:";
const MAIL: &str = "mail:";

impl Core {
    /// Everything Sortwren keeps on this computer, secrets included. The mail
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
        if let Err(error) = self.store.erase_all(&names) {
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
    match follow_up(store, vault, names).await {
        Ok(None) => Ok(()),
        Ok(Some(left)) => Err(left.report()),
        Err(error) => Err(Left::Secret(error).report()),
    }
}

/// Goes on after a failure where it can, and returns the last one. An error
/// means that the rest was not tried.
async fn follow_up(
    store: &Store,
    vault: &Vault,
    mut names: Vec<String>,
) -> Result<Option<Left>, AppError> {
    let mut failed = None;
    let mut unknown = false;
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
                failed = Some(Left::Secret(error));
                shrink(store).await;
            }
            in_use = key_of(&path)?;
        }
        for file in Store::files_set_aside(&path)? {
            // Nothing else knows the names of the passwords that were saved with
            // it, so they are noted before it goes.
            let (found, damaged) = match secrets_of(&file, vault).await {
                Ok(found) => found,
                Err(error) => {
                    needed.extend(key_of(&file).unwrap_or_default());
                    failed = Some(Left::File(error));
                    files_gone = false;
                    continue;
                }
            };
            store.note_secrets(&found)?;
            names.extend(found);
            unknown |= damaged;
            if let Err(error) = on_disk(move || Store::remove(&file)).await {
                failed = Some(Left::File(error));
                files_gone = false;
            }
        }
    }
    for name in names {
        if in_use.as_ref() == Some(&name) || needed.contains(&name) {
            continue;
        }
        match vault.delete(name.clone()).await {
            // Its name stays as the reminder that there is a file to delete.
            Ok(()) if name.starts_with(DATABASE) && !files_gone => {}
            Ok(()) => store.secret_done(&name)?,
            Err(error) => failed = Some(Left::Secret(error)),
        }
    }
    // Everything else is tried again. This can only be said once.
    Ok(if unknown { Some(Left::Unknown) } else { failed })
}

/// The names of the secrets that a file that was set aside belongs with, and
/// whether there may be more, because part of it cannot be read.
async fn secrets_of(file: &Path, vault: &Vault) -> Result<(Vec<String>, bool), AppError> {
    let key = match DatabaseFile::at(file) {
        Ok(DatabaseFile::Encrypted(id)) => {
            let saved = match vault.get(database_key(id)).await {
                Err(error) if error.code != "credential_damaged" => return Err(error),
                saved => saved.ok().flatten(),
            };
            match saved.and_then(|digits| FileKey::saved(id, &digits)) {
                // Its passwords were lost in the same way.
                None => return Ok((Vec::new(), false)),
                key => key,
            }
        }
        Ok(DatabaseFile::Unencrypted) => None,
        // Only its log is there.
        Ok(DatabaseFile::Missing) => return Ok((Vec::new(), false)),
        Err(error) if error.code == "database_corrupt" => return Ok((Vec::new(), true)),
        Err(error) => return Err(error),
    };
    let file = file.to_owned();
    let found = on_disk(move || Store::remains(&file, key.as_ref())).await?;
    let mut names: Vec<String> = found.accounts.iter().map(|id| mail_key(id)).collect();
    // Not the AI keys: they have the same name in every mailbox, and one that
    // was noted there may have been entered again since.
    let noted = found.secrets.into_iter();
    names.extend(noted.filter(|name| name.starts_with(DATABASE) || name.starts_with(MAIL)));
    Ok((names, found.damaged))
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

/// What could not be deleted, and why.
enum Left {
    Secret(AppError),
    File(AppError),
    /// Passwords whose names were only in a file that cannot be read.
    Unknown,
}

impl Left {
    fn report(self) -> AppError {
        let (what, reason) = match self {
            Left::Secret(error) => ("a saved password or key could not be removed", error),
            Left::File(error) => ("an older mail file could not be removed", error),
            Left::Unknown => {
                return AppError::new(
                    "erase_incomplete",
                    "Your mail and settings were erased, but an older mail file was too damaged to show which passwords were saved with it. Some may be left in your system's credential store. To remove them, open it, search for app.sortwren.desktop, and delete the entries that contain \"mail:\".",
                );
            }
        };
        eprintln!("Erasing is not complete: {}", reason.message);
        AppError::new(
            "erase_incomplete",
            format!(
                "Your mail and settings were erased, but {what}. Sortwren tries again each time it starts."
            ),
        )
    }
}

fn key_of(path: &Path) -> Result<Option<String>, AppError> {
    Ok(match DatabaseFile::at(path)? {
        DatabaseFile::Encrypted(id) => Some(database_key(id)),
        DatabaseFile::Missing | DatabaseFile::Unencrypted => None,
    })
}
