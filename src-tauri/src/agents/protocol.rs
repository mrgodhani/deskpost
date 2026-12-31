//! What is said on a connection from the helper that an agent started.
//!
//! First three lines of JSON, one after the other:
//!
//! 1. Sortwren says its version: `{"sortwren":"1.2.3"}`. A helper of another
//!    version sends nothing more.
//! 2. The helper says its agent's key: `{"key":"sortwren_agent_…"}`.
//! 3. Sortwren says `{"welcome":true}`, or `{"refused":"…"}` with the words
//!    for the agent, and then closes.
//!
//! An error of the protocol says nothing back of what the client sent: see
//! [`Plain`].
//!
//! From there on it is the Model Context Protocol with tools only, through
//! the `rmcp` library: `server/discover` and requests that carry their own
//! version (2026-07-28), or `initialize` (2025-11-25 and earlier). Every
//! call of a tool goes through the gate with the connection's key, so a key
//! that was replaced or an agent that was paused is refused at its next call.

use std::sync::{Arc, Weak};
use std::time::Duration;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, CustomRequest,
    CustomResult, ErrorCode, Implementation, JsonRpcMessage, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool, ToolAnnotations,
};
use rmcp::service::{RequestContext, RxJsonRpcMessage, TxJsonRpcMessage};
use rmcp::transport::Transport;
use rmcp::transport::async_rw::AsyncRwTransport;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use serde::Deserialize;
use serde_json::{Value, json};
use sortwren_core::model::{AgentId, AgentKey};
use tokio::io::{
    AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader, ReadHalf,
    WriteHalf,
};

use super::gate::{Admitted, Refused, WAITING, Way};
use super::tools::{self, Offer};
use crate::state::{Core, Event};

/// The version a helper has to have. They come in one package.
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How long a connection may take to say its key.
pub(crate) const KEY_WAIT: Duration = Duration::from_secs(5);

/// The longest line that can hold a key, in bytes.
const KEY_LINE: u64 = 256;

/// The longest line a connection may send, in bytes. It is the longest the
/// helper passes on (`LONGEST_LINE` in `bin/sortwren-mcp.rs`). A longer one
/// is not kept: its request gets an error of the protocol.
pub(crate) const LONGEST_LINE: usize = 4 << 20;

/// How many calls one connection may have under way: as many as one agent
/// can have, the one that is answered and those that wait.
const UNDER_WAY: usize = WAITING + 1;

/// How long an answer has to leave before the connections end, when a call
/// found damage noted.
const LAST_WORDS: Duration = Duration::from_millis(100);

#[derive(Deserialize)]
struct Hello {
    key: String,
}

/// A connection whose key is an agent's, before anything else was said.
pub(crate) struct Known<S> {
    session: Session,
    agent: AgentId,
    /// No call of the agent was accepted before this connection.
    first_contact: bool,
    read: BufReader<ReadHalf<S>>,
    write: WriteHalf<S>,
}

/// Says the version and hears the key. `None` when the key is not let in:
/// that is said, and the connection is closed by then. Whoever gets a
/// [`Known`] says the third line, with `serve` or `turn_away`. `way` is the
/// listener's that accepted the connection: once it is shut, nothing is
/// answered here any more.
pub(crate) async fn greet<S>(core: Weak<Core>, stream: S, way: Way) -> Option<Known<S>>
where
    S: AsyncRead + AsyncWrite + Send + 'static,
{
    let (read, mut write) = tokio::io::split(stream);
    let mut read = BufReader::new(read);
    say(&mut write, &json!({ "sortwren": VERSION })).await?;
    let mut line = String::new();
    let mut first = (&mut read).take(KEY_LINE);
    let heard = tokio::time::timeout(KEY_WAIT, first.read_line(&mut line)).await;
    let hello = match heard {
        Ok(Ok(_)) => serde_json::from_str::<Hello>(&line).ok(),
        _ => None,
    };
    drop(line);
    // Whoever says something else gets no word: it is not the helper.
    let key = AgentKey(hello?.key);
    let calls = Arc::new(tokio::sync::Semaphore::new(UNDER_WAY));
    let session = Session {
        core,
        key,
        way,
        calls,
    };
    match session.admitted().await {
        Ok(admitted) => Some(Known {
            session,
            agent: admitted.agent,
            first_contact: admitted.never_used,
            read,
            write,
        }),
        Err(refused) => {
            turn_away(&mut write, refused).await;
            None
        }
    }
}

/// Says why a connection is not let in, and closes it.
async fn turn_away(write: &mut (impl AsyncWrite + Unpin), refused: Refused) {
    let refused = json!({ "refused": refused.text() });
    if say(write, &refused).await.is_some() {
        let _ = write.shutdown().await;
    }
}

async fn say(write: &mut (impl AsyncWrite + Unpin), words: &Value) -> Option<()> {
    let line = format!("{words}\n");
    write.write_all(line.as_bytes()).await.ok()?;
    write.flush().await.ok()
}

impl<S> Known<S>
where
    S: AsyncRead + AsyncWrite + Send + 'static,
{
    /// Says that it is let in, and answers until the other side closes,
    /// until the agent is paused or removed or its key replaced, or until
    /// this is dropped. For that long the agent is in use.
    pub(crate) async fn serve(mut self) {
        let Ok(core) = self.session.core() else {
            return turn_away(&mut self.write, Refused::NotOpen).await;
        };
        let mut here = core.agent_is_here(self.agent);
        // Once more, now that the connection is noted: whoever pauses the
        // agent in this moment ends the connections that are noted.
        if let Err(refused) = self.session.admitted().await {
            return turn_away(&mut self.write, refused).await;
        }
        if say(&mut self.write, &json!({ "welcome": true }))
            .await
            .is_none()
        {
            return;
        }
        if self.first_contact {
            core.emit(Event::AgentContact(self.agent));
        }
        // The mail is not kept open for a connection.
        drop(core);
        let lines =
            AsyncRwTransport::new_server(self.read, self.write).with_max_line_length(LONGEST_LINE);
        let (session, away) = (self.session, here.sent_away());
        let served = async {
            // A client of the earlier way is waited for here until it has
            // said `initialize`.
            if let Ok(running) = session.serve(Plain(lines)).await {
                let _ = running.waiting().await;
            }
        };
        // Sent away, it is dropped: nothing more is read, the calls under
        // way are told that they were taken back, and the stream closes.
        tokio::select! {
            () = served => {}
            () = away => {}
        }
    }

    /// Says that there is no room for one more connection, and closes.
    pub(crate) async fn turn_away(mut self) {
        turn_away(&mut self.write, Refused::Full).await;
    }
}

/// What carries the lines of a connection, with one change: an error that
/// leaves has no `data`. The library puts there what it could not read, in
/// the words of the client: arguments that are no object, a version it does
/// not know. Every error of Sortwren's own is a fixed text without `data`.
/// Only the list of the versions that are supported stays, which a client
/// needs to choose one, and which is the library's own.
struct Plain<T>(T);

impl<T: Transport<RoleServer>> Transport<RoleServer> for Plain<T> {
    type Error = T::Error;

    fn send(
        &mut self,
        mut item: TxJsonRpcMessage<RoleServer>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
        if let JsonRpcMessage::Error(said) = &mut item {
            plain(&mut said.error);
        }
        self.0.send(item)
    }

    fn receive(&mut self) -> impl Future<Output = Option<RxJsonRpcMessage<RoleServer>>> + Send {
        self.0.receive()
    }

    fn close(&mut self) -> impl Future<Output = Result<(), Self::Error>> + Send {
        self.0.close()
    }
}

fn plain(error: &mut ErrorData) {
    let supported = match &mut error.data {
        Some(Value::Object(data)) if error.code == ErrorCode::UNSUPPORTED_PROTOCOL_VERSION => {
            data.remove("supported")
        }
        _ => None,
    };
    error.data = supported.map(|supported| json!({ "supported": supported }));
}

/// One connection of an agent's helper.
struct Session {
    core: Weak<Core>,
    key: AgentKey,
    /// How the connection came in.
    way: Way,
    /// A place for each call that is under way on this connection. A call
    /// keeps its place until its work has ended, also when the client took
    /// it back meanwhile.
    calls: Arc<tokio::sync::Semaphore>,
}

impl Session {
    fn core(&self) -> Result<Arc<Core>, Refused> {
        self.core.upgrade().ok_or(Refused::NotOpen)
    }

    /// The gate's first step, for a connection that named no tool yet.
    async fn admitted(&self) -> Result<Admitted, Refused> {
        let (core, key, way) = (self.core()?, self.key.clone(), self.way.clone());
        let asked = tokio::task::spawn_blocking(move || {
            let admitted = core.admits(&key, &way, &[]);
            (core, admitted)
        });
        let Ok((core, admitted)) = asked.await else {
            return Err(Refused::Failed);
        };
        leave_if_damaged(core, admitted.as_ref().err().copied());
        admitted
    }

    async fn call(&self, offer: &'static Offer, request: CallToolRequestParams) -> CallToolResult {
        let arguments = request.arguments.unwrap_or_default();
        // One call more than an agent can have under way is refused here,
        // before anything is read for it.
        let Ok(place) = self.calls.clone().try_acquire_owned() else {
            return in_words(Refused::Busy);
        };
        let answer = match self.core() {
            Ok(core) => {
                let calls = core.agent_calls(&self.key, &self.way, offer, &arguments, place);
                let answer = calls.await;
                leave_if_damaged(core, answer.as_ref().err().copied());
                answer
            }
            Err(refused) => Err(refused),
        };
        match answer {
            Ok(answer) => CallToolResult::structured(answer),
            Err(refused) => in_words(refused),
        }
    }
}

fn in_words(refused: Refused) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(refused.text())])
}

/// Damage is noted without an event, so a call is what finds it. The agent
/// is told, and then nothing listens until the person has opened Sortwren
/// and the file was looked at.
fn leave_if_damaged(core: Arc<Core>, refused: Option<Refused>) {
    if refused == Some(Refused::Damaged) {
        tokio::spawn(async move {
            tokio::time::sleep(LAST_WORDS).await;
            core.turn_agents_away();
        });
    }
}

fn tool(offer: &Offer) -> Tool {
    let hints = ToolAnnotations::new()
        .read_only(offer.hints.read_only)
        .destructive(offer.hints.destructive)
        .idempotent(offer.hints.idempotent)
        .open_world(offer.hints.open_world);
    Tool::new(offer.name, offer.description(), offer.arguments()).with_annotations(hints)
}

impl ServerHandler for Session {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("sortwren", VERSION))
            .with_instructions(tools::instructions())
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(
            tools::OFFERS.iter().map(tool).collect(),
        ))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        tools::offer(name).map(tool)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let Some(offer) = tools::offer(&request.name) else {
            return Err(ErrorData::invalid_params(
                "Sortwren has no such tool.",
                None,
            ));
        };
        tokio::select! {
            answer = self.call(offer, request) => Ok(answer.into()),
            // The client took the call back, or the connection is over. A
            // call that waits for its turn gives its place up. Work that
            // has begun runs to its end and is listed, and keeps its place
            // until then. Only its answer is not sent.
            () = context.ct.cancelled() => {
                let back = "The call was taken back.";
                Err(ErrorData::new(ErrorCode::INVALID_REQUEST, back, None))
            }
        }
    }

    /// Without the name of the method, which the library would say back.
    async fn on_custom_request(
        &self,
        _: CustomRequest,
        _: RequestContext<RoleServer>,
    ) -> Result<CustomResult, ErrorData> {
        let none = "Sortwren has no such method.";
        Err(ErrorData::new(ErrorCode::METHOD_NOT_FOUND, none, None))
    }
}
