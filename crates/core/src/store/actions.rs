//! What the user does to threads. Each action changes the local copy at once,
//! queues the same change for the server and records how to undo it.

use std::collections::BTreeSet;

use rusqlite::{Transaction, params};

use super::accounts::{AccountFacts, facts, folder_for_role};
use super::categories::{category_exists, learn_sender};
use super::placement::{Placement, add_placement, placements, remove_placement, update_missing};
use super::queue::{Target, enqueue};
use super::removal::delete_messages;
use super::threads::refresh_thread;
use super::undo::{
    Aspect, CategoryState, FlagState, OpRef, SnoozeState, ThreadUndo, UndoState, forget_undo,
    record,
};
use super::wipe::clear_unused;
use super::{
    ARCHIVE, DRAFTS, INBOX, JUNK, OTHER, SENT, Store, TRASH, collect, first, role_from_bit, run,
};
use crate::error::{Result, not_found};
use crate::model::{Address, AppError, Applied, Millis, RemoteChange, ThreadAction, ThreadId};
use crate::text::email_key;

struct Thread {
    id: ThreadId,
    account: AccountFacts,
    in_inbox: bool,
    in_trash: bool,
    in_junk: bool,
    snoozed_until: Option<Millis>,
}

pub(super) struct Mail {
    pub id: i64,
    pub key: String,
    /// Written by the user and not addressed to themselves.
    pub own: bool,
    pub seen: bool,
    pub flagged: bool,
    pub places: Vec<Placement>,
}

impl Mail {
    fn has(&self, roles: i64) -> bool {
        self.places.iter().any(|place| place.role & roles != 0)
    }
}

fn load_thread(tx: &Transaction<'_>, id: ThreadId) -> Result<Option<Thread>> {
    let row = first(
        tx,
        "SELECT account_id, in_inbox, in_trash, in_junk, snoozed_until FROM threads WHERE id = ?1",
        [id],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        },
    )?;
    row.map(|(account, in_inbox, in_trash, in_junk, snoozed_until)| {
        Ok(Thread {
            id,
            account: facts(tx, &account)?,
            in_inbox,
            in_trash,
            in_junk,
            snoozed_until,
        })
    })
    .transpose()
}

/// The thread's messages, oldest first, without draft copies.
fn load_mail(tx: &Transaction<'_>, thread: &Thread) -> Result<Vec<Mail>> {
    let mut mail = collect(
        tx,
        "SELECT id, match_key, from_self, recipients_to, seen, flagged FROM messages
         WHERE thread_id = ?1 AND missing_since IS NULL ORDER BY date, id",
        [thread.id],
        |row| {
            let id = row.get(0)?;
            let to: Vec<Address> = serde_json::from_str(&row.get::<_, String>(3)?)?;
            let to_self = to
                .iter()
                .any(|to| email_key(&to.email) == thread.account.email_key);
            Ok(Mail {
                id,
                key: row.get(1)?,
                own: row.get::<_, bool>(2)? && !to_self,
                seen: row.get(4)?,
                flagged: row.get(5)?,
                places: placements(tx, id)?,
            })
        },
    )?;
    mail.retain(|mail| mail.has(!DRAFTS));
    Ok(mail)
}

/// Why a thread is in the category the user chose for it.
const YOU_CHOSE: &str = "you chose it";

/// What an action did: the threads it changed, and what undoes it, which is
/// absent when the action cannot be undone.
pub(super) struct Change {
    pub undo_token: Option<String>,
    pub threads: Vec<ThreadId>,
}

/// Applies an action to threads, in the transaction of the caller, so that
/// more can be saved or given up together with it. `reason` is what a thread
/// that is put in a category shows as the reason, as the user's own choice.
pub(super) fn apply(
    tx: &Transaction<'_>,
    threads: &[ThreadId],
    action: &ThreadAction,
    reason: &str,
    now: Millis,
) -> Result<Change> {
    let ids: BTreeSet<ThreadId> = threads.iter().copied().collect();
    let mut found = Vec::new();
    for id in &ids {
        found.extend(load_thread(tx, *id)?);
    }
    if found.is_empty() && !ids.is_empty() {
        return Err(not_found("conversation"));
    }
    forget_undo(tx, now)?;

    if matches!(action, ThreadAction::DeleteForever) {
        return delete_forever(tx, &found, now);
    }
    check(tx, &found, action, now)?;

    let mut undo = UndoState::new(aspect_of(action));
    for thread in &found {
        if let Some(change) = change_thread(tx, thread, action, reason, now)? {
            refresh_thread(tx, thread.id)?;
            undo.threads.push(change);
        }
    }
    if let ThreadAction::Categorize {
        category_id,
        learn: true,
    } = action
    {
        for thread in &found {
            if let Some(sender) = latest_sender(tx, thread.id)? {
                undo.rules
                    .extend(learn_sender(tx, &sender, category_id.as_deref())?);
            }
        }
    }
    Ok(Change {
        undo_token: record(tx, &undo, now)?,
        threads: undo.threads.iter().map(|change| change.thread).collect(),
    })
}

impl Store {
    pub fn apply(
        &self,
        threads: &[ThreadId],
        action: &ThreadAction,
        now: Millis,
    ) -> Result<Applied> {
        let change = self.write(|tx| apply(tx, threads, action, YOU_CHOSE, now))?;
        Ok(Applied {
            undo_token: change.undo_token,
            affected: u32::try_from(change.threads.len()).unwrap_or(u32::MAX),
        })
    }
}

impl Store {
    /// Brings back threads whose snooze is over and returns them.
    pub fn wake_snoozed(&self, now: Millis) -> Result<Vec<ThreadId>> {
        self.write(|tx| {
            let due = collect(
                tx,
                "SELECT id FROM threads WHERE in_inbox = 1 AND snoozed_until IS NOT NULL
                   AND snoozed_until <= ?1 ORDER BY snoozed_until, id",
                [now],
                |row| Ok(row.get(0)?),
            )?;
            for thread in &due {
                run(
                    tx,
                    "UPDATE threads SET snoozed_until = NULL WHERE id = ?1",
                    [thread],
                )?;
            }
            Ok(due)
        })
    }
}

fn aspect_of(action: &ThreadAction) -> Aspect {
    match action {
        ThreadAction::MarkRead | ThreadAction::MarkUnread => Aspect::Seen,
        ThreadAction::Favourite | ThreadAction::Unfavourite => Aspect::Flagged,
        ThreadAction::Categorize { .. } => Aspect::Category,
        _ => Aspect::Place,
    }
}

fn check(
    tx: &Transaction<'_>,
    threads: &[Thread],
    action: &ThreadAction,
    now: Millis,
) -> Result<()> {
    match action {
        ThreadAction::Snooze { until } if *until <= now => Err(AppError::new(
            "invalid_snooze",
            "That time has already passed. Choose a later time.",
        )),
        ThreadAction::Snooze { .. }
            if !threads.is_empty() && !threads.iter().any(|t| t.in_inbox) =>
        {
            Err(AppError::new(
                "not_in_inbox",
                "Only mail in the inbox can be snoozed. Move it to the inbox first.",
            ))
        }
        ThreadAction::Categorize {
            category_id: Some(id),
            ..
        } if !category_exists(tx, id)? => Err(not_found("category")),
        _ => Ok(()),
    }
}

/// Applies an action to one thread. `None` when there was nothing to change.
fn change_thread(
    tx: &Transaction<'_>,
    thread: &Thread,
    action: &ThreadAction,
    reason: &str,
    now: Millis,
) -> Result<Option<ThreadUndo>> {
    let mut undo = ThreadUndo::new(thread.id);
    match action {
        ThreadAction::MarkRead => {
            for mail in load_mail(tx, thread)?.iter().filter(|mail| !mail.seen) {
                set_flag(tx, thread, mail, Flag::Seen, true, now, &mut undo)?;
            }
        }
        ThreadAction::MarkUnread => {
            let mail = load_mail(tx, thread)?;
            let received = |mail: &&Mail| !mail.own;
            if mail.iter().filter(received).all(|mail| mail.seen)
                && let Some(latest) = mail.iter().rfind(received)
            {
                set_flag(tx, thread, latest, Flag::Seen, false, now, &mut undo)?;
            }
        }
        ThreadAction::Favourite => {
            let mail = load_mail(tx, thread)?;
            if mail.iter().all(|mail| !mail.flagged)
                && let Some(latest) = mail.iter().rfind(|mail| !mail.own).or(mail.last())
            {
                set_flag(tx, thread, latest, Flag::Flagged, true, now, &mut undo)?;
            }
        }
        ThreadAction::Unfavourite => {
            for mail in load_mail(tx, thread)?.iter().filter(|mail| mail.flagged) {
                set_flag(tx, thread, mail, Flag::Flagged, false, now, &mut undo)?;
            }
        }
        ThreadAction::Archive => move_thread(tx, thread, ARCHIVE, now, &mut undo)?,
        ThreadAction::Delete => move_thread(tx, thread, TRASH, now, &mut undo)?,
        ThreadAction::Junk => move_thread(tx, thread, JUNK, now, &mut undo)?,
        ThreadAction::MoveToInbox => move_thread(tx, thread, INBOX, now, &mut undo)?,
        ThreadAction::Snooze { until } => {
            if thread.in_inbox && thread.snoozed_until != Some(*until) {
                set_snooze(tx, thread, Some(*until), &mut undo)?;
            }
        }
        ThreadAction::Unsnooze => {
            if thread.snoozed_until.is_some() {
                set_snooze(tx, thread, None, &mut undo)?;
            }
        }
        ThreadAction::Categorize { category_id, .. } => {
            undo.category = first(
                tx,
                "SELECT category_id, reason_source, reason_text, reason_rule_id FROM threads WHERE id = ?1",
                [thread.id],
                |row| {
                    Ok(CategoryState {
                        category_id: row.get(0)?,
                        source: row.get(1)?,
                        text: row.get(2)?,
                        rule_id: row.get(3)?,
                    })
                },
            )?;
            run(
                tx,
                "UPDATE threads SET category_id = ?2, reason_source = 'you',
                   reason_text = ?3, reason_rule_id = NULL WHERE id = ?1",
                params![thread.id, category_id, reason],
            )?;
        }
        // Handled before this point, because it cannot be undone.
        ThreadAction::DeleteForever => {}
    }
    Ok((!undo.is_empty()).then_some(undo))
}

#[derive(Clone, Copy)]
pub(super) enum Flag {
    Seen,
    Flagged,
}

impl Flag {
    fn change(self, value: bool) -> RemoteChange {
        match self {
            Flag::Seen => RemoteChange::SetSeen { value },
            Flag::Flagged => RemoteChange::SetFlagged { value },
        }
    }
}

fn set_flag(
    tx: &Transaction<'_>,
    thread: &Thread,
    mail: &Mail,
    flag: Flag,
    value: bool,
    now: Millis,
    undo: &mut ThreadUndo,
) -> Result<()> {
    write_flag(tx, mail.id, flag, value)?;
    undo.flags.push(FlagState {
        message: mail.id,
        value: !value,
    });
    undo.ops.extend(queue_flag(
        tx,
        &thread.account,
        mail.id,
        &mail.key,
        flag,
        value,
        now,
    )?);
    Ok(())
}

pub(super) fn write_flag(
    tx: &Transaction<'_>,
    message: i64,
    flag: Flag,
    value: bool,
) -> Result<()> {
    let sql = match flag {
        Flag::Seen => "UPDATE messages SET seen = ?2 WHERE id = ?1",
        Flag::Flagged => "UPDATE messages SET flagged = ?2 WHERE id = ?1",
    };
    run(tx, sql, params![message, value]).map(drop)
}

/// Queues a flag for every copy on the server. Labels share one message, so
/// one of them is enough.
pub(super) fn queue_flag(
    tx: &Transaction<'_>,
    account: &AccountFacts,
    message: i64,
    key: &str,
    flag: Flag,
    value: bool,
    now: Millis,
) -> Result<Vec<OpRef>> {
    let mut places = placements(tx, message)?;
    if account.labels {
        places = preferred(&places).into_iter().collect();
    }
    places
        .iter()
        .map(|place| {
            let target = Target {
                account_id: &account.id,
                folder_id: place.folder_id,
                uid: place.uid,
                message_key: key,
            };
            let id = enqueue(tx, &target, &flag.change(value), now)?;
            Ok(OpRef {
                id,
                message,
                folder_id: place.folder_id,
                uid: place.uid,
                role: place.role,
                target: 0,
            })
        })
        .collect()
}

/// A placement whose UID is known, if there is one.
fn preferred(places: &[Placement]) -> Option<Placement> {
    places
        .iter()
        .find(|place| place.uid.is_some())
        .or(places.first())
        .cloned()
}

fn set_snooze(
    tx: &Transaction<'_>,
    thread: &Thread,
    until: Option<Millis>,
    undo: &mut ThreadUndo,
) -> Result<()> {
    undo.snooze = Some(SnoozeState {
        until: thread.snoozed_until,
    });
    run(
        tx,
        "UPDATE threads SET snoozed_until = ?2 WHERE id = ?1",
        params![thread.id, until],
    )
    .map(drop)
}

struct Move {
    /// Placements the message loses here.
    removed: Vec<Placement>,
    /// Placements the server is asked to move.
    sources: Vec<Placement>,
    target: i64,
}

fn plan_move(thread: &Thread, mail: &Mail, target: i64) -> Option<Move> {
    let sent = mail.own || mail.has(SENT);
    let from = match target {
        ARCHIVE if thread.in_inbox => INBOX,
        ARCHIVE => TRASH | JUNK,
        TRASH => INBOX | ARCHIVE | SENT | JUNK | OTHER,
        // The user's own replies are not junk.
        JUNK if sent => 0,
        JUNK => INBOX | ARCHIVE | TRASH | OTHER,
        _ if thread.in_trash || thread.in_junk => TRASH | JUNK,
        _ if thread.in_inbox || sent => 0,
        _ => ARCHIVE | OTHER,
    };
    let matching: Vec<Placement> = mail
        .places
        .iter()
        .filter(|p| p.role & from != 0)
        .cloned()
        .collect();
    let restored = matching.iter().any(|p| p.role & (TRASH | JUNK) != 0);
    // What the user wrote goes back to Sent, not into the inbox.
    let target = if mail.own && restored && target & (INBOX | ARCHIVE) != 0 {
        SENT
    } else {
        target
    };
    let source = preferred(&matching)?;
    if !thread.account.labels || (target == ARCHIVE && !restored) {
        return Some(Move {
            sources: matching.clone(),
            removed: matching,
            target,
        });
    }
    let removed = if target == INBOX && !restored {
        // The message keeps its place in All Mail while it is in the inbox.
        if source.role == ARCHIVE {
            Vec::new()
        } else {
            vec![source.clone()]
        }
    } else {
        matching
    };
    Some(Move {
        removed,
        sources: vec![source],
        target,
    })
}

fn move_thread(
    tx: &Transaction<'_>,
    thread: &Thread,
    target: i64,
    now: Millis,
    undo: &mut ThreadUndo,
) -> Result<()> {
    for mail in load_mail(tx, thread)? {
        let Some(plan) = plan_move(thread, &mail, target) else {
            continue;
        };
        undo.places.push((mail.id, mail.places.clone()).into());
        for place in &plan.removed {
            remove_placement(tx, mail.id, place.folder_id, place.uid)?;
        }
        if !placements(tx, mail.id)?
            .iter()
            .any(|place| place.role == plan.target)
        {
            let folder = folder_for_role(tx, &thread.account.id, plan.target)?;
            add_placement(tx, mail.id, folder, None)?;
        }
        update_missing(tx, mail.id)?;
        let change = RemoteChange::MoveTo {
            role: role_from_bit(plan.target),
        };
        for place in plan.sources {
            let to = Target {
                account_id: &thread.account.id,
                folder_id: place.folder_id,
                uid: place.uid,
                message_key: &mail.key,
            };
            let id = enqueue(tx, &to, &change, now)?;
            undo.ops.push(OpRef {
                id,
                message: mail.id,
                folder_id: place.folder_id,
                uid: place.uid,
                role: place.role,
                target: plan.target,
            });
        }
    }
    // A conversation the user files or brings back is no longer waiting.
    if thread.snoozed_until.is_some() && (target == INBOX || !undo.places.is_empty()) {
        set_snooze(tx, thread, None, undo)?;
    }
    Ok(())
}

/// Removes mail in Trash and Junk for good, here and on the server.
fn delete_forever(tx: &Transaction<'_>, threads: &[Thread], now: Millis) -> Result<Change> {
    if threads
        .iter()
        .any(|thread| !thread.in_trash && !thread.in_junk)
    {
        return Err(AppError::new(
            "not_in_trash",
            "Mail can only be deleted for good from Trash or Junk. Nothing was deleted. Move it to Trash first.",
        ));
    }
    let mut gone = Vec::new();
    for thread in threads {
        for mail in load_mail(tx, thread)? {
            let discarded: Vec<&Placement> = mail
                .places
                .iter()
                .filter(|p| p.role & (TRASH | JUNK) != 0)
                .collect();
            for place in &discarded {
                let target = Target {
                    account_id: &thread.account.id,
                    folder_id: place.folder_id,
                    uid: place.uid,
                    message_key: &mail.key,
                };
                enqueue(tx, &target, &RemoteChange::Expunge, now)?;
                remove_placement(tx, mail.id, place.folder_id, place.uid)?;
            }
            if discarded.len() == mail.places.len() {
                gone.push(mail.id);
            }
        }
        run(
            tx,
            "DELETE FROM undo_threads WHERE thread_id = ?1",
            [thread.id],
        )?;
    }
    delete_messages(tx, &gone)?;
    for thread in threads {
        refresh_thread(tx, thread.id)?;
    }
    clear_unused(tx, None)?;
    Ok(Change {
        undo_token: None,
        threads: threads.iter().map(|thread| thread.id).collect(),
    })
}

/// Who most recently wrote to the user in this thread.
fn latest_sender(tx: &Transaction<'_>, thread: ThreadId) -> Result<Option<String>> {
    first(
        tx,
        "SELECT from_key FROM messages WHERE thread_id = ?1 AND from_self = 0
           AND missing_since IS NULL AND from_key LIKE '%@%' ORDER BY date DESC, id DESC LIMIT 1",
        [thread],
        |row| Ok(row.get(0)?),
    )
}
