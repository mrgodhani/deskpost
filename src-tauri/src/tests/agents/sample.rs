//! The sample mailbox plays an agent, and says what the app says: the names
//! of the tools, the levels, the limits, the refusals and the words of the
//! settings' own failures. They are written once, in Rust, and recorded here
//! into `src/lib/sample/agent.json`, so the sample cannot drift.

use std::path::Path;

use deskpost_ai::Verdict;
use deskpost_core::AGENT_LIMITS;
use deskpost_core::model::*;
use serde_json::{Map, Value, json};

use super::hostile::{arrive, mailbox, message, thread};
use super::{Client, Era, desk};
use crate::agents::gate::Refused;
use crate::agents::listener::{already_running, not_offered};
use crate::agents::tools::given::{self, WITHHELD};
use crate::agents::tools::read::handed_over;
use crate::agents::tools::{ACTIONS, MAIL_IS_DATA, instructions};
use crate::state::now;

/// Stands in a recorded text where the app names a time.
const TIME: &str = "{time}";
/// Stands in a recorded text where the app names the agent.
const AGENT: &str = "{agent}";

const NAME: &str = "Claude Code";

/// Any time. Its words are taken out of what is recorded.
const AT: Millis = 1_798_554_720_000;

/// The name of a reason of the store in the file. A new reason does not
/// build until it has a name here; add it to `REASONS` as well.
fn word(why: AgentRefused) -> &'static str {
    match why {
        AgentRefused::Access => "access",
        AgentRefused::QueryTooLong => "queryTooLong",
        AgentRefused::Stopped(AgentStop::Until { .. }) => "stoppedUntil",
        AgentRefused::Stopped(AgentStop::Review) => "stoppedForReview",
        AgentRefused::Conversation => "conversation",
        AgentRefused::TooMany => "tooMany",
        AgentRefused::Category => "category",
        AgentRefused::SnoozePassed => "snoozePassed",
        AgentRefused::NotInInbox => "notInInbox",
        AgentRefused::Change => "change",
        AgentRefused::TooOld => "tooOld",
        AgentRefused::NothingToPutBack => "nothingToPutBack",
        AgentRefused::OtherAccount => "otherAccount",
        AgentRefused::Forward => "forward",
        AgentRefused::NoSource => "noSource",
        AgentRefused::NewWithSource => "newWithSource",
        AgentRefused::ReplyFields => "replyFields",
        AgentRefused::Draft => "draft",
        AgentRefused::Opened => "opened",
        AgentRefused::DraftChanged => "draftChanged",
    }
}

const REASONS: [AgentRefused; 20] = [
    AgentRefused::Access,
    AgentRefused::QueryTooLong,
    AgentRefused::Stopped(AgentStop::Until { at: AT }),
    AgentRefused::Stopped(AgentStop::Review),
    AgentRefused::Conversation,
    AgentRefused::TooMany,
    AgentRefused::Category,
    AgentRefused::SnoozePassed,
    AgentRefused::NotInInbox,
    AgentRefused::Change,
    AgentRefused::TooOld,
    AgentRefused::NothingToPutBack,
    AgentRefused::OtherAccount,
    AgentRefused::Forward,
    AgentRefused::NoSource,
    AgentRefused::NewWithSource,
    AgentRefused::ReplyFields,
    AgentRefused::Draft,
    AgentRefused::Opened,
    AgentRefused::DraftChanged,
];

type Wraps = fn(AgentRefused) -> Refused;

/// The tools whose calls the store can refuse, by the name the list of what
/// agents did has for each.
const REFUSING: [(AgentTool, Wraps); 6] = [
    (AgentTool::Search, Refused::Search),
    (AgentTool::Read, Refused::Read),
    (AgentTool::Change, Refused::Change),
    (AgentTool::Undo, Refused::Undo),
    (AgentTool::WriteDraft, Refused::Draft),
    (AgentTool::ChangeDraft, Refused::ChangeDraft),
];

/// What is refused before the store is asked. None of it is listed.
const BEFORE: [(&str, Refused); 9] = [
    ("notOpen", Refused::NotOpen),
    ("noKey", Refused::NoKey),
    ("noAccess", Refused::NoAccess),
    ("damaged", Refused::Damaged),
    ("id", Refused::Id),
    ("busy", Refused::Busy),
    ("full", Refused::Full),
    ("noAccount", Refused::NoAccount),
    ("failed", Refused::Failed),
];

/// The words of a refusal, with the time it names taken out.
fn words(refused: Refused) -> String {
    refused.text().replace(&given::time(AT), TIME)
}

/// Every refusal an agent can be told. A tool has the reasons for which it
/// has words of its own; for any other it says what `failed` says.
fn refusals() -> Value {
    let failed = words(Refused::Failed);
    let mut all = Map::new();
    let before = BEFORE
        .iter()
        .map(|(name, why)| ((*name).to_owned(), json!(words(*why))));
    all.insert("gate".into(), Value::Object(before.collect()));
    for (tool, refused) in REFUSING {
        let own = REASONS.iter().filter_map(|why| {
            let words = words(refused(*why));
            (words != failed).then(|| (word(*why).to_owned(), json!(words)))
        });
        let tool = serde_json::to_value(tool).unwrap();
        all.insert(
            tool.as_str().unwrap().to_owned(),
            Value::Object(own.collect()),
        );
    }
    Value::Object(all)
}

fn said<T: std::fmt::Debug>(failed: Result<T, AppError>) -> Value {
    let error = failed.expect_err("fails");
    json!({ "code": error.code, "message": error.message })
}

/// What the settings' own commands say when they fail, each provoked here.
fn errors() -> Value {
    let (app, id, _) = desk();
    let (core, store) = (&app.core, &app.core.store);
    store.insert_account(&super::super::account("b")).unwrap();
    arrive(&app, vec![message(1, "Lease", "A lantern.")]);
    let lease = thread(&app, "Lease");
    let read = NewAgentLogEntry {
        account_id: "a".into(),
        threads: vec![lease],
        ..NewAgentLogEntry::default()
    };
    let call = store.log_agent_call(id, AgentTool::Read, now(), &[read]);
    let handed = AgentLogResult {
        account_id: "a".into(),
        returned: 1,
        replaced: 0,
    };
    let finished = store.finish_agent_log(call.expect("lists a read"), &[handed]);
    finished.expect("its answer left");
    // The conversation is deleted for good. Its entry stays.
    for action in [ThreadAction::Delete, ThreadAction::DeleteForever] {
        store.apply(&[lease], &action, now()).unwrap();
    }
    let gone = store.agent_log(None, 1).unwrap()[0].id;
    json!({
        "notOffered": said::<()>(Err(not_offered())),
        "nameMissing": said(core.add_agent("  ")),
        "nameTooLong": said(core.add_agent(&"x".repeat(41))),
        "nameTaken": said(core.add_agent("claude  CODE")),
        "noAgent": said(core.pause_agent(id + 1, true)),
        "noAccount": said(core.set_agent_level(id, "nowhere", AgentLevel::Read, true)),
        "noConsent": said(core.set_agent_level(id, "b", AgentLevel::Read, false)),
        "noChange": said(core.undo_agent_change(9_999)),
        "noRead": said(core.agent_handed_over(9_999)),
        "mailGone": said(core.agent_handed_over(gone)),
        "notListening": not_listening(),
    })
}

/// Why the switch cannot be turned on, and why nothing listens while it is
/// on, when another Deskpost on the computer listens for agents already.
#[cfg(unix)]
fn not_listening() -> Value {
    use std::os::unix::net::UnixListener;

    use crate::agents::listener::Place;

    let parent = tempfile::tempdir().unwrap();
    let place = Place::new(parent.path().join("agents"));
    std::fs::create_dir(place.folder()).unwrap();
    let _other = UnixListener::bind(place.socket()).unwrap();
    let app = super::super::app();
    app.core.agents_at(UpdatePlace::Mac, place);
    app.core.admit_agents();
    let failed = said(app.core.allow_agents(true));
    // The same words say why nothing listens after a start with it on.
    app.core.store.allow_agents(true).unwrap();
    app.core.admit_agents();
    let state = app.core.agents_state().unwrap();
    assert!(state.allowed && !state.listening);
    assert_eq!(json!(state.not_listening), failed["message"]);
    assert_eq!(failed, said::<()>(Err(already_running())));
    failed
}

/// Nothing listens on Windows yet, so nothing can be in the way there. The
/// words are the same.
#[cfg(not(unix))]
fn not_listening() -> Value {
    said::<()>(Err(already_running()))
}

/// Why a conversation is in the category an agent put it in.
fn reason() -> String {
    let (app, id, _) = desk();
    arrive(&app, vec![message(1, "Lease", "A lantern.")]);
    let store = &app.core.store;
    let organise = AgentLevel::Organise;
    store
        .set_agent_level(id, "a", organise, true, now())
        .unwrap();
    let lease = thread(&app, "Lease");
    let category_id = store.categories().unwrap()[0].id.clone();
    let change = AgentChange {
        mark: mailbox(&app),
        threads: vec![lease],
        action: AgentAction::Categorize { category_id },
    };
    let changed = store.agent_apply(id, &change, now()).unwrap();
    assert!(
        matches!(changed, AgentChanged::Changed { .. }),
        "{changed:?}"
    );
    let reason = store
        .thread(lease)
        .unwrap()
        .summary
        .reason
        .expect("a reason");
    assert!(reason.text.contains(NAME), "{reason:?}");
    reason.text.replace(NAME, AGENT)
}

/// The tools as an agent is told of them: the name, and what follows the
/// fixed sentence in the description.
async fn tools() -> Value {
    let (app, _, key) = desk();
    let mut client = Client::known(&app, &key, Era::Now).await;
    let listed = client.ask("tools/list", json!({})).await["result"]["tools"].clone();
    let tools = listed.as_array().expect("a list").iter().map(|tool| {
        let description = tool["description"].as_str().expect("says what it does");
        let does = description
            .strip_prefix(MAIL_IS_DATA)
            .expect("begins as all do");
        json!({
            "name": tool["name"],
            "does": does.trim_start(),
            "readOnly": tool["annotations"]["readOnlyHint"],
        })
    });
    tools.collect()
}

fn address(person: &Value) -> Address {
    Address {
        name: person["name"].as_str().map(str::to_owned),
        email: person["email"].as_str().expect("an address").to_owned(),
    }
}

/// A conversation of the sample mailbox as the app would hold it. It follows
/// `receive` in `src/lib/sample/backend.ts`, whose test compares the people.
fn stored(id: i64, thread: &Value) -> ThreadDetail {
    let text = |name: &str| thread[name].as_str().map(str::to_owned);
    let home = text("account").as_deref() == Some("home");
    let owner = Address {
        name: Some("Sam Okafor".into()),
        email: if home {
            "sam.okafor@postbox.example"
        } else {
            "sam@okafor.example"
        }
        .into(),
    };
    let from = address(&thread["from"]);
    let to = thread["to"]
        .as_array()
        .map(|to| to.iter().map(address).collect::<Vec<_>>());
    let subject = text("subject").expect("a subject");
    let texts = thread["messages"].as_array().expect("messages");
    let files = thread["files"].as_array().cloned().unwrap_or_default();
    let messages = texts.iter().zip(1..).map(|(raw, number)| {
        let raw = raw.as_str().expect("a text");
        let last = number == texts.len();
        let own = raw.strip_prefix("> ");
        let attachments = files
            .iter()
            .filter(|_| last)
            .zip(1..)
            .map(|(file, id)| Attachment {
                id,
                filename: file["filename"].as_str().expect("a name").to_owned(),
                mime_type: file["mimeType"].as_str().expect("a type").to_owned(),
                size: file["size"].as_i64().expect("a size"),
                inline: false,
            });
        Message {
            id: 0,
            thread_id: id,
            from: if own.is_some() {
                owner.clone()
            } else {
                from.clone()
            },
            reply_to: Vec::new(),
            to: to.clone().unwrap_or_else(|| {
                vec![if own.is_some() {
                    from.clone()
                } else {
                    owner.clone()
                }]
            }),
            cc: Vec::new(),
            date: 0,
            subject: subject.clone(),
            text: own.unwrap_or(raw).to_owned(),
            has_html: last && thread["html"].is_string(),
            unread: false,
            attachments: attachments.collect(),
            can_unsubscribe: false,
        }
    });
    let messages: Vec<Message> = messages.collect();
    ThreadDetail {
        summary: ThreadSummary {
            id,
            account_id: if home { "home" } else { "work" }.into(),
            subject,
            participants: vec![from],
            snippet: String::new(),
            last_date: 0,
            message_count: u32::try_from(messages.len()).unwrap(),
            unread: false,
            favourite: false,
            has_attachments: !files.is_empty(),
            category_id: None,
            reason: None,
            snoozed_until: None,
            can: ThreadCan::default(),
        },
        messages,
    }
}

/// What an agent is handed of each conversation of the sample mailbox, in the
/// order of `mail.json`: every detail the app recognises replaced, and
/// nothing at all of a conversation that lets someone in. The category, the
/// reason and the dates are the sample's own.
fn mail() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/lib/sample/mail.json");
    let mailbox: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let threads = mailbox["threads"].as_array().expect("conversations");
    let handed = threads.iter().zip(1..).map(|(thread, id)| {
        let thread = stored(id, thread);
        if Verdict::of(&thread).kept_back() {
            Value::Null
        } else {
            // The sample's agent reads a conversation whole.
            let all = u32::try_from(thread.messages.len()).unwrap();
            serde_json::to_value(handed_over(&thread, None, all)).unwrap()
        }
    });
    handed.collect()
}

async fn told() -> Value {
    let levels = [
        AgentLevel::None,
        AgentLevel::Read,
        AgentLevel::Organise,
        AgentLevel::Draft,
    ];
    // A key of this run. Only its shape is recorded.
    let key = desk().2;
    let digits = key.rsplit('_').next().expect("has digits");
    let begins = key.strip_suffix(digits).expect("ends with them");
    assert!(
        begins.ends_with('_') && !digits.is_empty(),
        "a key has two parts"
    );
    json!({
        "tools": tools().await,
        "actions": ACTIONS,
        "levels": levels,
        "limits": AGENT_LIMITS,
        "keyBegins": begins,
        "keyDigits": digits.len(),
        "mailIsData": MAIL_IS_DATA,
        "instructions": instructions(),
        "withheld": WITHHELD,
        "putHere": reason(),
        "refusals": refusals(),
        "errors": errors(),
        "mail": mail(),
    })
}

/// Set DESKPOST_WRITE_SNAPSHOTS=1 to record the file again after a change to
/// the tools, the limits, a refusal or one of these failures, then read the
/// diff.
#[tokio::test]
async fn the_sample_agent_says_what_the_app_says() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/lib/sample/agent.json");
    let current = told().await;
    if std::env::var_os("DESKPOST_WRITE_SNAPSHOTS").is_some() {
        let text = serde_json::to_string_pretty(&current).unwrap() + "\n";
        std::fs::write(&path, text).unwrap();
    }
    let recorded = std::fs::read(&path).expect("src/lib/sample/agent.json is recorded");
    let recorded: Value = serde_json::from_slice(&recorded).unwrap();
    assert_eq!(current, recorded, "{}", path.display());
}

/// No key is in the file: the sample makes up its own, which opens nothing.
#[tokio::test]
async fn the_recorded_file_holds_no_key() {
    let text = told().await.to_string();
    let begins = "deskpost_agent_";
    let after = text.split(begins).skip(1);
    for rest in after {
        assert!(
            !rest.starts_with(|c: char| c.is_ascii_hexdigit()),
            "{rest:.20}"
        );
    }
}
