//! Where this copy of Deskpost gets its updates, and how far the next one is.
//! Knows nothing about windows, and works without an open mailbox: an update may
//! be what makes the mail open again.

#[cfg(target_os = "macos")]
pub(crate) mod install;
#[cfg(not(windows))]
pub(crate) mod request;
#[cfg(target_os = "macos")]
pub(crate) mod restart;

use std::path::{Path, PathBuf};
#[cfg(not(windows))]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(not(windows))]
use std::time::Duration;

use deskpost_core::model::{AppError, UpdatePlace, UpdateRestart, UpdateState, UpdateStatus};
#[cfg(not(windows))]
use deskpost_core::model::{Millis, UpdateOffer};
use tauri::Config;
use tauri::utils::config::BundleType;
use tauri::utils::platform::bundle_type;

#[cfg(not(windows))]
use crate::state::now;
use crate::state::{Core, lock};
#[cfg(not(windows))]
use crate::updates::request::Found;
use crate::vault::in_snap;

/// The end of the feed's address. GitHub leads it to the newest stable release.
const FEED: &str = "/latest/download/latest.json";

/// The first automatic check does not compete with opening the mail.
#[cfg(not(windows))]
const FIRST_CHECK: Duration = Duration::from_secs(10);
/// How often the clock is compared. So a computer that slept is not late, and a
/// new answer of the user counts soon.
#[cfg(not(windows))]
const LOOK: Duration = Duration::from_secs(60);
/// From one check to the next, also after one by hand or one that failed.
#[cfg(not(windows))]
const BETWEEN_CHECKS: Millis = 6 * 60 * 60 * 1000;

/// What happened. `lib.rs` tells the window, and restarts the app.
#[derive(Debug, Clone)]
pub enum Event {
    /// `update-state`, after every change.
    State(UpdateState),
    /// `update-asked`: "Check for Updates…" in the Mac menu. Only the interface
    /// can open About.
    #[cfg_attr(
        not(target_os = "macos"),
        expect(dead_code, reason = "only a Mac has this menu")
    )]
    Asked,
    /// The new version is on the disk, and nothing goes out any more.
    #[cfg(target_os = "macos")]
    Restart,
}

/// Where this program runs.
pub fn here() -> UpdatePlace {
    place(std::env::consts::OS, in_snap(), bundle_type(), &program())
}

/// Empty if it is not known. Then nothing can be replaced.
pub fn program() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}

/// The snap comes first, because it is made from the `.deb`. Tauri calls every
/// program on a Mac an app, so only its path tells.
pub(crate) fn place(
    system: &str,
    snap: bool,
    bundle: Option<BundleType>,
    program: &Path,
) -> UpdatePlace {
    match system {
        "windows" => UpdatePlace::MicrosoftStore,
        "linux" if snap => UpdatePlace::SnapStore,
        "linux" if bundle == Some(BundleType::Deb) => UpdatePlace::Deb,
        "macos" if in_app(program) => UpdatePlace::Mac,
        _ => UpdatePlace::None,
    }
}

/// True for `<name>.app/Contents/MacOS/<program>`.
fn in_app(program: &Path) -> bool {
    program
        .parent()
        .filter(|folder| folder.ends_with("Contents/MacOS"))
        .and_then(|folder| folder.ancestors().nth(2)?.extension())
        .is_some_and(|extension| extension == "app")
}

/// The address of the releases, from the one of the feed in `tauri.conf.json`.
/// No other place names the repository: a rehearsal has one of its own.
pub fn releases(config: &Config) -> Option<String> {
    let updater = config.plugins.0.get("updater")?;
    let feed = updater.pointer("/endpoints/0")?.as_str()?;
    feed.strip_suffix(FEED).map(str::to_owned)
}

pub struct Updates {
    state: Mutex<UpdateState>,
    releases: String,
    /// Held during a check.
    #[cfg(not(windows))]
    checking: tokio::sync::Mutex<()>,
    /// When the last check began.
    #[cfg(not(windows))]
    checked: Mutex<Option<Millis>>,
    /// The automatic checks have their timer.
    #[cfg(not(windows))]
    timer: AtomicBool,
    /// Only for tests, see `request::client`.
    #[cfg(not(windows))]
    pub(crate) local: bool,
    #[cfg(target_os = "macos")]
    installer: Box<dyn install::Installer>,
    /// Downloaded and verified. Locked during an install.
    #[cfg(target_os = "macos")]
    ready: Mutex<Option<(request::Release, Vec<u8>)>>,
    #[cfg(target_os = "macos")]
    restart: Mutex<restart::Restart>,
    /// The version that an earlier run could not install. Quitting never
    /// installs it again.
    #[cfg(target_os = "macos")]
    failed: Mutex<Option<String>>,
    emit: Box<dyn Fn(Event) + Send + Sync>,
}

impl Updates {
    pub fn new(
        place: UpdatePlace,
        version: String,
        releases: String,
        #[cfg(target_os = "macos")] installer: impl install::Installer + 'static,
        emit: impl Fn(Event) + Send + Sync + 'static,
    ) -> Self {
        Self {
            state: Mutex::new(UpdateState {
                place,
                version,
                status: UpdateStatus::Unchecked,
                updated_to: None,
                failed_on_quit: None,
            }),
            releases,
            #[cfg(not(windows))]
            checking: tokio::sync::Mutex::default(),
            #[cfg(not(windows))]
            checked: Mutex::default(),
            #[cfg(not(windows))]
            timer: AtomicBool::new(false),
            #[cfg(not(windows))]
            local: false,
            #[cfg(target_os = "macos")]
            installer: Box::new(installer),
            #[cfg(target_os = "macos")]
            ready: Mutex::default(),
            #[cfg(target_os = "macos")]
            restart: Mutex::default(),
            #[cfg(target_os = "macos")]
            failed: Mutex::default(),
            emit: Box::new(emit),
        }
    }

    pub fn state(&self) -> UpdateState {
        lock(&self.state).clone()
    }

    /// Asks for the newest version, or joins the check that is running. Comes
    /// back when that is known, before a download. How it went is in the state.
    pub async fn check(self: &Arc<Self>) -> Result<(), AppError> {
        self.allowed()?;
        #[cfg(not(windows))]
        self.ask().await;
        Ok(())
    }

    #[cfg(not(windows))]
    async fn ask(self: &Arc<Self>) {
        let Ok(_checking) = self.checking.try_lock() else {
            drop(self.checking.lock().await);
            return;
        };
        let state = self.state();
        let keep = match state.status {
            UpdateStatus::Downloading { .. }
            | UpdateStatus::Ready { .. }
            | UpdateStatus::Waiting { .. }
            | UpdateStatus::Installing { .. }
            | UpdateStatus::NotInstalled { ready: true, .. }
            // The user has to put the old app back first.
            | UpdateStatus::NotInstalled {
                old_app: Some(_), ..
            } => return,
            UpdateStatus::Available { offer, .. } => offer == UpdateOffer::Package,
            _ => false,
        };
        *lock(&self.checked) = Some(now());
        if !keep {
            self.set(UpdateStatus::Checking);
        }
        match self.newest(&state).await {
            Ok(Found::Status(status)) => self.set(status),
            #[cfg(target_os = "macos")]
            Ok(Found::Release(release)) => self.offer(release),
            // Found only on a Mac.
            #[cfg(not(target_os = "macos"))]
            Ok(Found::Release(_)) => {}
            Err(error) => {
                eprintln!("Could not look for an update: {error}");
                if !keep {
                    self.set(UpdateStatus::NoAnswer);
                }
            }
        }
    }

    #[cfg(not(windows))]
    async fn newest(&self, state: &UpdateState) -> request::Answer<Found> {
        let client = request::client(&request::FEED, self.local).build()?;
        let url = format!("{}{FEED}", self.releases);
        let feed = request::fetch(&client, &url, &request::FEED, |_| ()).await?;
        let UpdateState { place, version, .. } = state;
        request::read(&feed, &self.releases, *place, version, &request::system())
    }

    /// Installs the update that is ready. See `UpdateRestart` for the two calls.
    /// `mailbox` gives the mail, once it is open.
    #[cfg_attr(not(target_os = "macos"), expect(unused_variables))]
    pub async fn restart(
        self: &Arc<Self>,
        mailbox: impl Fn() -> Option<Arc<Core>> + Send + Sync,
        saved: bool,
    ) -> Result<UpdateRestart, AppError> {
        self.allowed()?;
        #[cfg(target_os = "macos")]
        return self.next(mailbox, saved).await;
        // Only a Mac downloads an update.
        #[cfg(not(target_os = "macos"))]
        Err(not_ready())
    }

    /// Ends a restart that waits for a message or for the interface.
    pub fn cancel(&self) -> Result<(), AppError> {
        self.allowed()?;
        #[cfg(target_os = "macos")]
        self.end_any();
        Ok(())
    }

    /// The window loads, also again. What it was told is no news any more, and it
    /// knows nothing of a restart.
    pub fn window_loads(&self) {
        lock(&self.state).failed_on_quit = None;
        // Refused where there is never one.
        let _ = self.cancel();
    }

    /// Called each time the window opens the mail.
    #[cfg_attr(windows, expect(unused_variables))]
    pub fn mail_opened(self: &Arc<Self>, core: &Arc<Core>) {
        #[cfg(target_os = "macos")]
        if let Err(error) = self.look_back(core) {
            eprintln!("Could not find out how the last update went: {error}");
        }
        #[cfg(not(windows))]
        if self.allowed().is_ok() && !self.timer.swap(true, Ordering::SeqCst) {
            let (updates, core) = (self.clone(), core.clone());
            tokio::spawn(async move {
                tokio::time::sleep(FIRST_CHECK).await;
                loop {
                    updates.check_if_due(&core, now()).await;
                    tokio::time::sleep(LOOK).await;
                }
            });
        }
    }

    /// Asks GitHub only if the user agreed to that. No answer, and settings that
    /// cannot be read, are a no.
    #[cfg(not(windows))]
    pub(crate) async fn check_if_due(self: &Arc<Self>, core: &Core, time: Millis) {
        let settings = core.store.settings();
        if !settings.is_ok_and(|settings| settings.automatic_update_checks == Some(true)) {
            return;
        }
        // Also due if the clock was set back since.
        let recent = lock(&self.checked)
            .is_some_and(|checked| (checked..checked + BETWEEN_CHECKS).contains(&time));
        if !recent {
            self.ask().await;
        }
    }

    /// "Check for Updates…" in the Mac menu.
    #[cfg(target_os = "macos")]
    pub fn asked(&self) {
        (self.emit)(Event::Asked);
    }

    /// True from the moment when a restart cannot be ended any more. Stays true
    /// if the install works.
    pub fn installs(&self) -> bool {
        matches!(self.state().status, UpdateStatus::Installing { .. })
    }

    /// The user quits. A restart that waits is over, and one that installs
    /// starts nothing afterwards.
    pub fn close(&self) {
        #[cfg(target_os = "macos")]
        self.never_restart();
    }

    /// The very end, in `RunEvent::Exit`: closes the mail, then installs the
    /// update that is ready. The system also gets here without `close`.
    pub fn exit(self: &Arc<Self>, core: Option<&Core>) {
        #[cfg(target_os = "macos")]
        let installs = self.installs_at_exit(core);
        // Leaves one file. Otherwise the newest mail would be in a log beside
        // it, which is easily forgotten when the file is copied or renamed.
        if let Some(Err(error)) = core.map(Core::close) {
            eprintln!("The mail database was not closed: {}", error.message);
        }
        #[cfg(target_os = "macos")]
        if installs {
            self.install_within(install::LAST_INSTALL);
        }
    }

    /// The address of the release page: of the version on offer, or of this one.
    /// Made here, so never one from the feed.
    pub fn page(&self) -> Result<String, AppError> {
        self.allowed()?;
        let UpdateState {
            status, version, ..
        } = self.state();
        let version = match status {
            UpdateStatus::Downloading { version, .. }
            | UpdateStatus::Ready { version, .. }
            | UpdateStatus::Waiting { version }
            | UpdateStatus::Installing { version }
            | UpdateStatus::Available { version, .. }
            | UpdateStatus::MacTooOld { version, .. }
            | UpdateStatus::NotInstalled { version, .. } => version,
            _ => version,
        };
        Ok(format!("{}/tag/v{version}", self.releases))
    }

    /// The window hears of the changes in the order in which they happen.
    #[cfg_attr(
        all(windows, not(test)),
        expect(dead_code, reason = "a store updates the app there")
    )]
    pub(crate) fn set(&self, status: UpdateStatus) {
        let mut state = lock(&self.state);
        state.status = status;
        (self.emit)(Event::State(state.clone()));
    }

    fn allowed(&self) -> Result<(), AppError> {
        if lock(&self.state).place.updates_here() {
            return Ok(());
        }
        Err(AppError::new(
            "updates_elsewhere",
            "This copy of Deskpost does not look for updates itself.",
        ))
    }
}

fn not_ready() -> AppError {
    AppError::new(
        "update_not_ready",
        "No update is ready to install. Check for updates first.",
    )
}
