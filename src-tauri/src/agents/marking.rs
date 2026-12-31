//! Notes for every conversation whether it lets someone in. An agent's search
//! finds only those that are known not to, so all mail is looked at: what was
//! there before this was noted, what arrives, and every conversation that
//! shows other mail than when it was read. The store empties its note then.
//! What is told of a conversation is `sortwren_ai::Verdict`'s to decide. This
//! has only when to look, in what portions and when to stop.
//!
//! The same look notes for every message whether an agent gets it with a
//! detail replaced. An agent's words find only messages that are known to
//! have none: the index of words holds the mail as it came.
//!
//! What is noted was found with the rules of this version. A mailbox that
//! another version left is looked at again from the start.
//!
//! This runs in every mailbox, with agent access on or off. It asks no server
//! for anything.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sortwren_ai::{RECOGNISERS, Verdict};
use sortwren_core::LookedAt;
use sortwren_core::model::{AppError, ThreadDetail};
use tauri::async_runtime::JoinHandle;

use crate::state::Core;

/// How many conversations are asked for, and noted, at once. There is one
/// connection to the database, and the window waits while one of them is noted.
const AT_ONCE: u32 = 50;

/// How long until all is gone through again without being asked. Not every
/// change to what a conversation shows is announced: deleting one of its
/// messages for good is not.
const TURN: Duration = Duration::from_secs(60);

/// The background work, until it is stopped.
pub(crate) struct Marker {
    task: JoinHandle<()>,
    stopped: Arc<AtomicBool>,
}

impl Marker {
    pub(crate) fn start(core: &Arc<Core>) -> Self {
        let stopped = Arc::new(AtomicBool::new(false));
        let task = tauri::async_runtime::spawn(run(core.clone(), stopped.clone()));
        Self { task, stopped }
    }

    /// A pass that is reading a conversation notes nothing after this.
    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.task.abort();
    }
}

async fn run(core: Arc<Core>, stopped: Arc<AtomicBool>) {
    loop {
        let (reader, stop) = (core.clone(), stopped.clone());
        // Nothing is said when a pass fails. Whatever it left is still to be
        // looked at, so no agent finds it, and the next pass tries again.
        let _ =
            tauri::async_runtime::spawn_blocking(move || mark(&reader, &stop, Verdict::of)).await;
        tokio::select! {
            () = core.not_looked_at.notified() => {}
            () = tokio::time::sleep(TURN) => {}
        }
    }
}

/// Has all mail looked at again if what is noted of it was found with other
/// rules than those of this version: other words and shapes that tell a
/// detail or mail that lets someone in. Until it is looked at, no agent finds
/// it. Asked at the start, before agents are let in, and before every pass,
/// since "Erase everything" forgets the number.
///
/// The rules are all in `sortwren_ai`, behind `Verdict`, and have one number,
/// `RECOGNISERS`. Nothing here decides about mail.
pub(crate) fn keep_to_the_rules(core: &Core) -> Result<(), AppError> {
    core.store.note_rules(RECOGNISERS).map(drop)
}

/// Goes once through the conversations that were not looked at, in the order
/// of their ids. The database is held to list a few, to read each one and to
/// note what was found, and never while `judge` goes through a text.
///
/// A conversation that cannot be read stays as it is, so no agent finds it.
/// So does one that shows other mail by the time it is noted: the store sees
/// to that, and it is on the list again.
pub(crate) fn mark(
    core: &Core,
    stopped: &AtomicBool,
    judge: impl Fn(&ThreadDetail) -> Verdict,
) -> Result<(), AppError> {
    keep_to_the_rules(core)?;
    // After "Erase everything" the same number is another conversation.
    let erasures = core.erasures();
    let wanted = || !stopped.load(Ordering::SeqCst) && core.erasures() == erasures;
    let mut after = None;
    loop {
        let ids = core.store.not_looked_at(after, AT_ONCE)?;
        let Some(last) = ids.last() else {
            return Ok(());
        };
        after = Some(*last);
        let mut looked_at = Vec::with_capacity(ids.len());
        for id in ids {
            if !wanted() {
                return Ok(());
            }
            let Ok(read) = core.store.thread(id) else {
                continue;
            };
            let verdict = judge(&read);
            looked_at.push(LookedAt::new(&read, verdict.kept_back(), |message| {
                verdict.replaces(message)
            }));
        }
        if !wanted() {
            return Ok(());
        }
        core.store.note_letting_in(&looked_at)?;
    }
}
