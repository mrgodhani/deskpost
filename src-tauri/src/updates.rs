//! Where this copy of Sortwren gets its updates, and how far the next one is.
//! Knows nothing about windows, and works without an open mailbox: an update may
//! be what makes the mail open again.

#[cfg(target_os = "macos")]
pub(crate) mod install;
#[cfg(not(windows))]
pub(crate) mod request;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[cfg(not(windows))]
use sortwren_core::model::UpdateOffer;
use sortwren_core::model::{AppError, UpdatePlace, UpdateRestart, UpdateState, UpdateStatus};
use tauri::Config;
use tauri::utils::config::BundleType;
use tauri::utils::platform::bundle_type;

use crate::state::lock;
#[cfg(not(windows))]
use crate::updates::request::Found;
use crate::vault::in_snap;

/// The end of the feed's address. GitHub leads it to the newest stable release.
const FEED: &str = "/latest/download/latest.json";

/// What the window hears. `lib.rs` gives each its name there.
#[derive(Debug, Clone)]
pub enum Event {
    /// `update-state`, after every change.
    State(UpdateState),
    /// `update-asked`: "Check for Updates…" in the Mac menu. Only the interface
    /// can open About.
    #[expect(dead_code, reason = "the Mac menu has no such item yet")]
    Asked,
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
    /// Only for tests, see `request::client`.
    #[cfg(not(windows))]
    pub(crate) local: bool,
    #[cfg(target_os = "macos")]
    installer: Box<dyn install::Installer>,
    /// Downloaded and verified. Locked during an install.
    #[cfg(target_os = "macos")]
    ready: Mutex<Option<(request::Release, Vec<u8>)>>,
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
            }),
            releases,
            #[cfg(not(windows))]
            checking: tokio::sync::Mutex::default(),
            #[cfg(not(windows))]
            local: false,
            #[cfg(target_os = "macos")]
            installer: Box::new(installer),
            #[cfg(target_os = "macos")]
            ready: Mutex::default(),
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
    pub async fn restart(&self, _saved: bool) -> Result<UpdateRestart, AppError> {
        self.allowed()?;
        // TODO: install it. Until there is a download, none is ever ready.
        Err(AppError::new(
            "update_not_ready",
            "No update is ready to install. Check for updates first.",
        ))
    }

    /// Ends a restart that waits for a message or for the interface.
    pub fn cancel(&self) -> Result<(), AppError> {
        self.allowed()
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
            "This copy of Sortwren does not look for updates itself.",
        ))
    }
}
