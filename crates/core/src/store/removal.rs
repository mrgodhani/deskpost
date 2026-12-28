//! Deleting messages, so that none of their words stay in the file.

use rusqlite::Transaction;

use super::run;
use crate::error::Result;

/// Taking a message out of the search index word by word takes about as long as
/// adding this many.
const ADDED_PER_REMOVED: usize = 200;

/// Deletes messages and what belongs to them. The caller refreshes their threads.
///
/// Few are taken out of the index one by one. When many go, it is quicker to
/// index all other mail again. FTS5 could also drop them with `secure-delete` off
/// and `optimize` afterwards, but that sometimes keeps the deleted words.
pub(super) fn delete_messages(tx: &Transaction<'_>, ids: &[i64]) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let stored: i64 = tx.query_row("SELECT COUNT(*) FROM messages", [], |row| row.get(0))?;
    let staying = usize::try_from(stored)
        .unwrap_or_default()
        .saturating_sub(ids.len());
    let rebuild = staying < ids.len().saturating_mul(ADDED_PER_REMOVED);
    let ids = serde_json::to_string(ids)?;
    if rebuild {
        // Without its text, the trigger finds nothing to take out of the index.
        run(
            tx,
            "DELETE FROM bodies WHERE message_id IN (SELECT value FROM json_each(?1))",
            [&ids],
        )?;
    }
    run(
        tx,
        "DELETE FROM messages WHERE id IN (SELECT value FROM json_each(?1))",
        [&ids],
    )?;
    if rebuild {
        rebuild_index(tx)?;
    }
    Ok(())
}

/// Empties the search index and fills it from the mail that is stored.
fn rebuild_index(tx: &Transaction<'_>) -> Result<()> {
    // With more room in memory, FTS5 has far fewer parts to merge.
    let buffer = |megabytes: i64| {
        run(
            tx,
            "INSERT INTO message_fts (message_fts, rank) VALUES ('hashsize', ?1)",
            [megabytes * 1024 * 1024],
        )
    };
    run(
        tx,
        "INSERT INTO message_fts (message_fts) VALUES ('delete-all')",
        [],
    )?;
    buffer(32)?;
    run(
        tx,
        "INSERT INTO message_fts (rowid, subject, sender, recipients, body)
         SELECT m.id, m.subject, b.sender, b.recipients, b.text
         FROM messages m JOIN bodies b ON b.message_id = m.id",
        [],
    )?;
    // The default, which is written down and used from here on.
    buffer(1).map(drop)
}
