//! Sends mail when it is due, and brings snoozed conversations back.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use sortwren_core::model::{
    Address, AppError, Draft, DraftKind, FolderRole, Millis, OutboxItem, OutboxStatus,
};
use sortwren_mail::{
    ComposeInput, Consequence, OutgoingAttachment, ReplySource, compose, load_attachments,
};

use crate::state::{Core, Event, now};
use crate::sync::{self, needs_sent_copy};

/// The longest sleep, which also decides how late a snooze can end.
const TURN: Duration = Duration::from_secs(20);
const OFFLINE_RETRY_MS: Millis = 60 * 1000;

pub async fn run(core: Arc<Core>) {
    loop {
        if let Err(error) = turn(&core, now()).await {
            core.emit(Event::Notice(error.message));
        }
        let wait = next_due(&core)
            .map_or(TURN, |at| {
                Duration::from_millis(u64::try_from(at - now()).unwrap_or(0))
            })
            .min(TURN);
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = core.outbox.notified() => {}
        }
    }
}

fn next_due(core: &Core) -> Option<Millis> {
    core.store
        .outbox()
        .ok()?
        .iter()
        .filter(|item| item.status == OutboxStatus::Waiting)
        .map(|item| item.send_at)
        .min()
}

/// Sends what is due at `time` and wakes what was snoozed until then.
pub(crate) async fn turn(core: &Arc<Core>, time: Millis) -> Result<(), AppError> {
    let woken = core.store.wake_snoozed(time)?;
    if !woken.is_empty() {
        core.emit(Event::MailChanged);
        core.emit(Event::NewMail(woken));
    }
    let _sending = core.sending.lock().await;
    let asked = core.erasures();
    let due = core.store.due_outbox(time)?;
    if due.is_empty() {
        return Ok(());
    }
    core.emit(Event::OutboxChanged);
    for item in due {
        deliver(core, item, asked).await?;
        core.emit(Event::OutboxChanged);
        core.emit(Event::MailChanged);
    }
    Ok(())
}

/// What a message is called in a text. The lists show it like this too.
pub(crate) fn title(subject: &str) -> &str {
    match subject.trim() {
        "" => "No subject",
        subject => subject,
    }
}

/// Sends messages still in their undo delay, because the app is about to close.
pub async fn flush(core: &Arc<Core>) -> Result<(), AppError> {
    turn(core, now() + undo_ms(core)?).await
}

/// True when closing now would leave a message the user already sent.
pub fn has_unsent(core: &Core) -> bool {
    core.sending.try_lock().is_err() || leaving(core, false).is_ok_and(|items| !items.is_empty())
}

/// The messages that the user sent and can still undo, and with `sending` those
/// that go out now. One that has to wait longer is not among them.
pub(crate) fn leaving(core: &Core, sending: bool) -> Result<Vec<OutboxItem>, AppError> {
    let soon = now() + undo_ms(core)?;
    let mut items = core.store.outbox()?;
    items.retain(|item| match item.status {
        OutboxStatus::Sending => sending,
        OutboxStatus::Waiting => item.send_at <= soon,
        OutboxStatus::Failed => false,
    });
    Ok(items)
}

fn undo_ms(core: &Core) -> Result<Millis, AppError> {
    Ok(Millis::from(core.store.settings()?.undo_send_seconds) * 1000)
}

/// `asked` is what `erasures` said when the message was taken from the outbox.
async fn deliver(core: &Arc<Core>, item: OutboxItem, asked: u32) -> Result<(), AppError> {
    let subject = title(&item.draft.subject);
    let posted = post(core, &item.draft).await;
    if core.erasures() != asked {
        // Numbers start again then, so this one may be another message by now.
        return Ok(());
    }
    let error = match posted {
        Ok(copy) => {
            core.store.finish_send(item.id)?;
            core.told_waiting.store(false, Ordering::Relaxed);
            if let Some(message) = copy
                && let Err(error) = file_copy(core, &item.draft.account_id, &message).await
            {
                core.emit(Event::Notice(format!(
                    "\"{subject}\" was sent, but no copy could be saved in Sent. {}",
                    error.message
                )));
            }
            sync::nudge(core, Some(&item.draft.account_id), true);
            return Ok(());
        }
        Err(error) => error,
    };
    // Sending again cannot send twice then. A timeout or a lost connection
    // could, and is left for the user to decide.
    if Consequence::of(&error).never_left() {
        match core.store.postpone_send(item.id, now() + OFFLINE_RETRY_MS) {
            // Its account was removed meanwhile, and the message with it.
            Err(error) if error.code == "not_found" => return Ok(()),
            postponed => postponed?,
        }
        if !core.told_waiting.swap(true, Ordering::Relaxed) {
            core.emit(Event::Notice(format!(
                "\"{subject}\" has not been sent yet. {} It stays in the Outbox and is tried again every minute.",
                error.message
            )));
        }
    } else {
        core.store.fail_send(item.id, &error.message)?;
        core.emit(Event::Notice(format!(
            "\"{subject}\" was not sent. {}",
            error.message
        )));
    }
    Ok(())
}

/// Returns the message when a copy still has to be filed under Sent.
async fn post(core: &Core, draft: &Draft) -> Result<Option<Vec<u8>>, AppError> {
    let account = core.store.account(&draft.account_id)?;
    let mut attachments = load_attachments(&draft.attachments).await?;
    let source = match draft.source_message_id {
        None => None,
        Some(id) => {
            let context = core.store.reply_context(id)?;
            if draft.kind == DraftKind::Forward {
                attachments.extend(context.attachments.into_iter().map(|(file, data)| {
                    OutgoingAttachment {
                        filename: file.filename,
                        mime_type: file.mime_type,
                        data,
                    }
                }));
            }
            let original = context.message;
            Some(ReplySource {
                message_id: context.message_id,
                references: context.references,
                from: original.from,
                to: original.to,
                cc: original.cc,
                date: original.date,
                subject: original.subject,
                text: original.text,
            })
        }
    };
    let name = account.display_name.trim();
    let message = compose(&ComposeInput {
        from: Address {
            name: (!name.is_empty()).then(|| name.to_owned()),
            email: account.email.clone(),
        },
        draft: draft.clone(),
        // The body already ends with the signature the user saw while writing.
        signature: String::new(),
        source,
        attachments,
        date: now(),
    })?;
    core.send_message(&account, draft, &message).await?;
    Ok(needs_sent_copy(account.provider).then_some(message))
}

async fn file_copy(core: &Core, account_id: &str, message: &[u8]) -> Result<(), AppError> {
    let account = core.store.account(account_id)?;
    let mut session = core.open_mailbox(&account).await?;
    let folders = session.folders().await?;
    let sent = folders
        .iter()
        .find(|folder| folder.role == FolderRole::Sent)
        .ok_or_else(|| AppError::new("no_sent_folder", "This account has no Sent folder."))?;
    session.append_sent(&sent.name, message).await?;
    session.logout().await;
    Ok(())
}
