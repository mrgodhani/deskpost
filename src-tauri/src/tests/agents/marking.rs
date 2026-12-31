//! Conversations are looked at in the background, and an agent finds none
//! before that.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use sortwren_core::Part;
use sortwren_core::model::*;

use super::super::{App, address, app, open_inbox};
use crate::agents::marking::{lets_in, mark};
use crate::state::{Core, Event, now};

const NONE: [ThreadId; 0] = [];

/// A message for account "a" with "Lantern" as its subject. With a uid in
/// `answers` it joins that message's conversation.
fn message(uid: u32, answers: Option<u32>, text: &str) -> IncomingMessage {
    IncomingMessage {
        account_id: "a".into(),
        folder: "INBOX".into(),
        uid,
        message_id: Some(format!("<{uid}@them.example>")),
        in_reply_to: None,
        references: answers
            .map(|uid| format!("<{uid}@them.example>"))
            .into_iter()
            .collect(),
        from: address("them@them.example"),
        reply_to: Vec::new(),
        to: vec![address("a@me.example")],
        cc: Vec::new(),
        subject: "Lantern".into(),
        date: now(),
        text: text.into(),
        html: None,
        seen: false,
        flagged: false,
        list_id: None,
        list_unsubscribe: None,
        list_unsubscribe_post: false,
        attachments: Vec::new(),
    }
}

/// Stores a message. Returns the conversation it began, if it began one.
fn arrives(core: &Core, message: IncomingMessage) -> Option<ThreadId> {
    let reading = open_inbox(core);
    let report = core
        .store
        .store_read(&reading, Part::New, vec![message], now())
        .unwrap();
    report.new_inbox_threads.first().copied()
}

/// A new conversation without a word that lets someone in.
fn plain(core: &Core, uid: u32) -> ThreadId {
    arrives(core, message(uid, None, "See you on Tuesday.")).unwrap()
}

fn answer(core: &Core, uid: u32, to: u32, text: &str) {
    arrives(core, message(uid, Some(to), text));
}

/// An agent that may read account "a".
fn reader(app: &App) -> AgentId {
    let store = &app.core.store;
    let agent = store.add_agent("Claude Code", now()).unwrap().agent.id;
    store
        .set_agent_level(agent, "a", AgentLevel::Read, true, now())
        .unwrap();
    agent
}

fn mailbox(app: &App) -> String {
    app.core.store.mailbox_mark().unwrap()
}

/// What the agent's search for the subject of all this mail finds, oldest first.
fn found(app: &App, agent: AgentId) -> Vec<ThreadId> {
    let search = AgentSearch {
        query: "lantern".into(),
        ..AgentSearch::default()
    };
    match app
        .core
        .store
        .agent_search(agent, &mailbox(app), &search, now())
        .unwrap()
    {
        AgentSearched::Found(page) => {
            let mut ids: Vec<ThreadId> = page.items.iter().map(|thread| thread.id).collect();
            ids.sort_unstable();
            ids
        }
        AgentSearched::Refused(refused) => panic!("refused: {refused:?}"),
    }
}

/// Goes once through what was not looked at, as the background work does.
fn look(app: &App) {
    mark(&app.core, &AtomicBool::new(false), lets_in).unwrap();
}

fn waiting(app: &App) -> Vec<ThreadId> {
    app.core.store.not_looked_at(None, 100).unwrap()
}

/// Waits for the background work, which has its own thread.
async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..500 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never happened: {what}");
}

#[test]
fn an_agent_finds_a_conversation_only_after_it_was_looked_at() {
    let app = app();
    let agent = reader(&app);
    let talk = plain(&app.core, 1);
    let code = message(2, None, "Your sign-in code is 481516.");
    let code = arrives(&app.core, code).unwrap();
    assert_eq!(found(&app, agent), NONE, "nothing was looked at");

    look(&app);
    assert_eq!(found(&app, agent), [talk], "the code is held back");
    assert_eq!(waiting(&app), NONE);

    // An answer makes it other mail, and it is gone until that was read too.
    answer(&app.core, 3, 1, "Tuesday is fine.");
    assert_eq!(found(&app, agent), NONE);
    assert_eq!(waiting(&app), [talk]);
    look(&app);
    assert_eq!(found(&app, agent), [talk]);

    // One message that lets someone in holds back the whole conversation.
    answer(&app.core, 4, 1, "Reset your password here.");
    look(&app);
    assert_eq!(found(&app, agent), NONE);
    assert_eq!(waiting(&app), NONE, "{code} and {talk} were looked at");
}

#[test]
fn every_conversation_is_looked_at_however_many_there_are() {
    let app = app();
    let agent = reader(&app);
    let all: Vec<ThreadId> = (1..=120).map(|uid| plain(&app.core, uid)).collect();
    look(&app);
    assert_eq!(waiting(&app), NONE);
    let search = AgentSearch {
        query: "lantern".into(),
        limit: Some(50),
        ..AgentSearch::default()
    };
    let mut seen = 0;
    let mut cursor = None;
    loop {
        let search = AgentSearch {
            cursor,
            ..search.clone()
        };
        let AgentSearched::Found(page) = app
            .core
            .store
            .agent_search(agent, &mailbox(&app), &search, now())
            .unwrap()
        else {
            panic!("refused");
        };
        seen += page.items.len();
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(seen, all.len());
}

/// There is one connection to the database. The window must not wait for it
/// while the text of a conversation is gone through.
#[test]
fn the_database_is_free_while_a_conversation_is_judged() {
    let app = app();
    plain(&app.core, 1);
    plain(&app.core, 2);
    let judged = AtomicUsize::new(0);
    let judge = |thread: &ThreadDetail| {
        judged.fetch_add(1, Ordering::SeqCst);
        // Someone else reads and writes meanwhile, as the window would.
        let (done, wait) = mpsc::channel();
        let store = app.core.store.clone();
        std::thread::spawn(move || {
            let read = store.counts(None, now()).map(drop);
            let written = store.kv_set("meanwhile", "yes");
            done.send(read.and(written)).ok();
        });
        wait.recv_timeout(Duration::from_secs(10))
            .expect("the database is held while the text is read")
            .expect("reads and writes");
        lets_in(thread)
    };
    mark(&app.core, &AtomicBool::new(false), judge).unwrap();
    assert_eq!(judged.load(Ordering::SeqCst), 2);
    assert_eq!(waiting(&app), NONE);
}

#[test]
fn mail_that_arrives_while_a_conversation_is_judged_has_it_looked_at_again() {
    let app = app();
    let agent = reader(&app);
    let talk = plain(&app.core, 1);
    let arrived = AtomicBool::new(false);
    let judge = |thread: &ThreadDetail| {
        let verdict = lets_in(thread);
        if !arrived.swap(true, Ordering::SeqCst) {
            answer(&app.core, 2, 1, "Your sign-in code is 481516.");
        }
        verdict
    };
    mark(&app.core, &AtomicBool::new(false), judge).unwrap();
    assert_eq!(found(&app, agent), NONE, "the verdict was about less mail");
    assert_eq!(waiting(&app), [talk]);
    look(&app);
    assert_eq!(found(&app, agent), NONE, "it lets someone in now");
    assert_eq!(waiting(&app), NONE);
}

#[test]
fn a_conversation_that_cannot_be_read_does_not_stop_the_others() {
    let app = app();
    let agent = reader(&app);
    let first = plain(&app.core, 1);
    let second = plain(&app.core, 2);
    let third = plain(&app.core, 3);
    // The second is gone by the time it is read.
    let judge = |thread: &ThreadDetail| {
        if thread.summary.id == first {
            for action in [ThreadAction::Delete, ThreadAction::DeleteForever] {
                app.core.store.apply(&[second], &action, now()).unwrap();
            }
        }
        lets_in(thread)
    };
    mark(&app.core, &AtomicBool::new(false), judge).unwrap();
    assert!(app.core.store.thread(second).is_err(), "it is gone");
    assert_eq!(found(&app, agent), [first, third]);
}

/// A message with formatting only, of which no text could be made, may say
/// anything.
#[test]
fn mail_whose_text_is_not_known_counts_as_letting_someone_in() {
    let app = app();
    let agent = reader(&app);
    let talk = plain(&app.core, 1);
    let mut read = app.core.store.thread(talk).unwrap();
    assert!(!lets_in(&read), "plain mail");
    read.messages[0].text = " \n".into();
    assert!(!lets_in(&read), "an empty message says nothing");
    read.messages[0].has_html = true;
    assert!(lets_in(&read), "its words are only in the formatting");

    // Stored that way, it is held back.
    let picture = IncomingMessage {
        html: Some("<img src=\"cid:code\">".into()),
        ..message(2, None, "")
    };
    let picture = arrives(&app.core, picture).unwrap();
    let stored = app.core.store.thread(picture).unwrap();
    assert_eq!(stored.messages[0].text.trim(), "");
    look(&app);
    assert_eq!(found(&app, agent), [talk]);
    assert_eq!(waiting(&app), NONE, "it was looked at");
}

#[test]
fn a_stopped_pass_notes_nothing_more() {
    let app = app();
    let first = plain(&app.core, 1);
    plain(&app.core, 2);
    let stop = AtomicBool::new(false);
    let judge = |thread: &ThreadDetail| {
        stop.store(true, Ordering::SeqCst);
        lets_in(thread)
    };
    mark(&app.core, &stop, judge).unwrap();
    assert_eq!(waiting(&app).first(), Some(&first));
    assert_eq!(waiting(&app).len(), 2);
}

/// Everything was erased while a conversation was read. In the new mailbox the
/// same number is another conversation.
#[tokio::test]
async fn a_pass_from_before_everything_was_erased_notes_nothing() {
    let app = app();
    plain(&app.core, 1);
    let judge = |thread: &ThreadDetail| {
        app.core.count_erasure();
        lets_in(thread)
    };
    mark(&app.core, &AtomicBool::new(false), judge).unwrap();
    assert_eq!(waiting(&app).len(), 1);
}

#[tokio::test]
async fn mail_is_looked_at_in_the_background_from_the_start_and_as_it_arrives() {
    let app = app();
    let agent = reader(&app);
    // Mail from before this version: nothing is noted of it.
    let old = plain(&app.core, 1);
    app.core.start().unwrap();
    until("the mail that was there is looked at", || {
        waiting(&app).is_empty()
    })
    .await;
    assert_eq!(found(&app, agent), [old]);

    let new = plain(&app.core, 2);
    app.core.emit(Event::MailChanged);
    until("new mail is looked at", || waiting(&app).is_empty()).await;
    assert_eq!(found(&app, agent), [old, new]);
    app.core.close().unwrap();
}

/// What is noted of a conversation was found with the words and shapes that
/// Sortwren knew then. A version that knows others looks at all mail again.
#[test]
fn mail_that_was_looked_at_with_other_rules_is_looked_at_again() {
    let app = app();
    let agent = reader(&app);
    let talk = plain(&app.core, 1);
    let looked = AtomicUsize::new(0);
    let pass = || {
        let judge = |thread: &ThreadDetail| {
            looked.fetch_add(1, Ordering::SeqCst);
            lets_in(thread)
        };
        mark(&app.core, &AtomicBool::new(false), judge).unwrap();
        looked.swap(0, Ordering::SeqCst)
    };
    assert_eq!(pass(), 1);
    assert_eq!(pass(), 0, "the same rules look at nothing twice");
    assert_eq!(found(&app, agent), [talk]);

    // As a mailbox that another version left.
    let other = sortwren_ai::RECOGNISERS + 1;
    assert!(app.core.store.note_rules(other).unwrap());
    assert_eq!(found(&app, agent), NONE, "not looked at with these rules");
    assert_eq!(pass(), 1);
    assert_eq!(found(&app, agent), [talk]);
    assert!(!app.core.store.note_rules(sortwren_ai::RECOGNISERS).unwrap());
}

/// At the start this is done before any agent is let in, not only by the
/// first pass in the background.
#[tokio::test]
async fn the_start_has_mail_of_other_rules_looked_at_again_before_agents_connect() {
    let app = app();
    let agent = reader(&app);
    let talk = plain(&app.core, 1);
    look(&app);
    assert!(
        app.core
            .store
            .note_rules(sortwren_ai::RECOGNISERS + 1)
            .unwrap()
    );
    let read = app.core.store.thread(talk).unwrap();
    let noted = sortwren_core::LookedAt::new(&read, false, |_| false);
    app.core.store.note_letting_in(&[noted]).unwrap();
    assert_eq!(found(&app, agent), [talk], "noted with the other rules");

    app.core.start().unwrap();
    // Without waiting for the background: either nothing is found, or what
    // is found was looked at with the rules of this version.
    assert!(!app.core.store.note_rules(sortwren_ai::RECOGNISERS).unwrap());
    until("the mail is looked at again", || waiting(&app).is_empty()).await;
    assert_eq!(found(&app, agent), [talk]);
    app.core.close().unwrap();
}
