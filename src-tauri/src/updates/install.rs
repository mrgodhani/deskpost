//! Downloads an update on a Mac, and replaces Sortwren with it. The plugin
//! verifies and replaces. It makes no request of its own.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use objc2_foundation::{NSArray, NSFileManager, NSNumber, NSString, NSURL};
use serde_json::json;
use sortwren_core::model::{UpdateOffer, UpdateStatus};
use tauri::{AppHandle, Runtime};
use tauri_plugin_updater::{Error, Result, Update, UpdaterExt};

use super::Updates;
use super::request::{Answer, Limits, Release, client, fetch};
use crate::state::lock;

pub(crate) const ARCHIVE: Limits = Limits {
    accept: "application/octet-stream",
    connect: Duration::from_secs(10),
    silence: Duration::from_secs(60),
    total: Duration::from_secs(30 * 60),
    bytes: 200 * 1024 * 1024,
};

/// What only the plugin and the system can do. Tests have a stand-in.
pub(crate) trait Installer: Send + Sync {
    /// Why Sortwren cannot replace itself where it is, if that is so. The plugin
    /// would ask for the password of an administrator then.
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
        // Another program may have put a newer version there.
        let changed = self.file.is_none() || identity(&self.program) != self.file;
        if changed || on_read_only_volume(app) {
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

/// A disk image, or the place from which macOS runs an app that was not moved
/// since its download.
fn on_read_only_volume(path: &Path) -> bool {
    let key = NSString::from_str("NSURLVolumeIsReadOnlyKey");
    NSURL::from_file_path(path)
        .and_then(|url| {
            let values = url.resourceValuesForKeys_error(&NSArray::from_slice(&[&*key]));
            values.ok()?.objectForKey(&key)
        })
        .and_then(|value| value.downcast::<NSNumber>().ok())
        .is_some_and(|value| value.boolValue())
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
        self.set(UpdateStatus::Ready {
            version,
            on_quit: true,
        });
    }

    /// Stays in memory: another program could change a file.
    async fn archive(&self, release: &Release) -> Answer<Vec<u8>> {
        let client = client(&ARCHIVE, self.local).build()?;
        let progress = |percent| self.downloading(release, percent);
        fetch(&client, &release.url, &ARCHIVE, progress).await
    }

    /// Replaces the app on the disk with the update that is ready, and says
    /// whether it did. If not, the state says why. Blocks, also while another
    /// call installs, and does nothing once that one is done.
    pub(crate) fn install(&self) -> bool {
        let mut ready = lock(&self.ready);
        let Some((release, archive)) = &*ready else {
            return false;
        };
        let version = release.version.clone();
        if self.offers_only_page(&version) {
            *ready = None;
            return false;
        }
        self.set(UpdateStatus::Installing {
            version: version.clone(),
        });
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
}
