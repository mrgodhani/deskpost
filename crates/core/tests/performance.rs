//! Ingests 20,000 synthetic messages into a file and times what the interface
//! waits for. See the numbers with
//! `cargo test --release -p sortwren-core --test performance -- --nocapture`.

mod common;

use std::time::{Duration, Instant};

use common::*;
use sortwren_core::Store;
use sortwren_core::model::*;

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
    (0..10)
        .map(|_| {
            let started = Instant::now();
            work();
            started.elapsed()
        })
        .max()
        .unwrap_or_default()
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

    println!("ingest {MESSAGES} messages: {ingest:?}");
    // Debug builds run SQLite unoptimised, so the limit there only catches a
    // scan or a sort of the whole mailbox.
    let limit = Duration::from_millis(if cfg!(debug_assertions) { 1_500 } else { 150 });
    for (name, query) in [
        ("inbox, first page", query(View::Inbox)),
        ("inbox, 15,000 threads down", deep),
        ("one category", newsletters),
        ("search, one match", rare),
        ("search, common words", common),
        ("search, sender", sender),
    ] {
        let time = slowest(|| drop(store.threads(&query, NOW).expect("lists")));
        println!("{name}: {time:?}");
        assert!(time < limit, "{name} took {time:?}");
    }
    let time = slowest(|| drop(store.counts(None, NOW).expect("counts")));
    println!("counts: {time:?}");
    assert!(time < limit, "counts took {time:?}");
    let started = Instant::now();
    store.resort_inbox(NOW).expect("sorts");
    println!("sort the whole inbox again: {:?}", started.elapsed());

    // Sync stores 50 at a time, and the window waits while it does.
    let mut next = MESSAGES;
    let time = slowest(|| {
        let batch = (next + 1..=next + 50).map(synthetic).collect();
        store.ingest(batch, NOW).expect("ingests");
        next += 50;
    });
    println!("store 50 more: {time:?}");
    let limit = Duration::from_millis(if cfg!(debug_assertions) { 1_000 } else { 100 });
    assert!(time < limit, "storing 50 took {time:?}");

    drop(store);
    let time = slowest(|| drop(Store::open(&path, &file_key(1)).expect("opens")));
    println!("open: {time:?}");

    // The window waits for this too. Unindexing one message at a time took minutes.
    let store = Store::open(&path, &file_key(1)).expect("opens");
    add_account(&store, "b", "b@studio.example", MailProvider::Custom);
    let other = |uid| IncomingMessage {
        account_id: "b".into(),
        ..synthetic(uid)
    };
    store
        .ingest((1..=1_000).map(other).collect(), NOW)
        .expect("ingests");
    let started = Instant::now();
    store.remove_account("a").expect("removes");
    let time = started.elapsed();
    println!("remove an account with {next} messages: {time:?}");
    let limit = Duration::from_secs(if cfg!(debug_assertions) { 30 } else { 5 });
    assert!(time < limit, "removing an account took {time:?}");
}
