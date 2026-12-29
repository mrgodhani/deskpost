//! How much an agent may do in any 10 minutes, and how much it may change
//! before the user has looked at the list of what agents did. Counted in the
//! database, apart from that list, so that neither a restart nor clearing the
//! list resets a limit.
//!
//! One limit is read from the list itself: how many of its entries are new
//! since the user last opened it. None of those is dropped, so past the most
//! the list keeps the agents wait for the user.

use rusqlite::{Connection, Transaction, params};
use serde::Serialize;

use super::TEN_MINUTES;
use super::change::MOST as MOST_CHANGED;
use super::log::ENTRIES;
use crate::error::{Result, not_found};
use crate::model::{AgentCounts, AgentId, AgentStop, AgentTool, Millis};
use crate::store::undo::KEEP;
use crate::store::{Store, collect, exists, first, run};

/// Searches in any 10 minutes.
pub(super) const SEARCHES: u32 = 60;
/// Conversations read in any 10 minutes.
pub(super) const READS: u32 = 200;
/// Conversations changed in any 10 minutes, as the sum over accepted calls.
pub(super) const CHANGES: u32 = 500;
/// Drafts written or changed in any 10 minutes.
pub(super) const DRAFTS: u32 = 50;
/// Conversations changed between two visits of the user to the list.
pub(super) const UNREVIEWED: u32 = 2000;

/// The limits as numbers, for the texts that name them to people. They are
/// constants: nothing sets them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentLimits {
    /// The time the next four count over.
    pub minutes: Millis,
    pub searches: u32,
    /// Conversations read.
    pub reads: u32,
    /// Conversations changed.
    pub changes: u32,
    /// Drafts written or changed.
    pub drafts: u32,
    /// Conversations changed between two visits of the user to the list.
    pub changes_before_review: u32,
    /// How long a change can be undone.
    pub undo_hours: Millis,
    /// How many entries the list keeps, and how many that the user has not
    /// seen it may hold before every agent waits for the user.
    pub listed: i64,
}

pub const AGENT_LIMITS: AgentLimits = AgentLimits {
    minutes: TEN_MINUTES / 60_000,
    searches: SEARCHES,
    reads: READS,
    changes: CHANGES,
    drafts: DRAFTS,
    changes_before_review: UNREVIEWED,
    undo_hours: KEEP / 3_600_000,
    listed: ENTRIES,
};

/// What a tool's calls count towards, and how much of it 10 minutes allow.
/// Undo is never held back.
fn counted(tool: AgentTool) -> Option<(&'static str, u32)> {
    match tool {
        AgentTool::Search => Some(("search", SEARCHES)),
        AgentTool::Read => Some(("read", READS)),
        AgentTool::Change => Some(("change", CHANGES)),
        AgentTool::WriteDraft | AgentTool::ChangeDraft => Some(("draft", DRAFTS)),
        AgentTool::Undo => None,
    }
}

/// Finds an entry only when more than `?1` are newer than the user's last look
/// at the list. It walks the list in its own order and no further than that.
pub(super) const UNSEEN: &str = "SELECT 1 FROM agent_log
     WHERE id > (SELECT reviewed FROM agent_access) ORDER BY id LIMIT 1 OFFSET ?1";

/// Whether more entries are new since the list was last opened than it keeps.
/// They are the entries of all agents: the list is one, and one look at it
/// ends the wait for all.
pub(super) fn too_many_new(connection: &Connection) -> Result<bool> {
    exists(connection, UNSEEN, [ENTRIES])
}

fn unreviewed(connection: &Connection, agent: AgentId) -> Result<u32> {
    let sql = "SELECT changed FROM agent_reviews WHERE agent_id = ?1";
    Ok(first(connection, sql, [agent], |row| Ok(row.get(0)?))?.unwrap_or(0))
}

/// Why `amount` more of a tool's work is not accepted now, if it is not. A call
/// is accepted whole or not at all. Callers keep `amount` to what one call may
/// ask for, which is far below every limit.
pub(in crate::store) fn stop(
    connection: &Connection,
    agent: AgentId,
    tool: AgentTool,
    amount: u32,
    now: Millis,
) -> Result<Option<AgentStop>> {
    let Some((kind, limit)) = counted(tool) else {
        return Ok(None);
    };
    // Named first, because waiting does not end them.
    if too_many_new(connection)? {
        return Ok(Some(AgentStop::Review));
    }
    if tool == AgentTool::Change
        && u64::from(unreviewed(connection, agent)?) + u64::from(amount) > u64::from(UNREVIEWED)
    {
        return Ok(Some(AgentStop::Review));
    }
    let recent: Vec<(Millis, u32)> = collect(
        connection,
        "SELECT at, amount FROM agent_counts
         WHERE agent_id = ?1 AND kind = ?2 AND at > ?3 ORDER BY at, id",
        params![agent, kind, now - TEN_MINUTES],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let mut would_be = recent.iter().fold(u64::from(amount), |sum, (_, amount)| {
        sum + u64::from(*amount)
    });
    if would_be <= u64::from(limit) {
        return Ok(None);
    }
    // The time at which enough of the oldest work is 10 minutes old.
    for (at, amount) in recent {
        would_be -= u64::from(amount);
        if would_be <= u64::from(limit) {
            return Ok(Some(AgentStop::Until {
                at: at + TEN_MINUTES,
            }));
        }
    }
    Ok(Some(AgentStop::Until {
        at: now + TEN_MINUTES,
    }))
}

/// Counts `amount` of a tool's work, unless a limit refuses it: then nothing is
/// counted and the answer says why. To be called in the transaction of the work.
pub(in crate::store) fn count(
    tx: &Transaction<'_>,
    agent: AgentId,
    tool: AgentTool,
    amount: u32,
    now: Millis,
) -> Result<Option<AgentStop>> {
    if !exists(tx, "SELECT 1 FROM agents WHERE id = ?1", [agent])? {
        return Err(not_found("agent"));
    }
    if let Some(stop) = stop(tx, agent, tool, amount, now)? {
        return Ok(Some(stop));
    }
    let Some((kind, _)) = counted(tool) else {
        return Ok(None);
    };
    if amount == 0 {
        return Ok(None);
    }
    // What is 10 minutes old counts no more, for any agent.
    run(
        tx,
        "DELETE FROM agent_counts WHERE at <= ?1",
        [now - TEN_MINUTES],
    )?;
    run(
        tx,
        "INSERT INTO agent_counts (agent_id, kind, at, amount) VALUES (?1, ?2, ?3, ?4)",
        params![agent, kind, now, amount],
    )?;
    if tool == AgentTool::Change {
        run(
            tx,
            "INSERT INTO agent_reviews (agent_id, changed) VALUES (?1, ?2)
             ON CONFLICT (agent_id) DO UPDATE SET changed = changed + excluded.changed",
            params![agent, amount],
        )?;
    }
    Ok(None)
}

impl Store {
    /// Why a limit would not accept `amount` more of a tool's work from the
    /// agent now, if it would not. Counts nothing.
    pub fn agent_stop(
        &self,
        id: AgentId,
        tool: AgentTool,
        amount: u32,
        now: Millis,
    ) -> Result<Option<AgentStop>> {
        self.read(|c| stop(c, id, tool, amount, now))
    }

    /// Why the largest change one call can ask for would not be accepted from
    /// the agent now, if it would not. That is what the settings show: an
    /// agent is refused a call that would pass a limit, so it can be held
    /// back while a smaller change would still pass. A time is the one from
    /// which a change of any size is accepted. Counts nothing.
    pub fn agent_changes_stop(&self, id: AgentId, now: Millis) -> Result<Option<AgentStop>> {
        let most = u32::try_from(MOST_CHANGED).unwrap_or(u32::MAX);
        self.read(|c| stop(c, id, AgentTool::Change, most, now))
    }

    /// Whether every agent waits for the user's look at the list of what
    /// agents did: it holds more entries that are new since it was last opened
    /// than it keeps, and none of them may go. Then no search, read, change or draft
    /// is accepted.
    pub fn agents_wait_for_review(&self) -> Result<bool> {
        self.read(too_many_new)
    }

    /// Counts `amount` of a tool's work towards the agent's limits: one for a
    /// search, a read or a draft, and the number of conversations for a change.
    /// When a limit refuses it, nothing is counted and the answer says why.
    pub fn count_agent_work(
        &self,
        id: AgentId,
        tool: AgentTool,
        amount: u32,
        now: Millis,
    ) -> Result<Option<AgentStop>> {
        self.write(|tx| count(tx, id, tool, amount, now))
    }

    /// What counts towards the agent's limits now.
    pub fn agent_counts(&self, id: AgentId, now: Millis) -> Result<AgentCounts> {
        self.read(|c| {
            let mut counts = AgentCounts {
                changes_since_review: unreviewed(c, id)?,
                ..AgentCounts::default()
            };
            let recent: Vec<(String, u32)> = collect(
                c,
                "SELECT kind, SUM(amount) FROM agent_counts
                 WHERE agent_id = ?1 AND at > ?2 GROUP BY kind",
                params![id, now - TEN_MINUTES],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            for (kind, sum) in recent {
                match kind.as_str() {
                    "search" => counts.searches = sum,
                    "read" => counts.reads = sum,
                    "change" => counts.changes = sum,
                    _ => counts.drafts = sum,
                }
            }
            Ok(counts)
        })
    }

    /// The user has opened the list of what agents did: every agent may work
    /// and change mail again, as far as 10 minutes allow, and what the list
    /// holds now is no news any more and may make room. All of it counts as
    /// seen from here on, whatever part of the list is shown.
    pub fn agents_reviewed(&self) -> Result<()> {
        self.write(|tx| {
            run(tx, "DELETE FROM agent_reviews", [])?;
            // An entry's number is never given twice, so an emptied list
            // leaves the note where it is.
            let sql = "UPDATE agent_access
                 SET reviewed = max(reviewed, (SELECT COALESCE(MAX(id), 0) FROM agent_log))";
            run(tx, sql, []).map(drop)
        })
    }
}
