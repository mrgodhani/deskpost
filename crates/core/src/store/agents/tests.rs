//! Agents, their keys and their access, on made-up accounts.

mod change;
mod draft;
mod limits;
mod log;
mod places;
mod read;
mod search;

use std::path::Path;

use super::sha256::sha256;
use super::{KEY_DIGITS, KEY_PREFIX};
use crate::Store;
use crate::model::*;
use crate::store::common::*;

const OTHER: &str = "b@studio.example";

fn added(store: &Store, name: &str) -> (AgentId, String) {
    let added = store.add_agent(name, NOW).expect("adds the agent");
    (added.agent.id, added.key.0)
}

fn agent(store: &Store, id: AgentId) -> Agent {
    let agents = store.agents().expect("lists");
    let found = agents.into_iter().find(|agent| agent.id == id);
    found.expect("has the agent")
}

fn level(store: &Store, id: AgentId, account: &str) -> AgentLevel {
    store.agent_level(id, account).expect("reads the level")
}

fn allow(store: &Store, id: AgentId, account: &str, level: AgentLevel) {
    store
        .set_agent_level(id, account, level, true, NOW)
        .expect("sets the level");
}

fn code(result: Result<impl Sized, AppError>) -> String {
    result.err().expect("is refused").code
}

fn rows(store: &Store, table: &str) -> i64 {
    let sql = format!("SELECT COUNT(*) FROM {table}");
    store
        .read(|c| Ok(c.query_row(&sql, [], |row| row.get(0))?))
        .expect("counts")
}

fn on_file() -> (tempfile::TempDir, std::path::PathBuf, Store) {
    let folder = tempfile::tempdir().expect("temp folder");
    let path = folder.path().join("mail.db");
    let store = Store::create(&path, &file_key(1)).expect("creates");
    add_account(&store, "a", ME, MailProvider::Custom);
    (folder, path, store)
}

fn file_after_closing(store: &Store, path: &Path) -> Vec<u8> {
    store.close().expect("closes");
    decrypted(path, 1)
}

#[test]
fn agent_access_is_off_in_a_new_mailbox_and_stays_as_set() {
    let (_folder, path, store) = on_file();
    assert!(!store.agents_allowed().expect("reads"));
    store.allow_agents(true).expect("turns it on");
    assert!(store.agents_allowed().expect("reads"));
    store.close().expect("closes");
    let store = Store::open(&path, &file_key(1)).expect("opens");
    assert!(
        store.agents_allowed().expect("reads"),
        "also after a restart"
    );
    store.allow_agents(false).expect("turns it off");
    assert!(!store.agents_allowed().expect("reads"));
}

#[test]
fn a_new_agent_has_no_access_and_an_account_added_later_has_none() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    let new = agent(&store, id);
    assert_eq!((new.name.as_str(), new.paused), ("Claude Code", false));
    assert_eq!((new.created_at, new.last_used_at), (NOW, None));
    assert!(new.access.is_empty());
    assert_eq!(level(&store, id, "a"), AgentLevel::None);

    allow(&store, id, "a", AgentLevel::Organise);
    add_account(&store, "b", OTHER, MailProvider::Custom);
    assert_eq!(level(&store, id, "b"), AgentLevel::None);
    let access = agent(&store, id).access;
    assert_eq!(access.len(), 1, "{access:?}");
    assert_eq!(
        (access[0].account_id.as_str(), access[0].level),
        ("a", AgentLevel::Organise)
    );

    let (second, _) = added(&store, "Codex");
    for account in ["a", "b"] {
        assert_eq!(level(&store, second, account), AgentLevel::None);
    }
}

#[test]
fn the_first_access_to_an_account_needs_consent_and_later_changes_do_not() {
    let store = store();
    add_account(&store, "b", OTHER, MailProvider::Custom);
    let (id, _) = added(&store, "Claude Code");
    let set = |account, level, consent| store.set_agent_level(id, account, level, consent, NOW);

    assert_eq!(code(set("a", AgentLevel::Read, false)), "agent_consent");
    assert_eq!(level(&store, id, "a"), AgentLevel::None);
    assert!(agent(&store, id).access.is_empty());

    set("a", AgentLevel::Read, true).expect("allows");
    assert_eq!(level(&store, id, "a"), AgentLevel::Read);
    set("a", AgentLevel::Draft, false).expect("raises");
    assert_eq!(level(&store, id, "a"), AgentLevel::Draft);
    set("a", AgentLevel::None, false).expect("lowers");
    assert_eq!(level(&store, id, "a"), AgentLevel::None);
    set("a", AgentLevel::Organise, false).expect("was agreed to before");
    assert_eq!(level(&store, id, "a"), AgentLevel::Organise);

    // Consent is for one agent in one account.
    assert_eq!(code(set("b", AgentLevel::Read, false)), "agent_consent");
    let (other, _) = added(&store, "Codex");
    let unasked = store.set_agent_level(other, "a", AgentLevel::Read, false, NOW);
    assert_eq!(code(unasked), "agent_consent");
}

#[test]
fn no_access_needs_no_consent_and_records_none() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    for consent in [false, true] {
        store
            .set_agent_level(id, "a", AgentLevel::None, consent, NOW)
            .expect("stays as it is");
    }
    assert!(agent(&store, id).access.is_empty());
    let unasked = store.set_agent_level(id, "a", AgentLevel::Read, false, NOW);
    assert_eq!(code(unasked), "agent_consent");
}

#[test]
fn each_level_includes_the_ones_before() {
    use AgentLevel::{Draft, None, Organise, Read};
    assert!(None < Read && Read < Organise && Organise < Draft);
    let names = [None, Read, Organise, Draft].map(|level| serde_json::to_string(&level).unwrap());
    assert_eq!(names, ["\"none\"", "\"read\"", "\"organise\"", "\"draft\""]);
}

#[test]
fn a_key_has_a_fixed_beginning_and_finds_its_agent() {
    let store = store();
    let (first, key) = added(&store, "Claude Code");
    let (second, other) = added(&store, "Codex");
    for key in [&key, &other] {
        let digits = key.strip_prefix(KEY_PREFIX).expect("begins as every key");
        assert_eq!(digits.len(), KEY_DIGITS);
        assert!(digits.len() * 4 >= 128, "at least 128 random bits");
        assert!(
            digits
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        );
        // A key made of one digit would mean that nothing random went in.
        assert!(digits.bytes().any(|b| b != digits.as_bytes()[0]));
    }
    assert_ne!(key, other);
    let found = |key: &str| {
        store
            .agent_for_key(key)
            .expect("looks")
            .map(|agent| agent.id)
    };
    assert_eq!(found(&key), Some(first));
    assert_eq!(found(&other), Some(second));
    let unknown = format!("{KEY_PREFIX}{}", "0".repeat(KEY_DIGITS));
    assert_eq!(found(&unknown), None);
}

#[test]
fn a_key_never_shows_in_a_log() {
    let store = store();
    let added = store.add_agent("Claude Code", NOW).expect("adds");
    let shown = format!("{added:?} {:?}", added.key);
    assert!(!shown.contains(&added.key.0), "{shown}");
    assert!(!shown.contains(&added.key.0[KEY_PREFIX.len()..]));
}

#[test]
fn a_malformed_key_is_refused_without_a_database_read() {
    let store = store();
    let (_, key) = added(&store, "Claude Code");
    let digits = &key[KEY_PREFIX.len()..];
    let malformed = [
        String::new(),
        digits.to_owned(),
        KEY_PREFIX.to_owned(),
        key[..key.len() - 1].to_owned(),
        format!("{key}0"),
        format!(" {key}"),
        format!("{key}\n"),
        key.to_uppercase(),
        format!("{KEY_PREFIX}{}", digits.to_uppercase()),
        format!("{KEY_PREFIX}{}g", &digits[1..]),
        format!("{KEY_PREFIX}{}é", &digits[2..]),
        format!("deskpost_agentX{digits}"),
        "' OR 1 = 1 --".to_owned(),
    ];
    for key in &malformed {
        assert!(store.agent_for_key(key).expect("looks").is_none(), "{key}");
    }
    // Nothing can be read from a closed store, so an answer did not come from it.
    store.close().expect("closes");
    assert!(store.agent_for_key(&key).is_err(), "a key is looked up");
    for key in &malformed {
        let answer = store.agent_for_key(key);
        assert!(matches!(answer, Ok(None)), "{key} was looked up");
    }
}

#[test]
fn the_database_holds_no_key_only_its_hash() {
    let (_folder, path, store) = on_file();
    let (_, key) = added(&store, "Claude Code");
    let digits = &key[KEY_PREFIX.len()..];
    let bytes: Vec<u8> = (0..digits.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&digits[at..at + 2], 16).expect("digits"))
        .collect();
    let file = file_after_closing(&store, &path);
    assert!(
        contains(&file, &sha256(key.as_bytes())),
        "the hash is stored"
    );
    assert!(!contains(&file, key.as_bytes()));
    assert!(!contains(&file, digits.as_bytes()));
    assert!(!contains(&file, &bytes));
    assert!(!contains(&file, KEY_PREFIX.as_bytes()));
}

#[test]
fn a_new_key_ends_the_old_one_at_once_and_keeps_the_access() {
    let (_folder, path, store) = on_file();
    let (id, old) = added(&store, "Claude Code");
    allow(&store, id, "a", AgentLevel::Read);
    store.pause_agent(id, true).expect("pauses");
    let new = store.renew_agent_key(id).expect("makes a new key").0;
    assert_ne!(new, old);
    assert!(store.agent_for_key(&old).expect("looks").is_none());
    let found = store.agent_for_key(&new).expect("looks").expect("is known");
    assert_eq!((found.id, found.paused), (id, true));
    assert_eq!(level(&store, id, "a"), AgentLevel::Read);
    assert_eq!(store.agents().expect("lists").len(), 1);

    let file = file_after_closing(&store, &path);
    assert!(contains(&file, &sha256(new.as_bytes())));
    assert!(!contains(&file, &sha256(old.as_bytes())), "no copy stays");
    assert!(!contains(&file, new.as_bytes()));
}

#[test]
fn pausing_an_agent_keeps_its_levels() {
    let store = store();
    let (id, key) = added(&store, "Claude Code");
    let (other, _) = added(&store, "Codex");
    allow(&store, id, "a", AgentLevel::Draft);
    store.pause_agent(id, true).expect("pauses");
    let paused = store.agent_for_key(&key).expect("looks").expect("is known");
    assert!(paused.paused, "the caller refuses it");
    assert!(agent(&store, id).paused);
    assert!(!agent(&store, other).paused);
    assert_eq!(level(&store, id, "a"), AgentLevel::Draft);
    store.pause_agent(id, false).expect("allows again");
    assert!(!agent(&store, id).paused);
    assert_eq!(level(&store, id, "a"), AgentLevel::Draft);
}

#[test]
fn a_removed_agent_leaves_nothing_of_itself() {
    let (_folder, path, store) = on_file();
    let (id, key) = added(&store, "Harbourmaster");
    let (other, other_key) = added(&store, "Codex");
    allow(&store, id, "a", AgentLevel::Draft);
    allow(&store, other, "a", AgentLevel::Read);
    store.remove_agent(id).expect("removes");

    assert!(store.agent_for_key(&key).expect("looks").is_none());
    assert_eq!(level(&store, id, "a"), AgentLevel::None);
    let left = store.agents().expect("lists");
    assert_eq!(left.len(), 1);
    assert_eq!((left[0].id, left[0].access.len()), (other, 1));
    assert!(store.agent_for_key(&other_key).expect("looks").is_some());
    // A later agent never gets the number of a removed one.
    let (later, _) = added(&store, "Cursor");
    assert!(later > other && later != id);

    let file = file_after_closing(&store, &path);
    assert!(!contains(&file, b"Harbourmaster"));
    assert!(!contains(&file, &sha256(key.as_bytes())));
    assert!(contains(&file, &sha256(other_key.as_bytes())));
}

#[test]
fn removing_an_account_deletes_the_access_to_it() {
    let store = store();
    add_account(&store, "b", OTHER, MailProvider::Custom);
    let (id, key) = added(&store, "Claude Code");
    allow(&store, id, "a", AgentLevel::Read);
    allow(&store, id, "b", AgentLevel::Draft);
    store.remove_account("b").expect("removes");

    let access = agent(&store, id).access;
    assert_eq!(access.len(), 1, "{access:?}");
    assert_eq!(access[0].account_id, "a");
    assert_eq!(level(&store, id, "b"), AgentLevel::None);
    assert!(store.agent_for_key(&key).expect("looks").is_some());

    // The same account again is a new one: nothing was agreed to for it.
    add_account(&store, "b", OTHER, MailProvider::Custom);
    assert_eq!(level(&store, id, "b"), AgentLevel::None);
    let unasked = store.set_agent_level(id, "b", AgentLevel::Read, false, NOW);
    assert_eq!(code(unasked), "agent_consent");
}

#[test]
fn erasing_everything_leaves_no_agent_data_and_agent_access_off() {
    let store = store();
    let (id, key) = added(&store, "Claude Code");
    allow(&store, id, "a", AgentLevel::Draft);
    store.agent_used(id, NOW).expect("notes");
    store.allow_agents(true).expect("turns it on");
    let mark = store.mailbox_mark().expect("reads");

    store.erase_all(&[]).expect("erases");
    assert!(!store.agents_allowed().expect("reads"));
    assert!(store.agents().expect("lists").is_empty());
    assert!(store.agent_for_key(&key).expect("looks").is_none());
    assert_eq!(level(&store, id, "a"), AgentLevel::None);
    for table in ["agents", "agent_accounts"] {
        assert_eq!(rows(&store, table), 0, "{table}");
    }
    assert_ne!(store.mailbox_mark().expect("reads"), mark);

    // The first agent of the new mailbox is not taken for the old one.
    add_account(&store, "a", ME, MailProvider::Custom);
    let (new, _) = added(&store, "Claude Code");
    assert!(agent(&store, new).access.is_empty());
    assert_eq!(level(&store, new, "a"), AgentLevel::None);
}

#[test]
fn every_mailbox_has_a_mark_of_its_own_which_stays_until_it_is_erased() {
    let (_folder, path, store) = on_file();
    let mark = store.mailbox_mark().expect("reads");
    assert_eq!(mark.len(), 32, "16 bytes");
    assert!(mark.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    assert!(mark.bytes().any(|b| b != mark.as_bytes()[0]));
    add_account(&store, "b", OTHER, MailProvider::Custom);
    store.remove_account("b").expect("removes");
    store.close().expect("closes");
    let store = Store::open(&path, &file_key(1)).expect("opens");
    assert_eq!(
        store.mailbox_mark().expect("reads"),
        mark,
        "after a restart"
    );

    // Starting over makes a new file, as this is one.
    let started_over = Store::open_in_memory().expect("opens");
    assert_ne!(started_over.mailbox_mark().expect("reads"), mark);

    store.erase_all(&[]).expect("erases");
    let erased = store.mailbox_mark().expect("reads");
    assert_ne!(erased, mark);
    store.close().expect("closes");
    let store = Store::open(&path, &file_key(1)).expect("opens");
    assert_eq!(
        store.mailbox_mark().expect("reads"),
        erased,
        "after a restart"
    );
}

#[test]
fn the_time_of_the_last_accepted_call_is_kept() {
    let store = store();
    let (id, key) = added(&store, "Claude Code");
    let (other, _) = added(&store, "Codex");
    store.agent_used(id, NOW + MINUTE).expect("notes");
    assert_eq!(agent(&store, id).last_used_at, Some(NOW + MINUTE));
    assert_eq!(agent(&store, other).last_used_at, None);
    store.agent_used(id, NOW + 2 * MINUTE).expect("notes");
    let found = store.agent_for_key(&key).expect("looks").expect("is known");
    assert_eq!(found.last_used_at, Some(NOW + 2 * MINUTE));
}

#[test]
fn an_agent_needs_a_name_of_its_own() {
    let store = store();
    let (id, _) = added(&store, "  Claude Code \n");
    assert_eq!(agent(&store, id).name, "Claude Code");
    let long = "n".repeat(41);
    for name in ["", " \t ", long.as_str(), "Claude\nCode"] {
        assert_eq!(code(store.add_agent(name, NOW)), "agent_name", "{name:?}");
    }
    assert_eq!(code(store.add_agent("Claude Code", NOW)), "agent_name");
    assert_eq!(code(store.add_agent(" claude code", NOW)), "agent_name");
    store
        .add_agent(&"é".repeat(40), NOW)
        .expect("is short enough");
    assert_eq!(store.agents().expect("lists").len(), 2);
    // A name stays on one line and holds nothing that does not show or that
    // turns the text around.
    for hidden in [
        '\u{2028}', '\u{2029}', '\u{200b}', '\u{200d}', '\u{200f}', '\u{202a}', '\u{202e}',
        '\u{2066}', '\u{2069}', '\u{feff}',
    ] {
        let name = format!("Harbour{hidden}master");
        assert_eq!(code(store.add_agent(&name, NOW)), "agent_name", "{name:?}");
    }
    // Two names that look the same are one name: capitals outside ASCII and
    // the kind and number of spaces make no difference.
    store.add_agent("Éclair", NOW).expect("adds");
    store.add_agent("Harbour  master", NOW).expect("adds");
    for same in [
        "ÉCLAIR",
        "éclair",
        "Harbour master",
        "Harbour\u{a0}master",
        "harbour\tMASTER",
        "Claude  Code",
        "Claude\u{a0}code",
    ] {
        assert_eq!(code(store.add_agent(same, NOW)), "agent_name", "{same:?}");
    }
    let names: Vec<String> = store
        .agents()
        .expect("lists")
        .into_iter()
        .map(|a| a.name)
        .collect();
    assert_eq!(names[2..], ["Éclair", "Harbour  master"]);
    // The name is free again once its agent is removed.
    store.remove_agent(id).expect("removes");
    store.add_agent("Claude Code", NOW).expect("adds");
}

#[test]
fn an_agent_or_account_that_does_not_exist_is_refused() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    let gone = id + 1;
    assert_eq!(code(store.pause_agent(gone, true)), "not_found");
    assert_eq!(code(store.renew_agent_key(gone)), "not_found");
    assert_eq!(code(store.remove_agent(gone)), "not_found");
    assert_eq!(code(store.agent_used(gone, NOW)), "not_found");
    let set = |agent, account| store.set_agent_level(agent, account, AgentLevel::Read, true, NOW);
    assert_eq!(code(set(gone, "a")), "not_found");
    assert_eq!(code(set(id, "nobody")), "not_found");
    assert_eq!(level(&store, gone, "a"), AgentLevel::None);
    assert_eq!(level(&store, id, "nobody"), AgentLevel::None);
    assert!(agent(&store, id).access.is_empty());
}

#[test]
fn a_database_from_before_agents_gets_the_switch_off_and_a_mark() {
    let folder = tempfile::tempdir().expect("temp folder");
    let path = folder.path().join("mail.db");
    let connection = rusqlite::Connection::open(&path).expect("opens");
    for migration in &crate::store::MIGRATIONS[..8] {
        connection.execute_batch(migration).expect("migrates");
    }
    connection
        .execute_batch("PRAGMA user_version = 8")
        .expect("sets");
    drop(connection);
    let store = Store::open_unencrypted(&path).expect("upgrades");
    assert!(!store.agents_allowed().expect("reads"));
    assert!(store.agents().expect("lists").is_empty());
    assert_eq!(store.mailbox_mark().expect("reads").len(), 32);
}
