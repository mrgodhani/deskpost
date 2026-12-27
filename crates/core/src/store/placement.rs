//! Where messages sit: folder and UID pairs, and what losing the last one means.

use rusqlite::{Connection, Transaction, params};

use super::{collect, run};
use crate::error::Result;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Placement {
    pub folder_id: i64,
    pub role: i64,
    pub uid: Option<u32>,
    pub uid_validity: u32,
}

/// Placements of a message, inbox first and known UIDs before unknown ones.
pub(super) fn placements(connection: &Connection, message: i64) -> Result<Vec<Placement>> {
    collect(
        connection,
        "SELECT p.folder_id, f.role, p.uid, f.uid_validity
         FROM placements p JOIN folders f ON f.id = p.folder_id
         WHERE p.message_id = ?1 ORDER BY f.role, p.uid IS NULL, p.uid",
        [message],
        |row| {
            Ok(Placement {
                folder_id: row.get(0)?,
                role: row.get(1)?,
                uid: row.get(2)?,
                uid_validity: row.get(3)?,
            })
        },
    )
}

pub(super) fn add_placement(
    tx: &Transaction<'_>,
    message: i64,
    folder: i64,
    uid: Option<u32>,
) -> Result<()> {
    run(
        tx,
        "INSERT INTO placements (message_id, folder_id, uid) VALUES (?1, ?2, ?3)
         ON CONFLICT (folder_id, uid) DO UPDATE SET message_id = excluded.message_id",
        params![message, folder, uid],
    )?;
    Ok(())
}

pub(super) fn remove_placement(
    tx: &Transaction<'_>,
    message: i64,
    folder: i64,
    uid: Option<u32>,
) -> Result<()> {
    run(
        tx,
        "DELETE FROM placements WHERE message_id = ?1 AND folder_id = ?2 AND uid IS ?3",
        params![message, folder, uid],
    )?;
    Ok(())
}

/// Hides a message that is in no folder, and shows one that is back in one.
pub(super) fn update_missing(tx: &Transaction<'_>, message: i64) -> Result<()> {
    run(
        tx,
        "UPDATE messages SET missing_since =
           CASE WHEN EXISTS (SELECT 1 FROM placements WHERE message_id = ?1) THEN NULL
                ELSE COALESCE(missing_since, 0) END
         WHERE id = ?1",
        [message],
    )?;
    Ok(())
}
