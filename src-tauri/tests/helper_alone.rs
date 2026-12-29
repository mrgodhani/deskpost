//! The helper as an agent's settings start it: with the key in its
//! environment and little else, so nothing tells it where Sortwren listens.
//! It has to find the place the system has for the user.
//!
//! This test listens for a moment in that real place, where every helper of
//! this user looks. It is in a file of its own, which runs alone, so no
//! helper of another test finds it. Where something is in that place
//! already, as on a computer where Sortwren runs, it tries nothing.

#![cfg(unix)]

use std::fs::{self, DirBuilder};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const HELPER: &str = env!("CARGO_BIN_EXE_sortwren-mcp");
const VERSION: &str = env!("CARGO_PKG_VERSION");
const KEY: &str = "sortwren_agent_00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

const PATIENCE: Duration = Duration::from_secs(20);

/// Removes what the test made in a folder that is not its own.
struct Made(PathBuf);

impl Drop for Made {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("agents.sock"));
        let _ = fs::remove_dir(&self.0);
    }
}

/// The id of the user that runs the test.
fn me() -> u32 {
    let made = tempfile::NamedTempFile::new().unwrap();
    made.as_file().metadata().unwrap().uid()
}

/// Where Sortwren listens for a user whose programs were told nothing about
/// folders. `None` when something is there already.
fn real() -> Option<PathBuf> {
    let me = me();
    let shared = |temporary: &str| Path::new(temporary).join(format!("sortwren-agents-{me}"));
    let runtime = PathBuf::from(format!("/run/user/{me}"));
    let own = fs::symlink_metadata(&runtime).is_ok_and(|found| found.uid() == me);
    let places = if cfg!(target_os = "macos") {
        // What a Mac gives every program of the user that asks. The helper
        // itself, told of no `TMPDIR`, looks in `/tmp` first.
        let asked = Command::new("/usr/bin/getconf")
            .arg("DARWIN_USER_TEMP_DIR")
            .output()
            .expect("a Mac has getconf");
        let temporary = String::from_utf8(asked.stdout).unwrap();
        vec![shared(temporary.trim_end()), shared("/tmp")]
    } else if cfg!(target_os = "linux") && own {
        vec![runtime.join("sortwren-agents"), shared("/tmp")]
    } else {
        vec![shared("/tmp")]
    };
    let free = |place: &PathBuf| fs::symlink_metadata(place).is_err();
    places.iter().all(free).then(|| places[0].clone())
}

fn line(read: &mut impl BufRead) -> Value {
    let mut line = String::new();
    read.read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap_or_else(|_| panic!("a line of JSON, not {line:?}"))
}

#[test]
fn with_only_a_home_and_the_key_it_finds_sortwren_where_the_system_has_it() {
    let Some(place) = real() else { return };
    let home = tempfile::tempdir().unwrap();
    let _made = Made(place.clone());
    DirBuilder::new().mode(0o700).create(&place).unwrap();
    let listener = UnixListener::bind(place.join("agents.sock")).unwrap();
    let mut helper = Command::new(HELPER)
        .env_clear()
        .env("HOME", home.path())
        .env("SORTWREN_AGENT_KEY", KEY)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut say = helper.stdin.take().unwrap();
    let mut hear = BufReader::new(helper.stdout.take().unwrap());
    let meta = json!({ "io.modelcontextprotocol/protocolVersion": "2026-07-28" });
    let params = json!({ "name": "accounts", "arguments": {}, "_meta": meta });
    let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params });
    let result = json!({ "content": [], "resultType": "complete" });
    let answer = json!({ "jsonrpc": "2.0", "id": 1, "result": result });

    writeln!(say, "{call}").unwrap();
    listener.set_nonblocking(true).unwrap();
    let started = Instant::now();
    let mut sortwren = loop {
        if let Ok((stream, _)) = listener.accept() {
            break stream;
        }
        assert!(started.elapsed() < PATIENCE, "the helper connects");
        std::thread::sleep(Duration::from_millis(5));
    };
    sortwren.set_nonblocking(false).unwrap();
    sortwren.set_read_timeout(Some(PATIENCE)).unwrap();
    let mut heard = BufReader::new(sortwren.try_clone().unwrap());
    writeln!(sortwren, "{}", json!({ "sortwren": VERSION })).unwrap();
    assert_eq!(line(&mut heard), json!({ "key": KEY }));
    writeln!(sortwren, "{}", json!({ "welcome": true })).unwrap();
    assert_eq!(line(&mut heard), call);
    writeln!(sortwren, "{answer}").unwrap();

    assert_eq!(line(&mut hear), answer);
    drop(say);
    let ended = helper.wait_with_output().unwrap();
    assert!(ended.status.success());
    assert_eq!(String::from_utf8_lossy(&ended.stderr), "");
}
