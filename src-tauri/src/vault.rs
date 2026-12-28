//! Passwords, API keys and the key to the mail database, kept in the operating system's credential
//! store: Keychain, Credential Manager or the Secret Service. A snap has a file of its own instead.

use std::ffi::OsStr;
use std::sync::Arc;

use sortwren_core::FileId;
use sortwren_core::model::{AiProvider, AppError, Secret};

const SERVICE: &str = "app.sortwren.desktop";
/// Windows refuses secrets over 2,560 bytes, so longer ones are split. A piece
/// shorter than this is the last.
const PIECE: usize = 2_400;
const MAX_PIECES: usize = 16;

/// The name under which an account's password is stored.
pub fn mail_key(account_id: &str) -> String {
    format!("mail:{account_id}")
}

pub fn ai_key(provider: AiProvider) -> String {
    let name = match provider {
        AiProvider::Openai => "openai",
        AiProvider::Anthropic => "anthropic",
        AiProvider::Gemini => "gemini",
        AiProvider::Openrouter => "openrouter",
    };
    format!("ai:{name}")
}

/// Every database file has a key of its own. So a throwaway folder cannot take
/// the place of the key to real mail, although both are in the same store.
pub fn database_key(id: FileId) -> String {
    format!("database:{id}")
}

/// One small piece of storage per name.
pub trait Backend: Send + Sync + 'static {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, AppError>;
    fn write(&self, name: &str, value: &[u8]) -> Result<(), AppError>;
    /// Deleting what is not there counts as done.
    fn delete(&self, name: &str) -> Result<(), AppError>;
    /// Makes room for new secrets when all that is there is lost. Only for a
    /// store that is a file of ours, and only when the user starts over.
    fn set_lost_aside(&self) -> Result<(), AppError> {
        Ok(())
    }
    /// Deletes what was set aside, in case it is not lost after all.
    fn remove_lost(&self) -> Result<(), AppError> {
        Ok(())
    }
}

/// Credential stores can block, for example while the user unlocks them, so
/// every call runs on a thread made for that.
#[derive(Clone)]
pub struct Vault(Arc<dyn Backend>);

impl Vault {
    pub fn new(backend: impl Backend) -> Self {
        Self(Arc::new(backend))
    }

    pub async fn get(&self, name: String) -> Result<Option<Secret>, AppError> {
        self.run(move |store| {
            let mut value = Vec::new();
            for index in 0..MAX_PIECES {
                let Some(piece) = store.read(&piece_name(&name, index))? else {
                    if index == 0 {
                        return Ok(None);
                    }
                    break;
                };
                let last = piece.len() < PIECE;
                value.extend(piece);
                if last {
                    break;
                }
            }
            String::from_utf8(value)
                .map(|text| Some(Secret(text)))
                .map_err(|_| {
                    AppError::new(
                        "credential_damaged",
                        "A saved sign-in could not be read. Remove it in Settings and add it again.",
                    )
                })
        })
        .await
    }

    pub async fn set(&self, name: String, secret: Secret) -> Result<(), AppError> {
        self.run(move |store| {
            let pieces: Vec<&[u8]> = secret.0.as_bytes().chunks(PIECE).collect();
            if pieces.is_empty() || pieces.len() > MAX_PIECES {
                return Err(AppError::new(
                    "credential_size",
                    "That password or key is empty or too long to be saved. Check it and try again.",
                ));
            }
            for (index, piece) in pieces.iter().enumerate() {
                store.write(&piece_name(&name, index), piece)?;
            }
            delete_from(store, &name, pieces.len())
        })
        .await
    }

    pub async fn delete(&self, name: String) -> Result<(), AppError> {
        self.run(move |store| delete_from(store, &name, 0)).await
    }

    pub async fn set_lost_aside(&self) -> Result<(), AppError> {
        self.run(|store| store.set_lost_aside()).await
    }

    pub async fn remove_lost(&self) -> Result<(), AppError> {
        self.run(|store| store.remove_lost()).await
    }

    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&dyn Backend) -> Result<T, AppError> + Send + 'static,
    ) -> Result<T, AppError> {
        let store = self.0.clone();
        tauri::async_runtime::spawn_blocking(move || work(store.as_ref()))
            .await
            .unwrap_or_else(|_| Err(unavailable()))
    }
}

fn piece_name(name: &str, index: usize) -> String {
    match index {
        0 => name.to_owned(),
        _ => format!("{name}#{index}"),
    }
}

/// Removes leftover pieces, last one first so an interruption leaves no gap.
fn delete_from(store: &dyn Backend, name: &str, first: usize) -> Result<(), AppError> {
    let mut end = first;
    while end < MAX_PIECES && store.read(&piece_name(name, end))?.is_some() {
        end += 1;
    }
    (first..end)
        .rev()
        .try_for_each(|index| store.delete(&piece_name(name, index)))
}

/// Another snap's name does not count: Sortwren can be started from one.
pub fn in_snap() -> bool {
    cfg!(target_os = "linux") && is_ours(std::env::var_os("SNAP_NAME").as_deref())
}

fn is_ours(snap: Option<&OsStr>) -> bool {
    snap.is_some_and(|name| name == "sortwren")
}

/// What the user can do when the credential store does not answer.
pub fn advice() -> &'static str {
    if in_snap() {
        "Unlock your system's keyring if it asks, then try again. If it does not ask, install GNOME Keyring or KWallet, and xdg-desktop-portal 1.5 or later. Then log out and in again."
    } else if cfg!(target_os = "macos") {
        "Unlock your login keychain and allow Sortwren to use it, then try again."
    } else if cfg!(windows) {
        "Check that Windows Credential Manager works, then try again."
    } else {
        // The library looks for a store once, the first time it is used.
        "Unlock GNOME Keyring or KWallet, then try again. If none of them was running, start one, then quit Sortwren and open it again."
    }
}

pub fn unavailable() -> AppError {
    AppError::retryable(
        "credential_store",
        format!(
            "Sortwren could not reach your system's credential store, so nothing was saved. {}",
            advice()
        ),
    )
}

/// The real credential store.
pub struct Keychain;

impl Keychain {
    fn entry(name: &str) -> Result<keyring_core::Entry, AppError> {
        if keyring::Entry::store_status().is_err() {
            return Err(unavailable());
        }
        // Without this, Windows may copy the secret to a person's other work computers.
        #[cfg(windows)]
        let entry = keyring_core::Entry::new_with_modifiers(
            SERVICE,
            name,
            &std::collections::HashMap::from([("persistence", "local")]),
        );
        #[cfg(not(windows))]
        let entry = keyring_core::Entry::new(SERVICE, name);
        entry.map_err(|_| unavailable())
    }
}

impl Backend for Keychain {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, AppError> {
        match Self::entry(name)?.get_secret() {
            Ok(value) => Ok(Some(value)),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(_) => Err(unavailable()),
        }
    }

    fn write(&self, name: &str, value: &[u8]) -> Result<(), AppError> {
        Self::entry(name)?
            .set_secret(value)
            .map_err(|_| unavailable())
    }

    fn delete(&self, name: &str) -> Result<(), AppError> {
        match Self::entry(name)?.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(_) => Err(unavailable()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_snap_keeps_secrets_in_a_file() {
        assert!(is_ours(Some("sortwren".as_ref())));
        assert!(!is_ours(Some("code".as_ref())));
        assert!(!is_ours(None));
    }
}
