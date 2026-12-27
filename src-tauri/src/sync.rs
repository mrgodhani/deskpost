//! Keeps each account in step with its server, on one connection per account.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sortwren_core::model::{
    Account, AppError, FolderRole, FolderState, MailProvider, RemoteChange, RemoteOp, SyncPhase,
    ThreadId,
};
use sortwren_mail::{Endpoint, ImapSession, RENUMBERED, RemoteFolder, vanished_uid_means_deleted};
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
struct Signal {
    wake: Notify,
    /// Check every folder now, not only the inbox.
    full: AtomicBool,
}

/// Starts, or restarts, syncing an account.
pub fn start(core: &Arc<Core>, account_id: &str) {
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

/// True when the network is the problem, not the account.
pub(crate) fn is_offline(error: &AppError) -> bool {
    matches!(
        error.code.as_str(),
        "cannot_connect" | "unknown_host" | "timeout" | "connection_lost"
    )
}

async fn run(core: Arc<Core>, account_id: String, signal: Arc<Signal>) {
    let mut failures = 0u32;
    loop {
        let Err(error) = connect_and_watch(&core, &account_id, &signal, &mut failures).await else {
            continue;
        };
        if error.code == "not_found" && core.store.account(&account_id).is_err() {
            return;
        }
        if error.code == "sign_in_failed" {
            core.forget_token(&account_id).await;
        }
        failures += 1;
        let (phase, wait) = if is_offline(&error) {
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
/// when the connection should be replaced by a fresh one.
async fn connect_and_watch(
    core: &Arc<Core>,
    account_id: &str,
    signal: &Signal,
    failures: &mut u32,
) -> Result<(), AppError> {
    let account = core.store.account(account_id)?;
    core.set_state(account_id, SyncPhase::Syncing, None);
    let credential = core.credential(&account).await?;
    let mut session = ImapSession::connect(&Endpoint::from(&account), &credential).await?;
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

    signal.full.store(false, Ordering::Relaxed);
    // Starts busy: what woke this may be a change that is only due in a few
    // seconds, once it can no longer be undone.
    let mut busy_until = Instant::now() + BUSY_FOR;
    let mut checked_all = Instant::now();
    let mut full = true;
    loop {
        let sent = send_changes(core, &account, &mut session, &mut folders).await?;
        if sent {
            busy_until = Instant::now() + BUSY_FOR;
        }
        if full {
            core.set_state(account_id, SyncPhase::Syncing, None);
            checked_all = Instant::now();
        }
        let roles = if full { &FOLDERS[..] } else { &FOLDERS[..1] };
        for role in roles {
            // The list can grow while it is read, when a change creates a folder.
            let due: Vec<_> = folders
                .iter()
                .filter(|f| f.role == *role)
                .cloned()
                .collect();
            for folder in due {
                sync_folder(core, &account, &mut session, &folder, &mut folders).await?;
            }
        }
        *failures = 0;
        core.set_state(account_id, SyncPhase::Idle, None);

        // Wait in short turns while the user is active, else until something happens.
        loop {
            let busy = Instant::now() < busy_until;
            let left = FULL_CHECK.saturating_sub(checked_all.elapsed());
            if left.is_zero() {
                full = true;
                break;
            }
            if busy {
                // Not interrupted: the turn is short and the connection stays open.
                let changed = session
                    .wait_for_changes(&inbox, BUSY_CHECK.min(left))
                    .await?;
                full = signal.full.swap(false, Ordering::Relaxed);
                let waiting = !core.store.remote_ops(account_id, now(), 1)?.is_empty();
                if changed || full || waiting {
                    break;
                }
            } else {
                tokio::select! {
                    changed = session.wait_for_changes(&inbox, left) => {
                        if changed? {
                            full = false;
                            break;
                        }
                    }
                    // Leaving IDLE halfway makes the connection unusable.
                    () = signal.wake.notified() => return Ok(()),
                }
            }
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
                    // No answer means that it may have worked.
                    let may_have_run = matches!(error.code.as_str(), "timeout" | "connection_lost");
                    // Tried again later, so one stubborn message holds up no other.
                    core.store.retry_op(change.id, now(), may_have_run)?;
                    if is_offline(&error) || error.code == "server_busy" {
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
    let known = core.store.folder_states(&account.id)?;
    let Some(state) = known.into_iter().find(|state| state.name == name) else {
        return Ok(());
    };
    core.store.kv_set(&first_key(account, name), "0")?;
    core.store.save_folder_state(
        &account.id,
        &FolderState {
            uid_validity,
            last_uid: 0,
            ..state
        },
    )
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

/// Where to go on with reading the days the user asked for, or `None` when that
/// is done and only new mail is left. `progress` is what an unfinished reading
/// left behind, and `target` identifies the one wanted now.
fn window_start(
    last_uid: Option<u32>,
    more_days: bool,
    progress: Option<&str>,
    target: &str,
) -> Option<u32> {
    let progress = progress.filter(|text| !text.is_empty());
    if last_uid.is_some_and(|uid| uid > 0) && !more_days && progress.is_none() {
        return None;
    }
    // Progress made with other days or other numbers is of no use.
    let reached = last_uid
        .and(progress)
        .and_then(|text| text.strip_prefix(target)?.strip_prefix(':')?.parse().ok());
    Some(reached.unwrap_or(0))
}

fn first_key(account: &Account, folder: &str) -> String {
    format!("first_uid:{}:{folder}", account.id)
}

struct Read {
    last_uid: u32,
    new_threads: Vec<ThreadId>,
}

/// Reads and stores the next batch. `None` when there is nothing more.
async fn read_batch(
    core: &Core,
    account: &Account,
    session: &mut ImapSession,
    folder: &str,
    after_uid: u32,
    since_days: u32,
) -> Result<Option<Read>, AppError> {
    let batch = session
        .new_messages(&account.id, folder, after_uid, since_days, BATCH)
        .await?;
    let uids = batch.iter().map(|message| message.uid);
    let (Some(lowest), Some(last_uid)) = (uids.clone().min(), uids.max()) else {
        return Ok(None);
    };
    // Only ever lowered: what is stored below it has to be followed as well.
    let first_key = first_key(account, folder);
    let first_uid = number(core, &first_key)?;
    if first_uid == 0 || lowest < first_uid {
        core.store.kv_set(&first_key, &lowest.to_string())?;
    }
    let store = core.store.clone();
    let report = tauri::async_runtime::spawn_blocking(move || store.ingest(batch, now()))
        .await
        .map_err(|_| AppError::retryable("interrupted", "Saving new mail was interrupted."))??;
    if report.inserted > 0 {
        core.emit(Event::MailChanged);
    }
    Ok(Some(Read {
        last_uid,
        new_threads: report.new_inbox_threads,
    }))
}

/// Reads what arrived after `state.last_uid`, whatever its age: mail that was
/// moved here keeps its old date.
async fn read_new(
    core: &Core,
    account: &Account,
    session: &mut ImapSession,
    folders: &mut Vec<RemoteFolder>,
    state: &mut FolderState,
) -> Result<Vec<ThreadId>, AppError> {
    let mut found = Vec::new();
    while let Some(read) =
        read_batch(core, account, session, &state.name, state.last_uid, 0).await?
    {
        state.last_uid = read.last_uid;
        core.store.save_folder_state(&account.id, state)?;
        found.extend(read.new_threads);
        send_changes(core, account, session, folders).await?;
    }
    Ok(found)
}

pub(crate) async fn sync_folder(
    core: &Core,
    account: &Account,
    session: &mut ImapSession,
    folder: &RemoteFolder,
    folders: &mut Vec<RemoteFolder>,
) -> Result<(), AppError> {
    let settings = core.store.settings()?;
    let status = session.select(&folder.name).await?;
    let known = core
        .store
        .folder_states(&account.id)?
        .into_iter()
        .find(|state| state.name == folder.name && state.uid_validity == status.uid_validity)
        .map(|state| state.last_uid);
    let days_key = format!("days:{}:{}", account.id, folder.name);
    let progress_key = format!("progress:{}:{}", account.id, folder.name);
    let target = format!("{}:{}", settings.sync_days, status.uid_validity);
    let window = window_start(
        known,
        settings.sync_days > number(core, &days_key)?,
        core.store.kv_get(&progress_key)?.as_deref(),
        &target,
    );
    let mut state = FolderState {
        name: folder.name.clone(),
        role: folder.role,
        uid_validity: status.uid_validity,
        last_uid: known.unwrap_or(0),
    };
    if known.is_none() {
        core.store.kv_set(&first_key(account, &folder.name), "0")?;
        core.store.save_folder_state(&account.id, &state)?;
    }

    // Until a folder has been read once, nothing in it is news.
    let read_before = state.last_uid > 0;
    let mut found = Vec::new();
    if read_before {
        found = read_new(core, account, session, folders, &mut state).await?;
    }
    if let Some(mut reached) = window {
        announce(core, account, std::mem::take(&mut found)).await;
        while let Some(read) = read_batch(
            core,
            account,
            session,
            &folder.name,
            reached,
            settings.sync_days,
        )
        .await?
        {
            reached = read.last_uid;
            core.store
                .kv_set(&progress_key, &format!("{target}:{reached}"))?;
            // This can take long. What the user does meanwhile goes out, and
            // new mail does not wait for the end.
            send_changes(core, account, session, folders).await?;
            if read_before {
                let new = read_new(core, account, session, folders, &mut state).await?;
                announce(core, account, new).await;
            }
        }
        // Older mail that was passed over is not new the next time.
        state.last_uid = state
            .last_uid
            .max(reached)
            .max(status.uid_next.saturating_sub(1));
        core.store.save_folder_state(&account.id, &state)?;
        core.store
            .kv_set(&days_key, &settings.sync_days.to_string())?;
        core.store.kv_set(&progress_key, "")?;
    }
    find_waiting(core, account, session, &folder.name).await?;

    let first_uid = number(core, &first_key(account, &folder.name))?;
    follow_changes(core, account, session, folder, first_uid).await?;
    announce(core, account, found).await;
    Ok(())
}

/// Looks up messages whose changes wait until their UID here is known.
async fn find_waiting(
    core: &Core,
    account: &Account,
    session: &mut ImapSession,
    folder: &str,
) -> Result<(), AppError> {
    let mut gave_up = false;
    for id in core.store.waiting_for_uid(&account.id, folder)? {
        match session.find_message(folder, &id).await? {
            Some(uid) => core.store.found_uid(&account.id, folder, &id, uid)?,
            None => {
                gave_up |= core
                    .store
                    .give_up_waiting(&account.id, folder, Some(&id), now())?;
            }
        }
    }
    gave_up |= core
        .store
        .give_up_waiting(&account.id, folder, None, now())?;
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
            "Automatic AI sorting stopped. {}",
            error.message
        )));
    }
}

/// Picks up what changed on the server: read, starred, moved and deleted.
async fn follow_changes(
    core: &Core,
    account: &Account,
    session: &mut ImapSession,
    folder: &RemoteFolder,
    first_uid: u32,
) -> Result<(), AppError> {
    if first_uid == 0 {
        return Ok(());
    }
    let flags = session.flags(&folder.name, first_uid).await?;
    let before = core.store.counts(Some(&account.id), now())?;
    core.store.apply_flags(&account.id, &folder.name, &flags)?;
    if vanished_uid_means_deleted(account.provider) {
        let uids: Vec<u32> = flags.iter().map(|flag| flag.uid).collect();
        core.store
            .retain_uids(&account.id, &folder.name, &uids, first_uid)?;
    }
    let after = core.store.counts(Some(&account.id), now())?;
    if before.inbox_unread != after.inbox_unread
        || before.favourites != after.favourites
        || folder.role == FolderRole::Inbox
    {
        core.emit(Event::MailChanged);
    }
    Ok(())
}

fn number(core: &Core, key: &str) -> Result<u32, AppError> {
    Ok(core
        .store
        .kv_get(key)?
        .and_then(|text| text.parse().ok())
        .unwrap_or(0))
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

    #[test]
    fn a_folder_is_read_once_and_an_interrupted_reading_goes_on() {
        let start = |last_uid, more_days, progress, target| {
            window_start(last_uid, more_days, progress, target)
        };
        assert_eq!(start(None, true, None, "90:7"), Some(0), "first time");
        assert_eq!(start(Some(40), false, None, "90:7"), None);
        assert_eq!(start(Some(40), false, Some(""), "90:7"), None);
        assert_eq!(start(Some(40), true, None, "365:7"), Some(0), "more days");
        assert_eq!(start(Some(0), true, Some("90:7:25"), "90:7"), Some(25));
        // Other days, other numbers, or a folder that was forgotten since.
        assert_eq!(start(Some(0), true, Some("90:7:25"), "365:7"), Some(0));
        assert_eq!(start(Some(0), true, Some("90:7:25"), "90:8"), Some(0));
        assert_eq!(start(None, true, Some("90:7:25"), "90:7"), Some(0));
    }

    #[test]
    fn only_network_trouble_counts_as_offline() {
        assert!(is_offline(&AppError::retryable("unknown_host", "")));
        assert!(!is_offline(&AppError::new("sign_in_failed", "")));
    }
}
