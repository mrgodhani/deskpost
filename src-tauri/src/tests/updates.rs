//! Updates without a window or an open mailbox.

use std::path::Path;
use std::sync::{Arc, Mutex};

use deskpost_core::model::{UpdateOffer, UpdatePlace, UpdateRestart, UpdateStatus};
use serde_json::json;
use tauri::Config;
use tauri::utils::config::BundleType;

#[cfg(target_os = "macos")]
use super::updates_install::StandIn;
use crate::first_run;
use crate::state::lock;
use crate::updates::{Event, Updates, place, releases};

const APP: &str = "/Applications/Deskpost.app/Contents/MacOS/deskpost";
const DEB: Option<BundleType> = Some(BundleType::Deb);
/// Tauri says this of every program on a Mac.
const MAC: Option<BundleType> = Some(BundleType::App);

fn updates(place: UpdatePlace) -> (Arc<Updates>, Arc<Mutex<Vec<Event>>>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = events.clone();
    let releases = "https://github.com/a/b/releases".into();
    let updates = Updates::new(
        place,
        "1.2.0".into(),
        releases,
        #[cfg(target_os = "macos")]
        StandIn::default(),
        move |event| lock(&seen).push(event),
    );
    (Arc::new(updates), events)
}

#[test]
fn the_place_is_where_the_program_runs() {
    for (system, snap, bundle, program, expected) in [
        (
            "windows",
            false,
            None,
            "C:/Deskpost/deskpost.exe",
            UpdatePlace::MicrosoftStore,
        ),
        (
            "windows",
            false,
            None,
            "C:/code/target/debug/deskpost.exe",
            UpdatePlace::MicrosoftStore,
        ),
        // The snap is made from the .deb, so its program is marked as one.
        (
            "linux",
            true,
            DEB,
            "/snap/deskpost/1/usr/bin/deskpost",
            UpdatePlace::SnapStore,
        ),
        ("linux", false, DEB, "/usr/bin/deskpost", UpdatePlace::Deb),
        (
            "linux",
            false,
            None,
            "/code/target/debug/deskpost",
            UpdatePlace::None,
        ),
        (
            "linux",
            false,
            Some(BundleType::AppImage),
            "/tmp/.mount/deskpost",
            UpdatePlace::None,
        ),
        ("macos", false, MAC, APP, UpdatePlace::Mac),
        (
            "macos",
            false,
            MAC,
            "/Users/a/My Apps/Renamed.app/Contents/MacOS/deskpost",
            UpdatePlace::Mac,
        ),
        (
            "macos",
            false,
            MAC,
            "/code/target/debug/deskpost",
            UpdatePlace::None,
        ),
        (
            "macos",
            false,
            MAC,
            "/code/Contents/MacOS/deskpost",
            UpdatePlace::None,
        ),
        (
            "macos",
            false,
            MAC,
            "/Applications/Deskpost.app/Contents/MacOS/more/deskpost",
            UpdatePlace::None,
        ),
        (
            "macos",
            false,
            MAC,
            "/Applications/Deskpost.app/deskpost",
            UpdatePlace::None,
        ),
        ("macos", false, MAC, "", UpdatePlace::None),
        (
            "freebsd",
            false,
            None,
            "/usr/bin/deskpost",
            UpdatePlace::None,
        ),
    ] {
        let found = place(system, snap, bundle, Path::new(program));
        assert_eq!(found, expected, "{system} {program}");
    }
}

/// Nothing else names the repository, because a rehearsal has one of its own.
#[test]
fn the_releases_are_where_the_configured_feed_is() {
    let real = include_str!("../../tauri.conf.json");
    let config: Config = serde_json::from_str(real).unwrap();
    assert_eq!(
        releases(&config).unwrap(),
        "https://github.com/mrgodhani/deskpost/releases"
    );
    let with = |feed: &str| {
        let updater = json!({ "endpoints": [feed] });
        let config = json!({ "identifier": "a", "plugins": { "updater": updater } });
        releases(&serde_json::from_value(config).unwrap())
    };
    assert_eq!(
        with("https://github.com/a/b/releases/latest/download/latest.json").unwrap(),
        "https://github.com/a/b/releases"
    );
    assert_eq!(with("https://github.com/a/b/latest.json"), None);
    assert_eq!(releases(&Config::default()), None);

    let (updates, _) = updates(UpdatePlace::Deb);
    assert_eq!(
        updates.page().unwrap(),
        "https://github.com/a/b/releases/tag/v1.2.0"
    );
}

#[tokio::test]
async fn only_the_state_answers_where_a_store_or_nobody_updates() {
    for place in [
        UpdatePlace::MicrosoftStore,
        UpdatePlace::SnapStore,
        UpdatePlace::None,
    ] {
        let (updates, events) = updates(place);
        let refused = [
            updates.check().await.unwrap_err(),
            updates.restart(|| None, false).await.unwrap_err(),
            updates.restart(|| None, true).await.unwrap_err(),
            updates.cancel().unwrap_err(),
            updates.page().unwrap_err(),
        ];
        for error in refused {
            assert_eq!(error.code, "updates_elsewhere", "{place:?}");
        }
        let state = updates.state();
        assert_eq!(
            (state.place, state.status),
            (place, UpdateStatus::Unchecked)
        );
        assert!(lock(&events).is_empty());
    }
}

#[tokio::test]
async fn nothing_restarts_without_an_update() {
    for place in [UpdatePlace::Mac, UpdatePlace::Deb] {
        let (updates, _) = updates(place);
        for saved in [false, true] {
            let error = updates.restart(|| None, saved).await.unwrap_err();
            assert_eq!(error.code, "update_not_ready");
        }
        updates.cancel().unwrap();
        assert_eq!(updates.state().status, UpdateStatus::Unchecked);
    }
}

#[test]
fn the_window_hears_each_change() {
    let (updates, events) = updates(UpdatePlace::Mac);
    updates.set(UpdateStatus::Checking);
    let events = lock(&events);
    let [Event::State(told)] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!(told.status, UpdateStatus::Checking);
    assert_eq!(*told, updates.state());
}

/// "Check for Updates…" in the Mac menu. The window opens About and checks.
#[cfg(target_os = "macos")]
#[test]
fn the_menu_asks_the_window() {
    let (updates, events) = updates(UpdatePlace::Mac);
    updates.asked();
    assert!(matches!(lock(&events)[..], [Event::Asked]));
    assert_eq!(updates.state().status, UpdateStatus::Unchecked);
}

/// The item is off then, but not when the mail cannot be opened.
#[test]
fn the_first_run_is_an_open_mailbox_without_an_account() {
    let core = super::app().core;
    assert!(!first_run(None));
    assert!(!first_run(Some(&core)));
    core.store.remove_account("a").unwrap();
    assert!(first_run(Some(&core)));
    core.close().unwrap();
    assert!(!first_run(Some(&core)));
}

/// `src/lib/types.ts` says the same.
#[test]
fn the_interface_reads_these_names() {
    let (updates, _) = updates(UpdatePlace::Mac);
    assert_eq!(
        serde_json::to_value(updates.state()).unwrap(),
        json!({
            "place": "mac",
            "version": "1.2.0",
            "status": { "type": "unchecked" },
            "updatedTo": null,
            "failedOnQuit": null,
        })
    );
    let places = [
        UpdatePlace::MicrosoftStore,
        UpdatePlace::SnapStore,
        UpdatePlace::Deb,
        UpdatePlace::Mac,
        UpdatePlace::None,
    ];
    assert_eq!(
        serde_json::to_value(places).unwrap(),
        json!(["microsoftStore", "snapStore", "deb", "mac", "none"])
    );
    let answers = [
        UpdateRestart::Save,
        UpdateRestart::Ended,
        UpdateRestart::Again,
    ];
    assert_eq!(
        serde_json::to_value(answers).unwrap(),
        json!(["save", "ended", "again"])
    );

    let version = || "1.3.0".to_owned();
    let available = |offer| UpdateStatus::Available {
        version: version(),
        offer,
    };
    let states = [
        UpdateStatus::Checking,
        UpdateStatus::UpToDate { checked_at: 5 },
        UpdateStatus::Downloading {
            version: version(),
            percent: 40,
        },
        UpdateStatus::Ready {
            version: version(),
            on_quit: true,
        },
        UpdateStatus::Waiting { version: version() },
        UpdateStatus::Installing { version: version() },
        available(UpdateOffer::Package),
        available(UpdateOffer::Location),
        available(UpdateOffer::Changed),
        available(UpdateOffer::Rights),
        available(UpdateOffer::Unsigned),
        UpdateStatus::MacTooOld {
            version: version(),
            needs: "15".into(),
        },
        UpdateStatus::NoAnswer,
        UpdateStatus::NotGenuine,
        UpdateStatus::NotInstalled {
            version: version(),
            ready: true,
            old_app: Some("/tmp/old".into()),
        },
    ];
    assert_eq!(
        serde_json::to_value(states).unwrap(),
        json!([
            { "type": "checking" },
            { "type": "upToDate", "checkedAt": 5 },
            { "type": "downloading", "version": "1.3.0", "percent": 40 },
            { "type": "ready", "version": "1.3.0", "onQuit": true },
            { "type": "waiting", "version": "1.3.0" },
            { "type": "installing", "version": "1.3.0" },
            { "type": "available", "version": "1.3.0", "offer": "package" },
            { "type": "available", "version": "1.3.0", "offer": "location" },
            { "type": "available", "version": "1.3.0", "offer": "changed" },
            { "type": "available", "version": "1.3.0", "offer": "rights" },
            { "type": "available", "version": "1.3.0", "offer": "unsigned" },
            { "type": "macTooOld", "version": "1.3.0", "needs": "15" },
            { "type": "noAnswer" },
            { "type": "notGenuine" },
            { "type": "notInstalled", "version": "1.3.0", "ready": true, "oldApp": "/tmp/old" },
        ])
    );
}
