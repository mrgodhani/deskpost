//! Where this copy of Sortwren gets its updates, and how far the next one is.
//! Knows nothing about windows, and works without an open mailbox: an update may
//! be what makes the mail open again.

use std::path::Path;
use std::sync::Mutex;

use sortwren_core::model::{AppError, UpdatePlace, UpdateRestart, UpdateState, UpdateStatus};
use tauri::utils::config::BundleType;
use tauri::utils::platform::bundle_type;

use crate::state::lock;
use crate::vault::in_snap;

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
    // Without its path, nothing could be replaced.
    let program = std::env::current_exe().unwrap_or_default();
    place(std::env::consts::OS, in_snap(), bundle_type(), &program)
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

pub struct Updates {
    state: Mutex<UpdateState>,
    emit: Box<dyn Fn(Event) + Send + Sync>,
}

impl Updates {
    pub fn new(
        place: UpdatePlace,
        version: String,
        emit: impl Fn(Event) + Send + Sync + 'static,
    ) -> Self {
        Self {
            state: Mutex::new(UpdateState {
                place,
                version,
                status: UpdateStatus::Unchecked,
                updated_to: None,
            }),
            emit: Box::new(emit),
        }
    }

    pub fn state(&self) -> UpdateState {
        lock(&self.state).clone()
    }

    /// Asks for the newest version, or joins the check that is running. Comes
    /// back when that is known, before a download. How it went is in the state.
    pub async fn check(&self) -> Result<(), AppError> {
        self.allowed()?;
        // TODO: ask GitHub. Until then this says that it cannot, and asks nobody.
        Err(unfinished())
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
    pub fn page(&self) -> Result<String, AppError> {
        self.allowed()?;
        // TODO: make it from the address of the feed, which is not set yet.
        Err(unfinished())
    }

    /// The window hears of the changes in the order in which they happen.
    #[cfg_attr(not(test), expect(dead_code, reason = "nothing changes the state yet"))]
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

fn unfinished() -> AppError {
    AppError::new(
        "update_unfinished",
        "This build of Sortwren cannot look for updates yet.",
    )
}
