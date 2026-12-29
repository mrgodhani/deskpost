//! Where agents on this computer connect: a Unix socket in a folder that only
//! the user can open. No port, and nothing that another computer can reach.
//!
//! Windows gets a named pipe of its own. Until then nothing listens there.
//!
//! `Core` keeps a [`Door`], which listens only while the stored switch is on and
//! the mail is open, and not while it is held shut for a restart or for
//! closing. A connection of the user's own programs is handed to
//! [`super::protocol`], which asks for an agent's key before anything else.

use std::path::PathBuf;
use std::sync::Weak;

use sortwren_core::model::{AppError, UpdatePlace};

use crate::state::Core;

#[cfg(unix)]
pub(crate) use sockets::Listener;
#[cfg(all(unix, test))]
pub(crate) use sockets::{
    LONGEST, PLACE_WAIT, PLACES_WAITED_FOR, WITH_KEY, WITHOUT_KEY, admits, own,
};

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
    pub(crate) fn folder(&self) -> &std::path::Path {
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

/// Why nothing listens while the door is held shut.
const HELD: &str = "No agent can connect while Sortwren starts, restarts or closes.";

/// Why nothing listens when no reason is known: the listening ended, and
/// nothing has started it again.
const NOT_STARTED: &str =
    "Sortwren is not listening for agents now. Turn agent access off and on again.";

pub(crate) fn not_offered() -> AppError {
    AppError::new(
        NOT_OFFERED,
        "This package of Sortwren does not offer agent access yet.",
    )
}

/// Something answers where this Sortwren would listen.
#[cfg(any(unix, test))]
pub(crate) fn already_running() -> AppError {
    AppError::retryable(
        "agents_running",
        "Another Sortwren on this computer already listens for agents. Quit it, then try again.",
    )
}

/// What `Core` keeps of this: where agents would connect, and what listens
/// there now.
#[derive(Debug)]
pub(crate) struct Door {
    at: Option<(UpdatePlace, Place)>,
    listener: Option<Listener>,
    /// Held shut: before the background work starts, after it ended, and
    /// while Sortwren installs an update or closes. The switch is stored all
    /// the same, and nothing listens until `admit` lets go.
    held: bool,
    /// Why the last try to listen failed, in words for the user.
    failed: Option<String>,
}

impl Default for Door {
    /// Held shut until the background work starts.
    fn default() -> Self {
        Self {
            at: None,
            listener: None,
            held: true,
            failed: None,
        }
    }
}

impl Door {
    pub(crate) fn at(&mut self, here: UpdatePlace, place: Place) {
        self.shut();
        self.at = Some((here, place));
    }

    /// Ends the listening and keeps it ended, whatever the switch says and
    /// whoever turns it, until `admit`.
    pub(crate) fn hold(&mut self) {
        self.held = true;
        self.shut();
    }

    /// Lets go and listens if `allowed`, the stored switch, says so.
    pub(crate) fn admit(&mut self, allowed: bool, core: &Weak<Core>) -> Result<(), AppError> {
        self.held = false;
        self.open(allowed, core)
    }

    /// Whether an agent can connect now.
    pub(crate) fn listening(&self) -> bool {
        self.listener.is_some()
    }

    /// Why nothing listens although the switch is on and nothing is wrong
    /// with the mail, in words for the user. Nothing while something listens.
    pub(crate) fn not_listening(&self) -> Option<String> {
        if self.listening() {
            return None;
        }
        if !self.offers() {
            return Some(not_offered().message);
        }
        if self.held {
            return Some(HELD.to_owned());
        }
        Some(
            self.failed
                .clone()
                .unwrap_or_else(|| NOT_STARTED.to_owned()),
        )
    }

    /// Whether agents can connect to this copy of Sortwren at all: it knows
    /// where, it is no store package, and the system is one that something
    /// listens on. Everywhere else the settings say that agent access is not
    /// available, and the switch is refused.
    pub(crate) fn offers(&self) -> bool {
        cfg!(unix) && self.at.as_ref().is_some_and(|(here, _)| offered(*here))
    }

    /// Listens if `allowed`, the stored switch, says so, and goes on if it
    /// does already. Otherwise nothing listens afterwards, and a socket that a
    /// crash left behind is gone. While the door is held shut, nothing
    /// happens: whoever lets go reads the switch again.
    pub(crate) fn open(&mut self, allowed: bool, core: &Weak<Core>) -> Result<(), AppError> {
        if self.held {
            return Ok(());
        }
        let Some((here, place)) = self.at.clone() else {
            return Ok(());
        };
        if !offered(here) {
            return Ok(());
        }
        self.failed = None;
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
            self.listener = Some(started.inspect_err(|error| {
                self.failed = Some(error.message.clone());
            })?);
        }
        Ok(())
    }

    /// Ends the listener and every connection, and removes the socket. The
    /// connections have ended when this returns.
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
    use std::collections::HashMap;
    #[cfg(test)]
    use std::ffi::OsStr;
    use std::fs::{self, DirBuilder, Metadata, Permissions};
    use std::io::{self, ErrorKind};
    use std::net::Shutdown;
    use std::os::fd::AsFd;
    use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
    use std::os::unix::net as system;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex, Weak};
    use std::time::Duration;

    use sortwren_core::model::AppError;
    use tauri::async_runtime::JoinHandle;
    use tokio::net::{UnixListener, UnixStream};
    use tokio::sync::{OwnedSemaphorePermit, Semaphore};
    use tokio::task::JoinSet;

    use super::Place;
    use crate::agents::gate::Way;
    use crate::agents::{protocol, wire};
    use crate::state::{Core, lock};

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
    /// agent's key yet. Each has a few seconds to show its key. This keeps a
    /// program that only connects from opening connections without end, and
    /// one that connects once and says nothing keeps no agent out for long.
    /// It does not keep a program from taking every place again and again:
    /// only the user's own programs get this far, and one that wants to keep
    /// agents out has easier ways.
    pub(crate) const WITHOUT_KEY: usize = 8;

    /// How long one more connection waits for such a place before it is
    /// closed, so that a helper gets in when a place is free a moment later.
    pub(crate) const PLACE_WAIT: Duration = Duration::from_secs(1);

    /// How many connections may wait for such a place. One more is closed at
    /// once.
    pub(crate) const PLACES_WAITED_FOR: usize = 16;

    /// How many connections may be open at once that have shown an agent's
    /// key. One more is told that there is no room, and closed.
    pub(crate) const WITH_KEY: usize = 64;

    impl Place {
        /// Where this user's Sortwren listens, and where the helper looks.
        pub(crate) fn here() -> Self {
            // Without the user's id nothing listens, whatever the folder.
            Self::new(wire::folder(own().unwrap_or(u32::MAX)))
        }

        #[cfg(test)]
        pub(crate) fn under(runtime: Option<&OsStr>, temporary: &Path, me: u32) -> Self {
            Self::new(wire::folder_under(runtime, temporary, me))
        }

        pub(crate) fn socket(&self) -> PathBuf {
            wire::socket(&self.folder)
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
                return Err(super::already_running());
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

    /// The connections of one listener that are open, each by a handle of
    /// its own to the same socket. Stopping ends them through these, and
    /// waits for no task to do it.
    #[derive(Debug, Default)]
    struct Open {
        /// Shut with the first of the connections, and under the same lock:
        /// whatever was read from one before goes no further than the gate.
        way: Way,
        streams: Mutex<Streams>,
    }

    #[derive(Debug, Default)]
    struct Streams {
        next: u64,
        open: HashMap<u64, system::UnixStream>,
    }

    impl Open {
        /// Notes a connection that was accepted, until what is returned is
        /// dropped. `None` when the listener has stopped meanwhile, or the
        /// system has no handle left: the connection is closed then.
        fn enter(self: &Arc<Self>, stream: &UnixStream) -> Option<Entered> {
            let ours = stream.as_fd().try_clone_to_owned().ok()?;
            let mut streams = lock(&self.streams);
            if self.way.is_shut() {
                return None;
            }
            let id = streams.next;
            streams.next += 1;
            streams.open.insert(id, system::UnixStream::from(ours));
            Some(Entered {
                among: self.clone(),
                id,
            })
        }

        /// Ends every connection, for both sides and now: nothing more
        /// leaves, and what is still read is refused at the gate's first
        /// step, whichever task still holds the connection. A call that
        /// had reached the socket can still be read after this; the `Way`
        /// that is shut here is what stops it.
        fn end(&self) {
            let mut streams = lock(&self.streams);
            self.way.shut();
            for (_, stream) in streams.open.drain() {
                let _ = stream.shutdown(Shutdown::Both);
            }
        }
    }

    /// A connection that is noted as open.
    struct Entered {
        among: Arc<Open>,
        id: u64,
    }

    impl Entered {
        fn way(&self) -> Way {
            self.among.way.clone()
        }
    }

    impl Drop for Entered {
        fn drop(&mut self) {
            lock(&self.among.streams).open.remove(&self.id);
        }
    }

    /// Accepts connections until it is stopped.
    #[derive(Debug)]
    pub(crate) struct Listener {
        task: JoinHandle<()>,
        socket: PathBuf,
        /// Which file the socket is, so that stopping removes no other.
        file: (u64, u64),
        open: Arc<Open>,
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
            let open = Arc::<Open>::default();
            Ok(Self {
                task: tauri::async_runtime::spawn(serve(listener, me, core, open.clone())),
                socket,
                file,
                open,
            })
        }

        /// Ends the listener and every connection, and removes the socket.
        /// The connections have ended when this returns: the tasks that
        /// hold them, and those of the library, are only told to end and
        /// take a moment, in which they can neither read nor answer.
        pub(crate) fn stop(&self) {
            // The socket first: whoever sees a connection end finds nothing
            // to connect to any more.
            let ours = fs::symlink_metadata(&self.socket)
                .is_ok_and(|found| (found.dev(), found.ino()) == self.file);
            if ours {
                let _ = fs::remove_file(&self.socket);
            }
            self.open.end();
            self.task.abort();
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

    /// The places a connection needs, each kind counted for the listener as
    /// a whole.
    #[derive(Clone)]
    struct Room {
        without_key: Arc<Semaphore>,
        waiting: Arc<Semaphore>,
        with_key: Arc<Semaphore>,
    }

    async fn serve(listener: UnixListener, me: u32, core: Weak<Core>, open: Arc<Open>) {
        // Dropped with this task, which ends every connection.
        let mut connections = JoinSet::new();
        let room = Room {
            without_key: Arc::new(Semaphore::new(WITHOUT_KEY)),
            waiting: Arc::new(Semaphore::new(PLACES_WAITED_FOR)),
            with_key: Arc::new(Semaphore::new(WITH_KEY)),
        };
        loop {
            tokio::select! {
                accepted = listener.accept() => match accepted {
                    Ok((stream, _)) if admits(&stream, me) => {
                        // Too many that wait already: this one is closed. So
                        // is one that came as the listener stopped.
                        let waits = room.waiting.clone().try_acquire_owned().ok();
                        let entered = waits.zip(open.enter(&stream));
                        if let Some((waits, entered)) = entered {
                            let (core, room) = (core.clone(), room.clone());
                            connections.spawn(answer(core, stream, room, waits, entered));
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

    /// One connection, from its first line to its end. It is closed before
    /// a word if no place among those without a key is free within a second.
    /// That place is free again once its key is known, or it is closed. With
    /// a key it needs a place among those, for as long as it is open.
    async fn answer(
        core: Weak<Core>,
        stream: UnixStream,
        room: Room,
        waits: OwnedSemaphorePermit,
        entered: Entered,
    ) {
        // In the order they came, and nobody goes past those that wait.
        let place = tokio::time::timeout(PLACE_WAIT, room.without_key.acquire_owned());
        let Ok(Ok(place)) = place.await else {
            return;
        };
        drop(waits);
        let known = protocol::greet(core, stream, entered.way()).await;
        drop(place);
        let Some(known) = known else {
            return;
        };
        match room.with_key.try_acquire_owned() {
            Ok(_open) => known.serve().await,
            Err(_) => known.turn_away().await,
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
