//! Databases that earlier releases made have to open with everything in them,
//! because there is no way back after a migration. `released/README.md` says
//! how one is recorded.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use common::*;
use rusqlite::Connection;
use serde_json::{Value, json};
use sortwren_core::model::*;
use sortwren_core::{FileKey, Store};

const VERSION: &str = env!("CARGO_PKG_VERSION");

type Change = fn(&Store, &Connection);

/// Made up, like the mail. Every recorded database has them, so they never
/// change.
const ID: [u8; 16] = *b"an earlier mail!";
const KEY: [u8; 32] = [0x5a; 32];

fn key() -> FileKey {
    FileKey::new(ID, KEY)
}

/// For what the store does not hand out as it is stored.
fn raw(path: &Path) -> Connection {
    let connection = Connection::open(path).expect("opens");
    let digits: String = KEY.iter().chain(&ID).map(|b| format!("{b:02x}")).collect();
    connection
        .pragma_update(None, "key", format!("x'{digits}'"))
        .expect("takes the key");
    connection
}

fn released() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/released")
}

fn database(folder: &Path, version: &str) -> PathBuf {
    folder.join(format!("{version}.db"))
}

fn expected(folder: &Path, version: &str) -> PathBuf {
    folder.join(format!("{version}.json"))
}

/// Only stable versions reach people, so only they are recorded.
fn is_stable(version: &str) -> bool {
    version.split('.').count() == 3
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Something of everything that people have, and nothing left at its default.
fn fill(store: &Store) {
    add_account(store, "a", ME, MailProvider::Custom);
    add_account(store, "b", "robin@shop.example", MailProvider::Fastmail);
    let patch = AccountPatch {
        signature: Some("Robin\nStudio Example".into()),
        ai_auto_sort: Some(true),
        ai_auto_sort_provider: Some(AiProvider::Anthropic),
        ..AccountPatch::default()
    };
    store.patch_account("a", &patch).expect("saves");

    let category = store
        .save_category(Category {
            id: String::new(),
            name: "Café".into(),
            color: "orange".into(),
            description: "The place on the corner.".into(),
            position: 0,
        })
        .expect("saves");
    let rule = |field, op, value: &str, category_id: &str, enabled| {
        let rule = Rule {
            id: 0,
            field,
            op,
            value: value.into(),
            category_id: category_id.into(),
            enabled,
            position: 0,
        };
        store.save_rule(rule).expect("saves");
    };
    use RuleField::{SenderDomain, Subject};
    rule(SenderDomain, RuleOp::Is, "cafe.example", &category.id, true);
    rule(Subject, RuleOp::StartsWith, "Invoice", "money", false);

    let mut menu = mail(1, "anna@cafe.example", "Menu for Friday 🥐");
    menu.html = Some("<p>The <b>harbour</b> room at noon?</p>".into());
    menu.attachments.push(IncomingAttachment {
        filename: "menu.txt".into(),
        mime_type: "text/plain".into(),
        content_id: None,
        inline: false,
        data: b"Soup".to_vec(),
    });
    let menu = ingest_one(store, menu);
    act(store, menu, ThreadAction::Favourite);
    let plan = ingest_one(store, mail(2, "ben@client.example", "Plan"));
    act(store, plan, ThreadAction::MarkRead);
    let until = NOW + 1_000 * MINUTE;
    act(store, plan, ThreadAction::Snooze { until });
    let old = ingest_one(store, mail(3, "carla@client.example", "Old"));
    act(store, old, ThreadAction::Archive);
    ingest(store, vec![sent(1, "ben@client.example", "Offer")]);

    let answered = store.thread(menu).expect("reads").messages[0].id;
    let draft = |subject: &str| Draft {
        id: 0,
        account_id: "a".into(),
        to: vec![address("anna@cafe.example")],
        cc: vec![address("ben@client.example")],
        bcc: vec![address("carla@client.example")],
        subject: subject.into(),
        body: "See you there.\n\nRobin".into(),
        source_message_id: Some(answered),
        kind: DraftKind::ReplyAll,
        attachments: vec![DraftAttachment {
            path: "/home/robin/list.txt".into(),
            filename: "list.txt".into(),
            size: 4,
        }],
        updated_at: 0,
        written_by: None,
    };
    store.save_draft(draft("Unfinished"), NOW).expect("saves");
    let failed = store.enqueue(draft("Refused"), NOW).expect("queues");
    store.due_outbox(NOW).expect("takes it");
    store
        .fail_send(failed.id, "The server refused it.")
        .expect("records");
    store.enqueue(draft("Tomorrow"), until).expect("queues");

    let settings = Settings {
        theme: Theme::Dark,
        density: Density::Compact,
        undo_send_seconds: 30,
        load_remote_images: true,
        confirm_links: false,
        notifications: false,
        redact_before_ai: false,
        default_ai_provider: Some(AiProvider::Anthropic),
        sync_days: 365,
        sidebar_width: Some(260),
        list_width: Some(480),
        reading_pane: ReadingPane::Hidden,
        sidebar_hidden: true,
        list_height: Some(320),
        single_key_shortcuts: false,
        automatic_update_checks: Some(true),
    };
    store.save_settings(&settings).expect("saves");
    let ai = AiProviderSettings {
        provider: AiProvider::Anthropic,
        fast_model: "fast".into(),
        writing_model: "writing".into(),
        conditions_confirmed: true,
    };
    store.save_ai_settings(&ai).expect("saves");

    store.allow_agents(true).expect("turns it on");
    let agent = store.add_agent("Claude Code", NOW).expect("adds").agent.id;
    // Only in the account that stays when a test removes the other.
    store
        .set_agent_level(agent, "a", AgentLevel::Draft, true, NOW)
        .expect("sets");
    store.agent_used(agent, NOW + MINUTE).expect("notes");
    let paused = store.add_agent("Codex", NOW).expect("adds").agent.id;
    store.pause_agent(paused, true).expect("pauses");
    // What it did, and what counts towards its limits.
    let read = list(store, View::Inbox)[0];
    let listed = NewAgentLogEntry {
        account_id: "a".into(),
        threads: vec![read],
        query: Some("invoice".into()),
        filters: Some(r#"{"place":"inbox"}"#.into()),
        change: Some(ThreadAction::MarkRead),
        undo_token: Some("undo".into()),
    };
    let call = store
        .log_agent_call(agent, AgentTool::Change, NOW + MINUTE, &[listed])
        .expect("lists");
    let result = AgentLogResult {
        account_id: "a".into(),
        returned: 1,
        replaced: 2,
    };
    store.finish_agent_log(call, &[result]).expect("adds");
    let undone = [("a".to_owned(), 1)];
    store
        .agent_change_undone("undo", Some(agent), NOW + 2 * MINUTE, &undone)
        .expect("notes");
    for _ in 0..2 {
        let reason = "This agent may not write drafts in this account.";
        store
            .log_agent_refusal(
                agent,
                AgentTool::WriteDraft,
                Some("a"),
                reason,
                NOW + MINUTE,
            )
            .expect("lists");
    }
    for (tool, amount) in [
        (AgentTool::Search, 1),
        (AgentTool::Read, 1),
        (AgentTool::Change, 3),
        (AgentTool::WriteDraft, 1),
    ] {
        let stopped = store.count_agent_work(agent, tool, amount, NOW + MINUTE);
        assert_eq!(stopped.expect("counts"), None);
    }
    // Two drafts of its own: one it changed, and one the user has opened.
    let mark = store.mailbox_mark().expect("reads");
    let written = |subject: &str| {
        let new = AgentNewDraft {
            mark: mark.clone(),
            account_id: "a".into(),
            kind: DraftKind::New,
            thread: None,
            to: Some(vec![address("ben@client.example")]),
            cc: None,
            subject: Some(subject.into()),
            body: "Here it is.".into(),
        };
        let saved = store.agent_write_draft(agent, &new, NOW + MINUTE);
        match saved.expect("answers") {
            AgentDrafted::Saved { draft, .. } => draft,
            AgentDrafted::Refused(refusal) => panic!("refused: {refusal:?}"),
        }
    };
    let change = AgentDraftChange {
        mark: mark.clone(),
        draft: written("By the agent"),
        version: 1,
        body: Some("Here it is, changed.".into()),
        ..AgentDraftChange::default()
    };
    let changed = store.agent_change_draft(agent, &change, NOW + MINUTE);
    assert!(
        matches!(changed, Ok(AgentDrafted::Saved { .. })),
        "{changed:?}"
    );
    store
        .draft_opened(written("Opened"), NOW + 2 * MINUTE)
        .expect("notes");
}

/// What the present code finds in a database. The HTML is read as it is stored,
/// because a later version may clean it in another way.
fn content(store: &Store, raw: &Connection) -> Value {
    use View::{Archive, Favourites, Inbox, Junk, Sent, Snoozed, Trash};
    let mail: BTreeMap<String, Vec<ThreadDetail>> =
        [Inbox, Favourites, Snoozed, Sent, Archive, Trash, Junk]
            .into_iter()
            .map(|view| {
                let threads = list(store, view)
                    .into_iter()
                    .map(|id| store.thread(id).expect("reads"));
                (format!("{view:?}"), threads.collect())
            })
            .collect();
    let messages = mail.values().flatten().flat_map(|thread| &thread.messages);
    let attachments: BTreeMap<MessageId, Vec<Vec<u8>>> = messages
        .map(|message| {
            let context = store.reply_context(message.id).expect("reads");
            let data = context.attachments.into_iter().map(|(_, data)| data);
            (message.id, data.collect())
        })
        .collect();
    let html: BTreeMap<MessageId, Option<String>> = raw
        .prepare("SELECT message_id, html FROM bodies")
        .expect("reads")
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .expect("reads")
        .collect::<Result<_, _>>()
        .expect("reads");
    // An agent's settings file has its key, so the same one has to stay known.
    let agent_keys: Vec<String> = raw
        .prepare("SELECT hex(key_hash) FROM agents ORDER BY id")
        .expect("reads")
        .query_map([], |row| row.get(0))
        .expect("reads")
        .collect::<Result<_, _>>()
        .expect("reads");
    // Who may still change a draft is not handed out with it.
    let drafts_state: Vec<Value> = raw
        .prepare("SELECT id, agent_id, version, opened_at FROM drafts ORDER BY id")
        .expect("reads")
        .query_map([], |row| {
            let (id, agent): (i64, Option<i64>) = (row.get(0)?, row.get(1)?);
            let (version, opened): (i64, Option<i64>) = (row.get(2)?, row.get(3)?);
            Ok(json!({ "id": id, "agent": agent, "version": version, "opened": opened }))
        })
        .expect("reads")
        .collect::<Result<_, _>>()
        .expect("reads");
    json!({
        "accounts": store.accounts().expect("reads"),
        "messages": mail,
        "attachments": attachments,
        "html": html,
        "contacts": store.contacts("", 50).expect("reads"),
        "drafts": store.drafts().expect("reads"),
        "draftsState": drafts_state,
        "outbox": store.outbox().expect("reads"),
        "categories": store.categories().expect("reads"),
        "rules": store.rules().expect("reads"),
        "settings": store.settings().expect("reads"),
        "aiSettings": store.ai_settings(AiProvider::Anthropic).expect("reads"),
        "agents": store.agents().expect("reads"),
        "agentAccess": json!({
            "allowed": store.agents_allowed().expect("reads"),
            "mark": store.mailbox_mark().expect("reads"),
            "keys": agent_keys,
        }),
        "agentLog": store.agent_log(None, 50).expect("reads"),
        "agentCounts": store.agents().expect("reads").iter().map(|agent| {
            store.agent_counts(agent.id, NOW + MINUTE).expect("reads")
        }).collect::<Vec<_>>(),
    })
}

/// Everything in `old` that is not the same in `new`, by its place. A later
/// version may have more fields, but not fewer, and lists stay as they were.
fn differences(place: &str, old: &Value, new: &Value) -> Vec<String> {
    match (old, new) {
        (Value::Object(old), Value::Object(new)) => old
            .iter()
            .flat_map(|(name, value)| {
                let place = format!("{place}/{name}");
                match new.get(name) {
                    Some(new) => differences(&place, value, new),
                    None => vec![format!("{place} is gone")],
                }
            })
            .collect(),
        (Value::Array(old), Value::Array(new)) if old.len() == new.len() => old
            .iter()
            .zip(new)
            .enumerate()
            .flat_map(|(index, (old, new))| differences(&format!("{place}/{index}"), old, new))
            .collect(),
        _ if old == new => Vec::new(),
        _ => vec![format!("{place} was {old} and is {new}")],
    }
}

/// Writes both files of a version, unless there is one already.
fn write(folder: &Path, version: &str) -> Result<(), String> {
    let (database, expected) = (database(folder, version), expected(folder, version));
    for file in [&database, &expected] {
        if file.exists() {
            return Err(format!("{} is already recorded", file.display()));
        }
    }
    let store = Store::create(&database, &key()).expect("creates");
    fill(&store);
    let content = serde_json::to_string_pretty(&content(&store, &raw(&database))).expect("is JSON");
    store.close().expect("closes");
    std::fs::write(expected, content + "\n").expect("writes");
    Ok(())
}

/// Opens a copy, because opening one from an earlier version changes it. Then
/// does `work` and returns what is not as recorded.
fn differences_after(
    folder: &Path,
    version: &str,
    work: impl FnOnce(&Store, &Connection),
) -> Vec<String> {
    let expected = std::fs::read_to_string(expected(folder, version))
        .unwrap_or_else(|error| panic!("{version}.json: {error}"));
    let expected = serde_json::from_str(&expected).expect("is JSON");
    let place = tempfile::tempdir().expect("temp folder");
    let copy = place.path().join("mail.db");
    std::fs::copy(database(folder, version), &copy)
        .unwrap_or_else(|error| panic!("{version}.db: {error}"));
    let store = Store::open(&copy, &key()).unwrap_or_else(|error| panic!("{version}.db: {error}"));
    let raw = raw(&copy);
    work(&store, &raw);
    let found = content(&store, &raw);
    drop(raw);
    store.close().expect("closes");
    differences("", &expected, &found)
}

/// Makes a loss that no method of the store makes.
fn change(raw: &Connection, sql: &str) {
    assert_ne!(raw.execute(sql, []).expect("changes"), 0, "{sql}");
}

/// The versions that have at least one of the two files.
fn recorded(folder: &Path) -> BTreeSet<String> {
    names(folder)
        .iter()
        .filter_map(|name| {
            name.strip_suffix(".db")
                .or_else(|| name.strip_suffix(".json"))
        })
        .map(str::to_owned)
        .collect()
}

/// Stable versions in the changelog without a database. The one that is being
/// released, or was just released, cannot have one yet.
fn missing(changelog: &str, recorded: &BTreeSet<String>, current: &str) -> Vec<String> {
    changelog
        .lines()
        .filter_map(|line| line.strip_prefix("##")?.strip_prefix([' ', '\t']))
        .map(str::trim)
        .filter(|title| is_stable(title) && *title != current && !recorded.contains(*title))
        .map(str::to_owned)
        .collect()
}

#[test]
fn databases_of_earlier_releases_open_with_everything_in_them() {
    let folder = released();
    for version in recorded(&folder) {
        let lost = differences_after(&folder, &version, |_, _| {});
        assert!(lost.is_empty(), "{version}: {lost:#?}");
    }
}

/// The same check, so that it is known to work while nothing is recorded.
#[test]
fn a_database_made_now_passes_and_every_loss_is_noticed() {
    let folder = tempfile::tempdir().expect("temp folder");
    let folder = folder.path();
    write(folder, "1.2.0").expect("writes");
    assert_eq!(names(folder), ["1.2.0.db", "1.2.0.json"], "and no log");
    assert_eq!(recorded(folder), BTreeSet::from(["1.2.0".into()]));
    let lost = differences_after(folder, "1.2.0", |_, _| {});
    assert!(lost.is_empty(), "{lost:#?}");

    let losses: [(&str, Change); 24] = [
        ("/accounts", |store, _| {
            store.remove_account("b").expect("removes");
        }),
        ("/messages", |store, _| {
            let favourite = list(store, View::Favourites)[0];
            act(store, favourite, ThreadAction::Unfavourite);
        }),
        ("/drafts", |store, _| {
            let id = store.drafts().expect("reads")[0].id;
            store.delete_draft(id).expect("deletes");
        }),
        ("/drafts/0/writtenBy", |_, raw| {
            let sql = "UPDATE drafts SET agent_name = NULL
                       WHERE id = (SELECT MAX(id) FROM drafts)";
            change(raw, sql);
        }),
        ("/draftsState/1/agent", |_, raw| {
            let sql = "UPDATE drafts SET agent_id = NULL
                       WHERE id = (SELECT MIN(id) FROM drafts WHERE agent_id IS NOT NULL)";
            change(raw, sql);
        }),
        ("/draftsState/1/version", |_, raw| {
            change(raw, "UPDATE drafts SET version = 1 WHERE version = 2");
        }),
        ("/draftsState/2/opened", |_, raw| {
            let sql = "UPDATE drafts SET opened_at = NULL
                       WHERE id = (SELECT MAX(id) FROM drafts)";
            change(raw, sql);
        }),
        ("/outbox", |store, _| {
            let id = store.outbox().expect("reads")[0].id;
            store.finish_send(id).expect("deletes");
        }),
        ("/categories", |store, _| {
            store.delete_category("travel").expect("deletes");
        }),
        ("/rules", |store, _| {
            // The other one has sorted mail, which would change too.
            let id = store.rules().expect("reads")[1].id;
            store.delete_rule(id).expect("deletes");
        }),
        ("/settings", |store, _| {
            store.save_settings(&Settings::default()).expect("saves");
        }),
        ("/aiSettings", |store, _| {
            let ai = store.ai_settings(AiProvider::Anthropic).expect("reads");
            let ai = AiProviderSettings {
                conditions_confirmed: false,
                ..ai.expect("is saved")
            };
            store.save_ai_settings(&ai).expect("saves");
        }),
        ("/attachments", |_, raw| {
            change(raw, "UPDATE attachments SET data = x''");
        }),
        ("/html", |_, raw| {
            let sql = "UPDATE bodies SET html = '<p>x</p>' WHERE html IS NOT NULL";
            change(raw, sql);
        }),
        ("/contacts", |_, raw| {
            change(raw, "DELETE FROM correspondents");
        }),
        ("/agents", |store, _| {
            let id = store.agents().expect("reads")[0].id;
            store
                .set_agent_level(id, "a", AgentLevel::Read, false, NOW)
                .expect("sets");
        }),
        ("/agentAccess/allowed", |store, _| {
            store.allow_agents(false).expect("turns it off");
        }),
        ("/agentAccess/mark", |_, raw| {
            change(raw, "UPDATE agent_access SET mark = randomblob(16)");
        }),
        ("/agentAccess/keys", |_, raw| {
            change(raw, "UPDATE agents SET key_hash = randomblob(32)");
        }),
        ("/agentLog", |store, _| {
            store.clear_agent_log().expect("clears");
        }),
        ("/agentLog/3", |_, raw| {
            change(raw, "UPDATE agent_log SET times = 1");
        }),
        ("/agentLog/4/threads", |_, raw| {
            change(raw, "DELETE FROM agent_log_threads");
        }),
        ("/agentCounts/0/searches", |_, raw| {
            change(raw, "DELETE FROM agent_counts WHERE kind = 'search'");
        }),
        ("/agentCounts/0/changesSinceReview", |store, _| {
            store.agents_reviewed().expect("notes");
        }),
    ];
    for (part, lose) in losses {
        let lost = differences_after(folder, "1.2.0", lose);
        assert!(!lost.is_empty(), "{part} was lost unnoticed");
        assert!(
            lost.iter().all(|place| place.starts_with(part)),
            "{part}: {lost:#?}"
        );
    }
}

#[test]
fn a_recorded_database_is_never_replaced() {
    for kept in ["1.2.0.db", "1.2.0.json"] {
        let folder = tempfile::tempdir().expect("temp folder");
        std::fs::write(folder.path().join(kept), "kept").expect("writes");
        let refused = write(folder.path(), "1.2.0").expect_err("refuses");
        assert!(refused.contains(kept), "{refused}");
        assert_eq!(names(folder.path()), [kept]);
        let content = std::fs::read(folder.path().join(kept)).expect("reads");
        assert_eq!(content, b"kept");
    }
}

#[test]
fn a_later_version_may_add_fields_but_not_lose_any() {
    let old = json!({ "rules": [{ "id": 1, "value": null }] });
    let compare = |new| differences("", &old, &new);
    let more = json!({ "rules": [{ "id": 1, "value": null, "new": true }], "new": 1 });
    assert!(compare(more).is_empty());
    for (new, difference) in [
        (json!({ "rules": [{ "id": 1 }] }), "/rules/0/value is gone"),
        (
            json!({ "rules": [{ "id": 2, "value": null }] }),
            "/rules/0/id was 1 and is 2",
        ),
        (
            json!({ "rules": [] }),
            r#"/rules was [{"id":1,"value":null}] and is []"#,
        ),
        (json!({}), "/rules is gone"),
    ] {
        assert_eq!(compare(new), [difference]);
    }
}

#[test]
fn every_stable_release_has_its_database() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../CHANGELOG.md");
    let changelog = std::fs::read_to_string(path).expect("reads the changelog");
    let missing = missing(&changelog, &recorded(&released()), VERSION);
    assert!(
        missing.is_empty(),
        "No database of {missing:?}. See crates/core/tests/released/README.md."
    );
}

#[test]
fn only_stable_versions_other_than_the_present_one_need_a_database() {
    let changelog = "# Changelog\n\n## 1.10.0\n\n- A\n\n### 9.9.9\n\n## 1.2.0-rc.1\n\n- B\n\n\
                     ##  1.2.0 \r\n\n- See 8.8.8\n\n## 1.1.0\n\n- C\n";
    let recorded = |versions: &[&str]| versions.iter().map(|&version| version.into()).collect();
    assert_eq!(
        missing(changelog, &recorded(&["1.1.0"]), "1.10.0"),
        ["1.2.0"]
    );
    assert_eq!(
        missing(changelog, &recorded(&["1.1.0"]), "1.11.0-rc.1"),
        ["1.10.0", "1.2.0"]
    );
    assert!(missing(changelog, &recorded(&["1.1.0", "1.2.0"]), "1.10.0").is_empty());
    assert!(missing("# Changelog\n", &recorded(&[]), "0.1.0").is_empty());
}

/// Run by hand, once for each stable release, with the code at its tag.
#[test]
#[ignore = "writes the recorded files"]
fn record() {
    assert!(is_stable(VERSION), "{VERSION} is not a stable version");
    write(&released(), VERSION).expect("records");
}
