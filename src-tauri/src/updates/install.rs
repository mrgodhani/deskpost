//! Downloads an update on a Mac, and replaces Sortwren with it. The plugin
//! verifies and replaces. It makes no request of its own.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use objc2_foundation::{NSArray, NSFileManager, NSNumber, NSString, NSURL};
use semver::Version;
use serde_json::json;
use sortwren_core::model::{UpdateOffer, UpdateState, UpdateStatus};
use tauri::{AppHandle, Runtime};
use tauri_plugin_updater::{Error, Result, Update, UpdaterExt};

use super::request::{Answer, Limits, Release, client, fetch};
use super::restart::{NOTED, ON_QUIT};
use super::{Event, Updates};
use crate::state::{Core, lock};

pub(crate) const ARCHIVE: Limits = Limits {
    accept: "application/octet-stream",
    connect: Duration::from_secs(10),
    silence: Duration::from_secs(60),
    total: Duration::from_secs(30 * 60),
    bytes: 200 * 1024 * 1024,
};

/// How long quitting waits for an install, which rarely takes a second. Not for
/// ever: it holds the main thread. If the plugin asked for a password after all,
/// it would need that thread, and Sortwren would hang. An install that is cut
/// off leaves the old or the new app, because the two are swapped in one step.
/// Where the volume cannot do that, there is no install, see `obstacle`.
pub(crate) const LAST_INSTALL: Duration = Duration::from_secs(30);

/// What only the plugin and the system can do. Tests have a stand-in.
pub(crate) trait Installer: Send + Sync {
    /// Why Sortwren cannot or must not replace itself now, if that is so. The
    /// plugin would go on, or ask for the password of an administrator.
    fn obstacle(&self) -> Option<UpdateOffer>;
    /// An error unless our key signed this archive for this version.
    fn verify(&self, release: &Release, archive: &[u8]) -> Result<()>;
    /// Verifies it once more before it touches the app.
    fn install(&self, release: &Release, archive: &[u8]) -> Result<()>;
}

pub(crate) struct Plugin<R: Runtime> {
    app: AppHandle<R>,
    /// The one that runs, in the app that is replaced.
    program: PathBuf,
    /// What it was at the start.
    file: Option<(u64, u64)>,
}

/// The device and the number of a file. Another one in its place has others.
fn identity(path: &Path) -> Option<(u64, u64)> {
    let file = fs::metadata(path).ok()?;
    Some((file.dev(), file.ino()))
}

impl<R: Runtime> Plugin<R> {
    pub fn new(app: AppHandle<R>, program: PathBuf) -> Self {
        let file = identity(&program);
        Self { app, program, file }
    }

    fn update(&self, release: &Release) -> Result<Update> {
        let builder = self.app.updater_builder().executable_path(&self.program);
        // Only what was looked at. The feed could name another file for the
        // plugin than the one that was downloaded.
        let release = json!({
            "version": release.version,
            "url": release.url,
            "signature": release.signature,
        });
        // Demands that the signature names the version.
        let update = builder.build()?.restore_update(release)?;
        update.ok_or(Error::ReleaseNotFound)
    }
}

impl<R: Runtime> Installer for Plugin<R> {
    fn obstacle(&self) -> Option<UpdateOffer> {
        // From <folder>/Sortwren.app/Contents/MacOS/sortwren.
        let mut above = self.program.ancestors().skip(3);
        let (Some(app), Some(folder)) = (above.next(), above.next()) else {
            return Some(UpdateOffer::Location);
        };
        // Gone, or it cannot be read now or could not at the start.
        let (Some(now), Some(before)) = (identity(&self.program), self.file) else {
            return Some(UpdateOffer::Location);
        };
        // Another program may have put a newer version there.
        if now != before {
            return Some(UpdateOffer::Changed);
        }
        let fixed = volume_is(app, "NSURLVolumeIsReadOnlyKey") != Some(false)
            || volume_is(app, "NSURLVolumeSupportsSwapRenamingKey") != Some(true);
        if fixed {
            Some(UpdateOffer::Location)
        } else if !writable(folder) || !writable(app) || !movable(app) {
            Some(UpdateOffer::Rights)
        } else {
            None
        }
    }

    fn verify(&self, release: &Release, archive: &[u8]) -> Result<()> {
        self.update(release)?.verify(archive)
    }

    fn install(&self, release: &Release, archive: &[u8]) -> Result<()> {
        self.update(release)?.install(archive)
    }
}

/// What the system says about the volume of a file, or nothing if it does not
/// know. Read-only is a disk image, or the place from which macOS runs an app
/// that was not moved since its download. Without the swap, for example on an
/// external disk with HFS+ or `ExFAT`, the plugin moves the old app away before
/// the new one is there, so a cut-off could leave none.
fn volume_is(path: &Path, key: &str) -> Option<bool> {
    let key = NSString::from_str(key);
    NSURL::from_file_path(path)
        .and_then(|url| {
            let values = url.resourceValuesForKeys_error(&NSArray::from_slice(&[&*key]));
            values.ok()?.objectForKey(&key)
        })
        .and_then(|value| value.downcast::<NSNumber>().ok())
        .map(|value| value.boolValue())
}

/// Asks the system instead of comparing owners: `/Applications` belongs to
/// root, and administrators may still write there.
fn writable(path: &Path) -> bool {
    let path = NSString::from_str(&path.to_string_lossy());
    NSFileManager::defaultManager().isWritableFileAtPath(&path)
}

/// The system calls an app writable that a flag or an access list keeps in its
/// place. Moving it to where it is changes nothing, and is refused then.
fn movable(app: &Path) -> bool {
    fs::rename(app, app).is_ok()
}

impl Updates {
    /// Starts the download, if Sortwren can replace itself.
    pub(super) fn offer(self: &Arc<Self>, release: Release) {
        if self.offers_only_page(&release.version) {
            return;
        }
        self.downloading(&release, 0);
        let updates = self.clone();
        tauri::async_runtime::spawn(async move { updates.download(release).await });
    }

    /// True, and the state says why, if Sortwren cannot replace itself.
    pub(super) fn offers_only_page(&self, version: &str) -> bool {
        let Some(offer) = self.installer.obstacle() else {
            return false;
        };
        let version = version.to_owned();
        self.set(UpdateStatus::Available { version, offer });
        true
    }

    fn downloading(&self, release: &Release, percent: u8) {
        let version = release.version.clone();
        self.set(UpdateStatus::Downloading { version, percent });
    }

    async fn download(&self, release: Release) {
        let archive = match self.archive(&release).await {
            Ok(archive) => archive,
            Err(error) => {
                eprintln!("Could not download the update: {error}");
                return self.set(UpdateStatus::NoAnswer);
            }
        };
        if let Err(error) = self.installer.verify(&release, &archive) {
            eprintln!("The update is not genuine: {error}");
            return self.set(UpdateStatus::NotGenuine);
        }
        let version = release.version.clone();
        *lock(&self.ready) = Some((release, archive));
        let failed = lock(&self.failed);
        let on_quit = failed.as_ref() != Some(&version);
        self.set(UpdateStatus::Ready { version, on_quit });
    }

    /// Stays in memory: another program could change a file.
    async fn archive(&self, release: &Release) -> Answer<Vec<u8>> {
        let client = client(&ARCHIVE, self.local).build()?;
        let progress = |percent| self.downloading(release, percent);
        fetch(&client, &release.url, &ARCHIVE, progress).await
    }

    /// Replaces the app on the disk with the update that is ready, and says
    /// whether it did. If not, the state says why. The caller sets `Installing`
    /// first. Blocks, also while another call installs, and does nothing once
    /// that one is done, however it went.
    pub(crate) fn install(&self) -> bool {
        let mut ready = lock(&self.ready);
        if !self.installs() {
            return false;
        }
        let Some((release, archive)) = &*ready else {
            return false;
        };
        let version = release.version.clone();
        if self.offers_only_page(&version) {
            *ready = None;
            return false;
        }
        if let Err(error) = self.installer.install(release, archive) {
            eprintln!("Could not install the update: {error}");
            let old_app = match error {
                Error::PreviousAppNotRestored(path) => Some(path.display().to_string()),
                _ => None,
            };
            // Without an app in its place, a second try cannot work.
            if old_app.is_some() {
                *ready = None;
            }
            self.set(UpdateStatus::NotInstalled {
                version,
                ready: old_app.is_none(),
                old_app,
            });
            return false;
        }
        *ready = None;
        true
    }

    /// Whether quitting installs an update, or has to wait for one. Notes the
    /// version, as nobody is there to read an error.
    pub(super) fn installs_at_exit(&self, core: Option<&Core>) -> bool {
        self.never_restart();
        // A restart has it locked while it installs, and leaves nothing.
        let done = self.ready.try_lock().is_ok_and(|ready| ready.is_none());
        let (version, running) = match self.state().status {
            // It worked, and the restart has noted the version.
            UpdateStatus::Installing { .. } if done => return false,
            UpdateStatus::Installing { version } => (version, true),
            UpdateStatus::Ready {
                version,
                on_quit: true,
            } => (version, false),
            _ => return false,
        };
        // Without an open mailbox there is no place for it.
        if let Some(core) = core
            && let Err(error) = core.store.kv_set(NOTED, &format!("{version}{ON_QUIT}"))
        {
            eprintln!("The update could not be noted: {}", error.message);
            return running;
        }
        if !running {
            self.set(UpdateStatus::Installing { version });
        }
        true
    }

    /// Installs, or waits for the restart that does. On a thread of its own, so
    /// that this comes back in any case.
    pub(crate) fn install_within(self: &Arc<Self>, limit: Duration) {
        let (done, over) = mpsc::channel();
        let updates = self.clone();
        thread::spawn(move || {
            updates.install();
            // Too late for whoever has waited.
            let _ = done.send(());
        });
        if over.recv_timeout(limit).is_err() {
            eprintln!("The update was not installed before Sortwren ended.");
        }
    }

    /// Looks whether the version that was noted before an install is the one
    /// that runs now.
    pub(super) fn look_back(&self, core: &Core) -> Answer<()> {
        let Some(note) = core.store.kv_get(NOTED)? else {
            return Ok(());
        };
        let (version, on_quit) = match note.strip_suffix(ON_QUIT) {
            Some(version) => (version, true),
            None => (&*note, false),
        };
        let running = self.state().version;
        if Version::parse(version)? <= Version::parse(&running)? {
            // First, so that it is said only once.
            core.store.kv_delete(NOTED)?;
            let state = lock(&self.state);
            (self.emit)(Event::State(UpdateState {
                updated_to: Some(running),
                ..state.clone()
            }));
            return Ok(());
        }
        // Here too, so that it is said only once.
        let once = match on_quit {
            true => core.store.kv_set(NOTED, version),
            false => Ok(()),
        };
        let version = version.to_owned();
        let mut failed = lock(&self.failed);
        *failed = Some(version.clone());
        let mut state = lock(&self.state);
        let before = state.clone();
        if on_quit && once.is_ok() {
            state.failed_on_quit = Some(version.clone());
        }
        match &state.status {
            UpdateStatus::Unchecked => {
                state.status = UpdateStatus::NotInstalled {
                    version,
                    ready: false,
                    old_app: None,
                };
            }
            // It was downloaded before the mail could be opened.
            UpdateStatus::Ready { version: ready, .. } if *ready == version => {
                state.status = UpdateStatus::Ready {
                    version,
                    on_quit: false,
                };
            }
            _ => {}
        }
        if *state != before {
            (self.emit)(Event::State(state.clone()));
        }
        Ok(once?)
    }
}
