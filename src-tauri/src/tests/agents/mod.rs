//! What agents may have of the mail. Nothing here reaches a network.

mod change;
mod drafts;
mod gate;
mod helper;
mod hostile;
mod life;
mod limits;
mod list;
mod listener;
mod marking;
mod never;
mod protocol;
mod read;
mod sample;
mod search;
mod settings;

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{Value, json};
use sortwren_core::model::{AgentId, AgentLevel};
use tokio::io::{
    AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, Lines, ReadHalf, WriteHalf,
};

use super::{App, app};
use crate::agents::gate::Way;
use crate::agents::protocol::greet;
use crate::state::now;

/// For the tests of a restart, which only a Mac has.
#[cfg(target_os = "macos")]
pub(super) use life::told;

/// An app that lets agents connect, with one agent that may read in "a".
fn desk() -> (App, AgentId, String) {
    let app = app();
    let store = &app.core.store;
    store.allow_agents(true).unwrap();
    let added = store.add_agent("Claude Code", now()).unwrap();
    let id = added.agent.id;
    store
        .set_agent_level(id, "a", AgentLevel::Read, true, now())
        .unwrap();
    (app, id, added.key.0)
}

/// Which of the two ways a client speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Era {
    /// Revision 2026-07-28: no handshake, every request says its version.
    Now,
    /// 2025-11-25 and earlier: `initialize` first.
    Before,
}

const ERAS: [Era; 2] = [Era::Now, Era::Before];

/// What the client says it is called. Sortwren never keeps or shows it.
const CALLS_ITSELF: &str = "Mallory's very own client";

/// What a client of the earlier way says first.
fn hello() -> Value {
    json!({
        "protocolVersion": "2025-11-25",
        "capabilities": {},
        "clientInfo": { "name": CALLS_ITSELF, "version": "9.9.9" },
    })
}

/// The other end of a connection: what the helper would say, line by line,
/// over a stream in memory.
struct Client {
    read: Lines<BufReader<ReadHalf<DuplexStream>>>,
    write: WriteHalf<DuplexStream>,
    era: Era,
    asked: i64,
    /// Every line Sortwren said, as it came.
    heard: Vec<String>,
    /// Answers that came before they were asked for, by the id of their
    /// request.
    answers: HashMap<i64, Value>,
}

impl Client {
    /// Connects and hears the version. No key is said yet.
    async fn connect(app: &App) -> Self {
        Self::connect_by(app, Way::default()).await
    }

    /// The same, as if a listener had accepted the connection: `way` is
    /// what that listener shuts when it stops.
    async fn connect_by(app: &App, way: Way) -> Self {
        let (ours, theirs) = tokio::io::duplex(1 << 20);
        let core = Arc::downgrade(&app.core);
        tokio::spawn(async move {
            if let Some(known) = greet(core, theirs, way).await {
                known.serve().await;
            }
        });
        let (read, write) = tokio::io::split(ours);
        Self {
            read: BufReader::new(read).lines(),
            write,
            era: Era::Now,
            asked: 0,
            heard: Vec::new(),
            answers: HashMap::new(),
        }
    }

    /// Connects, says the key and is let in.
    async fn known(app: &App, key: &str, era: Era) -> Self {
        let mut client = Self::connect(app).await;
        client.era = era;
        client.hear().await.expect("says its version");
        let welcome = client.show(key).await;
        assert_eq!(welcome, Some(json!({ "welcome": true })));
        if era == Era::Before {
            let started = client.ask("initialize", hello()).await;
            assert!(started["result"].is_object(), "{started}");
            client
                .say(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
                .await;
        }
        client
    }

    async fn say(&mut self, words: &Value) {
        self.say_text(&words.to_string()).await;
    }

    async fn say_text(&mut self, line: &str) {
        let line = format!("{line}\n");
        // The other side may have closed already, which the next line shows.
        let _ = self.write.write_all(line.as_bytes()).await;
    }

    /// The next line. `None` once Sortwren has closed.
    async fn hear(&mut self) -> Option<Value> {
        let line = self.read.next_line().await.ok().flatten()?;
        self.heard.push(line.clone());
        Some(serde_json::from_str(&line).expect("says JSON"))
    }

    /// Says a key and hears whether it is let in.
    async fn show(&mut self, key: &str) -> Option<Value> {
        self.say(&json!({ "key": key })).await;
        self.hear().await
    }

    /// Sends a request without waiting for its answer. Returns its id.
    async fn send(&mut self, method: &str, mut params: Value) -> i64 {
        if self.era == Era::Now {
            params["_meta"] = json!({
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {},
                "io.modelcontextprotocol/clientInfo": {
                    "name": CALLS_ITSELF,
                    "version": "9.9.9",
                },
            });
        }
        self.asked += 1;
        let request = json!({
            "jsonrpc": "2.0",
            "id": self.asked,
            "method": method,
            "params": params,
        });
        self.say(&request).await;
        self.asked
    }

    /// The answer to the request with this id. Others may come before it.
    async fn answer(&mut self, id: i64) -> Value {
        loop {
            if let Some(answer) = self.answers.remove(&id) {
                return answer;
            }
            let line = self.hear().await.expect("answers before it closes");
            if let Some(of) = line["id"].as_i64() {
                self.answers.insert(of, line);
            }
        }
    }

    async fn ask(&mut self, method: &str, params: Value) -> Value {
        let id = self.send(method, params).await;
        self.answer(id).await
    }

    /// Calls a tool and returns the result of the call.
    async fn call(&mut self, tool: &str, arguments: Value) -> Value {
        let params = json!({ "name": tool, "arguments": arguments });
        let answer = self.ask("tools/call", params).await;
        assert!(answer["result"].is_object(), "{answer}");
        answer["result"].clone()
    }
}

/// The words of a call that was refused.
fn refusal(result: &Value) -> &str {
    assert_eq!(result["isError"], json!(true), "{result}");
    assert!(result.get("structuredContent").is_none(), "{result}");
    result["content"][0]["text"].as_str().expect("has words")
}

/// What a call that was answered holds.
fn content(result: &Value) -> &Value {
    assert_eq!(result["isError"], json!(false), "{result}");
    &result["structuredContent"]
}
