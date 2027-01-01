//! What the settings ask about agents, through `Core` as the commands do:
//! the switch, adding an agent, the list with its use, pausing, a new key,
//! removing, and a level with consent.

use std::time::Duration;

use serde_json::{Value, json};
use sortwren_core::model::*;

use super::super::{App, app};
use super::{Client, Era, refusal};
use crate::agents::listener::Place;
use crate::agents::settings::helper_beside;
use crate::state::{Event, lock, now};

const NO_ACCESS: &str =
    "This agent has no access. The person can check Settings, Agents in Sortwren.";

/// An app in this package, whose agents would connect in a folder of this
/// test. Nothing listens: the background work is not started.
fn desk(here: UpdatePlace) -> (App, tempfile::TempDir) {
    let parent = tempfile::tempdir().unwrap();
    let app = app();
    let place = Place::new(parent.path().join("agents"));
    app.core.agents_at(here, place);
    (app, parent)
}

/// An app that lets agents connect, with an agent of this name that may read
/// in "a", and its key.
fn with_agent(name: &str) -> (App, AgentId, String) {
    let app = app();
    app.core.store.allow_agents(true).unwrap();
    let (id, key) = add(&app, name);
    (app, id, key)
}

fn add(app: &App, name: &str) -> (AgentId, String) {
    let added = app.core.add_agent(name).unwrap();
    let id = added.agent.id;
    app.core
        .set_agent_level(id, "a", AgentLevel::Read, true)
        .unwrap();
    (id, added.key.0)
}

fn listed(app: &App, id: AgentId) -> AgentStatus {
    let agents = app.core.agents().unwrap();
    let found = agents.into_iter().find(|status| status.agent.id == id);
    found.expect("lists the agent")
}

/// How often the window was told this.
fn told(app: &App, which: fn(&Event) -> bool) -> usize {
    lock(&app.events).iter().filter(|e| which(e)).count()
}

fn in_use_changed(event: &Event) -> bool {
    matches!(event, Event::AgentsChanged)
}

/// The next line within a second. `None` once Sortwren has closed.
async fn ends(client: &mut Client) -> bool {
    let heard = tokio::time::timeout(Duration::from_secs(1), client.hear()).await;
    heard == Ok(None)
}

/// Waits for what a closed connection leaves behind.
async fn until(app: &App, holds: impl Fn(&App) -> bool) {
    for _ in 0..400 {
        if holds(app) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("it did not come about within two seconds");
}

/// What a key gets that is not let in.
async fn turned_away(app: &App, key: &str) -> Value {
    let mut client = Client::connect(app).await;
    client.hear().await.expect("says its version");
    let answer = client.show(key).await.expect("says why");
    assert_eq!(client.hear().await, None, "and closes");
    answer
}

#[test]
fn agent_access_is_offered_outside_the_stores_and_is_off_at_first() {
    for here in [UpdatePlace::Deb, UpdatePlace::Mac, UpdatePlace::None] {
        let (app, _parent) = desk(here);

        let state = app.core.agents_state().unwrap();

        // Windows has no listener yet, whatever the package.
        assert_eq!(state.offered, cfg!(unix), "{here:?}");
        assert!(!state.allowed);
        assert_eq!(state.refused, 0);
        assert!(!state.listening);
        assert_eq!(state.not_listening, None, "nobody asked for agents");
        assert_eq!(state.helper, None, "no helper is beside a test");
    }
}

#[test]
fn the_switch_is_refused_where_the_package_does_not_offer_agent_access() {
    for store in [UpdatePlace::SnapStore, UpdatePlace::MicrosoftStore] {
        let (app, _parent) = desk(store);

        let refused = app.core.allow_agents(true).unwrap_err();

        assert_eq!(refused.code, "agents_not_offered");
        assert_eq!(
            refused.message,
            "This package of Sortwren does not offer agent access yet."
        );
        assert!(!app.core.store.agents_allowed().unwrap(), "nothing is kept");
        let state = app.core.agents_state().unwrap();
        assert_eq!(
            serde_json::to_value(&state).unwrap(),
            json!({
                "offered": false,
                "allowed": false,
                "helper": null,
                "refused": 0,
                "listening": false,
                "notListening": null,
                "news": { "agents": 0, "name": null, "read": 0, "changed": 0 },
                "waitForReview": false,
            })
        );
        // Off is where it is, and saying so again is no error.
        app.core.allow_agents(false).unwrap();
    }
    // Nobody said where agents would connect: nothing can listen.
    let nowhere = app();
    assert!(nowhere.core.allow_agents(true).is_err());
    assert!(!nowhere.core.agents_state().unwrap().offered);
}

#[test]
fn the_helper_is_named_by_its_full_path_when_it_is_beside_the_app() {
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("sortwren");
    assert_eq!(helper_beside(&program), None, "there is none yet");
    let name = if cfg!(windows) {
        "sortwren-mcp.exe"
    } else {
        "sortwren-mcp"
    };
    let helper = folder.path().join(name);
    std::fs::write(&helper, b"").unwrap();

    assert_eq!(helper_beside(&program).as_deref(), helper.to_str());
    assert_eq!(helper_beside(std::path::Path::new("")), None);
}

/// C21 for the commands: the key is in the answer that makes it, and in no
/// other.
#[test]
fn a_new_agent_has_no_access_and_its_key_is_in_that_one_answer() {
    let app = app();

    let added = app.core.add_agent("Claude Code").unwrap();

    let key = added.key.0.clone();
    assert!(added.key.well_formed());
    let answer = serde_json::to_value(&added).unwrap();
    assert_eq!(answer["key"], json!(key), "the window can show it once");
    assert!(added.agent.access.is_empty());
    let found = app.core.store.agent_for_key(&key).unwrap();
    assert_eq!(found.map(|agent| agent.id), Some(added.agent.id));

    let agents = serde_json::to_value(app.core.agents().unwrap()).unwrap();
    let id = added.agent.id;
    assert_eq!(
        agents,
        json!([{
            "id": id,
            "name": "Claude Code",
            "paused": false,
            "createdAt": added.agent.created_at,
            "lastUsedAt": null,
            "access": [],
            "inUse": false,
            "changesStopped": null,
            "workStopped": false,
        }])
    );
    let state = serde_json::to_string(&app.core.agents_state().unwrap()).unwrap();
    let digits = key.trim_start_matches("sortwren_agent_");
    for said in [agents.to_string(), state, format!("{added:?}")] {
        assert!(!said.contains(digits), "{said}");
    }
    let twice = app.core.add_agent("claude  code").unwrap_err();
    assert_eq!(twice.code, "agent_name");
}

/// C5 for the commands.
#[test]
fn the_first_level_in_an_account_needs_the_users_consent() {
    let app = app();
    let id = app.core.add_agent("Claude Code").unwrap().agent.id;
    let level = |app: &App| app.core.store.agent_level(id, "a").unwrap();

    let unasked = app.core.set_agent_level(id, "a", AgentLevel::Read, false);

    assert_eq!(unasked.unwrap_err().code, "agent_consent");
    assert_eq!(level(&app), AgentLevel::None);
    app.core
        .set_agent_level(id, "a", AgentLevel::Read, true)
        .unwrap();
    assert_eq!(level(&app), AgentLevel::Read);
    // From then on a level is changed without asking again.
    for next in [AgentLevel::Draft, AgentLevel::None, AgentLevel::Organise] {
        app.core.set_agent_level(id, "a", next, false).unwrap();
        assert_eq!(level(&app), next);
    }
    let access = listed(&app, id).agent.access;
    assert_eq!(
        serde_json::to_value(access).unwrap(),
        json!([{ "accountId": "a", "level": "organise" }])
    );
    let nowhere = app.core.set_agent_level(id, "z", AgentLevel::Read, true);
    assert_eq!(nowhere.unwrap_err().code, "not_found");
}

#[tokio::test]
async fn an_agent_is_in_use_while_a_connection_with_its_key_is_open() {
    let (app, id, key) = with_agent("Claude Code");
    let (other, _) = add(&app, "Codex");
    assert!(!listed(&app, id).in_use);

    let first = Client::known(&app, &key, Era::Now).await;
    let second = Client::known(&app, &key, Era::Before).await;

    assert!(listed(&app, id).in_use);
    assert!(!listed(&app, other).in_use, "each agent for itself");
    assert_eq!(told(&app, in_use_changed), 1, "told once, with the first");
    drop(first);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(listed(&app, id).in_use, "one is still open");
    drop(second);
    until(&app, |app| !listed(app, id).in_use).await;
    assert_eq!(told(&app, in_use_changed), 2, "and once after the last");
}

#[tokio::test]
async fn the_first_contact_of_an_agent_is_told_until_it_was_used() {
    let (app, id, key) = with_agent("Claude Code");
    let contacts = |app: &App| {
        let events = lock(&app.events);
        let contacts = events.iter().filter_map(|event| match event {
            Event::AgentContact(agent) => Some(*agent),
            _ => None,
        });
        contacts.collect::<Vec<AgentId>>()
    };
    // A key that no agent has reaches nothing.
    let wrong = "sortwren_agent_".to_owned() + &"0".repeat(64);
    turned_away(&app, &wrong).await;
    assert!(contacts(&app).is_empty());

    let mut client = Client::known(&app, &key, Era::Now).await;

    assert_eq!(contacts(&app), [id]);
    assert_eq!(listed(&app, id).agent.last_used_at, None, "no call yet");
    client.call("accounts", json!({})).await;
    assert!(listed(&app, id).agent.last_used_at.is_some());
    drop(client);
    let _again = Client::known(&app, &key, Era::Now).await;
    assert_eq!(contacts(&app), [id], "an agent that was used is known");
}

/// C2. Pausing ends the agent's connections within a second and refuses its
/// next call, and its levels stay for when it is allowed again.
#[tokio::test]
async fn pausing_an_agent_ends_its_connections_and_keeps_its_levels() {
    let (app, id, key) = with_agent("Claude Code");
    let (_, other_key) = add(&app, "Codex");
    let mut client = Client::known(&app, &key, Era::Now).await;
    let mut other = Client::known(&app, &other_key, Era::Now).await;

    app.core.pause_agent(id, true).unwrap();

    assert!(ends(&mut client).await, "within a second");
    let answer = turned_away(&app, &key).await;
    assert_eq!(answer, json!({ "refused": NO_ACCESS }));
    until(&app, |app| !listed(app, id).in_use).await;
    let paused = listed(&app, id);
    assert!(paused.agent.paused);
    assert_eq!(paused.agent.access.len(), 1, "its levels stay");
    assert_eq!(paused.agent.access[0].level, AgentLevel::Read);
    // Another agent goes on.
    let accounts = other.call("accounts", json!({})).await;
    assert_eq!(accounts["isError"], json!(false), "{accounts}");

    app.core.pause_agent(id, false).unwrap();

    let mut back = Client::known(&app, &key, Era::Now).await;
    let accounts = back.call("accounts", json!({})).await;
    assert_eq!(accounts["isError"], json!(false), "{accounts}");
}

/// A call that waits for its turn while the agent is paused is refused too.
#[tokio::test]
async fn a_paused_agents_waiting_call_is_not_answered() {
    let (app, id, key) = with_agent("Claude Code");
    let mut client = Client::known(&app, &key, Era::Now).await;
    let turn = app.core.gate.turn(id).await.unwrap();
    let params = json!({ "name": "accounts", "arguments": {} });
    let call = client.send("tools/call", params).await;
    until(&app, |app| app.core.gate.waiting(id) == 1).await;

    app.core.pause_agent(id, true).unwrap();
    drop(turn);

    // The connection ends, or the call is answered with a refusal first.
    let last = tokio::time::timeout(Duration::from_secs(1), client.hear()).await;
    if let Ok(Some(answer)) = last {
        assert_eq!(answer["id"], json!(call));
        let said = answer["result"].get("content").map(|_| &answer["result"]);
        assert!(
            said.is_none_or(|said| refusal(said) == NO_ACCESS),
            "{answer}"
        );
    }
}

#[tokio::test]
async fn a_new_key_ends_the_old_key_and_its_connections_at_once() {
    let (app, id, key) = with_agent("Claude Code");
    let mut client = Client::known(&app, &key, Era::Now).await;

    let new = app.core.renew_agent_key(id).unwrap();

    assert!(new.well_formed());
    assert_ne!(new.0, key);
    assert!(ends(&mut client).await, "within a second");
    assert_eq!(
        turned_away(&app, &key).await,
        json!({ "refused": NO_ACCESS })
    );
    let mut with_new = Client::known(&app, &new.0, Era::Now).await;
    let accounts = with_new.call("accounts", json!({})).await;
    assert_eq!(accounts["isError"], json!(false), "its access stays");
    let digits = new.0.trim_start_matches("sortwren_agent_");
    let agents = serde_json::to_string(&app.core.agents().unwrap()).unwrap();
    assert!(!agents.contains(digits), "the key is not given out again");
    assert_eq!(
        app.core.renew_agent_key(id + 100).unwrap_err().code,
        "not_found"
    );
}

#[tokio::test]
async fn removing_an_agent_ends_its_key_its_connections_and_its_access() {
    let (app, id, key) = with_agent("Claude Code");
    let mut client = Client::known(&app, &key, Era::Now).await;

    app.core.remove_agent(id).unwrap();

    assert!(ends(&mut client).await, "within a second");
    assert_eq!(
        turned_away(&app, &key).await,
        json!({ "refused": NO_ACCESS })
    );
    assert!(app.core.agents().unwrap().is_empty());
    assert_eq!(app.core.remove_agent(id).unwrap_err().code, "not_found");
    assert_eq!(
        app.core.pause_agent(id, true).unwrap_err().code,
        "not_found"
    );
}

/// C15: 480 conversations changed and a call for 21 more. The agent is
/// refused, so the settings show it, though one conversation more would
/// still pass: they ask for the largest change a call can make. The time
/// they name is the one from which a change of any size is accepted.
#[test]
fn an_agent_refused_short_of_the_limit_of_10_minutes_is_listed_as_held_back() {
    let (app, id, _) = with_agent("Claude Code");
    let store = &app.core.store;
    let start = now();
    let ten_minutes = 10 * 60 * 1000;
    for call in 0..9 {
        let counted = store.count_agent_work(id, AgentTool::Change, 50, start + call);
        assert_eq!(counted.unwrap(), None);
    }
    assert_eq!(
        listed(&app, id).changes_stopped,
        None,
        "at 450 a call of 50 still passes"
    );
    let counted = store.count_agent_work(id, AgentTool::Change, 30, start + 9);
    assert_eq!(counted.unwrap(), None);

    // What the agent meets: 21 more are refused whole, one more is not.
    let asks = |amount| {
        store
            .agent_stop(id, AgentTool::Change, amount, now())
            .unwrap()
    };
    assert!(matches!(asks(21), Some(AgentStop::Until { .. })));
    assert_eq!(asks(1), None);

    let Some(AgentStop::Until { at }) = listed(&app, id).changes_stopped else {
        panic!("the settings show no stop at 480");
    };
    assert_eq!(
        at,
        start + ten_minutes,
        "when the first 50 are 10 minutes old"
    );
    let then = |amount, at| store.agent_stop(id, AgentTool::Change, amount, at).unwrap();
    assert_eq!(then(50, at), None, "from then on every call passes");
    assert!(then(50, at - 1).is_some());
    assert!(!listed(&app, id).work_stopped, "it can still read");
}

/// C15: 1,980 conversations changed since the user's last look, and a call
/// for 30 more. The agent is told to wait for the user, so the settings say
/// that the user is waited for.
#[test]
fn an_agent_refused_short_of_the_limit_before_a_review_is_listed_as_waiting() {
    let (app, id, _) = with_agent("Claude Code");
    let store = &app.core.store;
    let minute = 60 * 1000;
    let long_ago = now() - 10 * 60 * minute;
    let change = |amount, call: i64| {
        // Far enough apart that 10 minutes never hold more than one.
        let at = long_ago + call * 11 * minute;
        let counted = store.count_agent_work(id, AgentTool::Change, amount, at);
        assert_eq!(counted.unwrap(), None);
    };
    for call in 0..39 {
        change(50, call);
    }
    assert_eq!(listed(&app, id).changes_stopped, None, "at 1,950");
    change(30, 39);

    let asks = |amount| {
        store
            .agent_stop(id, AgentTool::Change, amount, now())
            .unwrap()
    };
    assert_eq!(asks(30), Some(AgentStop::Review), "what the agent meets");
    assert_eq!(asks(20), None);
    let status = listed(&app, id);
    assert_eq!(status.changes_stopped, Some(AgentStop::Review));
    assert!(!status.work_stopped, "it can still read");

    app.core.agent_log(None).unwrap();
    assert_eq!(listed(&app, id).changes_stopped, None);
}

/// C15: the settings name the time of the next change.
#[test]
fn an_agent_that_a_limit_holds_back_is_listed_with_the_time_of_its_next_change() {
    let (app, id, _) = with_agent("Claude Code");
    let store = &app.core.store;
    let start = now();
    for call in 0..10 {
        let counted = store.count_agent_work(id, AgentTool::Change, 50, start + call);
        assert_eq!(counted.unwrap(), None);
    }

    let stopped = listed(&app, id).changes_stopped;

    let ten_minutes = 10 * 60 * 1000;
    assert_eq!(
        stopped,
        Some(AgentStop::Until {
            at: start + ten_minutes
        })
    );
    let said = serde_json::to_value(listed(&app, id)).unwrap();
    assert_eq!(
        said["changesStopped"],
        json!({ "type": "until", "at": start + ten_minutes })
    );
}
