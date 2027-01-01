//! What a connection is told: the three first lines, and then the protocol
//! that agents speak, in both of its ways. A scripted client plays the
//! helper over a stream in memory.

use std::time::Duration;

use deskpost_core::model::AgentLevel;
use serde_json::{Value, json};

use super::{CALLS_ITSELF, Client, ERAS, Era, content, desk, hello, refusal};
use crate::agents::gate::{Refused, Way};
use crate::agents::protocol::{KEY_WAIT, LONGEST_LINE, VERSION, greet};
use crate::agents::tools::MAIL_IS_DATA;
use crate::state::{lock, now};

const NAMES: [&str; 8] = [
    "accounts",
    "categories",
    "search",
    "read",
    "change",
    "undo",
    "write_draft",
    "change_draft",
];

/// A key of the right shape that no agent has.
fn made_up() -> String {
    format!("deskpost_agent_{}", "0123456789abcdef".repeat(4))
}

#[tokio::test]
async fn a_connection_hears_the_version_before_it_says_its_key() {
    let (app, _, key) = desk();
    let mut client = Client::connect(&app).await;

    assert_eq!(client.hear().await, Some(json!({ "deskpost": VERSION })));
    assert_eq!(VERSION, env!("CARGO_PKG_VERSION"));

    assert_eq!(client.show(&key).await, Some(json!({ "welcome": true })));
    assert_eq!(app.core.gate.refused_without_key(), 0);
}

#[tokio::test]
async fn a_key_that_no_agent_has_is_refused_in_words_and_counted() {
    let (app, id, replaced) = desk();
    let store = &app.core.store;
    store.renew_agent_key(id).unwrap();
    let removed = store.add_agent("Codex", now()).unwrap();
    store.remove_agent(removed.agent.id).unwrap();
    let no_access = "This agent has no access. The person can check Settings, Agents in Deskpost.";

    let keys = [
        made_up(),
        "deskpost_agent_".into(),
        String::new(),
        replaced,
        removed.key.0,
    ];
    for (tried, key) in keys.iter().enumerate() {
        let mut client = Client::connect(&app).await;
        client.hear().await.unwrap();

        assert_eq!(
            client.show(key).await,
            Some(json!({ "refused": no_access }))
        );
        assert_eq!(client.hear().await, None, "and it is closed");
        let counted = app.core.gate.refused_without_key();
        assert_eq!(usize::try_from(counted).unwrap(), tried + 1);
    }
}

#[tokio::test]
async fn a_paused_agent_is_refused_at_the_door_and_is_not_counted() {
    let (app, id, key) = desk();
    app.core.store.pause_agent(id, true).unwrap();
    let mut client = Client::connect(&app).await;
    client.hear().await.unwrap();

    let refused = client.show(&key).await.unwrap();

    assert_eq!(refused["refused"], json!(Refused::NoAccess.text()));
    assert_eq!(client.hear().await, None);
    assert_eq!(app.core.gate.refused_without_key(), 0, "its key is valid");
}

#[tokio::test]
async fn a_connection_that_says_something_else_is_closed_without_a_word() {
    let (app, _, key) = desk();
    let long = format!(r#"{{"key":"{key}","more":"{}"}}"#, "x".repeat(300));
    let lines = [
        "",
        "hello",
        "{}",
        r#"{"key":7}"#,
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
        long.as_str(),
    ];
    for line in lines {
        let mut client = Client::connect(&app).await;
        client.hear().await.unwrap();

        client.say_text(line).await;

        assert_eq!(client.hear().await, None, "after {line:?}");
    }
    assert_eq!(app.core.gate.refused_without_key(), 0, "no key was shown");
}

#[tokio::test(start_paused = true)]
async fn a_connection_that_says_nothing_is_closed_after_a_few_seconds() {
    let (app, ..) = desk();
    let mut client = Client::connect(&app).await;
    client.hear().await.unwrap();
    let started = tokio::time::Instant::now();

    assert_eq!(client.hear().await, None);

    assert_eq!(started.elapsed(), KEY_WAIT);
}

#[tokio::test]
async fn a_client_of_today_discovers_the_server_without_a_handshake() {
    let (app, _, key) = desk();
    let mut client = Client::known(&app, &key, Era::Now).await;

    let found = client.ask("server/discover", json!({})).await;

    let found = &found["result"];
    let versions = found["supportedVersions"].as_array().unwrap();
    assert!(versions.contains(&json!("2026-07-28")), "{found}");
    assert!(versions.contains(&json!("2025-11-25")), "{found}");
    assert!(found["capabilities"]["tools"].is_object(), "{found}");
    assert_eq!(found["capabilities"].as_object().unwrap().len(), 1);
    let instructions = found["instructions"].as_str().unwrap();
    assert!(instructions.starts_with(MAIL_IS_DATA), "{instructions}");
}

#[tokio::test]
async fn a_client_of_before_is_answered_its_handshake() {
    let (app, _, key) = desk();
    let mut client = Client::connect(&app).await;
    client.era = Era::Before;
    client.hear().await.unwrap();
    client.show(&key).await.unwrap();

    let started = client.ask("initialize", hello()).await;

    let started = &started["result"];
    assert_eq!(started["protocolVersion"], json!("2025-11-25"));
    assert!(started["capabilities"]["tools"].is_object(), "{started}");
    assert_eq!(started["capabilities"].as_object().unwrap().len(), 1);
    assert_eq!(started["serverInfo"]["name"], json!("deskpost"));
    assert_eq!(started["serverInfo"]["version"], json!(VERSION));
    let instructions = started["instructions"].as_str().unwrap();
    assert!(instructions.starts_with(MAIL_IS_DATA), "{instructions}");
}

#[tokio::test]
async fn the_eight_tools_are_listed_with_every_hint_and_the_fixed_sentence() {
    for era in ERAS {
        let (app, _, key) = desk();
        let mut client = Client::known(&app, &key, era).await;

        let listed = client.ask("tools/list", json!({})).await;

        let tools = listed["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, NAMES, "{era:?}");
        for tool in tools {
            let hints = tool["annotations"].as_object().unwrap();
            for hint in [
                "readOnlyHint",
                "destructiveHint",
                "idempotentHint",
                "openWorldHint",
            ] {
                assert!(hints[hint].is_boolean(), "{hint} of {tool}");
            }
            assert_eq!(hints.len(), 4, "{tool}");
            let description = tool["description"].as_str().unwrap();
            assert!(description.starts_with(MAIL_IS_DATA), "{description}");
            assert!(description.len() > MAIL_IS_DATA.len() + 20, "{description}");
            assert_eq!(tool["inputSchema"]["type"], json!("object"), "{tool}");
        }
        // Only what reads says that it changes nothing.
        let reads: Vec<&str> = tools
            .iter()
            .filter(|tool| tool["annotations"]["readOnlyHint"] == json!(true))
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        assert_eq!(reads, ["accounts", "categories", "search", "read"]);
        assert!(listed["result"].get("nextCursor").is_none(), "one page");
    }
}

#[tokio::test]
async fn accounts_names_the_accounts_the_agent_may_use_and_its_level_in_each() {
    for era in ERAS {
        let (app, id, key) = desk();
        let store = &app.core.store;
        store.insert_account(&super::super::account("b")).unwrap();
        store.insert_account(&super::super::account("c")).unwrap();
        store
            .set_agent_level(id, "b", AgentLevel::Draft, true, now())
            .unwrap();
        let mark = store.mailbox_mark().unwrap();
        let mut client = Client::known(&app, &key, era).await;

        let result = client.call("accounts", json!({})).await;

        let expected = json!({ "accounts": [
            { "id": format!("acc_{mark}_a"), "address": "a@me.example", "level": "read" },
            { "id": format!("acc_{mark}_b"), "address": "b@me.example", "level": "draft" },
        ] });
        assert_eq!(content(&result), &expected, "{era:?}");
        // The same as text, for a client that shows only that.
        let text = result["content"][0]["text"].as_str().unwrap();
        assert_eq!(serde_json::from_str::<Value>(text).unwrap(), expected);
        let used = store.agents().unwrap()[0].last_used_at;
        assert!(used.is_some(), "the call was accepted");
        assert!(store.agent_log(None, 10).unwrap().is_empty(), "not listed");
    }
}

#[tokio::test]
async fn categories_names_the_categories() {
    for era in ERAS {
        let (app, id, key) = desk();
        let store = &app.core.store;
        let mark = store.mailbox_mark().unwrap();
        let all = store.categories().unwrap();
        assert!(!all.is_empty());
        let mut client = Client::known(&app, &key, era).await;

        let result = client.call("categories", json!({})).await;

        let expected: Vec<Value> = all
            .iter()
            .map(|category| json!({ "id": format!("cat_{mark}_{}", category.id), "name": category.name }))
            .collect();
        assert_eq!(content(&result), &json!({ "categories": expected }));
        assert!(store.agent_log(None, 10).unwrap().is_empty(), "not listed");

        // Without an account to read in, they are not its business.
        store
            .set_agent_level(id, "a", AgentLevel::None, false, now())
            .unwrap();
        let result = client.call("categories", json!({})).await;
        assert_eq!(refusal(&result), Refused::NoAccount.text());
        let result = client.call("accounts", json!({})).await;
        assert_eq!(content(&result), &json!({ "accounts": [] }));
    }
}

#[tokio::test]
async fn a_tool_that_does_not_exist_is_an_error_of_the_protocol() {
    for era in ERAS {
        let (app, _, key) = desk();
        let mut client = Client::known(&app, &key, era).await;

        let params = json!({ "name": "send", "arguments": {} });
        let answer = client.ask("tools/call", params).await;

        assert!(answer.get("result").is_none(), "{answer}");
        assert_eq!(answer["error"]["code"], json!(-32602), "{answer}");
        // And the connection goes on.
        let result = client.call("accounts", json!({})).await;
        assert_eq!(content(&result)["accounts"].as_array().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn nothing_but_tools_is_offered() {
    for era in ERAS {
        let (app, _, key) = desk();
        let mut client = Client::known(&app, &key, era).await;

        for method in ["resources/list", "prompts/list"] {
            let answer = client.ask(method, json!({})).await;
            assert_eq!(answer["error"]["code"], json!(-32601), "{answer}");
        }
    }
}

/// Asks for the list of tools in a version of the protocol that is none,
/// and returns the answer.
async fn other_version(client: &mut Client, version: &str) -> Value {
    client.asked += 1;
    let request = json!({
        "jsonrpc": "2.0",
        "id": client.asked,
        "method": "tools/list",
        "params": { "_meta": {
            "io.modelcontextprotocol/protocolVersion": version,
            "io.modelcontextprotocol/clientCapabilities": {},
            "io.modelcontextprotocol/clientInfo": { "name": CALLS_ITSELF, "version": "9.9.9" },
        } },
    });
    client.say(&request).await;
    client.answer(client.asked).await
}

/// The name a client reports about itself, and the key, are in nothing that
/// Deskpost says or keeps.
#[tokio::test]
async fn the_clients_own_name_and_the_key_are_neither_kept_nor_said() {
    for era in ERAS {
        let (app, _, key) = desk();
        let mut client = Client::known(&app, &key, era).await;

        client.ask("server/discover", json!({})).await;
        client.ask("tools/list", json!({})).await;
        client.call("accounts", json!({})).await;
        client.call("categories", json!({})).await;
        client.call("search", json!({ "query": &key })).await;
        client.call("read", json!({ "conversation": &key })).await;
        let params = json!({ "name": &key, "arguments": { "key": &key } });
        client.ask("tools/call", params).await;
        client.ask(&key, json!({})).await;
        // Two answers the library gives itself, where it would say back
        // what it could not read.
        let params = json!({ "name": "accounts", "arguments": &key });
        let unread = client.ask("tools/call", params).await;
        assert_eq!(unread["error"]["code"], json!(-32602), "{unread}");
        assert!(unread["error"].get("data").is_none(), "{unread}");
        let other = other_version(&mut client, &key).await;
        assert_eq!(other["error"]["code"], json!(-32022), "{other}");
        let supported = other["error"]["data"]["supported"].as_array().unwrap();
        assert!(supported.contains(&json!("2026-07-28")), "{other}");
        assert_eq!(other["error"]["data"].as_object().unwrap().len(), 1);

        let digits = key.strip_prefix("deskpost_agent_").unwrap();
        let said = client.heard.join("\n");
        assert!(client.heard.len() >= 11, "{said}");
        assert!(!said.contains(digits), "{said}");
        assert!(!said.contains(CALLS_ITSELF), "{said}");
        let store = &app.core.store;
        let kept = format!(
            "{:?}{:?}{:?}",
            store.agents().unwrap(),
            store.agent_log(None, 100).unwrap(),
            app.notices(),
        );
        assert!(kept.contains("Claude Code"), "the name the person gave");
        assert!(!kept.contains(digits), "{kept}");
        assert!(!kept.contains(CALLS_ITSELF), "{kept}");
    }
}

/// The helper sends no line of more than 4 MiB, so none is read whole.
#[tokio::test]
async fn a_line_longer_than_the_helper_sends_is_not_read() {
    let (app, _, key) = desk();
    assert_eq!(LONGEST_LINE, 4 << 20);
    let mut client = Client::known(&app, &key, Era::Now).await;

    let long = "x".repeat(LONGEST_LINE);
    let answer = client.ask(
        "tools/call",
        json!({ "name": "search", "arguments": { "query": long } }),
    );
    let answer = answer.await;

    assert!(answer.get("result").is_none(), "an error of the protocol");
    assert_eq!(answer["error"]["code"], json!(-32600), "{answer}");
    assert!(app.core.store.agent_log(None, 10).unwrap().is_empty());
    // And the connection goes on.
    let result = client.call("accounts", json!({})).await;
    assert_eq!(content(&result)["accounts"].as_array().unwrap().len(), 1);
}

/// Where the listener has no room for one more agent, the helper is told
/// in words for the agent.
#[tokio::test]
async fn a_connection_that_finds_no_room_is_told_so_and_closed() {
    let (app, _, key) = desk();
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let core = std::sync::Arc::downgrade(&app.core);
    tokio::spawn(async move {
        if let Some(known) = greet(core, theirs, Way::default()).await {
            known.turn_away().await;
        }
    });
    let mut said = String::new();
    let (read, mut write) = tokio::io::split(ours);
    let mut read = tokio::io::BufReader::new(read);
    tokio::io::AsyncBufReadExt::read_line(&mut read, &mut said)
        .await
        .unwrap();
    let hello = format!("{}\n", json!({ "key": key }));
    tokio::io::AsyncWriteExt::write_all(&mut write, hello.as_bytes())
        .await
        .unwrap();

    said.clear();
    tokio::io::AsyncReadExt::read_to_string(&mut read, &mut said)
        .await
        .unwrap();

    let refused: Value = serde_json::from_str(&said).expect("one line, then closed");
    assert_eq!(
        refused,
        json!({ "refused": "Too many agents are connected to Deskpost. Close one that is not in use, then ask again." })
    );
    assert_eq!(refused["refused"], json!(Refused::Full.text()));
}

/// A call that the client takes back keeps its place among the 9 of its
/// connection until its work has ended. The mail is closed before the last
/// call, so only one that is refused unread can say "still answering".
#[tokio::test]
async fn a_call_that_is_taken_back_keeps_its_place_until_its_work_ends() {
    const BUSY: &str = "Deskpost is still answering earlier calls of this agent. Wait for their answers, then ask again.";
    let not_open = Refused::NotOpen.text();
    let (app, agent, key) = desk();
    let mut client = Client::known(&app, &key, Era::Now).await;
    let (reached, held) = tokio::sync::oneshot::channel();
    let (let_go, go_on) = std::sync::mpsc::channel::<()>();
    let hold = move || {
        let _ = reached.send(());
        let _ = go_on.recv();
    };
    *lock(&app.core.gate.between_writes) = Some(Box::new(hold));
    let search = json!({ "name": "search", "arguments": { "query": "lantern" } });
    let accounts = json!({ "name": "accounts", "arguments": {} });

    let taken_back = client.send("tools/call", search).await;
    held.await.unwrap();
    client
        .say(&json!({
            "jsonrpc": "2.0",
            "method": "notifications/cancelled",
            "params": { "requestId": taken_back },
        }))
        .await;
    // What is said after it is read after it.
    let listed = client.ask("tools/list", json!({})).await;
    assert!(listed["result"].is_object(), "{listed}");
    tokio::time::sleep(Duration::from_millis(50)).await;

    let mut waiting = Vec::new();
    for _ in 0..8 {
        waiting.push(client.send("tools/call", accounts.clone()).await);
    }
    for _ in 0..2000 {
        if app.core.gate.waiting(agent) == 8 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(app.core.gate.waiting(agent), 8);
    app.core.store.close().unwrap();

    let ninth = client.ask("tools/call", accounts.clone()).await;
    assert_eq!(refusal(&ninth["result"]), BUSY, "one too many, and unread");

    // With the work, the place comes back.
    let_go.send(()).unwrap();
    for id in waiting {
        let answer = client.answer(id).await;
        assert_eq!(refusal(&answer["result"]), not_open);
    }
    let after = client.ask("tools/call", accounts).await;
    assert_eq!(refusal(&after["result"]), not_open);
    // The call that was taken back got no answer.
    assert!(!client.answers.contains_key(&taken_back));
    let about = |line: &String| line.contains(&format!("\"id\":{taken_back},"));
    assert!(!client.heard.iter().any(about), "{:?}", client.heard);
}
