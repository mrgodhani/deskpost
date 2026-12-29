//! Where agents connect. Every test has a folder of its own, so none touches
//! the place of a Sortwren that runs on this computer.

use std::sync::Weak;

use sortwren_core::model::UpdatePlace;

use crate::agents::listener::{Place, listen};

#[test]
fn it_never_starts_in_a_store_package() {
    for store in [UpdatePlace::SnapStore, UpdatePlace::MicrosoftStore] {
        let parent = tempfile::tempdir().unwrap();
        let place = Place::new(parent.path().join("agents"));

        let refused = listen(store, &place, Weak::new()).err().unwrap();

        assert_eq!(refused.code, "agents_not_offered");
        assert!(!refused.retryable);
        // Not even the folder.
        assert!(!place.folder().exists());
    }
}

#[cfg(unix)]
mod sockets {
    use std::fs;
    use std::io::Read;
    use std::net::Shutdown;
    use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt, chown, symlink};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::Path;
    use std::sync::Weak;
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};
    use sortwren_core::model::UpdatePlace;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};

    use super::super::desk;
    use crate::agents::gate::Refused;
    use crate::agents::listener::{
        LONGEST, Listener, PLACE_WAIT, PLACES_WAITED_FOR, Place, WITH_KEY, WITHOUT_KEY, admits,
        listen, own,
    };
    use crate::agents::protocol::VERSION;

    /// Not a store package.
    const HERE: UpdatePlace = UpdatePlace::Deb;

    fn mode(path: &Path) -> u32 {
        fs::symlink_metadata(path).unwrap().mode() & 0o7777
    }

    fn widen(path: &Path) {
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// What a connection that says nothing gets before it is closed.
    fn answer(mut stream: UnixStream) -> String {
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        // It has nothing to say, so nobody waits for its key.
        stream.shutdown(Shutdown::Write).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    }

    /// The version, and not a word more.
    fn greeting() -> String {
        format!("{{\"sortwren\":\"{VERSION}\"}}\n")
    }

    #[test]
    fn the_socket_is_in_a_folder_only_the_user_can_open() {
        let parent = tempfile::tempdir().unwrap();
        let place = Place::new(parent.path().join("agents"));

        let listener = listen(HERE, &place, Weak::new()).unwrap();

        let folder = fs::symlink_metadata(place.folder()).unwrap();
        let socket = fs::symlink_metadata(place.socket()).unwrap();
        assert!(folder.is_dir());
        assert_eq!(mode(place.folder()), 0o700);
        assert!(socket.file_type().is_socket());
        assert_eq!(mode(&place.socket()), 0o600);
        let me = own().unwrap();
        assert_eq!((folder.uid(), socket.uid()), (me, me));
        listener.stop();
    }

    #[test]
    fn a_connection_without_a_key_is_told_the_version_and_nothing_more() {
        let parent = tempfile::tempdir().unwrap();
        let place = Place::new(parent.path().join("agents"));
        let listener = listen(HERE, &place, Weak::new()).unwrap();

        for _ in 0..3 {
            let stream = UnixStream::connect(place.socket()).unwrap();
            assert_eq!(answer(stream), greeting());
        }
        listener.stop();
    }

    /// What a connection hears first, or nothing if it is closed instead.
    fn hears(stream: &mut UnixStream) -> String {
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut heard = vec![0; greeting().len()];
        let read = stream.read(&mut heard).unwrap();
        String::from_utf8_lossy(&heard[..read]).into_owned()
    }

    /// A program that only connects cannot open connections without end.
    /// One more than may be open waits about a second for a place.
    #[test]
    fn only_a_few_connections_are_open_without_a_key() {
        let parent = tempfile::tempdir().unwrap();
        let place = Place::new(parent.path().join("agents"));
        let listener = listen(HERE, &place, Weak::new()).unwrap();

        let mut silent: Vec<UnixStream> = (0..WITHOUT_KEY)
            .map(|_| UnixStream::connect(place.socket()).unwrap())
            .collect();
        for stream in &mut silent {
            assert_eq!(hears(stream), greeting());
        }
        // One more waits for a place, gets none and is closed before a word.
        let started = Instant::now();
        let mut more = UnixStream::connect(place.socket()).unwrap();
        assert_eq!(hears(&mut more), "");
        let waited = started.elapsed();
        assert!(
            waited >= PLACE_WAIT - Duration::from_millis(100),
            "{waited:?}"
        );
        assert!(waited < PLACE_WAIT + Duration::from_secs(3), "{waited:?}");

        // One that waits gets the place of one that ends.
        let mut next = UnixStream::connect(place.socket()).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(answer(silent.pop().unwrap()), "");
        assert_eq!(hears(&mut next), greeting());
        listener.stop();
    }

    /// Those that wait for a place are few too. One more is closed at once.
    #[test]
    fn only_a_few_connections_wait_for_a_place() {
        let parent = tempfile::tempdir().unwrap();
        let place = Place::new(parent.path().join("agents"));
        let listener = listen(HERE, &place, Weak::new()).unwrap();
        let mut silent: Vec<UnixStream> = (0..WITHOUT_KEY)
            .map(|_| UnixStream::connect(place.socket()).unwrap())
            .collect();
        for stream in &mut silent {
            assert_eq!(hears(stream), greeting());
        }
        let waiting: Vec<UnixStream> = (0..PLACES_WAITED_FOR)
            .map(|_| UnixStream::connect(place.socket()).unwrap())
            .collect();
        // The listener takes them in the order they came.
        let started = Instant::now();
        let mut more = UnixStream::connect(place.socket()).unwrap();

        assert_eq!(hears(&mut more), "");

        let waited = started.elapsed();
        assert!(waited < PLACE_WAIT / 2, "{waited:?}");
        drop(waiting);
        listener.stop();
    }

    /// Says the key on a new connection and returns the answer to it.
    async fn shows(socket: &Path, key: &str) -> (Lines<BufReader<tokio::net::UnixStream>>, Value) {
        let stream = tokio::net::UnixStream::connect(socket).await.unwrap();
        let mut lines = BufReader::new(stream).lines();
        lines.next_line().await.unwrap().expect("the version");
        let hello = format!("{}\n", json!({ "key": key }));
        let stream = lines.get_mut().get_mut();
        stream.write_all(hello.as_bytes()).await.unwrap();
        let answer = lines.next_line().await.unwrap().expect("an answer");
        (lines, serde_json::from_str(&answer).unwrap())
    }

    /// A program with a key cannot open connections without end either.
    #[tokio::test]
    async fn only_so_many_connections_are_open_with_a_key() {
        let (app, _, key) = desk();
        let parent = tempfile::tempdir().unwrap();
        let place = Place::under(None, parent.path(), 501);
        app.core.agents_at(HERE, place.clone());
        app.core.start().unwrap();
        assert_eq!(WITH_KEY, 64);

        let mut open = Vec::new();
        for _ in 0..WITH_KEY {
            let (lines, answer) = shows(&place.socket(), &key).await;
            assert_eq!(answer, json!({ "welcome": true }));
            open.push(lines);
        }
        let (mut lines, answer) = shows(&place.socket(), &key).await;

        assert_eq!(answer, json!({ "refused": Refused::Full.text() }));
        assert_eq!(lines.next_line().await.unwrap(), None, "and it is closed");

        // One of them ends, and there is room again.
        drop(open.pop());
        let mut again = false;
        for _ in 0..200 {
            tokio::time::sleep(Duration::from_millis(20)).await;
            let (_, answer) = shows(&place.socket(), &key).await;
            again = answer == json!({ "welcome": true });
            if again {
                break;
            }
        }
        assert!(again);
        app.core.turn_agents_away();
    }

    #[test]
    fn stopping_takes_the_socket_away() {
        let parent = tempfile::tempdir().unwrap();
        let place = Place::new(parent.path().join("agents"));
        let listener = listen(HERE, &place, Weak::new()).unwrap();

        listener.stop();

        assert!(fs::symlink_metadata(place.socket()).is_err());
        assert!(UnixStream::connect(place.socket()).is_err());
        // And it starts again in the same place.
        let again = listen(HERE, &place, Weak::new()).unwrap();
        assert_eq!(
            answer(UnixStream::connect(place.socket()).unwrap()),
            greeting()
        );
        again.stop();
        again.stop();
    }

    #[test]
    fn stopping_leaves_a_socket_that_is_not_its_own() {
        let parent = tempfile::tempdir().unwrap();
        let place = Place::new(parent.path().join("agents"));
        let listener = listen(HERE, &place, Weak::new()).unwrap();
        fs::remove_file(place.socket()).unwrap();
        let other = UnixListener::bind(place.socket()).unwrap();

        listener.stop();

        assert!(UnixStream::connect(place.socket()).is_ok());
        drop(other);
    }

    #[test]
    fn a_folder_that_is_too_open_is_narrowed() {
        let parent = tempfile::tempdir().unwrap();
        let place = Place::new(parent.path().join("agents"));
        fs::create_dir(place.folder()).unwrap();
        widen(place.folder());

        let listener = listen(HERE, &place, Weak::new()).unwrap();

        assert_eq!(mode(place.folder()), 0o700);
        listener.stop();
    }

    #[test]
    fn a_folder_of_another_user_is_refused() {
        let parent = tempfile::tempdir().unwrap();
        let place = Place::new(parent.path().join("agents"));
        fs::create_dir(place.folder()).unwrap();
        widen(place.folder());
        // To this listener the user is someone else.
        let someone_else = own().unwrap() + 1;

        let refused = Listener::start_as(&place, someone_else, Weak::new())
            .err()
            .unwrap();

        assert_eq!(refused.code, "agents_place");
        assert!(fs::symlink_metadata(place.socket()).is_err());
        // Never narrowed either: it is not ours to change.
        assert_eq!(mode(place.folder()), 0o755);
    }

    /// Only an administrator can give a folder away, so this says nothing
    /// elsewhere. CI does not run as one.
    #[test]
    fn a_folder_that_another_user_made_first_is_refused() {
        if own().unwrap() != 0 {
            return;
        }
        let parent = tempfile::tempdir().unwrap();
        let place = Place::new(parent.path().join("agents"));
        fs::create_dir(place.folder()).unwrap();
        chown(place.folder(), Some(65534), None).unwrap();

        let refused = listen(HERE, &place, Weak::new()).err().unwrap();

        assert_eq!(refused.code, "agents_place");
        assert!(fs::symlink_metadata(place.socket()).is_err());
    }

    #[test]
    fn a_link_in_place_of_the_folder_is_refused() {
        let parent = tempfile::tempdir().unwrap();
        let elsewhere = parent.path().join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        let place = Place::new(parent.path().join("agents"));
        symlink(&elsewhere, place.folder()).unwrap();

        let refused = listen(HERE, &place, Weak::new()).err().unwrap();

        assert_eq!(refused.code, "agents_place");
        assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
    }

    #[test]
    fn a_path_longer_than_a_socket_may_have_is_refused() {
        let parent = tempfile::tempdir().unwrap();
        let place = Place::new(parent.path().join("a".repeat(LONGEST)));

        let refused = listen(HERE, &place, Weak::new()).err().unwrap();

        assert_eq!(refused.code, "agents_place");
        assert!(!place.folder().exists());
    }

    #[test]
    fn a_socket_left_by_a_crash_is_removed() {
        let parent = tempfile::tempdir().unwrap();
        let place = Place::new(parent.path().join("agents"));
        // Whether agent access is on or not: without a folder there is nothing.
        place.clear().unwrap();
        assert!(!place.folder().exists());
        fs::create_dir(place.folder()).unwrap();
        // Dropping it closes it, and the file stays.
        drop(UnixListener::bind(place.socket()).unwrap());
        assert!(fs::symlink_metadata(place.socket()).is_ok());

        place.clear().unwrap();

        assert!(fs::symlink_metadata(place.socket()).is_err());

        // A listener clears it too.
        drop(UnixListener::bind(place.socket()).unwrap());
        let listener = listen(HERE, &place, Weak::new()).unwrap();
        assert_eq!(
            answer(UnixStream::connect(place.socket()).unwrap()),
            greeting()
        );
        listener.stop();
    }

    #[test]
    fn a_socket_that_answers_is_left_alone() {
        let parent = tempfile::tempdir().unwrap();
        let place = Place::new(parent.path().join("agents"));
        fs::create_dir(place.folder()).unwrap();
        let running = UnixListener::bind(place.socket()).unwrap();

        assert_eq!(place.clear().err().unwrap().code, "agents_running");
        let refused = listen(HERE, &place, Weak::new()).err().unwrap();

        assert_eq!(refused.code, "agents_running");
        assert!(refused.retryable);
        assert!(UnixStream::connect(place.socket()).is_ok());
        drop(running);
    }

    #[test]
    fn something_else_with_the_sockets_name_is_left_alone() {
        let parent = tempfile::tempdir().unwrap();
        let place = Place::new(parent.path().join("agents"));
        fs::create_dir(place.folder()).unwrap();
        fs::write(place.socket(), "kept").unwrap();

        assert_eq!(place.clear().err().unwrap().code, "agents_place");
        let refused = listen(HERE, &place, Weak::new()).err().unwrap();

        assert_eq!(refused.code, "agents_place");
        assert_eq!(fs::read_to_string(place.socket()).unwrap(), "kept");
    }

    #[tokio::test]
    async fn only_the_user_is_let_in() {
        let (one, _other) = tokio::net::UnixStream::pair().unwrap();
        let me = own().unwrap();

        assert!(admits(&one, me));
        assert!(!admits(&one, me + 1));
        assert!(!admits(&one, 65534.max(me + 2)));
    }

    #[test]
    fn the_place_is_a_folder_of_its_own_and_short_enough() {
        let temporary = Path::new("/var/folders/zz/zyxvpxvq6csfxvn_n0000000000000/T");
        let fits = |place: &Place| place.socket().as_os_str().len() <= LONGEST;

        // In a temporary folder the name says whose it is: the folder can
        // be one for every user of the computer.
        let place = Place::under(None, temporary, 501);
        assert_eq!(
            place.socket(),
            temporary.join("sortwren-agents-501").join("agents.sock")
        );
        assert!(fits(&place));
        assert!(fits(&Place::under(None, temporary, u32::MAX)));
        let other = Place::under(None, Path::new("/tmp"), 1001);
        assert_eq!(other.folder(), Path::new("/tmp/sortwren-agents-1001"));

        // The runtime folder is the user's alone, where the system has one.
        let runtime = Place::under(Some("/run/user/1000".as_ref()), temporary, 1000);
        assert_eq!(
            runtime.folder(),
            Path::new("/run/user/1000/sortwren-agents")
        );
        for unusable in ["", "run/user/1000"] {
            let place = Place::under(Some(unusable.as_ref()), temporary, 501);
            assert_eq!(place.folder(), temporary.join("sortwren-agents-501"));
        }

        let here = Place::here();
        let me = own().unwrap();
        let named = format!("sortwren-agents-{me}");
        assert!(here.folder().is_absolute());
        assert!(here.folder().ends_with("sortwren-agents") || here.folder().ends_with(named));
        assert!(fits(&here));
    }
}
