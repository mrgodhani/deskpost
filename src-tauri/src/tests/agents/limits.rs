//! The limits on what an agent does in 10 minutes and before the person has
//! looked, through the tools: the 61st search, the 201st read, the 51st
//! draft, 480 changes and 21 more, and 2,000 changes. The mailbox is in a
//! file, so that Sortwren can be closed and started again. Nothing gives an
//! agent its room back but time and the person: not "Clear list", a pause,
//! a new key, another connection or a restart.

use std::path::PathBuf;

use serde_json::{Value, json};
use sortwren_core::model::*;
use sortwren_core::{FileKey, Store};

use super::super::{App, account, app_with};
use super::hostile::*;
use super::{Client, Era, content, desk, refusal};
use crate::agents::tools::given;
use crate::state::now;

const MINUTE: Millis = 60_000;
const TEN_MINUTES: Millis = 10 * MINUTE;
const REVIEW: &str = "Sortwren has stopped this agent until the person has opened the list of what agents did, in Settings, Agents.";

/// One mailbox with an agent that has the highest level in "a", from one
/// run of Sortwren to the next.
struct Runs {
    folder: tempfile::TempDir,
    agent: AgentId,
    key: String,
}

impl Runs {
    /// With so many conversations in the inbox, "Lease 1" and so on.
    fn new(conversations: u32) -> (Self, App) {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::create(&folder.path().join("mail.db"), &Self::file_key()).unwrap();
        store.insert_account(&account("a")).unwrap();
        store.allow_agents(true).unwrap();
        let added = store.add_agent("Claude Code", now()).unwrap();
        let agent = added.agent.id;
        store
            .set_agent_level(agent, "a", AgentLevel::Draft, true, now())
            .unwrap();
        let app = app_with(store);
        let mail = (1..=conversations).map(|n| message(n, &format!("Lease {n}"), "A lantern."));
        arrive(&app, mail.collect());
        let runs = Self {
            folder,
            agent,
            key: added.key.0,
        };
        (runs, app)
    }

    fn path(&self) -> PathBuf {
        self.folder.path().join("mail.db")
    }

    fn file_key() -> FileKey {
        FileKey::new([1; 16], [2; 32])
    }

    /// Sortwren is closed and started again.
    fn again(&self, app: App, client: Client) -> App {
        drop(client);
        app.core.store.close().unwrap();
        drop(app);
        app_with(Store::open(&self.path(), &Self::file_key()).unwrap())
    }
}

/// The ids an agent has for the conversations in the inbox, the newest
/// first, and what the inbox holds.
fn inbox(app: &App) -> (Vec<String>, String) {
    let mut query = ThreadQuery {
        view: View::Inbox,
        account_id: None,
        category_id: None,
        search: None,
        unread_only: false,
        cursor: None,
        limit: 200,
    };
    let mut all = Vec::new();
    loop {
        let page = app.core.store.threads(&query, now()).unwrap();
        all.extend(page.items);
        query.cursor = page.next_cursor;
        if query.cursor.is_none() {
            break;
        }
    }
    let mark = mailbox(app);
    let ids = all.iter().map(|thread| format!("con_{mark}_{}", thread.id));
    (ids.collect(), format!("{all:?}"))
}

async fn answered(client: &mut Client, tool: &str, arguments: Value) -> Value {
    let result = client.call(tool, arguments).await;
    content(&result).clone()
}

async fn refused(client: &mut Client, tool: &str, arguments: Value) -> String {
    let result = client.call(tool, arguments).await;
    refusal(&result).to_owned()
}

fn counts(app: &App, agent: AgentId) -> AgentCounts {
    app.core.store.agent_counts(agent, now()).unwrap()
}

/// The time at which the store accepts this much of a tool's work again.
fn next(app: &App, agent: AgentId, tool: AgentTool, amount: u32) -> String {
    let stop = app.core.store.agent_stop(agent, tool, amount, now());
    match stop.unwrap() {
        Some(AgentStop::Until { at }) => given::time(at),
        other => panic!("not stopped for a time: {other:?}"),
    }
}

/// What one of the four kinds of work is refused with while its limit of
/// 10 minutes is reached, with the time the store names: a search, a read,
/// a change, a draft.
fn word(app: &App, agent: AgentId, limit: usize) -> String {
    let at = |tool| next(app, agent, tool, 1);
    match limit {
        0 => format!(
            "This agent has searched as much as Sortwren allows in 10 minutes. Searching is possible again at {}.",
            at(AgentTool::Search)
        ),
        1 => format!(
            "This agent has read as much as Sortwren allows in 10 minutes. Reading is possible again at {}.",
            at(AgentTool::Read)
        ),
        2 => format!(
            "This agent has changed as much as Sortwren allows in 10 minutes. Changing is possible again at {}.",
            at(AgentTool::Change)
        ),
        _ => format!(
            "This agent has written or changed as many drafts as Sortwren allows in 10 minutes. The next is possible at {}.",
            at(AgentTool::WriteDraft)
        ),
    }
}

fn words(app: &App, agent: AgentId) -> [String; 4] {
    [0, 1, 2, 3].map(|limit| word(app, agent, limit))
}

/// One more of everything: a search, a read, a change of one conversation,
/// a new draft and a change of a draft.
struct More {
    conversation: String,
    account: String,
    draft: Value,
    version: i64,
}

impl More {
    fn calls(&self) -> [(&'static str, Value, usize); 5] {
        [
            ("search", json!({ "query": "lantern" }), 0),
            ("read", json!({ "conversation": self.conversation }), 1),
            (
                "change",
                json!({ "conversations": [self.conversation], "action": "favourite" }),
                2,
            ),
            (
                "write_draft",
                json!({ "account": self.account, "kind": "new", "body": "Hello" }),
                3,
            ),
            (
                "change_draft",
                json!({ "draft": self.draft, "version": self.version, "body": "Once more" }),
                3,
            ),
        ]
    }

    /// Each is refused in the words of its limit, and nothing is counted or
    /// changed by asking.
    async fn all_refused(&self, app: &App, agent: AgentId, client: &mut Client, when: &str) {
        let before = (
            counts(app, agent),
            inbox(app).1,
            app.core.store.drafts().unwrap().len(),
        );
        let words = words(app, agent);
        for (tool, arguments, limit) in self.calls() {
            let why = refused(client, tool, arguments).await;
            assert_eq!(why, words[limit], "{tool} {when}");
        }
        let after = (
            counts(app, agent),
            inbox(app).1,
            app.core.store.drafts().unwrap().len(),
        );
        assert_eq!(after, before, "{when}");
    }
}

/// C15. The 61st search, the 201st read and the 51st draft in 10 minutes
/// are refused. With 480 conversations changed, a call for 21 is refused
/// whole and changes nothing, and a call for 20 is accepted. Undo is still
/// accepted. The refusal names the time of the next, which is the time the
/// store has for the settings page. "Clear list", a pause, a new level, a
/// new key, another connection and a restart reset none of it.
#[tokio::test]
async fn the_limits_of_10_minutes_hold_whatever_is_tried_but_waiting() {
    let (runs, app) = Runs::new(521);
    let agent = runs.agent;
    let mut client = Client::known(&app, &runs.key, Era::Now).await;
    let (ids, _) = inbox(&app);
    assert_eq!(ids.len(), 521);
    let account = format!("acc_{}_a", mailbox(&app));

    for nth in 1..=60 {
        let found = answered(&mut client, "search", json!({ "query": "lantern" })).await;
        assert_eq!(
            found["mail"]["conversations"].as_array().unwrap().len(),
            25,
            "{nth}"
        );
    }
    for nth in 0..200 {
        let read = json!({ "conversation": ids[nth % ids.len()] });
        answered(&mut client, "read", read).await;
    }
    let mut draft = Value::Null;
    for _ in 0..25 {
        let new = json!({ "account": account, "kind": "new", "body": "Hello" });
        draft = answered(&mut client, "write_draft", new).await["draft"].clone();
        let change = json!({ "draft": draft, "version": 1, "body": "More" });
        assert_eq!(
            answered(&mut client, "change_draft", change).await["version"],
            json!(2)
        );
    }
    let mut changes = Vec::new();
    for part in ids[..480].chunks(48) {
        let change = json!({ "conversations": part, "action": "mark_read" });
        let changed = answered(&mut client, "change", change).await;
        assert_eq!(changed["changed"].as_array().unwrap().len(), 48);
        changes.push(changed["change"].clone());
    }
    let reached = AgentCounts {
        searches: 60,
        reads: 200,
        changes: 480,
        drafts: 50,
        changes_since_review: 480,
    };
    assert_eq!(counts(&app, agent), reached);

    // 21 more are refused whole, with the time at which 21 fit again.
    let (_, before) = inbox(&app);
    let all = json!({ "conversations": &ids[480..501], "action": "mark_read" });
    let why = refused(&mut client, "change", all).await;
    assert_eq!(
        why,
        format!(
            "This agent has changed as much as Sortwren allows in 10 minutes. Changing is possible again at {}.",
            next(&app, agent, AgentTool::Change, 21)
        )
    );
    assert_eq!(inbox(&app).1, before, "refused whole");
    assert_eq!(counts(&app, agent), reached);
    // 20 are accepted.
    let twenty = json!({ "conversations": &ids[480..500], "action": "mark_read" });
    let changed = answered(&mut client, "change", twenty).await;
    assert_eq!(changed["changed"].as_array().unwrap().len(), 20);
    let reached = AgentCounts {
        changes: 500,
        changes_since_review: 500,
        ..reached
    };
    assert_eq!(counts(&app, agent), reached);

    // The 61st search, the 201st read, the 501st change and the 51st draft.
    let more = More {
        conversation: ids[500].clone(),
        account,
        draft,
        version: 2,
    };
    more.all_refused(&app, agent, &mut client, "at the limit")
        .await;
    // The time is no later than 10 minutes from now, and it does not move
    // by asking again.
    let named = words(&app, agent);
    for words in &named {
        let at = words.rsplit(' ').next().unwrap().trim_end_matches('.');
        let at = given::moment(at).expect("a time");
        assert!(at > now() && at <= now() + TEN_MINUTES, "{words}");
    }
    more.all_refused(&app, agent, &mut client, "asked again")
        .await;
    assert_eq!(words(&app, agent), named);

    // Undo is still accepted, and gives no room for another change.
    let undone = answered(&mut client, "undo", json!({ "change": changes[0] })).await;
    assert_eq!(undone, json!({ "put_back": 48 }));
    assert_eq!(counts(&app, agent), reached);
    more.all_refused(&app, agent, &mut client, "after an undo")
        .await;

    let store = &app.core.store;
    // The person looked at the list: that is for the 2,000, not for these.
    store.agents_reviewed().unwrap();
    let reached = AgentCounts {
        changes_since_review: 0,
        ..reached
    };
    assert_eq!(counts(&app, agent), reached);
    more.all_refused(&app, agent, &mut client, "after a look")
        .await;
    // A pause and its end, a level taken away and given back.
    store.pause_agent(agent, true).unwrap();
    store.pause_agent(agent, false).unwrap();
    let set = |level| {
        store
            .set_agent_level(agent, "a", level, true, now())
            .unwrap()
    };
    set(AgentLevel::None);
    set(AgentLevel::Draft);
    more.all_refused(&app, agent, &mut client, "after a pause and a new level")
        .await;
    // Another connection of the same agent, in the other way of speaking.
    let mut second = Client::known(&app, &runs.key, Era::Before).await;
    more.all_refused(&app, agent, &mut second, "on another connection")
        .await;
    // A new key.
    let key = store.renew_agent_key(agent).unwrap().0;
    let mut renewed = Client::known(&app, &key, Era::Now).await;
    more.all_refused(&app, agent, &mut renewed, "with a new key")
        .await;
    drop((second, renewed));
    // The limits are an agent's own: another one is not held back.
    let other = store.add_agent("Codex", now()).unwrap();
    store
        .set_agent_level(other.agent.id, "a", AgentLevel::Read, true, now())
        .unwrap();
    let mut theirs = Client::known(&app, &other.key.0, Era::Now).await;
    answered(&mut theirs, "search", json!({ "query": "lantern" })).await;
    drop(theirs);

    // A restart.
    let app = runs.again(app, client);
    let mut client = Client::known(&app, &key, Era::Now).await;
    assert_eq!(counts(&app, agent), reached);
    assert_eq!(words(&app, agent), named, "the same times as before");
    more.all_refused(&app, agent, &mut client, "after a restart")
        .await;
    // Undo is accepted after it too.
    let undone = answered(&mut client, "undo", json!({ "change": changed["change"] })).await;
    assert_eq!(undone, json!({ "put_back": 20 }));
    more.all_refused(&app, agent, &mut client, "after the last undo")
        .await;
    // "Clear list" takes what the agent did out of the list, not out of
    // the count.
    app.core.store.clear_agent_log().unwrap();
    assert!(entries(&app).is_empty());
    assert_eq!(counts(&app, agent), reached);
    more.all_refused(&app, agent, &mut client, "after Clear list")
        .await;
}

/// C15. What was done more than 10 minutes ago no longer counts, and what
/// was done within them does, to the second: the time a refusal names is
/// 10 minutes after the oldest work that stands in the way.
#[tokio::test]
async fn the_10_minutes_are_the_last_10_minutes() {
    let work = [
        (AgentTool::Search, 60, 0),
        (AgentTool::Read, 200, 1),
        (AgentTool::Change, 500, 2),
        (AgentTool::WriteDraft, 50, 3),
        (AgentTool::ChangeDraft, 50, 3),
    ];
    for (tool, most, limit) in work {
        for (earlier, stopped) in [(TEN_MINUTES - 30_000, true), (TEN_MINUTES + 1000, false)] {
            let (app, agent, key) = desk();
            let store = &app.core.store;
            store
                .set_agent_level(agent, "a", AgentLevel::Draft, true, now())
                .unwrap();
            arrive(&app, vec![message(1, "Lease", "A lantern.")]);
            let mut client = Client::known(&app, &key, Era::Now).await;
            let account = format!("acc_{}_a", mailbox(&app));
            let new = json!({ "account": account, "kind": "new", "body": "Hello" });
            let draft = answered(&mut client, "write_draft", new).await["draft"].clone();
            let more = More {
                conversation: con(&app, "Lease"),
                account,
                draft,
                version: 1,
            };
            // One draft is written already, now.
            let amount = most - u32::from(limit == 3);
            let then = now() - earlier;
            assert_eq!(
                store.count_agent_work(agent, tool, amount, then).unwrap(),
                None
            );

            for (name, arguments, its_limit) in more.calls() {
                let result = client.call(name, arguments).await;
                if !stopped || its_limit != limit {
                    content(&result);
                    continue;
                }
                let why = refusal(&result);
                assert_eq!(why, word(&app, agent, limit), "{tool:?}");
                let at = why.rsplit(' ').next().unwrap().trim_end_matches('.');
                let at = given::moment(at).expect("a time");
                let oldest = (then + TEN_MINUTES) / 1000 * 1000;
                assert!((oldest..=oldest + 1000).contains(&at), "{tool:?}: {why}");
            }
        }
    }
}

/// C15. After 2,000 changes that the person has not looked at, changes are
/// refused, however long ago they were made: a call that would pass 2,000
/// is refused whole. Searching, reading, drafts and undo go on. "Clear
/// list" and a restart do not let changes go on. Opening the list does.
#[tokio::test]
async fn after_2000_changes_only_the_person_looking_lets_changes_go_on() {
    let (runs, app) = Runs::new(41);
    let agent = runs.agent;
    let store = &app.core.store;
    for part in 0..4 {
        let at = now() - (60 - part * 11) * MINUTE;
        let counted = store.count_agent_work(agent, AgentTool::Change, 495, at);
        assert_eq!(counted.unwrap(), None);
    }
    let mut client = Client::known(&app, &runs.key, Era::Now).await;
    let (ids, before) = inbox(&app);
    let account = format!("acc_{}_a", mailbox(&app));

    let all = json!({ "conversations": &ids[..21], "action": "archive" });
    assert_eq!(refused(&mut client, "change", all).await, REVIEW);
    assert_eq!(inbox(&app).1, before, "refused whole");
    assert_eq!(counts(&app, agent).changes_since_review, 1980);
    let twenty = json!({ "conversations": &ids[..20], "action": "archive" });
    let changed = answered(&mut client, "change", twenty).await;
    assert_eq!(changed["changed"].as_array().unwrap().len(), 20);
    assert_eq!(counts(&app, agent).changes_since_review, 2000);

    let one = json!({ "conversations": [ids[20]], "action": "archive" });
    let (_, before) = inbox(&app);
    assert_eq!(refused(&mut client, "change", one.clone()).await, REVIEW);
    // Everything else goes on.
    answered(&mut client, "search", json!({ "query": "lantern" })).await;
    answered(&mut client, "read", json!({ "conversation": ids[20] })).await;
    let new = json!({ "account": account, "kind": "new", "body": "Hello" });
    let draft = answered(&mut client, "write_draft", new).await;
    let change = json!({ "draft": draft["draft"], "version": 1, "body": "More" });
    answered(&mut client, "change_draft", change).await;
    // Neither a restart nor "Clear list" is a look at the list.
    let app = runs.again(app, client);
    let mut client = Client::known(&app, &runs.key, Era::Now).await;
    assert_eq!(counts(&app, agent).changes_since_review, 2000);
    assert_eq!(refused(&mut client, "change", one.clone()).await, REVIEW);
    assert_eq!(inbox(&app).1, before);
    // Undo is accepted, and gives no room for another change.
    let undone = answered(&mut client, "undo", json!({ "change": changed["change"] })).await;
    assert_eq!(undone, json!({ "put_back": 20 }));
    assert_eq!(refused(&mut client, "change", one.clone()).await, REVIEW);
    app.core.store.clear_agent_log().unwrap();
    assert_eq!(counts(&app, agent).changes_since_review, 2000);
    assert_eq!(refused(&mut client, "change", one.clone()).await, REVIEW);

    app.core.store.agents_reviewed().unwrap();
    let changed = answered(&mut client, "change", one).await;
    assert_eq!(changed["changed"].as_array().unwrap().len(), 1);
    assert_eq!(counts(&app, agent).changes_since_review, 1);
}

/// No entry goes that is new since the list was last opened, so a read stays
/// listed while an agent fills the list after it. Once more new entries are
/// listed than the list keeps, every tool that is counted waits for the
/// person. The settings say so, and opening the list ends it.
#[tokio::test]
async fn more_new_entries_than_the_list_keeps_stop_all_work_until_the_list_is_opened() {
    let (app, agent, mut client) = reader(vec![message(1, "Lease", "A lantern.")]).await;
    let store = &app.core.store;
    store
        .set_agent_level(agent, "a", AgentLevel::Draft, true, now())
        .unwrap();
    let lease = con(&app, "Lease");
    let account = format!("acc_{}_a", mailbox(&app));
    answered(&mut client, "read", json!({ "conversation": lease })).await;
    let status = |app: &App| app.core.agents().unwrap().remove(0);
    assert!(!status(&app).work_stopped);
    // What the mail window is told, which has no list of agents.
    let window = |app: &App| app.core.agents_state().unwrap();
    assert!(!window(&app).wait_for_review);

    // As many searches for nothing as the list keeps, listed as the tool
    // lists them. The limits of 10 minutes spread them over more than a day.
    let filler = [NewAgentLogEntry {
        account_id: "a".into(),
        query: Some(String::new()),
        ..NewAgentLogEntry::default()
    }];
    for _ in 0..sortwren_core::AGENT_LIMITS.listed {
        let listed = store.log_agent_call(agent, AgentTool::Search, now(), &filler);
        listed.unwrap();
    }
    let reads = |app: &App| {
        let all = app.core.store.agent_log(None, u32::MAX).unwrap();
        let reads = all.iter().filter(|entry| entry.tool == AgentTool::Read);
        reads.filter(|entry| entry.refusal.is_none()).count()
    };
    assert_eq!(reads(&app), 1, "the read is still listed");

    let search = json!({ "query": "" });
    let read = json!({ "conversation": lease });
    let change = json!({ "conversations": [lease], "action": "archive" });
    let draft = json!({ "account": account, "kind": "new", "body": "Hello" });
    let calls = [
        ("search", search),
        ("read", read),
        ("change", change),
        ("write_draft", draft),
    ];
    for (tool, arguments) in &calls {
        assert_eq!(refused(&mut client, tool, arguments.clone()).await, REVIEW);
    }
    assert_eq!(counts(&app, agent).searches, 0, "nothing was counted");
    assert_eq!(reads(&app), 1);
    let listed = status(&app);
    assert!(listed.work_stopped);
    assert_eq!(listed.changes_stopped, Some(AgentStop::Review));
    let said = serde_json::to_value(&listed).unwrap();
    assert_eq!(said["workStopped"], json!(true));
    // Searches make no news, so the mail window needs to be told of the wait.
    let told = window(&app);
    assert!(told.wait_for_review);
    assert_eq!((told.news.read, told.news.changed), (1, 0));
    let said = serde_json::to_value(&told).unwrap();
    assert_eq!(said["waitForReview"], json!(true));
    // What it may use is still told: that is not counted and hands no mail over.
    answered(&mut client, "accounts", json!({})).await;

    // An older page is no look. The first page is.
    app.core.agent_log(Some(2)).unwrap();
    assert!(status(&app).work_stopped);
    assert!(window(&app).wait_for_review);
    app.core.agent_log(None).unwrap();
    assert!(!window(&app).wait_for_review);
    let listed = status(&app);
    assert!(!listed.work_stopped);
    assert_eq!(listed.changes_stopped, None);
    for (tool, arguments) in calls {
        answered(&mut client, tool, arguments).await;
    }
}
