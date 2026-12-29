//! Changes waiting to reach the mail server.
//!
//! A change without a UID waits until the folder is read again and the message
//! shows up there. That happens after a move, whose result the server does not
//! report, and after a changed `uid_validity`.

use rusqlite::{Connection, Transaction, params};

use super::accounts::{AccountFacts, folder_named};
use super::{
    ARCHIVE, JUNK, Store, TRASH, WEEK, collect, exists, role_bit, role_from_bit, run, to_u32,
};
use crate::error::Result;
use crate::model::{Millis, RemoteChange, RemoteOp};

/// Time to undo before anything reaches the server.
const GRACE: Millis = 5_000;
/// `issued` while a change is with the sync engine, and once an attempt has
/// ended without an answer. The second stays, whatever later attempts say.
const HANDED_OUT: i64 = 1;
pub(super) const MAY_HAVE_RUN: i64 = 2;
const FIRST_RETRY: Millis = 30_000;
const LONGEST_RETRY: Millis = 60 * 60 * 1000;

/// Old changes without a UID, but not those behind an earlier change to the
/// same message: that one may be what brings it to the folder.
const GIVE_UP: &str =
    "DELETE FROM remote_ops WHERE account_id = ?1 AND uid IS NULL AND created_at < ?2
   AND NOT EXISTS (SELECT 1 FROM remote_ops e WHERE e.account_id = remote_ops.account_id
     AND e.message_key = remote_ops.message_key AND e.id < remote_ops.id)";

pub(super) struct Target<'a> {
    pub account_id: &'a str,
    pub folder_id: i64,
    pub uid: Option<u32>,
    pub message_key: &'a str,
}

pub(super) fn enqueue(
    tx: &Transaction<'_>,
    target: &Target<'_>,
    change: &RemoteChange,
    now: Millis,
) -> Result<i64> {
    let (kind, role, value) = match change {
        RemoteChange::SetSeen { value } => ("seen", None, Some(*value)),
        RemoteChange::SetFlagged { value } => ("flagged", None, Some(*value)),
        RemoteChange::MoveTo { role } => ("move", Some(role_bit(*role)), None),
        RemoteChange::Expunge => ("expunge", None, None),
    };
    run(
        tx,
        "INSERT INTO remote_ops (account_id, folder_id, uid, message_key, kind, target_role, value, created_at, due_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![
            target.account_id,
            target.folder_id,
            target.uid,
            target.message_key,
            kind,
            role,
            value,
            now,
            now.saturating_add(GRACE),
        ],
    )?;
    Ok(tx.last_insert_rowid())
}

/// Removes a change that has not been handed out. False when it may already
/// have reached the server.
pub(super) fn cancel(tx: &Transaction<'_>, op: i64) -> Result<bool> {
    Ok(run(
        tx,
        "DELETE FROM remote_ops WHERE id = ?1 AND issued = 0",
        [op],
    )? > 0)
}

pub(super) fn has_queued_change(
    connection: &Connection,
    account_id: &str,
    key: &str,
) -> Result<bool> {
    exists(
        connection,
        "SELECT 1 FROM remote_ops WHERE account_id = ?1 AND message_key = ?2",
        [account_id, key],
    )
}

/// Gives waiting changes the UID they were waiting for.
pub(super) fn resolve_waiting(
    tx: &Transaction<'_>,
    account_id: &str,
    folder: i64,
    key: &str,
    uid: u32,
) -> Result<()> {
    run(
        tx,
        "UPDATE remote_ops SET uid = ?4
         WHERE account_id = ?1 AND message_key = ?2 AND folder_id = ?3 AND uid IS NULL",
        params![account_id, key, folder, uid],
    )?;
    Ok(())
}

/// Whether the message has already left this folder here, and the server is
/// about to follow.
pub(super) fn is_leaving(
    connection: &Connection,
    account: &AccountFacts,
    folder: i64,
    role: i64,
    key: &str,
    uid: u32,
) -> Result<bool> {
    let moves = collect(
        connection,
        "SELECT folder_id, uid, target_role FROM remote_ops
         WHERE account_id = ?1 AND message_key = ?2 AND kind IN ('move', 'expunge')",
        [&account.id, key],
        |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, Option<u32>>(1)?,
                row.get::<_, Option<i64>>(2)?,
            ))
        },
    )?;
    Ok(moves.into_iter().any(|(from, from_uid, target)| {
        let clears_labels = target.is_none_or(|target| target & (TRASH | JUNK) != 0);
        if account.labels && clears_labels {
            return target != Some(role);
        }
        let stays = account.labels && role == ARCHIVE;
        from == folder && from_uid == Some(uid) && !stays
    }))
}

impl Store {
    /// Changes ready to send, oldest first. A change is held back while an
    /// earlier one for the same message is still waiting.
    pub fn remote_ops(&self, account_id: &str, now: Millis, limit: u32) -> Result<Vec<RemoteOp>> {
        self.write(|tx| {
            let ops = collect(
                tx,
                "SELECT o.id, f.name, o.uid, o.kind, o.target_role, o.value, o.attempts, f.uid_validity
                 FROM remote_ops o JOIN folders f ON f.id = o.folder_id
                 WHERE o.account_id = ?1 AND o.due_at <= ?2 AND o.uid IS NOT NULL AND NOT EXISTS (
                   SELECT 1 FROM remote_ops e WHERE e.account_id = o.account_id
                     AND e.message_key = o.message_key AND e.id < o.id
                     AND (e.due_at > ?2 OR e.uid IS NULL))
                 ORDER BY o.id LIMIT ?3",
                params![account_id, now, limit],
                |row| {
                    let value = row.get::<_, Option<bool>>(5)?.unwrap_or(false);
                    let change = match row.get::<_, String>(3)?.as_str() {
                        "seen" => RemoteChange::SetSeen { value },
                        "flagged" => RemoteChange::SetFlagged { value },
                        "expunge" => RemoteChange::Expunge,
                        _ => RemoteChange::MoveTo {
                            role: role_from_bit(row.get::<_, Option<i64>>(4)?.unwrap_or(ARCHIVE)),
                        },
                    };
                    Ok(RemoteOp {
                        id: row.get(0)?,
                        account_id: account_id.to_owned(),
                        folder: row.get(1)?,
                        uid_validity: row.get(7)?,
                        uid: row.get(2)?,
                        change,
                        attempts: to_u32(row.get(6)?),
                    })
                },
            )?;
            for op in &ops {
                run(
                    tx,
                    "UPDATE remote_ops SET issued = issued | ?2 WHERE id = ?1",
                    [op.id, HANDED_OUT],
                )?;
            }
            Ok(ops)
        })
    }

    /// Whether any change waits to reach the server, due or not.
    pub fn has_remote_ops(&self, account_id: &str) -> Result<bool> {
        self.read(|c| {
            exists(
                c,
                "SELECT 1 FROM remote_ops WHERE account_id = ?1",
                [account_id],
            )
        })
    }

    /// The Message-IDs of messages in a folder that a change is waiting to find
    /// there. Reading new mail does not always bring them: the server keeps the
    /// old arrival date of a moved message.
    pub fn waiting_for_uid(&self, account_id: &str, folder: &str) -> Result<Vec<String>> {
        self.read(|c| {
            collect(
                c,
                "SELECT substr(o.message_key, 4) FROM remote_ops o
                 JOIN folders f ON f.id = o.folder_id
                 WHERE o.account_id = ?1 AND f.name = ?2 AND o.uid IS NULL
                   AND o.message_key LIKE 'id:%' AND NOT EXISTS (
                     SELECT 1 FROM remote_ops e WHERE e.account_id = o.account_id
                       AND e.message_key = o.message_key AND e.id < o.id)
                 ORDER BY o.id LIMIT 100",
                [account_id, folder],
                |row| Ok(row.get(0)?),
            )
        })
    }

    /// Records where the server has a message from `waiting_for_uid`.
    pub fn found_uid(
        &self,
        account_id: &str,
        folder: &str,
        message_id: &str,
        uid: u32,
    ) -> Result<()> {
        let key = format!("id:{message_id}");
        self.write(|tx| {
            let (folder, _) = folder_named(tx, account_id, folder)?;
            resolve_waiting(tx, account_id, folder, &key, uid)?;
            run(
                tx,
                "UPDATE placements SET uid = ?4 WHERE id = (
                   SELECT p.id FROM placements p JOIN messages m ON m.id = p.message_id
                   WHERE m.account_id = ?1 AND m.match_key = ?2 AND p.folder_id = ?3 AND p.uid IS NULL
                   LIMIT 1)
                 AND NOT EXISTS (SELECT 1 FROM placements WHERE folder_id = ?3 AND uid = ?4)",
                params![account_id, key, folder, uid],
            )
            .map(drop)
        })
    }

    /// Drops changes to a message that was looked for in the folder and is not
    /// there, once they are a week old. Without a `message_id`, those to
    /// messages that cannot be looked for. Says whether any were dropped.
    pub fn give_up_waiting(
        &self,
        account_id: &str,
        folder: &str,
        message_id: Option<&str>,
        now: Millis,
    ) -> Result<bool> {
        let key = message_id.map(|id| format!("id:{id}"));
        self.write(|tx| {
            let (folder, _) = folder_named(tx, account_id, folder)?;
            let dropped = run(
                tx,
                &format!(
                    "{GIVE_UP} AND folder_id = ?3
                     AND CASE WHEN ?4 IS NULL THEN message_key NOT LIKE 'id:%' ELSE message_key = ?4 END"
                ),
                params![account_id, now - WEEK, folder, key],
            )?;
            Ok(dropped > 0)
        })
    }

    /// The same for changes in a folder that the server never named.
    pub fn give_up_without_folder(&self, account_id: &str, now: Millis) -> Result<bool> {
        self.write(|tx| {
            let dropped = run(
                tx,
                &format!(
                    "{GIVE_UP} AND folder_id IN (SELECT id FROM folders WHERE placeholder = 1)"
                ),
                params![account_id, now - WEEK],
            )?;
            Ok(dropped > 0)
        })
    }

    /// The server accepted the change.
    pub fn finish_op(&self, id: i64) -> Result<()> {
        self.write(|tx| run(tx, "DELETE FROM remote_ops WHERE id = ?1", [id]).map(drop))
    }

    /// The change is due again after a pause that doubles each time, up to an
    /// hour. `may_have_run` says that no answer came, so an undo has to queue
    /// the reverse instead of cancelling a change that may be done already.
    pub fn retry_op(&self, id: i64, now: Millis, may_have_run: bool) -> Result<()> {
        self.write(|tx| {
            run(
                tx,
                "UPDATE remote_ops SET attempts = attempts + 1, issued = (issued & ?5) | ?6,
                   due_at = ?2 + MIN(?3 * (1 << MIN(attempts, 10)), ?4) WHERE id = ?1",
                params![
                    id,
                    now,
                    FIRST_RETRY,
                    LONGEST_RETRY,
                    MAY_HAVE_RUN,
                    if may_have_run { MAY_HAVE_RUN } else { 0 }
                ],
            )
            .map(drop)
        })
    }
}
