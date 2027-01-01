//! How far each folder on the server has been read.
//!
//! A folder is first read as far back as the user chose. Once that is done,
//! everything after the last UID is new, whatever its date, because a message
//! that was moved keeps its old one.

use rusqlite::{Connection, Transaction, params};

use super::accounts::{adopt_placeholder, facts, insert_folder, refresh_folder};
use super::ingest::{IngestReport, ingest_batch};
use super::queue::MAY_HAVE_RUN;
use super::{Store, first, role_bit, run, to_u32};
use crate::error::Result;
use crate::model::{AppError, FolderRole, IncomingMessage, Millis};

/// The error code when a folder was renumbered or went away while it was read.
pub const FOLDER_CHANGED: &str = "folder_changed";
/// What the user is told about that, also when the server is who noticed.
pub const FOLDER_CHANGED_TEXT: &str =
    "A folder changed at your provider while it was being read. It is read again in a moment.";

/// A folder that is being read, under the numbering it had when it was opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    folder: i64,
    uid_validity: u32,
    days: u32,
    /// Read what came after this UID, whatever its age. `None` until the first
    /// reading has begun: what it finds is not news.
    pub new_after: Option<u32>,
    /// Read the days asked for, from the newest message down to the oldest, below
    /// this UID. `None` when that is done.
    pub days_before: Option<u32>,
}

/// Which of the two a batch belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    New,
    /// `uid_next` is what the server gave when the folder was opened, or 0.
    Days {
        uid_next: u32,
    },
}

struct Progress {
    role: i64,
    uid_validity: u32,
    last_uid: u32,
    days_read: Option<u32>,
    window_days: Option<u32>,
    /// The lowest UID reached with those days.
    window_uid: u32,
}

impl Reading {
    /// How far back the user wants to read.
    pub fn days(&self) -> u32 {
        self.days
    }
}

impl Store {
    /// Opens a folder for reading, with the numbering the server gives it now
    /// and the days the user wants. Under a new numbering it is read afresh.
    pub fn open_folder(
        &self,
        account_id: &str,
        name: &str,
        role: FolderRole,
        uid_validity: u32,
        days: u32,
    ) -> Result<Reading> {
        self.write(|tx| {
            facts(tx, account_id)?;
            let role = role_bit(role);
            let folder = match folder_id(tx, account_id, name)? {
                Some(id) => id,
                None => insert_folder(tx, account_id, name, role, uid_validity, false)?,
            };
            let mut known = progress(tx, folder)?;
            if known.uid_validity != uid_validity {
                renumber(tx, folder, known.uid_validity, uid_validity)?;
                known = progress(tx, folder)?;
            }
            if known.role != role {
                run(
                    tx,
                    "UPDATE folders SET role = ?2 WHERE id = ?1",
                    [folder, role],
                )?;
                refresh_folder(tx, folder)?;
            }
            adopt_placeholder(tx, account_id, folder, role)?;

            let more_days = days > known.days_read.unwrap_or(0);
            let unfinished = known.window_days.is_some();
            let days_before = (known.days_read.is_none() || more_days || unfinished).then(|| {
                // What was reached with other days is of no use.
                if known.window_days == Some(days) {
                    known.window_uid
                } else {
                    u32::MAX
                }
            });
            Ok(Reading {
                folder,
                uid_validity,
                days,
                new_after: (known.days_read.is_some() || known.last_uid > 0)
                    .then_some(known.last_uid),
                days_before,
            })
        })
    }

    /// Stores a batch read from the folder, and how far that got. Either both
    /// are saved or neither is.
    pub fn store_read(
        &self,
        reading: &Reading,
        part: Part,
        messages: Vec<IncomingMessage>,
        now: Millis,
    ) -> Result<IngestReport> {
        self.write(|tx| {
            still_open(tx, reading)?;
            let uids = messages.iter().map(|message| message.uid);
            let (Some(lowest), Some(highest)) = (uids.clone().min(), uids.max()) else {
                return Ok(IngestReport::default());
            };
            // Only ever lowered: what is stored below it has to be followed too.
            run(
                tx,
                "UPDATE folders SET first_uid = ?2
                 WHERE id = ?1 AND (first_uid = 0 OR first_uid > ?2)",
                params![reading.folder, lowest],
            )?;
            match part {
                Part::New => run(
                    tx,
                    "UPDATE folders SET last_uid = MAX(last_uid, ?2) WHERE id = ?1",
                    params![reading.folder, highest],
                )?,
                // In a first reading, everything after its first batch is new. That
                // is noted at once, or mail that comes while it is cut off is lost.
                Part::Days { uid_next } => run(
                    tx,
                    "UPDATE folders SET window_days = ?2, window_uid = ?3,
                       last_uid = CASE last_uid WHEN 0 THEN ?4 ELSE last_uid END WHERE id = ?1",
                    params![
                        reading.folder,
                        reading.days,
                        lowest,
                        highest.max(uid_next.saturating_sub(1)),
                    ],
                )?,
            };
            ingest_batch(tx, &messages, now)
        })
    }

    /// The days asked for have been read to the end. `uid_next` is what the
    /// server gave when the folder was opened, or 0 when it does not say.
    /// Older mail that was passed over is not new later.
    pub fn finish_days(&self, reading: &Reading, uid_next: u32) -> Result<()> {
        self.write(|tx| {
            let known = still_open(tx, reading)?;
            let last_uid = known.last_uid.max(uid_next.saturating_sub(1));
            // Nothing found and no number given: the folder may hold old mail,
            // which would all look new if it counted as read.
            let read = last_uid > 0 || uid_next > 0;
            run(
                tx,
                "UPDATE folders SET last_uid = ?2, days_read = ?3, window_days = NULL,
                   window_uid = 0 WHERE id = ?1",
                params![reading.folder, last_uid, read.then_some(reading.days)],
            )
            .map(drop)
        })
    }

    /// The lowest UID stored from the folder. Changes on the server are
    /// followed from there on. `None` when nothing has been read.
    pub fn followed_from(&self, reading: &Reading) -> Result<Option<u32>> {
        self.read(|c| {
            still_open(c, reading)?;
            let uid = first(
                c,
                "SELECT first_uid FROM folders WHERE id = ?1",
                [reading.folder],
                |row| Ok(row.get::<_, u32>(0)?),
            )?;
            Ok(uid.filter(|uid| *uid > 0))
        })
    }

    /// The server has numbered a folder anew. The messages stay, and get their
    /// new UIDs when the folder is read again.
    pub fn renumber_folder(&self, account_id: &str, name: &str, uid_validity: u32) -> Result<()> {
        self.write(|tx| {
            let Some(folder) = folder_id(tx, account_id, name)? else {
                return Ok(());
            };
            let known = progress(tx, folder)?;
            renumber(tx, folder, known.uid_validity, uid_validity)
        })
    }
}

fn folder_id(tx: &Transaction<'_>, account_id: &str, name: &str) -> Result<Option<i64>> {
    first(
        tx,
        "SELECT id FROM folders WHERE account_id = ?1 AND name = ?2",
        [account_id, name],
        |row| Ok(row.get(0)?),
    )
}

fn progress(connection: &Connection, folder: i64) -> Result<Progress> {
    find_progress(connection, folder)?.ok_or_else(changed_meanwhile)
}

fn find_progress(connection: &Connection, folder: i64) -> Result<Option<Progress>> {
    first(
        connection,
        "SELECT role, uid_validity, last_uid, days_read, window_days, window_uid
         FROM folders WHERE id = ?1",
        [folder],
        |row| {
            Ok(Progress {
                role: row.get(0)?,
                uid_validity: row.get(1)?,
                last_uid: row.get(2)?,
                days_read: row.get::<_, Option<i64>>(3)?.map(to_u32),
                window_days: row.get::<_, Option<i64>>(4)?.map(to_u32),
                window_uid: row.get(5)?,
            })
        },
    )
}

/// Changes go out while a folder is read, and can find it renumbered or gone.
/// What was read under the old numbers must not count under the new ones.
fn still_open(connection: &Connection, reading: &Reading) -> Result<Progress> {
    find_progress(connection, reading.folder)?
        .filter(|known| known.uid_validity == reading.uid_validity)
        .ok_or_else(changed_meanwhile)
}

fn changed_meanwhile() -> AppError {
    AppError::retryable(FOLDER_CHANGED, FOLDER_CHANGED_TEXT)
}

fn renumber(tx: &Transaction<'_>, folder: i64, old: u32, new: u32) -> Result<()> {
    run(
        tx,
        "UPDATE folders SET uid_validity = ?2, last_uid = 0, first_uid = 0, days_read = NULL,
           window_days = NULL, window_uid = 0 WHERE id = ?1",
        params![folder, new],
    )?;
    if old != 0 && old != new {
        run(
            tx,
            "UPDATE placements SET uid = NULL WHERE folder_id = ?1",
            [folder],
        )?;
        run(
            tx,
            "UPDATE remote_ops SET uid = NULL, issued = issued & ?2 WHERE folder_id = ?1",
            [folder, MAY_HAVE_RUN],
        )?;
    }
    Ok(())
}
