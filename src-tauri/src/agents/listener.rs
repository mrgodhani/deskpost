//! Where agents on this computer connect: a Unix socket in a folder that only
//! the user can open. No port, and nothing that another computer can reach.
//!
//! Windows gets a named pipe of its own. Until then nothing listens there.
//!
//! `Core` keeps a [`Door`], which listens only while the stored switch is on and
//! the mail is open. A connection of the user's own programs is handed to
//! [`super::protocol`], which asks for an agent's key before anything else.

use std::path::{Path, PathBuf};
use std::sync::Weak;

use sortwren_core::model::{AppError, UpdatePlace};

use crate::state::Core;

#[cfg(unix)]
pub(crate) use sockets::Listener;
#[cfg(all(unix, test))]
pub(crate) use sockets::{LONGEST, WITHOUT_KEY, admits, own};

/// The folder that holds the socket and nothing else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    folder: PathBuf,
}

impl Place {
    pub(crate) fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    #[cfg(any(unix, test))]
    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }
}

/// The store packages come without the helper that an agent starts, so they
/// have nothing to listen for.
pub(crate) fn offered(here: UpdatePlace) -> bool {
    !matches!(here, UpdatePlace::SnapStore | UpdatePlace::MicrosoftStore)
}

/// Starts to listen, unless this is a store package. `core` is whose mail
/// the agents ask for; without it every key is refused.
pub(crate) fn listen(
    here: UpdatePlace,
    place: &Place,
    core: Weak<Core>,
) -> Result<Listener, AppError> {
    if !offered(here) {
        return Err(not_offered());
    }
    Listener::start(place, core)
}

const NOT_OFFERED: &str = "agents_not_offered";

fn not_offered() -> AppError {
    AppError::new(
        NOT_OFFERED,
        "This package of Sortwren does not offer agent access yet.",
    )
}

/// What `Core` keeps of this: where agents would connect, and what listens
/// there now.
#[derive(Debug, Default)]
pub(crate) struct Door {
    at: Option<(UpdatePlace, Place)>,
    listener: Option<Listener>,
}

impl Door {
    pub(crate) fn at(&mut self, here: UpdatePlace, place: Place) {
        self.shut();
        self.at = Some((here, place));
    }

    /// Listens if `allowed`, the stored switch, says so, and goes on if it
    /// does already. Otherwise nothing listens afterwards, and a socket that a
    /// crash left behind is gone.
    pub(crate) fn open(&mut self, allowed: bool, core: &Weak<Core>) -> Result<(), AppError> {
        let Some((here, place)) = self.at.clone() else {
            return Ok(());
        };
        if !offered(here) {
            return Ok(());
        }
        if !allowed {
            self.shut();
            // Whatever is in the way stays, and nobody asked for agents.
            #[cfg(unix)]
            let _ = place.clear();
            return Ok(());
        }
        if self.listener.is_none() {
            let started = listen(here, &place, core.clone());
            // As on Windows for now, where the settings say so.
            if matches!(&started, Err(error) if error.code == NOT_OFFERED) {
                return Ok(());
            }
            self.listener = Some(started?);
        }
        Ok(())
    }

    /// Ends the listener and every connection, and removes the socket.
    pub(crate) fn shut(&mut self) {
        // Without a pattern: on Windows there is never one to match.
        self.listener.take().iter().for_each(Listener::stop);
    }
}

/// Nothing listens on Windows yet, so there is never one of these.
#[cfg(not(unix))]
#[derive(Debug)]
pub(crate) enum Listener {}

#[cfg(not(unix))]
impl Listener {
    fn start(_: &Place, _: Weak<Core>) -> Result<Self, AppError> {
        Err(not_offered())
    }

    fn stop(&self) {
        match *self {}
    }
}

#[cfg(not(unix))]
impl Place {
    /// Where a pipe's name will come from. Nothing is made there.
    pub(crate) fn here() -> Self {
        Self::new(std::env::temp_dir().join("sortwren-agents"))
    }
}

#[cfg(unix)]
mod sockets {
    use std::ffi::OsStr;
    use std::fs::{self, DirBuilder, Metadata, Permissions};
    use std::io::{self, ErrorKind};
    use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
    use std::os::unix::net as system;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Weak};
    use std::time::Duration;

    use sortwren_core::model::AppError;
    use tauri::async_runtime::JoinHandle;
    use tokio::net::{UnixListener, UnixStream};
    use tokio::sync::{OwnedSemaphorePermit, Semaphore};
    use tokio::task::JoinSet;

    use super::Place;
    use crate::agents::protocol;
    use crate::state::Core;

    const FOLDER: &str = "sortwren-agents";
    const SOCKET: &str = "agents.sock";

    /// The longest path of a socket, in bytes. A Mac takes 104 with the byte
    /// that ends it, Linux a few more.
    pub(crate) const LONGEST: usize = 103;

    /// For the user alone. Others cannot even see what is in the folder.
    const FOLDER_MODE: u32 = 0o700;
    const SOCKET_MODE: u32 = 0o600;

    /// How long to wait after the system refused another connection, as when
    /// too many files are open.
    const PAUSE: Duration = Duration::from_millis(200);

    /// How many connections may be open at once that have not shown an
    /// agent's key yet. One more is closed at once. Each has a few seconds
    /// to show its key, so a program that only connects keeps no agent out
    /// for long.
    pub(crate) const WITHOUT_KEY: usize = 8;

    impl Place {
        /// Where this user's Sortwren listens. The application's own folder
        /// has too long a path on a Mac.
        pub(crate) fn here() -> Self {
            let runtime = std::env::var_os("XDG_RUNTIME_DIR").filter(|_| cfg!(target_os = "linux"));
            Self::under(runtime.as_deref(), &std::env::temp_dir())
        }

        /// The runtime folder is the user's alone and is emptied when they
        /// log out. Without one, and on a Mac, it is the temporary folder.
        pub(crate) fn under(runtime: Option<&OsStr>, temporary: &Path) -> Self {
            let parent = runtime
                .map(Path::new)
                .filter(|folder| folder.is_absolute())
                .unwrap_or(temporary);
            Self::new(parent.join(FOLDER))
        }

        pub(crate) fn socket(&self) -> PathBuf {
            self.folder.join(SOCKET)
        }

        /// Removes a socket that a crash left behind, and only after nobody
        /// answered on it. This is for every start, with agent access on or
        /// off.
        pub(crate) fn clear(&self) -> Result<(), AppError> {
            self.clear_as(own()?)
        }

        fn clear_as(&self, me: u32) -> Result<(), AppError> {
            let socket = self.socket();
            let found = match fs::symlink_metadata(&socket) {
                Ok(found) => found,
                Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(failed(&error)),
            };
            if !found.file_type().is_socket() || found.uid() != me {
                return Err(not_ours());
            }
            if answers(&socket).map_err(|error| failed(&error))? {
                return Err(AppError::retryable(
                    "agents_running",
                    "Another Sortwren on this computer already listens for agents. Quit it, then try again.",
                ));
            }
            gone(fs::remove_file(&socket)).map_err(|error| failed(&error))
        }
    }

    /// Whether something listens there. Nothing is sent.
    fn answers(socket: &Path) -> io::Result<bool> {
        match system::UnixStream::connect(socket) {
            Ok(_) => Ok(true),
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::ConnectionRefused | ErrorKind::NotFound
                ) =>
            {
                Ok(false)
            }
            Err(error) => Err(error),
        }
    }

    /// Accepts connections until it is stopped.
    #[derive(Debug)]
    pub(crate) struct Listener {
        task: JoinHandle<()>,
        socket: PathBuf,
        /// Which file the socket is, so that stopping removes no other.
        file: (u64, u64),
    }

    impl Listener {
        pub(super) fn start(place: &Place, core: Weak<Core>) -> Result<Self, AppError> {
            Self::start_as(place, own()?, core)
        }

        /// `me` is the user's id. Only a test gives another.
        pub(crate) fn start_as(place: &Place, me: u32, core: Weak<Core>) -> Result<Self, AppError> {
            let socket = place.socket();
            if socket.as_os_str().len() > LONGEST {
                return Err(AppError::new(
                    "agents_place",
                    "The path of your temporary folder is too long for agents to connect.",
                ));
            }
            folder(place.folder(), me)?;
            place.clear_as(me)?;
            let bound = system::UnixListener::bind(&socket).map_err(|error| failed(&error))?;
            let ready = || -> Result<(u64, u64), AppError> {
                let file = private(&socket, me)?;
                bound
                    .set_nonblocking(true)
                    .map_err(|error| failed(&error))?;
                Ok(file)
            };
            let file = ready().inspect_err(|_| {
                let _ = fs::remove_file(&socket);
            })?;
            let runtime = tauri::async_runtime::handle();
            let _inside = runtime.inner().enter();
            let listener = UnixListener::from_std(bound).map_err(|error| {
                let _ = fs::remove_file(&socket);
                failed(&error)
            })?;
            Ok(Self {
                task: tauri::async_runtime::spawn(serve(listener, me, core)),
                socket,
                file,
            })
        }

        /// Ends the listener and every connection, and removes the socket.
        pub(crate) fn stop(&self) {
            self.task.abort();
            let ours = fs::symlink_metadata(&self.socket)
                .is_ok_and(|found| (found.dev(), found.ino()) == self.file);
            if ours {
                let _ = fs::remove_file(&self.socket);
            }
        }
    }

    /// Makes the folder, or takes the one that is there if it is the user's.
    /// It is never made more open, and one that is too open is narrowed.
    fn folder(folder: &Path, me: u32) -> Result<(), AppError> {
        match DirBuilder::new().mode(FOLDER_MODE).create(folder) {
            Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(failed(&error)),
            _ => {}
        }
        // Not through a link: another user could point one anywhere.
        let found = fs::symlink_metadata(folder).map_err(|error| failed(&error))?;
        if !found.is_dir() || found.uid() != me {
            return Err(not_ours());
        }
        narrow(folder, &found, FOLDER_MODE)
    }

    /// Checks the new socket and closes it to everyone else. Returns which
    /// file it is.
    fn private(socket: &Path, me: u32) -> Result<(u64, u64), AppError> {
        let found = fs::symlink_metadata(socket).map_err(|error| failed(&error))?;
        if !found.file_type().is_socket() || found.uid() != me {
            return Err(not_ours());
        }
        narrow(socket, &found, SOCKET_MODE)?;
        Ok((found.dev(), found.ino()))
    }

    fn narrow(path: &Path, found: &Metadata, mode: u32) -> Result<(), AppError> {
        if found.mode() & 0o7777 == mode {
            return Ok(());
        }
        fs::set_permissions(path, Permissions::from_mode(mode)).map_err(|error| failed(&error))
    }

    async fn serve(listener: UnixListener, me: u32, core: Weak<Core>) {
        // Dropped with this task, which ends every connection.
        let mut connections = JoinSet::new();
        let without_key = Arc::new(Semaphore::new(WITHOUT_KEY));
        loop {
            tokio::select! {
                accepted = listener.accept() => match accepted {
                    Ok((stream, _)) if admits(&stream, me) => {
                        // Too many that say nothing: this one is closed.
                        if let Ok(place) = without_key.clone().try_acquire_owned() {
                            connections.spawn(answer(core.clone(), stream, place));
                        }
                    }
                    Ok(_) => {}
                    Err(_) => tokio::time::sleep(PAUSE).await,
                },
                Some(_) = connections.join_next() => {}
            }
        }
    }

    /// Only the user's own programs. The folder keeps others out already, and
    /// this does not rely on it.
    pub(crate) fn admits(stream: &UnixStream, me: u32) -> bool {
        stream.peer_cred().is_ok_and(|peer| peer.uid() == me)
    }

    /// One connection, from its first line to its end. Its place among those
    /// without a key is free again once its key is known, or it is closed.
    async fn answer(core: Weak<Core>, stream: UnixStream, place: OwnedSemaphorePermit) {
        let known = protocol::greet(core, stream).await;
        drop(place);
        if let Some(known) = known {
            known.serve().await;
        }
    }

    /// The id of the user that runs Sortwren: who is at the other end of a
    /// socket of our own.
    pub(crate) fn own() -> Result<u32, AppError> {
        let runtime = tauri::async_runtime::handle();
        let _inside = runtime.inner().enter();
        let (one, _other) = UnixStream::pair().map_err(|error| failed(&error))?;
        let peer = one.peer_cred().map_err(|error| failed(&error))?;
        Ok(peer.uid())
    }

    fn gone(removed: io::Result<()>) -> io::Result<()> {
        match removed {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Without the path, which has the user's name in it on some systems.
    fn failed(error: &io::Error) -> AppError {
        AppError::retryable(
            "agents_socket",
            format!(
                "Sortwren could not open the place where agents connect ({}).",
                error.kind()
            ),
        )
    }

    fn not_ours() -> AppError {
        AppError::new(
            "agents_place",
            "The place where agents connect belongs to someone else or is not what Sortwren made, so no agent can connect. Restarting the computer clears it.",
        )
    }
}
