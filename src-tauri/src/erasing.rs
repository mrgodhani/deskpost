//! Deletes everything Sortwren keeps on this computer: the mail, the secrets,
//! and what would still open an older copy of the mail.
//!
//! The mail goes first, in one step that also notes what is left to do. That is
//! done right after it, and again at the next start if it was cut off or failed.

use std::path::Path;
use std::sync::Arc;

use sortwren_core::model::AppError;
use sortwren_core::{DatabaseFile, Store};

use crate::auth::AI_PROVIDERS;
use crate::opening::{on_disk, with_new_key};
use crate::state::Core;
use crate::sync;
use crate::vault::{Vault, ai_key, database_key, mail_key};

/// How the names of keys to a mail database begin.
const DATABASE: &str = "database:";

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
    names: Vec<String>,
) -> Result<Option<Left>, AppError> {
    let mut failed = None;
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
        if let Err(error) = on_disk(move || remove_set_aside(&path)).await {
            failed = Some(Left::File(error));
            files_gone = false;
        }
    }
    for name in names {
        if in_use.as_ref() == Some(&name) {
            continue;
        }
        match vault.delete(name.clone()).await {
            // Its name stays as the reminder that there is a file to delete.
            Ok(()) if name.starts_with(DATABASE) && !files_gone => {}
            Ok(()) => store.secret_done(&name)?,
            Err(error) => failed = Some(Left::Secret(error)),
        }
    }
    Ok(failed)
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
}

impl Left {
    fn report(self) -> AppError {
        let (what, reason) = match self {
            Left::Secret(error) => ("a saved password or key could not be removed", error),
            Left::File(error) => ("an older mail file could not be removed", error),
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

/// Tries each of them, and reports the last failure.
fn remove_set_aside(path: &Path) -> Result<(), AppError> {
    let mut result = Ok(());
    for file in Store::files_set_aside(path)? {
        result = Store::remove(&file).and(result);
    }
    result
}
