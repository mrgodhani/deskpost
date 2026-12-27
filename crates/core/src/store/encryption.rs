//! The encrypted database file: its key, what kind of file is there, and how a
//! new one gets its place.
//!
//! A new file is built beside its place and renamed when it is complete, so
//! that a cut-off never leaves half a database.

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use super::Store;
use crate::error::{Result, damaged, disk_full};
use crate::model::{AppError, Secret};

/// What every unencrypted SQLite file begins with.
const UNENCRYPTED: &[u8; 16] = b"SQLite format 3\0";
/// Files that SQLite keeps next to a database.
const COMPANIONS: [&str; 3] = ["-wal", "-shm", "-journal"];

/// The first 16 bytes of an encrypted file. They are random and not secret, so
/// they can say which key belongs to the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileId([u8; 16]);

impl fmt::Display for FileId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&hex(&self.0))
    }
}

/// The key to one database file.
#[derive(Clone)]
pub struct FileKey {
    id: FileId,
    /// 64 hexadecimal digits.
    digits: Secret,
}

impl fmt::Debug for FileKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FileKey({}, ***)", self.id)
    }
}

impl FileKey {
    /// Both parts have to come from the system's source of randomness.
    pub fn new(id: [u8; 16], key: [u8; 32]) -> Self {
        Self {
            id: FileId(id),
            digits: Secret(hex(&key)),
        }
    }

    /// A key as `secret` gave it, or nothing if the text is not a key.
    pub fn saved(id: FileId, digits: &Secret) -> Option<Self> {
        let valid = digits.0.len() == 64 && digits.0.bytes().all(|b| b.is_ascii_hexdigit());
        valid.then(|| Self {
            id,
            digits: digits.clone(),
        })
    }

    pub fn id(&self) -> FileId {
        self.id
    }

    /// The text to keep in the credential store.
    pub fn secret(&self) -> Secret {
        self.digits.clone()
    }

    /// Hexadecimal digits in this form are the key itself. Anything else would
    /// be a password, from which SQLCipher first has to make a key.
    fn for_sqlcipher(&self) -> String {
        format!("x'{}{}'", self.digits.0, self.id)
    }
}

/// What is at the place of the database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatabaseFile {
    Missing,
    Unencrypted,
    Encrypted(FileId),
}

impl DatabaseFile {
    /// Reads the first bytes only. Whether the rest is sound shows on opening.
    pub fn at(path: &Path) -> Result<Self> {
        let mut start = Vec::with_capacity(16);
        match File::open(path) {
            Ok(file) => file.take(16).read_to_end(&mut start).map_err(file_error)?,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::Missing),
            Err(error) => return Err(file_error(error)),
        };
        if start.is_empty() {
            return Ok(Self::Missing);
        }
        let start: [u8; 16] = start.try_into().map_err(|_| damaged())?;
        Ok(if start == *UNENCRYPTED {
            Self::Unencrypted
        } else {
            Self::Encrypted(FileId(start))
        })
    }
}

impl Store {
    /// Makes a new, empty database with this key, and its folder when needed.
    pub fn create(path: &Path, key: &FileKey) -> Result<Self> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(file_error)?;
        }
        if DatabaseFile::at(path)? != DatabaseFile::Missing {
            return Err(AppError::new(
                "database_exists",
                "There is already a mail database, so no new one was made. Restart Sortwren to open it.",
            ));
        }
        let new = beside(path);
        remove(&new)?;
        make_private(&new)?;
        let connection = Self::prepare(unlock(&new, key)?)?;
        close(connection)?;
        // SQLite would take the log of a file that is gone for this one's.
        remove_companions(path)?;
        put_in_place(&new, path)?;
        Self::open(path, key)
    }

    /// Opens a database that is there. A wrong key and a damaged file cannot be
    /// told apart here, so ask `DatabaseFile` for the key's name first.
    pub fn open(path: &Path, key: &FileKey) -> Result<Self> {
        Ok(Self::with(Self::prepare(unlock(path, key)?)?))
    }
}

/// Where a new file is built.
fn beside(path: &Path) -> PathBuf {
    with_suffix(path, ".new")
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn unlock(path: &Path, key: &FileKey) -> Result<Connection> {
    // Without the flag that makes a file: a missing one is an error here.
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection = Connection::open_with_flags(path, flags)?;
    connection.pragma_update(None, "key", key.for_sqlcipher())?;
    // The key is only tried when something is read.
    connection.query_row("SELECT count(*) FROM sqlite_schema", [], |_| Ok(()))?;
    Ok(connection)
}

/// Writes everything into the file itself, so that no log is left beside it.
fn close(connection: Connection) -> Result<()> {
    connection.close().map_err(|(_, error)| error.into())
}

/// Takes the place of `path` in one step. Before it the old file is there, and
/// after it the new one.
fn put_in_place(new: &Path, path: &Path) -> Result<()> {
    File::options()
        .write(true)
        .open(new)
        .and_then(|file| file.sync_all())
        .and_then(|()| std::fs::rename(new, path))
        .and_then(|()| sync_folder(path))
        .map_err(file_error)
}

/// Without this, a power cut could undo the rename.
#[cfg(unix)]
fn sync_folder(path: &Path) -> std::io::Result<()> {
    match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => File::open(folder)?.sync_all(),
        _ => Ok(()),
    }
}

#[cfg(not(unix))]
fn sync_folder(_: &Path) -> std::io::Result<()> {
    Ok(())
}

/// An empty file that only its owner can read. SQLite gives its own files next
/// to it the same rights. Windows profile folders already limit access.
fn make_private(path: &Path) -> Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path).map(drop).map_err(file_error)
}

/// Removes a database and what SQLite kept beside it.
fn remove(path: &Path) -> Result<()> {
    remove_file(path)?;
    remove_companions(path)
}

fn remove_companions(path: &Path) -> Result<()> {
    COMPANIONS
        .iter()
        .try_for_each(|suffix| remove_file(&with_suffix(path, suffix)))
}

/// Removing what is not there counts as done.
fn remove_file(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(file_error(error)),
        _ => Ok(()),
    }
}

/// Taken by value to fit `map_err`. The path stays out of the message.
fn file_error(error: std::io::Error) -> AppError {
    match error.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => disk_full(),
        _ => super::cannot_open(),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
