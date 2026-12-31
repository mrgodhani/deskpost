//! Keeps each account in step with its server, on one connection per account.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sortwren_core::model::{
    Account, AppError, FolderRole, IncomingMessage, MailProvider, RemoteChange, RemoteOp,
    SyncPhase, ThreadId,
};
use sortwren_core::{FOLDER_CHANGED, Part, Reading};
use sortwren_mail::{
    Consequence, ImapSession, Numbered, RENUMBERED, RemoteFolder, vanished_uid_means_deleted,
};
use tauri::async_runtime::JoinHandle;
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::state::{Core, Event, lock, now};

const BATCH: usize = 50;
/// How often every folder is checked, not only the inbox.
const FULL_CHECK: Duration = Duration::from_secs(5 * 60);
/// While the user is working through mail, changes are sent this often on the
/// open connection. Signing in again for each one would trip server limits.
const BUSY_CHECK: Duration = Duration::from_secs(8);
const BUSY_FOR: Duration = Duration::from_secs(2 * 60);
/// A change refused this many times is reported. It is still tried again.
const TRIES_BEFORE_NOTICE: u32 = 3;
const GAVE_UP: &str = "A change you made more than a week ago could not be carried out, because the message was not found at your provider. Check on your provider's website that your mail is where you expect it.";
const PAUSED: &str = "New mail is not fetched while your mail file is damaged. Copy what you need, then restart Sortwren to start over.";
const SLOW_RETRY: Duration = Duration::from_secs(30 * 60);
/// Read in this order, so new mail arrives before old folders. Drafts are kept
/// on this computer, and folders without a role have no place in the interface.
const FOLDERS: [FolderRole; 5] = [
    FolderRole::Inbox,
    FolderRole::Sent,
    FolderRole::Archive,
    FolderRole::Junk,
    FolderRole::Trash,
];

/// One account's background task.
pub struct Worker {
    task: JoinHandle<()>,
    signal: Arc<Signal>,
}

#[derive(Default)]
pub(crate) struct Signal {
    pub(crate) wake: Notify,
    /// Check every folder now, not only the inbox.
    pub(crate) full: AtomicBool,
}

/// Starts, or restarts, syncing an account. Not while the file is damaged:
/// storing new mail could be what makes the rest of it unreadable.
pub fn start(core: &Arc<Core>, account_id: &str) {
    if core.store.damage_noted() {
        stop(core, account_id);
        core.set_state(account_id, SyncPhase::Error, Some(PAUSED.to_owned()));
        return;
    }
    let signal = Arc::new(Signal::default());
    let task =
        tauri::async_runtime::spawn(run(core.clone(), account_id.to_owned(), signal.clone()));
    let worker = Worker { task, signal };
    if let Some(old) = lock(&core.workers).insert(account_id.to_owned(), worker) {
        old.task.abort();
    }
}

pub fn stop(core: &Core, account_id: &str) {
    if let Some(worker) = lock(&core.workers).remove(account_id) {
        worker.task.abort();
    }
}

pub fn stop_all(core: &Core) {
    for (_, worker) in lock(&core.workers).drain() {
        worker.task.abort();
    }
}

/// Wakes one account, or all. `full` checks every folder.
pub fn nudge(core: &Core, account_id: Option<&str>, full: bool) {
    for (id, worker) in lock(&core.workers).iter() {
        if account_id.is_none_or(|wanted| wanted == id) {
            if full {
                worker.signal.full.store(true, Ordering::Relaxed);
            }
            worker.signal.wake.notify_one();
        }
    }
}

async fn run(core: Arc<Core>, account_id: String, signal: Arc<Signal>) {
    let mut failures = 0u32;
    let mut checked_all = None;
    loop {
        let Err(error) =
            connect_and_watch(&core, &account_id, &signal, &mut failures, &mut checked_all).await
        else {
            continue;
        };
        if error.code == "not_found" && core.store.account(&account_id).is_err() {
            return;
        }
        failures += 1;
        let (phase, wait) = if Consequence::of(&error).is_offline() {
            (SyncPhase::Offline, backoff(failures))
        } else if error.retryable {
            (SyncPhase::Error, backoff(failures))
        } else {
            // Trying a refused password again and again can lock an account.
            (SyncPhase::Error, SLOW_RETRY)
        };
        core.set_state(&account_id, phase, Some(error.message));
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = signal.wake.notified() => {}
        }
    }
}

fn backoff(failures: u32) -> Duration {
    Duration::from_secs(15 * 2u64.pow(failures.saturating_sub(1).min(6))).min(SLOW_RETRY)
}

/// One connection: catch up, then wait for something to happen. Returns `Ok`
/// when the connection should be replaced by a fresh one. `checked_all` is when
/// every folder was last checked to the end, on this connection or an earlier one.
pub(crate) async fn connect_and_watch(
    core: &Arc<Core>,
    account_id: &str,
    signal: &Signal,
    failures: &mut u32,
    checked_all: &mut Option<Instant>,
) -> Result<(), AppError> {
    let account = core.store.account(account_id)?;
    core.set_state(account_id, SyncPhase::Syncing, None);
    let mut session = core.open_mailbox(&account).await?;
    let mut folders = session.folders().await?;
    let inbox = folders
        .iter()
        .find(|folder| folder.role == FolderRole::Inbox)
        .map(|folder| folder.name.clone())
        .ok_or_else(|| {
            AppError::new(
                "no_inbox",
                "This account has no inbox that Sortwren can read. Check that IMAP is turned on for it.",
            )
        })?;

    follow_folders(core, account_id, &folders)?;

    // Not again only because the connection is new.
    let mut full = signal.full.swap(false, Ordering::Relaxed)
        || checked_all.is_none_or(|at| at.elapsed() >= FULL_CHECK);
    // Starts busy: what woke this may be a change that is only due in a few
    // seconds, once it can no longer be undone.
    let mut busy_until = Instant::now() + BUSY_FOR;
    loop {
        if full {
            core.set_state(account_id, SyncPhase::Syncing, None);
            // Until it is done: one that is cut off has to be made up for, also
            // when that happens while changes are sent.
            *checked_all = None;
        }
        let sent = send_changes(core, &account, &mut session, &mut folders).await?;
        if sent {
            busy_until = Instant::now() + BUSY_FOR;
        }
        let started = Instant::now();
        let opened = core.store.folder_states(account_id)?;
        for role in &FOLDERS {
            // The list can grow while it is read, when a change creates a folder.
            let due: Vec<_> = folders
                .iter()
                .filter(|f| f.role == *role)
                .cloned()
                .collect();
            for folder in due {
                // A change may wait for the number its message has there, or
                // have made the folder.
                if !full
                    && folder.role != FolderRole::Inbox
                    && opened.iter().any(|known| known.name == folder.name)
                    && core
                        .store
                        .waiting_for_uid(account_id, &folder.name)?
                        .is_empty()
                {
                    continue;
                }
                sync_folder(core, &account, &mut session, &folder, &mut folders).await?;
            }
        }
        if full {
            *checked_all = Some(started);
        }
        *failures = 0;
        core.set_state(account_id, SyncPhase::Idle, None);

        // Wait in short turns while the user is active, else until something happens.
        loop {
            let busy = Instant::now() < busy_until;
            let left =
                checked_all.map_or(Duration::ZERO, |at| FULL_CHECK.saturating_sub(at.elapsed()));
            if left.is_zero() {
                full = true;
                break;
            }
            if busy {
                let asked = async {
                    loop {
                        signal.wake.notified().await;
                        if signal.full.load(Ordering::Relaxed) {
                            return;
                        }
                        // The change may only be due after this turn.
                        busy_until = Instant::now() + BUSY_FOR;
                    }
                };
                let changed = session
                    .wait_for_changes(&inbox, BUSY_CHECK.min(left), asked)
                    .await?;
                let waiting = !core.store.remote_ops(account_id, now(), 1)?.is_empty();
                full = signal.full.swap(false, Ordering::Relaxed);
                if changed || full || waiting {
                    break;
                }
            } else {
                tokio::select! {
                    changed = session.wait_for_changes(&inbox, left, std::future::pending()) => {
                        if changed? {
                            full = false;
                            break;
                        }
                    }
                    // A connection that was quiet for long may be dead, so take a new one.
                    woken = something_to_do(core, account_id, signal) => return woken,
                }
            }
        }
    }
}

/// Waits for a wake that concerns this account: every change wakes all of them.
pub(crate) async fn something_to_do(
    core: &Core,
    account_id: &str,
    signal: &Signal,
) -> Result<(), AppError> {
    loop {
        signal.wake.notified().await;
        if signal.full.load(Ordering::Relaxed) || core.store.has_remote_ops(account_id)? {
            return Ok(());
        }
    }
}

/// Carries out what the user did here on the server. Says whether there was
/// anything to do.
pub(crate) async fn send_changes(
    core: &Core,
    account: &Account,
    session: &mut ImapSession,
    folders: &mut Vec<RemoteFolder>,
) -> Result<bool, AppError> {
    let mut any = false;
    loop {
        let changes: Vec<RemoteOp> = core.store.remote_ops(&account.id, now(), 100)?;
        if changes.is_empty() {
            return Ok(any);
        }
        any = true;
        for change in changes {
            match session.apply(&change, folders).await {
                Ok(()) => {
                    core.store.finish_op(change.id)?;
                    // A missing Archive, Trash or Junk folder was just created.
                    if let RemoteChange::MoveTo { role } = change.change
                        && !folders.iter().any(|folder| folder.role == role)
                    {
                        *folders = session.folders().await?;
                        follow_folders(core, &account.id, folders)?;
                    }
                }
                // Nothing was sent. The change waits until the message has been
                // found under its new number.
                Err(error) if error.code == RENUMBERED => {
                    forget_numbers(core, account, session, &change.folder).await?;
                }
                Err(error) => {
                    let consequence = Consequence::of(&error);
                    let may_have_run = consequence == Consequence::NoAnswer;
                    // Tried again later, so one stubborn message holds up no other.
                    core.store.retry_op(change.id, now(), may_have_run)?;
                    if consequence.is_offline() || consequence == Consequence::Busy {
                        return Err(error);
                    }
                    if change.attempts + 1 == TRIES_BEFORE_NOTICE {
                        core.emit(Event::Notice(format!(
                            "A change you made here has not reached your provider. {}",
                            error.message
                        )));
                    }
                }
            }
        }
    }
}

/// Drops the UIDs stored for a folder that the server has renumbered.
async fn forget_numbers(
    core: &Core,
    account: &Account,
    session: &mut ImapSession,
    name: &str,
) -> Result<(), AppError> {
    let uid_validity = session.select(name).await?.uid_validity;
    core.store.renumber_folder(&account.id, name, uid_validity)
}

/// Follows the list of folders that the server has just given.
fn follow_folders(core: &Core, account_id: &str, folders: &[RemoteFolder]) -> Result<(), AppError> {
    let listed: Vec<_> = folders
        .iter()
        .map(|folder| (folder.name.as_str(), folder.role))
        .collect();
    if core.store.retain_folders(account_id, &listed, now())? {
        core.emit(Event::MailChanged);
    }
    if core.store.give_up_without_folder(account_id, now())? {
        core.emit(Event::Notice(GAVE_UP.to_owned()));
    }
    Ok(())
}

/// Stores a batch and how far it got. Returns what is new in the inbox.
async fn store_batch(
    core: &Core,
    reading: &Reading,
    part: Part,
    batch: Vec<IncomingMessage>,
) -> Result<Vec<ThreadId>, AppError> {
    let (store, reading) = (core.store.clone(), reading.clone());
    let report = tauri::async_runtime::spawn_blocking(move || {
        store.store_read(&reading, part, batch, now())
    })
    .await
    .map_err(|_| AppError::retryable("interrupted", "Saving new mail was interrupted."))??;
    if report.inserted > 0 {
        core.emit(Event::MailChanged);
    }
    Ok(report.new_inbox_threads)
}

/// Conversations with new mail, until the user is told about them. Whoever starts
/// a reading keeps this, so that one which is cut off does not lose them: stored
/// mail is not found to be new again.
#[derive(Default)]
struct News {
    found: Vec<ThreadId>,
    told: Vec<ThreadId>,
    /// Announced before the folder had to be read again, so not once more.
    known: Vec<ThreadId>,
}

impl News {
    fn add(&mut self, threads: Vec<ThreadId>) {
        for thread in threads {
            if !self.found.contains(&thread) && !self.known.contains(&thread) {
                self.found.push(thread);
            }
        }
    }

    async fn announce(&mut self, core: &Core, account: &Account) {
        let threads = std::mem::take(&mut self.found);
        self.told.extend(&threads);
        announce(core, account, threads).await;
    }
}

/// Reads what arrived after `reading.new_after`, whatever its age: mail that was
/// moved here keeps its old date. Nothing until the first reading has begun.
async fn read_new(
    core: &Core,
    account: &Account,
    session: &mut ImapSession,
    folder: Numbered<'_>,
    folders: &mut Vec<RemoteFolder>,
    reading: &mut Reading,
    news: &mut News,
) -> Result<(), AppError> {
    while let Some(after_uid) = reading.new_after {
        let batch = session
            .new_messages(&account.id, folder, after_uid, 0, BATCH)
            .await?;
        let Some(last_uid) = batch.iter().map(|message| message.uid).max() else {
            break;
        };
        news.add(store_batch(core, reading, Part::New, batch).await?);
        reading.new_after = Some(last_uid);
        send_changes(core, account, session, folders).await?;
    }
    Ok(())
}

/// Brings one folder up to date. If the server renumbers it meanwhile, it is
/// read afresh at once, but only once: after that it is an error.
pub(crate) async fn sync_folder(
    core: &Core,
    account: &Account,
    session: &mut ImapSession,
    folder: &RemoteFolder,
    folders: &mut Vec<RemoteFolder>,
) -> Result<(), AppError> {
    let mut news = News::default();
    let read = read_folder(core, account, session, folder, folders, &mut news).await;
    news.announce(core, account).await;
    match read {
        Err(error) if [RENUMBERED, FOLDER_CHANGED].contains(&error.code.as_str()) => {
            let mut news = News {
                known: news.told,
                ..News::default()
            };
            let read = read_folder(core, account, session, folder, folders, &mut news).await;
            news.announce(core, account).await;
            read
        }
        read => read,
    }
}

/// Reads one folder. What is left in `news` is for the caller to announce, also
/// after an error.
async fn read_folder(
    core: &Core,
    account: &Account,
    session: &mut ImapSession,
    folder: &RemoteFolder,
    folders: &mut Vec<RemoteFolder>,
    news: &mut News,
) -> Result<(), AppError> {
    let days = core.store.settings()?.sync_days;
    let name = &folder.name;
    let status = session.select(name).await?;
    let numbered = Numbered {
        name,
        uid_validity: status.uid_validity,
    };
    let open = || {
        core.store
            .open_folder(&account.id, name, folder.role, status.uid_validity, days)
    };
    let mut reading = open()?;

    read_new(
        core,
        account,
        session,
        numbered,
        folders,
        &mut reading,
        news,
    )
    .await?;
    if let Some(before) = reading.days_before {
        news.announce(core, account).await;
        // Listed once and read from the newest down, so today's mail comes first.
        let mut left = session.find_uids(numbered, 0, reading.days()).await?;
        left.retain(|uid| *uid < before);
        if let Some(after) = reading.new_after {
            // What came since is news, and not part of the days.
            let listed = left.len();
            left.retain(|uid| *uid <= after);
            if left.is_empty() && listed > 0 {
                read_new(
                    core,
                    account,
                    session,
                    numbered,
                    folders,
                    &mut reading,
                    news,
                )
                .await?;
            }
        }
        left.reverse();
        let any = !left.is_empty();
        let uid_next = status.uid_next;
        while !left.is_empty() {
            let batch = session
                .download(&account.id, numbered, &mut left, BATCH)
                .await?;
            store_batch(core, &reading, Part::Days { uid_next }, batch).await?;
            // This can take long. What the user does meanwhile goes out, and
            // new mail does not wait for the end.
            send_changes(core, account, session, folders).await?;
            read_new(
                core,
                account,
                session,
                numbered,
                folders,
                &mut reading,
                news,
            )
            .await?;
            news.announce(core, account).await;
        }
        core.store.finish_days(&reading, uid_next)?;
        // A first reading looks only now for what came while it went on.
        if reading.new_after.is_none() && any {
            reading = open()?;
            read_new(
                core,
                account,
                session,
                numbered,
                folders,
                &mut reading,
                news,
            )
            .await?;
        }
    }
    find_waiting(core, account, session, numbered).await?;

    if let Some(first_uid) = core.store.followed_from(&reading)? {
        follow_changes(core, account, session, folder.role, numbered, first_uid).await?;
    }
    Ok(())
}

/// Looks up messages whose changes wait until their UID here is known.
async fn find_waiting(
    core: &Core,
    account: &Account,
    session: &mut ImapSession,
    folder: Numbered<'_>,
) -> Result<(), AppError> {
    let mut gave_up = false;
    for id in core.store.waiting_for_uid(&account.id, folder.name)? {
        match session.find_message(folder, &id).await? {
            Some(uid) => core.store.found_uid(&account.id, folder.name, &id, uid)?,
            None => {
                gave_up |=
                    core.store
                        .give_up_waiting(&account.id, folder.name, Some(&id), now())?;
            }
        }
    }
    gave_up |= core
        .store
        .give_up_waiting(&account.id, folder.name, None, now())?;
    if gave_up {
        core.emit(Event::Notice(GAVE_UP.to_owned()));
    }
    Ok(())
}

/// Tells the user about new mail, and has it sorted if they opted in to that.
async fn announce(core: &Core, account: &Account, threads: Vec<ThreadId>) {
    if threads.is_empty() {
        return;
    }
    core.emit(Event::NewMail(threads.clone()));
    if let Err(error) = core.auto_sort(&account.id, &threads).await {
        core.emit(Event::Notice(format!(
            "Automatic AI sorting is still on, but it could not sort some new mail. {}",
            error.message
        )));
    }
}

/// Picks up what changed on the server: read, starred, moved and deleted.
async fn follow_changes(
    core: &Core,
    account: &Account,
    session: &mut ImapSession,
    role: FolderRole,
    folder: Numbered<'_>,
    first_uid: u32,
) -> Result<(), AppError> {
    let flags = session.flags(folder, first_uid).await?;
    let before = core.store.counts(Some(&account.id), now())?;
    core.store.apply_flags(&account.id, folder.name, &flags)?;
    if vanished_uid_means_deleted(account.provider) {
        let uids: Vec<u32> = flags.iter().map(|flag| flag.uid).collect();
        core.store
            .retain_uids(&account.id, folder.name, &uids, first_uid)?;
    }
    let after = core.store.counts(Some(&account.id), now())?;
    if before.inbox_unread != after.inbox_unread
        || before.favourites != after.favourites
        || role == FolderRole::Inbox
    {
        core.emit(Event::MailChanged);
    }
    Ok(())
}

/// Gmail files sent mail by itself. A second copy would show up twice.
pub(crate) fn needs_sent_copy(provider: MailProvider) -> bool {
    !sortwren_mail::server_saves_sent_copy(provider)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_longer_after_each_failure_up_to_half_an_hour() {
        let waits: Vec<u64> = (1..=9).map(|n| backoff(n).as_secs()).collect();
        assert_eq!(waits, [15, 30, 60, 120, 240, 480, 960, 960, 960]);
        assert!(backoff(u32::MAX) <= SLOW_RETRY);
    }
}
