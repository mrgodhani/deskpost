//! Everything the app does, without the window: the commands, the background
//! work and the tests all go through `Core`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

use sortwren_ai::Prepared;
use sortwren_core::Store;
use sortwren_core::model::{
    AccountId, AgentDraftChange, AgentDrafted, AgentId, AgentNewDraft, AppError, MessageId, Millis,
    SyncPhase, SyncState, ThreadId, UpdatePlace,
};
use tauri::async_runtime::JoinHandle;
use tokio::sync::Notify;

#[cfg(any(unix, test))]
use crate::agents::gate::Gate;
use crate::agents::listener::{Door, Place};
use crate::agents::marking::{self, Marker};
use crate::outbox;
use crate::sync::{self, Worker};
use crate::vault::Vault;

/// What the background work tells the window.
#[derive(Debug, Clone)]
pub enum Event {
    MailChanged,
    OutboxChanged,
    /// An agent wrote or changed a draft.
    DraftsChanged,
    /// A connection was let in with the key of an agent that no call was
    /// accepted from before: the agent the user just added has reached
    /// Sortwren.
    #[cfg(any(unix, test))]
    AgentContact(AgentId),
    /// An agent has a connection open now that had none, or none any more.
    #[cfg(any(unix, test))]
    AgentsChanged,
    /// A call of an agent was answered. What it did is listed by now, and
    /// the time of the agent's last use is new.
    #[cfg(any(unix, test))]
    AgentActivity,
    Sync(SyncState),
    /// New conversations worth a notification.
    NewMail(Vec<ThreadId>),
    /// Something failed that no command is waiting for.
    Notice(String),
}

/// An AI request that has been put together but not sent.
pub(crate) struct Request {
    pub prepared: Prepared,
    pub account_id: AccountId,
    /// The subject of the conversation or the new message, for the log.
    pub subject: String,
}

pub struct Core {
    pub store: Store,
    pub vault: Vault,
    emit: Box<dyn Fn(Event) + Send + Sync>,
    pub(crate) states: Mutex<BTreeMap<AccountId, SyncState>>,
    pub(crate) workers: Mutex<HashMap<AccountId, Worker>>,
    /// Requests waiting for the user's answer, by token.
    pub(crate) previews: Mutex<HashMap<String, Request>>,
    /// Messages whose remote images the user chose to load since start-up, and
    /// the addresses of those images.
    pub(crate) remote_allowed: Mutex<HashMap<MessageId, Vec<String>>>,
    pub(crate) outbox: Notify,
    /// Wakes what notes whether a conversation lets someone in.
    pub(crate) not_looked_at: Notify,
    /// Held while messages go out, so quitting can wait for them.
    pub(crate) sending: tokio::sync::Mutex<()>,
    /// The user knows that messages are waiting for a connection. Set until
    /// one goes out, so that a long time offline is reported once.
    pub(crate) told_waiting: AtomicBool,
    /// Messages that the user took back. In the outbox they look like those that
    /// were sent, and a restart has to tell.
    pub(crate) taken_back: Mutex<HashSet<i64>>,
    /// Sends the outbox. The background work runs while this is set.
    sender: Mutex<Option<JoinHandle<()>>>,
    marker: Mutex<Option<Marker>>,
    /// Where agents connect. Something listens there only while the stored
    /// switch is on and the background work runs, and never while they are
    /// kept out for an update's install or for closing.
    agents: Mutex<Door>,
    /// Held from the read or the write of the stored switch until the
    /// listener is as the switch says, so that two who do this at once
    /// leave the two agreed. Not the door's own lock, which the settings
    /// take to show what listens: they do not wait for a write.
    switching: Mutex<()>,
    /// What the calls of agents share: whose turn it is, and how often a key
    /// was refused.
    #[cfg(any(unix, test))]
    pub(crate) gate: Gate,
    /// This, for the listener: it asks for the mail, and must not keep it.
    me: Weak<Core>,
    erasures: AtomicU32,
}

/// Why nothing listens for agents while damage to the mail file is noted.
const AGENTS_DAMAGED: &str = "Sortwren has a problem with its mail file, so no agent can connect.";

impl Core {
    pub fn new(
        store: Store,
        vault: Vault,
        emit: impl Fn(Event) + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            store,
            vault,
            emit: Box::new(emit),
            states: Mutex::default(),
            workers: Mutex::default(),
            previews: Mutex::default(),
            remote_allowed: Mutex::default(),
            outbox: Notify::new(),
            not_looked_at: Notify::new(),
            sending: tokio::sync::Mutex::default(),
            told_waiting: AtomicBool::new(false),
            taken_back: Mutex::default(),
            sender: Mutex::default(),
            marker: Mutex::default(),
            agents: Mutex::default(),
            switching: Mutex::default(),
            #[cfg(any(unix, test))]
            gate: Gate::default(),
            me: me.clone(),
            erasures: AtomicU32::new(0),
        })
    }

    /// Starts the background work, unless it is running.
    pub fn start(self: &Arc<Self>) -> Result<(), AppError> {
        let accounts = self.store.accounts()?;
        // An update may know other words than those the mail was looked at
        // with. Then none of it is found until it is looked at again, and
        // that is seen to before an agent can ask.
        marking::keep_to_the_rules(self)?;
        let mut sender = lock(&self.sender);
        if sender.is_none() {
            for account in accounts {
                sync::start(self, &account.id);
            }
            *sender = Some(tauri::async_runtime::spawn(outbox::run(self.clone())));
            // Starts with the mail that is there: after an update none of it
            // was looked at.
            *lock(&self.marker) = Some(Marker::start(self));
            self.admit_agents();
        }
        Ok(())
    }

    /// Ends the background work and closes the file. What was remembered about
    /// it goes too: in another file, the same number is another message.
    pub fn close(&self) -> Result<(), AppError> {
        if let Some(sender) = lock(&self.sender).take() {
            sender.abort();
        }
        if let Some(marker) = lock(&self.marker).take() {
            marker.stop();
        }
        self.keep_agents_out();
        sync::stop_all(self);
        self.forget();
        self.store.close()
    }

    /// Where agents would connect, and in which package. Without this nothing
    /// ever listens.
    pub(crate) fn agents_at(&self, here: UpdatePlace, place: Place) {
        lock(&self.agents).at(here, place);
    }

    /// Lets agents connect, if the stored switch is on and no damage to the
    /// mail file is noted. With the switch off it only removes a socket that
    /// a crash left behind. The mail does not depend on any of this, so a
    /// failure is told to the user and nothing else stops: the switch stays
    /// on, and the settings say that nothing listens and why. This also ends
    /// what `keep_agents_out` began, whatever the read of the switch says:
    /// when it fails nothing listens, and agents are kept out no longer, so
    /// the switch lets them in once the mail file answers again. Otherwise
    /// only a restart would.
    pub(crate) fn admit_agents(&self) {
        let _one = self.switching();
        let wanted = self.agents_wanted();
        let unread = wanted.as_ref().err().cloned();
        let admitted = lock(&self.agents).admit(wanted.unwrap_or(false), &self.me);
        if let Some(error) = unread.or(admitted.err()) {
            self.emit(Event::Notice(error.message));
        }
    }

    /// One at a time may read or change the stored switch and then make the
    /// listener follow it. Whoever does both keeps this until both are done.
    pub(crate) fn switching(&self) -> MutexGuard<'_, ()> {
        lock(&self.switching)
    }

    /// Listens if the stored switch is on and no damage is noted, and ends
    /// the listening if not. Nothing starts while agents are kept out. The
    /// caller holds `switching`.
    pub(crate) fn open_to_agents(&self) -> Result<(), AppError> {
        let wanted = self.agents_wanted()?;
        lock(&self.agents).open(wanted, &self.me)
    }

    fn agents_wanted(&self) -> Result<bool, AppError> {
        Ok(self.store.agents_allowed()? && !self.store.damage_noted())
    }

    /// Whether this package of Sortwren offers agent access at all.
    pub(crate) fn offers_agents(&self) -> bool {
        lock(&self.agents).offers()
    }

    /// Whether an agent can connect now.
    pub(crate) fn listens_for_agents(&self) -> bool {
        lock(&self.agents).listening()
    }

    /// Why no agent can connect although the stored switch is on, in words
    /// for the user. Nothing while one can, and while the switch is off.
    pub(crate) fn why_no_agent_connects(&self) -> Result<Option<String>, AppError> {
        if !self.store.agents_allowed()? {
            return Ok(None);
        }
        let door = lock(&self.agents);
        if !door.listening() && door.offers() && self.store.damage_noted() {
            return Ok(Some(AGENTS_DAMAGED.to_owned()));
        }
        Ok(door.not_listening())
    }

    /// Ends the listener and every connection, and removes the socket. The
    /// stored switch stays as it is.
    pub(crate) fn turn_agents_away(&self) {
        lock(&self.agents).shut();
    }

    /// The same, and nothing listens again until `admit_agents`, whatever
    /// the switch says and whoever turns it: for the install of an update,
    /// for closing, and while the background work is stopped.
    pub(crate) fn keep_agents_out(&self) {
        lock(&self.agents).hold();
    }

    pub(crate) fn forget(&self) {
        lock(&self.states).clear();
        lock(&self.previews).clear();
        lock(&self.remote_allowed).clear();
        lock(&self.taken_back).clear();
    }

    /// How often everything was erased. Whoever waits for something in between
    /// can tell that it is no longer wanted.
    pub(crate) fn erasures(&self) -> u32 {
        self.erasures.load(Ordering::SeqCst)
    }

    pub(crate) fn count_erasure(&self) {
        self.erasures.fetch_add(1, Ordering::SeqCst);
    }

    pub fn emit(&self, event: Event) {
        if matches!(event, Event::MailChanged) {
            // Whatever a conversation shows now has to be looked at again.
            self.not_looked_at.notify_one();
        }
        (self.emit)(event);
    }

    /// Records and reports how an account's sync is going.
    pub(crate) fn set_state(&self, account_id: &str, phase: SyncPhase, message: Option<String>) {
        let state = {
            let mut states = lock(&self.states);
            let last_success = match phase {
                SyncPhase::Idle => Some(now()),
                _ => states.get(account_id).and_then(|state| state.last_success),
            };
            let state = SyncState {
                account_id: account_id.to_owned(),
                phase,
                last_success,
                message,
            };
            states.insert(account_id.to_owned(), state.clone());
            state
        };
        self.emit(Event::Sync(state));
    }

    /// Writes an agent's draft and tells the window, whose list then shows it
    /// without a restart. A refusal left the drafts as they were, so there is
    /// nothing to tell.
    #[cfg_attr(
        not(any(unix, test)),
        expect(
            dead_code,
            reason = "an agent's tool calls it, and nothing listens on Windows yet"
        )
    )]
    pub(crate) fn agent_write_draft(
        &self,
        id: AgentId,
        draft: &AgentNewDraft,
    ) -> Result<AgentDrafted, AppError> {
        let drafted = self.store.agent_write_draft(id, draft, now())?;
        self.drafted(&drafted);
        Ok(drafted)
    }

    /// Changes a draft the agent wrote, and tells the window.
    #[cfg_attr(
        not(any(unix, test)),
        expect(
            dead_code,
            reason = "an agent's tool calls it, and nothing listens on Windows yet"
        )
    )]
    pub(crate) fn agent_change_draft(
        &self,
        id: AgentId,
        change: &AgentDraftChange,
    ) -> Result<AgentDrafted, AppError> {
        let drafted = self.store.agent_change_draft(id, change, now())?;
        self.drafted(&drafted);
        Ok(drafted)
    }

    #[cfg_attr(
        not(any(unix, test)),
        expect(
            dead_code,
            reason = "an agent's tool calls it, and nothing listens on Windows yet"
        )
    )]
    fn drafted(&self, drafted: &AgentDrafted) {
        if matches!(drafted, AgentDrafted::Saved { .. }) {
            self.emit(Event::DraftsChanged);
        }
    }

    pub fn sync_states(&self) -> Vec<SyncState> {
        lock(&self.states).values().cloned().collect()
    }
}

/// A panic elsewhere must not lock the user out of their mail.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn now() -> Millis {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |passed| {
            Millis::try_from(passed.as_millis()).unwrap_or(Millis::MAX)
        })
}

pub(crate) fn random_id() -> Result<String, AppError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(no_randomness)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Taken by value to fit `map_err`.
pub(crate) fn no_randomness(_: getrandom::Error) -> AppError {
    AppError::retryable(
        "no_randomness",
        "Your system could not provide random numbers. Try again.",
    )
}
