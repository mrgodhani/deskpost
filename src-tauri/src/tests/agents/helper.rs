//! The helper that an agent starts. It answers the handshake and the list of
//! tools itself, from a file that is recorded here from the app, and it is
//! tried here with the app at the other end of a real socket.
//!
//! The helper as a program of its own, with a scripted Sortwren, is in
//! `src-tauri/tests/helper.rs`.

use std::path::Path;

use serde_json::{Value, json};

use super::{Client, Era, desk, hello};
use crate::agents::protocol::VERSION;

const ABOUT_SERVER: &str = "io.modelcontextprotocol/serverInfo";

/// What the app answers to `initialize` with this version.
async fn started(app: &super::App, key: &str, version: &Value) -> Value {
    let mut client = Client::connect(app).await;
    client.era = Era::Before;
    client.hear().await.unwrap();
    client.show(key).await.unwrap();
    let mut hello = hello();
    hello["protocolVersion"] = version.clone();
    let mut started = client.ask("initialize", hello).await["result"].clone();
    // The helper says its own, which is the app's or it relays nothing.
    let version = started["serverInfo"]["version"].take();
    assert_eq!(version, json!(VERSION));
    started
}

/// Everything the helper answers without the app, as the app answers it now.
async fn answered() -> Value {
    let (app, _, key) = desk();
    let mut now = Client::known(&app, &key, Era::Now).await;
    let mut discover = now.ask("server/discover", json!({})).await["result"].clone();
    let version = discover["_meta"][ABOUT_SERVER]["version"].take();
    assert_eq!(version, json!(VERSION));
    let tools_now = now.ask("tools/list", json!({})).await["result"].clone();
    let mut before = Client::known(&app, &key, Era::Before).await;
    let tools_before = before.ask("tools/list", json!({})).await["result"].clone();

    // A version the app does not know gets the newest of the earlier way.
    let initialize = started(&app, &key, &json!("1999-01-01")).await;
    let mut echoes = Vec::new();
    for version in discover["supportedVersions"].as_array().unwrap() {
        let mut same = started(&app, &key, version).await;
        if same["protocolVersion"] == *version {
            echoes.push(version.clone());
            same["protocolVersion"] = initialize["protocolVersion"].clone();
        }
        assert_eq!(same, initialize, "only the version differs");
    }
    json!({
        "discover": discover,
        "initialize": initialize,
        "echoes": echoes,
        "tools_now": tools_now,
        "tools_before": tools_before,
    })
}

/// The helper has no code of the app, so that it stays small. It has this
/// file instead. Set SORTWREN_WRITE_SNAPSHOTS=1 to record it again after a
/// change to the tools, their descriptions or the instructions, then read
/// the diff.
#[tokio::test]
async fn the_helper_answers_the_handshake_and_the_list_as_the_app_does() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/agents/helper.json");
    let current = answered().await;
    if std::env::var_os("SORTWREN_WRITE_SNAPSHOTS").is_some() {
        let text = serde_json::to_string_pretty(&current).unwrap() + "\n";
        std::fs::write(&path, text).unwrap();
    }
    let recorded = std::fs::read(&path).unwrap();
    let recorded: Value = serde_json::from_slice(&recorded).unwrap();
    assert_eq!(current, recorded, "{}", path.display());
}

/// The real helper with the real app. The helper is a program of its own,
/// and Cargo tells its place only to the tests in `src-tauri/tests`, so CI
/// builds it first and says where it is, in SORTWREN_HELPER. Without that
/// these tests try nothing: `cargo test` alone has no helper to start.
#[cfg(unix)]
mod paired {
    use std::io::{BufRead, BufReader, Write};
    use std::path::PathBuf;
    use std::process::{Child, ChildStdin, Command, Stdio};
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};
    use sortwren_core::model::UpdatePlace;

    use super::super::{Client, ERAS, Era, content, desk, hello, refusal};
    use crate::agents::gate::Refused;
    use crate::agents::listener::{Place, own};

    fn built() -> Option<PathBuf> {
        let told = std::env::var_os("SORTWREN_HELPER").map(PathBuf::from);
        assert!(
            told.is_some() || std::env::var_os("CI").is_none(),
            "CI has to say where the helper is, in SORTWREN_HELPER"
        );
        told
    }

    /// Where the helper looks first when both variables of its environment
    /// name `parent`: on Linux the runtime folder, elsewhere the temporary
    /// one.
    fn place(parent: &tempfile::TempDir) -> Place {
        let runtime = cfg!(target_os = "linux").then(|| parent.path().as_os_str());
        Place::under(runtime, parent.path(), own().unwrap())
    }

    struct Helper {
        child: Child,
        say: ChildStdin,
        lines: Receiver<String>,
        era: Era,
        asked: i64,
    }

    impl Helper {
        fn start(program: &PathBuf, parent: &tempfile::TempDir, key: &str, era: Era) -> Self {
            let mut child = Command::new(program)
                .env_clear()
                .env("XDG_RUNTIME_DIR", parent.path())
                .env("TMPDIR", parent.path())
                .env("SORTWREN_AGENT_KEY", key)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .expect("the helper starts");
            let (send, lines) = channel();
            let output = BufReader::new(child.stdout.take().unwrap());
            std::thread::spawn(move || {
                for line in output.lines().map_while(Result::ok) {
                    let _ = send.send(line);
                }
            });
            let say = child.stdin.take().unwrap();
            Self {
                child,
                say,
                lines,
                era,
                asked: 0,
            }
        }

        /// As [`Client::ask`], through the helper.
        fn ask(&mut self, method: &str, mut params: Value) -> Value {
            if self.era == Era::Now {
                params["_meta"] = json!({
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": {},
                });
            }
            self.asked += 1;
            let request = json!({
                "jsonrpc": "2.0",
                "id": self.asked,
                "method": method,
                "params": params,
            });
            self.say
                .write_all(format!("{request}\n").as_bytes())
                .unwrap();
            let wait = Duration::from_secs(30);
            let line = self.lines.recv_timeout(wait).expect("answers");
            let answer: Value = serde_json::from_str(&line).expect("says JSON only");
            assert_eq!(answer["id"], json!(self.asked), "{line}");
            answer
        }

        fn call(&mut self, tool: &str) -> Value {
            let params = json!({ "name": tool, "arguments": {} });
            self.ask("tools/call", params)["result"].clone()
        }

        /// The first call after the app stopped listening. Stopping ends
        /// the connections a moment later, and a call that reaches the app
        /// in between is answered by the app as taken back. Soon the
        /// helper answers for itself.
        fn call_once_closed(&mut self, tool: &str) -> Value {
            let started = Instant::now();
            loop {
                let params = json!({ "name": tool, "arguments": {} });
                let answer = self.ask("tools/call", params);
                if answer.get("error").is_none() {
                    return answer["result"].clone();
                }
                let back = json!("The call was taken back.");
                assert_eq!(answer["error"]["message"], back, "{answer}");
                assert!(started.elapsed() < Duration::from_secs(5), "{answer}");
            }
        }
    }

    impl Drop for Helper {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    #[tokio::test]
    async fn an_agent_gets_through_the_helper_what_it_gets_from_the_app() {
        let Some(program) = built() else { return };
        for era in ERAS {
            let (app, id, key) = desk();
            let parent = tempfile::tempdir().unwrap();
            app.core.agents_at(UpdatePlace::Deb, place(&parent));
            app.core.start().unwrap();
            let mut direct = Client::known(&app, &key, era).await;
            let mut helper = Helper::start(&program, &parent, &key, era);

            // What the helper answers itself is what the app would answer.
            let (first, said) = match era {
                Era::Now => ("server/discover", json!({})),
                Era::Before => ("initialize", hello()),
            };
            let mut same = Client::connect(&app).await;
            same.era = era;
            same.hear().await.unwrap();
            same.show(&key).await.unwrap();
            let theirs = same.ask(first, said.clone()).await;
            assert_eq!(helper.ask(first, said)["result"], theirs["result"]);
            let listed = direct.ask("tools/list", json!({})).await;
            assert_eq!(
                helper.ask("tools/list", json!({}))["result"],
                listed["result"]
            );

            // A call is the app's own answer.
            let accounts = helper.call("accounts");
            assert_eq!(accounts, direct.call("accounts", json!({})).await);
            assert_eq!(content(&accounts)["accounts"][0]["level"], json!("read"));
            assert_eq!(app.core.gate.refused_without_key(), 0);

            // A call that is wrong inside is the app's to answer, and the
            // answer says which call it was for.
            for wrong in [json!({}), json!({ "name": "accounts", "arguments": [1] })] {
                let answer = helper.ask("tools/call", wrong);
                assert!(answer["error"]["code"].is_number(), "{answer}");
            }

            // Paused, the agent is told so at its next call, by the app.
            app.core.store.pause_agent(id, true).unwrap();
            let paused = helper.call("accounts");
            assert_eq!(refusal(&paused), Refused::NoAccess.text());
            app.core.store.pause_agent(id, false).unwrap();

            // Nothing listens, as while an update is installed. The helper
            // says so in the shape of the app's own refusals.
            app.core.turn_agents_away();
            let closed = helper.call_once_closed("accounts");
            assert_eq!(refusal(&closed), Refused::NotOpen.text());
            let shape = |result: &Value| -> Vec<String> {
                result.as_object().unwrap().keys().cloned().collect()
            };
            assert_eq!(shape(&closed), shape(&paused), "{closed} {paused}");

            // The install failed and Sortwren listens again: the next call
            // works, and the agent was not started again.
            app.core.admit_agents();
            assert_eq!(helper.call("accounts"), accounts);

            app.core.close().unwrap();
            let closed = helper.call_once_closed("accounts");
            assert_eq!(refusal(&closed), Refused::NotOpen.text());
        }
    }

    #[tokio::test]
    async fn a_key_that_no_agent_has_gets_nothing_through_the_helper() {
        let Some(program) = built() else { return };
        let (app, _, key) = desk();
        let parent = tempfile::tempdir().unwrap();
        app.core.agents_at(UpdatePlace::Deb, place(&parent));
        app.core.start().unwrap();
        let other = key.replace(|digit: char| digit.is_ascii_digit(), "f");
        assert_ne!(other, key);
        let mut helper = Helper::start(&program, &parent, &other, Era::Now);

        assert!(helper.ask("tools/list", json!({}))["result"]["tools"].is_array());
        assert_eq!(app.core.gate.refused_without_key(), 0, "nobody connected");
        let refused = helper.call("accounts");

        assert_eq!(refusal(&refused), Refused::NoKey.text());
        assert_eq!(app.core.gate.refused_without_key(), 1);
        app.core.close().unwrap();
    }
}
