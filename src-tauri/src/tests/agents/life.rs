//! When agents can connect at all: only while the stored switch is on and the
//! mail is open. Every test has a folder of its own for the socket.

use sortwren_core::model::UpdatePlace;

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
    use std::os::unix::fs::MetadataExt;
    use std::os::unix::net::{UnixListener, UnixStream};

    use super::super::super::{Memory, account};
    use super::{HERE, desk, told};
    use crate::agents::listener::Place;
    use crate::opening::Mailbox;
    use crate::state::lock;
    use crate::vault::Vault;

    fn listens(place: &Place) -> bool {
        UnixStream::connect(place.socket()).is_ok()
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

    /// It belongs to another Sortwren that runs, with other mail.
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
