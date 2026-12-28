//! Where a snap keeps its secrets. It gets no access to the system's credential
//! store, because that would open the passwords of all other apps to it. The
//! desktop's Secret portal gives it one secret of its own, and a file here is
//! encrypted with that.
//!
//! Nothing here goes over to the credential store when the portal is missing,
//! and the portal is asked each time. Some desktops have given another secret
//! each time. Asking again shows that before anything depends on it: a new key
//! to the mail is read back before it is used.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use oo7::Secret as Bytes;
use oo7::file::{Error, UnlockedKeyring};
use sortwren_core::model::AppError;

use crate::state::{lock, now};
use crate::vault::{Backend, unavailable};

const LABEL: &str = "Sortwren";
/// How oo7 names a file until all of it is written.
const UNFINISHED: &str = ".tmpkeyring";

type Source = dyn Fn() -> Result<Bytes, AppError> + Send + Sync;

pub struct KeyFile {
    path: PathBuf,
    source: Box<Source>,
    /// One at a time, because every change writes the whole file.
    turn: Mutex<()>,
}

impl KeyFile {
    /// With the secret from the portal.
    pub fn new(path: PathBuf) -> Self {
        Self::with(path, || {
            wait(Bytes::sandboxed()).map_err(|error| failed(&error))
        })
    }

    pub fn with(
        path: PathBuf,
        source: impl Fn() -> Result<Bytes, AppError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            path,
            source: Box::new(source),
            turn: Mutex::default(),
        }
    }

    fn open(&self) -> Result<UnlockedKeyring, AppError> {
        let secret = (self.source)()?;
        if secret.as_bytes().is_empty() {
            return Err(unavailable());
        }
        wait(UnlockedKeyring::load(&self.path, Some(secret))).map_err(|error| failed(&error))
    }

    /// Also a copy that a cut-off write left. It opens with the same secret.
    fn lost_files(&self) -> std::io::Result<Vec<PathBuf>> {
        let (Some(folder), Some(name)) = (self.path.parent(), self.path.file_name()) else {
            return Ok(Vec::new());
        };
        let start = format!("{}.", name.to_string_lossy());
        let mut found = Vec::new();
        for entry in std::fs::read_dir(folder)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(&start) || name.starts_with(UNFINISHED) {
                found.push(entry.path());
            }
        }
        Ok(found)
    }
}

impl Backend for KeyFile {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, AppError> {
        let _turn = lock(&self.turn);
        let found = wait(self.open()?.lookup_item(&attributes(name)));
        Ok(found
            .map_err(|error| failed(&error))?
            .map(|item| item.secret().as_bytes().to_vec()))
    }

    fn write(&self, name: &str, value: &[u8]) -> Result<(), AppError> {
        let _turn = lock(&self.turn);
        let file = self.open()?;
        wait(file.create_item(LABEL, &attributes(name), Bytes::blob(value), true))
            .map(drop)
            .map_err(|error| failed(&error))
    }

    fn delete(&self, name: &str) -> Result<(), AppError> {
        let _turn = lock(&self.turn);
        wait(self.open()?.delete(&attributes(name))).map_err(|error| failed(&error))
    }

    fn set_lost_aside(&self) -> Result<(), AppError> {
        let _turn = lock(&self.turn);
        match self.open() {
            Err(error) if error.code == "credential_damaged" => {
                let mut aside = self.path.clone().into_os_string();
                aside.push(format!(".{}", now()));
                std::fs::rename(&self.path, aside).map_err(|_| unavailable())
            }
            other => other.map(drop),
        }
    }

    fn remove_lost(&self) -> Result<(), AppError> {
        let _turn = lock(&self.turn);
        self.lost_files()
            .and_then(|files| files.iter().try_for_each(std::fs::remove_file))
            .map_err(|_| unavailable())
    }
}

fn attributes(name: &str) -> [(&str, &str); 1] {
    [("name", name)]
}

/// Only what the file or the portal says for certain counts as lost.
fn failed(error: &Error) -> AppError {
    match error {
        Error::Io(_) | Error::Portal(_) | Error::TargetFileChanged(_) | Error::NoParentDir(_) => {
            unavailable()
        }
        _ => AppError::retryable(
            "credential_damaged",
            "Sortwren could not open its saved passwords, because your system's keyring gave a secret that does not fit. Nothing was changed. Log out and in again, then try again.",
        ),
    }
}

/// The vault calls from a thread that may block.
fn wait<T>(work: impl Future<Output = T>) -> T {
    tauri::async_runtime::block_on(work)
}

/// The place beside the mail database.
pub fn beside(database: &Path) -> PathBuf {
    database.with_file_name("passwords.keyring")
}
