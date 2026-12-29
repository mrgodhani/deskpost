//! Restarts Sortwren as the version that was downloaded. No message is cut off,
//! and "Undo send" keeps its time: a restart waits for what is on its way.
//!
//! The interface calls twice, because only it can save the open draft. Every
//! failure ends the restart, and Sortwren goes on as before.

use std::sync::Arc;
use std::time::Duration;

use sortwren_core::model::{
    AppError, Millis, OutboxStatus, UpdateOffer, UpdateRestart, UpdateState, UpdateStatus,
};
use tokio::time::{Instant, sleep, timeout};

use super::{Event, Updates, not_ready};
use crate::state::{Core, lock, now};
use crate::{LAST_SEND, outbox, sync};

/// Between two looks at the outbox.
const TURN: Duration = Duration::from_millis(200);
/// How long the interface may take to save the draft.
const ANSWER: Duration = Duration::from_secs(30);
/// The version that is being installed, until it runs. The next start compares.
pub(crate) const NOTED: &str = "update_noted";
/// Comes after that version if the user quits, until the next start has said
/// that it failed. A restart notes the version alone: it says so itself.
pub(super) const ON_QUIT: &str = " on quit";

/// How far a restart is.
#[derive(Default)]
pub(super) struct Restart {
    /// One more with each call. So an earlier one can tell that it is over.
    call: u32,
    /// The state to go back to, as long as the restart can be ended.
    before: Option<UpdateStatus>,
    /// The user ended the last one.
    ended: bool,
    /// Sortwren is about to end, and must not start again.
    closing: bool,
}

/// A message that a restart waits for.
struct Leaving {
    id: i64,
    send_at: Millis,
    /// It takes too long after this.
    latest: Instant,
}

impl Updates {
    /// `mailbox` is asked again when needed: the mail may be opened meanwhile.
    pub(super) async fn next(
        self: &Arc<Self>,
        mailbox: impl Fn() -> Option<Arc<Core>> + Send + Sync,
        saved: bool,
    ) -> Result<UpdateRestart, AppError> {
        let Some((call, version)) = self.called(saved)? else {
            return Ok(UpdateRestart::Ended);
        };
        let answer = if saved {
            self.replace(mailbox, call, version).await
        } else {
            self.wait(mailbox(), call, version).await
        };
        if matches!(answer, Ok(UpdateRestart::Save | UpdateRestart::Again)) {
            let updates = self.clone();
            tokio::spawn(async move {
                sleep(ANSWER).await;
                updates.end(call);
            });
        } else {
            self.end(call);
        }
        answer
    }

    /// The number of this call and the version, or nothing if the user has ended
    /// the restart since the last one.
    fn called(&self, saved: bool) -> Result<Option<(u32, String)>, AppError> {
        let mut restart = lock(&self.restart);
        if restart.closing {
            return Ok(None);
        }
        let going = restart.before.clone();
        let before = going.clone().unwrap_or_else(|| self.state().status);
        let (UpdateStatus::Ready { version, .. }
        | UpdateStatus::NotInstalled {
            version,
            ready: true,
            ..
        }) = &before
        else {
            return Err(not_ready());
        };
        let version = version.clone();
        if saved && going.is_none() {
            if restart.ended {
                return Ok(None);
            }
            return Err(AppError::retryable(
                "restart_late",
                "Sortwren did not restart, because saving your draft took too long. The update is still ready. Try again.",
            ));
        }
        *restart = Restart {
            call: restart.call.wrapping_add(1),
            before: Some(before),
            ended: false,
            closing: false,
        };
        Ok(Some((restart.call, version)))
    }

    fn goes_on(&self, call: u32) -> bool {
        let restart = lock(&self.restart);
        restart.call == call && restart.before.is_some()
    }

    /// Ends the restart, unless another call has gone on with it.
    fn end(&self, call: u32) {
        let mut restart = lock(&self.restart);
        if restart.call == call
            && let Some(before) = restart.before.take()
        {
            self.stop_waiting(before);
        }
    }

    /// Ends it for the user. Once the update is being installed, nothing does.
    pub(super) fn end_any(&self) {
        self.end_now(&mut lock(&self.restart));
    }

    /// Ends it for good, because Sortwren is about to end. One that installs
    /// goes on, but starts nothing afterwards.
    pub(super) fn never_restart(&self) {
        let mut restart = lock(&self.restart);
        restart.closing = true;
        self.end_now(&mut restart);
    }

    fn end_now(&self, restart: &mut Restart) {
        if let Some(before) = restart.before.take() {
            restart.ended = true;
            self.stop_waiting(before);
        }
    }

    fn stop_waiting(&self, before: UpdateStatus) {
        if matches!(
            self.state().status,
            UpdateStatus::Waiting { .. } | UpdateStatus::Installing { .. }
        ) {
            self.set(before);
        }
    }

    /// The first call. Nothing is sent early: a message leaves at its own time.
    async fn wait(
        &self,
        core: Option<Arc<Core>>,
        call: u32,
        version: String,
    ) -> Result<UpdateRestart, AppError> {
        if self.offers_only_page(&version) {
            *lock(&self.ready) = None;
            return Err(self.not_installed());
        }
        // Without an open mailbox nothing can be on its way.
        let Some(core) = core else {
            return Ok(UpdateRestart::Save);
        };
        let asked = core.erasures();
        let mut latest = Instant::now() + LAST_SEND;
        // Held while the outbox is read, so that nothing goes out in between.
        let quiet = core.sending.try_lock();
        let leaving: Vec<_> = outbox::leaving(&core, quiet.is_err())?
            .iter()
            .map(|item| {
                let left = u64::try_from(item.send_at - now()).unwrap_or(0);
                let too_late = Instant::now() + Duration::from_millis(left) + LAST_SEND;
                latest = latest.max(too_late);
                Leaving {
                    id: item.id,
                    send_at: item.send_at,
                    latest: too_late,
                }
            })
            .collect();
        drop(quiet);
        loop {
            // While this is held, nothing goes out.
            let quiet = timeout(TURN, core.sending.lock()).await.ok();
            if !self.goes_on(call) || core.erasures() != asked {
                return Ok(UpdateRestart::Ended);
            }
            let items = core.store.outbox()?;
            // After reading them. One that was taken back is noted before it is
            // seen to be gone.
            let taken_back = lock(&core.taken_back).clone();
            if leaving
                .iter()
                .any(|message| taken_back.contains(&message.id))
            {
                return Ok(UpdateRestart::Ended);
            }
            let mut all_left = true;
            for message in &leaving {
                let Some(item) = items.iter().find(|item| item.id == message.id) else {
                    continue;
                };
                let subject = outbox::title(&item.draft.subject);
                match item.status {
                    OutboxStatus::Failed => return Err(unsent(subject)),
                    OutboxStatus::Waiting if item.send_at != message.send_at => {
                        return Err(postponed(subject));
                    }
                    OutboxStatus::Sending if quiet.is_some() => return Err(unknown(subject)),
                    _ if Instant::now() >= message.latest => return Err(slow(subject)),
                    _ => all_left = false,
                }
            }
            if all_left {
                if quiet.is_some() {
                    return Ok(UpdateRestart::Save);
                }
                if Instant::now() >= latest {
                    // Another message, or only the copy of one that was sent.
                    let mut items = items.iter();
                    let going = items.find(|item| item.status == OutboxStatus::Sending);
                    return Err(
                        going.map_or_else(copying, |item| slow(outbox::title(&item.draft.subject)))
                    );
                }
            }
            drop(quiet);
            self.show_waiting(call, &version);
            sleep(TURN).await;
        }
    }

    fn show_waiting(&self, call: u32, version: &str) {
        let restart = lock(&self.restart);
        let going = restart.call == call && restart.before.is_some();
        if going && !matches!(self.state().status, UpdateStatus::Waiting { .. }) {
            self.set(UpdateStatus::Waiting {
                version: version.to_owned(),
            });
        }
    }

    /// The second call. Has no answer if it works.
    async fn replace(
        self: &Arc<Self>,
        mailbox: impl Fn() -> Option<Arc<Core>> + Send + Sync,
        call: u32,
        version: String,
    ) -> Result<UpdateRestart, AppError> {
        let Some(core) = mailbox() else {
            if self.commit(call, &version).is_none() {
                return Ok(UpdateRestart::Ended);
            }
            self.install_now(version).await?;
            // It may be open by now, and send what was due.
            let core = mailbox();
            let _sending = match &core {
                Some(core) => timeout(LAST_SEND, core.sending.lock()).await.ok(),
                None => None,
            };
            return self.start_again().await;
        };
        // Kept until the end, so that nothing goes out any more.
        let Ok(_sending) = timeout(TURN, core.sending.lock()).await else {
            return Ok(UpdateRestart::Again);
        };
        if !outbox::leaving(&core, false)?.is_empty() {
            return Ok(UpdateRestart::Again);
        }
        let accounts = core.store.accounts()?;
        let Some(before) = self.commit(call, &version) else {
            return Ok(UpdateRestart::Ended);
        };
        // It reads the keychain, which may not know the program any more once
        // another one is in its place on the disk.
        sync::stop_all(&core);
        // An agent would otherwise talk to a version that is being replaced.
        // Not even the switch lets one in until this is over.
        core.keep_agents_out();
        let installed = match core.store.kv_set(NOTED, &version) {
            Ok(()) => self.install_now(version).await,
            Err(error) => {
                self.stop_waiting(before);
                Err(error)
            }
        };
        if let Err(error) = installed {
            for account in &accounts {
                sync::start(&core, &account.id);
            }
            core.admit_agents();
            return Err(error);
        }
        self.start_again().await
    }

    /// From here on, only a failure ends the restart. Nothing if it is over.
    fn commit(&self, call: u32, version: &str) -> Option<UpdateStatus> {
        let mut restart = lock(&self.restart);
        if restart.call != call {
            return None;
        }
        let before = restart.before.take()?;
        // Quitting looks at this, and lets the install finish.
        self.set(UpdateStatus::Installing {
            version: version.to_owned(),
        });
        Some(before)
    }

    async fn install_now(self: &Arc<Self>, version: String) -> Result<(), AppError> {
        let updates = self.clone();
        let installed = tokio::task::spawn_blocking(move || updates.install()).await;
        match installed {
            Ok(true) => return Ok(()),
            Ok(false) => {}
            Err(error) => {
                eprintln!("The install was cut off: {error}");
                self.set(UpdateStatus::NotInstalled {
                    version,
                    ready: true,
                    old_app: None,
                });
            }
        }
        Err(self.not_installed())
    }

    /// Never comes back, so that what the caller holds stays held.
    async fn start_again(&self) -> Result<UpdateRestart, AppError> {
        {
            // Locked until it is sent, as it cannot be taken back. If the user
            // quits meanwhile, Sortwren stays closed.
            let restart = lock(&self.restart);
            if !restart.closing {
                (self.emit)(Event::Restart);
            }
        }
        std::future::pending().await
    }

    /// Why, as the state has it.
    fn not_installed(&self) -> AppError {
        let UpdateState {
            status,
            version: running,
            ..
        } = self.state();
        let mut code = "update_not_installed";
        let text = match status {
            UpdateStatus::Available {
                version,
                offer: UpdateOffer::Rights,
            } => format!(
                "Version {version} was not installed, because your user account may not replace Sortwren. Ask an administrator of this Mac to install it."
            ),
            UpdateStatus::Available {
                version,
                offer: UpdateOffer::Changed,
            } => format!(
                "Version {version} was not installed, because Sortwren was replaced on this Mac while it was running. Quit it and open it again."
            ),
            UpdateStatus::Available { version, .. } => format!(
                "Version {version} was not installed, because Sortwren cannot replace itself where it is now. Move it to the Applications folder and open it there."
            ),
            UpdateStatus::NotInstalled {
                version,
                old_app: Some(folder),
                ..
            } => {
                // The interface does not let this text go by itself.
                code = "update_not_put_back";
                format!(
                    "Version {version} could not be installed, and version {running} could not be put back in its place. Your mail has not changed. Before you quit, move Sortwren back from this folder: {folder}"
                )
            }
            UpdateStatus::NotInstalled { version, .. } => format!(
                "Version {version} could not be installed. You still have version {running}, and your mail has not changed."
            ),
            _ => return not_ready(),
        };
        AppError::new(code, text)
    }
}

fn unsent(subject: &str) -> AppError {
    AppError::new(
        "restart_unsent",
        format!(
            "\"{subject}\" was not sent, so Sortwren did not restart. The message is in the Outbox. The update is still ready."
        ),
    )
}

fn postponed(subject: &str) -> AppError {
    AppError::retryable(
        "restart_offline",
        format!(
            "\"{subject}\" has not been sent yet, because its server could not be reached. So Sortwren did not restart. The message stays in the Outbox and is tried again every minute. The update is still ready."
        ),
    )
}

/// It may have left without an answer, so this does not call it unsent.
fn slow(subject: &str) -> AppError {
    AppError::retryable(
        "restart_slow_send",
        format!(
            "Sending \"{subject}\" takes longer than usual, so Sortwren did not restart. The update is still ready. Try again when the message is no longer in the Outbox."
        ),
    )
}

/// Sending was cut off by an error, for example of the database.
fn unknown(subject: &str) -> AppError {
    AppError::new(
        "restart_unknown_send",
        format!(
            "Sortwren could not find out whether \"{subject}\" was sent, so it did not restart. Check your Sent folder. The update is still ready."
        ),
    )
}

fn copying() -> AppError {
    AppError::retryable(
        "restart_slow_copy",
        "Your message was sent, but its copy is still being saved in Sent, so Sortwren did not restart. The update is still ready. Try again in a moment.",
    )
}
