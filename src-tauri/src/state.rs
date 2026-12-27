//! Everything the app does, without the window: the commands, the background
//! work and the tests all go through `Core`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use sortwren_ai::Prepared;
use sortwren_core::Store;
use sortwren_core::model::{
    AccountId, AppError, MessageId, Millis, Secret, SyncPhase, SyncState, ThreadId,
};
use sortwren_mail::oauth::OauthCancel;
use tokio::sync::Notify;

use crate::sync::Worker;
use crate::vault::Vault;

/// What the background work tells the window.
#[derive(Debug, Clone)]
pub enum Event {
    MailChanged,
    OutboxChanged,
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
    /// The conversation's subject, for the log.
    pub subject: String,
}

pub struct Core {
    pub store: Store,
    pub vault: Vault,
    emit: Box<dyn Fn(Event) + Send + Sync>,
    /// Access tokens and when they expire. Held during a refresh, so two
    /// connections never spend the same refresh token.
    pub(crate) tokens: tokio::sync::Mutex<HashMap<AccountId, (Secret, Millis)>>,
    pub(crate) states: Mutex<BTreeMap<AccountId, SyncState>>,
    pub(crate) workers: Mutex<HashMap<AccountId, Worker>>,
    /// Requests waiting for the user's answer, by token.
    pub(crate) previews: Mutex<HashMap<String, Request>>,
    pub(crate) sign_in: Mutex<Option<OauthCancel>>,
    /// Messages whose remote images the user chose to load since start-up.
    pub(crate) remote_allowed: Mutex<HashSet<MessageId>>,
    pub(crate) outbox: Notify,
    /// Held while messages go out, so quitting can wait for them.
    pub(crate) sending: tokio::sync::Mutex<()>,
    /// The user knows that messages are waiting for a connection. Set until
    /// one goes out, so that a long time offline is reported once.
    pub(crate) told_waiting: AtomicBool,
}

impl Core {
    pub fn new(
        store: Store,
        vault: Vault,
        emit: impl Fn(Event) + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            store,
            vault,
            emit: Box::new(emit),
            tokens: tokio::sync::Mutex::default(),
            states: Mutex::default(),
            workers: Mutex::default(),
            previews: Mutex::default(),
            sign_in: Mutex::default(),
            remote_allowed: Mutex::default(),
            outbox: Notify::new(),
            sending: tokio::sync::Mutex::default(),
            told_waiting: AtomicBool::new(false),
        })
    }

    pub fn emit(&self, event: Event) {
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
    getrandom::fill(&mut bytes).map_err(|_| {
        AppError::retryable(
            "no_randomness",
            "Your system could not provide random numbers. Try again.",
        )
    })?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
