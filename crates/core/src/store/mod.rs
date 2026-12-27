//! The local store: one SQLite connection behind a mutex.

mod accounts;
mod actions;
mod categories;
mod content;
mod ingest;
mod placement;
mod queue;
mod reading;
mod settings;
mod threads;
mod undo;
mod writing;

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rusqlite::{Connection, Params, Row, Transaction, TransactionBehavior};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::Result;
use crate::model::{AppError, FolderRole, Millis};

pub use content::UnsubscribeTarget;
pub use ingest::IngestReport;
pub use reading::{Part, Reading};
pub use writing::ReplyContext;

/// Each entry moves the database one version forward. Released entries are
/// never edited; add a new one instead.
const MIGRATIONS: &[&str] = &[
    include_str!("schema.sql"),
    include_str!("002.sql"),
    include_str!("003.sql"),
    include_str!("004.sql"),
    include_str!("005.sql"),
];

/// How long something that cannot be found on the server is kept.
const WEEK: Millis = 7 * 24 * 60 * 60 * 1000;

/// The local mail database. Clones share one connection.
#[derive(Clone)]
pub struct Store {
    connection: Arc<Mutex<Connection>>,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Store")
    }
}

impl Store {
    /// Opens the database, creating it and its folder when needed. On Unix the
    /// file is readable by its owner only.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|_| cannot_open())?;
        }
        let connection = Connection::open(path)?;
        restrict_access(path)?;
        Self::prepare(connection)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    /// Deletes all mail, accounts, settings and logs, and leaves the database
    /// as it was on first open.
    pub fn erase_all(&self) -> Result<()> {
        let mut connection = self.lock();
        connection.execute_batch("PRAGMA foreign_keys = OFF")?;
        let erased = erase(&mut connection);
        connection.execute_batch("PRAGMA foreign_keys = ON")?;
        erased?;
        connection.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok(())
    }

    fn prepare(mut connection: Connection) -> Result<Self> {
        connection.busy_timeout(std::time::Duration::from_secs(5))?;
        connection.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA secure_delete = ON;
             PRAGMA temp_store = MEMORY;
             PRAGMA cache_size = -32000;",
        )?;
        connection.set_prepared_statement_cache_capacity(200);
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        migrate(&tx)?;
        tx.commit()?;
        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
        })
    }

    /// A panic while the lock was held rolled its transaction back, so the
    /// connection is still sound.
    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn read<T>(&self, work: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        work(&self.lock())
    }

    /// Runs `work` in one transaction: all of it is saved, or none of it.
    fn write<T>(&self, work: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
        let mut connection = self.lock();
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let value = work(&tx)?;
        tx.commit()?;
        Ok(value)
    }
}

fn migrate(tx: &Transaction<'_>) -> Result<()> {
    let version: i64 = tx.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let done = usize::try_from(version).unwrap_or(usize::MAX);
    if done > MIGRATIONS.len() {
        return Err(AppError::new(
            "database_newer",
            "This mail database was made by a newer version of Sortwren. Update Sortwren to open it. Nothing has been changed.",
        ));
    }
    for (index, migration) in MIGRATIONS.iter().enumerate().skip(done) {
        tx.execute_batch(migration)?;
        tx.execute_batch(&format!("PRAGMA user_version = {}", index + 1))?;
    }
    Ok(())
}

fn erase(connection: &mut Connection) -> Result<()> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // The search table owns hidden tables, which go with it.
    tx.execute_batch("DROP TRIGGER IF EXISTS messages_unindex; DROP TABLE IF EXISTS message_fts;")?;
    let tables: Vec<String> = collect(
        &tx,
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\'",
        [],
        |row| Ok(row.get(0)?),
    )?;
    for table in tables {
        tx.execute_batch(&format!("DROP TABLE \"{table}\""))?;
    }
    tx.execute_batch("PRAGMA user_version = 0")?;
    migrate(&tx)?;
    tx.commit()?;
    Ok(())
}

fn cannot_open() -> AppError {
    AppError::new(
        "database_access",
        "Sortwren cannot create its mail database. Check that you have permission to use its folder, then restart Sortwren.",
    )
}

#[cfg(unix)]
fn restrict_access(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .map_err(|_| cannot_open())
}

/// Windows profile folders already limit access to the user.
#[cfg(not(unix))]
fn restrict_access(_: &Path) -> Result<()> {
    Ok(())
}

fn collect<T>(
    connection: &Connection,
    sql: &str,
    params: impl Params,
    read: impl Fn(&Row<'_>) -> Result<T>,
) -> Result<Vec<T>> {
    let mut statement = connection.prepare_cached(sql)?;
    let mut rows = statement.query(params)?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        out.push(read(row)?);
    }
    Ok(out)
}

fn first<T>(
    connection: &Connection,
    sql: &str,
    params: impl Params,
    read: impl Fn(&Row<'_>) -> Result<T>,
) -> Result<Option<T>> {
    let mut statement = connection.prepare_cached(sql)?;
    let mut rows = statement.query(params)?;
    rows.next()?.map(read).transpose()
}

fn exists(connection: &Connection, sql: &str, params: impl Params) -> Result<bool> {
    Ok(connection.prepare_cached(sql)?.exists(params)?)
}

fn run(connection: &Connection, sql: &str, params: impl Params) -> Result<usize> {
    Ok(connection.prepare_cached(sql)?.execute(params)?)
}

/// Stores a fieldless enum under its JSON name.
fn enum_text<T: Serialize>(value: &T) -> Result<String> {
    Ok(serde_json::to_string(value)?.trim_matches('"').to_owned())
}

fn enum_from<T: DeserializeOwned>(text: String) -> Result<T> {
    Ok(serde_json::from_value(serde_json::Value::String(text))?)
}

fn to_u32(value: i64) -> u32 {
    u32::try_from(value.max(0)).unwrap_or(u32::MAX)
}

const INBOX: i64 = 1;
const ARCHIVE: i64 = 2;
const SENT: i64 = 4;
const DRAFTS: i64 = 8;
const TRASH: i64 = 16;
const JUNK: i64 = 32;
const OTHER: i64 = 64;
/// The roles whose folders are read from the server.
const SYNCED: i64 = INBOX | ARCHIVE | SENT | TRASH | JUNK;

fn role_bit(role: FolderRole) -> i64 {
    match role {
        FolderRole::Inbox => INBOX,
        FolderRole::Archive => ARCHIVE,
        FolderRole::Sent => SENT,
        FolderRole::Drafts => DRAFTS,
        FolderRole::Trash => TRASH,
        FolderRole::Junk => JUNK,
        FolderRole::Other => OTHER,
    }
}

fn role_from_bit(bit: i64) -> FolderRole {
    match bit {
        INBOX => FolderRole::Inbox,
        ARCHIVE => FolderRole::Archive,
        SENT => FolderRole::Sent,
        DRAFTS => FolderRole::Drafts,
        TRASH => FolderRole::Trash,
        JUNK => FolderRole::Junk,
        _ => FolderRole::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_is_shareable() {
        fn shareable<T: Clone + Send + Sync + 'static>() {}
        shareable::<Store>();
    }

    #[test]
    fn a_newer_database_is_refused_and_left_alone() {
        let folder = tempfile::tempdir().expect("temp folder");
        let path = folder.path().join("nested/mail.db");
        drop(Store::open(&path).expect("creates"));
        let raw = Connection::open(&path).expect("opens");
        raw.execute_batch("PRAGMA user_version = 999")
            .expect("sets");
        drop(raw);
        assert_eq!(
            Store::open(&path).expect_err("refuses").code,
            "database_newer"
        );
    }

    #[test]
    fn a_damaged_file_is_reported_as_damaged() {
        let folder = tempfile::tempdir().expect("temp folder");
        let path = folder.path().join("mail.db");
        std::fs::write(&path, "not a database ".repeat(500)).expect("writes");
        assert_eq!(
            Store::open(&path).expect_err("refuses").code,
            "database_corrupt"
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_file_is_private_to_its_owner() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().expect("temp folder");
        let path = folder.path().join("mail.db");
        let _store = Store::open(&path).expect("creates");
        let mode = std::fs::metadata(&path)
            .expect("exists")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn a_failed_write_saves_nothing() {
        let store = Store::open_in_memory().expect("opens");
        let result: Result<()> = store.write(|tx| {
            run(tx, "INSERT INTO kv VALUES ('a', 'b')", [])?;
            Err(AppError::new("stop", "stop"))
        });
        assert!(result.is_err());
        assert_eq!(store.kv_get("a").expect("reads"), None);
    }

    /// A database from the first version, with an account and what it stored.
    fn first_version() -> Connection {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch(MIGRATIONS[0]).unwrap();
        connection
            .execute_batch(
                "PRAGMA user_version = 1;
                 INSERT INTO accounts (id, provider, email, display_name, username, auth, imap, smtp, signature, ai_auto_sort, created_at)
                   VALUES ('a', 'custom', 'me@x.example', 'Me', 'me', 'password',
                     '{\"host\":\"h\",\"port\":993,\"tls\":\"implicit\"}', '{\"host\":\"h\",\"port\":465,\"tls\":\"implicit\"}', '', 1, 0);
                 INSERT INTO folders (account_id, name, role, uid_validity, last_uid) VALUES ('a', 'INBOX', 1, 7, 40);
                 INSERT INTO ai_log (at, provider, model, task, thread_subject, automatic, payload, ok)
                   VALUES (1, 'openai', 'm', 'summarize', 'Hello', 0, 'text', 1);",
            )
            .unwrap();
        connection
    }

    #[test]
    fn an_upgrade_keeps_how_far_folders_were_read() {
        let connection = first_version();
        connection
            .execute_batch(
                "INSERT INTO folders (account_id, name, role, uid_validity, last_uid)
                   VALUES ('a', 'Sent', 4, 7, 0);
                 INSERT INTO kv VALUES ('first_uid:a:INBOX', '12'), ('days:a:INBOX', '90'),
                   ('progress:a:INBOX', ''), ('days:a:Sent', '90'), ('days:gone:INBOX', '90'),
                   ('oauth_client:google', 'id');",
            )
            .unwrap();
        let store = Store::prepare(connection).unwrap();
        let open = |name, role| store.open_folder("a", name, role, 7, 90).unwrap();
        let inbox = open("INBOX", FolderRole::Inbox);
        assert_eq!((inbox.new_after, inbox.days_after), (Some(40), None));
        assert_eq!(store.followed_from(&inbox).unwrap(), Some(12));
        let sent = open("Sent", FolderRole::Sent);
        assert_eq!((sent.new_after, sent.days_after), (None, Some(0)));
        let left = store
            .read(|c| {
                collect(c, "SELECT key FROM kv", [], |row| {
                    Ok(row.get::<_, String>(0)?)
                })
            })
            .unwrap();
        assert_eq!(left, ["oauth_client:google"]);
    }

    #[test]
    fn upgrades_a_database_from_the_first_version() {
        let store = Store::prepare(first_version()).unwrap();
        let account = store.account("a").unwrap();
        assert!(!account.ai_auto_sort, "asked again, for one provider");
        assert_eq!(account.ai_auto_sort_provider, None);
        assert_eq!(store.folder_states("a").unwrap()[0].last_uid, 40);
        assert_eq!(store.ai_log(None, 10).unwrap().len(), 1);
        let listed = [("INBOX", FolderRole::Inbox)];
        assert!(!store.retain_folders("a", &listed, 1).unwrap());
        let query = crate::model::ThreadQuery {
            view: crate::model::View::Inbox,
            account_id: None,
            category_id: None,
            search: None,
            unread_only: false,
            cursor: None,
            limit: 10,
        };
        assert!(store.threads(&query, 1).unwrap().items.is_empty());
        store.remove_account("a").unwrap();
        assert!(store.ai_log(None, 10).unwrap().is_empty());
    }
}
