//! The first step every call of an agent passes, outside any transaction:
//! the key is shaped like one, the listener that the connection came
//! through still listens, agent access is on, the key is known, the agent is
//! not paused, no damage to the mail file is noted, and every id in the call
//! is of this mailbox. What is not shaped like a key is refused
//! before the mail file is asked anything. What is refused here leaves no
//! entry in the list of what agents did.
//!
//! Then one call at a time for each agent, over all its connections, and the
//! first step once more for a call that waited. The store checks the rest:
//! the level in each account, the conversations and the limits.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, Weak};

use deskpost_core::model::{AgentId, AgentKey, AgentRefused, AgentStop, AppError};
use serde_json::{Map, Value};
use tokio::sync::{OwnedMutexGuard, OwnedSemaphorePermit, watch};

use super::tools::{Offer, Wrong, given};
use crate::state::{Core, Event, lock, now};

/// How many calls of one agent may wait for the one that is being answered.
pub(crate) const WAITING: usize = 8;

/// Why a call got no further. Each has one text, and none of them says
/// anything of the mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refused {
    /// Agent access was turned off, the mail is closed, or the listener
    /// that the connection came through has stopped.
    NotOpen,
    /// The key is not one of an agent.
    NoKey,
    /// The agent is paused, or went while its call waited.
    NoAccess,
    /// Damage to the mail file is noted.
    Damaged,
    /// An id is of another mailbox, as before "Erase everything", or is no id.
    Id,
    /// Eight calls of this agent wait already.
    Busy,
    /// As many connections with a key are open as the listener keeps.
    Full,
    /// The agent may not read in any account.
    NoAccount,
    /// The store failed. Its own words are for the person at the window.
    Failed,
    /// An argument is not what the tool takes.
    Argument(Wrong),
    /// A search that the store refused.
    Search(AgentRefused),
    /// A read that the store refused.
    Read(AgentRefused),
    /// A change that the store refused.
    Change(AgentRefused),
    /// The taking back of a change that the store refused.
    Undo(AgentRefused),
    /// A draft that the store did not write.
    Draft(AgentRefused),
    /// A change of a draft that the store refused.
    ChangeDraft(AgentRefused),
}

/// When a limit accepts work again, in words.
fn again(stop: AgentStop, work: &str, doing: &str) -> String {
    match stop {
        AgentStop::Until { at } => format!(
            "This agent has {work} as much as Deskpost allows in 10 minutes. {doing} is possible again at {}.",
            given::time(at)
        ),
        AgentStop::Review => {
            "Deskpost has stopped this agent until the person has opened the list of what agents did, in Settings, Agents.".into()
        }
    }
}

impl Refused {
    pub(crate) fn text(self) -> String {
        let fixed = match self {
            Self::NotOpen => {
                "Deskpost is not open, or agent access is off in Settings, Agents. Open Deskpost, check the setting, then ask again."
            }
            Self::NoKey | Self::NoAccess => {
                "This agent has no access. The person can check Settings, Agents in Deskpost."
            }
            Self::Damaged => "Deskpost has a problem with its mail file. Open Deskpost.",
            // One text for an id that names nothing, whatever the reason.
            Self::Id
            | Self::Read(AgentRefused::Conversation)
            | Self::Change(AgentRefused::Conversation)
            | Self::Draft(AgentRefused::Conversation) => {
                "No conversation with this id is available to this agent."
            }
            Self::Busy => {
                "Deskpost is still answering earlier calls of this agent. Wait for their answers, then ask again."
            }
            Self::Full => {
                "Too many agents are connected to Deskpost. Close one that is not in use, then ask again."
            }
            Self::NoAccount => {
                "This agent may not read mail in any account. The person can change that in Settings, Agents in Deskpost."
            }
            Self::Argument(wrong) => wrong.text(),
            // An account that does not exist is answered the same.
            Self::Search(AgentRefused::Access) => {
                "This agent may not read mail in this account. `accounts` lists those it may use. The person can change that in Settings, Agents in Deskpost."
            }
            Self::Search(AgentRefused::QueryTooLong) => {
                "This search is too long. A search takes at most 24 words of at most 100 characters each, and 4,096 characters in all. Nothing was searched."
            }
            Self::Search(AgentRefused::Stopped(stop)) => {
                return again(stop, "searched", "Searching");
            }
            Self::Read(AgentRefused::Stopped(stop)) => {
                return again(stop, "read", "Reading");
            }
            Self::Change(AgentRefused::TooMany) => {
                "A change takes 1 to 50 conversations. Nothing was changed."
            }
            Self::Change(AgentRefused::Access) => {
                "This agent may read these conversations but not change them, in at least one of their accounts. `accounts` lists what it may do in each. The person can change that in Settings, Agents in Deskpost."
            }
            Self::Change(AgentRefused::Category) => Wrong::Category.text(),
            Self::Change(AgentRefused::SnoozePassed) => {
                "`until` has to be a time that is still to come."
            }
            Self::Change(AgentRefused::NotInInbox) => {
                "Only conversations in the inbox can be snoozed, and none of these is there."
            }
            // No limit holds an undo back.
            Self::Change(AgentRefused::Stopped(stop)) => {
                return again(stop, "changed", "Changing");
            }
            // One text for a change that never was, is another agent's or
            // the person's own, or has left the list.
            Self::Undo(AgentRefused::Change) => {
                "This agent made no change with this id that can be taken back."
            }
            Self::Undo(AgentRefused::Access) => {
                "This agent may no longer change mail in an account of that change. The person can change that in Settings, Agents in Deskpost."
            }
            Self::Undo(AgentRefused::TooOld) => {
                "A change can be taken back for 24 hours. This one is older."
            }
            Self::Undo(AgentRefused::NothingToPutBack) => {
                "Nothing of this change can be put back: it was taken back already, or the mail has changed again since."
            }
            // An account that does not exist is answered the same.
            Self::Draft(AgentRefused::Access) => {
                "This agent may not write drafts in this account. `accounts` lists what it may do in each. The person can change that in Settings, Agents in Deskpost."
            }
            // Said only of a conversation the agent may read.
            Self::Draft(AgentRefused::OtherAccount) => {
                "A reply is written in the account that holds the conversation. This one is in another account."
            }
            Self::Draft(AgentRefused::Forward) => Wrong::Kind.text(),
            Self::Draft(AgentRefused::NoSource) => {
                "A reply needs `conversation`: the id of the conversation to answer."
            }
            Self::Draft(AgentRefused::NewWithSource) => {
                "`conversation` goes with a reply only. A new message answers nothing."
            }
            Self::Draft(AgentRefused::ReplyFields)
            | Self::ChangeDraft(AgentRefused::ReplyFields) => {
                "`to`, `cc` and `subject` are for a new message only. Deskpost works out who a reply goes to and its subject."
            }
            // Writing and changing count as one.
            Self::Draft(AgentRefused::Stopped(stop))
            | Self::ChangeDraft(AgentRefused::Stopped(stop)) => {
                return match stop {
                    AgentStop::Until { at } => format!(
                        "This agent has written or changed as many drafts as Deskpost allows in 10 minutes. The next is possible at {}.",
                        given::time(at)
                    ),
                    AgentStop::Review => again(stop, "", ""),
                };
            }
            // One text for a draft that never was, is gone, is the person's
            // own or another agent's.
            Self::ChangeDraft(AgentRefused::Draft) => {
                "This agent wrote no draft with this id that it can change."
            }
            Self::ChangeDraft(AgentRefused::Access) => {
                "This agent may no longer write drafts in the account of this draft. The person can change that in Settings, Agents in Deskpost."
            }
            Self::ChangeDraft(AgentRefused::Opened) => "The person has opened this draft.",
            Self::ChangeDraft(AgentRefused::DraftChanged) => {
                "This draft is not as this agent last got it. `version` has to be the one from the last answer about this draft."
            }
            Self::ChangeDraft(AgentRefused::Conversation) => {
                "The conversation this draft answers is no longer available to this agent."
            }
            // The store has no other refusal for any of the six.
            Self::Failed
            | Self::Search(_)
            | Self::Read(_)
            | Self::Change(_)
            | Self::Undo(_)
            | Self::Draft(_)
            | Self::ChangeDraft(_) => {
                "Deskpost could not do this. Ask again. If it goes on, the person can open Deskpost to see why."
            }
        };
        fixed.to_owned()
    }
}

/// What kind of thing an id names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Account,
    Category,
    Conversation,
    Message,
    /// Where the next page of a search begins. It is of one mailbox too.
    Cursor,
    /// A change an agent made, for `undo`.
    Change,
    /// A draft an agent wrote, for `change_draft`.
    Draft,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Self::Account => "acc",
            Self::Category => "cat",
            Self::Conversation => "con",
            Self::Message => "msg",
            Self::Cursor => "cur",
            Self::Change => "chg",
            Self::Draft => "dft",
        }
    }

    /// An id as an agent gets it. It carries the mark of the mailbox, so one
    /// from before "Erase everything" or "Start over" names nothing.
    pub(crate) fn id(self, mark: &str, own: impl std::fmt::Display) -> String {
        format!("{}_{mark}_{own}", self.word())
    }

    /// Deskpost's own id in one an agent sent, if it is of this kind and of
    /// this mailbox.
    pub(crate) fn own<'a>(self, mark: &str, id: &'a str) -> Option<&'a str> {
        let rest = id.strip_prefix(self.word())?.strip_prefix('_')?;
        rest.strip_prefix(mark)?.strip_prefix('_')
    }
}

/// The mark an id carries: what stands between its kind and Deskpost's own
/// id.
fn mark_of(id: &str) -> Option<&str> {
    let mut parts = id.splitn(3, '_');
    let (_kind, mark, _own) = (parts.next()?, parts.next()?, parts.next()?);
    Some(mark)
}

/// The way a connection came in. It is open for as long as the listener
/// that accepted the connection listens, and never again once that one has
/// stopped: for the switch, the install of an update, closing, erasing or
/// noted damage. A connection that no listener accepted, as in a test, has
/// one that nobody shuts.
#[derive(Debug, Clone, Default)]
pub(crate) struct Way {
    shut: Arc<AtomicBool>,
}

impl Way {
    /// From here on the first step refuses every call that came this way.
    pub(crate) fn shut(&self) {
        self.shut.store(true, Ordering::SeqCst);
    }

    pub(crate) fn is_shut(&self) -> bool {
        self.shut.load(Ordering::SeqCst)
    }
}

/// A call that passed the first step.
#[derive(Debug, Clone)]
pub(crate) struct Admitted {
    pub agent: AgentId,
    /// The mark of the mailbox at that moment. The store compares it again
    /// where it reads or writes.
    pub mark: String,
    /// No call of this agent was accepted before.
    pub never_used: bool,
}

/// The calls of one agent, one after the other.
#[derive(Debug, Default)]
struct Line {
    turn: Arc<tokio::sync::Mutex<()>>,
    waiting: Mutex<usize>,
}

/// A place among those that wait. Given back also when the call ends while
/// it waits, as when its connection is closed.
struct Place(Arc<Line>);

impl Place {
    fn take(line: &Arc<Line>) -> Option<Self> {
        let mut waiting = lock(&line.waiting);
        if *waiting >= WAITING {
            return None;
        }
        *waiting += 1;
        Some(Self(line.clone()))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        *lock(&self.0.waiting) -= 1;
    }
}

/// The connections of one agent that are open now.
struct Present {
    open: usize,
    /// Tells each of them to end.
    leave: watch::Sender<()>,
}

/// One open connection of an agent, for as long as this is kept. With the
/// first of them the agent is in use, and after the last it is not; the
/// window is told both.
pub(crate) struct Here {
    core: Weak<Core>,
    agent: AgentId,
    leave: watch::Receiver<()>,
}

impl Here {
    /// Waits until the agent's connections are to end: it was paused or
    /// removed, or its key was replaced.
    pub(crate) async fn sent_away(&mut self) {
        if self.leave.changed().await.is_err() {
            // The mail is gone from memory, and with it whoever could say
            // so. The connection has every call refused until it ends.
            std::future::pending::<()>().await;
        }
    }
}

impl Drop for Here {
    fn drop(&mut self) {
        let Some(core) = self.core.upgrade() else {
            return;
        };
        let last = {
            let mut present = lock(&core.gate.present);
            let open = present.get_mut(&self.agent).map(|present| {
                present.open = present.open.saturating_sub(1);
                present.open
            });
            if open == Some(0) {
                present.remove(&self.agent);
            }
            open == Some(0)
        };
        if last {
            core.emit(Event::AgentsChanged);
        }
    }
}

/// What `Core` keeps for agents' calls. Nothing of it is stored.
#[derive(Default)]
pub(crate) struct Gate {
    lines: Mutex<HashMap<AgentId, Arc<Line>>>,
    present: Mutex<HashMap<AgentId, Present>>,
    /// How often a key was shown that no agent has, since the start.
    without_key: AtomicU32,
    /// What a test does between the two writes of a search or a read.
    #[cfg(test)]
    pub(crate) between_writes: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Gate {
    /// Waits until no other call of this agent is being answered. `None` if
    /// eight wait already.
    pub(crate) async fn turn(&self, agent: AgentId) -> Option<OwnedMutexGuard<()>> {
        let line = lock(&self.lines).entry(agent).or_default().clone();
        if let Ok(turn) = line.turn.clone().try_lock_owned() {
            return Some(turn);
        }
        let place = Place::take(&line)?;
        let turn = line.turn.clone().lock_owned().await;
        drop(place);
        Some(turn)
    }

    /// Runs once, before the second write of the next search or read.
    #[cfg(test)]
    pub(crate) fn between_writes(&self) {
        if let Some(hook) = lock(&self.between_writes).take() {
            hook();
        }
    }

    /// How many calls of this agent wait for their turn now.
    #[cfg(test)]
    pub(crate) fn waiting(&self, agent: AgentId) -> usize {
        let line = lock(&self.lines).get(&agent).cloned();
        line.map_or(0, |line| *lock(&line.waiting))
    }

    /// How many connections and calls were refused for want of a valid key
    /// since Deskpost started.
    pub(crate) fn refused_without_key(&self) -> u32 {
        self.without_key.load(Ordering::SeqCst)
    }

    /// Whether a connection with this agent's key is open now.
    pub(crate) fn in_use(&self, agent: AgentId) -> bool {
        lock(&self.present).contains_key(&agent)
    }

    /// Ends every connection of this agent. Work that has begun runs to its
    /// end and is listed, and only its answer is not sent.
    pub(crate) fn sends_away(&self, agent: AgentId) {
        if let Some(present) = lock(&self.present).get(&agent) {
            present.leave.send_replace(());
        }
    }
}

impl Core {
    /// Notes a connection of this agent that was let in, until what is
    /// returned is dropped.
    pub(crate) fn agent_is_here(self: &Arc<Self>, agent: AgentId) -> Here {
        let (first, leave) = {
            let mut present = lock(&self.gate.present);
            let first = !present.contains_key(&agent);
            let present = present.entry(agent).or_insert_with(|| Present {
                open: 0,
                leave: watch::Sender::new(()),
            });
            present.open += 1;
            (first, present.leave.subscribe())
        };
        if first {
            self.emit(Event::AgentsChanged);
        }
        Here {
            core: Arc::downgrade(self),
            agent,
            leave,
        }
    }

    /// The first step of the gate. It reads, and it changes nothing but the
    /// count of keys that no agent has.
    pub(crate) fn admits(
        &self,
        key: &AgentKey,
        way: &Way,
        ids: &[String],
    ) -> Result<Admitted, Refused> {
        // Before the first read: what is not shaped like a key is no
        // agent's, whatever the mail file says.
        if !key.well_formed() {
            self.gate.without_key.fetch_add(1, Ordering::SeqCst);
            return Err(Refused::NoKey);
        }
        // The listener has stopped, whatever the stored switch says: it
        // stays on while an update is installed. A call that was read
        // before the connection ended gets no further than this.
        if way.is_shut() {
            return Err(Refused::NotOpen);
        }
        // A file with damage may refuse every read. That is said as what it
        // is, whichever read met it.
        let closed = |_: AppError| {
            if self.store.damage_noted() {
                Refused::Damaged
            } else {
                Refused::NotOpen
            }
        };
        if !self.store.agents_allowed().map_err(closed)? {
            return Err(Refused::NotOpen);
        }
        let Some(agent) = self.store.agent_for_key(&key.0).map_err(closed)? else {
            self.gate.without_key.fetch_add(1, Ordering::SeqCst);
            return Err(Refused::NoKey);
        };
        if agent.paused {
            return Err(Refused::NoAccess);
        }
        if self.store.damage_noted() {
            return Err(Refused::Damaged);
        }
        let mark = self.store.mailbox_mark().map_err(closed)?;
        if ids.iter().any(|id| mark_of(id) != Some(mark.as_str())) {
            return Err(Refused::Id);
        }
        Ok(Admitted {
            agent: agent.id,
            mark,
            never_used: agent.last_used_at.is_none(),
        })
    }

    /// Answers one call of a tool: the first step, the agent's turn, the
    /// first step again, since access may have changed while it waited, and
    /// then the work. `way` is how the call's connection came in.
    ///
    /// `place` is the call's place among those its connection has under way.
    /// It goes along with whatever runs aside, so it is given back when that
    /// has ended, and not when the client takes the call back. While the
    /// call only waits for its turn nothing runs, and taking it back gives
    /// the place up at once.
    pub(crate) async fn agent_calls(
        self: &Arc<Self>,
        key: &AgentKey,
        way: &Way,
        offer: &'static Offer,
        arguments: &Map<String, Value>,
        place: OwnedSemaphorePermit,
    ) -> Result<Value, Refused> {
        // Asked first, and judged only after the key.
        let ids = offer.ids_in(arguments);
        let named = ids.clone().unwrap_or_default();
        let came = way.clone();
        let first = self.aside(key, move |core, key| {
            let admitted = core.admits(key, &came, &named)?;
            Ok((admitted.agent, place))
        });
        let (agent, place) = first.await?;
        let ids = ids.ok_or(Refused::Id)?;
        let Some(turn) = self.gate.turn(agent).await else {
            return Err(Refused::Busy);
        };
        let (arguments, came) = (arguments.clone(), way.clone());
        let answer = self.aside(key, move |core, key| {
            // The turn ends with the work, also when nobody waits for the
            // answer any more. The place comes back just before it.
            let (_turn, _place) = (turn, place);
            let call = core.admits(key, &came, &ids)?;
            // The agent went in this moment.
            let gone = |_: AppError| Refused::NoAccess;
            core.store.agent_used(call.agent, now()).map_err(gone)?;
            let answer = offer.answer(core, &call, &arguments);
            // After the work and its entry: the window may load the list of
            // what agents did, and when each was last used.
            core.emit(Event::AgentActivity);
            answer
        });
        answer.await
    }

    /// Runs what may wait for the database on a thread that may wait. It runs
    /// to its end also when the connection that asked is closed meanwhile.
    async fn aside<T: Send + 'static>(
        self: &Arc<Self>,
        key: &AgentKey,
        work: impl FnOnce(&Core, &AgentKey) -> Result<T, Refused> + Send + 'static,
    ) -> Result<T, Refused> {
        let (core, key) = (self.clone(), key.clone());
        let done = tokio::task::spawn_blocking(move || work(&core, &key));
        done.await.unwrap_or(Err(Refused::Failed))
    }
}
