//! Deleting messages, so that none of their words stay in the file.

use std::collections::HashSet;

use rusqlite::{Transaction, params};

use super::{collect, exists, first, run};
use crate::error::{Result, damaged};

/// Taking a message out of the search index word by word takes about as long as
/// adding this many.
const ADDED_PER_REMOVED: usize = 200;

/// The default of FTS5.
const USUAL_MEGABYTES: i64 = 1;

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
    } else {
        // FTS5 has to take all of it out in one go, word by word. In a second go, a
        // shortcut that the first one broke could make it miss a word.
        index_memory(tx, 1024)?;
    }
    run(
        tx,
        "DELETE FROM messages WHERE id IN (SELECT value FROM json_each(?1))",
        [&ids],
    )?;
    if rebuild {
        rebuild_index(tx)
    } else {
        tidy_index(tx)
    }
}

/// Takes deleted words out of where FTS5 leaves them in its index: its list of pages,
/// and parts that it no longer reads.
///
/// The index has several parts, which FTS5 merges in small steps. It keeps a part that
/// is used up until the whole merge is done, and takes no deleted words out of it.
///
/// The list has the beginning of the first word on each page, or all of it. FTS5
/// leaves that as it is when the word goes, as it still leads to the right page. The
/// first word that is there now does too: it comes after all words of the page
/// before. Pages that FTS5 has merged into others stay in the list as well, and it
/// passes over them.
///
/// The format is described at the start of `fts5_index.c` in SQLite.
fn tidy_index(tx: &Transaction<'_>) -> Result<()> {
    // The index keeps its changes in memory until the end.
    run(
        tx,
        "INSERT INTO message_fts (message_fts) VALUES ('flush')",
        [],
    )?;
    index_memory(tx, USUAL_MEGABYTES)?;
    let used_up = first(
        tx,
        "SELECT block FROM message_fts_data WHERE id = 10",
        [],
        |row| used_up(row.get_ref(0)?.as_blob().map_err(|_| damaged())?).ok_or_else(damaged),
    )?
    .ok_or_else(damaged)?;
    for part in used_up {
        run(
            tx,
            "DELETE FROM message_fts_data WHERE id >= (?1 << 37) AND id < ((?1 + 1) << 37)",
            [part],
        )?;
        run(tx, "DELETE FROM message_fts_idx WHERE segid = ?1", [part])?;
    }
    let outdated: Vec<_> = collect(
        tx,
        "SELECT i.segid, i.term, d.block FROM message_fts_idx i
         LEFT JOIN message_fts_data d ON d.id = (i.segid << 37) + (i.pgno >> 1)
         WHERE length(i.term) > 0",
        [],
        |row| {
            let listed = row.get_ref(1)?.as_blob().map_err(|_| damaged())?;
            let page = row.get_ref(2)?.as_blob_or_null().map_err(|_| damaged())?;
            let first = page
                .map(|page| first_word(page).ok_or_else(damaged))
                .transpose()?;
            if first.is_some_and(|word| word.starts_with(listed)) {
                return Ok(None);
            }
            let segment: i64 = row.get(0)?;
            Ok(Some((segment, listed.to_vec(), first.map(<[u8]>::to_vec))))
        },
    )?;
    for (segment, listed, first) in outdated.into_iter().flatten() {
        if let Some(first) = first {
            run(
                tx,
                "UPDATE message_fts_idx SET term = ?3 WHERE segid = ?1 AND term = ?2",
                params![segment, listed, first],
            )?;
        } else {
            run(
                tx,
                "DELETE FROM message_fts_idx WHERE segid = ?1 AND term = ?2",
                params![segment, listed],
            )?;
        }
    }
    drop_shortcuts(tx)
}

/// Switches off shortcuts of the search index that lead to a page without mail.
///
/// For a word on many pages, FTS5 also keeps which mail each page starts with, to get
/// to a message faster. A deletion can empty such a page. FTS5 then goes on to the
/// next page that has mail, also when that belongs to another word, and a search for
/// two words finds mail with only one of them. Without its shortcut, it reads the
/// pages of a word one after the other. A merge makes new ones.
fn drop_shortcuts(tx: &Transaction<'_>) -> Result<()> {
    // The last bit of the page's number says that there is one.
    let with_shortcut: Vec<(i64, i64)> = collect(
        tx,
        "SELECT segid, pgno >> 1 FROM message_fts_idx WHERE pgno & 1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if with_shortcut.is_empty() {
        return Ok(());
    }
    let stored = collect(tx, "SELECT id FROM messages", [], |row| Ok(row.get(0)?))?;
    let stored: HashSet<i64> = stored.into_iter().collect();
    for (part, page) in with_shortcut {
        if leads_nowhere(tx, part, page, &stored)? {
            run(
                tx,
                "UPDATE message_fts_idx SET pgno = pgno - 1 WHERE segid = ?1 AND pgno = ?2",
                [part, page * 2 + 1],
            )?;
        }
    }
    Ok(())
}

/// Whether the shortcut of the word that starts on `page` has a page without mail.
/// That can only be one whose first message is gone. Looking at all takes too long.
fn leads_nowhere(
    tx: &Transaction<'_>,
    part: i64,
    page: i64,
    stored: &HashSet<i64>,
) -> Result<bool> {
    for record in page.. {
        let found = first(
            tx,
            "SELECT block FROM message_fts_data WHERE id = (?1 << 37) + (1 << 36) + ?2",
            [part, record],
            |row| shortcut(row.get_ref(0)?.as_blob().map_err(|_| damaged())?).ok_or_else(damaged),
        )?;
        // Of several records, the last one looks as if another followed.
        let Some((targets, more)) = found else {
            break;
        };
        for (target, message) in targets {
            if stored.contains(&message) {
                continue;
            }
            // A page starts with where its first message is, or with zero.
            let has_mail = exists(
                tx,
                "SELECT 1 FROM message_fts_data
                 WHERE id = (?1 << 37) + ?2 AND substr(block, 1, 2) <> x'0000'",
                [part, target],
            )?;
            if !has_mail {
                return Ok(true);
            }
        }
        if !more {
            break;
        }
    }
    Ok(false)
}

/// The pages that one record of a shortcut leads to, with the first message that each
/// had, and whether another record may follow.
fn shortcut(record: &[u8]) -> Option<(Vec<(i64, i64)>, bool)> {
    let next = |bytes| {
        let (value, rest) = number(bytes)?;
        Some((i64::try_from(value).ok()?, rest))
    };
    let (more, rest) = record.split_first()?;
    let (mut page, rest) = next(rest)?;
    let (mut message, mut rest) = next(rest)?;
    let mut found = vec![(page, message)];
    while let Some((byte, after)) = rest.split_first() {
        page += 1;
        // A zero stands for a page on which no message begins.
        if *byte == 0 {
            rest = after;
        } else {
            let (further, after) = next(rest)?;
            message += further;
            found.push((page, message));
            rest = after;
        }
    }
    Some((found, more & 1 == 1))
}

/// The parts of the index that a merge has used up. The record of all parts gives
/// zero as their first page.
fn used_up(record: &[u8]) -> Option<Vec<i64>> {
    // Four bytes about the settings come first.
    let mut rest = record.get(4..)?;
    let mut next = || {
        let (value, after) = number(rest)?;
        rest = after;
        Some(value)
    };
    let levels = next()?;
    let (_parts, _pages_written) = (next()?, next()?);
    let mut found = Vec::new();
    for _ in 0..levels {
        let _being_merged = next()?;
        for _ in 0..next()? {
            let (part, first_page, _last_page) = (next()?, next()?, next()?);
            if first_page == 0 {
                found.push(i64::try_from(part).ok()?);
            }
        }
    }
    Some(found)
}

/// The first word that begins on a page of the index. The page says where its words
/// end, and there follows where the first one begins.
fn first_word(page: &[u8]) -> Option<&[u8]> {
    let end = usize::from(u16::from_be_bytes(page.get(2..4)?.try_into().ok()?));
    let (start, _) = number(page.get(end..)?)?;
    let words = page.get(start..end)?;
    let (length, word) = number(words)?;
    word.get(..length)
}

/// A number as SQLite writes it, seven bits in each byte, and what follows it.
fn number(bytes: &[u8]) -> Option<(usize, &[u8])> {
    let mut value = 0;
    // Longer ones are written differently, but nothing here gets that large.
    for (at, byte) in bytes.iter().enumerate().take(8) {
        value = value << 7 | usize::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            return Some((value, &bytes[at + 1..]));
        }
    }
    None
}

/// Empties the search index and fills it from the mail that is stored.
fn rebuild_index(tx: &Transaction<'_>) -> Result<()> {
    run(
        tx,
        "INSERT INTO message_fts (message_fts) VALUES ('delete-all')",
        [],
    )?;
    // With more room, FTS5 has far fewer parts to merge.
    index_memory(tx, 32)?;
    run(
        tx,
        "INSERT INTO message_fts (rowid, subject, sender, recipients, body)
         SELECT m.id, m.subject, b.sender, b.recipients, b.text
         FROM messages m JOIN bodies b ON b.message_id = m.id",
        [],
    )?;
    index_memory(tx, USUAL_MEGABYTES)
}

/// How much FTS5 keeps in memory before it writes to its index. This is written down
/// and used from here on, also by the next start.
fn index_memory(tx: &Transaction<'_>, megabytes: i64) -> Result<()> {
    run(
        tx,
        "INSERT INTO message_fts (message_fts, rank) VALUES ('hashsize', ?1)",
        [megabytes * 1024 * 1024],
    )
    .map(drop)
}
