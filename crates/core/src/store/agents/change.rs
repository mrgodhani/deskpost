//! An agent's changes to conversations, and taking a change back. Each is one
//! write transaction: the agent's level in every account, every conversation,
//! the limits, the work through the code the window uses, and the entry in
//! the list. So nothing is changed that is not listed, and a call that is
//! refused changes nothing.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, Transaction, params};

use super::{level, limits, log, name_of};
use crate::error::Result;
use crate::model::{
    AccountId, AgentAction, AgentChange, AgentChanged, AgentId, AgentLevel, AgentRefusal,
    AgentRefused, AgentTool, AgentUndo, Millis, NewAgentLogEntry, ThreadAction, ThreadId,
};
use crate::store::categories::category_exists;
use crate::store::undo::KEEP;
use crate::store::{Store, actions, collect, first, undo};

/// The most conversations one call may change.
pub(super) const MOST: usize = 50;

/// A conversation is out of an agent's reach while it is in Junk, lets
/// someone in or was not looked at yet.
pub(super) const OUT_OF_REACH: &str = "in_junk = 1 OR lets_someone_in IS NOT 0";

pub(super) fn refusal(why: AgentRefused, accounts: Vec<AccountId>) -> AgentRefusal {
    AgentRefusal { why, accounts }
}

/// Whether the ids an agent sent are of this mailbox.
pub(super) fn current(connection: &Connection, mark: &str) -> Result<bool> {
    let sql = "SELECT lower(hex(mark)) FROM agent_access";
    let stored: String = connection.query_row(sql, [], |row| row.get(0))?;
    Ok(stored == mark)
}

/// The accounts among these in which the agent may not organise now.
fn below(
    connection: &Connection,
    agent: AgentId,
    accounts: &[AccountId],
) -> Result<Vec<AccountId>> {
    let mut below = Vec::new();
    for account in accounts {
        if level(connection, agent, account)? < AgentLevel::Organise {
            below.push(account.clone());
        }
    }
    Ok(below)
}

/// What the window's code is asked for. Putting in a category never learns.
fn as_the_window(action: &AgentAction) -> ThreadAction {
    match action {
        AgentAction::MarkRead => ThreadAction::MarkRead,
        AgentAction::MarkUnread => ThreadAction::MarkUnread,
        AgentAction::Favourite => ThreadAction::Favourite,
        AgentAction::Unfavourite => ThreadAction::Unfavourite,
        AgentAction::Archive => ThreadAction::Archive,
        AgentAction::MoveToInbox => ThreadAction::MoveToInbox,
        AgentAction::Trash => ThreadAction::Delete,
        AgentAction::Snooze { until } => ThreadAction::Snooze { until: *until },
        AgentAction::Unsnooze => ThreadAction::Unsnooze,
        AgentAction::Categorize { category_id } => ThreadAction::Categorize {
            category_id: Some(category_id.clone()),
            learn: false,
        },
    }
}

/// An entry for each account, with the conversations among `threads` that
/// are in it.
fn entries(
    accounts: impl IntoIterator<Item = AccountId>,
    threads: &[(ThreadId, AccountId)],
) -> Vec<NewAgentLogEntry> {
    let entry = |account_id: AccountId| NewAgentLogEntry {
        threads: threads
            .iter()
            .filter(|(_, account)| *account == account_id)
            .map(|(thread, _)| *thread)
            .collect(),
        account_id,
        ..NewAgentLogEntry::default()
    };
    accounts.into_iter().map(entry).collect()
}

fn apply(
    tx: &Transaction<'_>,
    agent: AgentId,
    change: &AgentChange,
    now: Millis,
) -> Result<AgentChanged> {
    let name = name_of(tx, agent)?;
    let refused = |why, accounts| Ok(AgentChanged::Refused(refusal(why, accounts)));
    if change.threads.is_empty() || change.threads.len() > MOST {
        return refused(AgentRefused::TooMany, Vec::new());
    }
    if !current(tx, &change.mark)? {
        return refused(AgentRefused::Conversation, Vec::new());
    }

    // Every conversation, before the first change.
    let ids: BTreeSet<ThreadId> = change.threads.iter().copied().collect();
    let mut levels: BTreeMap<AccountId, AgentLevel> = BTreeMap::new();
    let mut homes: BTreeMap<ThreadId, AccountId> = BTreeMap::new();
    let mut available = true;
    let mut in_inbox = false;
    for id in &ids {
        let sql = format!("SELECT account_id, in_inbox, {OUT_OF_REACH} FROM threads WHERE id = ?1");
        let found = first(tx, &sql, [id], |row| {
            Ok((
                row.get::<_, AccountId>(0)?,
                row.get::<_, bool>(1)?,
                row.get::<_, bool>(2)?,
            ))
        })?;
        let Some((account, inbox, out_of_reach)) = found else {
            available = false;
            continue;
        };
        let level = match levels.get(&account) {
            Some(level) => *level,
            None => {
                let level = level(tx, agent, &account)?;
                levels.insert(account.clone(), level);
                level
            }
        };
        available &= level >= AgentLevel::Read && !out_of_reach;
        in_inbox |= inbox;
        homes.insert(*id, account);
    }
    levels.retain(|_, level| *level >= AgentLevel::Read);
    let accounts = || levels.keys().cloned().collect::<Vec<_>>();
    if !available {
        return refused(AgentRefused::Conversation, accounts());
    }
    let too_low = |(account, level): (&AccountId, &AgentLevel)| {
        (*level < AgentLevel::Organise).then(|| account.clone())
    };
    let too_low: Vec<AccountId> = levels.iter().filter_map(too_low).collect();
    if !too_low.is_empty() {
        return refused(AgentRefused::Access, too_low);
    }
    match &change.action {
        AgentAction::Snooze { until } if *until <= now => {
            return refused(AgentRefused::SnoozePassed, accounts());
        }
        AgentAction::Snooze { .. } if !in_inbox => {
            return refused(AgentRefused::NotInInbox, accounts());
        }
        AgentAction::Categorize { category_id } if !category_exists(tx, category_id)? => {
            return refused(AgentRefused::Category, accounts());
        }
        _ => {}
    }
    let amount = u32::try_from(ids.len()).unwrap_or(u32::MAX);
    if let Some(stop) = limits::count(tx, agent, AgentTool::Change, amount, now)? {
        return refused(AgentRefused::Stopped(stop), accounts());
    }

    let action = as_the_window(&change.action);
    let ids: Vec<ThreadId> = ids.into_iter().collect();
    let reason = format!("{name} put it here");
    let done = actions::apply(tx, &ids, &action, &reason, now)?;
    let changed: Vec<(ThreadId, AccountId)> = done
        .threads
        .iter()
        .filter_map(|id| Some((*id, homes.get(id)?.clone())))
        .collect();
    let mut entries = entries(accounts(), &changed);
    for entry in &mut entries {
        entry.change = Some(action.clone());
        entry.undo_token.clone_from(&done.undo_token);
    }
    let call = log::write(tx, agent, AgentTool::Change, now, &entries)?;
    Ok(AgentChanged::Changed {
        change: call,
        threads: done.threads,
    })
}

/// Takes a listed change back: for the agent `by`, which may only undo what
/// it changed itself and only while it may organise in every account of the
/// change, or for the user when `by` is nothing.
fn undo_change(
    tx: &Transaction<'_>,
    by: Option<AgentId>,
    change: i64,
    now: Millis,
) -> Result<AgentUndo> {
    let refused = |why, accounts| Ok(AgentUndo::Refused(refusal(why, accounts)));
    let listed: Vec<(AgentId, AccountId, Millis, Option<String>, bool)> = collect(
        tx,
        "SELECT agent_id, account_id, at, undo_token, undone_at IS NOT NULL FROM agent_log
         WHERE call_id = ?1 AND tool = 'change' AND refusal IS NULL ORDER BY id",
        [change],
        |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        },
    )?;
    let Some((maker, _, at, token, undone)) = listed.first().cloned() else {
        return refused(AgentRefused::Change, Vec::new());
    };
    if by.is_some_and(|by| by != maker) {
        return refused(AgentRefused::Change, Vec::new());
    }
    let accounts: Vec<AccountId> = listed.into_iter().map(|entry| entry.1).collect();
    // The user's own undo asks nothing of the agent, which may be gone.
    if by.is_some() {
        let too_low = below(tx, maker, &accounts)?;
        if !too_low.is_empty() {
            return refused(AgentRefused::Access, too_low);
        }
    }
    // The store's own undo does not look at the age.
    if at < now - KEEP {
        return refused(AgentRefused::TooOld, accounts);
    }
    // For the user that is the end of it, and the list says so from now on.
    // For an agent the rest may only be out of its reach.
    let nothing_left = |accounts| {
        if by.is_none() {
            log::settle(tx, change, now)?;
        }
        refused(AgentRefused::NothingToPutBack, accounts)
    };
    let Some(token) = token.filter(|_| !undone) else {
        return nothing_left(accounts);
    };
    // What is left of the change: the conversations whose same property was
    // not changed again. An agent's undo passes over what is out of its reach,
    // and leaves that for the user to put back.
    let sql = format!(
        "SELECT t.id, t.account_id FROM undo_threads u JOIN threads t ON t.id = u.thread_id
         WHERE u.token = ?1 AND (?2 OR NOT ({OUT_OF_REACH})) ORDER BY t.id"
    );
    let back: Vec<(ThreadId, AccountId)> =
        collect(tx, &sql, params![token, by.is_none()], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
    if back.is_empty() {
        return nothing_left(accounts);
    }
    let threads: Vec<ThreadId> = back.iter().map(|(thread, _)| *thread).collect();
    undo::undo_of(tx, &token, Some(&threads), now)?;

    let entries = entries(accounts, &back);
    let counts: Vec<(AccountId, u32)> = entries
        .iter()
        .map(|entry| {
            let count = u32::try_from(entry.threads.len()).unwrap_or(u32::MAX);
            (entry.account_id.clone(), count)
        })
        .collect();
    log::undone(tx, &token, by, now, &counts)?;
    if let Some(agent) = by {
        log::write(tx, agent, AgentTool::Undo, now, &entries)?;
    }
    Ok(AgentUndo::PutBack {
        count: u32::try_from(back.len()).unwrap_or(u32::MAX),
    })
}

impl Store {
    /// Changes conversations for an agent as the window would, and lists the
    /// change. It is refused whole, before the first change, unless the agent
    /// may organise in every account it touches, every conversation is within
    /// its reach and the limits allow all of it. A category is stored as the
    /// user's own choice, with the agent named as the reason, and never sorts
    /// future mail.
    pub fn agent_apply(
        &self,
        id: AgentId,
        change: &AgentChange,
        now: Millis,
    ) -> Result<AgentChanged> {
        self.write(|tx| apply(tx, id, change, now))
    }

    /// Takes back a change the agent made itself, within 24 hours, and lists
    /// that. `change` is what `agent_apply` gave, `mark` the mark of the
    /// mailbox it came with. Conversations whose same property was changed
    /// again stay as they are. So do those that are now in Junk, let someone
    /// in or were not looked at yet: the change stays open for them, and the
    /// user can put them back from the list. It needs the level a change
    /// needs, now, in every account of the change, and no limit holds it back.
    pub fn agent_undo(
        &self,
        id: AgentId,
        mark: &str,
        change: i64,
        now: Millis,
    ) -> Result<AgentUndo> {
        self.write(|tx| {
            name_of(tx, id)?;
            if !current(tx, mark)? {
                let unknown = refusal(AgentRefused::Change, Vec::new());
                return Ok(AgentUndo::Refused(unknown));
            }
            undo_change(tx, Some(id), change, now)
        })
    }

    /// Takes back a change of an agent for the user, from the list of what
    /// agents did, within 24 hours. It is the user's own undo, so it does not
    /// depend on the agent: it works whatever the agent may do now, when the
    /// agent is paused or was removed, and when agents are switched off. It
    /// also puts back what the agent's own undo had to pass over. When it
    /// finds nothing left to put back, the change is kept as undone with what
    /// was put back before, which may be nothing.
    pub fn undo_agent_change(&self, change: i64, now: Millis) -> Result<AgentUndo> {
        self.write(|tx| undo_change(tx, None, change, now))
    }
}
