//! Ingests 20,000 synthetic messages into a file and times what the interface
//! waits for. The limits of a release build are the budgets in `CONSTRAINTS.md`:
//! change them there too. See the numbers with `pnpm check:speed`.

mod common;

use std::time::{Duration, Instant};

use common::*;
use deskpost_core::model::*;
use deskpost_core::{LookedAt, Store};

const MESSAGES: u32 = 20_000;
const WORDS: [&str; 24] = [
    "contract",
    "meeting",
    "garden",
    "invoice",
    "quarterly",
    "report",
    "lunch",
    "review",
    "draft",
    "schedule",
    "window",
    "paper",
    "coffee",
    "train",
    "budget",
    "design",
    "launch",
    "survey",
    "holiday",
    "ticket",
    "bridge",
    "island",
    "piano",
    "letter",
];

fn word(seed: u32) -> &'static str {
    WORDS[(seed.wrapping_mul(2_654_435_761) >> 16) as usize % WORDS.len()]
}

fn synthetic(uid: u32) -> IncomingMessage {
    let mut message = mail(
        uid,
        &format!("person{}@company{}.example", uid % 900, uid % 120),
        "",
    );
    message.subject = format!("{} {} {uid}", word(uid), word(uid + 1));
    message.text = (0..120)
        .map(|n| word(uid.wrapping_mul(31) + n))
        .collect::<Vec<_>>()
        .join(" ");
    message.html = Some(format!("<p>{}</p>", message.text));
    message.seen = !uid.is_multiple_of(5);
    message.date = NOW - (Millis::from(MESSAGES) - Millis::from(uid)) * MINUTE;
    if uid.is_multiple_of(4) {
        message.references = vec![format!("<m{}@mail.example>", uid - 1)];
    }
    if uid.is_multiple_of(3) {
        message.list_id = Some("<weekly.press.example>".into());
    }
    if uid == 12_345 {
        message.text.push_str(" xylophone");
    }
    message
}

/// The slowest of several runs, so that a lucky one does not hide a problem.
fn slowest(mut work: impl FnMut()) -> Duration {
    let (time, run) = (1..=10)
        .map(|run| {
            let started = Instant::now();
            work();
            (started.elapsed(), run)
        })
        .max()
        .unwrap_or_default();
    // The first alone being slow points at what came before it.
    print!("(run {run} of 10) ");
    time
}

/// Fails when something took longer than its budget. SQLite is not optimised in a
/// debug build, so the limit there only catches work that grew out of hand.
fn within(name: &str, time: Duration, release_ms: u64, debug_ms: u64) {
    let budget = if cfg!(debug_assertions) {
        debug_ms
    } else {
        release_ms
    };
    println!("{name}: {time:.1?} of {budget} ms");
    assert!(time < Duration::from_millis(budget), "{name} took {time:?}");
}

fn timed(work: impl FnOnce()) -> Duration {
    let started = Instant::now();
    work();
    started.elapsed()
}

#[test]
fn twenty_thousand_messages_stay_fast() {
    let folder = tempfile::tempdir().expect("temp folder");
    let path = folder.path().join("mail.db");
    let store = Store::create(&path, &file_key(1)).expect("creates");
    add_account(&store, "a", ME, MailProvider::Custom);

    let started = Instant::now();
    let mut inserted = 0;
    let messages: Vec<_> = (1..=MESSAGES).map(synthetic).collect();
    for batch in messages.chunks(200) {
        inserted += store.ingest(batch.to_vec(), NOW).expect("ingests").inserted;
    }
    let ingest = started.elapsed();
    assert_eq!(inserted, MESSAGES);

    let first = store.threads(&query(View::Inbox), NOW).expect("lists");
    assert_eq!(first.items.len(), 50);
    let deep = ThreadQuery {
        cursor: Some(format!("{}:0", NOW - 15_000 * MINUTE)),
        ..query(View::Inbox)
    };
    let rare = ThreadQuery {
        search: Some("xylophone".into()),
        ..query(View::Inbox)
    };
    let common = ThreadQuery {
        search: Some("quarterly rep".into()),
        ..query(View::Inbox)
    };
    let sender = ThreadQuery {
        search: Some("from:person12@".into()),
        ..query(View::Inbox)
    };
    let newsletters = ThreadQuery {
        category_id: Some("newsletters".into()),
        ..query(View::Inbox)
    };
    assert_eq!(ids(&store, &rare).len(), 1);
    assert_eq!(ids(&store, &common).len(), 50);

    println!("ingest {MESSAGES} messages: {ingest:.1?}");
    let letter = ThreadQuery {
        search: Some("r".into()),
        ..query(View::Inbox)
    };
    for (name, query) in [
        ("inbox, first page", query(View::Inbox)),
        ("inbox, 15,000 threads down", deep),
        ("one category", newsletters),
        ("search, one match", rare),
        ("search, common words", common),
        ("search, one letter", letter),
        ("search, sender", sender),
    ] {
        let time = slowest(|| drop(store.threads(&query, NOW).expect("lists")));
        within(name, time, 50, 1_500);
    }
    // Asked after every action, for as many as are selected.
    let selected = ids(
        &store,
        &ThreadQuery {
            limit: 200,
            ..query(View::Inbox)
        },
    );
    for (name, search) in [
        ("still in the inbox", None),
        ("still found, common words", Some("quarterly rep".into())),
    ] {
        let list = ThreadQuery {
            search,
            ..query(View::Inbox)
        }
        .list();
        let time = slowest(|| drop(store.listed(&list, &selected, NOW).expect("looks up")));
        within(name, time, 50, 1_500);
    }
    let time = slowest(|| drop(store.counts(None, NOW).expect("counts")));
    within("counts", time, 50, 1_500);

    // Not timed: the disk may still be busy with the 20,000 messages, and the next
    // write would wait for it.
    store.resort_inbox(NOW).expect("sorts");

    // An agent's search writes down what it found before the answer leaves, and
    // the window waits for both.
    let agent = store.add_agent("Claude Code", NOW).expect("adds").agent.id;
    store
        .set_agent_level(agent, "a", AgentLevel::Read, true, NOW)
        .expect("allows");
    let mut page = ThreadQuery {
        limit: 200,
        ..query(View::Inbox)
    };
    let mark = store.mailbox_mark().expect("has a mark");
    let agent_search = |name: &str, words: &str, expected: usize| {
        let search = AgentSearch {
            query: words.into(),
            limit: Some(50),
            ..AgentSearch::default()
        };
        let time = slowest(|| {
            let found = store
                .agent_search(agent, &mark, &search, NOW)
                .expect("searches");
            let AgentSearched::Found(page) = found else {
                panic!("{name} is refused");
            };
            assert_eq!(page.items.len(), expected, "{name}");
        });
        within(name, time, 50, 1_500);
    };
    // No conversation was looked at yet, so none may be shown: every one is
    // passed over, down to the oldest.
    agent_search(
        "agent search, common words, nothing to show",
        "quarterly report",
        0,
    );

    let mut conversations = Vec::new();
    loop {
        let found = store.threads(&page, NOW).expect("lists");
        conversations.extend(found.items.iter().map(|thread| thread.id));
        page.cursor = found.next_cursor;
        if page.cursor.is_none() {
            break;
        }
    }
    // One in three lets someone in, so a page has to pass them over.
    let looked_at: Vec<_> = conversations
        .iter()
        .enumerate()
        .map(|(n, id)| {
            let read = store.thread(*id).expect("reads");
            LookedAt::new(&read, n % 3 == 0, |_| false)
        })
        .collect();
    store.note_letting_in(&looked_at).expect("notes");
    agent_search("agent search, one match", "xylophone", 1);
    agent_search("agent search, common words", "quarterly report", 50);
    agent_search("agent search, no words", "", 50);

    // Sync stores 50 at a time, and the window waits while it does.
    let mut next = MESSAGES;
    let time = slowest(|| {
        let batch = (next + 1..=next + 50).map(synthetic).collect();
        store.ingest(batch, NOW).expect("ingests");
        next += 50;
    });
    within("store 50 more", time, 100, 1_000);

    // Compared at every check of a folder, mostly without a difference.
    let flags: Vec<_> = (1..=next)
        .map(|uid| FlagState {
            uid,
            seen: !uid.is_multiple_of(5),
            flagged: false,
        })
        .collect();
    let time = slowest(|| store.apply_flags("a", "INBOX", &flags).expect("compares"));
    within("compare flags", time, 30, 1_000);

    for n in 0..500 {
        let rule = Rule {
            id: 0,
            field: RuleField::Sender,
            op: RuleOp::Is,
            value: format!("nobody{n}@y.example"),
            category_id: "money".into(),
            enabled: true,
            position: 0,
        };
        store.save_rule(rule).expect("saves");
    }
    let time = timed(|| {
        store.resort_inbox(NOW).expect("sorts");
    });
    within("sort the inbox with 500 rules", time, 3_000, 60_000);

    drop(store);
    let time = slowest(|| drop(Store::open(&path, &file_key(1)).expect("opens")));
    println!("open: {time:?}");

    // Taking messages out of the index one at a time took up to minutes.
    let store = Store::open(&path, &file_key(1)).expect("opens");
    let mut page = ThreadQuery {
        limit: 200,
        ..query(View::Inbox)
    };
    let mut going = Vec::new();
    while going.len() < 600 {
        let found = store.threads(&page, NOW).expect("lists");
        going.extend(found.items.iter().map(|thread| thread.id));
        page.cursor = found.next_cursor;
    }
    store
        .apply(&going, &ThreadAction::Delete, NOW)
        .expect("moves");
    let time = timed(|| {
        let action = ThreadAction::DeleteForever;
        store.apply(&going, &action, NOW).expect("deletes");
    });
    within("delete 600 conversations for good", time, 2_500, 30_000);

    // Mail the server no longer has goes after a week.
    let left: Vec<_> = (3_001..=next).collect();
    store.retain_uids("a", "INBOX", &left, 1).expect("notes");
    store.ingest(Vec::new(), NOW).expect("waits");
    let week = 8 * 24 * 60 * MINUTE;
    let time = timed(|| drop(store.ingest(Vec::new(), NOW + week).expect("forgets")));
    within("forget 3,000 messages", time, 2_500, 30_000);

    add_account(&store, "b", "b@studio.example", MailProvider::Custom);
    let other = |uid| IncomingMessage {
        account_id: "b".into(),
        ..synthetic(uid)
    };
    store
        .ingest((1..=1_000).map(other).collect(), NOW)
        .expect("ingests");
    let time = timed(|| store.remove_account("a").expect("removes"));
    within("remove an account", time, 4_000, 30_000);
}
