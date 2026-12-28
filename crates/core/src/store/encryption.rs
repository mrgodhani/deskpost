//! The encrypted database file: its key, what kind of file is there, and how a
//! new one gets its place.
//!
//! A new file is built beside its place and renamed when it is complete, so
//! that a cut-off never leaves half a database.

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::config::DbConfig;
use rusqlite::ffi::SQLITE_IOERR_READ;
use rusqlite::{Connection, OpenFlags};

use super::{Database, Store};
use crate::error::{Result, damaged, disk_full, unread};
use crate::model::{AccountId, AppError, Millis, Secret};

/// What every unencrypted SQLite file begins with.
const UNENCRYPTED: &[u8; 16] = b"SQLite format 3\0";
/// Files that SQLite keeps next to a database.
const COMPANIONS: [&str; 3] = ["-wal", "-shm", "-journal"];
/// The end of the name of an empty file that says that the one beside it is
/// damaged. It cannot be noted in the database: nothing can be written there.
const DAMAGED: &str = ".damaged";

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
            Ok(file) => {
                let read = file.take(16).read_to_end(&mut start);
                read.map_err(|error| if is_lost(&error) { damaged() } else { unread() })?
            }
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
        let new = Store::unfinished(path);
        Store::remove(&new)?;
        make_private(&new)?;
        let connection = Self::prepare(unlock(&new, key)?)?;
        close(connection)?;
        put_in_place(&new, path)?;
        Self::open(path, key)
    }

    /// Encrypts a database that is not, and opens it. If this is cut off or
    /// fails, the original is still there and complete, so it can be repeated.
    pub fn encrypt(path: &Path, key: &FileKey) -> Result<Self> {
        judge(path, convert(path, key, &|_| {}))?;
        Self::open(path, key)
    }

    /// Opens a database that is there. A wrong key and a damaged file cannot be
    /// told apart here, so ask `DatabaseFile` for the key's name first.
    pub fn open(path: &Path, key: &FileKey) -> Result<Self> {
        let opened = unlock(path, key).and_then(Self::prepare);
        Ok(Self::with(judge(path, opened)?, Some(key.clone())))
    }

    /// Closes the file for everyone who shares this store. Its log goes into it,
    /// so that one file is left. Nothing can be read or saved afterwards.
    pub fn close(&self) -> Result<()> {
        let open = std::mem::replace(&mut *self.lock(), Database::nothing()?);
        close(open.connection)
    }

    /// Everyone who shares this store goes on with what `other` has open.
    pub fn take_over(&self, other: Self) {
        std::mem::swap(&mut *self.lock(), &mut *other.lock());
    }
}

impl Store {
    /// Whether something in this file could not be read, now or earlier.
    pub fn damage_noted(&self) -> bool {
        self.path().is_some_and(|path| damage_noted(&path))
    }

    /// If damage was noted, reads the whole file to see if it is still there.
    /// That can take seconds. The note goes when there is none.
    pub fn check(&self) -> Result<()> {
        let database = self.lock();
        let Some(path) = file_of(&database.connection) else {
            return Ok(());
        };
        if !damage_noted(&path) {
            return Ok(());
        }
        database.noting(sound(&database.connection, "PRAGMA integrity_check(1)"))?;
        remove_file(&with_suffix(&path, DAMAGED))
    }
}

pub(super) fn damage_noted(path: &Path) -> bool {
    with_suffix(path, DAMAGED).exists()
}

/// If this fails, the user still sees the error that led to it.
pub(super) fn note_damage(path: &Path) {
    let _ = make_private(&with_suffix(path, DAMAGED));
}

impl Store {
    /// Where a new file is built, before it takes the place of `path`.
    pub fn unfinished(path: &Path) -> PathBuf {
        with_suffix(path, ".new")
    }

    /// Removes a database that is not open, and what SQLite kept beside it.
    pub fn remove(path: &Path) -> Result<()> {
        remove_file(path)?;
        remove_companions(path)
    }
}

impl Store {
    /// Gives a database that cannot be opened a name with the date and time, so
    /// that a new one can take its place. Nothing is deleted from it.
    pub fn set_aside(path: &Path, now: Millis) -> Result<PathBuf> {
        let time: String = super::in_memory()?.query_row(
            "SELECT strftime('%Y-%m-%d-%H%M%S', ?1 / 1000, 'unixepoch', 'localtime')",
            [now],
            |row| row.get(0),
        )?;
        let mut aside = with_suffix(path, &format!(".{time}"));
        let mut count = 1;
        while taken(&aside)? {
            count += 1;
            aside = with_suffix(path, &format!(".{time}-{count}"));
        }
        // The log goes first. Left alone, it would be deleted with the next
        // file that is made, and the newest mail is in it.
        let logs =
            ["-wal", "-journal"].map(|end| (with_suffix(path, end), with_suffix(&aside, end)));
        let moved = logs
            .iter()
            .try_for_each(|(from, to)| rename(from, to))
            .and_then(|()| std::fs::rename(path, &aside).map_err(file_error));
        if let Err(error) = moved {
            for (from, to) in &logs {
                rename(to, from)?;
            }
            return Err(error);
        }
        remove_companions(path)?;
        sync_folder(path).map_err(file_error)?;
        Ok(aside)
    }
}

fn taken(aside: &Path) -> Result<bool> {
    for file in [
        aside.to_owned(),
        with_suffix(aside, "-wal"),
        with_suffix(aside, "-journal"),
    ] {
        if file.try_exists().map_err(file_error)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Renaming what is not there counts as done.
fn rename(from: &Path, to: &Path) -> Result<()> {
    match std::fs::rename(from, to) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(file_error(error)),
        _ => Ok(()),
    }
}

impl Store {
    /// The file that is open, or nothing for a database in memory.
    pub fn path(&self) -> Option<PathBuf> {
        file_of(&self.lock().connection)
    }

    /// Moves everything into a new file with this key, which then takes the
    /// place of the one that is open. The old key opens nothing here after it.
    pub fn change_key(&self, key: &FileKey) -> Result<()> {
        self.move_to(key, &|_| {})
    }

    fn move_to(&self, key: &FileKey, reached: &dyn Fn(Step)) -> Result<()> {
        // Held until the new file is open, so nobody notices the change.
        let mut database = self.lock();
        let (Some(path), Some(old)) = (file_of(&database.connection), database.key.clone()) else {
            return Err(super::cannot_open());
        };
        let new = Store::unfinished(&path);
        Store::remove(&new)?;
        let connection = &database.connection;
        let copied = copy_to(connection, &new, key, reached).and_then(|()| close_log(connection));
        if let Err(error) = copied {
            Store::remove(&new)?;
            return database.noting(Err(error));
        }
        // Windows does not replace a file that is open.
        let open = std::mem::replace(&mut *database, Database::nothing()?);
        if let Err((connection, error)) = open.connection.close() {
            *database = Database {
                connection,
                key: open.key,
            };
            Store::remove(&new)?;
            return Err(error.into());
        }
        reached(Step::LogClosed);
        let placed = put_in_place(&new, &path);
        if placed.is_err() {
            // The next attempt removes it too, so the first error is the one to report.
            let _ = Store::remove(&new);
        } else {
            reached(Step::InPlace);
        }
        // Whichever file is there now. If it cannot be opened, nothing is open,
        // and `path` says so.
        let used = match DatabaseFile::at(&path)? {
            DatabaseFile::Encrypted(id) if id == key.id() => key.clone(),
            _ => old,
        };
        let connection = Self::prepare(unlock(&path, &used)?)?;
        *database = Database {
            connection,
            key: Some(used),
        };
        placed
    }

    /// The files that `set_aside` made beside this database.
    pub fn files_set_aside(path: &Path) -> Result<Vec<PathBuf>> {
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            return Ok(Vec::new());
        };
        let start = format!("{}.", name.to_string_lossy());
        let mut found = Vec::new();
        for entry in std::fs::read_dir(folder).map_err(file_error)? {
            let name = entry.map_err(file_error)?.file_name();
            let Some(name) = name.to_str() else { continue };
            let end = COMPANIONS.iter().find(|end| name.ends_with(*end));
            // Also a log whose database is gone.
            let file = name.strip_suffix(end.unwrap_or(&"")).unwrap_or(name);
            if file.strip_prefix(&start).is_some_and(is_time) {
                found.push(folder.join(file));
            }
        }
        found.sort();
        found.dedup();
        Ok(found)
    }
}

/// What a database that is not in use knows about saved secrets.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Remains {
    pub accounts: Vec<AccountId>,
    /// The names that an erasure of it had noted and not deleted.
    pub secrets: Vec<String>,
    /// Part of this could not be read, so there may be more.
    pub damaged: bool,
}

impl Store {
    /// Reads this from a file that was set aside. One that is not encrypted has
    /// no key.
    pub fn remains(path: &Path, key: Option<&FileKey>) -> Result<Remains> {
        let mut found = Remains::default();
        let read = connect(path).and_then(|connection| {
            if let Some(key) = key {
                connection.pragma_update(None, "key", key.for_sqlcipher())?;
            }
            // Then SQLite needs no index of the log beside the file.
            connection.execute_batch("PRAGMA locking_mode = EXCLUSIVE")?;
            // From any version, so only what has always been there.
            found.accounts = super::collect(&connection, "SELECT id FROM accounts", [], |row| {
                Ok(row.get(0)?)
            })?;
            found.secrets = super::settings::noted_secrets(&connection)?;
            Ok(())
        });
        match judge(path, read) {
            Err(error) if error.code == "database_corrupt" => found.damaged = true,
            other => other?,
        }
        Ok(found)
    }
}

/// Whether this is what `set_aside` adds to a name. A copy that the user made
/// and named is not.
fn is_time(text: &str) -> bool {
    let like = |text: &str, pattern: &str| {
        text.len() == pattern.len()
            && text
                .bytes()
                .zip(pattern.bytes())
                .all(|(byte, pattern)| match pattern {
                    b'0' => byte.is_ascii_digit(),
                    _ => byte == pattern,
                })
    };
    let Some((time, count)) = text.split_at_checked(17) else {
        return false;
    };
    let count = count.is_empty()
        || count
            .strip_prefix('-')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|byte| byte.is_ascii_digit()));
    like(time, "0000-00-00-000000") && count
}

pub(super) fn file_of(connection: &Connection) -> Option<PathBuf> {
    connection
        .path()
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
}

/// How far a new file is, for the tests that cut it off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    Started,
    Copied,
    Checked,
    /// The original is one file, without a log beside it.
    LogClosed,
    InPlace,
}

fn convert(path: &Path, key: &FileKey, reached: &dyn Fn(Step)) -> Result<()> {
    let new = Store::unfinished(path);
    Store::remove(&new)?;
    let done = encrypted_copy(path, &new, key, reached).and_then(|()| {
        // Replaces the unencrypted file, which is deleted by that.
        put_in_place(&new, path)?;
        reached(Step::InPlace);
        Ok(())
    });
    if done.is_err() {
        // The next attempt removes it too, so the first error is the one to report.
        let _ = Store::remove(&new);
    }
    done
}

/// Copies everything, checks the copy, and only then touches the original.
fn encrypted_copy(path: &Path, new: &Path, key: &FileKey, reached: &dyn Fn(Step)) -> Result<()> {
    let original = connect(path)?;
    original.busy_timeout(Duration::from_secs(1))?;
    // Alone with the file, so nothing is added to it while it is copied.
    original.execute_batch("PRAGMA locking_mode = EXCLUSIVE; PRAGMA temp_store = MEMORY;")?;
    // If this fails, closing leaves the original and its log as they are.
    original.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
    copy_to(&original, new, key, reached).map_err(|error| match error.code.as_str() {
        "disk_full" => no_room(path),
        _ => error,
    })?;
    original.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, false)?;
    close_log(&original)?;
    close(original)?;
    reached(Step::LogClosed);
    Ok(())
}

/// Makes a complete and checked copy at `new`, encrypted with `key`.
fn copy_to(original: &Connection, new: &Path, key: &FileKey, reached: &dyn Fn(Step)) -> Result<()> {
    let version = super::known_version(original)?;
    make_private(new)?;
    attach(original, new, key)?;
    let copied = fill_copy(original, version, reached);
    let detached = original.execute_batch(&format!("DETACH DATABASE {COPY}"));
    copied?;
    detached?;
    reached(Step::Copied);

    let copy = unlock(new, key)?;
    let sound = !copy.prepare("PRAGMA cipher_integrity_check")?.exists([])?;
    close(copy)?;
    if !sound {
        return Err(incomplete());
    }
    reached(Step::Checked);
    Ok(())
}

fn fill_copy(original: &Connection, version: usize, reached: &dyn Fn(Step)) -> Result<()> {
    reached(Step::Started);
    copy(original)?;
    original.execute_batch(&format!("PRAGMA {COPY}.user_version = {version}"))?;
    if contents(original, "main")? == contents(original, COPY)? {
        Ok(())
    } else {
        Err(or_original(original, incomplete()))
    }
}

/// Moves what is in the log into the file. The log would otherwise stay
/// behind, and be taken for that of the file that comes next.
fn close_log(connection: &Connection) -> Result<()> {
    let mode: String =
        connection.query_row("PRAGMA journal_mode = DELETE", [], |row| row.get(0))?;
    if mode == "delete" {
        Ok(())
    } else {
        Err(incomplete())
    }
}

/// The name of the encrypted copy while both are open.
const COPY: &str = "encrypted";

fn attach(original: &Connection, new: &Path, key: &FileKey) -> Result<()> {
    let new = new.to_str().ok_or_else(super::cannot_open)?;
    original.execute(
        &format!("ATTACH DATABASE ?1 AS {COPY} KEY ?2"),
        [new, &key.for_sqlcipher()],
    )?;
    Ok(())
}

/// SQLCipher reports every failure in here with one general code, so only the
/// text tells them apart. It is not passed on.
fn copy(original: &Connection) -> Result<()> {
    let copied = original.query_row(
        &format!("SELECT sqlcipher_export('{COPY}')"),
        [],
        |_| Ok(()),
    );
    copied.map_err(|error| {
        let text = error.to_string();
        if text.contains("disk is full") {
            disk_full()
        } else if text.contains("malformed") || text.contains("not a database") {
            damaged()
        } else {
            or_original(original, error.into())
        }
    })
}

/// Either file can be the reason why copying failed. The original is worse, and
/// says so when it is read again.
fn or_original(original: &Connection, error: AppError) -> AppError {
    match sound(original, "PRAGMA main.quick_check(1)") {
        Err(found) if ["database_corrupt", "database_unread"].contains(&found.code.as_str()) => {
            found
        }
        _ => error,
    }
}

/// Runs one of SQLite's own checks.
fn sound(connection: &Connection, check: &str) -> Result<()> {
    let answer: String = connection.query_row(check, [], |row| row.get(0))?;
    verdict(&answer)
}

/// The answer is "ok" when nothing was found. A check does not fail when it
/// cannot read a page, and answers "unable to get the page. error code=266".
fn verdict(answer: &str) -> Result<()> {
    if answer == "ok" {
        return Ok(());
    }
    let code = answer
        .split_once("error code=")
        .and_then(|(_, rest)| rest.split(|c: char| !c.is_ascii_digit()).next())
        .and_then(|digits| digits.parse().ok());
    Err(match code {
        Some(SQLITE_IOERR_READ) => unread(),
        _ => damaged(),
    })
}

/// Everything that is defined, and how many rows each table has.
fn contents(connection: &Connection, schema: &str) -> Result<Vec<(String, String, i64)>> {
    let mut found = super::collect(
        connection,
        &format!(
            "SELECT name, coalesce(sql, ''), type = 'table' AND rootpage > 0
             FROM {schema}.sqlite_schema ORDER BY type, name"
        ),
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    for (name, _, rows) in found.iter_mut().filter(|(_, _, table)| *table == 1) {
        let count = format!("SELECT count(*) FROM {schema}.\"{name}\"");
        *rows = connection.query_row(&count, [], |row| row.get(0))?;
    }
    Ok(found)
}

fn incomplete() -> AppError {
    AppError::retryable(
        "database_copy",
        "The encrypted copy of your mail database was not complete, so the original was kept. Try again.",
    )
}

fn no_room(path: &Path) -> AppError {
    let size = |path: &Path| std::fs::metadata(path).map_or(0, |file| file.len());
    let megabytes = (size(path) + size(&with_suffix(path, "-wal"))) / 1_000_000 + 1;
    AppError::retryable(
        "disk_full",
        format!(
            "Sortwren encrypts your mail database now, and needs about {megabytes} MB of free disk space for it. Nothing was changed. Free some space and try again."
        ),
    )
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// Unlike `Connection::open`, this does not make a file that is missing.
fn connect(path: &Path) -> Result<Connection> {
    super::get_ready();
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    Ok(Connection::open_with_flags(path, flags)?)
}

fn unlock(path: &Path, key: &FileKey) -> Result<Connection> {
    let connection = connect(path)?;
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
/// after it the new one. The old one has to be closed.
fn put_in_place(new: &Path, path: &Path) -> Result<()> {
    // SQLite would take a log that is still there for that of the new file, and
    // ruin it. When closing a file, it does not say that a log had to stay.
    remove_companions(path)?;
    File::options()
        .write(true)
        .open(new)
        .and_then(|file| file.sync_all())
        .and_then(|()| std::fs::rename(new, path))
        .and_then(|()| sync_folder(path))
        .map_err(file_error)?;
    // It was about the old file. If it stays, the next start finds no damage.
    let _ = remove_file(&with_suffix(path, DAMAGED));
    Ok(())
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
/// Windows has one SQLite code for a bad sector and for a drive that does not
/// answer just now. Reading the file again tells which it is. Elsewhere SQLite
/// tells them apart itself.
pub(super) fn judge<T>(path: &Path, result: Result<T>) -> Result<T> {
    match result {
        Err(error) if cfg!(windows) && error.code == "database_unread" => {
            let read = File::open(path)
                .and_then(|mut file| std::io::copy(&mut file, &mut std::io::sink()));
            Err(match read {
                Err(reason) if is_lost(&reason) => damaged(),
                _ => error,
            })
        }
        other => other,
    }
}

/// Whether the disk says that what was written there is gone. Any other reason
/// can pass.
fn is_lost(error: &std::io::Error) -> bool {
    let reasons: &[i32] = if cfg!(windows) {
        // Data error, sector not found, device error, file corrupt, disk corrupt.
        &[23, 27, 1117, 1392, 1393]
    } else {
        // EIO and ENXIO, as in SQLite.
        &[5, 6]
    };
    error
        .raw_os_error()
        .is_some_and(|reason| reasons.contains(&reason))
}

fn file_error(error: std::io::Error) -> AppError {
    match error.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => disk_full(),
        _ => super::cannot_open(),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests;
