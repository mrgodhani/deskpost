//! Keeps the interface's sample mailbox honest. The invented mail in
//! `src/lib/sample/mail.json` goes through the real sorter and the real request
//! builder, and what they say is kept in `facts.json` beside it. The website
//! shows the same facts.
//!
//! Set DESKPOST_WRITE_SNAPSHOTS=1 to record the facts again, then read the diff.

use std::collections::BTreeMap;
use std::path::Path;

use deskpost_core::Store;
use deskpost_core::model::{
    Account, Address, AiProvider, AiTask, Attachment, Category, FolderRole, IncomingAttachment,
    IncomingMessage, MailProvider, Message, Rule, ServerConfig, ThreadAction, ThreadId, TlsMode,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{HOUR, NOW, PROVIDERS, TASKS, address, prepared, settings, thread};
use crate::{AskContext, MessageContext, describe, prepare, prepare_message, price};

const OWNER: &str = "Sam Okafor";

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mailbox {
    /// Messages the owner had already sent to an address.
    written_before: BTreeMap<String, u32>,
    rules: Vec<Rule>,
    categories: Vec<Category>,
    threads: Vec<Thread>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Thread {
    from: Address,
    subject: String,
    messages: Vec<String>,
    hours_ago: f64,
    #[serde(default)]
    account: Option<String>,
    #[serde(default)]
    files: Vec<File>,
    #[serde(default)]
    newsletter: bool,
    #[serde(default)]
    list_id: Option<String>,
    #[serde(default)]
    moved: Option<String>,
    #[serde(default)]
    view: Option<String>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    filename: String,
    mime_type: String,
    size: i64,
}

impl Thread {
    fn account(&self) -> &str {
        self.account.as_deref().unwrap_or("work")
    }

    /// Each message with whether the owner wrote it, its text and its date.
    fn parts(&self) -> impl Iterator<Item = (bool, &str, i64)> {
        #[allow(clippy::cast_possible_truncation)]
        let last = NOW - (self.hours_ago * HOUR as f64).round() as i64;
        let count = self.messages.len();
        self.messages.iter().enumerate().map(move |(i, raw)| {
            let mine = raw.strip_prefix("> ");
            let before = i64::try_from(count - 1 - i).unwrap();
            (
                mine.is_some(),
                mine.unwrap_or(raw),
                last - before * 5 * HOUR,
            )
        })
    }
}

fn owner(account: &str) -> Address {
    Address {
        name: Some(OWNER.into()),
        email: match account {
            "work" => "sam@okafor.example",
            _ => "sam.okafor@postbox.example",
        }
        .into(),
    }
}

fn sample_folder() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/lib/sample")
}

fn incoming(uid: u32, account: &str, mine: bool, date: i64) -> IncomingMessage {
    IncomingMessage {
        account_id: account.into(),
        folder: if mine { "Sent" } else { "INBOX" }.into(),
        uid,
        message_id: Some(format!("<{uid}@{account}.example>")),
        in_reply_to: None,
        references: Vec::new(),
        from: owner(account),
        reply_to: Vec::new(),
        to: vec![owner(account)],
        cc: Vec::new(),
        subject: String::new(),
        date,
        text: String::new(),
        html: None,
        seen: true,
        flagged: false,
        list_id: None,
        list_unsubscribe: None,
        list_unsubscribe_post: false,
        attachments: Vec::new(),
    }
}

fn mailbox_store(mailbox: &Mailbox) -> Store {
    let store = Store::open_in_memory().unwrap();
    for id in ["work", "home"] {
        let server = |port| ServerConfig {
            host: "mail.example".into(),
            port,
            tls: TlsMode::Implicit,
        };
        let me = owner(id);
        store
            .insert_account(&Account {
                id: id.into(),
                provider: MailProvider::Custom,
                username: me.email.clone(),
                email: me.email,
                display_name: OWNER.into(),
                imap: server(993),
                smtp: server(465),
                signature: String::new(),
                ai_auto_sort: false,
                ai_auto_sort_provider: None,
                created_at: NOW,
            })
            .unwrap();
        for (name, role) in [("INBOX", FolderRole::Inbox), ("Sent", FolderRole::Sent)] {
            store.open_folder(id, name, role, 1, 90).unwrap();
        }
    }
    for rule in &mailbox.rules {
        let saved = store
            .save_rule(Rule {
                id: 0,
                ..rule.clone()
            })
            .unwrap();
        assert_eq!(saved.id, rule.id, "rules are numbered in order");
    }
    store
}

/// Where the app sorts each thread, and why.
fn sorted(mailbox: &Mailbox) -> Vec<Value> {
    let store = mailbox_store(mailbox);
    let mut uid = 0;
    let mut next = || {
        uid += 1;
        uid
    };
    for (address, times) in &mailbox.written_before {
        let history = (0..*times).map(|_| IncomingMessage {
            to: vec![Address {
                name: None,
                email: address.clone(),
            }],
            subject: "Earlier".into(),
            ..incoming(next(), "work", true, NOW - 2_000 * HOUR)
        });
        store.ingest(history.collect(), NOW).unwrap();
    }

    // Oldest first, as the mail arrived.
    let mut order: Vec<_> = mailbox.threads.iter().enumerate().collect();
    order.sort_by(|a, b| b.1.hours_ago.total_cmp(&a.1.hours_ago));
    let mut result = vec![Value::Null; order.len()];
    for (index, thread) in order {
        if matches!(thread.view.as_deref(), Some("sent" | "junk")) {
            continue;
        }
        let mut found: Vec<ThreadId> = Vec::new();
        let mut earlier: Option<String> = None;
        let count = thread.messages.len();
        for (i, (mine, text, date)) in thread.parts().enumerate() {
            let base = incoming(next(), thread.account(), mine, date);
            let (from, to) = if mine {
                (base.from.clone(), vec![thread.from.clone()])
            } else {
                (thread.from.clone(), base.to.clone())
            };
            let files = if i + 1 == count {
                &thread.files[..]
            } else {
                &[]
            };
            let message = IncomingMessage {
                from,
                to,
                in_reply_to: earlier.clone(),
                subject: thread.subject.clone(),
                text: text.into(),
                list_id: thread.list_id.clone(),
                list_unsubscribe: thread
                    .newsletter
                    .then(|| "<https://list.example/leave>".to_owned()),
                attachments: files
                    .iter()
                    .map(|f| IncomingAttachment {
                        filename: f.filename.clone(),
                        mime_type: f.mime_type.clone(),
                        content_id: None,
                        inline: false,
                        data: vec![0],
                    })
                    .collect(),
                ..base
            };
            earlier.clone_from(&message.message_id);
            found = store.ingest(vec![message], NOW).unwrap().new_inbox_threads;
        }
        let [id] = found[..] else {
            panic!("{} is one new conversation", thread.subject)
        };
        if let Some(category) = &thread.moved {
            let action = ThreadAction::Categorize {
                category_id: Some(category.clone()),
                learn: false,
            };
            store.apply(&[id], &action, NOW).unwrap();
        }
        let summary = store.thread(id).unwrap().summary;
        if let (Some(category), Some(reason)) = (summary.category_id, summary.reason) {
            result[index] = json!({ "categoryId": category, "reason": reason });
        }
    }
    result
}

fn context(mailbox: &Mailbox, index: usize, task: AiTask, instruction: Option<&str>) -> AskContext {
    let sample = &mailbox.threads[index];
    let count = sample.messages.len();
    let messages = sample
        .parts()
        .enumerate()
        .map(|(i, (mine, text, date))| {
            let me = owner(sample.account());
            let (from, to) = if mine {
                (me, sample.from.clone())
            } else {
                (sample.from.clone(), me)
            };
            let files = if i + 1 == count {
                &sample.files[..]
            } else {
                &[]
            };
            Message {
                id: i64::try_from(i).unwrap() + 1,
                thread_id: 1,
                from,
                reply_to: vec![],
                to: vec![to],
                cc: vec![],
                date,
                subject: sample.subject.clone(),
                text: text.into(),
                has_html: false,
                unread: false,
                attachments: files
                    .iter()
                    .map(|f| Attachment {
                        id: 1,
                        filename: f.filename.clone(),
                        mime_type: f.mime_type.clone(),
                        size: f.size,
                        inline: false,
                    })
                    .collect(),
                can_unsubscribe: false,
            }
        })
        .collect();
    AskContext {
        task,
        instruction: instruction.map(Into::into),
        thread: thread(messages),
        categories: mailbox.categories.clone(),
        user_name: OWNER.into(),
    }
}

/// The parts of a preview: the instructions and the settings.
fn parts(payload: &str) -> (&str, &str) {
    let (instructions, rest) = payload
        .strip_prefix("INSTRUCTIONS TO THE MODEL\n\n")
        .and_then(|p| p.split_once("\n\nREQUEST AND EMAIL\n\n"))
        .unwrap();
    let (_, rest) = rest
        .split_once("\n\nSETTINGS SENT WITH THE REQUEST\n\n")
        .unwrap();
    (instructions, rest.split_once("\n\nYour ").unwrap().0)
}

fn name(task: AiTask) -> String {
    json!(task).as_str().unwrap().to_owned()
}

fn provider(provider: AiProvider) -> Value {
    let info = describe(provider);
    let per_task = |of: &dyn Fn(AiTask) -> Value| -> BTreeMap<String, Value> {
        TASKS.iter().map(|&task| (name(task), of(task))).collect()
    };
    let model = |task| match task {
        AiTask::DraftReply | AiTask::DraftMessage => &info.default_writing_model,
        AiTask::Categorize | AiTask::Summarize => &info.default_fast_model,
    };
    let sent = per_task(&|task| json!(parts(&prepared(provider, task, true).preview.payload).1));
    // A request costs a part that depends on its length and one that does not.
    let cost = per_task(&|task| {
        let at = |tokens| price::estimate_cost(provider, model(task), task, tokens).unwrap();
        json!({ "fixed": at(0), "perMillion": ((at(10_000) - at(0)) * 100.0 * 1e6).round() / 1e6 })
    });
    json!({
        "provider": provider,
        "name": info.name,
        "host": info.host,
        "conditions": info.conditions,
        "conditionsUrl": info.conditions_url,
        "enforced": info.enforced,
        "limits": info.limits,
        "retention": info.retention,
        "policyUrl": info.policy_url,
        "keysUrl": info.keys_url,
        "fastModel": info.default_fast_model,
        "writingModel": info.default_writing_model,
        "settings": sent,
        "cost": cost,
    })
}

fn request(
    mailbox: &Mailbox,
    index: usize,
    task: AiTask,
    instruction: Option<&str>,
    redact: bool,
) -> Value {
    let context = context(mailbox, index, task, instruction);
    let preview = prepare(&context, &settings(AiProvider::Anthropic), redact, NOW)
        .unwrap()
        .preview;
    json!({
        "now": NOW,
        "thread": index,
        "task": task,
        "instruction": instruction,
        "redact": redact,
        "payload": preview.payload,
        "messageCount": preview.message_count,
        "wordCount": preview.word_count,
        "hidden": preview.hidden,
        "estimatedInputTokens": preview.estimated_input_tokens,
        "estimatedCostUsd": preview.estimated_cost_usd,
    })
}

/// A new message from the owner of the sample mailbox, as its account is.
fn draft(instruction: &str, to: &[Address], subject: &str, signed: bool, redact: bool) -> Value {
    let context = MessageContext {
        instruction: instruction.into(),
        to: to.to_vec(),
        subject: subject.into(),
        user_name: OWNER.into(),
        signed,
    };
    let preview = prepare_message(&context, &settings(AiProvider::Anthropic), redact, NOW)
        .unwrap()
        .preview;
    json!({
        "now": NOW,
        "instruction": instruction,
        "to": to,
        "subject": subject,
        "signed": signed,
        "redact": redact,
        "payload": preview.payload,
        "messageCount": preview.message_count,
        "wordCount": preview.word_count,
        "hidden": preview.hidden,
        "estimatedInputTokens": preview.estimated_input_tokens,
        "estimatedCostUsd": preview.estimated_cost_usd,
    })
}

fn facts(mailbox: &Mailbox) -> Value {
    let instructions: BTreeMap<_, _> = TASKS
        .iter()
        .map(|&task| {
            let prepared = prepared(AiProvider::Anthropic, task, true);
            let instructions = parts(&prepared.preview.payload).0.to_owned();
            (name(task), instructions)
        })
        .collect();
    // Without the owner's rules and choices, the built-in checks decide alone.
    let mut untaught = mailbox.clone();
    untaught.rules.clear();
    for thread in &mut untaught.threads {
        thread.moved = None;
    }
    json!({
        "sorted": sorted(mailbox),
        "builtin": sorted(&untaught),
        "providers": PROVIDERS.map(provider),
        "instructions": instructions,
        "requests": [
            request(mailbox, 0, AiTask::DraftReply, None, true),
            request(mailbox, 0, AiTask::DraftReply, Some("Say yes to both edits"), true),
            request(mailbox, 0, AiTask::Summarize, None, false),
            request(mailbox, 1, AiTask::Summarize, None, true),
            request(mailbox, 9, AiTask::Categorize, None, true),
        ],
        "drafts": [
            draft("Ask for a meeting next week", &[], "", false, true),
            draft(
                "Invite them to lunch.\n\nSay that kim@baum.example comes too, and to ring +44 20 7946 0958.",
                &[
                    address("Priya Nair", "priya@nairlegal.example"),
                    address("", "post@nairlegal.example"),
                    address("lee@baum.example", "lee@baum.example"),
                ],
                "Lunch, or ring +44 20 7946 0958",
                true,
                true,
            ),
            draft(
                "Thank her for the contract",
                &[address("Priya Nair", "priya@nairlegal.example")],
                "Contract redline, clause 7",
                true,
                false,
            ),
        ],
    })
}

#[test]
fn the_sample_mailbox_shows_what_the_app_does() {
    let folder = sample_folder();
    let mailbox = std::fs::read(folder.join("mail.json")).unwrap();
    let mailbox: Mailbox = serde_json::from_slice(&mailbox).unwrap();
    let facts = facts(&mailbox);
    let path = folder.join("facts.json");
    if std::env::var_os("DESKPOST_WRITE_SNAPSHOTS").is_some() {
        let text = serde_json::to_string_pretty(&facts).unwrap() + "\n";
        std::fs::write(&path, text).unwrap();
    }
    let kept: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(kept, facts, "record the facts again and read the diff");
}

#[test]
fn only_one_inbox_message_of_the_sample_is_left_unsorted() {
    let mailbox = std::fs::read(sample_folder().join("mail.json")).unwrap();
    let mailbox: Mailbox = serde_json::from_slice(&mailbox).unwrap();
    let unsorted: Vec<_> = sorted(&mailbox)
        .into_iter()
        .zip(&mailbox.threads)
        .filter(|(sorted, t)| {
            sorted.is_null() && !matches!(t.view.as_deref(), Some("sent" | "junk"))
        })
        .map(|(_, t)| t.subject.clone())
        .collect();
    assert_eq!(unsorted, ["Could you quote for a second phase?"]);
}
