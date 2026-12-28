//! Bringing mail in from the server and following what changed there.

use std::collections::{BTreeSet, HashMap, HashSet};

use rusqlite::{OptionalExtension, Transaction, params};

use super::accounts::{AccountFacts, facts, folder_named};
use super::categories::{Unmatched, all_rules, sort_thread};
use super::placement::{add_placement, placements, update_missing};
use super::queue::{has_queued_change, is_leaving, resolve_waiting};
use super::removal::delete_messages;
use super::threads::refresh_thread;
use super::wipe::clear_unused;
use super::{INBOX, JUNK, SENT, Store, WEEK, collect, exists, first, run};
use crate::error::Result;
use crate::model::{FlagState, IncomingMessage, Millis, ThreadId};
use crate::sanitize::html_to_text;
use crate::sorter::is_automated;
use crate::text::{email_key, match_key, normalise_id, safe_filename, searchable, snippet};

/// Long reference chains add nothing to threading and cost index space.
const MAX_REFERENCES: usize = 50;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IngestReport {
    /// Threads that gained mail in the inbox which was not there before.
    pub new_inbox_threads: Vec<ThreadId>,
    /// Messages stored for the first time.
    pub inserted: u32,
}

#[derive(Default)]
struct Batch {
    accounts: HashMap<String, AccountFacts>,
    folders: HashMap<(String, String), (i64, i64)>,
    touched: BTreeSet<ThreadId>,
    new_inbox: BTreeSet<ThreadId>,
    /// People the user wrote to in this batch. That is new evidence for
    /// sorting mail that arrived from them earlier.
    written_to: BTreeSet<String>,
    inserted: u32,
}

struct Known {
    id: i64,
    thread: ThreadId,
    seen: bool,
    flagged: bool,
}

pub(super) fn ingest_batch(
    tx: &Transaction<'_>,
    messages: &[IncomingMessage],
    now: Millis,
) -> Result<IngestReport> {
    let mut batch = Batch::default();
    forget_missing(tx, now)?;
    for message in messages {
        store_message(tx, &mut batch, message, now)?;
    }
    for thread in &batch.touched {
        refresh_thread(tx, *thread)?;
    }
    // Two threads can turn out to be one while a batch is read.
    let mut report = IngestReport {
        inserted: batch.inserted,
        ..IngestReport::default()
    };
    let rules = all_rules(tx)?;
    for thread in &batch.new_inbox {
        if exists(
            tx,
            "SELECT 1 FROM threads WHERE id = ?1 AND in_inbox = 1",
            [thread],
        )? {
            // A reply brings a snoozed conversation back at once.
            run(
                tx,
                "UPDATE threads SET snoozed_until = NULL WHERE id = ?1",
                [thread],
            )?;
            sort_thread(tx, *thread, Unmatched::Keep, &rules)?;
            report.new_inbox_threads.push(*thread);
        }
    }
    for person in &batch.written_to {
        let waiting: Vec<ThreadId> = collect(
            tx,
            "SELECT DISTINCT t.id FROM messages m JOIN threads t ON t.id = m.thread_id
                     WHERE m.from_key = ?1 AND t.in_inbox = 1 AND t.reason_source IS NULL",
            [person],
            |row| Ok(row.get(0)?),
        )?;
        for thread in waiting {
            sort_thread(tx, thread, Unmatched::Keep, &rules)?;
        }
    }
    Ok(report)
}

impl Store {
    /// Stores a batch of messages in one transaction, threads them and sorts
    /// what is new in the inbox.
    pub fn ingest(&self, messages: Vec<IncomingMessage>, now: Millis) -> Result<IngestReport> {
        self.write(|tx| ingest_batch(tx, &messages, now))
    }

    /// Follows read and flagged changes made elsewhere. Messages with a queued
    /// local change keep it.
    pub fn apply_flags(&self, account_id: &str, folder: &str, flags: &[FlagState]) -> Result<()> {
        self.write(|tx| {
            // Nearly all are as they were, so only the others are looked up.
            let stored: Vec<(u32, (i64, bool, bool))> = collect(
                tx,
                "SELECT p.uid, m.id, m.seen, m.flagged FROM folders f
                 JOIN placements p ON p.folder_id = f.id JOIN messages m ON m.id = p.message_id
                 WHERE f.account_id = ?1 AND f.name = ?2 AND p.uid IS NOT NULL",
                [account_id, folder],
                |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?, row.get(3)?))),
            )?;
            let stored: HashMap<_, _> = stored.into_iter().collect();
            let changed: HashSet<i64> = flags
                .iter()
                .filter_map(|flag| {
                    let (id, seen, flagged) = *stored.get(&flag.uid)?;
                    ((seen, flagged) != (flag.seen, flag.flagged)).then_some(id)
                })
                .collect();
            // A message can be in the folder twice. All its copies count, in
            // order, or it would change back and forth at every check.
            let differs = |flag: &&FlagState| {
                stored
                    .get(&flag.uid)
                    .is_some_and(|(id, ..)| changed.contains(id))
            };
            let mut touched = BTreeSet::new();
            for flag in flags.iter().filter(differs) {
                let known = first(
                    tx,
                    "SELECT m.id, m.thread_id, m.seen, m.flagged, m.match_key FROM placements p
                     JOIN folders f ON f.id = p.folder_id JOIN messages m ON m.id = p.message_id
                     WHERE f.account_id = ?1 AND f.name = ?2 AND p.uid = ?3",
                    params![account_id, folder, flag.uid],
                    |row| {
                        let known = Known {
                            id: row.get(0)?,
                            thread: row.get(1)?,
                            seen: row.get(2)?,
                            flagged: row.get(3)?,
                        };
                        Ok((known, row.get::<_, String>(4)?))
                    },
                )?;
                if let Some((known, key)) = known
                    && follow_flags(tx, account_id, &key, &known, flag.seen, flag.flagged)?
                {
                    touched.insert(known.thread);
                }
            }
            touched
                .into_iter()
                .try_for_each(|thread| refresh_thread(tx, thread))
        })
    }

    /// `uids` is every UID the server still has in the folder from `from_uid`
    /// up. Messages missing from it have left the folder.
    pub fn retain_uids(
        &self,
        account_id: &str,
        folder: &str,
        uids: &[u32],
        from_uid: u32,
    ) -> Result<()> {
        self.write(|tx| {
            let Some((folder_id, role)) = first(
                tx,
                "SELECT id, role FROM folders WHERE account_id = ?1 AND name = ?2",
                [account_id, folder],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
            )?
            else {
                return Ok(());
            };
            let on_server: HashSet<u32> = uids.iter().copied().collect();
            let stored: Vec<(i64, i64, u32)> = collect(
                tx,
                "SELECT id, message_id, uid FROM placements WHERE folder_id = ?1 AND uid >= ?2",
                params![folder_id, from_uid],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
            let mut left = BTreeSet::new();
            let mut matched = 0;
            for (placement, message, uid) in stored {
                if on_server.contains(&uid) {
                    matched += 1;
                } else {
                    run(tx, "DELETE FROM placements WHERE id = ?1", [placement])?;
                    left.insert(message);
                }
            }
            // When every message on the server is known by its UID, one stored
            // without a UID is not there, unless a move is still bringing it.
            if from_uid <= 1 && matched == on_server.len() {
                let unplaced: Vec<(i64, i64)> = collect(
                    tx,
                    "SELECT p.id, p.message_id FROM placements p JOIN messages m ON m.id = p.message_id
                     WHERE p.folder_id = ?1 AND p.uid IS NULL AND NOT EXISTS (
                       SELECT 1 FROM remote_ops o WHERE o.account_id = m.account_id
                         AND o.message_key = m.match_key AND o.target_role = ?2)",
                    [folder_id, role],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                for (placement, message) in unplaced {
                    run(tx, "DELETE FROM placements WHERE id = ?1", [placement])?;
                    left.insert(message);
                }
            }
            let mut touched = BTreeSet::new();
            for message in left {
                update_missing(tx, message)?;
                touched.extend(thread_of(tx, message)?);
            }
            for thread in touched {
                refresh_thread(tx, thread)?;
                run(
                    tx,
                    "UPDATE threads SET snoozed_until = NULL WHERE id = ?1 AND in_inbox = 0",
                    [thread],
                )?;
            }
            Ok(())
        })
    }
}

pub(super) fn thread_of(tx: &Transaction<'_>, message: i64) -> Result<Option<ThreadId>> {
    Ok(tx
        .prepare_cached("SELECT thread_id FROM messages WHERE id = ?1")?
        .query_row([message], |row| row.get(0))
        .optional()?)
}

/// Deletes messages that have been in no folder for a week.
fn forget_missing(tx: &Transaction<'_>, now: Millis) -> Result<()> {
    run(
        tx,
        "UPDATE messages SET missing_since = ?1 WHERE missing_since = 0",
        [now],
    )?;
    let threads: Vec<ThreadId> = collect(
        tx,
        "SELECT DISTINCT thread_id FROM messages WHERE missing_since IS NOT NULL AND missing_since < ?1",
        [now - WEEK],
        |row| Ok(row.get(0)?),
    )?;
    if !threads.is_empty() {
        let gone: Vec<i64> = collect(
            tx,
            "SELECT id FROM messages WHERE missing_since IS NOT NULL AND missing_since < ?1",
            [now - WEEK],
            |row| Ok(row.get(0)?),
        )?;
        delete_messages(tx, &gone)?;
        for thread in threads {
            refresh_thread(tx, thread)?;
        }
        clear_unused(tx, None)?;
    }
    Ok(())
}

fn store_message(
    tx: &Transaction<'_>,
    batch: &mut Batch,
    message: &IncomingMessage,
    now: Millis,
) -> Result<()> {
    let account = match batch.accounts.get(&message.account_id) {
        Some(account) => account.clone(),
        None => {
            let account = facts(tx, &message.account_id)?;
            batch
                .accounts
                .insert(message.account_id.clone(), account.clone());
            account
        }
    };
    let folder_key = (message.account_id.clone(), message.folder.clone());
    let (folder, role) = match batch.folders.get(&folder_key) {
        Some(folder) => *folder,
        None => {
            let folder = folder_named(tx, &message.account_id, &message.folder)?;
            batch.folders.insert(folder_key, folder);
            folder
        }
    };

    let key = match_key(message);
    let known = first(
        tx,
        "SELECT id, thread_id, seen, flagged FROM messages WHERE account_id = ?1 AND match_key = ?2",
        [&account.id, &key],
        |row| {
            Ok(Known {
                id: row.get(0)?,
                thread: row.get(1)?,
                seen: row.get(2)?,
                flagged: row.get(3)?,
            })
        },
    )?;
    resolve_waiting(tx, &account.id, folder, &key, message.uid)?;
    let leaving = is_leaving(tx, &account, folder, role, &key, message.uid)?;

    let (id, thread, arrived) = match known {
        Some(known) => {
            let was_in_inbox = placements(tx, known.id)?.iter().any(|p| p.role == INBOX);
            follow_flags(tx, &account.id, &key, &known, message.seen, message.flagged)?;
            if role == SENT && count_as_sent(tx, known.id)? {
                record_written(tx, batch, &account, message, sent_date(message, now))?;
            }
            (known.id, known.thread, !was_in_inbox && !message.seen)
        }
        // Deleted here for good, and the server has not caught up yet.
        None if leaving => return Ok(()),
        None => {
            let (id, thread) = insert_message(tx, batch, &account, role, &key, message, now)?;
            batch.inserted += 1;
            (id, thread, true)
        }
    };
    if !leaving {
        place(tx, batch, id, folder, message.uid)?;
        if role == INBOX && arrived {
            batch.new_inbox.insert(thread);
        }
    }
    update_missing(tx, id)?;
    batch.touched.insert(thread);
    Ok(())
}

/// Records the UID, filling in one that a move left open.
fn place(
    tx: &Transaction<'_>,
    batch: &mut Batch,
    message: i64,
    folder: i64,
    uid: u32,
) -> Result<()> {
    let holder = first(
        tx,
        "SELECT message_id FROM placements WHERE folder_id = ?1 AND uid = ?2",
        params![folder, uid],
        |row| Ok(row.get::<_, i64>(0)?),
    )?;
    if holder == Some(message) {
        return Ok(());
    }
    run(
        tx,
        "DELETE FROM placements WHERE id =
           (SELECT id FROM placements WHERE message_id = ?1 AND folder_id = ?2 AND uid IS NULL LIMIT 1)",
        [message, folder],
    )?;
    add_placement(tx, message, folder, Some(uid))?;
    if let Some(previous) = holder {
        update_missing(tx, previous)?;
        batch.touched.extend(thread_of(tx, previous)?);
    }
    Ok(())
}

fn follow_flags(
    tx: &Transaction<'_>,
    account_id: &str,
    key: &str,
    known: &Known,
    seen: bool,
    flagged: bool,
) -> Result<bool> {
    if (known.seen, known.flagged) == (seen, flagged) || has_queued_change(tx, account_id, key)? {
        return Ok(false);
    }
    run(
        tx,
        "UPDATE messages SET seen = ?2, flagged = ?3 WHERE id = ?1",
        params![known.id, seen, flagged],
    )?;
    Ok(true)
}

fn insert_message(
    tx: &Transaction<'_>,
    batch: &mut Batch,
    account: &AccountFacts,
    role: i64,
    key: &str,
    message: &IncomingMessage,
    now: Millis,
) -> Result<(i64, ThreadId)> {
    let from_key = email_key(&message.from.email);
    let from_self = role == SENT || from_key == account.email_key;
    let text = match &message.html {
        Some(html) if message.text.trim().is_empty() => html_to_text(html).unwrap_or_default(),
        _ => message.text.clone(),
    };
    let date = sent_date(message, now);
    let references = reference_keys(message);
    let thread = thread_for(tx, batch, &account.id, key, &references)?;

    run(
        tx,
        "INSERT INTO messages (account_id, thread_id, match_key, message_id, in_reply_to, refs,
           from_name, from_email, from_key, from_self, recipients_to, recipients_cc, subject, date,
           snippet, seen, flagged, has_html, has_attachments, list_id, list_unsubscribe,
           list_unsubscribe_post, reply_to, counted_sent)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24)",
        params![
            account.id,
            thread,
            key,
            message.message_id,
            message.in_reply_to,
            serde_json::to_string(&message.references)?,
            message
                .from
                .name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty()),
            message.from.email.trim(),
            from_key,
            from_self,
            serde_json::to_string(&message.to)?,
            serde_json::to_string(&message.cc)?,
            message.subject,
            date,
            snippet(&text),
            message.seen,
            message.flagged,
            message.html.is_some(),
            message.attachments.iter().any(|a| !a.inline),
            message.list_id,
            message.list_unsubscribe,
            message.list_unsubscribe_post,
            serde_json::to_string(&message.reply_to)?,
            role == SENT,
        ],
    )?;
    let id = tx.last_insert_rowid();

    let sender = searchable([&message.from]);
    let recipients = searchable(message.to.iter().chain(&message.cc));
    run(
        tx,
        "INSERT INTO bodies (message_id, sender, recipients, text, html) VALUES (?1,?2,?3,?4,?5)",
        params![id, sender, recipients, text, message.html],
    )?;
    run(
        tx,
        "INSERT INTO message_fts (rowid, subject, sender, recipients, body) VALUES (?1,?2,?3,?4,?5)",
        params![id, message.subject, sender, recipients, text],
    )?;
    for reference in &references {
        run(
            tx,
            "INSERT OR IGNORE INTO message_refs (account_id, ref_key, message_id) VALUES (?1,?2,?3)",
            params![account.id, reference, id],
        )?;
    }
    for attachment in &message.attachments {
        run(
            tx,
            "INSERT INTO attachments (message_id, filename, mime_type, size, content_id, inline, data)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![
                id,
                safe_filename(&attachment.filename),
                attachment.mime_type,
                attachment.data.len() as i64,
                attachment.content_id.as_deref().and_then(normalise_id),
                attachment.inline,
                attachment.data,
            ],
        )?;
    }
    if role == SENT {
        record_written(tx, batch, account, message, date)?;
    } else if role != JUNK && !from_self {
        record_sender(tx, account, message, &from_key, date)?;
    }
    Ok((id, thread))
}

/// A sender's clock may be wrong. Mail cannot have arrived after now, and must
/// not sit on top of the inbox for years.
fn sent_date(message: &IncomingMessage, now: Millis) -> Millis {
    if message.date <= 0 {
        now
    } else {
        message.date.min(now)
    }
}

const RECORD_PERSON: &str = "INSERT INTO correspondents (account_id, email, name, sent_count, received_count, bulk, last_date)
    VALUES (?1,?2,?3,?4,?5,?6,?7)
    ON CONFLICT (email, account_id) DO UPDATE SET
      name = COALESCE(excluded.name, name), sent_count = sent_count + excluded.sent_count,
      received_count = received_count + excluded.received_count, bulk = MIN(bulk, excluded.bulk),
      last_date = MAX(last_date, excluded.last_date)";

/// Marks a stored message as counted. False when it already was.
fn count_as_sent(tx: &Transaction<'_>, message: i64) -> Result<bool> {
    let marked = run(
        tx,
        "UPDATE messages SET counted_sent = 1 WHERE id = ?1 AND counted_sent = 0",
        [message],
    )?;
    Ok(marked > 0)
}

/// Remembers who sent this message. Mail that claims to come from the user's
/// own address says nothing about anyone: anybody can write that From line.
fn record_sender(
    tx: &Transaction<'_>,
    account: &AccountFacts,
    message: &IncomingMessage,
    from_key: &str,
    date: Millis,
) -> Result<()> {
    if from_key.contains('@') {
        let bulk = message.list_id.is_some()
            || message.list_unsubscribe.is_some()
            || is_automated(from_key);
        run(
            tx,
            RECORD_PERSON,
            params![account.id, from_key, message.from.name, 0, 1, bulk, date],
        )?;
    }
    Ok(())
}

/// Remembers the people a message in the Sent folder went to. Only that folder
/// is proof that the user wrote it, so it is the only evidence for suggesting
/// an address or for sorting mail from someone as mail from a known person.
fn record_written(
    tx: &Transaction<'_>,
    batch: &mut Batch,
    account: &AccountFacts,
    message: &IncomingMessage,
    date: Millis,
) -> Result<()> {
    let mut written = HashSet::new();
    for person in message.to.iter().chain(&message.cc) {
        let email = email_key(&person.email);
        if email.contains('@') && email != account.email_key && written.insert(email.clone()) {
            run(
                tx,
                RECORD_PERSON,
                params![account.id, email, person.name, 1, 0, false, date],
            )?;
            batch.written_to.insert(email);
        }
    }
    Ok(())
}

/// The messages this one answers, oldest first, as match keys.
fn reference_keys(message: &IncomingMessage) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    let skip = message.references.len().saturating_sub(MAX_REFERENCES);
    for id in message
        .references
        .iter()
        .skip(skip)
        .chain(&message.in_reply_to)
    {
        if let Some(key) = normalise_id(id).map(|id| format!("id:{id}"))
            && !keys.contains(&key)
        {
            keys.push(key);
        }
    }
    keys
}

/// The thread a new message belongs to: that of the closest message it
/// answers, else of a message that answers the same one, else a new thread.
/// Replies that arrived before it join it.
fn thread_for(
    tx: &Transaction<'_>,
    batch: &mut Batch,
    account_id: &str,
    key: &str,
    references: &[String],
) -> Result<ThreadId> {
    let mut found = None;
    for sql in [
        "SELECT thread_id FROM messages WHERE account_id = ?1 AND match_key = ?2",
        "SELECT m.thread_id FROM message_refs r JOIN messages m ON m.id = r.message_id
         WHERE r.account_id = ?1 AND r.ref_key = ?2 ORDER BY m.id LIMIT 1",
    ] {
        for reference in references.iter().rev() {
            if found.is_none() && reference != key {
                found = first(tx, sql, [account_id, reference], |row| Ok(row.get(0)?))?;
            }
        }
    }
    let answers: Vec<ThreadId> = collect(
        tx,
        "SELECT DISTINCT m.thread_id FROM message_refs r JOIN messages m ON m.id = r.message_id
         WHERE r.account_id = ?1 AND r.ref_key = ?2 ORDER BY m.thread_id",
        [account_id, key],
        |row| Ok(row.get(0)?),
    )?;
    let thread = match found.or_else(|| answers.first().copied()) {
        Some(thread) => thread,
        None => {
            run(
                tx,
                "INSERT INTO threads (account_id) VALUES (?1)",
                [account_id],
            )?;
            tx.last_insert_rowid()
        }
    };
    for other in answers.into_iter().filter(|other| *other != thread) {
        merge_threads(tx, batch, thread, other)?;
    }
    Ok(thread)
}

/// Moves a thread's messages into another. The user's own category wins over
/// an automatic one.
fn merge_threads(
    tx: &Transaction<'_>,
    batch: &mut Batch,
    into: ThreadId,
    from: ThreadId,
) -> Result<()> {
    run(
        tx,
        "UPDATE threads SET (category_id, reason_source, reason_text, reason_rule_id) =
           (SELECT category_id, reason_source, reason_text, reason_rule_id FROM threads WHERE id = ?2)
         WHERE id = ?1 AND reason_source IS NOT 'you'
           AND (reason_source IS NULL OR EXISTS
             (SELECT 1 FROM threads WHERE id = ?2 AND reason_source = 'you'))",
        [into, from],
    )?;
    run(
        tx,
        "UPDATE threads SET snoozed_until =
           COALESCE(snoozed_until, (SELECT snoozed_until FROM threads WHERE id = ?2)) WHERE id = ?1",
        [into, from],
    )?;
    run(
        tx,
        "UPDATE messages SET thread_id = ?1 WHERE thread_id = ?2",
        [into, from],
    )?;
    run(tx, "DELETE FROM threads WHERE id = ?1", [from])?;
    batch.touched.remove(&from);
    batch.touched.insert(into);
    if batch.new_inbox.remove(&from) {
        batch.new_inbox.insert(into);
    }
    Ok(())
}
