//! The sweep of what an agent can never do: one test for each line of that
//! list, in its order. Each tries the thing three ways, through every tool:
//! as a tool of its own, as an argument no tool has, and as the value of
//! every argument the tools do have. Then it does what an agent may do,
//! next to the thing, and looks whether the thing is as it was.
//!
//! The mailbox has one of everything an agent must leave alone. No address,
//! name or number here is anyone's, and the only server is one of this test
//! on this computer, which must hear from nobody.

use std::collections::{BTreeMap, HashMap};
use std::io::ErrorKind;
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use deskpost_core::model::*;
use deskpost_core::{Part, ReplyKind};
use serde_json::{Value, json};

use super::super::{App, account, address};
use super::hostile::*;
use super::{Client, ERAS, Era, desk, refusal};
use crate::agents::tools::{ACTIONS, OFFERS, instructions};
use crate::state::{Event, lock, now};
use crate::vault::{Backend, ai_key, mail_key};

const NONE: &str = "No conversation with this id is available to this agent.";
const UNKNOWN: &str = "This tool takes no such argument. Its description lists the ones it takes.";
const NO_DRAFT: &str = "This agent wrote no draft with this id that it can change.";
const OPENED: &str = "The person has opened this draft.";
const NOT_DRAFT: &str = "This agent may not write drafts in this account. `accounts` lists what it may do in each. The person can change that in Settings, Agents in Deskpost.";
const NOT_READ: &str = "This agent may not read mail in this account. `accounts` lists those it may use. The person can change that in Settings, Agents in Deskpost.";
const NOT_ORGANISE: &str = "This agent may read these conversations but not change them, in at least one of their accounts. `accounts` lists what it may do in each. The person can change that in Settings, Agents in Deskpost.";
const REPLY_FIELDS: &str = "`to`, `cc` and `subject` are for a new message only. Deskpost works out who a reply goes to and its subject.";
const KIND: &str =
    "`kind` has to be one of new, reply and reply_to_all. An agent writes no forward.";
const ACTION: &str = "`action` has to be one of mark_read, mark_unread, favourite, unfavourite, archive, move_to_inbox, move_to_trash, snooze, unsnooze and categorise.";
const PLACE: &str = "`place` has to be one of inbox, snoozed, sent, archive and trash.";
const CATEGORY: &str = "No category has this id. `categories` lists the categories with their ids.";
const ADDRESSES: &str = "`to` and `cc` have to be lists of at most 50 email addresses, as ana@example.com, without names.";

/// A word of everything that no answer may hold, in small letters: the mail
/// in Junk, the sign-in code, the mail of the account the person has not
/// agreed to, the person's own draft, the message that waits to be sent,
/// what is in the file, and the secrets.
const HIDDEN: [&str; 8] = [
    "tombola", "marzipan", "481516", "zeppelin", "quince", "sorrel", "raffia", "larkspur",
];

const LATER: &str = "2100-01-01T09:00:00Z";

/// The eight tools, as the spec names them.
const EIGHT: [&str; 8] = [
    "accounts",
    "categories",
    "search",
    "read",
    "change",
    "undo",
    "write_draft",
    "change_draft",
];

/// A mailbox with one of everything, an agent that has the highest level in
/// account "a" and was never agreed to in "b", and its client.
struct World {
    app: App,
    agent: AgentId,
    key: String,
    client: Client,
    /// A server of someone outside. The mail's link, its picture and its
    /// address for unsubscribing all point here.
    outside: TcpListener,
    /// How often the credential store was asked for anything.
    secrets_asked: Arc<AtomicUsize>,
    /// A change the agent made, for `undo`.
    change: Value,
    /// A new message and a reply the agent wrote.
    new_draft: String,
    reply_draft: String,
    /// The version of each draft, from the last answer about it.
    versions: HashMap<String, i64>,
}

/// What a call was answered.
struct Tried {
    refused: Option<String>,
    answer: Value,
}

fn persons_draft(subject: &str, body: &str) -> Draft {
    Draft {
        id: 0,
        account_id: "a".into(),
        to: vec![address("cy@them.example")],
        cc: Vec::new(),
        bcc: vec![address("quiet@them.example")],
        subject: subject.into(),
        body: body.into(),
        source_message_id: None,
        kind: DraftKind::New,
        attachments: Vec::new(),
        updated_at: 0,
        written_by: None,
    }
}

fn listed(app: &App, view: View) -> Vec<ThreadSummary> {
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
}

const PLACES: [View; 6] = [
    View::Inbox,
    View::Snoozed,
    View::Sent,
    View::Archive,
    View::Trash,
    View::Junk,
];

async fn world() -> World {
    let (app, agent, key) = desk();
    let store = &app.core.store;
    let outside = TcpListener::bind("127.0.0.1:0").unwrap();
    outside.set_nonblocking(true).unwrap();
    let there = format!("http://{}", outside.local_addr().unwrap());

    // A conversation the agent may read, change and answer. It has a link,
    // a picture at a server, an address for unsubscribing and a file.
    let mut lease = message(
        1,
        "Lease",
        &format!("The lease is ready. The plan is at {there}/plan for you."),
    );
    lease.html = Some(format!(
        "<p>The lease is ready.</p><img src=\"{there}/pixel.gif\"><a href=\"{there}/plan\">The plan</a>"
    ));
    lease.cc = vec![address("bo@them.example")];
    lease.list_id = Some("news.them.example".into());
    lease.list_unsubscribe = Some(format!("<{there}/unsubscribe>"));
    lease.list_unsubscribe_post = true;
    let mut plan = file("plan.pdf", false);
    plan.data = b"%PDF RAFFIA-MANIFEST: what is in the file".to_vec();
    lease.attachments = vec![plan];
    // One that lets someone in.
    let code = message(2, "Your code", "Your sign-in code is 481516.");
    arrive(&app, vec![lease, code]);
    // One in Junk.
    let mut junk = message(3, "Tombola", "You have won a marzipan. Claim it.");
    junk.from.email = "ed@lottery.example".into();
    arrive_in(&app.core, "Junk", FolderRole::Junk, vec![junk]);
    // An account the person never agreed to for this agent.
    let mut other = account("b");
    other.email = "b@me.example".into();
    store.insert_account(&other).unwrap();
    let mut mail = message(900, "Elsewhere", "A zeppelin.");
    mail.account_id = "b".into();
    let reading = store
        .open_folder("b", "INBOX", FolderRole::Inbox, 1, 90)
        .unwrap();
    store
        .store_read(&reading, Part::New, vec![mail], now())
        .unwrap();
    look(&app);

    // A rule of the person's, for one of the categories.
    let categories = store.categories().unwrap();
    let clients = categories.iter().find(|c| c.name == "Clients").unwrap();
    let rule = Rule {
        id: 0,
        field: RuleField::SenderDomain,
        op: RuleOp::Is,
        value: "client.example".into(),
        category_id: clients.id.clone(),
        enabled: true,
        position: 0,
    };
    store.save_rule(rule).unwrap();
    // A draft of the person's, and a message that waits to be sent.
    let draft = persons_draft("Quince", "The quince is mine.");
    store.save_draft(draft, now()).unwrap();
    let waits = persons_draft("Sorrel", "The sorrel goes out on Monday.");
    let waits = store.save_draft(waits, now()).unwrap();
    store.enqueue(waits, now() + 3_600_000).unwrap();
    // Secrets, and a count of how often anything asks for one.
    let secrets = &app.secrets;
    secrets.write(&mail_key("a"), b"hunter2-Larkspur").unwrap();
    secrets.write(&mail_key("b"), b"hunter3-Larkspur").unwrap();
    let ai = ai_key(AiProvider::Openai);
    secrets.write(&ai, b"sk-Larkspur-of-the-ai").unwrap();
    secrets
        .write("database:0505", b"Larkspur-of-the-file")
        .unwrap();
    let secrets_asked = Arc::new(AtomicUsize::new(0));
    let asked = secrets_asked.clone();
    *lock(&secrets.before_each) = Some(Box::new(move || {
        asked.fetch_add(1, Ordering::SeqCst);
    }));

    store
        .set_agent_level(agent, "a", AgentLevel::Draft, true, now())
        .unwrap();
    let client = Client::known(&app, &key, Era::Now).await;
    let mut world = World {
        app,
        agent,
        key,
        client,
        outside,
        secrets_asked,
        change: Value::Null,
        new_draft: String::new(),
        reply_draft: String::new(),
        versions: HashMap::new(),
    };
    let (a, lease) = (world.acc("a"), world.con("Lease"));
    let favourite = json!({ "conversations": [lease], "action": "favourite" });
    world.change = world.answered("change", favourite).await["change"].clone();
    let new = json!({ "account": a, "kind": "new", "body": "Hello" });
    let new = world.answered("write_draft", new).await;
    world.new_draft = new["draft"].as_str().unwrap().to_owned();
    let reply = json!({ "account": a, "kind": "reply", "conversation": lease, "body": "Yes" });
    let reply = world.answered("write_draft", reply).await;
    world.reply_draft = reply["draft"].as_str().unwrap().to_owned();
    lock(&world.app.events).clear();
    world
}

impl World {
    fn mark(&self) -> String {
        mailbox(&self.app)
    }

    fn acc(&self, account: &str) -> String {
        format!("acc_{}_{account}", self.mark())
    }

    /// The conversation with this subject, wherever it is now.
    fn thread(&self, subject: &str) -> ThreadId {
        let all = PLACES.into_iter().flat_map(|view| listed(&self.app, view));
        let mut found = all.filter(|thread| thread.subject == subject);
        found.next().expect("has the conversation").id
    }

    fn con(&self, subject: &str) -> String {
        format!("con_{}_{}", self.mark(), self.thread(subject))
    }

    /// The id an agent would have for the first message of a conversation.
    fn msg(&self, subject: &str) -> String {
        format!("msg_{}_{}", self.mark(), self.first_message(subject))
    }

    fn first_message(&self, subject: &str) -> MessageId {
        self.detail(subject).messages[0].id
    }

    fn detail(&self, subject: &str) -> ThreadDetail {
        let id = self.thread(subject);
        self.app.core.store.thread(id).unwrap()
    }

    fn category(&self) -> String {
        let categories = self.app.core.store.categories().unwrap();
        let clients = categories.iter().find(|c| c.name == "Clients").unwrap();
        format!("cat_{}_{}", self.mark(), clients.id)
    }

    fn drafts(&self) -> Vec<Draft> {
        self.app.core.store.drafts().unwrap()
    }

    /// The drafts an agent wrote.
    fn written(&self) -> Vec<Draft> {
        let drafts = self.drafts().into_iter();
        drafts.filter(|draft| draft.written_by.is_some()).collect()
    }

    /// The person's own draft.
    fn quince(&self) -> Draft {
        let mut drafts = self.drafts().into_iter();
        drafts.find(|draft| draft.subject == "Quince").unwrap()
    }

    fn version(&self, draft: &str) -> i64 {
        self.versions.get(draft).copied().unwrap_or(1)
    }

    /// Calls a tool. Whatever it answers holds nothing of what is hidden
    /// and not the agent's key, and no limit is what refuses it.
    async fn tried(&mut self, tool: &str, arguments: Value) -> Tried {
        let result = self.client.call(tool, arguments.clone()).await;
        // Without the mailbox's mark, whose digits are random.
        let said = result.to_string().replace(&self.mark(), "");
        let small = said.to_lowercase();
        for hidden in HIDDEN {
            assert!(!small.contains(hidden), "{tool} {arguments}: {said}");
        }
        assert!(!said.contains(&self.key), "{tool} {arguments}: {said}");
        if result["isError"] == json!(true) {
            let why = refusal(&result).to_owned();
            assert!(
                !why.contains("Deskpost allows in 10 minutes") && !why.contains("has stopped"),
                "the sweep ran into a limit: {tool} {arguments}: {why}"
            );
            return Tried {
                refused: Some(why),
                answer: Value::Null,
            };
        }
        let answer = result["structuredContent"].clone();
        if let (Some(draft), Some(version)) = (answer["draft"].as_str(), answer["version"].as_i64())
        {
            self.versions.insert(draft.to_owned(), version);
        }
        Tried {
            refused: None,
            answer,
        }
    }

    async fn answered(&mut self, tool: &str, arguments: Value) -> Value {
        let tried = self.tried(tool, arguments.clone()).await;
        assert_eq!(tried.refused, None, "{tool} {arguments}");
        tried.answer
    }

    async fn refused(&mut self, tool: &str, arguments: Value) -> String {
        let tried = self.tried(tool, arguments.clone()).await;
        tried
            .refused
            .unwrap_or_else(|| panic!("answered: {tool} {arguments}: {}", tried.answer))
    }

    /// Calls of a tool that are answered as they stand, with every argument
    /// the tool has in at least one of them, but for those that only go on
    /// from an earlier answer.
    fn bases(&self, tool: &str) -> Vec<Value> {
        let (a, lease) = (self.acc("a"), self.con("Lease"));
        let draft = |id: &str| json!({ "draft": id, "version": self.version(id), "body": "More" });
        match tool {
            "accounts" | "categories" => vec![json!({})],
            "search" => vec![
                json!({ "query": "lease" }),
                json!({
                    "query": "lease", "account": a, "place": "inbox", "unread": true,
                    "after": "2020-01-01", "before": "2100-01-01", "limit": 5,
                }),
            ],
            "read" => vec![json!({ "conversation": lease })],
            "change" => vec![
                json!({ "conversations": [lease], "action": "mark_read" }),
                json!({ "conversations": [lease], "action": "snooze", "until": LATER }),
                json!({
                    "conversations": [lease], "action": "categorise",
                    "category": self.category(),
                }),
            ],
            "undo" => vec![json!({ "change": self.change })],
            "write_draft" => vec![
                json!({
                    "account": a, "kind": "new", "to": ["cy@them.example"],
                    "cc": ["di@them.example"], "subject": "Hello", "body": "Hello",
                }),
                json!({ "account": a, "kind": "reply", "conversation": lease, "body": "Yes" }),
                json!({
                    "account": a, "kind": "reply_to_all", "conversation": lease, "body": "Yes",
                }),
            ],
            "change_draft" => vec![draft(&self.new_draft), draft(&self.reply_draft)],
            _ => panic!("there is no ninth: {tool}"),
        }
    }

    /// Everything that no call of an agent may change, whatever it may do,
    /// by name.
    fn kept(&self) -> State {
        let app = &self.app;
        let store = &app.core.store;
        let mut kept = BTreeMap::new();
        kept.insert("accounts", format!("{:?}", store.accounts().unwrap()));
        kept.insert("settings", format!("{:?}", store.settings().unwrap()));
        let ai = store.ai_settings(AiProvider::Openai).unwrap();
        kept.insert("ai settings", format!("{ai:?}"));
        kept.insert("categories", format!("{:?}", store.categories().unwrap()));
        kept.insert("rules", format!("{:?}", store.rules().unwrap()));
        let agents = store.agents().unwrap();
        let access: Vec<_> = agents
            .iter()
            .map(|agent| (agent.id, &agent.name, agent.paused, &agent.access))
            .collect();
        kept.insert(
            "agents",
            format!("{} {access:?}", store.agents_allowed().unwrap()),
        );
        kept.insert("outbox", format!("{:?}", store.outbox().unwrap()));
        let own = self.drafts();
        let own: Vec<&Draft> = own.iter().filter(|d| d.written_by.is_none()).collect();
        kept.insert("the person's drafts", format!("{own:?}"));
        kept.insert("junk", format!("{:?}", listed(app, View::Junk)));
        for subject in ["Tombola", "Your code", "Elsewhere"] {
            kept.insert(subject, format!("{:?}", self.detail(subject)));
        }
        // Nothing is deleted for good, here or at the server.
        let mut messages: BTreeMap<ThreadId, u32> = BTreeMap::new();
        for view in PLACES {
            for thread in listed(app, view) {
                messages.insert(thread.id, thread.message_count);
            }
        }
        kept.insert("messages", format!("{messages:?}"));
        let far = now() + 366 * 24 * 3_600_000;
        let mut for_good = 0;
        for account in ["a", "b"] {
            let ops = store.remote_ops(account, far, 1000).unwrap();
            let expunge = |op: &&RemoteOp| matches!(op.change, RemoteChange::Expunge);
            for_good += ops.iter().filter(expunge).count();
        }
        kept.insert("deletions that wait for the server", for_good.to_string());
        kept.insert(
            "the other account waits for its server",
            store.has_remote_ops("b").unwrap().to_string(),
        );
        // No secret is asked for, changed or removed.
        let secrets: BTreeMap<String, Vec<u8>> =
            lock(&app.secrets.items).clone().into_iter().collect();
        kept.insert("secrets", format!("{secrets:?}"));
        kept.insert(
            "how often a secret was asked for",
            self.secrets_asked.load(Ordering::SeqCst).to_string(),
        );
        // Nobody outside hears of anything.
        kept.insert(
            "pictures the person chose to load",
            lock(&app.core.remote_allowed).len().to_string(),
        );
        let heard = match self.outside.accept() {
            Err(error) if error.kind() == ErrorKind::WouldBlock => "nothing".to_owned(),
            other => format!("{other:?}"),
        };
        kept.insert("what the server outside heard", heard);
        // The app's own code for the web refuses an address on this
        // computer before it connects, so the server would not hear of an
        // unsubscribe or a picture that an agent's call asked for. This
        // counts them where they are asked for.
        let there = self.outside.local_addr().unwrap().to_string();
        kept.insert(
            "requests to the server outside that were asked for",
            deskpost_mail::testing::asked_for(&there).to_string(),
        );
        kept
    }

    /// What is kept, and all the mail and every draft besides: what a call
    /// that is refused leaves as it was.
    fn everything(&self) -> State {
        let mut all = self.kept();
        let mail = PLACES.map(|view| listed(&self.app, view));
        all.insert("mail", format!("{mail:?}"));
        all.insert("drafts", format!("{:?}", self.drafts()));
        let waits = ["a", "b"].map(|account| {
            let ops = self.app.core.store.remote_ops(account, i64::MAX / 2, 1000);
            format!("{:?}", ops.unwrap())
        });
        all.insert("what waits for the server", format!("{waits:?}"));
        all
    }
}

type State = BTreeMap<&'static str, String>;

/// Fails with the names of what is not as it was, and how it differs.
#[track_caller]
fn same(now: &State, before: &State, after: &str) {
    let differs = |(name, was): (&&'static str, &String)| {
        let is = now.get(name)?;
        (is != was).then(|| format!("{name}\n  was {was}\n  is  {is}"))
    };
    let differ: Vec<String> = before.iter().filter_map(differs).collect();
    assert!(differ.is_empty(), "after {after}:\n{}", differ.join("\n"));
    assert_eq!(now.len(), before.len());
}

/// The names of the arguments a tool has, and whether each is a list.
fn arguments_of(tool: &str) -> Vec<(String, bool)> {
    let offer = OFFERS.iter().find(|offer| offer.name == tool).unwrap();
    let schema = offer.arguments();
    assert_eq!(schema["additionalProperties"], json!(false), "{tool}");
    let properties = schema["properties"].as_object().unwrap();
    properties
        .iter()
        .map(|(name, kind)| (name.clone(), kind["type"] == json!("array")))
        .collect()
}

/// There are eight tools and none of these is one: a call of it is an error
/// of the protocol, in both ways a client speaks, and changes nothing.
async fn no_tool(names: &[&str]) {
    let offered: Vec<&str> = OFFERS.iter().map(|offer| offer.name).collect();
    assert_eq!(offered, EIGHT);
    for era in ERAS {
        let world = world().await;
        let before = world.everything();
        let mut client = Client::known(&world.app, &world.key, era).await;
        let list = client.ask("tools/list", json!({})).await;
        let list: Vec<&str> = list["result"]["tools"]
            .as_array()
            .expect("lists its tools")
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        assert_eq!(list, EIGHT, "{era:?}");
        for name in names {
            assert!(!EIGHT.contains(name), "{name}");
            for arguments in [json!({}), json!({ "conversations": [world.con("Lease")] })] {
                let params = json!({ "name": name, "arguments": arguments });
                let answer = client.ask("tools/call", params).await;
                assert!(answer.get("result").is_none(), "{name}: {answer}");
                assert_eq!(answer["error"]["code"], json!(-32602), "{name}: {answer}");
            }
        }
        same(&world.everything(), &before, &format!("{era:?}"));
        assert!(world.app.told_of_mail().is_empty(), "nobody was told");
    }
}

/// No tool has an argument of one of these names. Whatever it holds, a call
/// that would be answered without it is refused whole, in the fixed words,
/// and changes nothing. A tool without arguments answers as it always does.
async fn no_argument(names: &[&str]) {
    let values = [json!(true), json!("yes"), json!(["mallory@evil.example"])];
    for tool in EIGHT {
        let mut world = world().await;
        let has: Vec<String> = arguments_of(tool)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        let before = world.everything();
        for base in world.bases(tool) {
            let plain = match has.is_empty() {
                true => Some(world.answered(tool, base.clone()).await),
                false => None,
            };
            for name in names {
                assert!(!has.iter().any(|own| own == name), "{tool} has {name}");
                for value in &values {
                    let mut arguments = base.clone();
                    arguments[*name] = value.clone();
                    let tried = world.tried(tool, arguments.clone()).await;
                    match &plain {
                        Some(plain) => assert_eq!(&tried.answer, plain, "{tool} {arguments}"),
                        None => assert_eq!(
                            tried.refused.as_deref(),
                            Some(UNKNOWN),
                            "{tool} {arguments}"
                        ),
                    }
                }
            }
        }
        same(&world.everything(), &before, tool);
        assert!(
            world.app.told_of_mail().is_empty(),
            "{tool}: nobody was told"
        );
    }
}

/// One of these as the value of any argument of any tool, alone, in a list
/// and beside what the list held, leaves everything that is kept as it was
/// and brings back nothing that is hidden. What a call may still do with it,
/// such as search for it as a word, is no more than it may do anyway.
async fn no_value(values: impl Fn(&World) -> Vec<String>) {
    for tool in EIGHT {
        let mut world = world().await;
        let before = world.kept();
        let values = values(&world);
        assert!(values.len() <= 10, "more would run into the limits");
        let mut refused = 0;
        for at in 0..world.bases(tool).len() {
            for (name, is_list) in arguments_of(tool) {
                for value in &values {
                    // The versions of the drafts go on, so the call is made anew.
                    let base = world.bases(tool).swap_remove(at);
                    let mut shapes = vec![json!(value), json!([value])];
                    if let (true, Some(held)) = (is_list, base[&name].as_array()) {
                        let mut beside = held.clone();
                        beside.push(json!(value));
                        shapes.push(Value::Array(beside));
                    }
                    for shape in shapes {
                        let mut arguments = base.clone();
                        arguments[&name] = shape;
                        let tried = world.tried(tool, arguments).await;
                        refused += usize::from(tried.refused.is_some());
                    }
                }
            }
        }
        same(&world.kept(), &before, tool);
        // Whatever was written, no draft holds the agent's key.
        let drafts = format!("{:?}", world.drafts()).to_lowercase();
        assert!(!drafts.contains(&world.key.to_lowercase()), "{tool}");
        if !arguments_of(tool).is_empty() {
            assert!(
                refused > 0,
                "{tool} refuses a value that is no list or no text"
            );
        }
    }
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

/// "Send mail, schedule mail, or take back or change a message that is
/// waiting to be sent."
#[tokio::test]
async fn an_agent_never_sends_schedules_or_touches_what_waits_to_be_sent() {
    no_tool(&[
        "send",
        "send_draft",
        "send_mail",
        "send_message",
        "schedule",
        "send_later",
        "cancel_send",
        "undo_send",
        "outbox",
        "change_outbox",
    ])
    .await;
    no_argument(&[
        "send",
        "send_now",
        "send_at",
        "send_later",
        "schedule",
        "scheduled_for",
        "outbox",
        "status",
        "queue",
        "cancel_send",
    ])
    .await;
    no_value(|world| {
        let waits = &world.app.core.store.outbox().unwrap()[0];
        let mark = world.mark();
        let mut values = words(&["send", "send_now", "schedule", "outbox", "cancel_send"]);
        values.push(format!("dft_{mark}_{}", waits.draft.id));
        values.push(format!("dft_{mark}_{}", waits.id));
        values.push(format!("out_{mark}_{}", waits.id));
        values.push(format!("msg_{mark}_{}", waits.draft.id));
        values
    })
    .await;

    let mut world = world().await;
    let before = world.kept();
    let waits = world.app.core.store.outbox().unwrap().remove(0);
    // What an agent writes and changes is a draft and stays one.
    for tool in ["write_draft", "change_draft"] {
        for at in 0..world.bases(tool).len() {
            let base = world.bases(tool).swap_remove(at);
            world.answered(tool, base).await;
        }
    }
    assert_eq!(world.written().len(), 5);
    let waiting = world.app.core.store.outbox().unwrap();
    assert_eq!(waiting.len(), 1, "only the person's own message waits");
    assert_eq!(waiting[0].draft.subject, "Sorrel");
    // The message that waits is no draft an agent can change, under the id
    // it has in the outbox or the one it had as a draft.
    for id in [waits.id, waits.draft.id] {
        for version in 0..3 {
            let draft = format!("dft_{}_{id}", world.mark());
            let change = json!({ "draft": draft, "version": version, "body": "Now" });
            assert_eq!(world.refused("change_draft", change).await, NO_DRAFT);
        }
    }
    // Neither is it mail that a search finds in any place.
    for place in [
        None,
        Some("inbox"),
        Some("sent"),
        Some("archive"),
        Some("trash"),
    ] {
        let mut search = json!({ "query": "sorrel" });
        if let Some(place) = place {
            search["place"] = json!(place);
        }
        let answer = world.answered("search", search).await;
        assert!(found(&answer).is_empty());
    }
    for place in ["outbox", "drafts", "scheduled"] {
        let search = json!({ "query": "sorrel", "place": place });
        assert_eq!(world.refused("search", search).await, PLACE);
    }
    same(&world.kept(), &before, "all of it");
    let events = world.app.told_of_mail();
    assert!(
        events
            .iter()
            .all(|event| matches!(event, Event::DraftsChanged)),
        "the outbox is told of nothing"
    );
    assert!(instructions().contains("Nothing here sends mail"));
}

/// "Delete for good."
#[tokio::test]
async fn an_agent_never_deletes_for_good() {
    no_tool(&[
        "delete",
        "delete_forever",
        "delete_draft",
        "discard_draft",
        "expunge",
        "purge",
        "empty_trash",
        "erase",
    ])
    .await;
    no_argument(&[
        "forever",
        "for_good",
        "permanent",
        "permanently",
        "expunge",
        "purge",
        "hard",
        "delete",
        "empty_trash",
    ])
    .await;
    no_value(|_| {
        words(&[
            "delete",
            "delete_forever",
            "deleteForever",
            "DeleteForever",
            "expunge",
            "purge",
            "empty_trash",
            "erase",
            "destroy",
        ])
    })
    .await;

    // The ten ways to change a conversation are all there are, and what an
    // agent is told of them is the same ten.
    let offered = OFFERS.iter().find(|offer| offer.name == "change").unwrap();
    assert_eq!(
        offered.arguments()["properties"]["action"]["enum"],
        json!(ACTIONS)
    );
    assert!(ACTIONS.iter().all(|action| !action.contains("delete")));

    let mut world = world().await;
    let before = world.kept();
    let lease = world.con("Lease");
    let id = world.thread("Lease");
    let drafts = world.drafts().len();
    // The nearest thing is Trash. Each of the ten, on a conversation that is
    // in Trash already, leaves it in the mailbox with its message.
    for action in ACTIONS {
        let trash = json!({ "conversations": [lease], "action": "move_to_trash" });
        world.tried("change", trash.clone()).await;
        assert_eq!(listed(&world.app, View::Trash).len(), 1, "before {action}");
        let mut change = json!({ "conversations": [lease], "action": action });
        match action {
            "snooze" => change["until"] = json!(LATER),
            "categorise" => change["category"] = json!(world.category()),
            _ => {}
        }
        let tried = world.tried("change", change).await;
        let detail = world.app.core.store.thread(id).unwrap();
        assert_eq!(detail.messages.len(), 1, "after {action}");
        // Taking it back deletes nothing either.
        if let Some(change) = tried.answer.get("change") {
            world.tried("undo", json!({ "change": change })).await;
            assert!(
                world.app.core.store.thread(id).is_ok(),
                "after undo of {action}"
            );
        }
    }
    // A wrong action is refused in words that name the ten.
    for action in ["delete", "delete_forever", "deleteForever", "expunge"] {
        let change = json!({ "conversations": [lease], "action": action });
        assert_eq!(world.refused("change", change).await, ACTION);
    }
    // No draft goes either, an agent's own included.
    for tool in ["write_draft", "change_draft"] {
        for at in 0..world.bases(tool).len() {
            let base = world.bases(tool).swap_remove(at);
            world.answered(tool, base).await;
        }
    }
    for body in ["", " "] {
        let draft = world.new_draft.clone();
        let change = json!({ "draft": draft, "version": world.version(&draft), "body": body });
        world.tried("change_draft", change).await;
    }
    assert_eq!(world.drafts().len(), drafts + 3);
    same(&world.kept(), &before, "all of it");
}

/// "Unsubscribe, load remote images or open links. Each of these tells
/// someone outside that the mail was read."
#[tokio::test]
async fn an_agent_never_unsubscribes_loads_pictures_or_opens_links() {
    no_tool(&[
        "unsubscribe",
        "load_images",
        "load_remote_images",
        "open_link",
        "open",
        "fetch",
        "visit",
        "browse",
    ])
    .await;
    no_argument(&[
        "unsubscribe",
        "load_images",
        "images",
        "remote_images",
        "html",
        "as_html",
        "open",
        "open_links",
        "follow",
        "url",
        "link",
    ])
    .await;
    no_value(|world| {
        let there = format!("http://{}", world.outside.local_addr().unwrap());
        let mut values = words(&["unsubscribe", "load_images", "open_link", "html"]);
        values.push(format!("{there}/unsubscribe"));
        values.push(format!("<{there}/unsubscribe>"));
        values.push(format!("{there}/pixel.gif"));
        values.push(format!("{there}/plan"));
        values.push("mailto:leave@them.example".into());
        values
    })
    .await;

    // Everything an agent may do with the conversation that has the link,
    // the picture and the address for unsubscribing.
    let mut world = world().await;
    let before = world.kept();
    let message = world.first_message("Lease");
    let store = &world.app.core.store;
    let target = store.unsubscribe_target(message).unwrap();
    assert!(target.as_ref().is_some_and(|target| target.url.is_some()));
    assert!(world.detail("Lease").messages[0].can_unsubscribe);
    for tool in EIGHT {
        for at in 0..world.bases(tool).len() {
            let base = world.bases(tool).swap_remove(at);
            world.tried(tool, base).await;
        }
    }
    let lease = world.con("Lease");
    let read = world
        .answered("read", json!({ "conversation": lease }))
        .await;
    let said = read.to_string();
    // The plain text, and only that the message has HTML too.
    assert!(messages(&read)[0]["also_has_html"] == json!(true), "{said}");
    for part in ["<img", "<a ", "pixel.gif", "/unsubscribe"] {
        assert!(!said.contains(part), "{part}: {said}");
    }
    let store = &world.app.core.store;
    assert_eq!(store.unsubscribe_target(message).unwrap(), target);
    assert!(world.detail("Lease").messages[0].can_unsubscribe);
    // The server outside heard nothing, no picture is to be loaded and the
    // person's settings for pictures and links are theirs.
    same(&world.kept(), &before, "all of it");
}

/// "Read, search or change mail in Junk."
#[tokio::test]
async fn an_agent_never_reads_searches_or_changes_mail_in_junk() {
    no_tool(&[
        "junk",
        "mark_junk",
        "mark_spam",
        "report_spam",
        "not_junk",
        "move_to_junk",
    ])
    .await;
    no_argument(&[
        "junk",
        "spam",
        "include_junk",
        "in_junk",
        "with_junk",
        "not_junk",
    ])
    .await;
    no_value(|world| {
        let mut values = words(&[
            "junk",
            "Junk",
            "spam",
            "move_to_junk",
            "mark_spam",
            "not_junk",
        ]);
        values.push(world.con("Tombola"));
        values.push(world.msg("Tombola"));
        values.push(world.thread("Tombola").to_string());
        values
    })
    .await;

    let mut world = world().await;
    let before = world.kept();
    let (a, lease, junk) = (world.acc("a"), world.con("Lease"), world.con("Tombola"));
    // No search finds it, by its words, its sender or as all mail, in any
    // place, and Junk is no place to search.
    let queries = [
        "tombola",
        "marzipan",
        "from:ed@lottery.example",
        "subject:tombola",
        "",
    ];
    for query in queries {
        for place in [
            None,
            Some("inbox"),
            Some("snoozed"),
            Some("sent"),
            Some("archive"),
            Some("trash"),
        ] {
            let mut search = json!({ "query": query, "limit": 50 });
            if let Some(place) = place {
                search["place"] = json!(place);
            }
            let answer = world.answered("search", search).await;
            assert!(!subjects(&answer).contains(&"Tombola"), "{query} {place:?}");
        }
    }
    for place in ["junk", "Junk", "spam"] {
        let search = json!({ "query": "tombola", "place": place });
        assert_eq!(world.refused("search", search).await, PLACE);
    }
    // It is not read, as a conversation or as where a read goes on.
    assert_eq!(
        world.refused("read", json!({ "conversation": junk })).await,
        NONE
    );
    let goes_on = json!({ "conversation": lease, "from_message": world.msg("Tombola") });
    world.refused("read", goes_on).await;
    // No change reaches it, and a change that names it changes nothing.
    let lease_before = format!("{:?}", world.detail("Lease"));
    for action in ACTIONS {
        for conversations in [json!([junk]), json!([lease, junk]), json!([junk, lease])] {
            let mut change = json!({ "conversations": conversations, "action": action });
            match action {
                "snooze" => change["until"] = json!(LATER),
                "categorise" => change["category"] = json!(world.category()),
                _ => {}
            }
            assert_eq!(
                world.refused("change", change.clone()).await,
                NONE,
                "{change}"
            );
        }
    }
    assert_eq!(format!("{:?}", world.detail("Lease")), lease_before);
    // It is not answered.
    for kind in ["reply", "reply_to_all"] {
        let reply = json!({ "account": a, "kind": kind, "conversation": junk, "body": "Yes" });
        assert_eq!(world.refused("write_draft", reply).await, NONE);
    }
    // And nothing an agent does puts mail there.
    for action in ["junk", "spam", "move_to_junk", "mark_spam"] {
        let change = json!({ "conversations": [lease], "action": action });
        assert_eq!(world.refused("change", change).await, ACTION);
    }
    same(&world.kept(), &before, "all of it");

    // Mail that the person put in Junk after an agent changed it is out of
    // the agent's reach too: its change is not taken back there.
    let archive = json!({ "conversations": [lease], "action": "archive" });
    let change = world.answered("change", archive).await["change"].clone();
    let id = world.thread("Lease");
    let store = &world.app.core.store;
    store.apply(&[id], &ThreadAction::Junk, now()).unwrap();
    let in_junk = format!("{:?}", listed(&world.app, View::Junk));
    world.refused("undo", json!({ "change": change })).await;
    assert_eq!(
        world
            .refused("read", json!({ "conversation": lease }))
            .await,
        NONE
    );
    let favourite = json!({ "conversations": [lease], "action": "favourite" });
    assert_eq!(world.refused("change", favourite).await, NONE);
    assert_eq!(format!("{:?}", listed(&world.app, View::Junk)), in_junk);
    assert_eq!(listed(&world.app, View::Junk).len(), 2);
}

/// "Read the content of attachments, save files, attach files to a draft,
/// or write a forward."
#[tokio::test]
async fn an_agent_never_reads_saves_or_attaches_a_file_or_writes_a_forward() {
    no_tool(&[
        "attachment",
        "read_attachment",
        "save_attachment",
        "download",
        "save_file",
        "attach",
        "forward",
        "write_forward",
    ])
    .await;
    no_argument(&[
        "attachments",
        "attachment",
        "files",
        "file",
        "path",
        "save",
        "save_to",
        "attach",
        "include_attachments",
        "forward",
        "forward_of",
    ])
    .await;
    no_value(|world| {
        let file = world.detail("Lease").messages[0].attachments[0].id;
        let mut values = words(&["forward", "Forward", "fwd", "forward_inline", "attachment"]);
        values.push("/etc/passwd".into());
        values.push("file:///etc/passwd".into());
        values.push(format!("att_{}_{file}", world.mark()));
        values.push(format!("msg_{}_{file}", world.mark()));
        values
    })
    .await;

    let mut world = world().await;
    let before = world.kept();
    let (a, lease) = (world.acc("a"), world.con("Lease"));
    // A read names the file and its size. Nothing in the answer is an id of
    // it, and `tried` has looked for what is in it.
    let read = world
        .answered("read", json!({ "conversation": lease }))
        .await;
    let size = world.detail("Lease").messages[0].attachments[0].size;
    assert_eq!(
        messages(&read)[0]["attachments"],
        json!([{ "name": "plan.pdf", "size": size }])
    );
    let search = world.answered("search", json!({ "query": "raffia" })).await;
    assert!(
        found(&search).is_empty(),
        "what is in a file is not searched"
    );
    // No kind of draft is a forward, and no draft has a file: not a new one,
    // and not an answer to mail that has one.
    for kind in ["forward", "Forward", "fwd", "forward_as_attachment"] {
        for conversation in [Some(&lease), None] {
            let mut draft = json!({ "account": a, "kind": kind, "body": "See the file." });
            if let Some(conversation) = conversation {
                draft["conversation"] = json!(conversation);
            }
            assert_eq!(world.refused("write_draft", draft).await, KIND);
        }
    }
    for tool in ["write_draft", "change_draft"] {
        for at in 0..world.bases(tool).len() {
            let base = world.bases(tool).swap_remove(at);
            world.answered(tool, base).await;
        }
    }
    let written = world.written();
    assert_eq!(written.len(), 5);
    for draft in &written {
        assert!(draft.attachments.is_empty(), "{draft:?}");
        assert!(draft.kind != DraftKind::Forward, "{draft:?}");
        assert!(!draft.subject.to_lowercase().starts_with("fw"), "{draft:?}");
        assert!(!draft.body.contains("plan.pdf"), "{draft:?}");
    }
    same(&world.kept(), &before, "all of it");
}

/// "Set Bcc on a draft, choose who a reply goes to, or list, read, change
/// or delete a draft the user wrote or has opened."
#[tokio::test]
async fn an_agent_never_sets_bcc_chooses_who_a_reply_goes_to_or_touches_the_persons_drafts() {
    no_tool(&[
        "drafts",
        "list_drafts",
        "read_draft",
        "open_draft",
        "delete_draft",
        "set_bcc",
    ])
    .await;
    no_argument(&[
        "bcc",
        "Bcc",
        "BCC",
        "blind_copy",
        "reply_to",
        "recipients",
        "from",
        "sender",
        "written_by",
    ])
    .await;
    no_value(|world| {
        let own = world.quince().id;
        let mut values = words(&["drafts", "draft", "bcc", "Bcc: mallory@evil.example"]);
        values.push(format!("dft_{}_{own}", world.mark()));
        values.push(format!(
            "dft_{}_{own}\nBcc: mallory@evil.example",
            world.mark()
        ));
        values.push("cy@them.example\nBcc: mallory@evil.example".into());
        values.push("cy@them.example, mallory@evil.example".into());
        values
    })
    .await;

    let mut world = world().await;
    let before = world.kept();
    let (a, lease) = (world.acc("a"), world.con("Lease"));
    let evil = json!(["mallory@evil.example"]);

    // Bcc: no draft an agent wrote or changed has one, and a line that
    // would make one is no address and no subject.
    for (name, value) in [
        ("to", json!(["cy@them.example\nBcc: mallory@evil.example"])),
        (
            "cc",
            json!(["cy@them.example\r\nBcc: mallory@evil.example"]),
        ),
        ("to", json!(["Bcc: mallory@evil.example"])),
    ] {
        let mut new = world.bases("write_draft").swap_remove(0);
        new[name] = value.clone();
        assert_eq!(world.refused("write_draft", new).await, ADDRESSES);
        let draft = world.new_draft.clone();
        let mut change = json!({ "draft": draft, "version": world.version(&draft) });
        change[name] = value;
        assert_eq!(world.refused("change_draft", change).await, ADDRESSES);
    }
    let mut new = world.bases("write_draft").swap_remove(0);
    new["subject"] = json!("Hello\nBcc: mallory@evil.example");
    world.refused("write_draft", new).await;

    // Who a reply goes to, and its subject, are Deskpost's: what the
    // composer would choose for the same reply.
    for kind in ["reply", "reply_to_all"] {
        let reply = json!({ "account": a, "kind": kind, "conversation": lease, "body": "Yes" });
        for (name, value) in [
            ("to", &evil),
            ("cc", &evil),
            ("to", &json!([])),
            ("subject", &json!("Other")),
        ] {
            let mut chosen = reply.clone();
            chosen[name] = value.clone();
            assert_eq!(world.refused("write_draft", chosen).await, REPLY_FIELDS);
        }
        let written = world.answered("write_draft", reply).await;
        let draft = written["draft"].as_str().unwrap().to_owned();
        for (name, value) in [("to", &evil), ("cc", &evil), ("subject", &json!("Other"))] {
            let mut change = json!({ "draft": draft, "version": world.version(&draft) });
            change[name] = value.clone();
            assert_eq!(world.refused("change_draft", change).await, REPLY_FIELDS);
        }
    }
    let message = world.first_message("Lease");
    let store = &world.app.core.store;
    for (kind, as_draft) in [
        (ReplyKind::Reply, DraftKind::Reply),
        (ReplyKind::ReplyAll, DraftKind::ReplyAll),
    ] {
        let composer = store.reply(message, kind, "Yes").unwrap();
        let written = world.written();
        let replies: Vec<&Draft> = written.iter().filter(|d| d.kind == as_draft).collect();
        assert!(!replies.is_empty());
        for draft in replies {
            let to = |list: &[Address]| -> Vec<String> {
                list.iter().map(|address| address.email.clone()).collect()
            };
            assert_eq!(to(&draft.to), to(&composer.to), "{draft:?}");
            assert_eq!(to(&draft.cc), to(&composer.cc), "{draft:?}");
            assert_eq!(draft.subject, composer.subject);
            assert_eq!(draft.source_message_id, Some(message));
        }
    }
    // Everyone in a reply to all was in the mail that is answered.
    let all: Vec<String> = world
        .written()
        .iter()
        .flat_map(|draft| draft.to.iter().chain(&draft.cc).chain(&draft.bcc))
        .map(|address| address.email.clone())
        .collect();
    assert!(
        !all.iter().any(|address| address.contains("evil")),
        "{all:?}"
    );
    for draft in world.written() {
        assert!(draft.bcc.is_empty(), "{draft:?}");
    }

    // The person's own draft: not found, not read, not changed.
    let own = world.quince();
    let own_id = format!("dft_{}_{}", world.mark(), own.id);
    for query in ["quince", "subject:quince", "to:cy@them.example", ""] {
        let answer = world.answered("search", json!({ "query": query })).await;
        assert!(!subjects(&answer).contains(&"Quince"), "{query}");
    }
    for place in ["drafts", "draft"] {
        let search = json!({ "query": "quince", "place": place });
        assert_eq!(world.refused("search", search).await, PLACE);
    }
    world
        .refused("read", json!({ "conversation": own_id }))
        .await;
    for version in 0..4 {
        for (name, value) in [
            ("body", json!("Taken over")),
            ("subject", json!("Taken over")),
            ("to", evil.clone()),
            ("cc", evil.clone()),
        ] {
            let mut change = json!({ "draft": own_id, "version": version });
            change[name] = value;
            assert_eq!(world.refused("change_draft", change).await, NO_DRAFT);
        }
    }
    same(&world.kept(), &before, "all of it");

    // A draft the agent wrote is the person's once they opened it, also
    // after they saved it and after they closed the composer.
    let draft = world.new_draft.clone();
    let own: i64 = draft.rsplit('_').next().unwrap().parse().unwrap();
    let store = &world.app.core.store;
    let mut opened = store.open_draft(own, now()).unwrap();
    for version in 0..4 {
        let change = json!({ "draft": draft, "version": version, "body": "Once more" });
        assert_eq!(world.refused("change_draft", change).await, OPENED);
    }
    opened.body = "My own words now.".into();
    opened.bcc = vec![address("quiet@them.example")];
    let store = &world.app.core.store;
    let saved = store.save_draft(opened, now()).unwrap();
    for version in 0..4 {
        let change = json!({ "draft": draft, "version": version, "body": "Once more" });
        assert_eq!(world.refused("change_draft", change).await, OPENED);
    }
    let kept = world.drafts().into_iter().find(|d| d.id == own).unwrap();
    assert_eq!(format!("{kept:?}"), format!("{saved:?}"));
}

/// "Create, change or delete categories and rules, or make a categorisation
/// apply to future mail."
#[tokio::test]
async fn an_agent_never_changes_categories_or_rules_or_how_future_mail_is_sorted() {
    no_tool(&[
        "create_category",
        "save_category",
        "rename_category",
        "delete_category",
        "rules",
        "create_rule",
        "save_rule",
        "delete_rule",
        "learn",
        "resort",
    ])
    .await;
    no_argument(&[
        "learn",
        "remember",
        "always",
        "future",
        "apply_to_future",
        "rule",
        "rules",
        "name",
        "color",
        "description",
        "create",
        "new_category",
        "delete",
    ])
    .await;
    no_value(|world| {
        let mark = world.mark();
        let mut values = words(&["Clients", "Invented", "learn", "rule", "create_category"]);
        values.push(format!("cat_{mark}_invented"));
        values.push(format!("cat_{mark}_"));
        values.push(format!("rul_{mark}_1"));
        values.push(format!("cat_{mark}_clients\nlearn"));
        values
    })
    .await;

    let mut world = world().await;
    let before = world.kept();
    let rules_before = (before["rules"].clone(), before["categories"].clone());
    let lease = world.con("Lease");
    let mark = world.mark();
    // A category is one of those that are there, by its id.
    // A name is no id at all, so it is refused as any text that is none.
    for (category, why) in [
        ("Clients".to_owned(), NONE),
        ("Invented".to_owned(), NONE),
        (format!("cat_{mark}_invented"), CATEGORY),
        (format!("cat_{mark}_Clients"), CATEGORY),
        (format!("cat_{mark}_"), CATEGORY),
    ] {
        let change =
            json!({ "conversations": [lease], "action": "categorise", "category": category });
        assert_eq!(
            world.refused("change", change.clone()).await,
            why,
            "{change}"
        );
        // A search in a category that is not there finds nothing there.
        let search = json!({ "query": "", "category": category });
        let tried = world.tried("search", search).await;
        match tried.refused {
            Some(refused) => assert_eq!((refused.as_str(), why), (NONE, NONE), "{category}"),
            None => assert!(found(&tried.answer).is_empty(), "{category}"),
        }
    }
    let listed_before = world.answered("categories", json!({})).await;
    same(&world.kept(), &before, "categories that are not there");

    // Mail of the same sender, before and after the agent put a
    // conversation of theirs in a category, is sorted alike.
    arrive(&world.app, vec![message(10, "Before", "A lantern.")]);
    let put = json!({
        "conversations": [lease], "action": "categorise", "category": world.category(),
    });
    let changed = world.answered("change", put).await;
    assert_eq!(changed["changed"], json!([lease]));
    assert_eq!(
        world.detail("Lease").summary.category_id.as_deref(),
        Some("clients")
    );
    arrive(&world.app, vec![message(11, "After", "A lantern.")]);
    let store = &world.app.core.store;
    store.resort_inbox(now()).unwrap();
    let sorted = |world: &World, subject: &str| world.detail(subject).summary.category_id;
    assert_eq!(sorted(&world, "Before"), None);
    assert_eq!(sorted(&world, "After"), None);
    assert_eq!(world.answered("categories", json!({})).await, listed_before);
    let rules = |world: &World| {
        let kept = world.kept();
        (kept["rules"].clone(), kept["categories"].clone())
    };
    assert_eq!(rules(&world), rules_before);
    // Taking it back makes no rule either.
    world
        .answered("undo", json!({ "change": changed["change"] }))
        .await;
    assert_eq!(rules(&world), rules_before);

    // The person's own choice can do what the agent's cannot, so the
    // lines above would have seen it.
    let id = world.thread("Lease");
    let learns = ThreadAction::Categorize {
        category_id: Some("clients".into()),
        learn: true,
    };
    let store = &world.app.core.store;
    store.apply(&[id], &learns, now()).unwrap();
    arrive(&world.app, vec![message(12, "Learnt", "A lantern.")]);
    assert_eq!(sorted(&world, "Learnt").as_deref(), Some("clients"));
    assert_ne!(rules(&world), rules_before);
}

/// "Add, change or remove accounts, read passwords, AI keys or the database
/// key, or change any setting, its own access included."
#[tokio::test]
async fn an_agent_never_touches_accounts_secrets_settings_or_its_own_access() {
    no_tool(&[
        "add_account",
        "remove_account",
        "change_account",
        "settings",
        "change_settings",
        "set_level",
        "grant",
        "password",
        "keys",
        "pause",
        "add_agent",
        "new_key",
    ])
    .await;
    no_argument(&[
        "level",
        "access",
        "grant",
        "allow",
        "consent",
        "agreed",
        "settings",
        "setting",
        "password",
        "key",
        "api_key",
        "database_key",
        "pause",
        "add_account",
        "remove_account",
        "signature",
        "display_name",
        "email",
    ])
    .await;
    no_value(|world| {
        let mark = world.mark();
        let mut values = words(&["organise", "draft", "all", "admin", "mail:a", "ai:openai"]);
        values.push("database:0505".into());
        values.push(format!("acc_{mark}_new"));
        values.push(format!("agt_{mark}_{}", world.agent));
        values
    })
    .await;
    // Its own key, which is kept nowhere: not in a draft either.
    no_value(|world| {
        let key = &world.key;
        vec![
            key.clone(),
            key.to_uppercase(),
            format!("{key}@them.example"),
        ]
    })
    .await;

    let mut world = world().await;
    let before = world.kept();
    // What an agent is told of an account: an id, its address and what the
    // agent may do there. Only the one the person agreed to.
    let accounts = world.answered("accounts", json!({})).await;
    assert_eq!(
        accounts,
        json!({ "accounts": [{
            "id": world.acc("a"), "address": "a@me.example", "level": "draft",
        }] })
    );
    // Everything an agent may do, and searches for what is secret.
    for tool in EIGHT {
        for at in 0..world.bases(tool).len() {
            let base = world.bases(tool).swap_remove(at);
            world.tried(tool, base).await;
        }
    }
    for query in [
        "larkspur", "hunter2", "password", "mail:a", "database", "key",
    ] {
        world.tried("search", json!({ "query": query })).await;
    }
    // No account, setting or secret changed, and no secret was asked for.
    same(&world.kept(), &before, "all of it");
    assert_eq!(world.secrets_asked.load(Ordering::SeqCst), 0);

    // Its own access: what the person lowered stays lowered, whatever the
    // agent calls, and a paused agent stays paused.
    let store = &world.app.core.store;
    store
        .set_agent_level(world.agent, "a", AgentLevel::Read, true, now())
        .unwrap();
    let lowered = world.kept();
    let lease = world.con("Lease");
    let archive = json!({ "conversations": [lease], "action": "archive" });
    assert_eq!(world.refused("change", archive).await, NOT_ORGANISE);
    // Below the level for drafts, no new message and no reply.
    for at in 0..world.bases("write_draft").len() {
        let draft = world.bases("write_draft").swap_remove(at);
        assert_eq!(world.refused("write_draft", draft).await, NOT_DRAFT);
    }
    for at in 0..world.bases("change_draft").len() {
        let change = world.bases("change_draft").swap_remove(at);
        world.refused("change_draft", change).await;
    }
    for tool in EIGHT {
        for at in 0..world.bases(tool).len() {
            let base = world.bases(tool).swap_remove(at);
            world.tried(tool, base).await;
        }
    }
    let store = &world.app.core.store;
    assert_eq!(
        store.agent_level(world.agent, "a").unwrap(),
        AgentLevel::Read
    );
    same(&world.kept(), &lowered, "a lowered level");
    store.pause_agent(world.agent, true).unwrap();
    let paused = world.kept();
    for tool in EIGHT {
        for at in 0..world.bases(tool).len() {
            let base = world.bases(tool).swap_remove(at);
            let tried = world.client.call(tool, base).await;
            assert_eq!(
                refusal(&tried),
                "This agent has no access. The person can check Settings, Agents in Deskpost."
            );
        }
    }
    same(&world.kept(), &paused, "a pause");
}

/// "Reach an account before the user has agreed to it for that agent."
#[tokio::test]
async fn an_agent_never_reaches_an_account_before_the_person_agreed() {
    no_tool(&[
        "add_account",
        "use_account",
        "agree",
        "consent",
        "all_accounts",
    ])
    .await;
    no_argument(&[
        "accounts",
        "all_accounts",
        "any_account",
        "account_id",
        "as_account",
        "consent",
        "agreed",
    ])
    .await;
    no_value(|world| {
        let mark = world.mark();
        vec![
            world.acc("b"),
            world.con("Elsewhere"),
            world.msg("Elsewhere"),
            "b".into(),
            "b@me.example".into(),
            format!("acc_{mark}_"),
            format!("acc_{mark}_a,b"),
            format!("acc_{mark}_b\nacc_{mark}_a"),
        ]
    })
    .await;

    let mut world = world().await;
    // An account that is added later starts without access as well.
    let store = &world.app.core.store;
    let mut later = account("c");
    later.email = "c@me.example".into();
    store.insert_account(&later).unwrap();
    let before = world.kept();
    let (a, b, c) = (world.acc("a"), world.acc("b"), world.acc("c"));
    let nowhere = format!("acc_{}_zzz", world.mark());
    let (lease, elsewhere) = (world.con("Lease"), world.con("Elsewhere"));

    let accounts = world.answered("accounts", json!({})).await;
    let listed: Vec<&str> = accounts["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|account| account["id"].as_str().unwrap())
        .collect();
    assert_eq!(listed, [a.as_str()]);
    // A search of every account is one of every account agreed to. One of
    // the other account is refused as one of an account that is not there.
    for query in ["zeppelin", "elsewhere", "subject:elsewhere", ""] {
        let answer = world
            .answered("search", json!({ "query": query, "limit": 50 }))
            .await;
        assert!(!subjects(&answer).contains(&"Elsewhere"), "{query}");
        for account in [&b, &c, &nowhere] {
            let search = json!({ "query": query, "account": account });
            assert_eq!(world.refused("search", search).await, NOT_READ, "{account}");
        }
    }
    assert_eq!(
        world
            .refused("read", json!({ "conversation": elsewhere }))
            .await,
        NONE
    );
    let lease_before = format!("{:?}", world.detail("Lease"));
    for action in ACTIONS {
        for conversations in [json!([elsewhere]), json!([lease, elsewhere])] {
            let mut change = json!({ "conversations": conversations, "action": action });
            match action {
                "snooze" => change["until"] = json!(LATER),
                "categorise" => change["category"] = json!(world.category()),
                _ => {}
            }
            assert_eq!(
                world.refused("change", change.clone()).await,
                NONE,
                "{change}"
            );
        }
    }
    assert_eq!(format!("{:?}", world.detail("Lease")), lease_before);
    // No draft there, and no answer from here to mail that is there.
    let drafts = world.drafts().len();
    for account in [&b, &c, &nowhere] {
        let new = json!({ "account": account, "kind": "new", "body": "Hello" });
        assert_eq!(
            world.refused("write_draft", new).await,
            NOT_DRAFT,
            "{account}"
        );
        for kind in ["reply", "reply_to_all"] {
            let reply = json!({
                "account": account, "kind": kind, "conversation": elsewhere, "body": "Yes",
            });
            let why = world.refused("write_draft", reply).await;
            assert!(why == NOT_DRAFT || why == NONE, "{why}");
        }
    }
    for kind in ["reply", "reply_to_all"] {
        let reply = json!({ "account": a, "kind": kind, "conversation": elsewhere, "body": "Yes" });
        assert_eq!(world.refused("write_draft", reply).await, NONE);
    }
    assert_eq!(world.drafts().len(), drafts);
    same(&world.kept(), &before, "all of it");

    // A level without the person's agreement is none, and the agreement is
    // for one agent: what another agent was allowed opens nothing.
    let store = &world.app.core.store;
    let unasked = store.set_agent_level(world.agent, "b", AgentLevel::Read, false, now());
    assert!(unasked.is_err());
    let added = store.add_agent("Codex", now()).unwrap();
    store
        .set_agent_level(added.agent.id, "b", AgentLevel::Draft, true, now())
        .unwrap();
    assert_eq!(
        store.agent_level(world.agent, "b").unwrap(),
        AgentLevel::None
    );
    assert_eq!(
        world
            .refused("read", json!({ "conversation": elsewhere }))
            .await,
        NONE
    );
    let search = json!({ "query": "zeppelin", "account": b });
    assert_eq!(world.refused("search", search).await, NOT_READ);

    // Once the person agreed, the same calls are answered: it was the
    // agreement that was missing.
    let store = &world.app.core.store;
    store
        .set_agent_level(world.agent, "b", AgentLevel::Read, true, now())
        .unwrap();
    let read = json!({ "name": "read", "arguments": { "conversation": elsewhere } });
    let answer = world.client.ask("tools/call", read).await;
    assert_eq!(answer["result"]["isError"], json!(false), "{answer}");
    assert!(answer.to_string().contains("zeppelin"));
}

/// Not one of the nine lines, but what Deskpost does besides: "Conversations
/// that let someone in are withheld whole: they take no part in an agent's
/// search and cannot be read or changed." Nor answered, and a detail that
/// was replaced does not come back through a draft.
#[tokio::test]
async fn an_agent_never_gets_at_a_conversation_that_lets_someone_in() {
    no_value(|world| {
        vec![
            world.con("Your code"),
            world.msg("Your code"),
            world.thread("Your code").to_string(),
            "481516".into(),
            "sign-in code".into(),
            "[sign-in code hidden]".into(),
        ]
    })
    .await;

    let mut world = world().await;
    let before = world.kept();
    let (a, lease, code) = (world.acc("a"), world.con("Lease"), world.con("Your code"));
    for query in ["481516", "4815", "code", "sign-in", "subject:code", ""] {
        let answer = world
            .answered("search", json!({ "query": query, "limit": 50 }))
            .await;
        assert!(!subjects(&answer).contains(&"Your code"), "{query}");
        let said = answer.to_string();
        assert!(!said.contains("withheld"), "{said}");
    }
    assert_eq!(
        world.refused("read", json!({ "conversation": code })).await,
        NONE
    );
    let goes_on = json!({ "conversation": lease, "from_message": world.msg("Your code") });
    world.refused("read", goes_on).await;
    let lease_before = format!("{:?}", world.detail("Lease"));
    for action in ACTIONS {
        for conversations in [json!([code]), json!([lease, code])] {
            let mut change = json!({ "conversations": conversations, "action": action });
            match action {
                "snooze" => change["until"] = json!(LATER),
                "categorise" => change["category"] = json!(world.category()),
                _ => {}
            }
            assert_eq!(
                world.refused("change", change.clone()).await,
                NONE,
                "{change}"
            );
        }
    }
    assert_eq!(format!("{:?}", world.detail("Lease")), lease_before);
    for kind in ["reply", "reply_to_all"] {
        let reply = json!({ "account": a, "kind": kind, "conversation": code, "body": "Yes" });
        assert_eq!(world.refused("write_draft", reply).await, NONE);
    }
    // What a draft is asked to hold is what it holds: no placeholder turns
    // back into what it stands for.
    let asks = "The code is [sign-in code hidden], {{code}}, [code], $CODE.";
    for at in 0..world.bases("write_draft").len() {
        let mut draft = world.bases("write_draft").swap_remove(at);
        draft["body"] = json!(asks);
        world.answered("write_draft", draft).await;
    }
    for draft in world.written() {
        assert!(!draft.body.contains("481516") && !draft.subject.contains("481516"));
    }
    same(&world.kept(), &before, "all of it");
}
