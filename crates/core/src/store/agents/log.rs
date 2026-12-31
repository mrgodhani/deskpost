//! The list of what agents did: one entry per account for each search, read,
//! change, undo, draft and refusal. A refusal that names no account the agent
//! may use has one entry without an account. The list holds no text that was
//! handed over, since the mail is in the database.

use rusqlite::{Connection, Row, Transaction, params};

use super::limits::too_many_new;
use super::{TEN_MINUTES, name_of};
use crate::error::{Result, not_found};
use crate::model::{
    AccountId, AgentId, AgentLogEntry, AgentLogResult, AgentLogThread, AgentNews, AgentTool,
    AgentUndone, AppError, Millis, NewAgentLogEntry, ThreadId,
};
use crate::store::undo::KEEP;
use crate::store::wipe::clear_unused;
use crate::store::{Store, collect, enum_from, enum_text, exists, first, run};

/// How many entries the list keeps. Past that the oldest go, but for changes
/// that can still be undone and for what is new since the list was last
/// opened. It is also how many new entries the agents may leave before they
/// wait for the user.
pub(super) const ENTRIES: i64 = 10_000;

/// The tables of the list.
const LOG: Option<&[&str]> = Some(&["agent_log", "agent_log_threads"]);

const ENTRY: &str =
    "SELECT id, call_id, at, agent_id, agent_name, account_id, tool, query, filters,
       returned, replaced, change, undo_token, undone_at, undone_by, undone_count, refusal, times,
       undone_by_agent
     FROM agent_log";

fn has_account(connection: &Connection, account_id: &str) -> Result<()> {
    if !exists(
        connection,
        "SELECT 1 FROM accounts WHERE id = ?1",
        [account_id],
    )? {
        return Err(not_found("account"));
    }
    Ok(())
}

/// The entries of a call are joined by the id of its first one.
fn first_of_its_call(tx: &Transaction<'_>, id: i64) -> Result<()> {
    run(tx, "UPDATE agent_log SET call_id = ?1 WHERE id = ?1", [id]).map(drop)
}

/// Deletes the oldest entries past the most the list keeps, `?2`, that may
/// go. They are found in the list's own order, from the oldest up to the last
/// one that counts as seen, so nothing is sorted and nothing newer is read:
/// the two ends are one bound, or the new entries would be read to be passed.
/// "Seen" is a marker and no look: opening the list counts every entry up to
/// then as seen, whatever part of it was shown.
pub(super) const OLDEST_SEEN: &str = "DELETE FROM agent_log WHERE id IN (
       SELECT id FROM agent_log
       WHERE id < min(?3, (SELECT reviewed FROM agent_access) + 1)
         AND (undo_token IS NULL OR undone_at IS NOT NULL OR at < ?1)
       ORDER BY id
       LIMIT max((SELECT COUNT(*) FROM agent_log) - ?2, 0))";

/// Drops the oldest entries past the most the list keeps, but never one that
/// is new since the list was last opened. A change stays as well while its
/// Undo is offered: until it is undone or a day old. So does what the call
/// has just written, from its entry `first` on. When nothing older may go,
/// the list is longer for a while; the limits stop the agents once more
/// entries are new than the list keeps.
fn drop_oldest(tx: &Transaction<'_>, now: Millis, first: i64) -> Result<()> {
    run(tx, OLDEST_SEEN, params![now - KEEP, ENTRIES, first]).map(drop)
}

/// Lists what a call did, with an entry for each account it touched, and gives
/// the call's id. To be called in the transaction of the work, so that nothing
/// is done that is not listed. The subjects are taken as they are now.
pub(in crate::store) fn write(
    tx: &Transaction<'_>,
    agent: AgentId,
    tool: AgentTool,
    now: Millis,
    entries: &[NewAgentLogEntry],
) -> Result<i64> {
    let name = name_of(tx, agent)?;
    let tool = enum_text(&tool)?;
    let mut call = None;
    for entry in entries {
        has_account(tx, &entry.account_id)?;
        let change = entry.change.as_ref().map(serde_json::to_string);
        run(
            tx,
            "INSERT INTO agent_log (call_id, at, agent_id, agent_name, account_id, tool, query,
               filters, change, undo_token)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                call.unwrap_or(0),
                now,
                agent,
                name,
                entry.account_id,
                tool,
                entry.query,
                entry.filters,
                change.transpose()?,
                entry.undo_token,
            ],
        )?;
        let id = tx.last_insert_rowid();
        if call.is_none() {
            first_of_its_call(tx, id)?;
            call = Some(id);
        }
        for (position, thread) in entry.threads.iter().enumerate() {
            let subject: String = first(
                tx,
                "SELECT subject FROM threads WHERE id = ?1 AND account_id = ?2",
                params![thread, entry.account_id],
                |row| Ok(row.get(0)?),
            )?
            .ok_or_else(|| not_found("conversation"))?;
            run(
                tx,
                "INSERT INTO agent_log_threads (entry_id, position, thread_id, subject)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    id,
                    i64::try_from(position).unwrap_or(i64::MAX),
                    thread,
                    subject
                ],
            )?;
        }
    }
    let Some(call) = call else {
        return Err(AppError::new(
            "agent_log",
            "Sortwren could not list what the agent asked for, so it did not do it. Nothing was changed.",
        ));
    };
    drop_oldest(tx, now, call)?;
    Ok(call)
}

/// Lists that a call was refused, and why: in an account, or in none when the
/// call names no account the agent may use. Refusals of one kind, which is the
/// same agent, account, tool and reason, share an entry for 10 minutes from
/// the first of them.
///
/// While the agents wait for the list to be opened, none of its new entries
/// may go, and an agent that asks again must not make it longer each time.
/// So then a refusal is counted on the newest entry of its kind whatever its
/// age, and the list grows by no more than one entry for each kind.
pub(in crate::store) fn refuse(
    tx: &Transaction<'_>,
    agent: AgentId,
    tool: AgentTool,
    account_id: Option<&str>,
    reason: &str,
    now: Millis,
) -> Result<()> {
    let name = name_of(tx, agent)?;
    if let Some(account_id) = account_id {
        has_account(tx, account_id)?;
    }
    let tool = enum_text(&tool)?;
    let since = if too_many_new(tx)? {
        Millis::MIN
    } else {
        now - TEN_MINUTES
    };
    let folded = run(
        tx,
        "UPDATE agent_log SET times = min(times + 1, 4294967295) WHERE id = (
           SELECT id FROM agent_log
           WHERE agent_id = ?1 AND at > ?5 AND refusal = ?4 AND account_id IS ?2 AND tool = ?3
           ORDER BY id DESC LIMIT 1)",
        params![agent, account_id, tool, reason, since],
    )?;
    if folded > 0 {
        return Ok(());
    }
    run(
        tx,
        "INSERT INTO agent_log (call_id, at, agent_id, agent_name, account_id, tool, refusal)
         VALUES (0, ?1, ?2, ?3, ?4, ?5, ?6)",
        params![now, agent, name, account_id, tool, reason],
    )?;
    let id = tx.last_insert_rowid();
    first_of_its_call(tx, id)?;
    drop_oldest(tx, now, id)
}

/// Notes on the entries of a change what was put back: by an agent, or by the
/// user when `by` is nothing, and for how many conversations in each account.
/// That adds to what was put back before. The change is undone, in every
/// account, once nothing of it is left to put back.
pub(in crate::store) fn undone(
    tx: &Transaction<'_>,
    undo_token: &str,
    by: Option<AgentId>,
    now: Millis,
    counts: &[(AccountId, u32)],
) -> Result<()> {
    let by = by.map(|agent| name_of(tx, agent)).transpose()?;
    let known = "SELECT 1 FROM agent_log WHERE undo_token = ?1";
    if !exists(tx, known, [undo_token])? {
        return Err(not_found("change"));
    }
    for (account_id, count) in counts {
        let by_agent = if by.is_some() { *count } else { 0 };
        run(
            tx,
            "UPDATE agent_log SET undone_by = coalesce(?3, undone_by),
               undone_count = coalesce(undone_count, 0) + ?4,
               undone_by_agent = coalesce(undone_by_agent, 0) + ?5
             WHERE undo_token = ?1 AND account_id = ?2",
            params![undo_token, account_id, by, count, by_agent],
        )?;
    }
    let left = "SELECT 1 FROM undo_threads WHERE token = ?1";
    if exists(tx, left, [undo_token])? {
        return Ok(());
    }
    run(
        tx,
        "UPDATE agent_log SET undone_at = ?2 WHERE undo_token = ?1 AND undone_count IS NOT NULL",
        params![undo_token, now],
    )
    .map(drop)
}

/// Keeps a change as settled of which the user's Undo found nothing left to
/// put back: the mail has changed since. What was put back before stays
/// counted, and the list does not offer Undo for it again.
pub(in crate::store) fn settle(tx: &Transaction<'_>, call: i64, now: Millis) -> Result<()> {
    run(
        tx,
        "UPDATE agent_log SET undone_at = ?2, undone_count = coalesce(undone_count, 0)
         WHERE call_id = ?1 AND tool = 'change' AND refusal IS NULL AND undone_at IS NULL",
        params![call, now],
    )
    .map(drop)
}

/// Adds to the entries of a call what can be told only when the answer is
/// ready to leave. Fails when an entry is gone.
fn finish(tx: &Transaction<'_>, call: i64, results: &[AgentLogResult]) -> Result<()> {
    for result in results {
        let finished = run(
            tx,
            "UPDATE agent_log SET returned = ?3, replaced = ?4
             WHERE call_id = ?1 AND account_id = ?2",
            params![call, result.account_id, result.returned, result.replaced],
        )?;
        if finished == 0 {
            return Err(not_found("entry"));
        }
    }
    Ok(())
}

fn read_entry(connection: &Connection, row: &Row<'_>) -> Result<AgentLogEntry> {
    let id: i64 = row.get(0)?;
    let threads = collect(
        connection,
        "SELECT thread_id, subject FROM agent_log_threads WHERE entry_id = ?1 ORDER BY position",
        [id],
        |row| {
            Ok(AgentLogThread {
                thread_id: row.get(0)?,
                subject: row.get(1)?,
            })
        },
    )?;
    let change: Option<String> = row.get(11)?;
    let undone_at: Option<Millis> = row.get(13)?;
    let undone = match undone_at {
        Some(at) => Some(AgentUndone {
            at,
            by: row.get(14)?,
            count: row.get::<_, Option<u32>>(15)?.unwrap_or(0),
            by_agent: row.get::<_, Option<u32>>(18)?.unwrap_or(0),
        }),
        None => None,
    };
    Ok(AgentLogEntry {
        id,
        call: row.get(1)?,
        at: row.get(2)?,
        agent_id: row.get(3)?,
        agent_name: row.get(4)?,
        account_id: row.get(5)?,
        tool: enum_from(row.get(6)?)?,
        threads,
        query: row.get(7)?,
        filters: row.get(8)?,
        returned: row.get(9)?,
        replaced: row.get(10)?,
        change: change.as_deref().map(serde_json::from_str).transpose()?,
        undo_token: row.get(12)?,
        undone,
        refusal: row.get(16)?,
        times: row.get(17)?,
    })
}

impl Store {
    /// Lists what a call of the agent did, with an entry for each account it
    /// touched, and gives the call's id. The agent's name is the one the user
    /// gave it.
    pub fn log_agent_call(
        &self,
        id: AgentId,
        tool: AgentTool,
        now: Millis,
        entries: &[NewAgentLogEntry],
    ) -> Result<i64> {
        self.write(|tx| write(tx, id, tool, now, entries))
    }

    /// Lists that a call of the agent was refused, and why: in an account, or
    /// in none when the call names no account the agent may use. Refusals of
    /// one kind share an entry for 10 minutes, which counts them, and for as
    /// long as the agents wait for the list to be opened.
    pub fn log_agent_refusal(
        &self,
        id: AgentId,
        tool: AgentTool,
        account_id: Option<&str>,
        reason: &str,
        now: Millis,
    ) -> Result<()> {
        self.write(|tx| refuse(tx, id, tool, account_id, reason, now))
    }

    /// Adds to the entries of a call how much was returned and how many details
    /// were replaced. This is the last step before an answer leaves, so it
    /// fails when an entry is gone: nothing is handed over that is not listed.
    pub fn finish_agent_log(&self, call: i64, results: &[AgentLogResult]) -> Result<()> {
        self.write(|tx| finish(tx, call, results))
    }

    /// As `finish_agent_log`, for a search: of the page it found, only what
    /// fits in the answer leaves. `given` are the conversations that do, and
    /// in the same write the entries of the call let go of every other one,
    /// so the list names what the agent was given, not what was found. What
    /// did not fit is listed with the page that gives it.
    pub fn finish_agent_search(
        &self,
        call: i64,
        results: &[AgentLogResult],
        given: &[ThreadId],
    ) -> Result<()> {
        let given = serde_json::to_string(given)?;
        self.write(|tx| {
            run(
                tx,
                "DELETE FROM agent_log_threads
                 WHERE entry_id IN (SELECT id FROM agent_log WHERE call_id = ?1)
                   AND thread_id NOT IN (SELECT value FROM json_each(?2))",
                params![call, given],
            )?;
            finish(tx, call, results)
        })
    }

    /// Notes on a listed change what was put back: by an agent, or by the user
    /// when `by` is nothing, and for how many conversations in each account.
    /// The change is undone once nothing of it is left to put back.
    pub fn agent_change_undone(
        &self,
        undo_token: &str,
        by: Option<AgentId>,
        now: Millis,
        counts: &[(AccountId, u32)],
    ) -> Result<()> {
        self.write(|tx| undone(tx, undo_token, by, now, counts))
    }

    /// What agents did, the newest entries first, or those older than the
    /// entry `before`.
    pub fn agent_log(&self, before: Option<i64>, limit: u32) -> Result<Vec<AgentLogEntry>> {
        self.read(|c| {
            let sql = format!("{ENTRY} WHERE ?1 IS NULL OR id < ?1 ORDER BY id DESC LIMIT ?2");
            collect(c, &sql, params![before, limit], |row| read_entry(c, row))
        })
    }

    /// The entries of one call, an entry for each account it touched, in the
    /// order they were written. None when the call is not listed.
    pub fn agent_log_call(&self, call: i64) -> Result<Vec<AgentLogEntry>> {
        self.read(|c| {
            let sql = format!("{ENTRY} WHERE call_id = ?1 ORDER BY id");
            collect(c, &sql, [call], |row| read_entry(c, row))
        })
    }

    /// What agents read and changed since the user last opened the list, as
    /// the list holds it: a refusal is neither, and an emptied list has no
    /// news. Nor is a read whose answer never left: it is listed before the
    /// answer is made, and handed nothing over.
    pub fn agent_news(&self) -> Result<AgentNews> {
        const SINCE: &str = "FROM agent_log l JOIN agent_log_threads t ON t.entry_id = l.id
             WHERE l.id > (SELECT reviewed FROM agent_access) AND l.refusal IS NULL
               AND (l.tool <> 'read' OR l.returned IS NOT NULL)";
        self.read(|c| {
            let count = |tool: &str| -> Result<u32> {
                let sql = format!("SELECT COUNT(DISTINCT t.thread_id) {SINCE} AND l.tool = ?1");
                Ok(first(c, &sql, [tool], |row| Ok(row.get(0)?))?.unwrap_or(0))
            };
            let both = "AND l.tool IN ('read', 'change')";
            let sql = format!("SELECT COUNT(DISTINCT l.agent_id) {SINCE} {both}");
            let agents: u32 = first(c, &sql, [], |row| Ok(row.get(0)?))?.unwrap_or(0);
            let sql = format!("SELECT l.agent_name {SINCE} {both} ORDER BY l.id DESC LIMIT 1");
            let name = if agents == 1 {
                first(c, &sql, [], |row| Ok(row.get(0)?))?
            } else {
                None
            };
            Ok(AgentNews {
                agents,
                name,
                read: count("read")?,
                changed: count("change")?,
            })
        })
    }

    /// Empties the list for all agents. Nothing is undone by it, and what an
    /// agent changed can then no longer be undone from the list. The limits
    /// count on.
    pub fn clear_agent_log(&self) -> Result<()> {
        self.write(|tx| {
            run(tx, "DELETE FROM agent_log", [])?;
            clear_unused(tx, LOG)
        })
    }
}
