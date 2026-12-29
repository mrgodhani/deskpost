//! The first step every call passes, and whose turn it is.

use std::time::Duration;

use serde_json::{Value, json};
use sortwren_core::model::{AgentId, AgentKey, AgentLevel};

use super::super::App;
use super::{Client, ERAS, Era, content, desk, refusal};
use crate::agents::gate::{Refused, WAITING, Way};
use crate::state::{Event, lock, now};

const NOT_OPEN: &str = "Sortwren is not open, or agent access is off in Settings, Agents. Open Sortwren, check the setting, then ask again.";
const NO_ACCESS: &str =
    "This agent has no access. The person can check Settings, Agents in Sortwren.";
const NO_CONVERSATION: &str = "No conversation with this id is available to this agent.";

/// Waits until this many calls of the agent wait for their turn.
async fn waiting(app: &App, agent: AgentId, calls: usize) {
    for _ in 0..2000 {
        if app.core.gate.waiting(agent) == calls {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("{} wait, not {calls}", app.core.gate.waiting(agent));
}

#[tokio::test]
async fn a_call_is_refused_once_the_mail_is_closed() {
    let (app, _, key) = desk();
    let mut client = Client::known(&app, &key, Era::Now).await;

    app.core.store.close().unwrap();

    let result = client.call("accounts", json!({})).await;
    assert_eq!(refusal(&result), NOT_OPEN);
    drop(app);
    let result = client.call("accounts", json!({})).await;
    assert_eq!(refusal(&result), NOT_OPEN, "nor without the app");
}

#[test]
fn every_refusal_has_its_words_and_none_names_mail() {
    assert_eq!(Refused::NotOpen.text(), NOT_OPEN);
    assert_eq!(Refused::NoKey.text(), NO_ACCESS);
    assert_eq!(
        Refused::NoAccess.text(),
        NO_ACCESS,
        "the same, so a key is not confirmed"
    );
    assert_eq!(
        Refused::Damaged.text(),
        "Sortwren has a problem with its mail file. Open Sortwren."
    );
    assert_eq!(Refused::Id.text(), NO_CONVERSATION);
}

#[tokio::test]
async fn a_call_is_refused_once_agent_access_is_off() {
    for era in ERAS {
        let (app, _, key) = desk();
        let mut client = Client::known(&app, &key, era).await;
        client.call("accounts", json!({})).await;

        app.core.store.allow_agents(false).unwrap();

        for tool in ["accounts", "categories", "search"] {
            let result = client.call(tool, json!({})).await;
            assert_eq!(refusal(&result), NOT_OPEN);
        }
        assert_eq!(app.core.gate.refused_without_key(), 0);
    }
}

/// The stored switch stays on while an update is installed, so it is the
/// listener's end that refuses: a call that a connection still got in is
/// not answered, leaves no trace of a use and tells the window nothing.
#[tokio::test]
async fn a_call_is_refused_once_the_listener_of_its_connection_has_stopped() {
    for era in ERAS {
        let (app, _, key) = desk();
        let way = Way::default();
        let mut client = Client::connect_by(&app, way.clone()).await;
        client.era = era;
        client.hear().await.unwrap();
        assert_eq!(client.show(&key).await, Some(json!({ "welcome": true })));
        if era == Era::Before {
            client.ask("initialize", super::hello()).await;
            let done = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
            client.say(&done).await;
        }
        client.call("accounts", json!({})).await;
        let used = app.core.store.agents().unwrap()[0].last_used_at;
        assert!(used.is_some());
        lock(&app.events).clear();

        way.shut();

        assert!(app.core.store.agents_allowed().unwrap(), "the switch is on");
        for tool in ["accounts", "categories", "search"] {
            let result = client.call(tool, json!({})).await;
            assert_eq!(refusal(&result), NOT_OPEN);
        }
        assert_eq!(app.core.store.agents().unwrap()[0].last_used_at, used);
        assert!(app.core.store.agent_log(None, 10).unwrap().is_empty());
        let activity = |event: &&Event| matches!(event, Event::AgentActivity);
        assert_eq!(lock(&app.events).iter().filter(activity).count(), 0);
        // Nor is another connection let in that way.
        let mut late = Client::connect_by(&app, way).await;
        late.hear().await.unwrap();
        assert_eq!(late.show(&key).await, Some(json!({ "refused": NOT_OPEN })));
        assert_eq!(app.core.gate.refused_without_key(), 0);
    }
}

/// What has no shape of a key is counted first, as ever.
#[test]
fn a_listener_that_has_stopped_refuses_after_the_shape_of_the_key() {
    let (app, _, key) = desk();
    let way = Way::default();
    way.shut();

    let no_key = app.core.admits(&AgentKey("x".into()), &way, &[]).err();
    let known = app.core.admits(&AgentKey(key), &way, &[]).err();

    assert_eq!(no_key, Some(Refused::NoKey));
    assert_eq!(known, Some(Refused::NotOpen));
    assert_eq!(app.core.gate.refused_without_key(), 1);
}

#[tokio::test]
async fn a_paused_agent_is_refused_at_its_next_call_and_keeps_its_levels() {
    let (app, id, key) = desk();
    let store = &app.core.store;
    let mut client = Client::known(&app, &key, Era::Now).await;
    client.call("accounts", json!({})).await;

    store.pause_agent(id, true).unwrap();
    let result = client.call("accounts", json!({})).await;
    assert_eq!(refusal(&result), NO_ACCESS);
    assert_eq!(store.agent_level(id, "a").unwrap(), AgentLevel::Read);

    store.pause_agent(id, false).unwrap();
    let result = client.call("accounts", json!({})).await;
    assert_eq!(content(&result)["accounts"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_key_that_was_replaced_or_removed_is_refused_at_the_next_call() {
    let (app, id, key) = desk();
    let store = &app.core.store;
    let mut client = Client::known(&app, &key, Era::Before).await;

    let new = store.renew_agent_key(id).unwrap();
    let result = client.call("accounts", json!({})).await;
    assert_eq!(refusal(&result), NO_ACCESS);
    assert_eq!(app.core.gate.refused_without_key(), 1);

    let mut again = Client::known(&app, &new.0, Era::Before).await;
    store.remove_agent(id).unwrap();
    let result = again.call("categories", json!({})).await;
    assert_eq!(refusal(&result), NO_ACCESS);
    assert_eq!(app.core.gate.refused_without_key(), 2);
}

#[tokio::test]
async fn a_level_that_was_lowered_holds_for_the_next_call() {
    let (app, id, key) = desk();
    let mut client = Client::known(&app, &key, Era::Now).await;
    let result = client.call("accounts", json!({})).await;
    assert_eq!(content(&result)["accounts"][0]["level"], json!("read"));

    app.core
        .store
        .set_agent_level(id, "a", AgentLevel::None, false, now())
        .unwrap();

    let result = client.call("accounts", json!({})).await;
    assert_eq!(content(&result), &json!({ "accounts": [] }));
}

/// An id is refused in the first step unless it carries the mark of this
/// mailbox, whatever it names.
#[tokio::test]
async fn an_id_of_another_mailbox_or_of_none_is_refused_before_anything_else() {
    let (app, _, key) = desk();
    let mark = app.core.store.mailbox_mark().unwrap();
    let other = "0".repeat(32);
    assert_ne!(mark, other);
    let mut client = Client::known(&app, &key, Era::Now).await;
    let ours = format!("acc_{mark}_a");

    let stale: [(&str, Value); 9] = [
        (
            "search",
            json!({ "query": "x", "account": format!("acc_{other}_a") }),
        ),
        ("search", json!({ "query": "x", "category": "clients" })),
        ("read", json!({ "conversation": "17" })),
        ("read", json!({ "conversation": format!("con_{mark}") })),
        ("read", json!({ "conversation": 17 })),
        (
            "change",
            json!({ "conversations": [ours, format!("con_{other}_1")] }),
        ),
        ("change", json!({ "conversations": [ours, 3] })),
        ("undo", json!({ "change": "" })),
        (
            "write_draft",
            json!({ "account": ours, "conversation": format!("con_{other}_1") }),
        ),
    ];
    for (tool, arguments) in stale {
        let result = client.call(tool, arguments.clone()).await;
        assert_eq!(refusal(&result), NO_CONVERSATION, "{tool} {arguments}");
    }

    // With the mark it gets past the first step.
    let arguments = json!({ "account": ours, "conversation": format!("con_{mark}_1") });
    let result = client.call("write_draft", arguments).await;
    assert_eq!(
        refusal(&result),
        "`kind` has to be one of new, reply and reply_to_all. An agent writes no forward."
    );
}

#[tokio::test]
async fn an_id_from_before_everything_was_erased_is_refused() {
    let (app, _, key) = desk();
    let store = &app.core.store;
    let mut client = Client::known(&app, &key, Era::Now).await;
    let result = client.call("accounts", json!({})).await;
    let before = content(&result)["accounts"][0]["id"].clone();

    store.erase_all(&[]).unwrap();
    // The person sets it all up again, with the same names.
    store.insert_account(&super::super::account("a")).unwrap();
    store.allow_agents(true).unwrap();
    let again = store.add_agent("Claude Code", now()).unwrap();
    store
        .set_agent_level(again.agent.id, "a", AgentLevel::Read, true, now())
        .unwrap();

    // The old key is no agent's, and the old id no account's.
    let result = client.call("accounts", json!({})).await;
    assert_eq!(refusal(&result), NO_ACCESS);
    let mut client = Client::known(&app, &again.key.0, Era::Now).await;
    let arguments = json!({ "query": "x", "account": before });
    let result = client.call("search", arguments).await;
    assert_eq!(refusal(&result), NO_CONVERSATION);
}

#[tokio::test]
async fn the_first_step_reads_and_changes_nothing_but_the_count() {
    let (app, id, key) = desk();
    let (core, way) = (&app.core, Way::default());
    let mark = core.store.mailbox_mark().unwrap();

    let admitted = core.admits(&AgentKey(key.clone()), &way, &[]).unwrap();
    assert_eq!(
        (admitted.agent, admitted.mark.as_str()),
        (id, mark.as_str())
    );
    let stale = [format!("acc_{mark}_a"), "acc_x_a".to_owned()];
    assert_eq!(
        core.admits(&AgentKey(key), &way, &stale).unwrap_err(),
        Refused::Id
    );
    let unknown = AgentKey("sortwren_agent_".to_owned() + &"ab".repeat(32));
    assert_eq!(
        core.admits(&unknown, &way, &stale).unwrap_err(),
        Refused::NoKey
    );

    assert_eq!(core.gate.refused_without_key(), 1);
    assert_eq!(core.store.agents().unwrap()[0].last_used_at, None);
    assert!(core.store.agent_log(None, 10).unwrap().is_empty());
}

#[tokio::test]
async fn a_second_call_waits_for_the_first_also_on_another_connection() {
    let (app, id, key) = desk();
    let mut one = Client::known(&app, &key, Era::Now).await;
    let mut other = Client::known(&app, &key, Era::Before).await;
    // As if a first call was being answered.
    let first = app.core.gate.turn(id).await.unwrap();

    let params = json!({ "name": "accounts", "arguments": {} });
    let second = one.send("tools/call", params.clone()).await;
    let third = other.send("tools/call", params).await;
    waiting(&app, id, 2).await;
    // Neither was answered. What needs no turn is.
    let listed = one.ask("tools/list", json!({})).await;
    assert!(listed["result"]["tools"].is_array());
    assert_eq!(one.heard.len(), 3, "{:?}", one.heard);
    assert_eq!(other.heard.len(), 3, "{:?}", other.heard);

    drop(first);

    let second = one.answer(second).await;
    assert_eq!(content(&second["result"])["accounts"][0]["level"], "read");
    let third = other.answer(third).await;
    assert_eq!(content(&third["result"])["accounts"][0]["level"], "read");
}

#[tokio::test]
async fn eight_calls_wait_and_a_ninth_is_refused() {
    let (app, id, key) = desk();
    assert_eq!(WAITING, 8);
    let mut client = Client::known(&app, &key, Era::Now).await;
    let first = app.core.gate.turn(id).await.unwrap();
    let params = json!({ "name": "accounts", "arguments": {} });

    let mut waiting = Vec::new();
    for _ in 0..WAITING {
        waiting.push(client.send("tools/call", params.clone()).await);
    }
    self::waiting(&app, id, WAITING).await;
    let ninth = client.ask("tools/call", params.clone()).await;

    assert_eq!(
        refusal(&ninth["result"]),
        "Sortwren is still answering earlier calls of this agent. Wait for their answers, then ask again."
    );
    assert_eq!(client.heard.len(), 3, "the eight still wait");
    // Another agent does not wait for this one.
    let other = app.core.store.add_agent("Codex", now()).unwrap();
    let mut theirs = Client::known(&app, &other.key.0, Era::Now).await;
    let result = theirs.call("accounts", json!({})).await;
    assert_eq!(content(&result), &json!({ "accounts": [] }));

    drop(first);
    for id in waiting {
        let answer = client.answer(id).await;
        assert_eq!(content(&answer["result"])["accounts"][0]["level"], "read");
    }
    // And there is room again.
    let result = client.call("accounts", json!({})).await;
    assert_eq!(content(&result)["accounts"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_call_that_waited_is_refused_if_the_agent_was_paused_meanwhile() {
    let (app, id, key) = desk();
    let mut client = Client::known(&app, &key, Era::Now).await;
    let first = app.core.gate.turn(id).await.unwrap();
    let params = json!({ "name": "accounts", "arguments": {} });
    let waiting = client.send("tools/call", params.clone()).await;
    let lowered = client.send("tools/call", params).await;
    self::waiting(&app, id, 2).await;

    app.core.store.pause_agent(id, true).unwrap();
    drop(first);

    for id in [waiting, lowered] {
        let answer = client.answer(id).await;
        assert_eq!(refusal(&answer["result"]), NO_ACCESS);
    }
    assert_eq!(app.core.gate.refused_without_key(), 0);
}

#[tokio::test]
async fn a_call_that_waited_sees_a_level_that_was_lowered_meanwhile() {
    let (app, id, key) = desk();
    let mut client = Client::known(&app, &key, Era::Now).await;
    let first = app.core.gate.turn(id).await.unwrap();
    let params = json!({ "name": "accounts", "arguments": {} });
    let waiting = client.send("tools/call", params).await;
    self::waiting(&app, id, 1).await;

    app.core
        .store
        .set_agent_level(id, "a", AgentLevel::None, false, now())
        .unwrap();
    drop(first);

    let answer = client.answer(waiting).await;
    assert_eq!(content(&answer["result"]), &json!({ "accounts": [] }));
}

/// A connection that closes while its calls wait gives their places back,
/// a few seconds later.
#[tokio::test]
async fn a_connection_that_closes_leaves_no_call_waiting() {
    let (app, id, key) = desk();
    let first = app.core.gate.turn(id).await.unwrap();
    let params = json!({ "name": "accounts", "arguments": {} });
    let mut gone = Client::known(&app, &key, Era::Now).await;
    for _ in 0..WAITING {
        gone.send("tools/call", params.clone()).await;
    }
    waiting(&app, id, WAITING).await;

    drop(gone);
    // The library waits five seconds for answers to what was asked, and then
    // takes the calls back. The clock is turned forward past that.
    tokio::time::sleep(Duration::from_millis(100)).await;
    tokio::time::pause();
    tokio::time::sleep(Duration::from_secs(6)).await;
    tokio::time::resume();
    waiting(&app, id, 0).await;

    let mut client = Client::known(&app, &key, Era::Now).await;
    let waits = client.send("tools/call", params).await;
    waiting(&app, id, 1).await;
    assert_eq!(client.heard.len(), 2, "it waits, and was not refused");
    drop(first);
    let answer = client.answer(waits).await;
    assert_eq!(content(&answer["result"])["accounts"][0]["level"], "read");
}

/// C3. A text that is not shaped like a key is refused and counted without
/// a look at the mail file, which is closed here: a key of the right shape
/// meets the closed file.
#[tokio::test]
async fn a_text_that_is_no_key_causes_no_read_of_the_mail_file() {
    let (app, _, key) = desk();
    let way = Way::default();
    app.core.store.close().unwrap();
    let no_key = [
        String::new(),
        "x".into(),
        "sortwren_agent_".into(),
        key.to_uppercase(),
        format!("{key}0"),
        format!(" {key}"),
        key.replace("sortwren_agent_", "sortwren_agent-"),
    ];

    for (tried, text) in no_key.iter().enumerate() {
        let refused = app.core.admits(&AgentKey(text.clone()), &way, &[]).err();

        assert_eq!(refused, Some(Refused::NoKey), "{text:?}");
        let counted = app.core.gate.refused_without_key();
        assert_eq!(usize::try_from(counted).unwrap(), tried + 1);
    }
    let refused = app.core.admits(&AgentKey(key), &way, &[]).err();
    assert_eq!(refused, Some(Refused::NotOpen));
    assert_eq!(app.core.gate.refused_without_key(), 7, "not this one");
}

/// One connection has as many calls under way as one agent can have: one
/// that is answered and eight that wait. One more is refused before the mail
/// file is looked at, which is closed here.
#[tokio::test]
async fn a_connection_with_nine_calls_under_way_is_refused_a_tenth_unread() {
    let (app, id, key) = desk();
    let mut client = Client::known(&app, &key, Era::Now).await;
    let (began, begun) = std::sync::mpsc::channel();
    let (go_on, may_go_on) = std::sync::mpsc::channel::<()>();
    let held = move || {
        began.send(()).unwrap();
        let _ = may_go_on.recv();
    };
    *crate::state::lock(&app.core.gate.between_writes) = Some(Box::new(held));
    let search = json!({ "name": "search", "arguments": { "query": "lantern" } });
    client.send("tools/call", search).await;
    let long = Duration::from_secs(20);
    tokio::task::spawn_blocking(move || begun.recv_timeout(long).expect("the search began"))
        .await
        .unwrap();
    let params = json!({ "name": "accounts", "arguments": {} });
    for _ in 0..WAITING {
        client.send("tools/call", params.clone()).await;
    }
    waiting(&app, id, WAITING).await;
    app.core.store.close().unwrap();

    let tenth = client.ask("tools/call", params).await;

    assert_eq!(refusal(&tenth["result"]), Refused::Busy.text());
    go_on.send(()).unwrap();
}
