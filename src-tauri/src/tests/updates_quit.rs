//! What quitting does with an update, and what the next start says about it.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use sortwren_core::model::*;
use sortwren_core::{FileKey, Store};
use tauri_plugin_updater::Error;
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, timeout};

use super::updates_install::{
    KEY, Mac, SIGNED, StandIn, available, installing, mac, old_app, plugin, ready, with_update,
};
use super::updates_request::{RECORDED, found};
use super::{App, account, app, app_with, draft};
use crate::state::{Core, lock};
use crate::updates::Updates;
use crate::updates::install::LAST_INSTALL;
use crate::updates::restart::NOTED;
use crate::{outbox, send_last};

const MOMENT: Duration = Duration::from_secs(1);

fn noted(core: &Core) -> Option<String> {
    core.store.kv_get(NOTED).unwrap()
}

/// The main thread waits in `RunEvent::Exit`, the others go on.
fn exit(updates: &Arc<Updates>, core: Option<&Arc<Core>>) -> JoinHandle<()> {
    let (updates, core) = (updates.clone(), core.cloned());
    tokio::task::spawn_blocking(move || updates.exit(core.as_deref()))
}

/// Fails instead of waiting for ever.
async fn ended(exit: JoinHandle<()>) {
    timeout(Duration::from_secs(10), exit)
        .await
        .expect("an end")
        .unwrap();
}

/// Sortwren with an update, of which the state is this.
async fn with(status: UpdateStatus, installer: &StandIn) -> Mac {
    let mac = with_update(installer).await;
    mac.updates.set(status);
    lock(&mac.told).clear();
    mac
}

fn failed(ready: bool) -> UpdateStatus {
    UpdateStatus::NotInstalled {
        version: "99.0.0".into(),
        ready,
        old_app: None,
    }
}

fn ready_again() -> UpdateStatus {
    UpdateStatus::Ready {
        version: "99.0.0".into(),
        on_quit: false,
    }
}

/// One mailbox, from one run of Sortwren to the next.
struct Runs(tempfile::TempDir);

impl Runs {
    fn new() -> Self {
        let runs = Self(tempfile::tempdir().unwrap());
        let store = Store::create(&runs.path(), &Self::key()).unwrap();
        store.insert_account(&account("a")).unwrap();
        runs
    }

    fn path(&self) -> PathBuf {
        self.0.path().join("mail.db")
    }

    fn key() -> FileKey {
        FileKey::new([1; 16], [2; 32])
    }

    fn start(&self) -> App {
        app_with(Store::open(&self.path(), &Self::key()).unwrap())
    }
}

// ---------- Quitting ----------

#[tokio::test]
async fn the_version_is_noted_the_mail_closed_and_then_the_update_installed() {
    let runs = Runs::new();
    let App { core, .. } = runs.start();
    let installer = StandIn::default();
    let mac = with_update(&installer).await;

    let (send, seen) = mpsc::channel();
    let closed = core.clone();
    *lock(&installer.during) = Some(Box::new(move || {
        let closed = closed.store.accounts().is_err();
        send.send((closed, noted(&runs.start().core))).unwrap();
    }));
    ended(exit(&mac.updates, Some(&core))).await;
    let noted = Some("99.0.0 on quit".into());
    assert_eq!(seen.recv().unwrap(), (true, noted));
    assert_eq!(*lock(&installer.installed), ["99.0.0"]);
    assert_eq!(mac.restarts.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn it_is_installed_without_an_open_mailbox_too() {
    let installer = StandIn::default();
    let mac = with_update(&installer).await;
    ended(exit(&mac.updates, None)).await;
    assert_eq!(*lock(&installer.installed), ["99.0.0"]);
    assert_eq!(mac.restarts.load(Ordering::SeqCst), 0);
}

/// The main thread is not needed, as it waits.
#[tokio::test]
async fn the_real_plugin_installs_at_the_end_too() {
    let folder = tempfile::tempdir().unwrap();
    let program = old_app(folder.path());
    let mac = mac(plugin(program.clone(), KEY), RECORDED, vec![found(SIGNED)]).await;
    assert_eq!(mac.check().await, ready());
    ended(exit(&mac.updates, None)).await;
    let new = std::fs::read_to_string(&program).unwrap();
    assert!(new.starts_with("#!"), "{new}");
}

#[tokio::test]
async fn only_an_update_that_is_ready_and_never_failed_is_installed() {
    for status in [
        UpdateStatus::Unchecked,
        ready_again(),
        failed(true),
        failed(false),
        available(UpdateOffer::Rights),
    ] {
        let App { core, .. } = app();
        let installer = StandIn::default();
        let mac = with(status.clone(), &installer).await;
        ended(exit(&mac.updates, Some(&core))).await;
        assert!(core.store.accounts().is_err(), "the mail is closed");
        assert!(lock(&installer.installed).is_empty(), "{status:?}");
        assert!(lock(&mac.told).is_empty(), "{status:?}");
    }
}

/// Nobody would hear of a failure.
#[tokio::test]
async fn what_cannot_be_noted_is_not_installed() {
    let App { core, .. } = app();
    core.store.refuse_writes().unwrap();
    let installer = StandIn::default();
    let mac = with_update(&installer).await;
    ended(exit(&mac.updates, Some(&core))).await;
    assert!(lock(&installer.installed).is_empty());
    assert!(core.store.accounts().is_err(), "the mail is closed");
}

#[tokio::test]
async fn a_failed_install_does_not_keep_sortwren_open() {
    let installer = StandIn::default();
    *lock(&installer.failure) = Some(Error::BinaryNotFoundInArchive);
    let mac = with_update(&installer).await;
    ended(exit(&mac.updates, None)).await;
    assert_eq!(mac.updates.state().status, failed(true));
    assert!(lock(&installer.installed).is_empty());

    // Not even if it breaks down.
    let mac = with_update(&installer).await;
    *lock(&installer.during) = Some(Box::new(|| panic!("on purpose")));
    ended(exit(&mac.updates, None)).await;
}

/// The plugin could ask for a password on the main thread, which waits here.
#[tokio::test]
async fn an_install_that_hangs_is_waited_for_only_so_long() {
    assert_eq!(LAST_INSTALL, Duration::from_secs(30));
    let installer = StandIn::default();
    let mac = with(installing(), &installer).await;
    let (go_on, hangs) = mpsc::channel::<()>();
    *lock(&installer.during) = Some(Box::new(move || {
        let _ = hangs.recv();
    }));
    let updates = mac.updates.clone();
    let started = Instant::now();
    let within = move || updates.install_within(MOMENT / 5);
    tokio::task::spawn_blocking(within).await.unwrap();
    assert!((MOMENT / 5..MOMENT * 5).contains(&started.elapsed()));
    assert!(lock(&installer.installed).is_empty());
    drop(go_on);
}

/// A quit by the system does not ask first.
#[tokio::test]
async fn quitting_ends_a_restart_that_waits_and_installs() {
    for by_the_system in [true, false] {
        let App { core, .. } = app();
        let installer = StandIn::default();
        let mac = with_update(&installer).await;
        core.queue_draft(draft("Hi"), None).unwrap();
        let (updates, mailbox) = (mac.updates.clone(), core.clone());
        let first =
            tokio::spawn(async move { updates.restart(|| Some(mailbox.clone()), false).await });
        while mac.updates.state().status == ready() {
            sleep(MOMENT / 100).await;
        }
        if !by_the_system {
            mac.updates.close();
            assert_eq!(mac.updates.state().status, ready());
            assert_eq!(first.await.unwrap().unwrap(), UpdateRestart::Ended);
            // Nor does a new one start while the message goes out.
            for saved in [false, true] {
                let answer = mac.updates.restart(|| Some(core.clone()), saved).await;
                assert_eq!(answer.unwrap(), UpdateRestart::Ended);
            }
        }
        ended(exit(&mac.updates, Some(&core))).await;
        assert_eq!(*lock(&installer.installed), ["99.0.0"]);
        assert_eq!(mac.restarts.load(Ordering::SeqCst), 0);
    }
}

// ---------- Quitting during the install of a restart ----------

/// A restart in the middle of its install, until `go_on` is dropped.
struct Middle {
    mac: Mac,
    installer: StandIn,
    app: App,
    restart: JoinHandle<Result<UpdateRestart, AppError>>,
    go_on: mpsc::Sender<()>,
}

impl Middle {
    async fn new(open: bool, failure: Option<Error>) -> Self {
        Self::of(app(), open, failure).await
    }

    async fn of(app: App, open: bool, failure: Option<Error>) -> Self {
        let installer = StandIn::default();
        let mac = with_update(&installer).await;
        let (go_on, waits) = mpsc::channel::<()>();
        let (send, mut reached) = tokio::sync::mpsc::unbounded_channel();
        *lock(&installer.during) = Some(Box::new(move || {
            send.send(()).unwrap();
            let _ = waits.recv();
        }));
        *lock(&installer.failure) = failure;
        let (updates, core) = (mac.updates.clone(), open.then(|| app.core.clone()));
        let restart = tokio::spawn(async move {
            let saved = updates.restart(|| core.clone(), false).await;
            assert_eq!(saved.unwrap(), UpdateRestart::Save);
            updates.restart(|| core.clone(), true).await
        });
        reached.recv().await.unwrap();
        Self {
            mac,
            installer,
            app,
            restart,
            go_on,
        }
    }
}

#[tokio::test]
async fn quitting_lets_the_install_finish_and_starts_nothing() {
    for open in [true, false] {
        for fails in [false, true] {
            let failure = fails.then_some(Error::BinaryNotFoundInArchive);
            let Middle {
                mac,
                installer,
                app,
                restart,
                go_on,
            } = Middle::new(open, failure).await;
            assert_eq!(mac.updates.state().status, installing());
            // What Cmd+Q and closing the window do first. A quit by the system
            // goes straight to the end.
            mac.updates.close();
            let started = Instant::now();
            send_last(&app.core, &mac.updates).await;
            assert!(started.elapsed() < MOMENT, "it does not wait for the lock");
            let exit = exit(&mac.updates, open.then_some(&app.core));
            sleep(MOMENT / 5).await;
            assert!(!exit.is_finished(), "it waits for the install");
            drop(go_on);
            ended(exit).await;
            let expected = if fails { failed(true) } else { installing() };
            assert_eq!(mac.updates.state().status, expected);
            sleep(MOMENT / 5).await;
            // Once, and a failed one is not tried again.
            let installed = lock(&installer.installed).len();
            assert_eq!(installed, usize::from(!fails), "open {open}");
            assert_eq!(mac.restarts.load(Ordering::SeqCst), 0, "open {open}");
            assert_eq!(restart.is_finished(), fails);
            restart.abort();
        }
    }
}

/// The system goes straight to the end, without `close`.
#[tokio::test]
async fn a_quit_by_the_system_during_the_install_starts_nothing_either() {
    let middle = Middle::new(true, None).await;
    let exit = exit(&middle.mac.updates, Some(&middle.app.core));
    while middle.app.core.store.accounts().is_ok() {
        sleep(MOMENT / 100).await;
    }
    drop(middle.go_on);
    ended(exit).await;
    sleep(MOMENT / 5).await;
    assert_eq!(*lock(&middle.installer.installed), ["99.0.0"]);
    assert_eq!(middle.mac.restarts.load(Ordering::SeqCst), 0);
    middle.restart.abort();
}

/// A restart comes to the same end, and has installed already.
#[tokio::test]
async fn a_restart_installs_only_once() {
    let middle = Middle::new(true, None).await;
    drop(middle.go_on);
    while middle.mac.restarts.load(Ordering::SeqCst) == 0 {
        sleep(MOMENT / 100).await;
    }
    ended(exit(&middle.mac.updates, Some(&middle.app.core))).await;
    assert_eq!(*lock(&middle.installer.installed), ["99.0.0"]);
    assert_eq!(middle.mac.restarts.load(Ordering::SeqCst), 1);
    middle.restart.abort();
}

/// The message is due in 30 seconds, and nobody waits for that.
#[tokio::test]
async fn quitting_still_sends_what_can_be_undone() {
    let App { core, .. } = app();
    let mac = with_update(&StandIn::default()).await;
    let mut settings = core.store.settings().unwrap();
    settings.undo_send_seconds = 30;
    core.store.save_settings(&settings).unwrap();
    let message = core.queue_draft(draft("Hi"), None).unwrap();
    assert!(outbox::has_unsent(&core));
    send_last(&core, &mac.updates).await;
    let kept = &core.store.outbox().unwrap()[0];
    assert_eq!(kept.id, message.id);
    assert_eq!(kept.status, OutboxStatus::Failed, "it was tried");
}

// ---------- The next start ----------

/// Sortwren 0.1.0 opens a mailbox in which this was noted.
async fn next_start(note: &str) -> (Mac, StandIn, App) {
    let app = app();
    app.core.store.kv_set(NOTED, note).unwrap();
    let installer = StandIn::default();
    let mac = mac(installer.clone(), RECORDED, vec![found(SIGNED)]).await;
    (mac, installer, app)
}

#[tokio::test]
async fn an_update_that_worked_is_reported_once() {
    // Also if an even higher one was put there by hand.
    for note in ["0.1.0", "0.0.9", "0.1.0 on quit"] {
        let (mac, _, App { core, .. }) = next_start(note).await;
        // Again when the window is loaded again.
        for _ in 0..2 {
            mac.updates.mail_opened(&core);
            assert_eq!(*lock(&mac.updated), ["0.1.0"]);
            assert_eq!(noted(&core), None);
        }
        assert!(lock(&mac.told).is_empty());
        let state = mac.updates.state();
        assert_eq!(state.status, UpdateStatus::Unchecked);
        assert_eq!((state.updated_to, state.failed_on_quit), (None, None));
    }
}

#[tokio::test]
async fn nothing_is_said_without_a_note_or_when_it_would_be_said_again() {
    let (mac, _, App { core, .. }) = next_start("0.1.0").await;
    core.store.refuse_writes().unwrap();
    mac.updates.mail_opened(&core);
    assert!(lock(&mac.updated).is_empty());

    let (mac, _, App { core, .. }) = next_start("nonsense").await;
    mac.updates.mail_opened(&core);
    core.store.kv_delete(NOTED).unwrap();
    mac.updates.mail_opened(&core);
    assert!(lock(&mac.updated).is_empty());
    assert!(lock(&mac.told).is_empty());
}

#[tokio::test]
async fn an_update_that_failed_is_never_installed_on_quit_again() {
    let (mac, installer, App { core, .. }) = next_start("99.0.0").await;
    mac.updates.mail_opened(&core);
    assert_eq!(*lock(&mac.told), [failed(false)]);
    assert!(lock(&mac.updated).is_empty());

    // "Try again" downloads it, and a window that is loaded again changes nothing.
    assert_eq!(mac.check().await, ready_again());
    mac.updates.mail_opened(&core);
    assert_eq!(mac.updates.state().status, ready_again());
    assert_eq!(noted(&core).as_deref(), Some("99.0.0"));
    let updates = &mac.updates;
    updates.restart(|| Some(core.clone()), false).await.unwrap();
    updates.cancel().unwrap();
    assert_eq!(mac.updates.state().status, ready_again());
    ended(exit(&mac.updates, Some(&core))).await;
    assert!(lock(&installer.installed).is_empty());
}

/// The button still installs it.
#[tokio::test]
async fn an_update_that_failed_can_be_installed_by_a_restart() {
    let (mac, installer, App { core, .. }) = next_start("99.0.0").await;
    mac.updates.mail_opened(&core);
    assert_eq!(mac.check().await, ready_again());
    let mailbox = || Some(core.clone());
    mac.updates.restart(mailbox, false).await.unwrap();
    let endless = timeout(MOMENT, mac.updates.restart(mailbox, true)).await;
    assert!(endless.is_err());
    assert_eq!(*lock(&installer.installed), ["99.0.0"]);
    assert_eq!(mac.restarts.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn another_version_than_the_one_that_failed_is_installed_on_quit() {
    let (mac, installer, App { core, .. }) = next_start("98.0.0").await;
    mac.updates.mail_opened(&core);
    assert_eq!(mac.check().await, ready());
    ended(exit(&mac.updates, Some(&core))).await;
    assert_eq!(*lock(&installer.installed), ["99.0.0"]);
}

/// It was downloaded on the screen that says so.
#[tokio::test]
async fn a_mailbox_that_opens_late_still_says_what_failed() {
    let (mac, _, App { core, .. }) = next_start("99.0.0").await;
    assert_eq!(mac.check().await, ready());
    mac.updates.mail_opened(&core);
    assert_eq!(mac.updates.state().status, ready_again());

    // In the run in which it failed, the button is another one.
    mac.updates.set(failed(true));
    mac.updates.mail_opened(&core);
    assert_eq!(mac.updates.state().status, failed(true));
}

// ---------- What failed when the user quit ----------

/// What the window hears when it opens the mail, and gets when it asks.
fn says(mac: &Mac) -> Option<String> {
    let said = mac.updates.state().failed_on_quit;
    assert_eq!(*lock(&mac.failed_on_quit), said, "both say the same");
    said
}

/// A new page in the window, which has heard nothing yet.
fn load_again(mac: &Mac, core: &Arc<Core>) {
    mac.updates.window_loads();
    *lock(&mac.failed_on_quit) = None;
    mac.updates.mail_opened(core);
}

/// Sortwren 0.1.0 starts with this mailbox, and its window opens the mail.
async fn starts(runs: &Runs) -> (Mac, StandIn, App) {
    let app = runs.start();
    let installer = StandIn::default();
    let mac = mac(installer.clone(), RECORDED, vec![found(SIGNED)]).await;
    mac.updates.mail_opened(&app.core);
    (mac, installer, app)
}

#[tokio::test]
async fn a_failure_on_quit_is_said_at_the_next_start_and_not_again() {
    let runs = Runs::new();
    let (mac, installer, app) = starts(&runs).await;
    assert_eq!(says(&mac), None);
    assert_eq!(mac.check().await, ready());
    *lock(&installer.failure) = Some(Error::BinaryNotFoundInArchive);
    ended(exit(&mac.updates, Some(&app.core))).await;

    let (mac, _, app) = starts(&runs).await;
    assert_eq!(*lock(&mac.told), [failed(false)]);
    assert_eq!(says(&mac).as_deref(), Some("99.0.0"));
    // An automatic check comes soon, and a window may listen only after it.
    assert_eq!(mac.check().await, ready_again());
    assert_eq!(says(&mac).as_deref(), Some("99.0.0"));

    load_again(&mac, &app.core);
    assert_eq!(says(&mac), None);
    assert_eq!(noted(&app.core).as_deref(), Some("99.0.0"));
    ended(exit(&mac.updates, Some(&app.core))).await;

    let (mac, _, _) = starts(&runs).await;
    assert_eq!(*lock(&mac.told), [failed(false)], "About still shows it");
    assert_eq!(says(&mac), None);
}

/// Another version than the one that failed is installed on quit again.
#[tokio::test]
async fn the_next_failure_is_said_too() {
    let runs = Runs::new();
    runs.start().core.store.kv_set(NOTED, "98.0.0").unwrap();
    let (mac, installer, app) = starts(&runs).await;
    assert_eq!(says(&mac), None);
    assert_eq!(mac.check().await, ready());
    *lock(&installer.failure) = Some(Error::BinaryNotFoundInArchive);
    ended(exit(&mac.updates, Some(&app.core))).await;
    let (mac, ..) = starts(&runs).await;
    assert_eq!(says(&mac).as_deref(), Some("99.0.0"));
}

/// The user has read why, and quitting did not try it.
#[tokio::test]
async fn a_restart_that_failed_is_not_called_a_failure_on_quit() {
    let runs = Runs::new();
    // Also if quitting failed before.
    for note in [None, Some("99.0.0 on quit")] {
        let App { core, .. } = runs.start();
        if let Some(note) = note {
            core.store.kv_set(NOTED, note).unwrap();
        }
        drop(core);
        let (mac, installer, App { core, .. }) = starts(&runs).await;
        mac.check().await;
        *lock(&installer.failure) = Some(Error::BinaryNotFoundInArchive);
        let mailbox = || Some(core.clone());
        mac.updates.restart(mailbox, false).await.unwrap();
        mac.updates.restart(mailbox, true).await.unwrap_err();
        // A window that is loaded again asks in the same run.
        load_again(&mac, &core);
        assert_eq!(says(&mac), None);
        assert_eq!(mac.updates.state().status, failed(true));
        ended(exit(&mac.updates, Some(&core))).await;
        assert!(lock(&installer.installed).is_empty());

        let (mac, ..) = starts(&runs).await;
        assert_eq!(*lock(&mac.told), [failed(false)]);
        assert_eq!(says(&mac), None);
    }
}

/// Nobody was there to read the error then.
#[tokio::test]
async fn a_restart_that_fails_while_the_user_quits_is_one() {
    let runs = Runs::new();
    let failure = Some(Error::BinaryNotFoundInArchive);
    let middle = Middle::of(runs.start(), true, failure).await;
    middle.mac.updates.close();
    let exit = exit(&middle.mac.updates, Some(&middle.app.core));
    while middle.app.core.store.accounts().is_ok() {
        sleep(MOMENT / 100).await;
    }
    drop(middle.go_on);
    ended(exit).await;
    let (mac, ..) = starts(&runs).await;
    assert_eq!(says(&mac).as_deref(), Some("99.0.0"));
}

/// The new version may end before it opens the mail, and the user may put the
/// old one back.
#[tokio::test]
async fn a_restart_that_worked_is_not_called_a_failure_on_quit() {
    let runs = Runs::new();
    let middle = Middle::of(runs.start(), true, None).await;
    drop(middle.go_on);
    while middle.mac.restarts.load(Ordering::SeqCst) == 0 {
        sleep(MOMENT / 100).await;
    }
    ended(exit(&middle.mac.updates, Some(&middle.app.core))).await;
    middle.restart.abort();
    assert_eq!(noted(&runs.start().core).as_deref(), Some("99.0.0"));
    let (mac, ..) = starts(&runs).await;
    assert_eq!(says(&mac), None);
}

/// On the screen that says so, the user may have checked already.
#[tokio::test]
async fn a_mailbox_that_opens_late_still_says_that_quitting_failed() {
    let up_to_date = UpdateStatus::UpToDate { checked_at: 5 };
    for (before, after) in [
        (ready(), ready_again()),
        (up_to_date.clone(), up_to_date),
        (UpdateStatus::NoAnswer, UpdateStatus::NoAnswer),
    ] {
        let (mac, _, App { core, .. }) = next_start("99.0.0 on quit").await;
        mac.updates.set(before);
        mac.updates.mail_opened(&core);
        assert_eq!(mac.updates.state().status, after);
        assert_eq!(says(&mac).as_deref(), Some("99.0.0"));
    }
}

/// Otherwise it would be said at every start.
#[tokio::test]
async fn a_failure_is_not_said_when_that_cannot_be_noted() {
    let (mac, _, App { core, .. }) = next_start("99.0.0 on quit").await;
    core.store.refuse_writes().unwrap();
    mac.updates.mail_opened(&core);
    assert_eq!(*lock(&mac.told), [failed(false)], "About shows it");
    assert_eq!(says(&mac), None);
    assert_eq!(mac.check().await, ready_again());
}
