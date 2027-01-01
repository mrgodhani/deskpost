//! Downloading an update on a Mac, and replacing the app with the real plugin.
//! Never install into a locked folder here: the plugin would ask for a password.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use deskpost_core::model::{UpdateOffer, UpdatePlace, UpdateStatus};
use serde_json::json;
use tauri::Config;
use tauri::test::{MockRuntime, mock_app, mock_builder, mock_context, noop_assets};
use tauri_plugin_updater::Error;
use tokio::time::{Instant, sleep};

use super::Hook;
use super::updates_request::{RECORDED, RELEASES, Reply, Site, found, page};
use crate::state::lock;
use crate::updates::install::{ARCHIVE, Installer, Plugin};
use crate::updates::request::{Limits, Release, client, fetch};
use crate::updates::{Event, Updates};

pub const SIGNED: &[u8] = include_bytes!("updates/Deskpost_99.0.0_universal.app.tar.gz");
const SIGNATURE: &str = include_str!("updates/Deskpost_99.0.0_universal.app.tar.gz.sig");
pub const KEY: &str = include_str!("updates/test-key.pub");
/// A real key, but another one.
const OTHER_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEM1QzFBMzg5MzFDRUI3RDgKUldUWXQ4NHhpYVBCeGM1c0FVUFVEaW5JK20rUERZNkhCQ08vQm5QR2FzZXJSZnN5SE9TZ3JTUUoK";

/// Notes what it is asked for, and answers as it is told.
#[derive(Clone, Default)]
pub struct StandIn {
    pub obstacle: Arc<Mutex<Option<UpdateOffer>>>,
    /// The next install fails with this.
    pub failure: Arc<Mutex<Option<Error>>>,
    pub installed: Arc<Mutex<Vec<String>>>,
    /// Runs during the next install.
    pub during: Arc<Mutex<Option<Hook>>>,
}

impl Installer for StandIn {
    fn obstacle(&self) -> Option<UpdateOffer> {
        *lock(&self.obstacle)
    }

    fn verify(&self, _: &Release, _: &[u8]) -> Result<(), Error> {
        Ok(())
    }

    fn install(&self, release: &Release, _: &[u8]) -> Result<(), Error> {
        if let Some(hook) = lock(&self.during).take() {
            hook();
        }
        if let Some(error) = lock(&self.failure).take() {
            return Err(error);
        }
        lock(&self.installed).push(release.version.clone());
        Ok(())
    }
}

/// An app in a folder of its own, which only says "old".
pub fn old_app(folder: &Path) -> PathBuf {
    let program = folder.join("Deskpost.app/Contents/MacOS/deskpost");
    fs::create_dir_all(program.parent().unwrap()).unwrap();
    fs::write(&program, "old").unwrap();
    program
}

/// The real plugin, without a window. The running version is 0.1.0.
pub fn plugin(program: PathBuf, key: &str) -> Plugin<MockRuntime> {
    let mut context = mock_context(noop_assets());
    context.config_mut().plugins.0.insert(
        "updater".into(),
        json!({ "endpoints": ["https://updates.invalid"], "pubkey": key }),
    );
    let app = mock_builder().build(context).unwrap().handle().clone();
    app.plugin(tauri_plugin_updater::Builder::new().build())
        .unwrap();
    Plugin::new(app, program)
}

pub struct Mac {
    pub updates: Arc<Updates>,
    pub told: Arc<Mutex<Vec<UpdateStatus>>>,
    /// How often it was asked to start again.
    pub restarts: Arc<AtomicU32>,
    /// The version it was updated to, each time the window hears of it.
    pub updated: Arc<Mutex<Vec<String>>>,
    /// The version that the last event said failed when the user quit.
    pub failed_on_quit: Arc<Mutex<Option<String>>>,
    site: Site,
}

/// Deskpost 0.1.0 on a Mac, and a site that has a feed and what comes after it.
pub async fn mac(installer: impl Installer + 'static, feed: &str, then: Vec<Reply>) -> Mac {
    let site = Site::new(|releases| {
        let mut replies = vec![found(feed.replace(RELEASES, releases))];
        replies.extend(then);
        replies
    })
    .await;
    let told = Arc::new(Mutex::new(Vec::new()));
    let seen = told.clone();
    let restarts = Arc::new(AtomicU32::new(0));
    let counted = restarts.clone();
    let updated = Arc::new(Mutex::new(Vec::new()));
    let heard = updated.clone();
    let failed_on_quit = Arc::new(Mutex::new(None));
    let last = failed_on_quit.clone();
    let releases = site.releases.clone();
    let mut updates = Updates::new(
        UpdatePlace::Mac,
        "0.1.0".into(),
        releases,
        installer,
        move |event| match event {
            Event::State(state) => {
                *lock(&last) = state.failed_on_quit;
                match state.updated_to {
                    Some(version) => lock(&heard).push(version),
                    None => lock(&seen).push(state.status),
                }
            }
            Event::Restart => drop(counted.fetch_add(1, Ordering::SeqCst)),
            Event::Asked => {}
        },
    );
    updates.local = true;
    Mac {
        updates: Arc::new(updates),
        told,
        restarts,
        updated,
        failed_on_quit,
        site,
    }
}

impl Mac {
    /// As a restart does it.
    pub fn install(&self) -> bool {
        self.updates.set(installing());
        self.updates.install()
    }

    /// Checks, and waits for the end of the download.
    pub async fn check(&self) -> UpdateStatus {
        self.updates.check().await.unwrap();
        loop {
            match self.updates.state().status {
                UpdateStatus::Downloading { .. } => sleep(Duration::from_millis(5)).await,
                status => return status,
            }
        }
    }
}

/// The recorded update, downloaded and ready.
pub async fn with_update(installer: &StandIn) -> Mac {
    let mac = mac(installer.clone(), RECORDED, vec![found(SIGNED)]).await;
    assert_eq!(mac.check().await, ready());
    lock(&mac.told).clear();
    mac
}

/// Sends as much of the body at a time, each after a pause.
fn in_parts(body: &[u8], size: usize, pause: Duration) -> Reply {
    let mut reply = page("200 OK", "", body);
    let head = reply[0].1.len() - body.len();
    reply[0].1.truncate(head);
    reply.extend(body.chunks(size).map(|part| (pause, part.to_vec())));
    reply
}

pub fn ready() -> UpdateStatus {
    UpdateStatus::Ready {
        version: "99.0.0".into(),
        on_quit: true,
    }
}

pub fn installing() -> UpdateStatus {
    UpdateStatus::Installing {
        version: "99.0.0".into(),
    }
}

pub fn available(offer: UpdateOffer) -> UpdateStatus {
    UpdateStatus::Available {
        version: "99.0.0".into(),
        offer,
    }
}

#[tokio::test]
async fn the_real_plugin_replaces_the_app() {
    let folder = tempfile::tempdir().unwrap();
    let program = old_app(folder.path());
    let mac = mac(plugin(program.clone(), KEY), RECORDED, vec![found(SIGNED)]).await;
    assert_eq!(mac.check().await, ready());
    assert_eq!(fs::read(&program).unwrap(), b"old", "not before it is told");

    assert!(mac.install());
    let new = fs::read_to_string(&program).unwrap();
    assert!(new.starts_with("#!"), "{new}");
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    // Done once.
    assert!(!mac.install());
}

#[tokio::test]
async fn the_archive_is_fetched_like_the_feed_and_the_check_does_not_wait() {
    // Each part is less than one percent.
    let mut slow = in_parts(SIGNED, 5, Duration::from_millis(1));
    slow[1].0 = Duration::from_millis(100);
    let elsewhere = page("302 Found", "Location: /elsewhere\r\n", b"");
    let mac = mac(StandIn::default(), RECORDED, vec![elsewhere, slow]).await;

    mac.updates.check().await.unwrap();
    let UpdateStatus::Downloading { version, percent } = mac.updates.state().status else {
        panic!("{:?}", mac.updates.state());
    };
    assert_eq!((version.as_str(), percent), ("99.0.0", 0));
    // A second check starts no second download.
    assert_eq!(mac.check().await, ready());
    assert_eq!(mac.check().await, ready());
    assert_eq!(
        mac.site.paths(),
        [
            "/a/b/releases/latest/download/latest.json",
            "/a/b/releases/download/v99.0.0/Deskpost_99.0.0_universal.app.tar.gz",
            "/elsewhere",
        ]
    );
    for request in &lock(&mac.site.requests)[1..] {
        let mut names: Vec<_> = request
            .trim_end()
            .split("\r\n")
            .skip(1)
            .filter(|line| !line.starts_with("host: "))
            .collect();
        names.sort_unstable();
        assert_eq!(
            names,
            ["accept: application/octet-stream", "user-agent: Deskpost"]
        );
    }

    let told = lock(&mac.told);
    let percents: Vec<_> = told
        .iter()
        .filter_map(|status| match status {
            UpdateStatus::Downloading { percent, .. } => Some(*percent),
            _ => None,
        })
        .collect();
    assert!(percents.is_sorted_by(|a, b| a < b), "{percents:?}");
    assert_eq!((percents[0], percents[percents.len() - 1]), (0, 100));
    assert!(percents.len() > 10, "{percents:?}");
}

#[tokio::test]
async fn a_download_that_breaks_off_is_no_answer() {
    let mut cut_off = found(SIGNED);
    cut_off[0].1.truncate(300);
    for reply in [cut_off, page("404 Not Found", "", SIGNED)] {
        let mac = mac(StandIn::default(), RECORDED, vec![reply]).await;
        assert_eq!(mac.check().await, UpdateStatus::NoAnswer);
        assert!(!mac.install());
    }
}

#[tokio::test]
async fn a_silent_download_is_given_up() {
    assert_eq!(ARCHIVE.connect, Duration::from_secs(10));
    assert_eq!(ARCHIVE.silence, Duration::from_secs(60));
    assert_eq!(ARCHIVE.total, Duration::from_secs(30 * 60));
    assert_eq!(ARCHIVE.bytes, 200 * 1024 * 1024);
    let short = Duration::from_millis(200);
    let limits = Limits {
        silence: short,
        ..ARCHIVE
    };
    // Longer than that in all, but never silent for so long.
    let steady = in_parts(b"xxxxxx", 1, short / 3);
    let mut stuck = steady.clone();
    stuck[4].0 = ARCHIVE.silence;
    let site = Site::new(|_| vec![steady, stuck]).await;
    let client = client(&limits, true).build().unwrap();
    let started = Instant::now();
    assert!(
        fetch(&client, &site.releases, &limits, |_| ())
            .await
            .is_ok()
    );
    assert!(started.elapsed() > short);
    let started = Instant::now();
    assert!(
        fetch(&client, &site.releases, &limits, |_| ())
            .await
            .is_err()
    );
    assert!((short..ARCHIVE.silence).contains(&started.elapsed()));
}

/// Each arrives as the feed says, and is still not ours for this version.
#[tokio::test]
async fn what_is_not_ours_is_dropped() {
    let mut changed = SIGNED.to_vec();
    changed[400] ^= 1;
    let renumbered = RECORDED.replace("99.0.0", "99.0.1");
    let unreadable = RECORDED.replace(SIGNATURE.trim(), " ");
    for (what, key, feed, archive) in [
        ("changed file", KEY, RECORDED.to_owned(), &changed[..]),
        ("other key", OTHER_KEY, RECORDED.to_owned(), SIGNED),
        ("old file, new number", KEY, renumbered, SIGNED),
        ("unreadable signature", KEY, unreadable, SIGNED),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let program = old_app(folder.path());
        let mac = mac(plugin(program.clone(), key), &feed, vec![found(archive)]).await;
        assert_eq!(mac.check().await, UpdateStatus::NotGenuine, "{what}");
        assert!(!mac.install(), "{what}");
        assert_eq!(fs::read(&program).unwrap(), b"old", "{what}");
    }
}

/// Also if something in the app changed them after the download.
#[test]
fn the_plugin_verifies_again_before_it_installs() {
    let folder = tempfile::tempdir().unwrap();
    let program = old_app(folder.path());
    let plugin = plugin(program.clone(), KEY);
    let release = |version: &str, signature: &str| Release {
        version: version.into(),
        url: format!("{RELEASES}/download/v{version}/a.tar.gz"),
        signature: signature.trim().into(),
    };
    let genuine = release("99.0.0", SIGNATURE);
    plugin.verify(&genuine, SIGNED).unwrap();
    for (release, archive) in [
        (&genuine, &SIGNED[1..]),
        (&release("99.0.1", SIGNATURE), SIGNED),
        (&release("99.0.0", ""), SIGNED),
        // Not higher than the running one.
        (&release("0.1.0", SIGNATURE), SIGNED),
    ] {
        assert!(plugin.verify(release, archive).is_err());
        assert!(plugin.install(release, archive).is_err());
    }
    assert_eq!(fs::read(&program).unwrap(), b"old");
}

#[tokio::test]
async fn without_a_signature_only_the_page_is_offered() {
    let feed = RECORDED.replace(SIGNATURE.trim(), "");
    let mac = mac(StandIn::default(), &feed, vec![found(SIGNED)]).await;
    assert_eq!(mac.check().await, available(UpdateOffer::Unsigned));
    assert_eq!(mac.site.paths().len(), 1);
    assert!(!mac.install());
}

#[tokio::test]
async fn where_the_app_cannot_be_replaced_only_the_page_is_offered() {
    for offer in [
        UpdateOffer::Location,
        UpdateOffer::Changed,
        UpdateOffer::Rights,
    ] {
        let installer = StandIn::default();
        *lock(&installer.obstacle) = Some(offer);
        let mac = mac(installer, RECORDED, vec![found(SIGNED)]).await;
        assert_eq!(mac.check().await, available(offer));
        assert_eq!(mac.site.paths().len(), 1, "nothing is downloaded");
    }
}

#[tokio::test]
async fn it_looks_again_right_before_an_install() {
    let installer = StandIn::default();
    let mac = mac(installer.clone(), RECORDED, vec![found(SIGNED)]).await;
    assert_eq!(mac.check().await, ready());
    *lock(&installer.obstacle) = Some(UpdateOffer::Rights);
    assert!(!mac.install());
    assert_eq!(mac.updates.state().status, available(UpdateOffer::Rights));
    // The download is gone too.
    *lock(&installer.obstacle) = None;
    assert!(!mac.install());
    assert!(lock(&installer.installed).is_empty());
}

/// By a package manager, for example. It may be newer than the download.
#[tokio::test]
async fn an_app_that_was_changed_on_the_disk_is_never_replaced() {
    let folder = tempfile::tempdir().unwrap();
    let program = old_app(folder.path());
    let app = folder.path().join("Deskpost.app");
    let mac = mac(plugin(program.clone(), KEY), RECORDED, vec![found(SIGNED)]).await;
    assert_eq!(mac.check().await, ready());
    // Kept, so that the new file cannot get the same number.
    fs::rename(&app, folder.path().join("before.app")).unwrap();
    old_app(folder.path());
    fs::write(&program, "newer").unwrap();
    assert!(!mac.install());
    assert_eq!(fs::read(&program).unwrap(), b"newer");
    assert_eq!(mac.updates.state().status, available(UpdateOffer::Changed));
}

/// Nobody knows then whether opening it again would help.
#[test]
fn an_app_that_is_gone_or_cannot_be_read_was_not_replaced() {
    let folder = tempfile::tempdir().unwrap();
    let program = old_app(folder.path());
    let app = folder.path().join("Deskpost.app");
    let start = || Plugin::new(mock_app().handle().clone(), program.clone());
    let running = start();
    assert_eq!(running.obstacle(), None);
    {
        let inside = app.join("Contents");
        let _locked = Locked::new(&["chmod", "000"], ["chmod", "755"], &inside);
        assert_eq!(running.obstacle(), Some(UpdateOffer::Location));
    }
    assert_eq!(running.obstacle(), None);
    fs::remove_dir_all(&app).unwrap();
    assert_eq!(running.obstacle(), Some(UpdateOffer::Location));
    // It was gone at the start already, so it cannot be compared.
    let unknown = start();
    old_app(folder.path());
    assert_eq!(unknown.obstacle(), Some(UpdateOffer::Location));
}

#[tokio::test]
async fn an_install_that_failed_can_be_tried_again() {
    let installer = StandIn::default();
    let mac = mac(installer.clone(), RECORDED, vec![found(SIGNED)]).await;
    mac.check().await;
    *lock(&installer.failure) = Some(Error::BinaryNotFoundInArchive);
    assert!(!mac.install());
    let failed = UpdateStatus::NotInstalled {
        version: "99.0.0".into(),
        ready: true,
        old_app: None,
    };
    assert_eq!(mac.updates.state().status, failed);
    // Only by a restart, not by whoever has waited for this one.
    assert!(!mac.updates.install());
    assert!(mac.install());
    assert_eq!(*lock(&installer.installed), ["99.0.0"]);
    assert_eq!(mac.updates.state().status, installing());
}

/// A second try would find no app in its place, and forget where the old one is.
#[tokio::test]
async fn nothing_is_tried_again_once_the_old_app_is_elsewhere() {
    let installer = StandIn::default();
    let mac = mac(installer.clone(), RECORDED, vec![found(SIGNED)]).await;
    mac.check().await;
    *lock(&installer.failure) = Some(Error::PreviousAppNotRestored("/old".into()));
    assert!(!mac.install());
    let elsewhere = UpdateStatus::NotInstalled {
        version: "99.0.0".into(),
        ready: false,
        old_app: Some("/old".into()),
    };
    assert_eq!(mac.updates.state().status, elsewhere);
    *lock(&installer.obstacle) = Some(UpdateOffer::Rights);
    assert!(!mac.updates.install());
    assert_eq!(mac.check().await, elsewhere);
    assert_eq!(mac.site.paths().len(), 2, "nothing is asked again");
    assert!(lock(&installer.installed).is_empty());
}

/// `/Applications` is one: it belongs to root, and administrators may write there.
#[test]
fn a_folder_of_someone_else_is_fine_if_it_can_be_written_to() {
    let folder = Path::new("/private/tmp");
    assert_eq!(fs::metadata(folder).unwrap().uid(), 0);
    let own = tempfile::Builder::new().suffix(".app").tempdir_in(folder);
    let own = own.unwrap();
    let program = own.path().join("Contents/MacOS/deskpost");
    fs::create_dir_all(program.parent().unwrap()).unwrap();
    fs::write(&program, "old").unwrap();
    let app = mock_app().handle().clone();
    assert_eq!(Plugin::new(app, program).obstacle(), None);
}

/// Undone at the end, or the folder could not be deleted.
struct Locked<'a> {
    undo: [&'a str; 2],
    path: &'a Path,
}

impl<'a> Locked<'a> {
    fn new(lock: &[&str], undo: [&'a str; 2], path: &'a Path) -> Self {
        let locked = Self { undo, path };
        Self::run(lock, path);
        locked
    }

    fn run(command: &[&str], path: &Path) {
        let mut run = Command::new(command[0]);
        assert!(
            run.args(&command[1..])
                .arg(path)
                .status()
                .unwrap()
                .success()
        );
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        Self::run(&self.undo, self.path);
    }
}

/// The plugin would ask for a password in each of these cases.
#[test]
fn an_app_that_macos_would_not_let_go_is_not_replaced() {
    let folder = tempfile::tempdir().unwrap();
    let program = old_app(folder.path());
    let plugin = Plugin::new(mock_app().handle().clone(), program);
    let app = folder.path().join("Deskpost.app");
    let no_list = ["chmod", "-N"];
    for (lock, undo, path) in [
        (
            &["chflags", "uchg"][..],
            ["chflags", "nouchg"],
            folder.path(),
        ),
        (&["chflags", "uchg"], ["chflags", "nouchg"], &app),
        // The system calls these writable.
        (
            &["chflags", "uappnd"],
            ["chflags", "nouappnd"],
            folder.path(),
        ),
        (&["chflags", "uappnd"], ["chflags", "nouappnd"], &app),
        (&["chmod", "+a", "everyone deny delete"], no_list, &app),
        (
            &["chmod", "+a", "everyone deny delete_child"],
            no_list,
            folder.path(),
        ),
    ] {
        assert_eq!(plugin.obstacle(), None);
        let _locked = Locked::new(lock, undo, path);
        assert_eq!(
            plugin.obstacle(),
            Some(UpdateOffer::Rights),
            "{lock:?} {path:?}"
        );
    }
    assert_eq!(plugin.obstacle(), None);
}

/// What stands in the way of an app on this disk image, which is made and
/// attached with these arguments.
fn obstacle_on(image: &[&str], attach: &[&str]) -> Option<UpdateOffer> {
    let folder = tempfile::tempdir().unwrap();
    let hdiutil = |arguments: &[&str]| {
        let mut command = Command::new("hdiutil");
        command.current_dir(folder.path()).args(arguments);
        let mut done = command.output().unwrap();
        // macOS can be too busy for a disk image, which passes within seconds.
        for seconds in [2, 5] {
            let said = String::from_utf8_lossy(&done.stderr);
            let busy = ["Resource busy", "Resource temporarily unavailable"];
            if done.status.success() || !busy.iter().any(|text| said.contains(text)) {
                break;
            }
            std::thread::sleep(Duration::from_secs(seconds));
            done = command.output().unwrap();
            // It can say that it is busy and detach the image all the same.
            let gone = "detach failed - No such file or directory";
            if String::from_utf8_lossy(&done.stderr).contains(gone) {
                return;
            }
        }
        assert!(done.status.success(), "{done:?}");
    };
    old_app(&folder.path().join("files"));
    fs::create_dir(folder.path().join("volume")).unwrap();
    hdiutil(&[&["create", "-srcfolder", "files"], image, &["a.dmg"]].concat());
    let mount = ["-nobrowse", "-mountpoint", "volume", "a.dmg"];
    hdiutil(&[&["attach"], attach, &mount].concat());
    let program = folder
        .path()
        .join("volume/Deskpost.app/Contents/MacOS/deskpost");
    let app = mock_app().handle().clone();
    let obstacle = Plugin::new(app, program).obstacle();
    hdiutil(&["detach", "-force", "volume"]);
    obstacle
}

/// As when it is opened from the disk image, or from where macOS puts an app
/// that was not moved since its download.
#[test]
fn a_read_only_volume_is_not_written_to() {
    let obstacle = obstacle_on(&["-fs", "APFS"], &["-readonly"]);
    assert_eq!(obstacle, Some(UpdateOffer::Location));
}

/// The plugin would move the old app away first there, and then the new one to
/// its place. If the Mac went off in between, there would be no app.
#[test]
fn a_volume_that_cannot_swap_two_folders_is_not_written_to() {
    let writable = ["-format", "UDRW", "-fs"];
    let on = |system| obstacle_on(&[&writable[..], &[system]].concat(), &[]);
    assert_eq!(on("APFS"), None);
    assert_eq!(on("HFS+"), Some(UpdateOffer::Location));
}

/// Without a key in it, the app would not even start on a Mac.
#[test]
fn the_plugin_accepts_the_configuration_of_the_app() {
    let config: Config = serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
    let updater = config.plugins.0["updater"].clone();
    let updater: tauri_plugin_updater::Config = serde_json::from_value(updater).unwrap();
    assert!(!updater.pubkey.is_empty());
    assert!(updater.require_signed_version);
    assert!(!updater.allow_downgrades);
    assert_eq!(updater.endpoints.len(), 1);
}

#[test]
fn the_interface_may_not_use_the_plugin() {
    let allowed = include_str!("../../capabilities/main.json");
    assert!(!allowed.contains("updater"));
}
