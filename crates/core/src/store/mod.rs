//! The local store: one SQLite connection behind a mutex.

mod accounts;
mod actions;
mod agents;
mod categories;
mod content;
mod encryption;
mod ingest;
mod moves;
mod placement;
mod queue;
mod reading;
mod removal;
mod settings;
mod threads;
mod undo;
mod wipe;
mod writing;

/// The made-up accounts and mail of the tests outside, for the tests in here.
#[cfg(test)]
#[path = "../../tests/common/mod.rs"]
mod common;

use std::sync::{Arc, Mutex, MutexGuard, Once, PoisonError};

use rusqlite::{Connection, Params, Row, Transaction, TransactionBehavior};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::{Result, damaged};
use crate::model::{AppError, FolderRole, Millis};

pub use agents::{AGENT_LIMITS, AgentLimits, LookedAt, SNIPPET_FROM};
pub use content::UnsubscribeTarget;
pub use encryption::{DatabaseFile, FileId, FileKey, Remains};
pub use ingest::IngestReport;
pub use reading::{FOLDER_CHANGED, FOLDER_CHANGED_TEXT, Part, Reading};
pub use writing::ReplyContext;

/// Each entry moves the database one version forward. Released entries are
/// never edited; add a new one instead.
const MIGRATIONS: &[&str] = &[
    include_str!("schema.sql"),
    include_str!("002.sql"),
    include_str!("003.sql"),
    include_str!("004.sql"),
    include_str!("005.sql"),
    include_str!("006.sql"),
    include_str!("007.sql"),
    include_str!("008.sql"),
    include_str!("009.sql"),
    include_str!("010.sql"),
    include_str!("011.sql"),
    include_str!("012.sql"),
    include_str!("013.sql"),
    include_str!("014.sql"),
];

/// How long something that cannot be found on the server is kept.
const WEEK: Millis = 7 * 24 * 60 * 60 * 1000;

/// The local mail database. Clones share one connection.
#[derive(Clone)]
pub struct Store {
    database: Arc<Mutex<Database>>,
}

struct Database {
    connection: Connection,
    /// Opens the file again when another one could not take its place. There is
    /// none for a database in memory.
    key: Option<FileKey>,
}

impl Database {
    /// Stands in for a file that is closed. Everything asked of it fails.
    fn nothing() -> Result<Self> {
        Ok(Self {
            connection: in_memory()?,
            key: None,
        })
    }

    /// Damage can be in a part of the file that no start reads. It is noted, so
    /// that the next one looks at all of it.
    fn noting<T>(&self, result: Result<T>) -> Result<T> {
        if result.is_ok() {
            return result;
        }
        let Some(path) = encryption::file_of(&self.connection) else {
            return result;
        };
        encryption::judge(&path, result).map_err(|error| match error.code.as_str() {
            "database_corrupt" => {
                encryption::note_damage(&path);
                error
            }
            // SQLCipher then refuses everything, and gives other reasons for it.
            "database" | "database_access" if encryption::damage_noted(&path) => damaged(),
            _ => error,
        })
    }
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Store")
    }
}

impl Store {
    /// A database as versions before encryption made it, for tests.
    #[cfg(any(test, feature = "testing"))]
    pub fn open_unencrypted(path: &std::path::Path) -> Result<Self> {
        get_ready();
        Ok(Self::with(Self::prepare(Connection::open(path)?)?, None))
    }

    /// Makes the next start repeat upgrades that were done already, which
    /// fails, for tests.
    #[cfg(any(test, feature = "testing"))]
    pub fn pretend_version(&self, version: usize) -> Result<()> {
        self.lock()
            .connection
            .execute_batch(&format!("PRAGMA user_version = {version}"))?;
        Ok(())
    }

    /// As if the disk were full, for tests.
    #[cfg(any(test, feature = "testing"))]
    pub fn refuse_writes(&self) -> Result<()> {
        self.lock()
            .connection
            .execute_batch("PRAGMA query_only = ON")?;
        Ok(())
    }

    /// Never touches the disk, so it is not encrypted.
    pub fn open_in_memory() -> Result<Self> {
        Ok(Self::with(Self::prepare(in_memory()?)?, None))
    }

    /// Deletes all mail, accounts, settings and logs, and leaves the database
    /// as it was on first open. Notes the names of the secrets that have to go
    /// too, in the same step: afterwards nothing else here knows them.
    pub fn erase_all(&self, secrets: &[String]) -> Result<()> {
        let mut database = self.lock();
        let connection = &mut database.connection;
        connection.execute_batch("PRAGMA foreign_keys = OFF")?;
        let erased = erase(connection, secrets);
        let restored = connection.execute_batch("PRAGMA foreign_keys = ON");
        database.noting(erased.and_then(|()| Ok(restored?)))
    }

    /// Makes the file as small as its content, and empties the log.
    pub fn compact(&self) -> Result<()> {
        self.lock()
            .connection
            .execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok(())
    }

    fn with(connection: Connection, key: Option<FileKey>) -> Self {
        Self {
            database: Arc::new(Mutex::new(Database { connection, key })),
        }
    }

    fn prepare(mut connection: Connection) -> Result<Connection> {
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
        Ok(connection)
    }

    /// A panic while the lock was held rolled its transaction back, so the
    /// connection is still sound.
    fn lock(&self) -> MutexGuard<'_, Database> {
        self.database.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn read<T>(&self, work: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let database = self.lock();
        database.noting(work(&database.connection))
    }

    /// Runs `work` in one transaction: all of it is saved, or none of it.
    fn write<T>(&self, work: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
        let mut database = self.lock();
        let written = in_one_step(&mut database.connection, work);
        database.noting(written)
    }
}

fn in_one_step<T>(
    connection: &mut Connection,
    work: impl FnOnce(&Transaction<'_>) -> Result<T>,
) -> Result<T> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let value = work(&tx)?;
    tx.commit()?;
    Ok(value)
}

/// To be called before a connection is opened. SQLite lets other threads in
/// while the first one is still setting up the encryption, and their keys are
/// then refused.
fn get_ready() {
    static FIRST: Once = Once::new();
    // If this fails, the caller's own connection fails too, and says why.
    FIRST.call_once(|| drop(Connection::open_in_memory()));
}

fn in_memory() -> Result<Connection> {
    get_ready();
    Ok(Connection::open_in_memory()?)
}

/// How many migrations a database has had. One from a newer version of the app
/// is refused.
fn known_version(connection: &Connection) -> Result<usize> {
    let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let done = usize::try_from(version).unwrap_or(usize::MAX);
    if done > MIGRATIONS.len() {
        return Err(AppError::new(
            "database_newer",
            "This mail database was made by a newer version of Sortwren. Update Sortwren to open it. Nothing has been changed.",
        ));
    }
    Ok(done)
}

fn migrate(tx: &Transaction<'_>) -> Result<()> {
    let done = known_version(tx)?;
    for (index, migration) in MIGRATIONS.iter().enumerate().skip(done) {
        tx.execute_batch(migration)?;
        tx.execute_batch(&format!("PRAGMA user_version = {}", index + 1))?;
    }
    Ok(())
}

fn erase(connection: &mut Connection, secrets: &[String]) -> Result<()> {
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
    for name in secrets {
        settings::note_secret(&tx, name)?;
    }
    tx.commit()?;
    Ok(())
}

fn cannot_open() -> AppError {
    AppError::new(
        "database_access",
        "Sortwren cannot create its mail database. Check that you have permission to use its folder, then restart Sortwren.",
    )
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
    use crate::model::{AiProvider, MailProvider, Settings};

    fn prepared(connection: Connection) -> Result<Store> {
        Store::prepare(connection).map(|connection| Store::with(connection, None))
    }

    #[test]
    fn store_is_shareable() {
        fn shareable<T: Clone + Send + Sync + 'static>() {}
        shareable::<Store>();
    }

    #[test]
    fn a_newer_database_is_refused_and_left_alone() {
        let folder = tempfile::tempdir().expect("temp folder");
        let path = folder.path().join("mail.db");
        let key = FileKey::new([1; 16], [2; 32]);
        let store = Store::create(&path, &key).expect("creates");
        store.pretend_version(999).expect("sets");
        drop(store);
        let before = std::fs::read(&path).expect("reads");
        assert_eq!(
            Store::open(&path, &key).expect_err("refuses").code,
            "database_newer"
        );
        assert!(before == std::fs::read(&path).expect("reads"));
    }

    #[test]
    fn a_damaged_file_is_reported_as_damaged() {
        let folder = tempfile::tempdir().expect("temp folder");
        let path = folder.path().join("mail.db");
        std::fs::write(&path, "not a database ".repeat(500)).expect("writes");
        let key = FileKey::new([1; 16], [2; 32]);
        let error = Store::open(&path, &key).expect_err("refuses");
        assert_eq!(error.code, "database_corrupt");
        // Nobody has to look for the file. The next start says what can be done.
        assert!(error.message.contains("Restart Sortwren"));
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
    pub(super) fn first_version() -> Connection {
        let connection = in_memory().unwrap();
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
        let store = prepared(connection).unwrap();
        let open = |name, role| store.open_folder("a", name, role, 7, 90).unwrap();
        let inbox = open("INBOX", FolderRole::Inbox);
        assert_eq!((inbox.new_after, inbox.days_before), (Some(40), None));
        assert_eq!(store.followed_from(&inbox).unwrap(), Some(12));
        let sent = open("Sent", FolderRole::Sent);
        assert_eq!((sent.new_after, sent.days_before), (None, Some(u32::MAX)));
        let left = store
            .read(|c| {
                collect(c, "SELECT key FROM kv", [], |row| {
                    Ok(row.get::<_, String>(0)?)
                })
            })
            .unwrap();
        assert!(left.is_empty(), "{left:?}");
    }

    #[test]
    fn upgrades_a_database_from_the_first_version() {
        let store = prepared(first_version()).unwrap();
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

    /// A database from version 5, with one account for each way to sign in that
    /// there was, and a message in both.
    fn fifth_version() -> Connection {
        let connection = in_memory().unwrap();
        for migration in &MIGRATIONS[..5] {
            connection.execute_batch(migration).unwrap();
        }
        connection
            .execute_batch("PRAGMA user_version = 5; PRAGMA foreign_keys = ON;")
            .unwrap();
        for (id, provider, auth) in [
            ("kept", "gmail", "password"),
            ("odd", "outlook", "password"),
            ("browser", "outlook", "oauth"),
        ] {
            connection
                .execute_batch(&format!(
                    "INSERT INTO accounts (id, provider, email, display_name, username, auth, imap, smtp, signature, ai_auto_sort, created_at, ai_auto_sort_provider)
                       VALUES ('{id}', '{provider}', '{id}@x.example', 'Me', 'name-{id}', '{auth}',
                         '{{\"host\":\"in\",\"port\":993,\"tls\":\"implicit\"}}', '{{\"host\":\"out\",\"port\":465,\"tls\":\"implicit\"}}',
                         'Bye', 1, 7, 'openai');
                     INSERT INTO folders (account_id, name, role, uid_validity, last_uid) VALUES ('{id}', 'INBOX', 1, 7, 40);
                     INSERT INTO threads (account_id) VALUES ('{id}');
                     INSERT INTO messages (account_id, thread_id, match_key, refs, from_email, from_key, from_self, recipients_to,
                         recipients_cc, subject, date, snippet, seen, flagged, has_html, has_attachments, list_unsubscribe_post)
                       SELECT '{id}', id, 'key', '', 'a@x.example', 'a@x.example', 0, '[]', '[]', 'Hello', 1, '', 0, 0, 0, 0, 0
                       FROM threads WHERE account_id = '{id}';
                     INSERT INTO bodies (message_id, sender, recipients, text)
                       SELECT id, 'a', 'b', 'words-{id}' FROM messages WHERE account_id = '{id}';
                     INSERT INTO message_fts (rowid, subject, sender, recipients, body)
                       SELECT m.id, m.subject, b.sender, b.recipients, b.text FROM messages m
                       JOIN bodies b ON b.message_id = m.id WHERE m.account_id = '{id}';"
                ))
                .unwrap();
        }
        connection
            .execute_batch(
                "INSERT INTO kv VALUES ('oauth_client:google', 'id'), ('oauth_client:microsoft', ''), ('other', '1');",
            )
            .unwrap();
        connection
    }

    #[test]
    fn an_upgrade_keeps_accounts_with_a_password_and_drops_browser_sign_in() {
        let connection = fifth_version();
        // This step leaves the opt-in alone. A later one asks for it again.
        connection.execute_batch(MIGRATIONS[5]).unwrap();
        connection.execute_batch("PRAGMA user_version = 6").unwrap();
        let opt_in = connection.query_row(
            "SELECT ai_auto_sort, ai_auto_sort_provider FROM accounts WHERE id = 'kept'",
            [],
            |row| Ok((row.get::<_, bool>(0)?, row.get::<_, String>(1)?)),
        );
        assert_eq!(opt_in.unwrap(), (true, "openai".to_owned()));

        let store = prepared(connection).unwrap();
        let accounts = store.accounts().unwrap();
        let ids: Vec<_> = accounts.iter().map(|account| account.id.as_str()).collect();
        assert_eq!(ids, ["kept", "odd"]);

        let kept = &accounts[0];
        assert_eq!(kept.provider, MailProvider::Gmail);
        assert_eq!(kept.email, "kept@x.example");
        assert_eq!(kept.username, "name-kept");
        assert_eq!((kept.imap.host.as_str(), kept.smtp.port), ("in", 465));
        assert_eq!((kept.signature.as_str(), kept.created_at), ("Bye", 7));
        // The provider is gone, but the account has a password and stays.
        assert_eq!(accounts[1].provider, MailProvider::Custom);

        let texts = |sql: &str| {
            store
                .read(|c| collect(c, sql, [], |row| Ok(row.get::<_, String>(0)?)))
                .unwrap()
        };
        for table in ["folders", "threads", "messages"] {
            let owners = texts(&format!("SELECT account_id FROM {table} ORDER BY id"));
            assert_eq!(owners, ["kept", "odd"], "{table}");
        }
        assert_eq!(
            texts("SELECT text FROM bodies"),
            ["words-kept", "words-odd"]
        );
        let found = |word: &str| {
            texts(&format!(
                "SELECT CAST(rowid AS TEXT) FROM message_fts WHERE message_fts MATCH '\"{word}\"'"
            ))
            .len()
        };
        assert_eq!((found("words-kept"), found("words-browser")), (1, 0));
        assert_eq!(texts("SELECT key FROM kv"), ["other"]);
        assert!(texts("SELECT \"table\" FROM pragma_foreign_key_check").is_empty());
        let columns = texts("SELECT name FROM pragma_table_info('accounts')");
        assert!(!columns.contains(&"auth".to_owned()));
    }

    #[test]
    fn an_upgrade_lists_what_every_conversation_shows() {
        let connection = in_memory().unwrap();
        for migration in &MIGRATIONS[..10] {
            connection.execute_batch(migration).unwrap();
        }
        let message = |thread: i64, key: &str, missing: &str| {
            format!(
                "INSERT INTO messages (account_id, thread_id, match_key, refs, from_email, from_key, from_self,
                     recipients_to, recipients_cc, subject, date, snippet, seen, flagged, has_html, has_attachments,
                     list_unsubscribe_post, missing_since)
                   VALUES ('a', {thread}, '{key}', '', 'a@x.example', 'a@x.example', 0, '[]', '[]', 'Hello', 1, '',
                     0, 0, 0, 0, 0, {missing});
                 INSERT INTO bodies (message_id, sender, recipients, text)
                   VALUES (last_insert_rowid(), 'a', 'b', 'words');"
            )
        };
        // The second conversation has a message that is gone and a draft's
        // copy, which it does not show. The third shows nothing.
        connection
            .execute_batch(&format!(
                "PRAGMA user_version = 10;
                 INSERT INTO accounts (id, provider, email, display_name, username, imap, smtp, signature, ai_auto_sort, created_at)
                   VALUES ('a', 'custom', 'a@x.example', 'Me', 'a',
                     '{{\"host\":\"in\",\"port\":993,\"tls\":\"implicit\"}}', '{{\"host\":\"out\",\"port\":465,\"tls\":\"implicit\"}}',
                     '', 0, 7);
                 INSERT INTO folders (id, account_id, name, role, uid_validity, last_uid)
                   VALUES (1, 'a', 'INBOX', 1, 7, 40), (2, 'a', 'Drafts', 8, 7, 40);
                 INSERT INTO threads (account_id) VALUES ('a'), ('a'), ('a');
                 {}{}{}{}{}{}
                 INSERT INTO placements (message_id, folder_id, uid)
                   VALUES (1, 1, 1), (2, 1, 2), (4, 2, 1), (5, 1, 3), (5, 2, 2), (6, 2, 3);",
                message(1, "one", "NULL"),
                message(2, "two", "NULL"),
                message(2, "gone", "5"),
                message(2, "draft", "NULL"),
                message(2, "sent", "NULL"),
                message(3, "only a draft", "NULL"),
            ))
            .unwrap();
        let store = prepared(connection).unwrap();
        let shown = store.read(|c| {
            let sql = "SELECT shown_messages FROM threads ORDER BY id";
            collect(c, sql, [], |row| Ok(row.get::<_, String>(0)?))
        });
        assert_eq!(shown.unwrap(), ["[1]", "[2,5]", "[]"]);
        // As the store lists them itself, so a note about them is taken.
        for thread in 1..=2 {
            let read = store.thread(thread).unwrap();
            store
                .note_letting_in(&[LookedAt::new(&read, false, |_| false)])
                .unwrap();
        }
        let noted = store.read(|c| {
            let sql = "SELECT lets_someone_in FROM threads ORDER BY id";
            collect(c, sql, [], |row| Ok(row.get::<_, Option<bool>>(0)?))
        });
        assert_eq!(noted.unwrap(), [Some(false), Some(false), None]);
    }

    /// Before this version nothing was noted of a message, so an agent's
    /// words would find none of a conversation that was looked at earlier
    /// and never again. Every conversation is looked at again instead.
    #[test]
    fn an_upgrade_has_every_conversation_looked_at_again_for_replaced_details() {
        let connection = in_memory().unwrap();
        for migration in &MIGRATIONS[..13] {
            connection.execute_batch(migration).unwrap();
        }
        connection
            .execute_batch(
                "PRAGMA user_version = 13;
                 INSERT INTO accounts (id, provider, email, display_name, username, imap, smtp, signature, ai_auto_sort, created_at)
                   VALUES ('a', 'custom', 'a@x.example', 'Me', 'a',
                     '{\"host\":\"in\",\"port\":993,\"tls\":\"implicit\"}', '{\"host\":\"out\",\"port\":465,\"tls\":\"implicit\"}',
                     '', 0, 7);
                 INSERT INTO folders (id, account_id, name, role, uid_validity, last_uid) VALUES (1, 'a', 'INBOX', 1, 7, 40);
                 INSERT INTO threads (account_id, lets_someone_in, shown_messages)
                   VALUES ('a', 0, '[1]'), ('a', 1, '[2]'), ('a', NULL, '[3]');
                 INSERT INTO messages (account_id, thread_id, match_key, refs, from_email, from_key, from_self,
                     recipients_to, recipients_cc, subject, date, snippet, seen, flagged, has_html, has_attachments,
                     list_unsubscribe_post)
                   SELECT 'a', id, 'key' || id, '', 'a@x.example', 'a@x.example', 0, '[]', '[]', 'Hello', 1, '',
                     0, 0, 0, 0, 0 FROM threads;
                 INSERT INTO bodies (message_id, sender, recipients, text) SELECT id, 'a', 'b', 'words' FROM messages;
                 INSERT INTO placements (message_id, folder_id, uid) SELECT id, 1, id FROM messages;",
            )
            .unwrap();
        let store = prepared(connection).unwrap();
        let noted = store.read(|c| {
            let sql = "SELECT lets_someone_in FROM threads ORDER BY id";
            collect(c, sql, [], |row| Ok(row.get::<_, Option<bool>>(0)?))
        });
        assert_eq!(noted.unwrap(), [None, None, None]);
        assert_eq!(store.not_looked_at(None, 10).unwrap(), [1, 2, 3]);
        let replaced = || {
            store.read(|c| {
                let sql = "SELECT has_replaced FROM messages ORDER BY id";
                collect(c, sql, [], |row| Ok(row.get::<_, Option<bool>>(0)?))
            })
        };
        assert_eq!(replaced().unwrap(), [None, None, None]);
        // Looked at again, each message has its note.
        let read = store.thread(1).unwrap();
        let looked_at = LookedAt::new(&read, false, |_| true);
        store.note_letting_in(&[looked_at]).unwrap();
        assert_eq!(replaced().unwrap(), [Some(true), None, None]);
    }

    /// Two accounts that sort automatically, a Gemini key confirmed for billing
    /// alone, and a conversation AI has sorted.
    fn sixth_version() -> Connection {
        let connection = in_memory().unwrap();
        for migration in &MIGRATIONS[..6] {
            connection.execute_batch(migration).unwrap();
        }
        for (id, provider) in [("a", "openai"), ("b", "gemini")] {
            connection
                .execute_batch(&format!(
                    "INSERT INTO accounts (id, provider, email, display_name, username, imap, smtp, signature, ai_auto_sort, created_at, ai_auto_sort_provider)
                       VALUES ('{id}', 'gmail', '{id}@x.example', 'Me', '{id}',
                         '{{\"host\":\"in\",\"port\":993,\"tls\":\"implicit\"}}', '{{\"host\":\"out\",\"port\":465,\"tls\":\"implicit\"}}',
                         'Bye', 1, 7, '{provider}');
                     INSERT INTO ai_settings (provider, content) VALUES ('{provider}',
                       '{{\"provider\":\"{provider}\",\"fastModel\":\"fast-{id}\",\"writingModel\":\"writing\",\"billingConfirmed\":true}}');"
                ))
                .unwrap();
        }
        connection
            .execute_batch(
                "PRAGMA user_version = 6;
                 INSERT INTO ai_log (at, provider, model, task, thread_subject, automatic, payload, ok, account_id)
                   VALUES (1, 'gemini', 'm', 'categorize', 'Hello', 1, 'text', 1, 'b');
                 INSERT INTO threads (account_id, category_id, reason_source, reason_text)
                   VALUES ('a', (SELECT id FROM categories ORDER BY id LIMIT 1), 'ai', 'it is a bill');",
            )
            .unwrap();
        connection
    }

    #[test]
    fn an_upgrade_asks_again_before_ai_gets_any_mail() {
        let connection = sixth_version();
        let old = Settings {
            default_ai_provider: Some(AiProvider::Gemini),
            redact_before_ai: false,
            ..Settings::default()
        };
        connection
            .execute(
                "INSERT INTO settings (id, content) VALUES (1, ?1)
                 ON CONFLICT (id) DO UPDATE SET content = excluded.content",
                [serde_json::to_string(&old).unwrap()],
            )
            .unwrap();
        let store = prepared(connection).unwrap();
        for account in store.accounts().unwrap() {
            assert!(!account.ai_auto_sort, "{}", account.id);
            assert_eq!(account.ai_auto_sort_provider, None, "{}", account.id);
            assert_eq!((account.signature.as_str(), account.created_at), ("Bye", 7));
        }
        for (provider, model) in [
            (AiProvider::Openai, "fast-a"),
            (AiProvider::Gemini, "fast-b"),
        ] {
            let settings = store.ai_settings(provider).unwrap().unwrap();
            assert!(!settings.conditions_confirmed, "{model}");
            assert_eq!(settings.fast_model, model);
        }
        let settings = store.settings().unwrap();
        assert!(!settings.redact_before_ai);
        assert_eq!(settings.default_ai_provider, Some(AiProvider::Gemini));
        assert_eq!(store.ai_log(None, 10).unwrap().len(), 1);
        let sorted = store.read(|c| {
            collect(c, "SELECT reason_text FROM threads", [], |row| {
                Ok(row.get::<_, String>(0)?)
            })
        });
        assert_eq!(sorted.unwrap(), ["it is a bill"]);
    }
}
