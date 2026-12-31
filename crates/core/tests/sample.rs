//! Holds the interface's sample mailbox to the store. The interface and its
//! tests run on `src/lib/sample/backend.ts`, which is a second mailbox. So one
//! script, `src/lib/sample/steps.json`, is played twice on the invented mail
//! of `mail.json`: here on the real store, and by `tests/samplestore.test.ts`
//! on the sample. What the store answered is kept in `played.json`.
//!
//! Set SORTWREN_WRITE_SNAPSHOTS=1 to record the answers again, then read the
//! diff. What the script leaves out, and why, is at its beginning.

mod common;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;

use common::add_account;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use sortwren_core::Store;
use sortwren_core::model::*;

const HOUR: Millis = 60 * 60 * 1000;
const ACCOUNTS: [(&str, &str); 2] = [
    ("work", "sam@okafor.example"),
    ("home", "sam.okafor@postbox.example"),
];
const VIEWS: [View; 7] = [
    View::Inbox,
    View::Favourites,
    View::Snoozed,
    View::Sent,
    View::Archive,
    View::Trash,
    View::Junk,
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mailbox {
    /// Messages the owner had already sent to an address.
    written_before: BTreeMap<String, u32>,
    rules: Vec<Rule>,
    categories: Vec<Category>,
    threads: Vec<Thread>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Thread {
    from: Option<Address>,
    to: Option<Vec<Address>>,
    subject: String,
    /// Oldest first. A leading "> " marks one the owner wrote.
    messages: Vec<String>,
    hours_ago: f64,
    account: String,
    unread: bool,
    favourite: bool,
    files: Vec<File>,
    newsletter: bool,
    list_id: Option<String>,
    /// The category the owner chose.
    moved: Option<String>,
    view: View,
    html: Option<String>,
}

impl Default for Thread {
    fn default() -> Self {
        Self {
            from: None,
            to: None,
            subject: String::new(),
            messages: Vec::new(),
            hours_ago: 0.0,
            account: "work".into(),
            unread: false,
            favourite: false,
            files: Vec::new(),
            newsletter: false,
            list_id: None,
            moved: None,
            view: View::Inbox,
            html: None,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    filename: String,
    mime_type: String,
    size: usize,
}

#[derive(Deserialize)]
struct Script {
    now: Millis,
    /// The fields of a list and of a draft that a step does not name.
    list: Value,
    draft: Value,
    parts: Vec<Part>,
}

#[derive(Deserialize)]
struct Part {
    what: String,
    steps: Vec<Vec<Value>>,
}

fn sample(file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../src/lib/sample")
        .join(file)
}

fn read<T: DeserializeOwned>(file: &str) -> T {
    let text = std::fs::read(sample(file)).expect("is there");
    serde_json::from_slice(&text).unwrap_or_else(|error| panic!("{file}: {error}"))
}

fn message(uid: u32, account: &str, folder: &str, date: Millis) -> IncomingMessage {
    let (_, email) = ACCOUNTS.iter().find(|(id, _)| *id == account).unwrap();
    let owner = Address {
        name: Some("Sam Okafor".into()),
        email: (*email).into(),
    };
    IncomingMessage {
        account_id: account.into(),
        folder: folder.into(),
        to: vec![owner.clone()],
        from: owner,
        date,
        seen: true,
        ..common::mail(uid, "", "")
    }
}

/// The sample mail in a real store, brought in as it came: oldest first, with
/// what was written before. Gives the conversations in the order of
/// `mail.json` as well, which is how the sample numbers them.
fn mailbox(mail: &Mailbox, now: Millis) -> (Store, Vec<ThreadId>) {
    let store = Store::open_in_memory().unwrap();
    for (id, email) in ACCOUNTS {
        add_account(&store, id, email, MailProvider::Custom);
    }
    for category in &mail.categories {
        store.save_category(category.clone()).unwrap();
    }
    for rule in &mail.rules {
        let new = Rule {
            id: 0,
            ..rule.clone()
        };
        assert_eq!(store.save_rule(new).unwrap().id, rule.id);
    }

    let mut uid = 0;
    for (address, times) in &mail.written_before {
        for _ in 0..*times {
            uid += 1;
            let mut earlier = message(uid, "work", "Sent", now - 2_000 * HOUR);
            earlier.to = vec![common::address(address)];
            store.ingest(vec![earlier], now).unwrap();
        }
    }
    // It is known how often, and the mail itself is in no folder any more.
    store.retain_uids("work", "Sent", &[], 1).unwrap();

    let mut order: Vec<_> = mail.threads.iter().enumerate().collect();
    order.sort_by(|(_, a), (_, b)| b.hours_ago.total_cmp(&a.hours_ago));
    let mut ids = vec![0; order.len()];
    for (index, thread) in order {
        let messages = incoming(thread, &mut uid, now);
        let last = messages.last().expect("a message");
        let list = common::query(match thread.view {
            View::Archive => View::Inbox,
            view => view,
        });
        let (subject, account) = (last.subject.clone(), last.account_id.clone());
        for message in messages {
            store.ingest(vec![message], now).unwrap();
        }
        // It is the newest there is, so it is first in its list.
        let newest = store.threads(&list, now).unwrap().items.remove(0);
        assert_eq!((newest.subject, newest.account_id), (subject, account));
        ids[index] = newest.id;
        if let Some(category) = &thread.moved {
            let action = ThreadAction::Categorize {
                category_id: Some(category.clone()),
                learn: false,
            };
            store.apply(&[newest.id], &action, now).unwrap();
        }
        if thread.view == View::Archive {
            let archive = ThreadAction::Archive;
            store.apply(&[newest.id], &archive, now).unwrap();
        }
    }
    (store, ids)
}

/// The messages of a sample conversation, oldest first.
fn incoming(thread: &Thread, uid: &mut u32, now: Millis) -> Vec<IncomingMessage> {
    let from = thread.from.clone().expect("a sender");
    let ago = Duration::from_secs_f64(thread.hours_ago * 3_600.0).as_millis();
    let last = now - Millis::try_from(ago).unwrap();
    let mut messages: Vec<IncomingMessage> = Vec::new();
    for (left, raw) in (0..thread.messages.len()).rev().zip(&thread.messages) {
        *uid += 1;
        let own = raw.strip_prefix("> ");
        let folder = match (own, thread.view) {
            (Some(_), _) => "Sent",
            (None, View::Junk) => "Junk",
            // What is archived was in the inbox before.
            _ => "INBOX",
        };
        let date = last - i64::try_from(left).unwrap() * 5 * HOUR;
        let base = message(*uid, &thread.account, folder, date);
        let (from, to) = match own {
            Some(_) => (base.from.clone(), vec![from.clone()]),
            None => (from.clone(), base.to.clone()),
        };
        let mut message = IncomingMessage {
            from,
            to: thread.to.clone().unwrap_or(to),
            subject: thread.subject.clone(),
            text: own.unwrap_or(raw).into(),
            in_reply_to: messages
                .last()
                .and_then(|earlier| earlier.message_id.clone()),
            list_id: thread.list_id.clone(),
            list_unsubscribe: thread
                .newsletter
                .then(|| "<https://list.example/leave>".into()),
            ..base
        };
        if left == 0 {
            message.seen = !thread.unread;
            message.flagged = thread.favourite;
            message.html.clone_from(&thread.html);
            let files = thread.files.iter().map(|file| IncomingAttachment {
                filename: file.filename.clone(),
                mime_type: file.mime_type.clone(),
                content_id: None,
                inline: false,
                data: vec![0; file.size],
            });
            message.attachments = files.collect();
        }
        messages.push(message);
    }
    messages
}

/// Names for ids and tokens that are made up on the way, in the order they
/// come: `draft-1` is the first new draft. What the sample mail has goes by the
/// number or id it has in the sample.
struct Names {
    given: HashMap<String, Value>,
    count: HashMap<&'static str, u32>,
}

impl Names {
    fn new(mail: &Mailbox, store: &Store, threads: &[ThreadId]) -> Self {
        let rules = mail.rules.iter().map(|rule| ("rule", json!(rule.id)));
        let categories = mail.categories.iter().map(|c| ("category", json!(c.id)));
        let own = rules.chain(categories);
        let mut given: HashMap<_, _> = own.map(|(kind, id)| (format!("{kind} {id}"), id)).collect();
        // The sample numbers these in the order of the file.
        let details = threads.iter().map(|id| store.thread(*id).unwrap());
        let (mut messages, mut files) = (0, 0);
        for (detail, number) in details.zip(1..) {
            given.insert(format!("thread {}", detail.summary.id), json!(number));
            for message in detail.messages {
                messages += 1;
                given.insert(format!("message {}", message.id), json!(messages));
                for file in message.attachments {
                    files += 1;
                    given.insert(format!("file {}", file.id), json!(files));
                }
            }
        }
        Self {
            given,
            count: HashMap::new(),
        }
    }

    fn name(&mut self, kind: &'static str, id: &Value) -> Value {
        // Nothing, or a draft that is not saved yet.
        if id.is_null() || id == 0 {
            return id.clone();
        }
        let count = &mut self.count;
        let given = self.given.entry(format!("{kind} {id}")).or_insert_with(|| {
            let number = count.entry(kind).or_default();
            *number += 1;
            json!(format!("{kind}-{number}"))
        });
        given.clone()
    }

    /// The id or token behind a name, or what was given when it is no name.
    fn behind(&self, kind: Option<&str>, name: &Value) -> Value {
        let known = self.given.iter().find_map(|(key, given)| {
            let (of, id) = key.split_once(' ')?;
            let named = given == name && kind.is_none_or(|kind| kind == of);
            named.then(|| serde_json::from_str(id).unwrap())
        });
        known.unwrap_or_else(|| name.clone())
    }

    fn threads(&mut self, ids: impl IntoIterator<Item = ThreadId>) -> Vec<Value> {
        let ids = ids.into_iter();
        ids.map(|id| self.name("thread", &json!(id))).collect()
    }

    /// For conversations that come in no particular order.
    fn sorted(&mut self, ids: Vec<ThreadId>) -> Value {
        let mut ids = self.threads(ids);
        ids.sort_by_key(Value::as_i64);
        json!(ids)
    }

    /// An answer with names in it. `ids` is what its own `id` is one of.
    fn put(&mut self, answer: Value, ids: Option<&'static str>) -> Value {
        match answer {
            Value::Array(all) => all.into_iter().map(|one| self.put(one, ids)).collect(),
            Value::Object(fields) => {
                let mut named = Map::new();
                for (key, value) in fields {
                    let value = match (key.as_str(), ids) {
                        ("id", Some(kind)) => self.name(kind, &value),
                        ("categoryId", _) => self.name("category", &value),
                        ("ruleId", _) => self.name("rule", &value),
                        ("undoToken", _) => self.name("undo", &value),
                        ("nextCursor", _) => self.name("cursor", &value),
                        ("threadId", _) => self.name("thread", &value),
                        ("sourceMessageId", _) => self.name("message", &value),
                        ("changed", _) => self.sorted(taken(&value)),
                        ("draft", _) => self.put(value, Some("draft")),
                        ("summary", _) => self.put(value, Some("thread")),
                        ("messages", _) => self.put(value, Some("message")),
                        ("attachments", Some("message")) => self.put(value, Some("file")),
                        // How many unread there are in each.
                        ("categories", _) => {
                            let counts = value.as_object().unwrap().iter();
                            let mut named = Map::new();
                            for (id, count) in counts {
                                let name = self.name("category", &json!(id));
                                named.insert(name.as_str().unwrap().into(), count.clone());
                            }
                            Value::Object(named)
                        }
                        _ => self.put(value, None),
                    };
                    named.insert(key, value);
                }
                Value::Object(named)
            }
            other => other,
        }
    }
}

/// One mailbox while a part of the script is played on it.
struct Player<'a> {
    script: &'a Script,
    store: Store,
    now: Millis,
    names: Names,
}

type Played = Result<Value, AppError>;

fn told<T: serde::Serialize>(answer: T) -> Played {
    Ok(serde_json::to_value(answer).unwrap())
}

fn taken<T: DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap_or_else(|error| panic!("{value}: {error}"))
}

impl Player<'_> {
    /// What a step gives a call, with ids for names and a time for `now+3h`.
    fn meant(&self, given: &Value) -> Value {
        match given {
            Value::String(text) => {
                if let Some(hours) = text.strip_prefix("now+").and_then(|t| t.strip_suffix('h')) {
                    return json!(self.now + hours.parse::<Millis>().unwrap() * HOUR);
                }
                self.names.behind(None, given)
            }
            Value::Array(all) => all.iter().map(|one| self.meant(one)).collect(),
            Value::Object(fields) => fields
                .iter()
                .map(|(key, value)| (key.clone(), self.meant(value)))
                .collect(),
            other => other.clone(),
        }
    }

    fn with<T: DeserializeOwned>(&self, fields: &Value, given: &Value) -> T {
        let mut all = fields.clone();
        let given = given.as_object().expect("fields").clone();
        all.as_object_mut().unwrap().extend(given);
        taken(&all)
    }

    fn list<T: DeserializeOwned>(&self, given: &Value) -> T {
        self.with(&self.script.list, given)
    }

    fn draft(&self, given: &Value) -> Draft {
        let mut draft: Draft = self.with(&self.script.draft, given);
        let source = self
            .names
            .behind(Some("message"), &json!(draft.source_message_id));
        draft.source_message_id = taken(&source);
        draft
    }

    /// The conversations a step means by these numbers.
    fn threads(&self, given: &Value) -> Vec<ThreadId> {
        let numbers = given.as_array().expect("numbers").iter();
        let ids = numbers.map(|number| self.names.behind(Some("thread"), number));
        ids.map(|id| taken(&id)).collect()
    }

    fn step(&mut self, step: &[Value]) -> Value {
        let call = step[0].as_str().expect("a call");
        let given: Vec<Value> = step[1..].iter().map(|one| self.meant(one)).collect();
        let ids = match call {
            "categories" | "saveCategory" => Some("category"),
            "rules" | "saveRule" => Some("rule"),
            "drafts" | "saveDraft" | "openDraft" | "cancelSend" => Some("draft"),
            "outbox" | "send" => Some("outbox"),
            "rows" | "summary" => Some("thread"),
            _ => None,
        };
        match self.play(call, &given) {
            Ok(answer) => json!({ "step": step, "gives": self.names.put(answer, ids) }),
            Err(error) => json!({ "step": step, "fails": error }),
        }
    }

    fn play(&mut self, call: &str, given: &[Value]) -> Played {
        let (store, now) = (self.store.clone(), self.now);
        match call {
            "threads" => {
                let page = store.threads(&self.list(&given[0]), now)?;
                let ids = self.names.threads(page.items.iter().map(|item| item.id));
                told(json!({ "ids": ids, "nextCursor": page.next_cursor }))
            }
            "rows" => told(store.threads(&self.list(&given[0]), now)?.items),
            "listed" => {
                let asked = self.threads(&given[1]);
                let there = store.listed(&self.list(&given[0]), &asked, now)?;
                told(self.names.sorted(there))
            }
            "places" => {
                let asked = self.threads(&given[0]);
                let mut places = Map::new();
                for view in VIEWS {
                    let view = json!(view);
                    let list = self.list(&json!({ "view": view }));
                    let there = store.listed(&list, &asked, now)?;
                    if !there.is_empty() {
                        places.insert(taken(&view), self.names.sorted(there));
                    }
                }
                told(places)
            }
            "thread" => told(store.thread(self.threads(&json!([given[0]]))[0])?),
            "summary" => told(store.thread(self.threads(&json!([given[0]]))[0])?.summary),
            "counts" => told(store.counts(given[0].as_str(), now)?),
            "apply" => {
                let asked = self.threads(&given[0]);
                told(store.apply(&asked, &taken(&given[1]), now)?)
            }
            "undo" => told(store.undo(&taken::<String>(&given[0]), now)?),
            "categories" => told(store.categories()?),
            "saveCategory" => told(store.save_category(taken(&given[0]))?),
            "deleteCategory" => told(store.delete_category(&taken::<String>(&given[0]))?),
            "rules" => told(store.rules()?),
            "saveRule" => told(store.save_rule(taken(&given[0]))?),
            "deleteRule" => told(store.delete_rule(taken(&given[0]))?),
            "resort" => told(store.resort_inbox(now)?),
            "drafts" => told(store.drafts()?),
            "saveDraft" => told(store.save_draft(self.draft(&given[0]), now)?),
            "openDraft" => told(store.open_draft(taken(&given[0]), now)?),
            "deleteDraft" => told(store.delete_draft(taken(&given[0]))?),
            "send" => {
                // As `Core::queue_draft`: without a time, after the time to undo.
                let undo = Millis::from(store.settings()?.undo_send_seconds) * 1000;
                let at = given[1].as_i64().unwrap_or(now + undo);
                told(store.enqueue(self.draft(&given[0]), at)?)
            }
            "outbox" => told(store.outbox()?),
            "cancelSend" => told(store.cancel_send(taken(&given[0]), now)?),
            "wait" => {
                self.now += given[0].as_i64().expect("hours") * HOUR;
                // The app sends what is due. Nothing goes wrong here.
                for item in store.due_outbox(self.now)? {
                    store.finish_send(item.id)?;
                }
                told(())
            }
            _ => panic!("no step is called {call}"),
        }
    }
}

fn played() -> Value {
    let mail: Mailbox = read("mail.json");
    let script: Script = read("steps.json");
    let parts = script.parts.iter().map(|part| {
        let (store, threads) = mailbox(&mail, script.now);
        let mut player = Player {
            script: &script,
            now: script.now,
            names: Names::new(&mail, &store, &threads),
            store,
        };
        let steps: Vec<Value> = part.steps.iter().map(|step| player.step(step)).collect();
        json!({ "what": part.what, "steps": steps })
    });
    parts.collect()
}

#[test]
fn the_sample_mailbox_answers_as_the_store_does() {
    let current = played();
    if std::env::var_os("SORTWREN_WRITE_SNAPSHOTS").is_some() {
        let text = serde_json::to_string_pretty(&current).unwrap() + "\n";
        std::fs::write(sample("played.json"), text).unwrap();
    }
    let recorded: Value = read("played.json");
    let parts = current.as_array().unwrap().iter();
    for (part, recorded) in parts.zip(recorded.as_array().unwrap()) {
        let steps = part["steps"].as_array().unwrap().iter();
        for (step, recorded) in steps.zip(recorded["steps"].as_array().unwrap()) {
            assert_eq!(step, recorded, "in {}: record it again", part["what"]);
        }
    }
    assert_eq!(current, recorded, "record it again and read the diff");
}

/// The mail comes in here as in the test that sorts it for the sample, so what
/// both tell of it is the same.
#[test]
fn the_mail_is_sorted_as_the_sample_shows_it() {
    let mail: Mailbox = read("mail.json");
    let facts: Value = read("facts.json");
    let (store, threads) = mailbox(&mail, read::<Script>("steps.json").now);
    for (sorted, id) in facts["sorted"].as_array().unwrap().iter().zip(threads) {
        let summary = store.thread(id).unwrap().summary;
        let here = summary.category_id.map_or(
            Value::Null,
            |id| json!({ "categoryId": id, "reason": summary.reason }),
        );
        assert_eq!(&here, sorted, "{}", summary.subject);
    }
}
