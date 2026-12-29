//! Putting things back exactly as they were, here and on the server.

use rusqlite::{Transaction, params};
use serde::{Deserialize, Serialize};

use super::accounts::{AccountFacts, facts, folder_for_role};
use super::actions::{Flag, queue_flag, write_flag};
use super::categories::{RuleChange, category_exists, revert_rule};
use super::placement::{Placement, add_placement, placements, remove_placement, update_missing};
use super::queue::{Target, cancel, enqueue};
use super::threads::refresh_thread;
use super::{ARCHIVE, JUNK, OTHER, Store, TRASH, collect, exists, first, role_from_bit, run};
use crate::error::Result;
use crate::model::{AppError, Millis, RemoteChange, ThreadId};

/// How long a change can be undone.
pub(super) const KEEP: Millis = 24 * 60 * 60 * 1000;

/// The part of a thread an action changes. A newer change to the same part
/// makes an older undo for it void.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Aspect {
    Seen,
    Flagged,
    Place,
    Category,
}

impl Aspect {
    fn key(self) -> &'static str {
        match self {
            Aspect::Seen => "seen",
            Aspect::Flagged => "flagged",
            Aspect::Place => "place",
            Aspect::Category => "category",
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct UndoState {
    aspect: Aspect,
    pub threads: Vec<ThreadUndo>,
    pub rules: Vec<RuleChange>,
}

impl UndoState {
    pub fn new(aspect: Aspect) -> Self {
        Self {
            aspect,
            threads: Vec::new(),
            rules: Vec::new(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct ThreadUndo {
    pub thread: ThreadId,
    pub flags: Vec<FlagState>,
    pub places: Vec<PlaceState>,
    pub ops: Vec<OpRef>,
    pub snooze: Option<SnoozeState>,
    pub category: Option<CategoryState>,
}

impl ThreadUndo {
    pub fn new(thread: ThreadId) -> Self {
        Self {
            thread,
            flags: Vec::new(),
            places: Vec::new(),
            ops: Vec::new(),
            snooze: None,
            category: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.flags.is_empty()
            && self.places.is_empty()
            && self.snooze.is_none()
            && self.category.is_none()
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct FlagState {
    pub message: i64,
    pub value: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct PlaceState {
    message: i64,
    before: Vec<SavedPlace>,
}

#[derive(Debug, Serialize, Deserialize)]
struct SavedPlace {
    folder_id: i64,
    role: i64,
    uid: Option<u32>,
    uid_validity: u32,
}

impl From<(i64, Vec<Placement>)> for PlaceState {
    fn from((message, places): (i64, Vec<Placement>)) -> Self {
        let before = places
            .into_iter()
            .map(|p| SavedPlace {
                folder_id: p.folder_id,
                role: p.role,
                uid: p.uid,
                uid_validity: p.uid_validity,
            })
            .collect();
        Self { message, before }
    }
}

/// A queued change: where the message was, and where it was going.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct OpRef {
    pub id: i64,
    pub message: i64,
    pub folder_id: i64,
    pub uid: Option<u32>,
    pub role: i64,
    pub target: i64,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct SnoozeState {
    pub until: Option<Millis>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct CategoryState {
    pub category_id: Option<String>,
    pub source: Option<String>,
    pub text: Option<String>,
    pub rule_id: Option<i64>,
}

/// Drops undo records nobody will use any more.
pub(super) fn forget_undo(tx: &Transaction<'_>, now: Millis) -> Result<()> {
    run(
        tx,
        "DELETE FROM undo_log WHERE created_at < ?1",
        [now - KEEP],
    )
    .map(drop)
}

pub(super) fn record(
    tx: &Transaction<'_>,
    undo: &UndoState,
    now: Millis,
) -> Result<Option<String>> {
    if undo.threads.is_empty() {
        return Ok(None);
    }
    let token: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |row| row.get(0))?;
    run(
        tx,
        "INSERT INTO undo_log (token, created_at, state) VALUES (?1, ?2, ?3)",
        params![token, now, serde_json::to_string(undo)?],
    )?;
    for thread in &undo.threads {
        run(
            tx,
            "DELETE FROM undo_threads WHERE thread_id = ?1 AND aspect = ?2",
            params![thread.thread, undo.aspect.key()],
        )?;
        run(
            tx,
            "INSERT INTO undo_threads (thread_id, aspect, token) VALUES (?1, ?2, ?3)",
            params![thread.thread, undo.aspect.key(), token],
        )?;
    }
    Ok(Some(token))
}

/// Reverses an action, in the transaction of the caller.
pub(super) fn undo(tx: &Transaction<'_>, token: &str, now: Millis) -> Result<()> {
    undo_of(tx, token, None, now)
}

/// Reverses an action for the threads among `only`, or for all of them. What
/// is passed over can be reversed later with the same token: the record goes,
/// and its rules are taken back, with the last thread of it.
pub(super) fn undo_of(
    tx: &Transaction<'_>,
    token: &str,
    only: Option<&[ThreadId]>,
    now: Millis,
) -> Result<()> {
    let state = first(
        tx,
        "SELECT state FROM undo_log WHERE token = ?1",
        [token],
        |row| Ok(row.get::<_, String>(0)?),
    )?
    .ok_or_else(expired)?;
    let state: UndoState = serde_json::from_str(&state)?;
    let mut current: Vec<ThreadId> = collect(
        tx,
        "SELECT thread_id FROM undo_threads WHERE token = ?1",
        [token],
        |row| Ok(row.get(0)?),
    )?;
    let left = current.len();
    if let Some(only) = only {
        current.retain(|thread| only.contains(thread));
    }
    if current.is_empty() {
        if only.is_none() {
            run(tx, "DELETE FROM undo_log WHERE token = ?1", [token])?;
        }
        return Err(expired());
    }
    for thread in state.threads.iter().filter(|t| current.contains(&t.thread)) {
        restore_thread(tx, state.aspect, thread, now)?;
    }
    if current.len() < left {
        for thread in &current {
            run(
                tx,
                "DELETE FROM undo_threads WHERE token = ?1 AND thread_id = ?2",
                params![token, thread],
            )?;
        }
        return Ok(());
    }
    run(tx, "DELETE FROM undo_log WHERE token = ?1", [token])?;
    for change in state.rules.iter().rev() {
        revert_rule(tx, change)?;
    }
    Ok(())
}

impl Store {
    /// Reverses an action. A token works once. Threads changed again since are
    /// left as they are.
    pub fn undo(&self, token: &str, now: Millis) -> Result<()> {
        self.write(|tx| undo(tx, token, now))
    }
}

fn expired() -> AppError {
    AppError::new(
        "undo_expired",
        "This change can no longer be undone, because it was already undone or the mail has changed since. Nothing was changed.",
    )
}

fn restore_thread(
    tx: &Transaction<'_>,
    aspect: Aspect,
    undo: &ThreadUndo,
    now: Millis,
) -> Result<()> {
    let account: Option<String> = first(
        tx,
        "SELECT account_id FROM threads WHERE id = ?1",
        [undo.thread],
        |row| Ok(row.get(0)?),
    )?;
    let Some(account) = account else {
        return Ok(());
    };
    let account = facts(tx, &account)?;

    let flag = if aspect == Aspect::Seen {
        Flag::Seen
    } else {
        Flag::Flagged
    };
    for state in &undo.flags {
        restore_flag(tx, &account, undo, state, flag, now)?;
    }
    for state in &undo.places {
        restore_places(tx, &account, undo, state, now)?;
    }
    refresh_thread(tx, undo.thread)?;
    if let Some(snooze) = &undo.snooze {
        run(
            tx,
            "UPDATE threads SET snoozed_until = ?2 WHERE id = ?1",
            params![undo.thread, snooze.until],
        )?;
    }
    if let Some(state) = &undo.category {
        // The old category may have been deleted in the meantime.
        let usable = match &state.category_id {
            Some(id) => category_exists(tx, id)?,
            None => true,
        };
        let state = usable.then_some(state);
        run(
            tx,
            "UPDATE threads SET category_id = ?2, reason_source = ?3, reason_text = ?4, reason_rule_id = ?5
             WHERE id = ?1",
            params![
                undo.thread,
                state.and_then(|s| s.category_id.as_deref()),
                state.and_then(|s| s.source.as_deref()),
                state.and_then(|s| s.text.as_deref()),
                state.and_then(|s| s.rule_id),
            ],
        )?;
    }
    Ok(())
}

fn message_key(tx: &Transaction<'_>, message: i64) -> Result<Option<String>> {
    first(
        tx,
        "SELECT match_key FROM messages WHERE id = ?1",
        [message],
        |row| Ok(row.get(0)?),
    )
}

/// Cancels what it can and returns the changes that may have reached the server.
fn cancel_ops<'a>(
    tx: &Transaction<'_>,
    undo: &'a ThreadUndo,
    message: i64,
) -> Result<Vec<&'a OpRef>> {
    let mut sent = Vec::new();
    for op in undo.ops.iter().filter(|op| op.message == message) {
        if !cancel(tx, op.id)? {
            sent.push(op);
        }
    }
    Ok(sent)
}

fn restore_flag(
    tx: &Transaction<'_>,
    account: &AccountFacts,
    undo: &ThreadUndo,
    state: &FlagState,
    flag: Flag,
    now: Millis,
) -> Result<()> {
    let Some(key) = message_key(tx, state.message)? else {
        return Ok(());
    };
    write_flag(tx, state.message, flag, state.value)?;
    if !cancel_ops(tx, undo, state.message)?.is_empty() {
        queue_flag(tx, account, state.message, &key, flag, state.value, now)?;
    }
    Ok(())
}

fn restore_places(
    tx: &Transaction<'_>,
    account: &AccountFacts,
    undo: &ThreadUndo,
    state: &PlaceState,
    now: Millis,
) -> Result<()> {
    let Some(key) = message_key(tx, state.message)? else {
        return Ok(());
    };
    let sent = cancel_ops(tx, undo, state.message)?;
    let current = placements(tx, state.message)?;

    for op in &sent {
        // The server cannot be told to use one particular custom folder, so
        // mail that came from one goes back to the archive there.
        let home = if op.role == OTHER { ARCHIVE } else { op.role };
        if home == op.target {
            continue;
        }
        let there = current.iter().find(|p| p.role == op.target);
        let (folder_id, uid) = match there {
            Some(place) => (place.folder_id, place.uid),
            None => (folder_for_role(tx, &account.id, op.target)?, None),
        };
        let target = Target {
            account_id: &account.id,
            folder_id,
            uid,
            message_key: &key,
        };
        enqueue(
            tx,
            &target,
            &RemoteChange::MoveTo {
                role: role_from_bit(home),
            },
            now,
        )?;
    }

    run(
        tx,
        "DELETE FROM placements WHERE message_id = ?1",
        [state.message],
    )?;
    for place in &state.before {
        let folder = first(
            tx,
            "SELECT uid_validity FROM folders WHERE id = ?1",
            [place.folder_id],
            |row| Ok(row.get::<_, u32>(0)?),
        )?;
        let untouched = current
            .iter()
            .any(|p| p.folder_id == place.folder_id && p.uid == place.uid);
        let was_moved = !sent.is_empty()
            && !undo.ops.iter().any(|op| {
                op.message == state.message
                    && (op.folder_id, op.uid) == (place.folder_id, place.uid)
                    && !sent.iter().any(|s| s.id == op.id)
            });
        // A UID is only good while the message has not moved and the server
        // has not renumbered the folder.
        let uid = place
            .uid
            .filter(|_| folder == Some(place.uid_validity) && (untouched || !was_moved));
        let folder_id = match folder {
            Some(_) => place.folder_id,
            None => folder_for_role(tx, &account.id, place.role)?,
        };
        add_placement(tx, state.message, folder_id, uid)?;
    }
    // Keep what the server has told us since, where the undo leaves it true.
    for place in current.iter().filter(|p| p.uid.is_some()) {
        let moved_to_bin = undo
            .ops
            .iter()
            .any(|op| op.message == state.message && op.target & (TRASH | JUNK) != 0);
        let still_there =
            sent.is_empty() || (account.labels && place.role == ARCHIVE && !moved_to_bin);
        let restored = exists(
            tx,
            "SELECT 1 FROM placements WHERE folder_id = ?1 AND uid = ?2",
            params![place.folder_id, place.uid],
        )?;
        if still_there && !restored {
            remove_placement(tx, state.message, place.folder_id, None)?;
            add_placement(tx, state.message, place.folder_id, place.uid)?;
        }
    }
    update_missing(tx, state.message)
}
