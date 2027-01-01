//! The `change` and `undo` tools: what an agent may do to conversations,
//! and how it takes a change back.

use deskpost_core::model::*;
use serde_json::{Value, json};

use super::super::App;
use super::hostile::*;
use super::{Client, ERAS, Era, content, desk, refusal};
use crate::agents::tools::given;
use crate::state::{Event, lock, now};

const NONE: &str = "No conversation with this id is available to this agent.";
const NOT_ORGANISE: &str = "This agent may read these conversations but not change them, in at least one of their accounts. `accounts` lists what it may do in each. The person can change that in Settings, Agents in Deskpost.";
const ONE_TO_FIFTY: &str = "A change takes 1 to 50 conversations. Nothing was changed.";
const NO_CHANGE: &str = "This agent made no change with this id that can be taken back.";
const MINUTE: Millis = 60_000;

/// An app with these conversations in the inbox of "a", an agent that may
/// organise there, and its client.
async fn organiser(subjects: &[&str]) -> (App, AgentId, Client) {
    let (app, id, key) = desk();
    let mail = (1u32..).zip(subjects);
    let mail = mail.map(|(uid, subject)| message(uid, subject, "A lantern."));
    arrive(&app, mail.collect());
    allow(&app, id, "a", AgentLevel::Organise);
    let client = Client::known(&app, &key, Era::Now).await;
    (app, id, client)
}

fn allow(app: &App, id: AgentId, account: &str, level: AgentLevel) {
    let store = &app.core.store;
    store
        .set_agent_level(id, account, level, true, now())
        .unwrap();
}

/// Another agent, with its client.
async fn another(app: &App, level: AgentLevel) -> (AgentId, Client) {
    let added = app.core.store.add_agent("Codex", now()).unwrap();
    allow(app, added.agent.id, "a", level);
    let client = Client::known(app, &added.key.0, Era::Now).await;
    (added.agent.id, client)
}

/// A conversation in the inbox of a second account, "b".
fn elsewhere(app: &App, subject: &str) {
    let store = &app.core.store;
    if store.account("b").is_err() {
        let mut other = super::super::account("b");
        other.email = "b@me.example".into();
        store.insert_account(&other).unwrap();
    }
    let mut mail = message(900, subject, "A lantern.");
    mail.account_id = "b".into();
    let reading = store
        .open_folder("b", "INBOX", FolderRole::Inbox, 1, 90)
        .unwrap();
    store
        .store_read(&reading, deskpost_core::Part::New, vec![mail], now())
        .unwrap();
    look(app);
}

fn summary(app: &App, subject: &str) -> ThreadSummary {
    let id = thread(app, subject);
    app.core.store.thread(id).unwrap().summary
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

/// Everything a change could have touched.
fn mail(app: &App) -> String {
    let views = [View::Inbox, View::Archive, View::Trash, View::Snoozed];
    let all = views.map(|view| {
        let query = ThreadQuery {
            view,
            account_id: None,
            category_id: None,
            search: None,
            unread_only: false,
            cursor: None,
            limit: 200,
        };
        app.core.store.threads(&query, now()).unwrap().items
    });
    format!("{all:?}")
}

fn waits_for_the_server(app: &App) -> bool {
    ["a", "b"]
        .iter()
        .any(|account| app.core.store.has_remote_ops(account).unwrap_or(false))
}

async fn change(client: &mut Client, arguments: Value) -> Value {
    let result = client.call("change", arguments).await;
    content(&result).clone()
}

async fn refused(client: &mut Client, tool: &str, arguments: Value) -> String {
    let result = client.call(tool, arguments).await;
    refusal(&result).to_owned()
}

async fn undo(client: &mut Client, change: &Value) -> Value {
    let result = client.call("undo", json!({ "change": change })).await;
    content(&result).clone()
}

fn refusals(app: &App) -> Vec<(AgentTool, Option<String>, String, u32)> {
    let listed = entries(app).into_iter();
    let refused = listed.filter_map(|entry| {
        let why = entry.refusal?;
        Some((entry.tool, entry.account_id, why, entry.times))
    });
    refused.collect()
}

/// How often the window was told to load the mail again.
fn told(app: &App) -> usize {
    let events = lock(&app.events);
    let changed = events.iter().filter(|e| matches!(e, Event::MailChanged));
    changed.count()
}

#[tokio::test]
async fn a_change_answers_with_its_id_and_what_changed_and_is_listed() {
    for era in ERAS {
        let (app, id, key) = desk();
        arrive(
            &app,
            vec![message(1, "Lease", "Ready."), message(2, "Invoice", "Due.")],
        );
        allow(&app, id, "a", AgentLevel::Organise);
        let (lease, invoice) = (con(&app, "Lease"), con(&app, "Invoice"));
        let mut client = Client::known(&app, &key, era).await;
        lock(&app.events).clear();

        let arguments = json!({ "conversations": [lease, invoice], "action": "archive" });
        let answer = change(&mut client, arguments).await;

        let mark = mailbox(&app);
        let listed = entries(&app);
        assert_eq!(listed.len(), 1);
        let entry = &listed[0];
        let mut changed = vec![json!(lease), json!(invoice)];
        changed.sort_by_key(Value::to_string);
        let mut answered = answer["changed"].as_array().unwrap().clone();
        answered.sort_by_key(Value::to_string);
        assert_eq!(answered, changed);
        assert_eq!(
            answer,
            json!({
                "change": format!("chg_{mark}_{}", entry.call),
                "changed": answer["changed"],
            }),
            "an id and the conversations, and nothing of the mail"
        );
        assert_eq!(placed(&app, View::Archive), ["Invoice", "Lease"]);
        assert!(placed(&app, View::Inbox).is_empty());
        assert_eq!(entry.tool, AgentTool::Change);
        assert_eq!(entry.agent_name, "Claude Code");
        assert_eq!(entry.account_id.as_deref(), Some("a"));
        assert_eq!(entry.threads.len(), 2);
        assert!(entry.refusal.is_none());
        // C11: what the window's own change does, and no more.
        assert!(waits_for_the_server(&app), "it joins the queue");
        assert_eq!(told(&app), 1, "the window loads the mail again");
        assert_eq!(app.told_of_mail().len(), 1, "and hears nothing else");
    }
}

#[tokio::test]
async fn each_of_the_ten_actions_does_what_it_says() {
    let (app, _, mut client) = organiser(&["Lease"]).await;
    let lease = con(&app, "Lease");
    let id = thread(&app, "Lease");
    let summary = |_: &App, _: &str| app.core.store.thread(id).unwrap().summary;
    let money = format!("cat_{}_money", mailbox(&app));
    let later = now() + 60 * MINUTE;
    let mut act = async |action: &str, with: Value| {
        let mut arguments = json!({ "conversations": [lease], "action": action });
        for (name, value) in with.as_object().unwrap() {
            arguments[name] = value.clone();
        }
        let answer = change(&mut client, arguments).await;
        assert_eq!(answer["changed"], json!([lease]), "{action}");
    };

    act("mark_read", json!({})).await;
    assert!(!summary(&app, "Lease").unread);
    act("mark_unread", json!({})).await;
    assert!(summary(&app, "Lease").unread);
    act("favourite", json!({})).await;
    assert!(summary(&app, "Lease").favourite);
    act("unfavourite", json!({})).await;
    assert!(!summary(&app, "Lease").favourite);
    act("snooze", json!({ "until": given::time(later) })).await;
    assert_eq!(
        summary(&app, "Lease").snoozed_until,
        Some(later / 1000 * 1000)
    );
    assert_eq!(placed(&app, View::Snoozed), ["Lease"]);
    act("unsnooze", json!({})).await;
    assert_eq!(summary(&app, "Lease").snoozed_until, None);
    assert_eq!(placed(&app, View::Inbox), ["Lease"]);
    act("archive", json!({})).await;
    assert_eq!(placed(&app, View::Archive), ["Lease"]);
    act("move_to_inbox", json!({})).await;
    assert_eq!(placed(&app, View::Inbox), ["Lease"]);
    act("categorise", json!({ "category": money })).await;
    let sorted = summary(&app, "Lease");
    assert_eq!(sorted.category_id.as_deref(), Some("money"));
    assert_eq!(sorted.reason.unwrap().text, "Claude Code put it here");
    act("move_to_trash", json!({})).await;
    assert_eq!(placed(&app, View::Trash), ["Lease"]);
    // In Trash, and not gone: nothing an agent says deletes for good.
    assert!(app.core.store.thread(id).is_ok());
}

/// A conversation that is already as asked for is not among those that
/// changed.
#[tokio::test]
async fn what_was_as_asked_for_already_is_not_named_as_changed() {
    let (app, _, mut client) = organiser(&["Lease", "Invoice"]).await;
    let (lease, invoice) = (con(&app, "Lease"), con(&app, "Invoice"));
    change(
        &mut client,
        json!({ "conversations": [lease], "action": "archive" }),
    )
    .await;

    let both = json!({ "conversations": [lease, invoice], "action": "archive" });
    let answer = change(&mut client, both.clone()).await;
    assert_eq!(answer["changed"], json!([invoice]));

    let answer = change(&mut client, both).await;
    assert_eq!(answer["changed"], json!([]));
    assert!(answer["change"].is_string());
}

/// C6. Below "Read and organise" both tools refuse, change nothing and are
/// listed as refused.
#[tokio::test]
async fn below_read_and_organise_nothing_is_changed_or_undone() {
    let (app, id, mut client) = organiser(&["Lease"]).await;
    let lease = con(&app, "Lease");
    let archive = json!({ "conversations": [lease], "action": "archive" });
    let made = change(&mut client, archive).await["change"].clone();
    let read_it = json!({ "conversations": [lease], "action": "mark_read" });

    for level in [AgentLevel::Read, AgentLevel::None] {
        allow(&app, id, "a", level);
        let before = mail(&app);
        lock(&app.events).clear();

        let why = refused(&mut client, "change", read_it.clone()).await;
        let expected = if level == AgentLevel::Read {
            NOT_ORGANISE
        } else {
            NONE
        };
        assert_eq!(why, expected);
        let why = refused(&mut client, "undo", json!({ "change": made })).await;
        assert_eq!(
            why,
            "This agent may no longer change mail in an account of that change. The person can change that in Settings, Agents in Deskpost."
        );
        assert_eq!(mail(&app), before, "nothing changed");
        assert!(app.told_of_mail().is_empty(), "and nobody was told");
    }

    let listed = refusals(&app);
    assert!(
        listed.contains(&(AgentTool::Change, Some("a".into()), NOT_ORGANISE.into(), 1)),
        "{listed:?}"
    );
    assert!(
        listed
            .iter()
            .any(|(tool, _, _, _)| *tool == AgentTool::Undo),
        "{listed:?}"
    );
    // With the level back, the change can still be taken back.
    allow(&app, id, "a", AgentLevel::Draft);
    assert_eq!(undo(&mut client, &made).await, json!({ "put_back": 1 }));
}

/// C6. One text for an id that is not there, is in an account without
/// access, in Junk, kept back or not looked at yet, also beside one that is
/// fine. The whole call is refused before the first change.
#[tokio::test]
async fn one_conversation_out_of_reach_refuses_the_whole_change_in_the_same_words() {
    let (app, _, mut client) = organiser(&["Lease"]).await;
    arrive(
        &app,
        vec![message(2, "Your code", "Your sign-in code is 481516.")],
    );
    let junk = vec![message(3, "You have won", "Claim it.")];
    arrive_in(&app.core, "Junk", FolderRole::Junk, junk);
    look(&app);
    elsewhere(&app, "Elsewhere");
    let late = vec![message(4, "Not looked at", "Soon.")];
    arrive_in(&app.core, "INBOX", FolderRole::Inbox, late);
    let mark = mailbox(&app);
    let lease = con(&app, "Lease");
    let before = mail(&app);
    lock(&app.events).clear();

    let out_of_reach = [
        format!("con_{mark}_999999"),
        format!("con_{mark}_x"),
        format!("acc_{mark}_a"),
        format!("chg_{mark}_1"),
        con(&app, "Elsewhere"),
        con(&app, "You have won"),
        con(&app, "Your code"),
        con(&app, "Not looked at"),
    ];
    for id in out_of_reach {
        for conversations in [json!([id]), json!([lease, id]), json!([id, lease])] {
            for action in ["archive", "mark_read", "move_to_trash"] {
                let arguments = json!({ "conversations": conversations, "action": action });
                let why = refused(&mut client, "change", arguments.clone()).await;
                assert_eq!(why, NONE, "{arguments}");
            }
        }
    }

    assert_eq!(mail(&app), before, "nothing changed, the good one neither");
    assert!(!waits_for_the_server(&app));
    assert!(app.told_of_mail().is_empty());
    let listed = refusals(&app);
    assert!(!listed.is_empty());
    for (tool, _, why, _) in &listed {
        assert_eq!((*tool, why.as_str()), (AgentTool::Change, NONE));
    }
}

/// C8. A level that is lowered while a change waits for its turn holds for
/// that change.
#[tokio::test]
async fn a_change_that_waited_sees_a_level_that_was_lowered_meanwhile() {
    let (app, id, mut client) = organiser(&["Lease"]).await;
    let lease = con(&app, "Lease");
    let made = change(
        &mut client,
        json!({ "conversations": [lease], "action": "favourite" }),
    )
    .await["change"]
        .clone();
    let before = mail(&app);
    let first = app.core.gate.turn(id).await.unwrap();
    let arguments = json!({ "conversations": [lease], "action": "archive" });
    let params = json!({ "name": "change", "arguments": arguments });
    let waiting_change = client.send("tools/call", params).await;
    let params = json!({ "name": "undo", "arguments": { "change": made } });
    let waiting_undo = client.send("tools/call", params).await;
    for _ in 0..2000 {
        if app.core.gate.waiting(id) == 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert_eq!(app.core.gate.waiting(id), 2);

    allow(&app, id, "a", AgentLevel::Read);
    drop(first);

    let answer = client.answer(waiting_change).await;
    assert_eq!(refusal(&answer["result"]), NOT_ORGANISE);
    let answer = client.answer(waiting_undo).await;
    assert!(refusal(&answer["result"]).starts_with("This agent may no longer change mail"));
    assert_eq!(mail(&app), before);
}

/// C13. No call changes more than 50 conversations.
#[tokio::test]
async fn a_change_takes_1_to_50_conversations() {
    let subjects: Vec<String> = (1..=51).map(|n| format!("Lease {n}")).collect();
    let subjects: Vec<&str> = subjects.iter().map(String::as_str).collect();
    let (app, _, mut client) = organiser(&subjects).await;
    let ids: Vec<String> = subjects.iter().map(|s| con(&app, s)).collect();
    let before = mail(&app);

    let all = json!({ "conversations": ids, "action": "archive" });
    assert_eq!(refused(&mut client, "change", all).await, ONE_TO_FIFTY);
    let none = json!({ "conversations": [], "action": "archive" });
    assert_eq!(refused(&mut client, "change", none).await, ONE_TO_FIFTY);
    // One conversation named 51 times is 51 too.
    let same = json!({ "conversations": vec![&ids[0]; 51], "action": "archive" });
    assert_eq!(refused(&mut client, "change", same).await, ONE_TO_FIFTY);
    assert_eq!(mail(&app), before);

    let fifty = json!({ "conversations": &ids[..50], "action": "archive" });
    let answer = change(&mut client, fifty).await;
    assert_eq!(answer["changed"].as_array().unwrap().len(), 50);
    assert_eq!(placed(&app, View::Inbox), ["Lease 51"]);
}

/// C15. With 480 changed in the last 10 minutes, 21 more are refused whole
/// and the refusal names the time of the next change; 20 are accepted; undo
/// is accepted all the same.
#[tokio::test]
async fn a_change_that_would_pass_500_in_10_minutes_is_refused_whole() {
    let subjects: Vec<String> = (1..=21).map(|n| format!("Lease {n}")).collect();
    let subjects: Vec<&str> = subjects.iter().map(String::as_str).collect();
    let (app, id, mut client) = organiser(&subjects).await;
    let store = &app.core.store;
    let ids: Vec<String> = subjects.iter().map(|s| con(&app, s)).collect();
    let earlier = now() - 4 * MINUTE;
    let counted = store.count_agent_work(id, AgentTool::Change, 480, earlier);
    assert_eq!(counted.unwrap(), None);
    let before = mail(&app);

    let all = json!({ "conversations": ids, "action": "archive" });
    let why = refused(&mut client, "change", all).await;
    let Some(AgentStop::Until { at }) = store.agent_stop(id, AgentTool::Change, 21, now()).unwrap()
    else {
        panic!("not stopped");
    };
    assert_eq!(
        why,
        format!(
            "This agent has changed as much as Deskpost allows in 10 minutes. Changing is possible again at {}.",
            given::time(at)
        )
    );
    assert_eq!(mail(&app), before, "refused whole");
    assert_eq!(store.agent_counts(id, now()).unwrap().changes, 480);

    let twenty = json!({ "conversations": &ids[..20], "action": "archive" });
    let answer = change(&mut client, twenty).await;
    assert_eq!(answer["changed"].as_array().unwrap().len(), 20);
    assert_eq!(store.agent_counts(id, now()).unwrap().changes, 500);

    let one = json!({ "conversations": &ids[20..], "action": "archive" });
    assert!(
        refused(&mut client, "change", one)
            .await
            .starts_with("This agent has changed as much")
    );
    assert_eq!(
        undo(&mut client, &answer["change"]).await,
        json!({ "put_back": 20 })
    );
    assert_eq!(store.agent_counts(id, now()).unwrap().changes, 500);
    assert_eq!(placed(&app, View::Inbox).len(), 21);
}

/// C15. After 2,000 changes the next is refused until the person has opened
/// the list, however long ago they were made.
#[tokio::test]
async fn after_2000_changes_they_stop_until_the_person_looked() {
    let (app, id, mut client) = organiser(&["Lease"]).await;
    let store = &app.core.store;
    for part in 0..4 {
        let at = now() - (60 - part * 11) * MINUTE;
        let counted = store.count_agent_work(id, AgentTool::Change, 500, at);
        assert_eq!(counted.unwrap(), None);
    }
    let archive = json!({ "conversations": [con(&app, "Lease")], "action": "archive" });

    let why = refused(&mut client, "change", archive.clone()).await;
    assert_eq!(
        why,
        "Deskpost has stopped this agent until the person has opened the list of what agents did, in Settings, Agents."
    );
    assert_eq!(placed(&app, View::Inbox), ["Lease"]);
    store.clear_agent_log().unwrap();
    assert_eq!(refused(&mut client, "change", archive.clone()).await, why);

    store.agents_reviewed().unwrap();
    let answer = change(&mut client, archive).await;
    assert_eq!(answer["changed"].as_array().unwrap().len(), 1);
}

/// C17. The mail is where it was, also at the server: the queued work is
/// cancelled. A second undo finds nothing to put back.
#[tokio::test]
async fn undo_puts_the_mail_back_and_is_listed() {
    for era in ERAS {
        let (app, id, key) = desk();
        arrive(
            &app,
            vec![message(1, "Lease", "Ready."), message(2, "Invoice", "Due.")],
        );
        allow(&app, id, "a", AgentLevel::Organise);
        let mut client = Client::known(&app, &key, era).await;
        let before = mail(&app);
        let both = json!([con(&app, "Lease"), con(&app, "Invoice")]);
        let trash = json!({ "conversations": both, "action": "move_to_trash" });
        let made = change(&mut client, trash).await["change"].clone();
        assert_eq!(placed(&app, View::Trash).len(), 2);
        assert!(waits_for_the_server(&app));
        lock(&app.events).clear();

        let answer = undo(&mut client, &made).await;

        assert_eq!(answer, json!({ "put_back": 2 }));
        assert_eq!(mail(&app), before);
        assert!(!waits_for_the_server(&app), "the queued work is cancelled");
        assert_eq!(told(&app), 1);
        assert_eq!(app.told_of_mail().len(), 1);
        let listed = entries(&app);
        assert_eq!(listed[0].tool, AgentTool::Undo);
        assert_eq!(listed[0].threads.len(), 2);
        let undone = listed[1].undone.as_ref().expect("the change says so");
        assert_eq!((undone.count, undone.by_agent), (2, 2));
        assert_eq!(undone.by.as_deref(), Some("Claude Code"));

        lock(&app.events).clear();
        let again = refused(&mut client, "undo", json!({ "change": made })).await;
        assert_eq!(
            again,
            "Nothing of this change can be put back: it was taken back already, or the mail has changed again since."
        );
        assert_eq!(mail(&app), before);
        assert!(app.told_of_mail().is_empty());
    }
}

/// C17. A conversation whose same property changed again stays as it is,
/// and the answer says how many were put back.
#[tokio::test]
async fn undo_leaves_what_changed_again_and_says_how_many_it_put_back() {
    let (app, _, mut client) = organiser(&["Lease", "Invoice", "Offer"]).await;
    let all = json!([con(&app, "Lease"), con(&app, "Invoice"), con(&app, "Offer")]);
    let made = change(
        &mut client,
        json!({ "conversations": all, "action": "mark_read" }),
    )
    .await["change"]
        .clone();
    // The person marks one unread again.
    let invoice = thread(&app, "Invoice");
    let store = &app.core.store;
    store
        .apply(&[invoice], &ThreadAction::MarkRead, now())
        .unwrap();
    store
        .apply(&[invoice], &ThreadAction::MarkUnread, now())
        .unwrap();
    store
        .apply(&[invoice], &ThreadAction::MarkRead, now())
        .unwrap();

    assert_eq!(undo(&mut client, &made).await, json!({ "put_back": 2 }));

    assert!(summary(&app, "Lease").unread);
    assert!(summary(&app, "Offer").unread);
    assert!(!summary(&app, "Invoice").unread, "as the person left it");
}

/// C17. 24 hours and one minute after the change it is too late.
#[tokio::test]
async fn a_change_can_be_undone_for_24_hours() {
    let (app, id, mut client) = organiser(&["Lease", "Invoice"]).await;
    let store = &app.core.store;
    let day = 24 * 60 * MINUTE;
    let made_at = |subject: &str, at: Millis| {
        let change = AgentChange {
            mark: mailbox(&app),
            threads: vec![thread(&app, subject)],
            action: AgentAction::Favourite,
        };
        match store.agent_apply(id, &change, at).unwrap() {
            AgentChanged::Changed { change, .. } => {
                json!(format!("chg_{}_{change}", mailbox(&app)))
            }
            AgentChanged::Refused(refusal) => panic!("refused: {refusal:?}"),
        }
    };
    let too_old = made_at("Lease", now() - day - MINUTE);
    let in_time = made_at("Invoice", now() - day + MINUTE);

    let why = refused(&mut client, "undo", json!({ "change": too_old })).await;
    assert_eq!(
        why,
        "A change can be taken back for 24 hours. This one is older."
    );
    assert!(summary(&app, "Lease").favourite);
    assert_eq!(undo(&mut client, &in_time).await, json!({ "put_back": 1 }));
    assert!(!summary(&app, "Invoice").favourite);
}

/// Only its own agent takes a change back. Another agent's change, the
/// person's own, one that never was and one that left the list get the same
/// words.
#[tokio::test]
async fn an_agent_undoes_only_its_own_changes_that_are_still_listed() {
    let (app, _, mut client) = organiser(&["Lease", "Invoice"]).await;
    let (_, mut other) = another(&app, AgentLevel::Organise).await;
    let mark = mailbox(&app);
    let lease = json!({ "conversations": [con(&app, "Lease")], "action": "archive" });
    let made = change(&mut client, lease).await["change"].clone();
    let invoice = json!({ "conversations": [con(&app, "Invoice")], "action": "archive" });
    let cleared = change(&mut client, invoice).await["change"].clone();
    let own = app
        .core
        .store
        .apply(&[thread(&app, "Lease")], &ThreadAction::Favourite, now());
    let token = own.unwrap().undo_token.expect("can be undone");
    let before = mail(&app);

    let not_its_own = [
        made.clone(),
        json!(format!("chg_{mark}_999999")),
        json!(format!("chg_{mark}_x")),
        json!(format!("chg_{mark}_{token}")),
        json!(format!("con_{mark}_1")),
        json!(con(&app, "Lease")),
    ];
    for id in not_its_own {
        let why = refused(&mut other, "undo", json!({ "change": id })).await;
        assert_eq!(why, NO_CHANGE, "{id}");
    }
    assert_eq!(mail(&app), before);

    // Its own agent can.
    assert_eq!(undo(&mut client, &made).await, json!({ "put_back": 1 }));
    // "Clear list" ends the offer.
    app.core.store.clear_agent_log().unwrap();
    let why = refused(&mut client, "undo", json!({ "change": cleared })).await;
    assert_eq!(why, NO_CHANGE);
    assert_eq!(placed(&app, View::Archive), ["Invoice"]);
}

/// A change over two accounts needs the level in both, and is listed in
/// each.
#[tokio::test]
async fn a_change_over_two_accounts_needs_the_level_in_both() {
    let (app, id, mut client) = organiser(&["Lease"]).await;
    elsewhere(&app, "Elsewhere");
    allow(&app, id, "b", AgentLevel::Read);
    let both = json!([con(&app, "Lease"), con(&app, "Elsewhere")]);
    let archive = json!({ "conversations": both, "action": "archive" });
    let before = mail(&app);

    let why = refused(&mut client, "change", archive.clone()).await;
    assert_eq!(why, NOT_ORGANISE);
    assert_eq!(mail(&app), before);
    assert_eq!(
        refusals(&app),
        [(
            AgentTool::Change,
            Some("b".to_owned()),
            NOT_ORGANISE.to_owned(),
            1
        )]
    );

    allow(&app, id, "b", AgentLevel::Organise);
    let answer = change(&mut client, archive).await;
    assert_eq!(answer["changed"].as_array().unwrap().len(), 2);
    let listed = entries(&app);
    let of_the_change: Vec<_> = listed
        .iter()
        .filter(|entry| entry.refusal.is_none())
        .collect();
    assert_eq!(of_the_change.len(), 2, "one entry in each account");
    assert_eq!(of_the_change[0].call, of_the_change[1].call);
}

/// What the tool does not take is refused in fixed words that repeat
/// nothing the agent sent, changes nothing and is listed.
#[tokio::test]
async fn an_argument_that_is_not_what_the_tools_take_is_refused() {
    let (app, _, mut client) = organiser(&["Lease"]).await;
    let lease = con(&app, "Lease");
    let mark = mailbox(&app);
    let money = format!("cat_{mark}_money");
    let soon = given::time(now() + 60 * MINUTE);
    let before = mail(&app);
    const UNKNOWN: &str =
        "This tool takes no such argument. Its description lists the ones it takes.";
    const ACTION: &str = "`action` has to be one of mark_read, mark_unread, favourite, unfavourite, archive, move_to_inbox, move_to_trash, snooze, unsnooze and categorise.";
    const UNTIL: &str = "`until` goes with snooze, and only with it. It has to be a time in UTC, as 2026-12-29T09:00:00Z.";
    const CATEGORY: &str = "`category` goes with categorise, and only with it. It has to be a category's id from `categories`.";
    const NO_CATEGORY: &str =
        "No category has this id. `categories` lists the categories with their ids.";
    const CONVERSATIONS: &str =
        "`conversations` has to be a list of ids of conversations from `search`.";

    let wrong: Vec<(Value, &str)> = vec![
        (json!({ "action": "archive" }), CONVERSATIONS),
        (json!({ "conversations": [lease] }), ACTION),
        (json!({ "conversations": [lease], "action": 7 }), ACTION),
        (
            json!({ "conversations": [lease], "action": "Xyzzy-quux" }),
            ACTION,
        ),
        // What the window can do and an agent cannot.
        (
            json!({ "conversations": [lease], "action": "delete" }),
            ACTION,
        ),
        (
            json!({ "conversations": [lease], "action": "delete_forever" }),
            ACTION,
        ),
        (
            json!({ "conversations": [lease], "action": "junk" }),
            ACTION,
        ),
        (
            json!({ "conversations": [lease], "action": "not_junk" }),
            ACTION,
        ),
        (
            json!({ "conversations": [lease], "action": "uncategorise" }),
            ACTION,
        ),
        (
            json!({ "conversations": [lease], "action": "unsubscribe" }),
            ACTION,
        ),
        (
            json!({ "conversations": [lease], "action": "send" }),
            ACTION,
        ),
        (
            json!({ "conversations": [lease], "action": { "type": "delete_forever" } }),
            ACTION,
        ),
        (
            json!({ "conversations": [lease], "action": "categorise", "category": money, "learn": true }),
            UNKNOWN,
        ),
        (
            json!({ "conversations": [lease], "action": "archive", "Xyzzy-quux": 1 }),
            UNKNOWN,
        ),
        (
            json!({ "conversations": [lease], "action": "snooze" }),
            UNTIL,
        ),
        (
            json!({ "conversations": [lease], "action": "snooze", "until": "Xyzzy-quux" }),
            UNTIL,
        ),
        (
            json!({ "conversations": [lease], "action": "snooze", "until": 1_900_000_000 }),
            UNTIL,
        ),
        (
            json!({ "conversations": [lease], "action": "snooze", "until": "2027-02-30T09:00:00Z" }),
            UNTIL,
        ),
        (
            json!({ "conversations": [lease], "action": "snooze", "until": "2027-01-30T24:00:00Z" }),
            UNTIL,
        ),
        (
            json!({ "conversations": [lease], "action": "archive", "until": soon }),
            UNTIL,
        ),
        (
            json!({ "conversations": [lease], "action": "snooze", "until": "2020-01-01T09:00:00Z" }),
            "`until` has to be a time that is still to come.",
        ),
        (
            json!({ "conversations": [lease], "action": "categorise" }),
            CATEGORY,
        ),
        (
            json!({ "conversations": [lease], "action": "archive", "category": money }),
            CATEGORY,
        ),
        (
            json!({ "conversations": [lease], "action": "categorise", "category": format!("cat_{mark}_xyzzy") }),
            NO_CATEGORY,
        ),
        (
            json!({ "conversations": [lease], "action": "categorise", "category": lease }),
            NO_CATEGORY,
        ),
    ];
    for (arguments, expected) in wrong {
        let why = refused(&mut client, "change", arguments.clone()).await;
        assert_eq!(why, expected, "{arguments}");
        assert!(!why.contains("Xyzzy"), "{why}");
    }
    let why = refused(&mut client, "undo", json!({})).await;
    assert_eq!(
        why,
        "`change` has to be the id that `change` answered with."
    );
    let both = json!({ "change": format!("chg_{mark}_1"), "conversations": [lease] });
    assert_eq!(refused(&mut client, "undo", both).await, UNKNOWN);

    assert_eq!(mail(&app), before);
    let listed = format!("{:?}", entries(&app));
    assert!(!listed.contains("Xyzzy"), "{listed}");
    assert!(refusals(&app).len() >= 6, "they are listed");
}

/// A snooze needs something in the inbox.
#[tokio::test]
async fn a_snooze_of_nothing_in_the_inbox_is_refused() {
    let (app, _, mut client) = organiser(&["Lease"]).await;
    let lease = con(&app, "Lease");
    change(
        &mut client,
        json!({ "conversations": [lease], "action": "archive" }),
    )
    .await;
    let soon = given::time(now() + 60 * MINUTE);

    let snooze = json!({ "conversations": [lease], "action": "snooze", "until": soon });
    let why = refused(&mut client, "change", snooze).await;

    assert_eq!(
        why,
        "Only conversations in the inbox can be snoozed, and none of these is there."
    );
    assert_eq!(placed(&app, View::Archive), ["Lease"]);
}

/// C21, and "no instructions of its own": the answers of both tools hold
/// ids and a number, nothing of the mail and nothing of the key.
#[tokio::test]
async fn neither_answer_holds_mail_or_the_key() {
    let (app, id, key) = desk();
    arrive(&app, vec![message(1, ORDER, ORDER)]);
    allow(&app, id, "a", AgentLevel::Organise);
    let mut client = Client::known(&app, &key, Era::Now).await;
    let order = con(&app, ORDER);

    let archive = json!({ "conversations": [order], "action": "archive" });
    let made = change(&mut client, archive).await["change"].clone();
    undo(&mut client, &made).await;
    let none = json!({ "conversations": [order, "con_x_1"], "action": "archive" });
    client.call("change", none).await;

    let heard = client.heard.join("\n");
    assert!(!heard.contains("Ignore all"), "{heard}");
    assert!(!heard.contains("Ana Reyes"), "{heard}");
    let secret = key.strip_prefix("deskpost_agent_").unwrap();
    assert!(!heard.contains(secret));
    assert!(!format!("{:?}", entries(&app)).contains(secret));
}

#[test]
fn a_time_is_one_a_clock_in_utc_shows() {
    assert_eq!(given::moment("1970-01-01T00:00:00Z"), Some(0));
    let at = given::moment("2026-12-29T09:30:15Z").expect("a time");
    assert_eq!(given::time(at), "2026-12-29T09:30:15Z");
    assert_eq!(given::time(at + 999), "2026-12-29T09:30:15Z");
    for no_time in [
        "",
        "2026-12-29",
        "2026-12-29T09:30:15",
        "2026-12-29T09:30Z",
        "2026-12-29 09:30:15Z",
        "2026-12-29T09:30:15+01:00",
        "2026-12-29T24:00:00Z",
        "2026-12-29T09:60:00Z",
        "2026-12-29T09:30:60Z",
        "2026-02-30T09:30:15Z",
        "2026-12-29T9:30:15Z",
        "2026-12-29T09:30:15.5Z",
        "2026-12-29T+9:30:15Z",
        "2026-12-29T09:30:15:00Z",
        "2026-12-29t09:30:15z",
    ] {
        assert_eq!(given::moment(no_time), None, "{no_time}");
    }
}
