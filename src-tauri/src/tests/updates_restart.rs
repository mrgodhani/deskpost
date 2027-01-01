//! Each way in which a restart for an update can end. The install is a stand-in.
//!
//! Most tests play the outbox by hand and let the clock jump. Nothing real may
//! be waited for then, or it would jump past that.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use sortwren_core::model::*;
use sortwren_mail::testing::{TestCert, serve, step};
use tauri_plugin_updater::Error;
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, timeout};

use super::updates_install::{Mac, StandIn, available, installing, ready, with_update};
use super::{App, account, app, draft};
use crate::state::{Core, lock, now};
use crate::updates::restart::NOTED;
use crate::vault::mail_key;
use crate::{outbox, sync};

type Answer = Result<UpdateRestart, AppError>;

/// Sortwren with an update that is ready, and with its mail open.
struct Desk {
    app: App,
    mac: Mac,
    installer: StandIn,
}

impl Desk {
    /// The clock jumps from here on.
    async fn new() -> Self {
        let desk = Self::in_real_time().await;
        tokio::time::pause();
        desk
    }

    /// For a test that starts the background work. That runs on a clock of its
    /// own, so a wait for it would be over at once if this one jumped.
    async fn in_real_time() -> Self {
        let installer = StandIn::default();
        let mac = with_update(&installer).await;
        Self {
            app: app(),
            mac,
            installer,
        }
    }

    fn core(&self) -> &Arc<Core> {
        &self.app.core
    }

    fn click(&self, saved: bool) -> JoinHandle<Answer> {
        let (updates, core) = (self.mac.updates.clone(), self.app.core.clone());
        tokio::spawn(async move { updates.restart(|| Some(core.clone()), saved).await })
    }

    async fn restart(&self, saved: bool) -> Answer {
        answer(self.click(saved)).await
    }

    /// Queued now, with the full time to undo it.
    fn send(&self, subject: &str) -> OutboxItem {
        self.core().queue_draft(draft(subject), None).unwrap()
    }

    /// The outbox takes what is due by then. The caller holds the lock.
    fn goes_out(&self, item: &OutboxItem) {
        let due = self.core().store.due_outbox(item.send_at).unwrap();
        assert!(due.iter().any(|due| due.id == item.id));
    }

    fn status(&self) -> UpdateStatus {
        self.mac.updates.state().status
    }

    fn syncs(&self) -> usize {
        lock(&self.core().workers).len()
    }

    /// Waits for it in real time.
    async fn starts_again(&self) {
        timeout(Duration::from_secs(10), async {
            while self.mac.restarts.load(Ordering::SeqCst) == 0 {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    }

    /// Nothing was installed, and another try can work at once.
    #[track_caller]
    fn goes_on_as_before(&self) {
        assert_eq!(self.status(), ready());
        assert!(lock(&self.installer.installed).is_empty());
        assert_eq!(self.mac.restarts.load(Ordering::SeqCst), 0);
        assert_eq!(self.core().store.kv_get(NOTED).unwrap(), None);
    }

    #[track_caller]
    fn is_free(&self) {
        assert!(self.core().sending.try_lock().is_ok());
    }
}

/// Fails instead of waiting for ever.
async fn answer(call: JoinHandle<Answer>) -> Answer {
    let answer = timeout(Duration::from_secs(120), call).await;
    answer.expect("an answer").unwrap()
}

fn waiting() -> UpdateStatus {
    UpdateStatus::Waiting {
        version: "99.0.0".into(),
    }
}

fn not_installed(ready: bool, old_app: Option<&str>) -> UpdateStatus {
    UpdateStatus::NotInstalled {
        version: "99.0.0".into(),
        ready,
        old_app: old_app.map(Into::into),
    }
}

const MOMENT: Duration = Duration::from_secs(1);

// ---------- It works ----------

#[tokio::test]
async fn the_steps_come_in_their_order() {
    let desk = Desk::new().await;
    sync::start(desk.core(), "a");
    let message = desk.send("Hi");

    let first = desk.click(false);
    sleep(MOMENT).await;
    assert_eq!(desk.status(), waiting());
    assert!(!first.is_finished());
    let sending = desk.core().sending.lock().await;
    desk.goes_out(&message);
    sleep(MOMENT).await;
    assert!(!first.is_finished(), "it is going out");
    desk.core().store.finish_send(message.id).unwrap();
    sleep(MOMENT).await;
    assert!(!first.is_finished(), "its copy is still being saved");
    drop(sending);
    assert_eq!(answer(first).await.unwrap(), UpdateRestart::Save);
    assert!(lock(&desk.installer.installed).is_empty());
    assert_eq!(desk.syncs(), 1);

    let (core, restarts) = (desk.core().clone(), desk.mac.restarts.clone());
    let seen = Arc::new(std::sync::Mutex::new(None));
    let saw = seen.clone();
    *lock(&desk.installer.during) = Some(Box::new(move || {
        *lock(&saw) = Some((
            core.sending.try_lock().is_err(),
            lock(&core.workers).len(),
            core.store.kv_get(NOTED).unwrap(),
            restarts.load(Ordering::SeqCst),
        ));
    }));
    let second = desk.click(true);
    sleep(MOMENT).await;
    // Held, no sync, noted, and not started again yet.
    let expected = (true, 0, Some("99.0.0".to_owned()), 0);
    assert_eq!(*lock(&seen), Some(expected));
    assert_eq!(*lock(&desk.installer.installed), ["99.0.0"]);
    assert_eq!(desk.mac.restarts.load(Ordering::SeqCst), 1);
    assert_eq!(*lock(&desk.mac.told), [waiting(), installing()]);

    // Whatever comes now: nothing goes out until Sortwren ends, and it is told
    // to do so once.
    sleep(Duration::from_secs(600)).await;
    desk.mac.updates.cancel().unwrap();
    assert!(!second.is_finished());
    assert!(desk.core().sending.try_lock().is_err());
    assert_eq!(
        desk.restart(false).await.unwrap_err().code,
        "update_not_ready"
    );
    assert_eq!(desk.status(), installing());
    assert_eq!(desk.mac.restarts.load(Ordering::SeqCst), 1);
    second.abort();
}

#[tokio::test]
async fn nothing_is_shown_as_waiting_without_a_message() {
    let desk = Desk::new().await;
    // An earlier failure and one for tomorrow block nothing.
    let failed = desk.send("Failed");
    desk.core().store.fail_send(failed.id, "No.").unwrap();
    let tomorrow = Some(now() + 86_400_000);
    let later = desk.core().queue_draft(draft("Later"), tomorrow).unwrap();
    // Cut off by an error of the database, long ago.
    let cut_off = desk.send("Cut off");
    desk.goes_out(&cut_off);

    let started = Instant::now();
    assert_eq!(desk.restart(false).await.unwrap(), UpdateRestart::Save);
    assert_eq!(started.elapsed(), Duration::ZERO);
    assert!(lock(&desk.mac.told).is_empty());
    let second = desk.click(true);
    sleep(MOMENT).await;
    assert_eq!(desk.mac.restarts.load(Ordering::SeqCst), 1);
    // They are all there for the next start.
    let kept = desk.core().store.outbox().unwrap();
    assert_eq!(kept.len(), 3);
    assert!(kept.iter().any(|item| item.send_at == later.send_at));
    second.abort();
}

#[tokio::test]
async fn without_an_open_mailbox_it_only_looks_and_installs() {
    let desk = Desk::new().await;
    let updates = &desk.mac.updates;
    assert_eq!(
        updates.restart(|| None, false).await.unwrap(),
        UpdateRestart::Save
    );
    let endless = timeout(MOMENT, updates.restart(|| None, true)).await;
    assert!(endless.is_err());
    assert_eq!(*lock(&desk.installer.installed), ["99.0.0"]);
    assert_eq!(desk.mac.restarts.load(Ordering::SeqCst), 1);

    // It fails there too.
    tokio::time::resume();
    let desk = Desk::new().await;
    let updates = &desk.mac.updates;
    *lock(&desk.installer.failure) = Some(Error::BinaryNotFoundInArchive);
    updates.restart(|| None, false).await.unwrap();
    let error = updates.restart(|| None, true).await.unwrap_err();
    assert_eq!(error.code, "update_not_installed");
    assert_eq!(desk.status(), not_installed(true, None));
}

/// It sends what was due at once.
#[tokio::test]
async fn a_mailbox_that_opens_during_the_install_is_waited_for() {
    let desk = Desk::new().await;
    let opened = Arc::new(std::sync::Mutex::new(None));
    let (mailbox, core) = (opened.clone(), desk.core().clone());
    *lock(&desk.installer.during) = Some(Box::new(move || *lock(&mailbox) = Some(core)));
    let updates = desk.mac.updates.clone();
    updates.restart(|| None, false).await.unwrap();
    let sending = desk.core().sending.lock().await;
    let second = tokio::spawn(async move { updates.restart(|| lock(&opened).clone(), true).await });
    sleep(MOMENT).await;
    assert_eq!(*lock(&desk.installer.installed), ["99.0.0"]);
    assert_eq!(desk.mac.restarts.load(Ordering::SeqCst), 0);
    drop(sending);
    sleep(MOMENT).await;
    assert_eq!(desk.mac.restarts.load(Ordering::SeqCst), 1);
    assert!(desk.core().sending.try_lock().is_err());
    second.abort();
}

// ---------- It ends while it waits ----------

#[tokio::test]
async fn taking_the_message_back_ends_it() {
    let desk = Desk::new().await;
    let message = desk.send("Hi");
    desk.send("Another");
    let first = desk.click(false);
    sleep(MOMENT).await;
    let back = desk.core().take_back(message.id).unwrap();
    assert_eq!(back.subject, "Hi");
    assert_eq!(answer(first).await.unwrap(), UpdateRestart::Ended);
    desk.goes_on_as_before();
    // The interface does not call now. If it did, nothing would happen.
    assert!(desk.restart(true).await.is_err());
    desk.goes_on_as_before();
    // What was taken back stays a draft, and the other one is still due.
    assert_eq!(desk.core().store.drafts().unwrap().len(), 1);
    assert_eq!(desk.core().store.outbox().unwrap().len(), 1);
}

#[tokio::test]
async fn a_message_on_its_way_cannot_be_taken_back_and_ends_nothing() {
    let desk = Desk::new().await;
    let message = desk.send("Hi");
    let first = desk.click(false);
    sleep(MOMENT).await;
    let sending = desk.core().sending.lock().await;
    desk.goes_out(&message);
    let error = desk.core().take_back(message.id).unwrap_err();
    assert_eq!(error.code, "already_sending");
    desk.core().store.finish_send(message.id).unwrap();
    drop(sending);
    assert_eq!(answer(first).await.unwrap(), UpdateRestart::Save);
}

#[tokio::test]
async fn a_message_that_fails_ends_it() {
    let desk = Desk::new().await;
    let message = desk.send("Hi");
    let first = desk.click(false);
    sleep(MOMENT).await;
    desk.goes_out(&message);
    desk.core().store.fail_send(message.id, "No.").unwrap();
    let error = answer(first).await.unwrap_err();
    assert_eq!(error.code, "restart_unsent");
    assert!(error.message.starts_with("\"Hi\" was not sent"));
    desk.goes_on_as_before();
    assert_eq!(desk.core().store.outbox().unwrap().len(), 1);
}

#[tokio::test]
async fn a_message_without_a_subject_is_named_as_in_the_outbox() {
    let desk = Desk::new().await;
    let message = desk.send("");
    let first = desk.click(false);
    sleep(MOMENT).await;
    desk.goes_out(&message);
    desk.core().store.fail_send(message.id, "No.").unwrap();
    let error = answer(first).await.unwrap_err();
    let says = error.message;
    assert!(says.starts_with("\"No subject\" was not sent"), "{says}");

    // One that nobody waited for, because it came late.
    let sending = desk.core().sending.lock().await;
    let first = desk.click(false);
    sleep(MOMENT).await;
    let late = desk.send("");
    desk.goes_out(&late);
    let says = answer(first).await.unwrap_err().message;
    assert!(says.starts_with("Sending \"No subject\" takes"), "{says}");
    drop(sending);
}

/// It was due long before the click, and still gets 45 seconds.
#[tokio::test]
async fn a_message_that_was_going_out_already_is_waited_for() {
    let desk = Desk::new().await;
    let due = Some(now() - 3_600_000);
    let message = desk.core().queue_draft(draft("Hi"), due).unwrap();
    let sending = desk.core().sending.lock().await;
    desk.goes_out(&message);
    let first = desk.click(false);
    sleep(Duration::from_secs(40)).await;
    assert_eq!(desk.status(), waiting());
    desk.core().store.fail_send(message.id, "No.").unwrap();
    drop(sending);
    let error = answer(first).await.unwrap_err();
    assert_eq!(error.code, "restart_unsent");
    desk.goes_on_as_before();
}

#[tokio::test]
async fn a_message_that_has_to_wait_for_a_connection_ends_it_and_then_blocks_nothing() {
    let desk = Desk::new().await;
    let message = desk.send("Hi");
    let first = desk.click(false);
    sleep(MOMENT).await;
    desk.goes_out(&message);
    let again = now() + 60_000;
    desk.core().store.postpone_send(message.id, again).unwrap();
    let error = answer(first).await.unwrap_err();
    assert_eq!(error.code, "restart_offline");
    assert!(error.message.starts_with("\"Hi\" has not been sent yet"));
    desk.goes_on_as_before();
    assert_eq!(desk.restart(false).await.unwrap(), UpdateRestart::Save);
}

/// 45 seconds after it was due, not after the click.
#[tokio::test]
async fn a_message_that_takes_too_long_ends_it_and_goes_on() {
    let desk = Desk::new().await;
    let message = desk.send("Hi");
    let started = Instant::now();
    let first = desk.click(false);
    sleep(Duration::from_secs(10)).await;
    let sending = desk.core().sending.lock().await;
    desk.goes_out(&message);
    let error = answer(first).await.unwrap_err();
    let took = started.elapsed().as_secs_f32();
    assert!((54.0..57.0).contains(&took), "{took}");
    assert_eq!(error.code, "restart_slow_send");
    // It may have left.
    assert!(!error.message.contains("not sent"), "{}", error.message);
    desk.goes_on_as_before();
    let kept = &desk.core().store.outbox().unwrap()[0];
    assert_eq!(kept.status, OutboxStatus::Sending, "nobody touched it");
    drop(sending);
}

#[tokio::test]
async fn a_message_that_nobody_sends_ends_it_too() {
    let desk = Desk::new().await;
    desk.send("Hi");
    let error = desk.restart(false).await.unwrap_err();
    assert_eq!(error.code, "restart_slow_send");
    desk.goes_on_as_before();
}

#[tokio::test]
async fn a_message_that_has_left_is_never_called_unsent() {
    let desk = Desk::new().await;
    let message = desk.send("Hi");
    let started = Instant::now();
    let first = desk.click(false);
    sleep(Duration::from_secs(10)).await;
    let sending = desk.core().sending.lock().await;
    desk.goes_out(&message);
    desk.core().store.finish_send(message.id).unwrap();
    let error = answer(first).await.unwrap_err();
    let took = started.elapsed().as_secs_f32();
    assert!((54.0..57.0).contains(&took), "{took}");
    assert_eq!(error.code, "restart_slow_copy");
    assert!(error.message.starts_with("Your message was sent"));
    desk.goes_on_as_before();
    drop(sending);
}

/// Without a time to undo it, a message that comes late goes out at once.
#[tokio::test]
async fn a_late_message_that_takes_too_long_is_not_taken_for_a_copy() {
    let desk = Desk::new().await;
    let message = desk.send("Hi");
    let first = desk.click(false);
    sleep(MOMENT).await;
    let sending = desk.core().sending.lock().await;
    desk.goes_out(&message);
    desk.core().store.finish_send(message.id).unwrap();
    let late = desk.send("Late");
    desk.goes_out(&late);
    let error = answer(first).await.unwrap_err();
    assert_eq!(error.code, "restart_slow_send");
    assert!(error.message.contains("\"Late\""), "{}", error.message);
    drop(sending);
}

/// The outbox stopped at an error before it could note how it went.
#[tokio::test]
async fn a_message_of_which_nobody_knows_ends_it() {
    let desk = Desk::new().await;
    let message = desk.send("Hi");
    let first = desk.click(false);
    sleep(MOMENT).await;
    desk.goes_out(&message);
    let error = answer(first).await.unwrap_err();
    assert_eq!(error.code, "restart_unknown_send");
    desk.goes_on_as_before();
}

#[tokio::test]
async fn erasing_everything_ends_it() {
    let desk = Desk::new().await;
    let taken_back = desk.send("Hi");
    desk.core().take_back(taken_back.id).unwrap();
    desk.send("Hi");
    let first = desk.click(false);
    sleep(MOMENT).await;
    desk.core().erase_all().await.unwrap();
    assert_eq!(answer(first).await.unwrap(), UpdateRestart::Ended);
    desk.goes_on_as_before();

    // Numbers start again. This one was not taken back.
    desk.core().store.insert_account(&account("a")).unwrap();
    let next = desk.send("Next");
    assert_eq!(next.id, taken_back.id);
    let first = desk.click(false);
    sleep(MOMENT).await;
    desk.core().store.finish_send(next.id).unwrap();
    assert_eq!(answer(first).await.unwrap(), UpdateRestart::Save);
}

#[tokio::test]
async fn an_outbox_that_cannot_be_read_ends_it() {
    let desk = Desk::new().await;
    desk.send("Hi");
    let first = desk.click(false);
    sleep(MOMENT).await;
    desk.core().store.close().unwrap();
    assert_eq!(answer(first).await.unwrap_err().code, "database");
    assert_eq!(desk.status(), ready());
    assert_eq!(desk.restart(false).await.unwrap_err().code, "database");
    assert!(lock(&desk.installer.installed).is_empty());
}

/// "Do not restart", and what a window that is loaded again and quitting do.
#[tokio::test]
async fn the_user_can_end_it_until_the_install() {
    let desk = Desk::new().await;
    let message = desk.send("Hi");
    let first = desk.click(false);
    sleep(MOMENT).await;
    desk.mac.updates.cancel().unwrap();
    desk.goes_on_as_before();
    assert_eq!(answer(first).await.unwrap(), UpdateRestart::Ended);
    assert_eq!(*lock(&desk.mac.told), [waiting(), ready()]);
    // The message goes out all the same.
    let kept = &desk.core().store.outbox().unwrap()[0];
    assert_eq!((kept.id, kept.send_at), (message.id, message.send_at));
    desk.core().store.finish_send(message.id).unwrap();

    // While the interface saves the draft.
    assert_eq!(desk.restart(false).await.unwrap(), UpdateRestart::Save);
    desk.mac.updates.cancel().unwrap();
    assert_eq!(desk.restart(true).await.unwrap(), UpdateRestart::Ended);
    desk.goes_on_as_before();

    // While the second call waits for the lock, which it then gets.
    assert_eq!(desk.restart(false).await.unwrap(), UpdateRestart::Save);
    let sending = desk.core().sending.lock().await;
    let second = desk.click(true);
    tokio::task::yield_now().await;
    desk.mac.updates.cancel().unwrap();
    drop(sending);
    assert_eq!(answer(second).await.unwrap(), UpdateRestart::Ended);
    desk.goes_on_as_before();
    desk.is_free();
    // Without an open mailbox too.
    let updates = &desk.mac.updates;
    updates.restart(|| None, false).await.unwrap();
    updates.cancel().unwrap();
    let ended = updates.restart(|| None, true).await.unwrap();
    assert_eq!(ended, UpdateRestart::Ended);
    desk.goes_on_as_before();
}

#[tokio::test]
async fn a_new_click_takes_the_place_of_the_last_one() {
    let desk = Desk::new().await;
    let message = desk.send("Hi");
    let old = desk.click(false);
    sleep(MOMENT).await;
    let new = desk.click(false);
    assert_eq!(answer(old).await.unwrap(), UpdateRestart::Ended);
    assert_eq!(desk.status(), waiting(), "the new one still waits");
    desk.core().store.finish_send(message.id).unwrap();
    assert_eq!(answer(new).await.unwrap(), UpdateRestart::Save);
    desk.mac.updates.cancel().unwrap();
    desk.goes_on_as_before();
}

// ---------- It ends with the second call ----------

#[tokio::test]
async fn a_message_that_comes_late_starts_the_wait_again() {
    let desk = Desk::new().await;
    assert_eq!(desk.restart(false).await.unwrap(), UpdateRestart::Save);
    let late = desk.send("Late");
    sync::start(desk.core(), "a");
    assert_eq!(desk.restart(true).await.unwrap(), UpdateRestart::Again);
    desk.goes_on_as_before();
    desk.is_free();
    assert_eq!(desk.syncs(), 1, "it was never stopped");

    let first = desk.click(false);
    sleep(MOMENT).await;
    assert_eq!(desk.status(), waiting());
    desk.core().store.finish_send(late.id).unwrap();
    assert_eq!(answer(first).await.unwrap(), UpdateRestart::Save);

    // One that already goes out, or its copy.
    let sending = desk.core().sending.lock().await;
    assert_eq!(desk.restart(true).await.unwrap(), UpdateRestart::Again);
    drop(sending);
    assert_eq!(desk.restart(false).await.unwrap(), UpdateRestart::Save);
    let second = desk.click(true);
    sleep(MOMENT).await;
    assert_eq!(desk.mac.restarts.load(Ordering::SeqCst), 1);
    second.abort();
}

#[tokio::test]
async fn it_ends_if_the_interface_does_not_answer_in_time() {
    for late in [false, true] {
        let desk = Desk::new().await;
        // One that the user ended before changes nothing.
        desk.restart(false).await.unwrap();
        desk.mac.updates.cancel().unwrap();
        let message = desk.send("Hi");
        let first = desk.click(false);
        sleep(MOMENT).await;
        desk.core().store.finish_send(message.id).unwrap();
        assert_eq!(answer(first).await.unwrap(), UpdateRestart::Save);
        if late {
            // The same after "again".
            sleep(Duration::from_secs(20)).await;
            desk.send("Late");
            assert_eq!(desk.restart(true).await.unwrap(), UpdateRestart::Again);
        }
        sleep(Duration::from_secs(29)).await;
        assert_eq!(desk.status(), waiting());
        sleep(Duration::from_secs(2)).await;
        desk.goes_on_as_before();
        let error = desk.restart(true).await.unwrap_err();
        assert_eq!(error.code, "restart_late");
        desk.goes_on_as_before();
        desk.is_free();
        tokio::time::resume();
    }
}

/// The 30 seconds of an earlier restart must not end a later one.
#[tokio::test]
async fn an_old_deadline_ends_nothing_new() {
    let desk = Desk::new().await;
    assert_eq!(desk.restart(false).await.unwrap(), UpdateRestart::Save);
    desk.mac.updates.cancel().unwrap();
    sleep(Duration::from_secs(20)).await;
    assert_eq!(desk.restart(false).await.unwrap(), UpdateRestart::Save);
    sleep(Duration::from_secs(20)).await;
    let second = desk.click(true);
    sleep(MOMENT).await;
    assert_eq!(desk.mac.restarts.load(Ordering::SeqCst), 1);
    second.abort();
}

#[tokio::test]
async fn the_second_call_alone_installs_nothing() {
    let desk = Desk::new().await;
    assert!(desk.restart(true).await.is_err());
    desk.goes_on_as_before();
}

// ---------- The install fails ----------

/// The next call works without restarting the agent.
#[cfg(unix)]
#[tokio::test]
async fn agents_cannot_connect_during_the_install_and_can_again_if_it_fails() {
    use std::os::unix::net::UnixStream;

    use crate::agents::listener::Place;

    let listens = |place: &Place| UnixStream::connect(place.socket()).is_ok();
    for allowed in [true, false] {
        let desk = Desk::in_real_time().await;
        let parent = tempfile::tempdir().unwrap();
        let place = Place::new(parent.path().join("agents"));
        desk.core().agents_at(UpdatePlace::Mac, place.clone());
        desk.core().store.allow_agents(allowed).unwrap();
        desk.core().start().unwrap();
        assert_eq!(listens(&place), allowed);

        let seen = Arc::new(std::sync::Mutex::new(None));
        let (saw, there) = (seen.clone(), place.clone());
        *lock(&desk.installer.during) = Some(Box::new(move || {
            *lock(&saw) = Some(there.socket().exists());
        }));
        *lock(&desk.installer.failure) = Some(Error::BinaryNotFoundInArchive);
        assert_eq!(desk.restart(false).await.unwrap(), UpdateRestart::Save);
        assert_eq!(listens(&place), allowed, "nothing is installed yet");
        desk.restart(true).await.unwrap_err();

        assert_eq!(*lock(&seen), Some(false));
        assert_eq!(listens(&place), allowed);
        assert_eq!(place.folder().exists(), allowed);
        assert!(super::agents::told(&desk.app).is_empty());
        desk.core().close().unwrap();
        assert!(!place.socket().exists());
    }
}

/// The mail file does not answer when the install has failed, so the switch
/// cannot be read. Agents are not kept out until the next restart for that:
/// the switch lets them in as soon as the file answers again.
#[cfg(unix)]
#[tokio::test]
async fn agents_are_not_kept_out_for_good_when_the_switch_is_unread_after_a_failed_install() {
    use std::os::unix::net::UnixStream;

    use sortwren_core::Store;

    use crate::agents::listener::Place;

    let listens = |place: &Place| UnixStream::connect(place.socket()).is_ok();
    let desk = Desk::in_real_time().await;
    let parent = tempfile::tempdir().unwrap();
    let place = Place::new(parent.path().join("agents"));
    desk.core().agents_at(UpdatePlace::Mac, place.clone());
    desk.core().store.allow_agents(true).unwrap();
    desk.core().start().unwrap();
    assert!(listens(&place));
    let core = desk.core().clone();
    *lock(&desk.installer.during) = Some(Box::new(move || core.store.close().unwrap()));
    *lock(&desk.installer.failure) = Some(Error::BinaryNotFoundInArchive);
    assert_eq!(desk.restart(false).await.unwrap(), UpdateRestart::Save);

    desk.restart(true).await.unwrap_err();

    assert!(!listens(&place));
    let other = Store::open_in_memory().unwrap();
    other.insert_account(&account("a")).unwrap();
    desk.core().store.take_over(other);
    desk.core().allow_agents(true).unwrap();
    assert!(listens(&place));
    let state = desk.core().agents_state().unwrap();
    assert!(state.listening);
    assert_eq!(state.not_listening, None);
    desk.core().close().unwrap();
    assert!(!place.socket().exists());
}

/// Sortwren ends right after it, and the new version listens.
#[cfg(unix)]
#[tokio::test]
async fn agents_cannot_connect_once_the_update_is_installed() {
    use crate::agents::listener::Place;

    let desk = Desk::in_real_time().await;
    let parent = tempfile::tempdir().unwrap();
    let place = Place::new(parent.path().join("agents"));
    desk.core().agents_at(UpdatePlace::Mac, place.clone());
    desk.core().store.allow_agents(true).unwrap();
    desk.core().start().unwrap();
    assert!(place.socket().exists());

    assert_eq!(desk.restart(false).await.unwrap(), UpdateRestart::Save);
    let second = desk.click(true);
    desk.starts_again().await;

    assert_eq!(desk.mac.restarts.load(Ordering::SeqCst), 1);
    assert!(!place.socket().exists());
    assert!(
        desk.core().store.agents_allowed().unwrap(),
        "for the new version"
    );
    second.abort();
    desk.core().close().unwrap();
}

#[tokio::test]
async fn after_a_failed_install_everything_goes_on() {
    for (failure, state, code, says) in [
        (
            Error::BinaryNotFoundInArchive,
            not_installed(true, None),
            "update_not_installed",
            "You still have version 0.1.0, and your mail has not changed.",
        ),
        (
            Error::PreviousAppNotRestored("/old/place".into()),
            not_installed(false, Some("/old/place")),
            "update_not_put_back",
            "move Sortwren back from this folder: /old/place",
        ),
    ] {
        let desk = Desk::new().await;
        desk.core().store.insert_account(&account("b")).unwrap();
        sync::start(desk.core(), "a");
        let tomorrow = Some(now() + 86_400_000);
        let later = desk.core().queue_draft(draft("Later"), tomorrow).unwrap();
        *lock(&desk.installer.failure) = Some(failure);
        assert_eq!(desk.restart(false).await.unwrap(), UpdateRestart::Save);
        let error = desk.restart(true).await.unwrap_err();
        assert_eq!(error.code, code);
        assert!(
            error
                .message
                .starts_with("Version 99.0.0 could not be installed")
        );
        assert!(error.message.ends_with(says), "{}", error.message);
        assert_eq!(desk.status(), state);
        assert_eq!(desk.mac.restarts.load(Ordering::SeqCst), 0);
        desk.is_free();
        assert_eq!(desk.syncs(), 2, "of each account");
        let kept = &desk.core().store.outbox().unwrap()[0];
        assert_eq!((kept.id, kept.send_at), (later.id, later.send_at));
        // For the next start.
        let noted = desk.core().store.kv_get(NOTED).unwrap();
        assert_eq!(noted.as_deref(), Some("99.0.0"));

        let again = desk.restart(false).await;
        if state == not_installed(true, None) {
            assert_eq!(again.unwrap(), UpdateRestart::Save);
            let second = desk.click(true);
            sleep(MOMENT).await;
            assert_eq!(desk.mac.restarts.load(Ordering::SeqCst), 1);
            second.abort();
        } else {
            assert_eq!(again.unwrap_err().code, "update_not_ready");
            assert_eq!(desk.status(), state, "the folder stays known");
        }
        sync::stop_all(desk.core());
        tokio::time::resume();
    }
}

#[tokio::test]
async fn an_install_that_breaks_down_is_a_failed_one() {
    let desk = Desk::new().await;
    *lock(&desk.installer.during) = Some(Box::new(|| panic!("on purpose")));
    desk.restart(false).await.unwrap();
    let error = desk.restart(true).await.unwrap_err();
    assert_eq!(error.code, "update_not_installed");
    assert_eq!(desk.status(), not_installed(true, None));
    desk.is_free();
    assert_eq!(desk.syncs(), 1);
    sync::stop_all(desk.core());
}

#[tokio::test]
async fn it_looks_where_the_app_is_before_it_waits_and_before_it_installs() {
    for (offer, says) in [
        (UpdateOffer::Location, "Move it to the Applications folder"),
        (
            UpdateOffer::Changed,
            "because Sortwren was replaced on this Mac while it was running. Quit it and open it again.",
        ),
        (UpdateOffer::Rights, "Ask an administrator"),
    ] {
        for moved_late in [false, true] {
            let desk = Desk::new().await;
            if moved_late {
                desk.restart(false).await.unwrap();
            } else {
                desk.send("Hi");
            }
            *lock(&desk.installer.obstacle) = Some(offer);
            let error = desk.restart(moved_late).await.unwrap_err();
            assert_eq!(error.code, "update_not_installed");
            assert!(error.message.contains(says), "{}", error.message);
            let mut told = lock(&desk.mac.told).clone();
            assert_eq!(told.pop(), Some(available(offer)));
            assert_eq!(told, vec![installing(); usize::from(moved_late)]);
            assert!(lock(&desk.installer.installed).is_empty());
            desk.is_free();
            assert_eq!(desk.syncs(), usize::from(moved_late));
            // The download is gone.
            *lock(&desk.installer.obstacle) = None;
            assert!(!desk.mac.install());
            sync::stop_all(desk.core());
            tokio::time::resume();
        }
    }
}

#[tokio::test]
async fn a_version_that_cannot_be_noted_is_not_installed() {
    let desk = Desk::new().await;
    let message = desk.send("Hi");
    let first = desk.click(false);
    sleep(MOMENT).await;
    desk.core().store.finish_send(message.id).unwrap();
    answer(first).await.unwrap();
    desk.core().store.refuse_writes().unwrap();
    assert!(desk.restart(true).await.is_err());
    desk.goes_on_as_before();
    desk.is_free();
    assert_eq!(desk.syncs(), 1);
    sync::stop_all(desk.core());
}

// ---------- With the real outbox, in real time ----------

/// The undo time is one second.
async fn with_outbox(smtp: u16, password: bool) -> Desk {
    let desk = Desk::in_real_time().await;
    let store = &desk.core().store;
    let mut settings = store.settings().unwrap();
    settings.undo_send_seconds = 1;
    store.save_settings(&settings).unwrap();
    let mut account = account("b");
    account.smtp.port = smtp;
    store.insert_account(&account).unwrap();
    if password {
        let password = Secret("synthetic".into());
        desk.core()
            .vault
            .set(mail_key("b"), password)
            .await
            .unwrap();
    }
    desk.core().start().unwrap();
    desk
}

fn from_b(subject: &str) -> Draft {
    Draft {
        account_id: "b".into(),
        ..draft(subject)
    }
}

#[tokio::test]
async fn a_message_keeps_its_time_to_undo_and_is_sent_once() {
    let ok = "250 OK\r\n";
    let cert = TestCert::self_signed("localhost");
    let steps = vec![
        step("~EHLO", "250-localhost\r\n250 STARTTLS\r\n"),
        step("~STARTTLS", "220 go\r\n").then_tls(),
        step("~EHLO", "250-localhost\r\n250 AUTH PLAIN\r\n"),
        step("~AUTH", "235 OK\r\n"),
        step("~MAIL", ok),
        step("~RCPT", ok),
        step("~DATA", "354 Go\r\n"),
        step("<data>", ok),
        step("~QUIT", "221 Bye\r\n"),
    ];
    let script = serve(&cert, TlsMode::Loopback, "220 ready\r\n", steps).await;
    let desk = with_outbox(script.port, true).await;
    let message = desk.core().queue_draft(from_b("Hi"), None).unwrap();
    let saved = desk.restart(false).await.unwrap();
    assert_eq!(saved, UpdateRestart::Save);
    assert!(now() >= message.send_at, "it did not leave early");
    // It was sent, although its copy could not be saved.
    assert!(desk.core().store.outbox().unwrap().is_empty());
    let said = script.finish().await;
    assert_eq!(
        said.iter()
            .filter(|line| line.contains("Subject: Hi"))
            .count(),
        1
    );
    assert_eq!(*lock(&desk.mac.told), [waiting()]);
    let second = desk.click(true);
    desk.starts_again().await;
    // The outbox still runs. What comes now waits for the next start.
    desk.core()
        .queue_draft(from_b("Next"), Some(now()))
        .unwrap();
    sleep(MOMENT).await;
    let kept = &desk.core().store.outbox().unwrap()[0];
    assert_eq!(kept.status, OutboxStatus::Waiting);
    second.abort();
    desk.core().close().unwrap();
}

#[tokio::test]
async fn the_real_outbox_ends_it_when_it_cannot_send() {
    // Port 1 cannot be reached. Without a password it does not get that far.
    for (password, code, status) in [
        (true, "restart_offline", OutboxStatus::Waiting),
        (false, "restart_unsent", OutboxStatus::Failed),
    ] {
        let desk = with_outbox(1, password).await;
        let message = desk.core().queue_draft(from_b("Hi"), None).unwrap();
        let error = desk.restart(false).await.unwrap_err();
        assert_eq!(error.code, code, "{}", error.message);
        assert!(now() >= message.send_at);
        desk.goes_on_as_before();
        let kept = &desk.core().store.outbox().unwrap()[0];
        assert_eq!((kept.id, kept.status), (message.id, status));
        // It blocks no second try.
        assert_eq!(desk.restart(false).await.unwrap(), UpdateRestart::Save);
        desk.core().close().unwrap();
    }
}

/// Quitting sends at once. It ends the restart first, or Sortwren would open
/// again.
#[tokio::test]
async fn quitting_while_it_waits_sends_the_message_and_starts_nothing() {
    let desk = with_outbox(1, true).await;
    let mut settings = desk.core().store.settings().unwrap();
    settings.undo_send_seconds = 30;
    desk.core().store.save_settings(&settings).unwrap();
    desk.core().queue_draft(from_b("Hi"), None).unwrap();
    let first = desk.click(false);
    sleep(MOMENT).await;
    assert_eq!(desk.status(), waiting());
    desk.mac.updates.cancel().unwrap();
    assert!(outbox::has_unsent(desk.core()));
    outbox::flush(desk.core()).await.unwrap();
    assert_eq!(answer(first).await.unwrap(), UpdateRestart::Ended);
    let kept = &desk.core().store.outbox().unwrap()[0];
    assert!(kept.send_at > now() + 30_000, "it was tried");
    desk.goes_on_as_before();
    desk.core().close().unwrap();
}
