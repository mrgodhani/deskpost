//! The helper that an agent starts to reach Deskpost. The agent speaks the
//! Model Context Protocol on the helper's standard input and output, a line
//! of JSON for each message, and nothing else is ever written to standard
//! output.
//!
//! The helper has no mail, no database and no secret of Deskpost's. It
//! answers the handshake and the list of tools from what was recorded of the
//! app (`../agents/helper.json`), so an agent can start it while Deskpost is
//! closed. The call of a tool is relayed to the app, on the connection that
//! `../agents/protocol.rs` describes: not the line as it came, but what the
//! helper read in it, written again, so the app reads the same call. The
//! answer is relayed back as it came. When that cannot be, the call is
//! answered with one of a few fixed texts, as the result of a tool that is
//! marked as an error.
//!
//! The agent's key comes from the environment, never from an argument, where
//! every user of the computer could read it. It is sent only to a socket of
//! the user's own, in a folder of the user's own that nobody else can open,
//! and only after Deskpost has said the helper's own version. The helper
//! never starts Deskpost and never listens anywhere.
//!
//! The agent's environment need not be the one Deskpost was started in, so
//! the helper looks in every folder where this user's Deskpost can listen,
//! and holds each to the same rule.
//!
//! It uses nothing of the app but `../agents/wire.rs`, which says where the
//! app listens.

use std::io::{self, BufRead, Read, Write};
use std::process::ExitCode;

use serde_json::{Value, json};

#[cfg(unix)]
#[path = "../agents/wire.rs"]
mod wire;

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Where the agent's settings put its key.
const KEY: &str = "DESKPOST_AGENT_KEY";

/// A key is shorter. The app reads at most 256 bytes for the line with it.
const LONGEST_KEY: usize = 128;

/// The longest line the helper reads, from either side. A draft's body, the
/// longest thing an agent sends, has at most 100,000 characters, and an
/// answer stays under 40,000 twice.
const LONGEST_LINE: u64 = 4 << 20;

/// How much of a line that is too long is held at once while it is passed
/// over.
const PIECE: u64 = 64 << 10;

/// What the app answers to the handshake and to `tools/list`, without its
/// version. A test of the app compares the file with the app.
const RECORDED: &str = include_str!("../agents/helper.json");

/// How a request of revision 2026-07-28 says its version. One without it is
/// of the earlier way, which begins with `initialize`.
const SAYS_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const ABOUT_SERVER: &str = "io.modelcontextprotocol/serverInfo";

#[cfg(unix)]
const NOT_OPEN: &str = "Deskpost is not open, or agent access is off in Settings, Agents. Open Deskpost, check the setting, then ask again.";
#[cfg(unix)]
const UPDATED: &str =
    "Deskpost was updated. Quit Deskpost and open it again, then restart the agent.";
/// The app did not take the handshake that the helper took.
#[cfg(unix)]
const NO_HANDSHAKE: &str =
    "Deskpost could not read what this agent said when it started, so it takes no call from it.";
const NO_ACCESS: &str =
    "This agent has no access. The person can check Settings, Agents in Deskpost.";
#[cfg(not(unix))]
const NOT_OFFERED: &str = "This package of Deskpost does not offer agent access yet.";

const TOO_LONG: &str = "This line is too long for Deskpost's helper.";

/// Without the name of the method, as the app answers.
const NO_METHOD: &str = "Deskpost has no such method.";

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1);
    match (arguments.next(), arguments.next()) {
        (None, _) => {}
        (Some(one), None) if one == "--version" => {
            println!("deskpost-mcp {VERSION}");
            return ExitCode::SUCCESS;
        }
        // Not repeated: it may be a key.
        _ => {
            eprintln!(
                "deskpost-mcp takes no arguments. An agent starts it with its key in {KEY}, in the environment."
            );
            return ExitCode::from(2);
        }
    }
    let mut helper = Helper::new(std::env::var(KEY).ok());
    let mut input = io::stdin().lock();
    loop {
        let mut line = Vec::new();
        let read = (&mut input).take(LONGEST_LINE).read_until(b'\n', &mut line);
        let whole = line.ends_with(b"\n");
        let full = u64::try_from(line.len()).is_ok_and(|length| length >= LONGEST_LINE);
        match read {
            // The agent closed: it is over, also for calls that wait.
            Ok(0) => return ExitCode::SUCCESS,
            // What is not text is no JSON either.
            Ok(_) if whole => helper.hears(str::from_utf8(&line).unwrap_or("\u{0}").trim()),
            // Too long. The rest of the line goes unread, and the helper
            // goes on with the next, also for the calls that wait.
            Ok(_) if full && passed(&mut input) => {
                tell(&error(&Value::Null, INVALID_REQUEST, TOO_LONG));
            }
            // The end in the middle of a line, or nothing more to read.
            Ok(_) | Err(_) => {
                eprintln!("deskpost-mcp: the agent's input ended in the middle of a line.");
                return ExitCode::FAILURE;
            }
        }
    }
}

/// Reads to the end of a line and keeps nothing of it, a piece at a time.
/// Whether the line ended; if not, the input did.
fn passed(input: &mut impl BufRead) -> bool {
    let mut piece = Vec::new();
    loop {
        piece.clear();
        match input.take(PIECE).read_until(b'\n', &mut piece) {
            Ok(0) | Err(_) => return false,
            Ok(_) if piece.ends_with(b"\n") => return true,
            Ok(_) => {}
        }
    }
}

/// The id a request can have: a string or a whole number.
fn names(id: &Value) -> bool {
    id.is_string() || id.as_i64().is_some()
}

/// Whether Deskpost can read it as a request. One it cannot read gets no
/// answer there that says which call it was for, so it is not sent on. What
/// is wrong further inside, such as a tool without a name, Deskpost answers
/// with the call's id.
fn sound(said: &Value, id: &Value) -> bool {
    let answers = said.get("result").is_some() || said.get("error").is_some();
    let object = |part: Option<&Value>| part.is_none_or(|part| part.is_null() || part.is_object());
    let params = said.get("params");
    let about = params.and_then(|params| params.get("_meta"));
    said["jsonrpc"] == json!("2.0") && names(id) && !answers && object(params) && object(about)
}

/// Whether Deskpost takes it as what an agent says with `initialize`.
fn greets(hello: &Value) -> bool {
    hello["protocolVersion"].is_string()
        && hello["capabilities"].is_object()
        && hello["clientInfo"].is_object()
}

/// Writes one message of the protocol to the agent. Whole lines only, also
/// when two threads write.
fn tell(line: &str) {
    let mut out = io::stdout().lock();
    let written = writeln!(out, "{line}").and_then(|()| out.flush());
    if written.is_err() {
        // The agent is gone.
        std::process::exit(0);
    }
}

fn answer(id: &Value, result: &Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string()
}

fn error(id: &Value, code: i64, message: &str) -> String {
    let error = json!({ "code": code, "message": message });
    json!({ "jsonrpc": "2.0", "id": id, "error": error }).to_string()
}

/// The result of a tool that is marked as an error, in the shape the app
/// gives a refusal in the era of the call.
fn refusal(id: &Value, now: bool, text: &str) -> String {
    let mut result = json!({
        "content": [{ "type": "text", "text": text }],
        "isError": true,
    });
    if now {
        result["resultType"] = json!("complete");
    }
    answer(id, &result)
}

/// Whether it can be the line the app reads a key from.
fn shaped(key: &str) -> bool {
    !key.is_empty() && key.len() <= LONGEST_KEY && key.bytes().all(|byte| byte.is_ascii_graphic())
}

struct Helper {
    key: Option<String>,
    /// What was recorded of the app, with this version in it.
    fixed: Value,
    /// What the agent said with `initialize`, if it speaks the earlier way.
    /// The app has to hear it before a call of that way.
    hello: Option<Value>,
    link: Option<Link>,
}

impl Helper {
    fn new(key: Option<String>) -> Self {
        let mut fixed: Value = serde_json::from_str(RECORDED).unwrap_or_default();
        fixed["discover"]["_meta"][ABOUT_SERVER]["version"] = json!(VERSION);
        fixed["initialize"]["serverInfo"]["version"] = json!(VERSION);
        Self {
            key: key.filter(|key| shaped(key)),
            fixed,
            hello: None,
            link: None,
        }
    }

    /// One line of the agent's.
    fn hears(&mut self, line: &str) {
        if line.is_empty() {
            return;
        }
        let Ok(said) = serde_json::from_str::<Value>(line) else {
            let unread = "Deskpost's helper could not read this line.";
            return tell(&error(&Value::Null, PARSE_ERROR, unread));
        };
        let Some(method) = said.get("method").and_then(Value::as_str) else {
            // An answer, to nothing the helper asked.
            if said.get("result").is_none() && said.get("error").is_none() {
                let none = "Deskpost's helper takes one request in a line.";
                tell(&error(&Value::Null, INVALID_REQUEST, none));
            }
            return;
        };
        let params = said.get("params");
        let now = params.is_some_and(|params| params["_meta"].get(SAYS_VERSION).is_some());
        let Some(id) = said.get("id").filter(|id| !id.is_null()) else {
            // Deskpost has to hear that a call was taken back. Nothing else
            // that needs no answer is for it.
            if method == "notifications/cancelled" {
                let again = said.to_string();
                self.link.iter().for_each(|link| link.hears(&again));
            }
            return;
        };
        match method {
            "initialize" => {
                let hello = params.cloned().unwrap_or_else(|| json!({}));
                if !greets(&hello) {
                    // Deskpost would refuse it too, and then every call.
                    let unread = "Deskpost's helper could not read this handshake.";
                    return tell(&error(id, INVALID_PARAMS, unread));
                }
                let mut welcome = self.fixed["initialize"].clone();
                let asked = &hello["protocolVersion"];
                let known = self.fixed["echoes"].as_array();
                if known.is_some_and(|known| known.contains(asked)) {
                    welcome["protocolVersion"] = asked.clone();
                }
                // A connection that is open heard another handshake, or none.
                self.link = None;
                self.hello = Some(hello);
                tell(&answer(id, &welcome));
            }
            "server/discover" => tell(&answer(id, &self.fixed["discover"])),
            "tools/list" if now => tell(&answer(id, &self.fixed["tools_now"])),
            "tools/list" => tell(&answer(id, &self.fixed["tools_before"])),
            "ping" if !now => tell(&answer(id, &json!({}))),
            "tools/call" if !sound(&said, id) => {
                let id = if names(id) { id } else { &Value::Null };
                let unread = "This is not a request that Deskpost can read.";
                tell(&error(id, INVALID_REQUEST, unread));
            }
            "tools/call" => {
                // Written again from what was read. Of a member that the
                // line has twice the helper read the last, and Deskpost
                // would not read the line at all.
                let again = said.to_string();
                if !u64::try_from(again.len()).is_ok_and(|length| length < LONGEST_LINE) {
                    // A number can take more room written again. Deskpost
                    // passes over a line this long.
                    return tell(&error(id, INVALID_REQUEST, TOO_LONG));
                }
                if let Err(text) = self.relays(id, now, &again) {
                    tell(&refusal(id, now, &text));
                }
            }
            _ => tell(&error(id, METHOD_NOT_FOUND, NO_METHOD)),
        }
    }

    /// Hands a call to Deskpost, over the connection that is open or a new
    /// one. Every call tries again, so the agent need not be started again
    /// when Deskpost opens. A call that the open connection did not take,
    /// because it had ended or ends just now, goes over a new one, once:
    /// Deskpost may listen again, as after an update that failed to install.
    /// `Err` has the words for the agent when the call went nowhere.
    fn relays(&mut self, id: &Value, now: bool, line: &str) -> Result<(), String> {
        let Some(key) = &self.key else {
            return Err(NO_ACCESS.into());
        };
        let open = self.link.as_ref();
        let mut sent = open.map_or(Relayed::No, |link| link.relays(id, now, line));
        if sent == Relayed::No {
            self.link = None;
            let link = Link::opens(key, self.hello.as_ref())?;
            sent = link.relays(id, now, line);
            self.link = Some(link);
        }
        match sent {
            Relayed::Yes => Ok(()),
            // Deskpost may have begun the work, so it is not asked twice.
            Relayed::No | Relayed::Lost => Err(link::CLOSED.into()),
        }
    }
}

/// What became of a call that was handed to a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    not(unix),
    allow(
        dead_code,
        reason = "nothing listens on Windows, so no call is handed over there"
    )
)]
enum Relayed {
    /// It is with Deskpost, or answered already.
    Yes,
    /// Nothing of it reached Deskpost: the connection had ended, or did not
    /// take the whole line. Nobody has answered it.
    No,
    /// Deskpost has it, and the connection ended before an answer. Nobody
    /// has answered it.
    Lost,
}

use link::Link;

/// Windows gets a named pipe of its own. Until then nothing listens there,
/// and the helper says so.
#[cfg(not(unix))]
mod link {
    use serde_json::Value;

    pub(crate) const CLOSED: &str = super::NOT_OFFERED;

    /// There is never one of these.
    pub(crate) enum Link {}

    impl Link {
        pub(crate) fn opens(_: &str, _: Option<&Value>) -> Result<Self, String> {
            Err(CLOSED.into())
        }

        pub(crate) fn relays(&self, _: &Value, _: bool, _: &str) -> super::Relayed {
            match *self {}
        }

        pub(crate) fn hears(&self, _: &str) {
            match *self {}
        }
    }
}

#[cfg(unix)]
mod link {
    use std::fs::{self, File, Metadata};
    use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
    use std::net::Shutdown;
    use std::os::fd::OwnedFd;
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    use std::os::unix::net::UnixStream;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
    use std::time::Duration;

    use serde_json::{Value, json};

    use super::{
        LONGEST_LINE, NO_HANDSHAKE, NOT_OPEN, Relayed, UPDATED, VERSION, refusal, tell, wire,
    };

    pub(crate) const CLOSED: &str = NOT_OPEN;

    /// How long Deskpost may take for each of its first lines.
    const GREETING: Duration = Duration::from_secs(10);

    /// The longest of Deskpost's first lines, in bytes.
    const FIRST_LINE: u64 = 4096;

    /// The calls of one connection that have no answer yet.
    struct Waiting {
        open: bool,
        calls: Vec<Call>,
    }

    struct Call {
        id: Value,
        /// Whether it is of revision 2026-07-28.
        now: bool,
        /// The whole line has left. Until then the call is its sender's to
        /// answer, and not for the thread that reads.
        sent: bool,
    }

    type Shared = Arc<Mutex<Waiting>>;

    fn lock(waiting: &Shared) -> MutexGuard<'_, Waiting> {
        waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A connection to Deskpost that was let in with the agent's key.
    pub(crate) struct Link {
        stream: UnixStream,
        waiting: Shared,
    }

    impl Link {
        /// Connects, if what listens is the user's own and says this
        /// version, and shows the key. `Err` has the words for the agent.
        pub(crate) fn opens(key: &str, hello: Option<&Value>) -> Result<Self, String> {
            let closed = |_: io::Error| NOT_OPEN.to_owned();
            let me = own().map_err(closed)?;
            let stream = reached(me).ok_or(NOT_OPEN)?;
            stream.set_read_timeout(Some(GREETING)).map_err(closed)?;
            stream.set_write_timeout(Some(GREETING)).map_err(closed)?;
            let mut read = BufReader::new(stream.try_clone().map_err(closed)?);

            let version = first(&mut read, FIRST_LINE).ok_or(NOT_OPEN)?;
            match version["deskpost"].as_str() {
                Some(VERSION) => {}
                // Not a word to another version, and no key.
                Some(_) => return Err(UPDATED.into()),
                None => return Err(NOT_OPEN.into()),
            }
            say(&stream, &json!({ "key": key }).to_string()).map_err(closed)?;
            let welcome = first(&mut read, FIRST_LINE).ok_or(NOT_OPEN)?;
            if welcome["welcome"] != json!(true) {
                // Deskpost's own words: the key is unknown, the agent is
                // paused, or the mail file has a problem.
                let refused = welcome["refused"].as_str().unwrap_or(NOT_OPEN);
                return Err(refused.to_owned());
            }
            if let Some(hello) = hello {
                // The agent's handshake once more, which the helper answered
                // itself. Its answer is read here, before any call is sent,
                // so no id of the agent's can be taken for it.
                let again =
                    json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": hello });
                say(&stream, &again.to_string()).map_err(closed)?;
                let taken = first(&mut read, LONGEST_LINE).ok_or(NOT_OPEN)?;
                if !taken["result"].is_object() {
                    // Deskpost refused it, and would answer no call.
                    return Err(NO_HANDSHAKE.into());
                }
                let done = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
                say(&stream, &done.to_string()).map_err(closed)?;
            }
            stream.set_read_timeout(None).map_err(closed)?;
            stream.set_write_timeout(None).map_err(closed)?;

            let waiting = Arc::new(Mutex::new(Waiting {
                open: true,
                calls: Vec::new(),
            }));
            let theirs = waiting.clone();
            std::thread::Builder::new()
                .spawn(move || answers(read, &theirs))
                .map_err(closed)?;
            Ok(Self { stream, waiting })
        }

        /// Sends a call, in the line it is given. The thread that reads
        /// answers it from then on, with Deskpost's answer or at the end of
        /// the connection. Until the line has left, that thread leaves the
        /// call alone, so one that went nowhere is still without an answer
        /// and can go over another connection.
        pub(crate) fn relays(&self, id: &Value, now: bool, line: &str) -> Relayed {
            {
                let mut waiting = lock(&self.waiting);
                if !waiting.open {
                    return Relayed::No;
                }
                let (id, sent) = (id.clone(), false);
                waiting.calls.push(Call { id, now, sent });
            }
            let left = say(&self.stream, line).is_ok();
            let mut waiting = lock(&self.waiting);
            // The sender's own call: the newest with this id whose line has
            // not left. An older one with the same id, which no agent should
            // send, has left and is for the thread that reads.
            let own = |call: &Call| call.id == *id && !call.sent;
            let Some(at) = waiting.calls.iter().rposition(own) else {
                // Deskpost's answer came first.
                return Relayed::Yes;
            };
            if left && waiting.open {
                waiting.calls[at].sent = true;
                return Relayed::Yes;
            }
            waiting.calls.remove(at);
            if left { Relayed::Lost } else { Relayed::No }
        }

        /// Sends what needs no answer, if the connection is still open.
        pub(crate) fn hears(&self, line: &str) {
            if lock(&self.waiting).open {
                let _ = say(&self.stream, line);
            }
        }
    }

    impl Drop for Link {
        /// Ends the connection, and with it the thread that reads from it.
        fn drop(&mut self) {
            let _ = self.stream.shutdown(Shutdown::Both);
        }
    }

    fn say(mut stream: &UnixStream, line: &str) -> io::Result<()> {
        stream.write_all(format!("{line}\n").as_bytes())
    }

    /// One whole line of JSON of at most `longest` bytes.
    fn first(read: &mut BufReader<UnixStream>, longest: u64) -> Option<Value> {
        let mut line = String::new();
        read.take(longest).read_line(&mut line).ok()?;
        line.ends_with('\n')
            .then(|| serde_json::from_str(&line).ok())
            .flatten()
    }

    /// Hands Deskpost's answers to the agent as they came, until the
    /// connection ends. Then every call that still waits is answered.
    fn answers(mut read: BufReader<UnixStream>, waiting: &Shared) {
        loop {
            let mut line = String::new();
            let whole = (&mut read).take(LONGEST_LINE).read_line(&mut line);
            if whole.is_err() || !line.ends_with('\n') {
                break;
            }
            let Ok(said) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            // Only an answer to a call that waits. Deskpost asks an agent
            // nothing.
            let (None, Some(id)) = (said.get("method"), said.get("id")) else {
                continue;
            };
            let mut waiting = lock(waiting);
            if let Some(at) = waiting.calls.iter().position(|call| call.id == *id) {
                waiting.calls.remove(at);
                tell(line.trim_end());
            }
        }
        let _ = read.get_ref().shutdown(Shutdown::Both);
        let mut waiting = lock(waiting);
        waiting.open = false;
        // A call whose line is still leaving stays: its sender sees that
        // the connection has ended, and answers it or sends it elsewhere.
        let (sent, leaving): (Vec<Call>, Vec<Call>) =
            waiting.calls.drain(..).partition(|call| call.sent);
        waiting.calls = leaving;
        for call in sent {
            tell(&refusal(&call.id, call.now, NOT_OPEN));
        }
    }

    /// How long the system may take to say where the user's own temporary
    /// folder is.
    #[cfg(target_os = "macos")]
    const ASKING: Duration = Duration::from_secs(2);

    /// Connects to this user's Deskpost, wherever it listens: in the first
    /// folder that is the user's own and where something answers. The
    /// folders that cost something to learn of are asked for only when
    /// nothing answers in the others.
    fn reached(me: u32) -> Option<UnixStream> {
        let near = near(me);
        let new = |at: usize| !near[..at].contains(&near[at]);
        (0..near.len())
            .filter(|at| new(*at))
            .find_map(|at| connected(&near[at], me))
            .or_else(|| {
                far(me)
                    .iter()
                    .filter(|folder| !near.contains(folder))
                    .find_map(|folder| connected(folder, me))
            })
    }

    /// Connects to the socket in a folder, if both are the user's own and
    /// something listens. Nothing is sent.
    fn connected(folder: &Path, me: u32) -> Option<UnixStream> {
        let socket = wire::socket(folder);
        for (path, is_folder) in [(folder, true), (socket.as_path(), false)] {
            let found = found(path).ok().flatten()?;
            if !ours(&found, me, is_folder) {
                return None;
            }
        }
        UnixStream::connect(&socket).ok()
    }

    /// Where Deskpost can listen on Linux, in the order the helper looks:
    /// the runtime folder the agent was told of, the one the system has for
    /// the user, which Deskpost was told of when the agent was not, and the
    /// temporary folder, for a Deskpost that was told of none.
    #[cfg(target_os = "linux")]
    fn near(me: u32) -> Vec<PathBuf> {
        near_under(wire::folder(me), &std::env::temp_dir(), me)
    }

    /// `told` is where a Deskpost with the helper's own environment listens:
    /// in the runtime folder that the environment names, or else in the
    /// temporary folder.
    #[cfg(target_os = "linux")]
    pub(crate) fn near_under(told: PathBuf, temporary: &Path, me: u32) -> Vec<PathBuf> {
        let system = format!("/run/user/{me}");
        let system = wire::folder_under(Some(system.as_ref()), temporary, me);
        let shared = wire::folder_under(None, temporary, me);
        if told == shared {
            vec![system, shared]
        } else {
            vec![told, system, shared]
        }
    }

    /// Where a Deskpost with the helper's own environment listens.
    #[cfg(not(target_os = "linux"))]
    fn near(me: u32) -> Vec<PathBuf> {
        vec![wire::folder(me)]
    }

    /// A Mac gives every user a temporary folder of their own, and tells a
    /// program of it in `TMPDIR`. An agent may have been told of another, or
    /// of none. The system says which it is, once.
    #[cfg(target_os = "macos")]
    fn far(me: u32) -> Vec<PathBuf> {
        static TEMPORARY: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
        let temporary = TEMPORARY.get_or_init(|| {
            let mut ask = std::process::Command::new("/usr/bin/getconf");
            said(ask.arg("DARWIN_USER_TEMP_DIR"), ASKING)
        });
        temporary
            .iter()
            .map(|temporary| wire::folder_under(None, temporary, me))
            .collect()
    }

    /// Nowhere else.
    #[cfg(not(target_os = "macos"))]
    fn far(_: u32) -> Vec<PathBuf> {
        Vec::new()
    }

    /// The folder that a program of the system names on its standard output,
    /// if it does so in time. The program gets nothing of the helper's
    /// environment, and so no key.
    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn said(ask: &mut std::process::Command, patience: Duration) -> Option<PathBuf> {
        use std::process::Stdio;

        let mut child = ask
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let until = std::time::Instant::now() + patience;
        let well = loop {
            match child.try_wait() {
                Ok(Some(ended)) => break ended.success(),
                Ok(None) if std::time::Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break false;
                }
            }
        };
        // Not read from a program that was stopped: what it started may
        // still hold the pipe open.
        let mut line = String::new();
        let out = child.stdout.take().filter(|_| well)?;
        out.take(FIRST_LINE).read_to_string(&mut line).ok()?;
        let folder = PathBuf::from(line.trim_end_matches(['\r', '\n']));
        (folder.is_absolute() && !line.contains('\0')).then_some(folder)
    }

    /// What is at a path, itself and not what a link there points to.
    /// `None` when nothing is.
    fn found(path: &Path) -> io::Result<Option<Metadata>> {
        match fs::symlink_metadata(path) {
            Ok(found) => Ok(Some(found)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Whether the key may go there: a folder of the user's own that nobody
    /// else can open, and in it a socket of the user's own. Then nobody else
    /// can have put the socket there, or put another in its place.
    pub(crate) fn ours(found: &Metadata, me: u32, folder: bool) -> bool {
        let kind = if folder {
            found.is_dir() && found.mode() & 0o077 == 0
        } else {
            found.file_type().is_socket()
        };
        let mine = found.uid() == me;
        if !(kind && mine) {
            // Without the path, which has the user's name in it on some systems.
            eprintln!(
                "deskpost-mcp: the place where Deskpost listens belongs to someone else or is open to others, so nothing was sent there."
            );
        }
        kind && mine
    }

    /// The id of the user that runs the helper: the owner of a pipe it just
    /// made, which leaves nothing behind.
    pub(crate) fn own() -> io::Result<u32> {
        let (read, _write) = io::pipe()?;
        Ok(File::from(OwnedFd::from(read)).metadata()?.uid())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// A connection with one call that has left and waits for its
        /// answer, and Deskpost's end of it.
        fn with_one_waiting(id: &Value) -> (Link, UnixStream) {
            let (stream, theirs) = UnixStream::pair().expect("makes the pair");
            let (id, now, sent) = (id.clone(), false, true);
            let calls = vec![Call { id, now, sent }];
            let waiting = Arc::new(Mutex::new(Waiting { open: true, calls }));
            (Link { stream, waiting }, theirs)
        }

        fn sent(link: &Link) -> Vec<bool> {
            let waiting = lock(&link.waiting);
            waiting.calls.iter().map(|call| call.sent).collect()
        }

        /// An agent may not use an id again while its first call waits, but
        /// one that does gets an answer for each: the sender marks its own
        /// call as sent, not the first that has the id.
        #[test]
        fn a_call_with_an_id_that_still_waits_is_its_senders_own() {
            let id = json!(7);
            let (link, _theirs) = with_one_waiting(&id);
            assert_eq!(link.relays(&id, false, "{}"), Relayed::Yes);
            // Both wait for the thread that reads: each gets its answer, or
            // the refusal at the end of the connection.
            assert_eq!(sent(&link), [true, true]);
        }

        /// And when the line does not leave, it takes back its own call:
        /// the one that left before still waits for its answer.
        #[test]
        fn a_call_that_did_not_leave_takes_back_only_itself() {
            let id = json!(7);
            let (link, theirs) = with_one_waiting(&id);
            drop(theirs);
            assert_eq!(link.relays(&id, false, "{}"), Relayed::No);
            assert_eq!(sent(&link), [true]);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs::{self, Permissions};
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::os::unix::net::UnixListener;

    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::{Duration, Instant};

    #[cfg(target_os = "linux")]
    use super::link::near_under;
    use super::link::{ours, own, said};
    use super::shaped;
    #[cfg(target_os = "linux")]
    use super::wire;

    #[cfg(target_os = "linux")]
    #[test]
    fn it_looks_where_it_was_told_then_where_the_system_and_the_app_have_the_folder() {
        let temporary = Path::new("/tmp");
        let system = PathBuf::from("/run/user/1000/deskpost-agents");
        let shared = PathBuf::from("/tmp/deskpost-agents-1000");
        let near = |told: Option<&str>| {
            let told = wire::folder_under(told.map(str::as_ref), temporary, 1000);
            near_under(told, temporary, 1000)
        };
        let told = PathBuf::from("/elsewhere/deskpost-agents");

        assert_eq!(
            near(Some("/elsewhere")),
            [told, system.clone(), shared.clone()]
        );
        // Told of none, or of one that is no whole path.
        for told in [None, Some(""), Some("run/user/1000")] {
            assert_eq!(near(told), [system.clone(), shared.clone()], "{told:?}");
        }
    }

    /// As a Mac is asked for the user's own temporary folder.
    #[test]
    fn a_program_of_the_system_is_asked_for_a_folder_and_not_waited_for_long() {
        let shell = |script: &str| {
            let mut command = Command::new("/bin/sh");
            command.args(["-c", script]);
            command
        };
        let long = Duration::from_secs(20);
        let folder = PathBuf::from("/var/folders/zz/T/");

        let told = said(&mut shell("echo /var/folders/zz/T/"), long);
        assert_eq!(told.as_ref(), Some(&folder));
        assert_eq!(folder.join("a"), Path::new("/var/folders/zz/T/a"));
        // Nothing of the helper's environment is there, so no key.
        let mut with_key = shell("echo /$DESKPOST_AGENT_KEY");
        with_key.env("DESKPOST_AGENT_KEY", "a-key");
        assert_eq!(said(&mut with_key, long), Some("/".into()));
        // Not a folder's whole path, or not said well.
        for script in [
            "echo relative/T",
            "echo",
            "echo /a; exit 1",
            "printf '/a\\0b'",
        ] {
            assert_eq!(said(&mut shell(script), long), None, "{script}");
        }
        assert_eq!(said(&mut Command::new("/no/such/program"), long), None);
        // Too slow: it is stopped.
        let started = Instant::now();
        let slow = said(&mut shell("sleep 30; echo /a"), Duration::from_millis(200));
        assert_eq!(slow, None);
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn the_helper_knows_which_user_runs_it() {
        let made = tempfile::NamedTempFile::new().unwrap();

        assert_eq!(own().unwrap(), made.as_file().metadata().unwrap().uid());
    }

    #[test]
    fn only_a_closed_folder_and_a_socket_of_the_same_user_get_the_key() {
        let place = tempfile::tempdir().unwrap();
        let folder = place.path().join("agents");
        fs::create_dir(&folder).unwrap();
        let socket = folder.join("agents.sock");
        let _listener = UnixListener::bind(&socket).unwrap();
        let file = folder.join("file");
        fs::write(&file, "").unwrap();
        let me = own().unwrap();
        let other = me + 1;
        let found = |path| fs::symlink_metadata(path).unwrap();

        fs::set_permissions(&folder, Permissions::from_mode(0o700)).unwrap();
        assert!(ours(&found(&folder), me, true));
        assert!(ours(&found(&socket), me, false));
        // Of another user.
        assert!(!ours(&found(&folder), other, true));
        assert!(!ours(&found(&socket), other, false));
        // Not what it has to be.
        assert!(!ours(&found(&socket), me, true));
        assert!(!ours(&found(&folder), me, false));
        assert!(!ours(&found(&file), me, false));
        // Open to others, in any way.
        for mode in [0o710, 0o701, 0o740, 0o704, 0o720, 0o702, 0o777] {
            fs::set_permissions(&folder, Permissions::from_mode(mode)).unwrap();
            assert!(!ours(&found(&folder), me, true), "{mode:o}");
        }
    }

    #[test]
    fn a_key_is_one_short_line_of_visible_characters() {
        let key = format!("deskpost_agent_{}", "0123456789abcdef".repeat(4));
        assert!(shaped(&key));
        for not in ["", " ", "a b", "a\nb", "a\"\u{7f}", "é", &"a".repeat(129)] {
            assert!(!shaped(not), "{not:?}");
        }
    }
}
