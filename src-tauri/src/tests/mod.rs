//! The app without its window. Nothing here reaches a network or the real
//! credential store.

mod agents;
mod ai;
mod app;
mod erasing;
mod failures;
#[cfg(target_os = "linux")]
mod keyfile;
mod opening;
mod secrets;
mod sync;
mod updates;
#[cfg(target_os = "macos")]
mod updates_install;
#[cfg(target_os = "macos")]
mod updates_quit;
#[cfg(not(windows))]
mod updates_request;
#[cfg(target_os = "macos")]
mod updates_restart;
#[cfg(target_os = "macos")]
mod updates_window;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use deskpost_core::model::*;
use deskpost_core::{Part, Reading, Store};

use crate::state::{Core, Event, lock, now};
use crate::vault::{Backend, Vault};

type Hook = Box<dyn FnOnce() + Send>;
type Watch = Box<dyn Fn() + Send>;

/// A credential store in memory that can be told to fail.
#[derive(Clone, Default)]
pub struct Memory {
    pub items: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    pub locked: Arc<AtomicBool>,
    /// Accepts what it is given, and does not keep it.
    pub forgets: Arc<AtomicBool>,
    /// Runs during one of the next reads: how many come before it, and what.
    pub during_read: Arc<Mutex<Option<(usize, Hook)>>>,
    /// Runs before everything that is asked of the store.
    pub before_each: Arc<Mutex<Option<Watch>>>,
    /// The one name that cannot be deleted.
    pub stuck: Arc<Mutex<Option<String>>>,
}

impl Memory {
    fn check(&self) -> Result<(), AppError> {
        if let Some(watch) = &*lock(&self.before_each) {
            watch();
        }
        if self.locked.load(Ordering::SeqCst) {
            return Err(AppError::retryable("credential_store", "Locked."));
        }
        Ok(())
    }

    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = lock(&self.items).keys().cloned().collect();
        names.sort();
        names
    }
}

impl Backend for Memory {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, AppError> {
        self.check()?;
        let mut waiting = lock(&self.during_read);
        match waiting.take() {
            Some((0, hook)) => hook(),
            Some((more, hook)) => *waiting = Some((more - 1, hook)),
            None => {}
        }
        drop(waiting);
        Ok(lock(&self.items).get(name).cloned())
    }

    fn write(&self, name: &str, value: &[u8]) -> Result<(), AppError> {
        self.check()?;
        if !self.forgets.load(Ordering::SeqCst) {
            lock(&self.items).insert(name.to_owned(), value.to_vec());
        }
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), AppError> {
        self.check()?;
        if lock(&self.stuck).as_deref() == Some(name) {
            return Err(AppError::retryable("credential_store", "Refused."));
        }
        lock(&self.items).remove(name);
        Ok(())
    }
}

pub struct App {
    pub core: Arc<Core>,
    pub secrets: Memory,
    pub events: Arc<Mutex<Vec<Event>>>,
}

impl App {
    /// What the window was told, but for what only the lists in Settings,
    /// Agents are loaded again for: that an agent is in use, has reached
    /// Deskpost for the first time, or had a call answered. None of them
    /// loads mail, shows a message or moves anything in the window.
    pub fn told_of_mail(&self) -> Vec<Event> {
        let about_agents = |event: &Event| {
            matches!(
                event,
                Event::AgentContact(_) | Event::AgentsChanged | Event::AgentActivity
            )
        };
        let events = lock(&self.events);
        let others = events.iter().filter(|event| !about_agents(event));
        others.cloned().collect()
    }

    pub fn notices(&self) -> Vec<String> {
        lock(&self.events)
            .iter()
            .filter_map(|event| match event {
                Event::Notice(message) => Some(message.clone()),
                _ => None,
            })
            .collect()
    }
}

/// An app with one account, "a", whose servers cannot be reached.
pub fn app() -> App {
    let store = Store::open_in_memory().unwrap();
    store.insert_account(&account("a")).unwrap();
    app_with(store)
}

pub fn app_with(store: Store) -> App {
    let secrets = Memory::default();
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = events.clone();
    let core = Core::new(store, Vault::new(secrets.clone()), move |event| {
        lock(&seen).push(event);
    });
    App {
        core,
        secrets,
        events,
    }
}

pub fn account(id: &str) -> Account {
    // Port 1 on this computer refuses connections at once.
    let closed = ServerConfig {
        host: "127.0.0.1".into(),
        port: 1,
        tls: TlsMode::Loopback,
    };
    Account {
        id: id.into(),
        provider: MailProvider::Custom,
        email: format!("{id}@me.example"),
        display_name: "Me".into(),
        username: format!("{id}@me.example"),
        imap: closed.clone(),
        smtp: closed,
        created_at: 0,
        signature: String::new(),
        ai_auto_sort: false,
        ai_auto_sort_provider: None,
    }
}

pub fn address(email: &str) -> Address {
    Address {
        name: None,
        email: email.into(),
    }
}

pub fn open_inbox(core: &Core) -> Reading {
    core.store
        .open_folder("a", "INBOX", FolderRole::Inbox, 1, 90)
        .unwrap()
}

/// Stores a new message for account "a" and returns its conversation.
pub fn receive(core: &Core, uid: u32, subject: &str, html: Option<&str>) -> ThreadId {
    let message = IncomingMessage {
        account_id: "a".into(),
        folder: "INBOX".into(),
        uid,
        message_id: Some(format!("<{uid}@them.example>")),
        in_reply_to: None,
        references: Vec::new(),
        from: address("them@them.example"),
        reply_to: Vec::new(),
        to: vec![address("a@me.example")],
        cc: Vec::new(),
        subject: subject.into(),
        date: now(),
        text: "Can you meet on Tuesday?".into(),
        html: html.map(str::to_owned),
        seen: false,
        flagged: false,
        list_id: None,
        list_unsubscribe: None,
        list_unsubscribe_post: false,
        attachments: Vec::new(),
    };
    core.store
        .store_read(&open_inbox(core), Part::New, vec![message], now())
        .unwrap()
        .new_inbox_threads[0]
}

pub fn draft(subject: &str) -> Draft {
    Draft {
        id: 0,
        account_id: "a".into(),
        to: vec![address("them@them.example")],
        cc: Vec::new(),
        bcc: Vec::new(),
        subject: subject.into(),
        body: "Hello".into(),
        source_message_id: None,
        kind: DraftKind::New,
        attachments: Vec::new(),
        updated_at: 0,
        written_by: None,
    }
}
