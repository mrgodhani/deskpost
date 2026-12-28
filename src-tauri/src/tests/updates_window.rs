//! That the menu, the window and the end of the app reach the updates. Tauri's
//! stand-in for the system has no real window, so nobody sees one come up here.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sortwren_core::model::*;
use tauri::menu::{MenuItem, MenuItemBuilder};
use tauri::test::{MockRuntime, mock_app};
use tauri::webview::PageLoadEvent;
use tauri::{App as Tauri, Listener, Manager, RunEvent, WebviewWindowBuilder};
use tokio::time::{sleep, timeout};

use super::updates_install::{Mac, StandIn, installing, ready, with_update};
use super::{App, app, draft};
use crate::state::lock;
use crate::updates::Event;
use crate::updates::restart::NOTED;
use crate::{allow_asking, begin, on_load, on_menu, on_run, on_update};

/// Sortwren with an update that is ready, and with its mail open.
struct Window {
    tauri: Tauri<MockRuntime>,
    app: App,
    mac: Mac,
    installer: StandIn,
}

async fn window() -> Window {
    let installer = StandIn::default();
    let mac = with_update(&installer).await;
    let (tauri, app) = (mock_app(), app());
    tauri.manage(mac.updates.clone());
    tauri.manage(app.core.clone());
    Window {
        tauri,
        app,
        mac,
        installer,
    }
}

impl Window {
    fn status(&self) -> UpdateStatus {
        self.mac.updates.state().status
    }

    /// Clicks "Restart to update" while a message can still be undone.
    async fn waits(&self) -> tokio::task::JoinHandle<Result<UpdateRestart, AppError>> {
        self.app.core.queue_draft(draft("Hi"), None).unwrap();
        let (updates, core) = (self.mac.updates.clone(), self.app.core.clone());
        let call = tokio::spawn(async move { updates.restart(|| Some(core.clone()), false).await });
        let waiting = async {
            while !matches!(self.status(), UpdateStatus::Waiting { .. }) {
                sleep(Duration::from_millis(5)).await;
            }
        };
        timeout(Duration::from_secs(5), waiting).await.unwrap();
        call
    }
}

/// Otherwise it would restart although the window no longer shows it.
#[tokio::test]
async fn loading_the_window_again_ends_a_restart() {
    let window = window().await;
    let call = window.waits().await;
    on_load(window.tauri.handle(), PageLoadEvent::Finished);
    assert!(matches!(window.status(), UpdateStatus::Waiting { .. }));
    on_load(window.tauri.handle(), PageLoadEvent::Started);
    assert_eq!(window.status(), ready());
    assert_eq!(call.await.unwrap().unwrap(), UpdateRestart::Ended);
}

/// The window before has said it.
#[tokio::test]
async fn loading_the_window_again_does_not_repeat_what_failed() {
    let window = window().await;
    let store = &window.app.core.store;
    store.kv_set(NOTED, "99.0.0 on quit").unwrap();
    begin(window.tauri.handle(), Ok(window.app.core.clone())).unwrap();
    let says = || window.mac.updates.state().failed_on_quit;
    on_load(window.tauri.handle(), PageLoadEvent::Finished);
    assert_eq!(says().as_deref(), Some("99.0.0"));
    on_load(window.tauri.handle(), PageLoadEvent::Started);
    assert_eq!(says(), None);
    begin(window.tauri.handle(), Ok(window.app.core.clone())).unwrap();
    assert_eq!(says(), None);
    window.app.core.close().unwrap();
}

/// Otherwise Sortwren would open again after Cmd+Q.
#[tokio::test]
async fn quitting_from_the_menu_ends_a_restart_for_good() {
    let window = window().await;
    let call = window.waits().await;
    // Until the test is over, so that the stand-in never has to end.
    let _sending = window.app.core.sending.lock().await;
    on_menu(window.tauri.handle(), "quit");
    assert_eq!(window.status(), ready());
    assert_eq!(call.await.unwrap().unwrap(), UpdateRestart::Ended);
    let core = window.app.core.clone();
    let again = window.mac.updates.restart(|| Some(core.clone()), false);
    assert_eq!(again.await.unwrap(), UpdateRestart::Ended);
    assert_eq!(window.mac.restarts.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn closing_the_window_closes_the_mail_and_installs() {
    let window = window().await;
    let last = WebviewWindowBuilder::new(&window.tauri, "main", tauri::WebviewUrl::default());
    let last = last.build().unwrap();
    window.tauri.run(move |app, event| {
        if matches!(event, RunEvent::Ready) {
            last.close().unwrap();
        }
        on_run(app, event);
    });
    assert_eq!(*lock(&window.installer.installed), ["99.0.0"]);
    assert_eq!(window.mac.updates.state().status, installing());
    assert!(window.app.core.store.accounts().is_err());
}

#[tokio::test]
async fn the_window_hears_what_happens() {
    let window = window().await;
    let app = window.tauri.handle();
    let heard = Arc::new(Mutex::new(Vec::new()));
    for name in ["update-state", "update-asked"] {
        let heard = heard.clone();
        app.listen_any(name, move |event| {
            lock(&heard).push((name, event.payload().to_owned()));
        });
    }
    let state = window.mac.updates.state();
    on_update(app, Event::State(state.clone()));
    on_update(app, Event::Asked);
    let state = serde_json::to_string(&state).unwrap();
    assert_eq!(
        *lock(&heard),
        [("update-state", state), ("update-asked", "null".into())]
    );
    // The stand-in cannot end, and says so with a panic.
    let restart = catch_unwind(AssertUnwindSafe(|| on_update(app, Event::Restart)));
    assert!(restart.is_err(), "nothing was asked to end");
}

/// Off during the first run, which has no place that shows an update.
#[tokio::test]
async fn the_menu_item_is_on_unless_it_is_the_first_run() {
    let window = window().await;
    let (app, core) = (window.tauri.handle(), &window.app.core);
    let item = MenuItemBuilder::with_id("updates", "Check").enabled(false);
    app.manage(item.build(app).unwrap());
    let on = || app.state::<MenuItem<MockRuntime>>().is_enabled().unwrap();

    core.store.remove_account("a").unwrap();
    begin(app, Ok(core.clone())).unwrap();
    assert!(!on());
    core.store.insert_account(&super::account("a")).unwrap();
    allow_asking(app);
    assert!(on(), "after the first account");

    app.state::<MenuItem<MockRuntime>>()
        .set_enabled(false)
        .unwrap();
    begin(app, Ok(core.clone())).unwrap();
    assert!(on(), "at the next start");
    core.close().unwrap();
}
