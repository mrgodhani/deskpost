//! What an agent's read gets of a conversation, and what it writes down.

use super::*;
use crate::LookedAt;
use crate::store::agents::limits::READS;

fn from(account: &str, uid: u32, subject: &str) -> IncomingMessage {
    IncomingMessage {
        account_id: account.into(),
        message_id: Some(format!("<{account}{uid}@mail.example>")),
        ..mail(uid, "anna@press.example", subject)
    }
}

fn marked(store: &Store, id: ThreadId, lets_in: bool) {
    let read = store.thread(id).expect("has the conversation");
    store
        .note_letting_in(&[LookedAt::new(&read, lets_in, |_| false)])
        .expect("notes whether it lets someone in");
}

/// Stores a message and notes that its conversation does not let anyone in.
fn plain(store: &Store, message: IncomingMessage) -> ThreadId {
    let id = ingest_one(store, message);
    marked(store, id, false);
    id
}

/// Account "a" with an agent that may read it.
fn reader() -> (Store, AgentId) {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    allow(&store, id, "a", AgentLevel::Read);
    (store, id)
}

fn read_at(store: &Store, id: AgentId, thread: ThreadId, now: Millis) -> AgentReading {
    let mark = store.mailbox_mark().expect("has a mark");
    store
        .agent_read(id, &mark, thread, None, now)
        .expect("answers")
}

fn conversation(store: &Store, id: AgentId, thread: ThreadId) -> AgentConversation {
    match read_at(store, id, thread, NOW) {
        AgentReading::Read(read) => *read,
        AgentReading::Refused(refused) => panic!("refused: {refused:?}"),
    }
}

fn refused(store: &Store, id: AgentId, thread: ThreadId) -> AgentRefusal {
    match read_at(store, id, thread, NOW) {
        AgentReading::Refused(refused) => refused,
        AgentReading::Read(_) => panic!("read it"),
    }
}

fn none(accounts: &[&str]) -> AgentRefusal {
    AgentRefusal {
        why: AgentRefused::Conversation,
        accounts: accounts
            .iter()
            .map(|account| (*account).to_owned())
            .collect(),
    }
}

fn entries(store: &Store) -> Vec<AgentLogEntry> {
    store.agent_log(None, u32::MAX).expect("reads the list")
}

fn reads(store: &Store, id: AgentId) -> u32 {
    store.agent_counts(id, NOW).expect("counts").reads
}

#[test]
fn a_read_gives_the_messages_oldest_first_and_is_listed_and_counted() {
    let (store, id) = reader();
    let thread = plain(
        &store,
        IncomingMessage {
            date: NOW - 2 * MINUTE,
            ..from("a", 1, "Lease")
        },
    );
    let answer = IncomingMessage {
        references: vec!["<a1@mail.example>".into()],
        text: "Signed.".into(),
        date: NOW - MINUTE,
        ..from("a", 2, "Re: Lease")
    };
    store.ingest(vec![answer], NOW).expect("ingests");
    marked(&store, thread, false);
    let sort = ThreadAction::Categorize {
        category_id: Some("money".into()),
        learn: false,
    };
    store.apply(&[thread], &sort, NOW).expect("sorts");

    let read = conversation(&store, id, thread);

    let texts: Vec<&str> = read
        .thread
        .messages
        .iter()
        .map(|m| m.text.as_str())
        .collect();
    assert_eq!(texts.len(), 2);
    assert_eq!(texts[1], "Signed.");
    assert_eq!(read.category.as_deref(), Some("Money"));
    let listed = entries(&store);
    assert_eq!(listed.len(), 1);
    let entry = &listed[0];
    assert_eq!(entry.id, read.call);
    assert_eq!(entry.tool, AgentTool::Read);
    assert_eq!(entry.agent_name, "Claude Code");
    assert_eq!(entry.account_id.as_deref(), Some("a"));
    assert_eq!(entry.threads[0].thread_id, thread);
    assert_eq!(entry.threads[0].subject, "Lease");
    assert_eq!((entry.returned, entry.replaced), (None, None), "not yet");
    assert_eq!(reads(&store, id), 1);
}

#[test]
fn one_refusal_for_every_conversation_out_of_reach_and_none_is_listed_or_counted() {
    let (store, id) = reader();
    add_account(&store, "b", OTHER, MailProvider::Custom);
    let elsewhere = plain(&store, from("b", 1, "Not for agents"));
    let won = in_folder(from("a", 2, "You have won"), "Junk", 2);
    store.ingest(vec![won], NOW).expect("ingests");
    let sql = "SELECT id FROM threads WHERE subject = 'You have won'";
    let junk: ThreadId = store
        .read(|c| Ok(c.query_row(sql, [], |row| row.get(0))?))
        .expect("has the conversation");
    marked(&store, junk, false);
    let lets_in = plain(&store, from("a", 3, "Your code"));
    marked(&store, lets_in, true);
    let unseen = ingest_one(&store, from("a", 4, "Not looked at"));
    let unknown = unseen + 1_000;

    assert_eq!(refused(&store, id, unknown), none(&[]));
    assert_eq!(refused(&store, id, elsewhere), none(&[]));
    for thread in [junk, lets_in, unseen] {
        assert_eq!(refused(&store, id, thread), none(&["a"]));
    }
    assert!(entries(&store).is_empty());
    assert_eq!(reads(&store, id), 0);
}

#[test]
fn a_read_with_the_mark_of_another_mailbox_is_refused() {
    let (store, id) = reader();
    let thread = plain(&store, from("a", 1, "Lease"));

    let read = store
        .agent_read(id, &"0".repeat(32), thread, None, NOW)
        .expect("answers");

    assert!(matches!(read, AgentReading::Refused(refused) if refused == none(&[])));
    assert!(entries(&store).is_empty());
}

#[test]
fn a_read_goes_on_only_from_a_message_the_conversation_shows() {
    let (store, id) = reader();
    let thread = plain(&store, from("a", 1, "Lease"));
    let other = plain(&store, from("a", 2, "Rent"));
    let mark = store.mailbox_mark().expect("has a mark");
    let message = |thread| store.thread(thread).expect("reads").messages[0].id;

    let own = store
        .agent_read(id, &mark, thread, Some(message(thread)), NOW)
        .expect("answers");
    let foreign = store
        .agent_read(id, &mark, thread, Some(message(other)), NOW)
        .expect("answers");

    assert!(matches!(own, AgentReading::Read(_)));
    assert!(matches!(foreign, AgentReading::Refused(refused) if refused == none(&["a"])));
    assert_eq!(reads(&store, id), 1);
}

#[test]
fn lowering_the_level_refuses_the_next_read() {
    let (store, id) = reader();
    let thread = plain(&store, from("a", 1, "Lease"));
    conversation(&store, id, thread);

    allow(&store, id, "a", AgentLevel::None);

    assert_eq!(refused(&store, id, thread), none(&[]));
}

#[test]
fn the_201st_read_in_10_minutes_is_refused_and_not_listed() {
    let (store, id) = reader();
    let thread = plain(&store, from("a", 1, "Lease"));
    for n in 0..READS {
        let read = read_at(&store, id, thread, NOW + Millis::from(n));
        assert!(matches!(read, AgentReading::Read(_)), "read {n}");
    }

    let AgentReading::Refused(refused) = read_at(&store, id, thread, NOW + MINUTE) else {
        panic!("read it");
    };

    let until = AgentStop::Until {
        at: NOW + 10 * MINUTE,
    };
    assert_eq!(refused.why, AgentRefused::Stopped(until));
    assert_eq!(refused.accounts, ["a"]);
    assert_eq!(entries(&store).len(), 200);
    let later = read_at(&store, id, thread, NOW + 10 * MINUTE);
    assert!(matches!(later, AgentReading::Read(_)));
}

#[test]
fn a_read_that_cannot_be_listed_gives_nothing() {
    let (store, id) = reader();
    let thread = plain(&store, from("a", 1, "Lease"));
    let mark = store.mailbox_mark().expect("has a mark");

    store.refuse_writes().expect("refuses writes");

    assert!(store.agent_read(id, &mark, thread, None, NOW).is_err());
}
