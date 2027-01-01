//! When agents can connect at all: only while the stored switch is on and the
//! mail is open. Every test has a folder of its own for the socket.

use deskpost_core::model::UpdatePlace;

use super::super::{App, app};
use crate::agents::listener::Place;

/// Not a store package.
const HERE: UpdatePlace = UpdatePlace::Deb;

/// An app whose agents would connect in a folder of this test.
fn desk(here: UpdatePlace) -> (App, Place, tempfile::TempDir) {
    let parent = tempfile::tempdir().unwrap();
    let place = Place::new(parent.path().join("agents"));
    let app = app();
    app.core.agents_at(here, place.clone());
    (app, place, parent)
}

/// What the user was told about agents. The account's servers cannot be
/// reached, which is told too and is not of interest here.
pub(in super::super) fn told(app: &App) -> Vec<String> {
    let notices = app.notices().into_iter();
    notices.filter(|notice| notice.contains("agent")).collect()
}

#[tokio::test]
async fn agents_find_nothing_while_the_switch_is_off() {
    let (app, place, _parent) = desk(HERE);
    assert!(!app.core.store.agents_allowed().unwrap());

    app.core.start().unwrap();
    assert!(!place.folder().exists(), "not even the folder");
    app.core.erase_all().await.unwrap();
    assert!(!place.folder().exists());
    app.core.start().unwrap();
    app.core.admit_agents();
    assert!(!place.folder().exists());
    app.core.close().unwrap();
    assert!(!place.folder().exists());
    assert!(told(&app).is_empty());
}

#[tokio::test]
async fn agents_find_nothing_in_a_store_package() {
    for store in [UpdatePlace::SnapStore, UpdatePlace::MicrosoftStore] {
        let (app, place, _parent) = desk(store);
        app.core.store.allow_agents(true).unwrap();

        app.core.start().unwrap();

        assert!(!place.folder().exists());
        assert!(told(&app).is_empty(), "there is nothing to tell");
        app.core.close().unwrap();
    }
}

#[cfg(unix)]
mod sockets {
    use std::fs;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::fs::MetadataExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::time::{Duration, Instant};

    use deskpost_core::Store;
    use deskpost_core::model::{AgentId, AgentLevel};
    use serde_json::{Value, json};

    use super::super::super::{Memory, account};
    use super::{HERE, desk, told};
    use crate::agents::listener::Place;
    use crate::opening::Mailbox;
    use crate::state::{Event, lock, now};
    use crate::vault::Vault;

    fn listens(place: &Place) -> bool {
        UnixStream::connect(place.socket()).is_ok()
    }

    /// What the helper would say over the socket, line by line.
    struct Line {
        read: BufReader<UnixStream>,
        write: UnixStream,
    }

    impl Line {
        /// Connects, hears the version and says the key.
        fn known(place: &Place, key: &str) -> Self {
            let write = UnixStream::connect(place.socket()).unwrap();
            write
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let read = BufReader::new(write.try_clone().unwrap());
            let mut line = Self { read, write };
            assert!(line.hear().unwrap()["deskpost"].is_string());
            line.say(&json!({ "key": key }));
            assert_eq!(line.hear(), Some(json!({ "welcome": true })));
            line
        }

        fn say(&mut self, words: &Value) {
            writeln!(self.write, "{words}").unwrap();
        }

        /// The next line. `None` once Deskpost has closed.
        fn hear(&mut self) -> Option<Value> {
            let mut line = String::new();
            let read = self.read.read_line(&mut line).unwrap();
            (read > 0).then(|| serde_json::from_str(&line).unwrap())
        }

        /// Calls a tool the way of 2026-07-28, without waiting for the answer.
        fn call(&mut self, id: u32, tool: &str) {
            let meta = json!({
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {},
            });
            let params = json!({ "name": tool, "arguments": {}, "_meta": meta });
            let request = json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call" });
            let mut request = request;
            request["params"] = params;
            self.say(&request);
        }
    }

    /// An agent that may read in "a", and its key.
    fn agent(store: &Store) -> (AgentId, String) {
        let added = store.add_agent("Claude Code", now()).unwrap();
        let id = added.agent.id;
        store
            .set_agent_level(id, "a", AgentLevel::Read, true, now())
            .unwrap();
        (id, added.key.0)
    }

    #[tokio::test]
    async fn an_agent_is_answered_over_the_socket() {
        let (app, place, _parent) = desk(HERE);
        app.core.store.allow_agents(true).unwrap();
        let (_, key) = agent(&app.core.store);
        app.core.start().unwrap();
        let mut line = Line::known(&place, &key);

        line.call(1, "accounts");

        let answer = line.hear().unwrap();
        let accounts = &answer["result"]["structuredContent"]["accounts"];
        assert_eq!(accounts[0]["address"], json!("a@me.example"), "{answer}");
        assert_eq!(accounts[0]["level"], json!("read"));
        app.core.close().unwrap();
    }

    #[tokio::test]
    async fn a_key_that_no_agent_has_is_refused_over_the_socket_and_counted() {
        let (app, place, _parent) = desk(HERE);
        app.core.store.allow_agents(true).unwrap();
        app.core.start().unwrap();
        let stream = UnixStream::connect(place.socket()).unwrap();
        let read = BufReader::new(stream.try_clone().unwrap());
        let mut line = Line {
            read,
            write: stream,
        };
        line.hear().unwrap();

        line.say(&json!({ "key": "deskpost_agent_".to_owned() + &"0".repeat(64) }));

        let refused = line.hear().unwrap();
        assert!(
            refused["refused"]
                .as_str()
                .unwrap()
                .starts_with("This agent has no access.")
        );
        assert_eq!(line.hear(), None);
        assert_eq!(app.core.gate.refused_without_key(), 1);
        app.core.close().unwrap();
    }

    /// Also a call that waits for its turn is not answered afterwards, and
    /// does no work: it writes no use and the window hears of none.
    #[tokio::test]
    async fn agents_connections_end_within_a_second_of_being_turned_away() {
        let (app, place, _parent) = desk(HERE);
        app.core.store.allow_agents(true).unwrap();
        let (id, key) = agent(&app.core.store);
        app.core.start().unwrap();
        let mut idle = Line::known(&place, &key);
        let mut waiting = Line::known(&place, &key);
        // As if a call of the agent was being answered.
        let turn = app.core.gate.turn(id).await.unwrap();
        waiting.call(1, "accounts");
        while app.core.gate.waiting(id) == 0 {
            std::thread::sleep(Duration::from_millis(5));
        }

        let started = Instant::now();
        app.core.turn_agents_away();

        assert_eq!(idle.hear(), None);
        let last = waiting.hear();
        let accounts = last
            .as_ref()
            .map(|last| &last["result"]["structuredContent"]);
        assert!(accounts.is_none_or(Value::is_null), "{last:?}");
        assert!(last.is_none() || waiting.hear().is_none());
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
        assert!(!place.socket().exists());

        // The call that waited gets its turn now, if it is still there.
        drop(turn);
        let started = Instant::now();
        while app.core.gate.waiting(id) != 0 {
            assert!(started.elapsed() < Duration::from_secs(10), "it waits on");
            std::thread::sleep(Duration::from_millis(5));
        }
        // Whatever took the turn has ended its work by the time it is free.
        let turn = app.core.gate.turn(id).await.unwrap();
        let agents = app.core.store.agents().unwrap();
        assert_eq!(agents[0].last_used_at, None, "no use was written");
        assert!(app.core.store.agent_log(None, 10).unwrap().is_empty());
        let activity = |event: &&Event| matches!(event, Event::AgentActivity);
        assert_eq!(lock(&app.events).iter().filter(activity).count(), 0);
        drop(turn);
        app.core.close().unwrap();
    }

    /// Turning agents away does not return before their connections have
    /// ended. Nothing waits here for the listener's tasks: each connection
    /// is at its end the moment the call is back, with or without a key.
    #[tokio::test]
    async fn every_connection_has_ended_by_the_time_agents_were_turned_away() {
        let (app, place, _parent) = desk(HERE);
        app.core.store.allow_agents(true).unwrap();
        let (_, key) = agent(&app.core.store);
        app.core.start().unwrap();
        let mut open: Vec<Line> = (0..24).map(|_| Line::known(&place, &key)).collect();
        for _ in 0..4 {
            let write = UnixStream::connect(place.socket()).unwrap();
            let read = BufReader::new(write.try_clone().unwrap());
            let mut line = Line { read, write };
            assert!(line.hear().unwrap()["deskpost"].is_string());
            open.push(line);
        }

        app.core.turn_agents_away();

        for (which, line) in open.iter_mut().enumerate() {
            // Whatever is not there yet is not waited for.
            line.write.set_nonblocking(true).unwrap();
            let mut rest = String::new();
            let read = line.read.read_line(&mut rest).map_err(|error| error.kind());
            assert_eq!((read, rest.as_str()), (Ok(0), ""), "connection {which}");
        }
        app.core.close().unwrap();
    }

    /// C2, with the switch as the settings turn it.
    #[tokio::test]
    async fn the_switch_starts_the_listening_and_ends_every_connection_when_turned_off() {
        let (app, place, _parent) = desk(HERE);
        let (_, key) = agent(&app.core.store);
        app.core.start().unwrap();
        assert!(!place.folder().exists(), "off at first");

        app.core.allow_agents(true).unwrap();

        assert!(app.core.store.agents_allowed().unwrap());
        assert!(app.core.agents_state().unwrap().allowed);
        let mut line = Line::known(&place, &key);
        line.call(1, "accounts");
        let answer = line.hear().unwrap();
        assert!(
            answer["result"]["structuredContent"].is_object(),
            "{answer}"
        );
        let mut idle = Line::known(&place, &key);
        // Said again, it goes on listening on the same socket.
        let first = file(&place);
        app.core.allow_agents(true).unwrap();
        assert_eq!(file(&place), first);

        let started = Instant::now();
        app.core.allow_agents(false).unwrap();

        assert_eq!(line.hear(), None);
        assert_eq!(idle.hear(), None);
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
        assert!(!place.socket().exists());
        assert!(!listens(&place), "the next call of any agent finds nothing");
        assert!(!app.core.store.agents_allowed().unwrap());
        // It stays off over a restart.
        app.core.close().unwrap();
        assert!(!place.socket().exists());
        assert!(told(&app).is_empty());
    }

    /// The command runs on any thread, so the switch can be turned twice at
    /// once. Whichever comes last, what is stored and what listens agree.
    #[tokio::test]
    async fn the_switch_turned_both_ways_at_once_leaves_what_is_stored_and_what_listens_agreed() {
        let (app, place, _parent) = desk(HERE);
        app.core.start().unwrap();
        for round in 0..300 {
            let together = std::sync::Barrier::new(2);
            std::thread::scope(|both| {
                for allowed in [true, false] {
                    let (core, together) = (&app.core, &together);
                    both.spawn(move || {
                        together.wait();
                        core.allow_agents(allowed).unwrap();
                    });
                }
            });

            let state = app.core.agents_state().unwrap();
            assert_eq!(state.allowed, state.listening, "round {round}");
            assert_eq!(state.not_listening, None, "round {round}");
            assert_eq!(listens(&place), state.allowed, "round {round}");
        }
        app.core.close().unwrap();
    }

    /// Nothing listens while the background work is stopped. Whatever starts
    /// it again reads the switch.
    #[tokio::test]
    async fn the_switch_turned_on_while_nothing_runs_listens_from_the_next_start() {
        let (app, place, _parent) = desk(HERE);

        app.core.allow_agents(true).unwrap();

        assert!(!place.folder().exists());
        app.core.start().unwrap();
        assert!(listens(&place));
        app.core.close().unwrap();
    }

    /// As for the install of an update and for closing: the switch is kept,
    /// and no command starts the listening against a version that is going.
    #[tokio::test]
    async fn the_switch_turned_on_while_agents_are_kept_out_starts_nothing() {
        let (app, place, _parent) = desk(HERE);
        app.core.start().unwrap();
        app.core.keep_agents_out();

        app.core.allow_agents(true).unwrap();

        assert!(!place.folder().exists(), "nothing listens");
        assert!(app.core.store.agents_allowed().unwrap(), "it is stored");
        let state = app.core.agents_state().unwrap();
        assert!(state.allowed && !state.listening);
        assert_eq!(
            state.not_listening.as_deref(),
            Some("No agent can connect while Deskpost starts, restarts or closes.")
        );
        // Said again, and turned off and on: still nothing.
        app.core.allow_agents(false).unwrap();
        assert_eq!(app.core.agents_state().unwrap().not_listening, None);
        app.core.allow_agents(true).unwrap();
        assert!(!listens(&place));
        // The install failed: whatever lets agents in again reads the switch.
        app.core.admit_agents();
        assert!(listens(&place));
        let state = app.core.agents_state().unwrap();
        assert!(state.listening);
        assert_eq!(state.not_listening, None);
        assert!(told(&app).is_empty());
        app.core.close().unwrap();
        assert!(!listens(&place));
    }

    /// Agents are let in again whatever the read of the switch says, also
    /// when it fails: nothing listens then, the user is told, and the
    /// switch starts the listening as soon as the mail file answers again.
    /// Nobody is kept out until the next restart.
    #[tokio::test]
    async fn a_switch_that_cannot_be_read_when_agents_are_let_in_keeps_nobody_out_for_good() {
        let (app, place, _parent) = desk(HERE);
        app.core.start().unwrap();
        app.core.keep_agents_out();
        app.core.store.close().unwrap();

        app.core.admit_agents();

        // The background work may have met the closed file too.
        assert!(!app.notices().is_empty(), "the user is told");
        assert!(!place.folder().exists(), "nothing listens");
        // The mail file answers again.
        let other = Store::open_in_memory().unwrap();
        other.insert_account(&account("a")).unwrap();
        app.core.store.take_over(other);
        let state = app.core.agents_state().unwrap();
        assert!(!state.allowed && !state.listening);
        app.core.allow_agents(true).unwrap();
        assert!(listens(&place));
        let state = app.core.agents_state().unwrap();
        assert!(state.allowed && state.listening);
        assert_eq!(state.not_listening, None);
        app.core.close().unwrap();
        assert!(!listens(&place));
    }

    /// The switch does not read as on with nothing behind it: the settings
    /// are told that nothing listens, and why.
    #[tokio::test]
    async fn a_start_at_which_nothing_can_listen_says_so_while_the_switch_is_on() {
        let (app, place, _parent) = desk(HERE);
        // Something that is no folder is where the folder would be.
        fs::write(place.folder(), b"").unwrap();
        app.core.store.allow_agents(true).unwrap();

        app.core.start().unwrap();

        let notices = told(&app);
        assert_eq!(notices.len(), 1, "{notices:?}");
        let state = app.core.agents_state().unwrap();
        assert!(state.allowed, "the switch is as the user left it");
        assert!(!state.listening);
        assert_eq!(state.not_listening.as_ref(), Some(&notices[0]));
        let said = serde_json::to_value(&state).unwrap();
        assert_eq!(said["listening"], json!(false));
        assert_eq!(said["notListening"], json!(notices[0]));

        // Another Deskpost listens there instead.
        fs::remove_file(place.folder()).unwrap();
        fs::create_dir(place.folder()).unwrap();
        let other = UnixListener::bind(place.socket()).unwrap();
        app.core.admit_agents();
        let state = app.core.agents_state().unwrap();
        assert!(state.allowed && !state.listening);
        assert_eq!(
            state.not_listening.as_deref(),
            Some(
                "Another Deskpost on this computer already listens for agents. Quit it, then try again."
            )
        );

        // Once nothing is in the way, the next try listens and has no reason.
        drop(other);
        app.core.admit_agents();
        assert!(listens(&place));
        let state = app.core.agents_state().unwrap();
        assert!(state.listening);
        assert_eq!(state.not_listening, None);
        // Off, there is nothing to explain.
        app.core.allow_agents(false).unwrap();
        let state = app.core.agents_state().unwrap();
        assert!(!state.allowed && !state.listening);
        assert_eq!(state.not_listening, None);
        app.core.close().unwrap();
    }

    #[tokio::test]
    async fn the_switch_stays_off_when_nothing_can_listen() {
        let (app, place, _parent) = desk(HERE);
        app.core.start().unwrap();
        // Something that is no folder is where the folder would be.
        fs::write(place.folder(), b"").unwrap();

        let failed = app.core.allow_agents(true).unwrap_err();

        assert_eq!(failed.code, "agents_place");
        assert!(
            !app.core.store.agents_allowed().unwrap(),
            "it does not say on"
        );
        assert!(told(&app).is_empty(), "the answer says it, and no notice");
        app.core.close().unwrap();
    }

    fn file(place: &Place) -> u64 {
        fs::symlink_metadata(place.socket()).unwrap().ino()
    }

    #[tokio::test]
    async fn agents_can_connect_from_the_start_until_the_mail_is_closed() {
        let (app, place, _parent) = desk(HERE);
        app.core.store.allow_agents(true).unwrap();

        app.core.start().unwrap();
        assert!(listens(&place));
        let first = file(&place);
        // A window that was loaded again.
        app.core.start().unwrap();
        app.core.admit_agents();
        assert_eq!(file(&place), first, "the same one goes on");

        app.core.close().unwrap();
        assert!(!place.socket().exists());
        assert!(!listens(&place));
        assert!(told(&app).is_empty());
    }

    #[tokio::test]
    async fn agents_are_turned_away_without_a_word_to_the_store() {
        let (app, place, _parent) = desk(HERE);
        app.core.store.allow_agents(true).unwrap();
        app.core.start().unwrap();

        app.core.turn_agents_away();
        assert!(!place.socket().exists());
        assert!(app.core.store.agents_allowed().unwrap());
        app.core.admit_agents();
        assert!(listens(&place));
        app.core.close().unwrap();
    }

    /// The process was killed, so nothing removed the socket.
    #[tokio::test]
    async fn agents_find_no_socket_of_a_crash_after_a_start_with_the_switch_off() {
        let (app, place, _parent) = desk(HERE);
        fs::create_dir(place.folder()).unwrap();
        drop(UnixListener::bind(place.socket()).unwrap());
        assert!(place.socket().exists());

        app.core.start().unwrap();

        assert!(!place.socket().exists());
        assert!(told(&app).is_empty());
        app.core.close().unwrap();
    }

    /// It belongs to another Deskpost that runs, with other mail.
    #[tokio::test]
    async fn agents_keep_a_socket_that_answers_when_the_switch_is_off() {
        let (app, place, _parent) = desk(HERE);
        fs::create_dir(place.folder()).unwrap();
        let _other = UnixListener::bind(place.socket()).unwrap();

        app.core.start().unwrap();
        assert!(listens(&place));
        app.core.close().unwrap();
        assert!(listens(&place));
        assert!(told(&app).is_empty());
    }

    #[tokio::test]
    async fn agents_cannot_connect_once_everything_is_erased() {
        let (app, place, _parent) = desk(HERE);
        app.core.store.allow_agents(true).unwrap();
        app.core.start().unwrap();
        assert!(listens(&place));

        app.core.erase_all().await.unwrap();

        assert!(!place.socket().exists());
        assert!(!app.core.store.agents_allowed().unwrap());
        // Nothing brings it back.
        app.core.start().unwrap();
        app.core.admit_agents();
        assert!(!place.socket().exists());
        app.core.close().unwrap();
    }

    /// As when the disk is full. Nothing was erased, so all goes on.
    #[tokio::test]
    async fn agents_can_connect_again_when_nothing_could_be_erased() {
        let (app, place, _parent) = desk(HERE);
        app.core.store.allow_agents(true).unwrap();
        app.core.start().unwrap();
        app.core.store.refuse_writes().unwrap();

        app.core.erase_all().await.unwrap_err();

        assert!(listens(&place));
        app.core.close().unwrap();
    }

    /// Quitting keeps agents out and then sends the last message, which can
    /// take a while. The window is still there, and erasing can fail.
    #[tokio::test]
    async fn agents_stay_out_when_nothing_could_be_erased_while_deskpost_closes() {
        let (app, place, _parent) = desk(HERE);
        app.core.store.allow_agents(true).unwrap();
        app.core.start().unwrap();
        app.core.keep_agents_out();
        app.core.store.refuse_writes().unwrap();

        app.core.erase_all().await.unwrap_err();

        assert!(!listens(&place), "an agent can connect while it closes");
        app.core.close().unwrap();
    }

    /// The mail does not wait for agents.
    #[tokio::test]
    async fn a_place_that_is_not_the_users_is_told_to_them_not_to_agents() {
        let (app, place, _parent) = desk(HERE);
        fs::write(place.folder(), "").unwrap();
        app.core.store.allow_agents(true).unwrap();

        app.core.start().unwrap();

        assert_eq!(lock(&app.core.workers).len(), 1, "mail is fetched");
        let notices = told(&app);
        assert_eq!(notices.len(), 1, "{notices:?}");
        assert!(notices[0].starts_with("The place where agents connect"));
        app.core.close().unwrap();
    }

    fn on_disk() -> (Mailbox, Place, Memory, tempfile::TempDir) {
        let folder = tempfile::tempdir().unwrap();
        let place = Place::new(folder.path().join("agents"));
        let memory = Memory::default();
        let mailbox = Mailbox::new(folder.path().join("mail.db"), Vault::new(memory.clone()))
            .for_agents(HERE, place.clone());
        (mailbox, place, memory, folder)
    }

    #[tokio::test]
    async fn agents_can_connect_again_after_the_mail_file_was_opened_again() {
        let (mailbox, place, _memory, _folder) = on_disk();
        let core = mailbox.open(|_| {}).await.unwrap();
        core.store.insert_account(&account("a")).unwrap();
        core.start().unwrap();
        assert!(!place.folder().exists(), "a new mailbox has it off");
        core.store.allow_agents(true).unwrap();
        core.admit_agents();
        assert!(listens(&place));

        // Something could not be read for a moment, and the window asks again.
        fs::write(mailbox.path.with_extension("db.damaged"), "").unwrap();
        let core = mailbox.open(|_| {}).await.unwrap();
        assert!(!place.socket().exists(), "the file was closed");
        core.start().unwrap();
        assert!(listens(&place));
        core.close().unwrap();
        assert!(!place.socket().exists());
    }

    #[tokio::test]
    async fn agents_cannot_connect_to_a_file_with_noted_damage() {
        let (mailbox, place, _memory, _folder) = on_disk();
        let core = mailbox.open(|_| {}).await.unwrap();
        core.store.allow_agents(true).unwrap();
        fs::write(mailbox.path.with_extension("db.damaged"), "").unwrap();

        core.start().unwrap();

        assert!(!place.folder().exists());
        let state = core.agents_state().unwrap();
        assert!(state.allowed && !state.listening);
        assert_eq!(
            state.not_listening.as_deref(),
            Some("Deskpost has a problem with its mail file, so no agent can connect.")
        );
        core.close().unwrap();
    }

    /// Damage is noted without an event, so the call that finds it ends the
    /// listening.
    #[tokio::test]
    async fn a_call_that_finds_damage_noted_is_told_and_then_nobody_listens() {
        let (mailbox, place, _memory, _folder) = on_disk();
        let core = mailbox.open(|_| {}).await.unwrap();
        core.store.insert_account(&account("a")).unwrap();
        core.store.allow_agents(true).unwrap();
        let (_, key) = agent(&core.store);
        core.start().unwrap();
        let mut line = Line::known(&place, &key);
        let mut idle = Line::known(&place, &key);
        fs::write(mailbox.path.with_extension("db.damaged"), "").unwrap();

        let started = Instant::now();
        line.call(1, "accounts");

        let answer = line.hear().unwrap();
        assert_eq!(answer["result"]["isError"], json!(true), "{answer}");
        assert_eq!(
            answer["result"]["content"][0]["text"],
            json!("Deskpost has a problem with its mail file. Open Deskpost.")
        );
        assert_eq!(line.hear(), None);
        assert_eq!(idle.hear(), None, "every connection ends");
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
        assert!(!place.socket().exists());
        // Nothing brings it back while the damage is noted.
        core.admit_agents();
        assert!(!place.socket().exists());
        core.close().unwrap();
    }

    /// The same at the door: a helper that connects just then is told why.
    #[tokio::test]
    async fn a_connection_that_finds_damage_noted_is_told_and_then_nobody_listens() {
        let (mailbox, place, _memory, _folder) = on_disk();
        let core = mailbox.open(|_| {}).await.unwrap();
        core.store.insert_account(&account("a")).unwrap();
        core.store.allow_agents(true).unwrap();
        let (_, key) = agent(&core.store);
        core.start().unwrap();
        fs::write(mailbox.path.with_extension("db.damaged"), "").unwrap();
        let stream = UnixStream::connect(place.socket()).unwrap();
        let read = BufReader::new(stream.try_clone().unwrap());
        let mut line = Line {
            read,
            write: stream,
        };
        line.hear().unwrap();

        line.say(&json!({ "key": key }));

        let refused = line.hear().unwrap();
        assert_eq!(
            refused["refused"],
            json!("Deskpost has a problem with its mail file. Open Deskpost.")
        );
        assert_eq!(line.hear(), None);
        let gone = (0..50).any(|_| {
            std::thread::sleep(Duration::from_millis(20));
            !place.socket().exists()
        });
        assert!(gone);
        core.close().unwrap();
    }

    #[tokio::test]
    async fn agents_cannot_connect_after_starting_over() {
        let (mailbox, place, memory, _folder) = on_disk();
        let core = mailbox.open(|_| {}).await.unwrap();
        core.store.allow_agents(true).unwrap();
        core.start().unwrap();
        assert!(listens(&place));
        // As after quitting. Then the key is lost.
        core.close().unwrap();
        lock(&memory.items).clear();
        let lost = mailbox.open(|_| {}).await.err().unwrap();
        assert_eq!(lost.code, "database_key_missing");

        let core = mailbox.start_over(|_| {}).await.unwrap();
        core.start().unwrap();

        assert!(!core.store.agents_allowed().unwrap());
        assert!(!place.socket().exists());
        core.close().unwrap();
    }
}
