//! What the settings ask about the list of what agents did, through `Core`
//! as the commands do: its pages, the user's own Undo of an agent's change,
//! clearing it, what a read handed over, and what the window is told.

use deskpost_core::LookedAt;
use deskpost_core::model::*;
use serde_json::json;

use super::super::App;
use super::hostile::*;
use super::{Client, Era, desk, refusal};
use crate::agents::settings::LOG_PAGE;
use crate::state::{Event, lock, now};

const MINUTE: Millis = 60_000;
const DAY: Millis = 24 * 60 * MINUTE;

/// An app with these conversations in the inbox of "a", and an agent that
/// may organise there.
fn organiser(subjects: &[&str]) -> (App, AgentId) {
    let (app, id, _) = desk();
    let mail = (1u32..).zip(subjects);
    let mail = mail.map(|(uid, subject)| message(uid, subject, "A lantern."));
    arrive(&app, mail.collect());
    let store = &app.core.store;
    store
        .set_agent_level(id, "a", AgentLevel::Organise, true, now())
        .unwrap();
    (app, id)
}

/// A change the agent made at this time, by the id of its call.
fn changed(app: &App, id: AgentId, subjects: &[&str], action: AgentAction, at: Millis) -> i64 {
    let change = AgentChange {
        mark: mailbox(app),
        threads: subjects
            .iter()
            .map(|subject| thread(app, subject))
            .collect(),
        action,
    };
    match app.core.store.agent_apply(id, &change, at).unwrap() {
        AgentChanged::Changed { change, .. } => change,
        AgentChanged::Refused(refusal) => panic!("refused: {refusal:?}"),
    }
}

/// The subjects of the conversations in a place.
fn placed(app: &App, view: View) -> Vec<String> {
    let query = ThreadQuery {
        view,
        account_id: None,
        category_id: None,
        search: None,
        unread_only: false,
        cursor: None,
        limit: 200,
    };
    let page = app.core.store.threads(&query, now()).unwrap();
    let mut subjects: Vec<String> = page.items.into_iter().map(|t| t.subject).collect();
    subjects.sort();
    subjects
}

fn unread(app: &App, subject: &str) -> bool {
    let id = thread(app, subject);
    app.core.store.thread(id).unwrap().summary.unread
}

fn waits_for_the_server(app: &App) -> bool {
    app.core.store.has_remote_ops("a").unwrap()
}

/// How often the window was told to load the mail again.
fn mail_changed(app: &App) -> usize {
    let events = lock(&app.events);
    let changed = events.iter().filter(|e| matches!(e, Event::MailChanged));
    changed.count()
}

fn activity(app: &App) -> usize {
    let events = lock(&app.events);
    let calls = events.iter().filter(|e| matches!(e, Event::AgentActivity));
    calls.count()
}

#[test]
fn what_agents_did_is_read_by_pages_of_50_newest_first() {
    let (app, id, _) = desk();
    let store = &app.core.store;
    let entries = [NewAgentLogEntry {
        account_id: "a".into(),
        ..NewAgentLogEntry::default()
    }];
    for call in 0..120 {
        let listed = store.log_agent_call(id, AgentTool::Search, now() + call, &entries);
        listed.unwrap();
    }
    assert_eq!(LOG_PAGE, 50);

    let first = app.core.agent_log(None).unwrap();
    let second = app
        .core
        .agent_log(first.last().map(|entry| entry.id))
        .unwrap();
    let third = app
        .core
        .agent_log(second.last().map(|entry| entry.id))
        .unwrap();

    assert_eq!((first.len(), second.len(), third.len()), (50, 50, 20));
    let pages = [first, second, third];
    let ids: Vec<i64> = pages.iter().flatten().map(|entry| entry.id).collect();
    assert!(ids.windows(2).all(|pair| pair[0] > pair[1]), "newest first");
    assert_eq!(ids.len(), 120, "each entry once");
    let last = ids.last().copied();
    assert!(app.core.agent_log(last).unwrap().is_empty());
}

/// C26: the mail window says what agents read and changed until the user has
/// opened the list. An older page is no visit.
#[test]
fn the_settings_say_what_agents_did_since_the_list_was_opened() {
    let (app, id) = organiser(&["Lease", "Rota"]);
    let news = |app: &App| app.core.agents_state().unwrap().news;
    assert_eq!(news(&app), AgentNews::default());
    let read = [NewAgentLogEntry {
        account_id: "a".into(),
        threads: vec![thread(&app, "Rota")],
        ..NewAgentLogEntry::default()
    }];
    let store = &app.core.store;
    let listed = store.log_agent_call(id, AgentTool::Read, now(), &read);
    let oldest = listed.unwrap();
    assert_eq!(news(&app), AgentNews::default(), "its answer has not left");
    let handed = AgentLogResult {
        account_id: "a".into(),
        returned: 1,
        replaced: 0,
    };
    store.finish_agent_log(oldest, &[handed]).unwrap();
    changed(&app, id, &["Lease", "Rota"], AgentAction::Archive, now());

    let state = serde_json::to_value(app.core.agents_state().unwrap()).unwrap();
    assert_eq!(
        state["news"],
        json!({ "agents": 1, "name": "Claude Code", "read": 1, "changed": 2 })
    );
    app.core.agent_log(Some(oldest + 1)).unwrap();
    assert_eq!(news(&app).changed, 2, "an older page is no visit");

    app.core.agent_log(None).unwrap();
    assert_eq!(news(&app), AgentNews::default());
}

/// C15: past 2,000 changes an agent changes nothing more until the user has
/// opened the list. An older page is no visit.
#[test]
fn asking_for_the_first_page_is_the_users_visit_to_the_list() {
    let (app, id) = organiser(&["Lease"]);
    let store = &app.core.store;
    let long_ago = now() - 10 * 60 * MINUTE;
    for call in 0..40 {
        // Far enough apart that 10 minutes never hold more than one.
        let at = long_ago + call * 11 * MINUTE;
        let counted = store.count_agent_work(id, AgentTool::Change, 50, at);
        assert_eq!(counted.unwrap(), None);
    }
    let stopped = |app: &App| {
        let agents = app.core.agents().unwrap();
        agents[0].changes_stopped
    };
    assert_eq!(stopped(&app), Some(AgentStop::Review));

    app.core.agent_log(Some(1)).unwrap();
    assert_eq!(
        stopped(&app),
        Some(AgentStop::Review),
        "not by an older page"
    );
    app.core.agent_log(None).unwrap();

    assert_eq!(stopped(&app), None);
    changed(&app, id, &["Lease"], AgentAction::Archive, now());
}

/// C17, the first outcome, and that the user's Undo asks nothing of the
/// agent: it is paused, has no access any more, and agents are switched off.
#[test]
fn the_users_undo_puts_everything_back_whatever_the_agent_may_do_now() {
    let (app, id) = organiser(&["Lease", "Invoice"]);
    let change = changed(&app, id, &["Lease", "Invoice"], AgentAction::Trash, now());
    assert_eq!(placed(&app, View::Trash), ["Invoice", "Lease"]);
    assert!(waits_for_the_server(&app));
    app.core.pause_agent(id, true).unwrap();
    app.core
        .set_agent_level(id, "a", AgentLevel::None, false)
        .unwrap();
    app.core.allow_agents(false).unwrap();
    lock(&app.events).clear();

    let outcome = app.core.undo_agent_change(change).unwrap();

    assert_eq!(outcome, AgentUndoOutcome::Undone { count: 2, of: 2 });
    assert_eq!(
        serde_json::to_value(outcome).unwrap(),
        json!({ "type": "undone", "count": 2, "of": 2 })
    );
    assert_eq!(placed(&app, View::Inbox), ["Invoice", "Lease"]);
    assert!(placed(&app, View::Trash).is_empty());
    assert!(!waits_for_the_server(&app), "the queued work is cancelled");
    assert_eq!(mail_changed(&app), 1, "the window loads the mail again");
    assert_eq!(lock(&app.events).len(), 1, "and hears nothing else");
    let listed = app.core.agent_log(None).unwrap();
    assert_eq!(listed.len(), 1, "the user's undo is no entry of its own");
    let undone = listed[0].undone.as_ref().expect("the change says so");
    assert_eq!((undone.count, undone.by_agent), (2, 0));
    assert_eq!(undone.by, None, "the user undid it");

    // Asked again, as from a list that was not loaded again.
    lock(&app.events).clear();
    let again = app.core.undo_agent_change(change).unwrap();
    assert_eq!(again, AgentUndoOutcome::Undone { count: 2, of: 2 });
    assert_eq!(placed(&app, View::Inbox), ["Invoice", "Lease"]);
    assert!(lock(&app.events).is_empty(), "nothing was changed");
}

/// C17, the second outcome: what changed again stays, and the answer names
/// how many of how many were put back.
#[test]
fn the_users_undo_leaves_what_changed_again_and_says_how_many_it_put_back() {
    let (app, id) = organiser(&["Lease", "Invoice", "Offer"]);
    let all = ["Lease", "Invoice", "Offer"];
    let change = changed(&app, id, &all, AgentAction::MarkRead, now());
    // The person marks one unread and read again.
    let invoice = thread(&app, "Invoice");
    let store = &app.core.store;
    for action in [ThreadAction::MarkUnread, ThreadAction::MarkRead] {
        store.apply(&[invoice], &action, now()).unwrap();
    }

    let outcome = app.core.undo_agent_change(change).unwrap();

    assert_eq!(outcome, AgentUndoOutcome::Undone { count: 2, of: 3 });
    assert!(unread(&app, "Lease"));
    assert!(unread(&app, "Offer"));
    assert!(!unread(&app, "Invoice"), "as the person left it");
}

/// C17, the third outcome: when none can be put back, nothing changes and
/// the answer says why. The list keeps that, so that it says the same and
/// offers no Undo after it is loaded again.
#[test]
fn the_users_undo_changes_nothing_when_all_of_the_mail_has_changed_since() {
    let (app, id) = organiser(&["Lease"]);
    let change = changed(&app, id, &["Lease"], AgentAction::MarkRead, now());
    let lease = thread(&app, "Lease");
    let store = &app.core.store;
    for action in [ThreadAction::MarkUnread, ThreadAction::MarkRead] {
        store.apply(&[lease], &action, now()).unwrap();
    }
    lock(&app.events).clear();

    let outcome = app.core.undo_agent_change(change).unwrap();

    assert_eq!(outcome, AgentUndoOutcome::Changed);
    assert_eq!(
        serde_json::to_value(outcome).unwrap(),
        json!({ "type": "changed" })
    );
    assert!(!unread(&app, "Lease"));
    assert!(lock(&app.events).is_empty(), "nobody was told");
    let listed = app.core.agent_log(None).unwrap();
    let settled = listed[0].undone.as_ref().expect("it is settled");
    assert_eq!((settled.count, settled.by_agent), (0, 0));
    assert_eq!(settled.by, None);
    // Asked again, as from a list that was not loaded again.
    let again = app.core.undo_agent_change(change).unwrap();
    assert_eq!(again, AgentUndoOutcome::Changed);
    assert_eq!(
        app.core.agent_log(None).unwrap()[0].undone,
        listed[0].undone
    );
    assert!(lock(&app.events).is_empty(), "nobody was told");
}

/// The agent took some of it back, and the rest has changed since: the
/// answer counts what the agent put back, and the change is settled.
#[test]
fn the_users_undo_that_finds_nothing_left_says_what_the_agent_put_back() {
    let (app, id) = organiser(&["Lease", "Invoice", "Rota"]);
    let all = ["Lease", "Invoice", "Rota"];
    let change = changed(&app, id, &all, AgentAction::MarkRead, now());
    let rota = thread(&app, "Rota");
    let store = &app.core.store;
    // One is out of the agent's reach when it takes the change back.
    store.apply(&[rota], &ThreadAction::Junk, now()).unwrap();
    let by_agent = store.agent_undo(id, &mailbox(&app), change, now()).unwrap();
    assert_eq!(by_agent, AgentUndo::PutBack { count: 2 });
    for action in [ThreadAction::MarkUnread, ThreadAction::MarkRead] {
        store.apply(&[rota], &action, now()).unwrap();
    }
    lock(&app.events).clear();

    let outcome = app.core.undo_agent_change(change).unwrap();

    assert_eq!(outcome, AgentUndoOutcome::Undone { count: 2, of: 3 });
    assert!(lock(&app.events).is_empty(), "nothing was put back now");
    let listed = store.agent_log_call(change).unwrap();
    let undone = listed[0].undone.as_ref().expect("it is settled");
    assert_eq!((undone.count, undone.by_agent), (2, 2));
    let again = app.core.undo_agent_change(change).unwrap();
    assert_eq!(again, AgentUndoOutcome::Undone { count: 2, of: 3 });
}

/// C17, the fourth outcome: 24 hours and one minute after the change it is
/// too late, and a minute before that it is not.
#[test]
fn the_users_undo_is_refused_after_24_hours() {
    let (app, id) = organiser(&["Lease", "Invoice"]);
    let too_old = now() - DAY - MINUTE;
    let old = changed(&app, id, &["Lease"], AgentAction::Archive, too_old);
    let in_time = now() - DAY + MINUTE;
    let recent = changed(&app, id, &["Invoice"], AgentAction::Archive, in_time);
    lock(&app.events).clear();

    let outcome = app.core.undo_agent_change(old).unwrap();

    assert_eq!(outcome, AgentUndoOutcome::TooOld);
    assert_eq!(
        serde_json::to_value(outcome).unwrap(),
        json!({ "type": "tooOld" })
    );
    assert_eq!(placed(&app, View::Archive), ["Invoice", "Lease"]);
    assert!(lock(&app.events).is_empty(), "nobody was told");
    let outcome = app.core.undo_agent_change(recent).unwrap();
    assert_eq!(outcome, AgentUndoOutcome::Undone { count: 1, of: 1 });
    assert_eq!(placed(&app, View::Inbox), ["Invoice"]);
}

/// What the agent put back itself counts in what the list says, and the
/// user's Undo also puts back what the agent's own had to pass over.
#[test]
fn the_users_undo_counts_what_the_agent_put_back_before() {
    let (app, id) = organiser(&["Lease", "Invoice"]);
    let both = ["Lease", "Invoice"];
    let change = changed(&app, id, &both, AgentAction::MarkRead, now());
    // One of them is out of the agent's reach when it takes the change back.
    let invoice = thread(&app, "Invoice");
    let store = &app.core.store;
    store.apply(&[invoice], &ThreadAction::Junk, now()).unwrap();
    let by_agent = store.agent_undo(id, &mailbox(&app), change, now()).unwrap();
    assert_eq!(by_agent, AgentUndo::PutBack { count: 1 });
    assert!(unread(&app, "Lease"));

    let outcome = app.core.undo_agent_change(change).unwrap();

    assert_eq!(outcome, AgentUndoOutcome::Undone { count: 2, of: 2 });
    let summary = store.thread(invoice).unwrap().summary;
    assert!(summary.unread, "the user's undo reaches into Junk");
    let listed = store.agent_log_call(change).unwrap();
    let undone = listed[0].undone.as_ref().expect("the change says so");
    assert_eq!((undone.count, undone.by_agent), (2, 1));
}

#[test]
fn only_a_change_that_is_listed_can_be_undone() {
    let (app, id) = organiser(&["Lease"]);
    let entry = NewAgentLogEntry {
        account_id: "a".into(),
        ..NewAgentLogEntry::default()
    };
    let store = &app.core.store;
    let search = store.log_agent_call(id, AgentTool::Search, now(), &[entry]);
    lock(&app.events).clear();

    for no_change in [search.unwrap(), 9_999] {
        let refused = app.core.undo_agent_change(no_change).unwrap_err();
        assert_eq!(refused.code, "agent_change");
        assert_eq!(
            refused.message,
            "This change is no longer in the list, so it cannot be undone from here. Nothing was changed."
        );
    }
    assert!(lock(&app.events).is_empty());
}

/// Clearing undoes nothing and ends the Undo offers, and resets no limit.
#[test]
fn clearing_the_list_undoes_nothing_ends_undo_and_resets_no_limit() {
    let (app, id) = organiser(&["Lease"]);
    let change = changed(&app, id, &["Lease"], AgentAction::Archive, now());
    let store = &app.core.store;
    let counted = store.agent_counts(id, now()).unwrap();
    assert_eq!((counted.changes, counted.changes_since_review), (1, 1));

    app.core.clear_agent_log().unwrap();

    assert!(store.agent_log(None, 10).unwrap().is_empty());
    assert_eq!(placed(&app, View::Archive), ["Lease"], "nothing is undone");
    let refused = app.core.undo_agent_change(change).unwrap_err();
    assert_eq!(refused.code, "agent_change");
    assert_eq!(placed(&app, View::Archive), ["Lease"]);
    assert_eq!(store.agent_counts(id, now()).unwrap(), counted);
    // Cleared again, it is as empty.
    app.core.clear_agent_log().unwrap();
}

/// An opened read shows what was handed over: built again by the function
/// that answered the agent, replaced details included.
#[tokio::test]
async fn a_listed_read_shows_what_was_handed_over_with_its_details_replaced() {
    let text = format!("Pay with {CARD} by Friday.\nThanks, Ana");
    let subject = format!("Card {CARD}");
    let mut mail = message(1, &subject, &text);
    mail.attachments = vec![file("offer.pdf", false), file("logo.png", true)];
    let (app, _, mut client) = reader(vec![mail]).await;
    let subject_kept = app
        .core
        .store
        .thread(1)
        .map(|thread| thread.summary.subject);
    let conversation = con(&app, &subject_kept.unwrap());
    let answer = read(&mut client, &conversation).await;
    let given = &messages(&answer)[0];
    let listed = entries(&app);
    let entry = &listed[0];
    assert_eq!(entry.tool, AgentTool::Read);

    let shown = app.core.agent_handed_over(entry.id).unwrap();

    let said = serde_json::to_string(&shown).unwrap();
    assert!(!said.contains(CARD), "{said}");
    assert!(!said.contains("4111"), "{said}");
    assert_eq!(shown.messages.len(), 1);
    let message = &shown.messages[0];
    assert_eq!(json!(message.text), given["text"], "as the agent got it");
    assert!(message.text.contains("[card number hidden]"), "{said}");
    assert_eq!(json!(message.subject), given["subject"]);
    assert_eq!(
        json!(shown.subject),
        answer["mail"]["conversation"]["subject"]
    );
    assert_eq!(json!(message.from.name), given["from"]["name"]);
    assert_eq!(json!(message.from.email), given["from"]["address"]);
    assert_eq!(message.to.len(), 1);
    let files: Vec<&str> = message
        .attachments
        .iter()
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(files, ["offer.pdf"], "a picture in the text is no file");
    assert_eq!(
        Some(shown.replaced),
        entry.replaced,
        "as the list counts them"
    );
    assert!(shown.replaced >= 2);
    let keys = serde_json::to_value(&shown).unwrap();
    let keys: Vec<&String> = keys.as_object().unwrap().keys().collect();
    assert_eq!(
        keys,
        [
            "category", "given", "messages", "now", "reason", "replaced", "subject"
        ]
    );
    assert_eq!((shown.given, shown.now), (1, 1));
}

/// What is shown is the whole conversation as it is now. It says how many
/// messages that read handed over, so that nobody takes the rest for handed
/// over: a long conversation is read in parts, and mail arrives later.
#[tokio::test]
async fn what_is_shown_says_how_many_messages_that_read_handed_over() {
    let mut mail = vec![message(1, "Lease", &filler(15_000))];
    for uid in 2..=4 {
        let text = filler(15_000);
        mail.push(answering(1, message(uid, "Re: Lease", &text)));
    }
    let (app, _, mut client) = reader(mail).await;
    let conversation = con(&app, "Lease");
    let answer = read(&mut client, &conversation).await;
    assert_eq!(messages(&answer).len(), 2, "the answer has room for two");
    let entry = &entries(&app)[0];
    assert_eq!(entry.returned, Some(2));

    let shown = app.core.agent_handed_over(entry.id).unwrap();

    assert_eq!((shown.given, shown.now), (2, 4));
    assert_eq!(shown.messages.len(), 4);
    // A message that came since the read is in it, and is counted as such.
    let late = answering(1, message(5, "Re: Lease", "One more thing."));
    arrive(&app, vec![late]);
    let shown = app.core.agent_handed_over(entry.id).unwrap();
    assert_eq!((shown.given, shown.now), (2, 5));
    assert_eq!(
        serde_json::to_value(&shown).unwrap()["given"],
        json!(2),
        "a whole number"
    );
}

/// A read is listed before its answer is made. When the conversation turns
/// out to let someone in only then, the read stays in the list without an
/// answer, and nothing of the mail is shown as handed over.
#[tokio::test]
async fn a_read_whose_answer_never_left_has_nothing_to_show() {
    let code = message(1, "Your lantern code", "Your sign-in code is 481516.");
    let (app, _, mut client) = reader(vec![code]).await;
    let store = &app.core.store;
    let id = thread(&app, "Your lantern code");
    let stale = LookedAt::new(&store.thread(id).unwrap(), false, |_| false);
    store.note_letting_in(&[stale]).unwrap();
    let conversation = con(&app, "Your lantern code");
    let result = client
        .call("read", json!({ "conversation": conversation }))
        .await;
    refusal(&result);
    let listed = entries(&app);
    let begun = listed
        .iter()
        .find(|entry| entry.tool == AgentTool::Read && entry.refusal.is_none())
        .expect("the read is listed");
    assert_eq!(begun.returned, None);

    let error = app.core.agent_handed_over(begun.id).unwrap_err();

    assert_eq!(error.code, "agent_entry");
    assert!(!error.message.contains("481516"));
    // Nor does the mail window count it as read.
    assert_eq!(app.core.agents_state().unwrap().news, AgentNews::default());
}

#[tokio::test]
async fn only_a_read_that_was_answered_and_is_still_there_can_be_shown() {
    let (app, _, mut client) = reader(vec![message(1, "Lease", "Ready.")]).await;
    search(&mut client, "lease").await;
    let unknown = format!("con_{}_999", mailbox(&app));
    let none = client
        .call("read", json!({ "conversation": unknown }))
        .await;
    refusal(&none);
    read(&mut client, &con(&app, "Lease")).await;
    let listed = entries(&app);
    let [answered, refused, searched] = &listed[..] else {
        panic!("three entries: {listed:?}");
    };
    assert!(refused.refusal.is_some());
    assert_eq!(searched.tool, AgentTool::Search);

    for not_a_read in [refused.id, searched.id, 9_999, i64::MAX] {
        let error = app.core.agent_handed_over(not_a_read).unwrap_err();
        assert_eq!(error.code, "agent_entry", "{not_a_read}");
    }
    app.core.agent_handed_over(answered.id).unwrap();

    // The conversation is deleted for good. Its entry stays.
    let lease = thread(&app, "Lease");
    let store = &app.core.store;
    store.apply(&[lease], &ThreadAction::Delete, now()).unwrap();
    store
        .apply(&[lease], &ThreadAction::DeleteForever, now())
        .unwrap();
    let gone = app.core.agent_handed_over(answered.id).unwrap_err();
    assert_eq!(gone.code, "agent_mail_gone");
    assert_eq!(
        gone.message,
        "This conversation is no longer in Deskpost, so what was handed over cannot be shown again."
    );
}

#[tokio::test]
async fn the_settings_say_how_many_connections_were_refused_for_want_of_a_key() {
    let (app, _, key) = desk();
    assert_eq!(app.core.agents_state().unwrap().refused, 0);
    for wrong in [
        "deskpost_agent_".to_owned() + &"0".repeat(64),
        "no key".into(),
    ] {
        let mut client = Client::connect(&app).await;
        client.hear().await.expect("says its version");
        client.show(&wrong).await.expect("says why");
    }
    // A key that is let in is not counted.
    let _known = Client::known(&app, &key, Era::Now).await;

    assert_eq!(app.core.agents_state().unwrap().refused, 2);
}

/// The window is told once for each call that was answered, after its entry
/// is kept. C18: it is told nothing that shows a message.
#[tokio::test]
async fn the_window_is_told_of_each_call_that_was_answered() {
    let (app, _, mut client) = reader(vec![message(1, "Lease", "Ready.")]).await;
    lock(&app.events).clear();

    search(&mut client, "lease").await;

    assert_eq!(activity(&app), 1);
    assert_eq!(entries(&app).len(), 1, "it is listed by then");
    read(&mut client, &con(&app, "Lease")).await;
    assert_eq!(activity(&app), 2);
    // A call that is refused and listed is told too.
    let archive = json!({ "conversations": [con(&app, "Lease")], "action": "archive" });
    refusal(&client.call("change", archive).await);
    assert_eq!(activity(&app), 3);
    assert_eq!(entries(&app).len(), 3);
    // `accounts` is not listed, and the time of the last use is new.
    client.call("accounts", json!({})).await;
    assert_eq!(activity(&app), 4);
    // What does not pass the first step of the gate is neither listed nor
    // told: an id of another mailbox, and a call of a paused agent.
    let elsewhere = json!({ "conversation": format!("con_{}_1", "0".repeat(32)) });
    refusal(&client.call("read", elsewhere).await);
    assert_eq!(activity(&app), 4);
    assert_eq!(entries(&app).len(), 3);
    assert!(app.notices().is_empty(), "no message is shown");
    assert!(app.told_of_mail().is_empty(), "and no mail is loaded again");
}
