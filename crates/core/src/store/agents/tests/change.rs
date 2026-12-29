//! What an agent may change, and how a change is taken back.

use super::*;
use crate::store::agents::TEN_MINUTES;

const DAY: Millis = 24 * 60 * MINUTE;
const NOT_ALLOWED: &str = "This agent may not change mail in this account.";

fn from(account: &str, uid: u32, subject: &str) -> IncomingMessage {
    IncomingMessage {
        account_id: account.into(),
        message_id: Some(format!("<{account}{uid}@mail.example>")),
        ..mail(uid, "anna@press.example", subject)
    }
}

/// Stores a message and notes that its conversation does not let anyone in.
fn plain(store: &Store, message: IncomingMessage) -> ThreadId {
    let id = ingest_one(store, message);
    marked(store, id, Some(false));
    id
}

fn marked(store: &Store, id: ThreadId, lets_in: Option<bool>) {
    store
        .write(|tx| {
            let sql = "UPDATE threads SET lets_someone_in = ?2 WHERE id = ?1";
            crate::store::run(tx, sql, rusqlite::params![id, lets_in]).map(drop)
        })
        .expect("notes whether it lets someone in");
}

/// Account "a" with conversations in its inbox and an agent that may
/// organise there.
fn organiser(conversations: u32) -> (Store, AgentId, Vec<ThreadId>) {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    allow(&store, id, "a", AgentLevel::Organise);
    let threads = (1..=conversations)
        .map(|uid| plain(&store, from("a", uid, &format!("Lease {uid}"))))
        .collect();
    (store, id, threads)
}

fn asked(store: &Store, threads: &[ThreadId], action: AgentAction) -> AgentChange {
    AgentChange {
        mark: store.mailbox_mark().expect("reads the mark"),
        threads: threads.to_vec(),
        action,
    }
}

fn change_at(
    store: &Store,
    id: AgentId,
    threads: &[ThreadId],
    action: AgentAction,
    now: Millis,
) -> AgentChanged {
    let change = asked(store, threads, action);
    store.agent_apply(id, &change, now).expect("answers")
}

/// Makes a change and gives its id and the conversations that changed.
fn changed(
    store: &Store,
    id: AgentId,
    threads: &[ThreadId],
    action: AgentAction,
) -> (i64, Vec<ThreadId>) {
    match change_at(store, id, threads, action, NOW) {
        AgentChanged::Changed { change, threads } => (change, threads),
        AgentChanged::Refused(refusal) => panic!("refused: {refusal:?}"),
    }
}

fn refused_at(
    store: &Store,
    id: AgentId,
    threads: &[ThreadId],
    action: AgentAction,
    now: Millis,
) -> AgentRefusal {
    match change_at(store, id, threads, action, now) {
        AgentChanged::Refused(refusal) => refusal,
        AgentChanged::Changed { threads, .. } => panic!("changed {threads:?}"),
    }
}

fn refused(store: &Store, id: AgentId, threads: &[ThreadId], action: AgentAction) -> AgentRefusal {
    refused_at(store, id, threads, action, NOW)
}

fn refusal(why: AgentRefused, accounts: &[&str]) -> AgentRefusal {
    AgentRefusal {
        why,
        accounts: accounts.iter().map(|account| (*account).into()).collect(),
    }
}

fn undone_at(store: &Store, id: AgentId, change: i64, now: Millis) -> AgentUndo {
    let mark = store.mailbox_mark().expect("reads the mark");
    store.agent_undo(id, &mark, change, now).expect("answers")
}

fn undone(store: &Store, id: AgentId, change: i64) -> AgentUndo {
    undone_at(store, id, change, NOW)
}

fn put_back(count: u32) -> AgentUndo {
    AgentUndo::PutBack { count }
}

fn not_undone(why: AgentRefused, accounts: &[&str]) -> AgentUndo {
    AgentUndo::Refused(refusal(why, accounts))
}

fn entries(store: &Store) -> Vec<AgentLogEntry> {
    store.agent_log(None, u32::MAX).expect("reads the list")
}

fn listed(entry: &AgentLogEntry) -> Vec<ThreadId> {
    entry
        .threads
        .iter()
        .map(|thread| thread.thread_id)
        .collect()
}

fn changes(store: &Store, id: AgentId, now: Millis) -> u32 {
    store.agent_counts(id, now).expect("counts").changes
}

fn unread(store: &Store, id: ThreadId) -> bool {
    summary(store, id).unread
}

/// Nothing of a change is left: no mail differs, nothing waits for the
/// server, nothing can be undone and nothing was counted or listed.
fn nothing_happened(store: &Store, id: AgentId, threads: &[ThreadId]) {
    for thread in threads {
        assert!(unread(store, *thread), "conversation {thread} is unread");
    }
    let in_inbox = rows(store, "threads WHERE in_inbox = 1");
    assert_eq!(usize::try_from(in_inbox), Ok(threads.len()));
    assert_eq!(rows(store, "remote_ops"), 0, "nothing waits for the server");
    assert_eq!(rows(store, "undo_log"), 0);
    assert_eq!(changes(store, id, NOW), 0);
    assert_eq!(rows(store, "agent_log"), 0);
}

#[test]
fn a_change_is_made_as_the_window_makes_it_and_is_listed() {
    let (store, id, threads) = organiser(3);
    store
        .apply(&[threads[2]], &ThreadAction::MarkRead, NOW)
        .expect("the user reads one");

    let (change, were_unread) = changed(&store, id, &threads, AgentAction::MarkRead);
    assert_eq!(were_unread, threads[..2], "the third was read already");
    for thread in &threads {
        assert!(!unread(&store, *thread));
    }
    let waiting = due(&store, NOW + MINUTE);
    assert_eq!(waiting.len(), 3, "the user's change and the agent's two");
    assert_eq!(changes(&store, id, NOW), 3, "every conversation named");

    let all = entries(&store);
    assert_eq!(all.len(), 1);
    let entry = &all[0];
    assert_eq!(entry.call, change);
    assert_eq!(
        (entry.agent_id, entry.agent_name.as_str()),
        (id, "Claude Code")
    );
    assert_eq!(
        (entry.account_id.as_deref(), entry.tool),
        (Some("a"), AgentTool::Change)
    );
    assert_eq!(entry.at, NOW);
    assert_eq!(listed(entry), threads[..2]);
    assert!(matches!(entry.change, Some(ThreadAction::MarkRead)));
    assert!(entry.undo_token.is_some());
    assert!(entry.undone.is_none() && entry.refusal.is_none());
}

#[test]
fn every_action_an_agent_has_does_what_the_window_does() {
    let (store, id, threads) = organiser(1);
    let thread = threads[0];
    let one = |action| {
        let (_, were) = changed(&store, id, &threads, action);
        assert_eq!(were, threads);
    };
    one(AgentAction::MarkRead);
    assert!(!unread(&store, thread));
    one(AgentAction::MarkUnread);
    assert!(unread(&store, thread));
    one(AgentAction::Favourite);
    assert!(summary(&store, thread).favourite);
    one(AgentAction::Unfavourite);
    assert!(!summary(&store, thread).favourite);
    one(AgentAction::Snooze { until: NOW + DAY });
    assert_eq!(summary(&store, thread).snoozed_until, Some(NOW + DAY));
    assert_eq!(list(&store, View::Snoozed), threads);
    one(AgentAction::Unsnooze);
    assert_eq!(list(&store, View::Inbox), threads);
    one(AgentAction::Archive);
    assert_eq!(list(&store, View::Archive), threads);
    one(AgentAction::MoveToInbox);
    assert_eq!(list(&store, View::Inbox), threads);
    one(AgentAction::Trash);
    assert_eq!(list(&store, View::Trash), threads);
    one(AgentAction::MoveToInbox);
    assert_eq!(list(&store, View::Inbox), threads);
    assert_eq!(rows(&store, "threads"), 1, "nothing is deleted for good");
}

#[test]
fn a_change_needs_read_and_organise_in_every_account_it_touches() {
    let (store, id, threads) = organiser(2);
    add_account(&store, "b", OTHER, MailProvider::Custom);
    let other = plain(&store, from("b", 9, "Invoice"));
    let both = [threads[0], other];
    let (reader, _) = added(&store, "Codex");
    allow(&store, reader, "a", AgentLevel::Read);

    // Reading is not organising.
    let no = refused(&store, reader, &threads, AgentAction::MarkRead);
    assert_eq!(no, refusal(AgentRefused::Access, &["a"]));
    nothing_happened(&store, reader, &[threads[0], threads[1], other]);

    // One account below the level refuses the whole call.
    allow(&store, id, "b", AgentLevel::Read);
    let no = refused(&store, id, &both, AgentAction::Archive);
    assert_eq!(no, refusal(AgentRefused::Access, &["b"]));
    nothing_happened(&store, id, &[threads[0], threads[1], other]);

    // Whoever asked lists the refusal where it says.
    for account in &no.accounts {
        store
            .log_agent_refusal(id, AgentTool::Change, Some(account), NOT_ALLOWED, NOW)
            .expect("lists the refusal");
    }
    let all = entries(&store);
    assert_eq!(all.len(), 1);
    assert_eq!(
        (all[0].account_id.as_deref(), all[0].tool),
        (Some("b"), AgentTool::Change)
    );
    assert_eq!(all[0].refusal.as_deref(), Some(NOT_ALLOWED));

    allow(&store, id, "b", AgentLevel::Organise);
    let (change, were) = changed(&store, id, &both, AgentAction::MarkRead);
    assert_eq!(were, both);
    let of_change: Vec<AgentLogEntry> = entries(&store)
        .into_iter()
        .filter(|entry| entry.call == change)
        .collect();
    assert_eq!(of_change.len(), 2, "an entry in each account");
    let token = of_change[0].undo_token.clone();
    for (entry, (account, thread)) in of_change.iter().zip([("b", other), ("a", threads[0])]) {
        assert_eq!(entry.account_id.as_deref(), Some(account));
        assert_eq!(listed(entry), [thread]);
        assert_eq!(entry.undo_token, token, "one undo for the call");
    }

    // The highest level organises too.
    allow(&store, id, "a", AgentLevel::Draft);
    changed(&store, id, &threads, AgentAction::Favourite);
}

#[test]
fn a_conversation_that_is_not_available_gets_one_refusal_and_refuses_the_whole_call() {
    let (store, id, threads) = organiser(2);
    add_account(&store, "b", OTHER, MailProvider::Custom);
    let elsewhere = plain(&store, from("b", 9, "Invoice"));
    let withheld = ingest_one(&store, from("a", 10, "Your sign-in code"));
    marked(&store, withheld, Some(true));
    let not_looked_at = ingest_one(&store, from("a", 11, "New"));
    let junk = in_folder(from("a", 12, "You have won"), "Junk", 12);
    store.ingest(vec![junk], NOW).expect("ingests");
    let in_junk = list(&store, View::Junk)[0];
    marked(&store, in_junk, Some(false));
    // One message of it is in Junk, the other in the inbox.
    let half = plain(&store, from("a", 13, "Half"));
    let reply = IncomingMessage {
        references: vec!["<a13@mail.example>".into()],
        ..in_folder(from("a", 14, "Re: Half"), "Junk", 14)
    };
    store.ingest(vec![reply], NOW).expect("ingests");
    marked(&store, half, Some(false));
    let all = [
        threads[0],
        threads[1],
        elsewhere,
        withheld,
        not_looked_at,
        half,
    ];

    for hidden in [elsewhere, withheld, not_looked_at, in_junk, half, 9_999] {
        for named in [vec![hidden], vec![threads[0], hidden, threads[1]]] {
            for action in [AgentAction::MarkRead, AgentAction::Archive] {
                let no = refused(&store, id, &named, action);
                assert_eq!(no.why, AgentRefused::Conversation, "conversation {hidden}");
            }
        }
    }
    // It is listed under the accounts of the call that the agent may use.
    let no = refused(&store, id, &[withheld, elsewhere], AgentAction::MarkRead);
    assert_eq!(no, refusal(AgentRefused::Conversation, &["a"]));
    for nowhere in [elsewhere, 9_999] {
        let no = refused(&store, id, &[nowhere], AgentAction::MarkRead);
        assert_eq!(no, refusal(AgentRefused::Conversation, &[]));
    }
    assert_eq!(list(&store, View::Junk).len(), 2);
    nothing_happened(&store, id, &all);

    // In an account the agent may only read, it is the same answer.
    allow(&store, id, "b", AgentLevel::Read);
    let (reader, _) = added(&store, "Codex");
    allow(&store, reader, "a", AgentLevel::Read);
    for hidden in [withheld, in_junk, 9_999] {
        let no = refused(&store, reader, &[hidden], AgentAction::MarkRead);
        assert_eq!(no.why, AgentRefused::Conversation, "conversation {hidden}");
    }

    // An agent without access anywhere has no account to list it under.
    let (stranger, _) = added(&store, "Cursor");
    let no = refused(&store, stranger, &threads, AgentAction::MarkRead);
    assert_eq!(no, refusal(AgentRefused::Conversation, &[]));
}

#[test]
fn a_refusal_with_no_account_the_agent_may_use_is_listed_all_the_same() {
    const UNAVAILABLE: &str = "No conversation with this id is available.";
    let (store, id, threads) = organiser(1);
    for _ in 0..2 {
        // Whoever asked lists the refusal under each account it names, and
        // under none when it names none.
        let no = refused(&store, id, &[9_998, 9_999], AgentAction::MarkRead);
        assert_eq!(no, refusal(AgentRefused::Conversation, &[]));
        store
            .log_agent_refusal(id, AgentTool::Change, None, UNAVAILABLE, NOW)
            .expect("lists the refusal");
    }
    let all = entries(&store);
    assert_eq!(all.len(), 1, "{all:?}");
    let entry = &all[0];
    assert_eq!((entry.account_id.as_deref(), entry.times), (None, 2));
    assert_eq!((entry.agent_id, entry.tool), (id, AgentTool::Change));
    assert_eq!(entry.refusal.as_deref(), Some(UNAVAILABLE));
    assert!(entry.threads.is_empty());
    assert!(unread(&store, threads[0]));
}

#[test]
fn an_id_from_another_mailbox_is_refused() {
    let (store, id, threads) = organiser(1);
    let other_mark = Store::open_in_memory()
        .expect("opens")
        .mailbox_mark()
        .expect("reads the mark");
    for mark in [other_mark.as_str(), "", "00"] {
        let change = AgentChange {
            mark: mark.into(),
            ..asked(&store, &threads, AgentAction::MarkRead)
        };
        let answer = store.agent_apply(id, &change, NOW).expect("answers");
        let no = refusal(AgentRefused::Conversation, &[]);
        assert_eq!(answer, AgentChanged::Refused(no));
    }
    nothing_happened(&store, id, &threads);

    let (change, _) = changed(&store, id, &threads, AgentAction::MarkRead);
    let answer = store.agent_undo(id, &other_mark, change, NOW);
    let no = not_undone(AgentRefused::Change, &[]);
    assert_eq!(answer.expect("answers"), no);
    assert!(!unread(&store, threads[0]));
}

#[test]
fn a_change_takes_1_to_50_conversations() {
    let (store, id, threads) = organiser(51);
    let too_many = refusal(AgentRefused::TooMany, &[]);
    let no = refused(&store, id, &[], AgentAction::MarkRead);
    assert_eq!(no, too_many);
    let no = refused(&store, id, &threads, AgentAction::MarkRead);
    assert_eq!(no, too_many);
    // Naming one conversation 51 times is no way around it.
    let no = refused(&store, id, &[threads[0]; 51], AgentAction::MarkRead);
    assert_eq!(no, too_many);
    nothing_happened(&store, id, &threads);

    let (_, were) = changed(&store, id, &threads[..50], AgentAction::MarkRead);
    assert_eq!(were.len(), 50);
    assert!(unread(&store, threads[50]));
    // A conversation named twice is changed and counted once.
    let twice = [threads[50], threads[50]];
    let (_, were) = changed(&store, id, &twice, AgentAction::MarkRead);
    assert_eq!(were, [threads[50]]);
    assert_eq!(changes(&store, id, NOW), 51);
}

#[test]
fn a_change_that_would_pass_500_in_10_minutes_is_refused_whole() {
    let (store, id, threads) = organiser(50);
    for call in 0..10 {
        let named = if call == 0 {
            &threads[..30]
        } else {
            &threads[..]
        };
        let action = if call % 2 == 0 {
            AgentAction::MarkRead
        } else {
            AgentAction::MarkUnread
        };
        changed(&store, id, named, action);
    }
    assert_eq!(changes(&store, id, NOW), 480);
    assert!(threads.iter().all(|thread| unread(&store, *thread)));
    let entries_before = rows(&store, "agent_log");

    let later = NOW + MINUTE;
    let no = refused_at(&store, id, &threads[..21], AgentAction::MarkRead, later);
    let stop = AgentStop::Until {
        at: NOW + TEN_MINUTES,
    };
    assert_eq!(no, refusal(AgentRefused::Stopped(stop), &["a"]));
    assert!(threads.iter().all(|thread| unread(&store, *thread)));
    assert_eq!(changes(&store, id, later), 480, "counts nothing");
    assert_eq!(rows(&store, "agent_log"), entries_before);

    let change = change_at(&store, id, &threads[..20], AgentAction::MarkRead, later);
    let AgentChanged::Changed {
        change,
        threads: were,
    } = change
    else {
        panic!("refused: {change:?}");
    };
    assert_eq!(were, threads[..20]);
    assert_eq!(changes(&store, id, later), 500);
    let no = refused_at(&store, id, &threads[..1], AgentAction::Archive, later);
    assert!(matches!(no.why, AgentRefused::Stopped(_)), "{no:?}");

    // Undo is not held back and counts nothing.
    assert_eq!(undone_at(&store, id, change, later), put_back(20));
    assert!(threads.iter().all(|thread| unread(&store, *thread)));
    assert_eq!(changes(&store, id, later), 500);

    // Another agent has a count of its own.
    let (other, _) = added(&store, "Codex");
    allow(&store, other, "a", AgentLevel::Organise);
    change_at(&store, other, &threads, AgentAction::MarkRead, later);
    assert!(!unread(&store, threads[0]));
}

#[test]
fn after_2000_changes_they_are_refused_until_the_list_was_opened() {
    let (store, id, threads) = organiser(21);
    for quarter in 0..4 {
        let then = NOW + quarter * (TEN_MINUTES + MINUTE);
        let stop = store.count_agent_work(id, AgentTool::Change, 495, then);
        assert_eq!(stop.expect("counts"), None);
    }
    let now = NOW + 4 * (TEN_MINUTES + MINUTE);
    let review = refusal(AgentRefused::Stopped(AgentStop::Review), &["a"]);
    let no = refused_at(&store, id, &threads, AgentAction::MarkRead, now);
    assert_eq!(no, review);
    assert!(threads.iter().all(|thread| unread(&store, *thread)));

    let done = change_at(&store, id, &threads[..20], AgentAction::MarkRead, now);
    let AgentChanged::Changed { change, .. } = done else {
        panic!("refused: {done:?}");
    };
    let no = refused_at(&store, id, &threads[20..], AgentAction::MarkRead, now);
    assert_eq!(no, review);
    assert!(unread(&store, threads[20]));
    store.clear_agent_log().expect("clears the list");
    let no = refused_at(&store, id, &threads[20..], AgentAction::MarkRead, now);
    assert_eq!(no, review, "clearing the list is not looking at it");
    assert_eq!(
        undone_at(&store, id, change, now),
        not_undone(AgentRefused::Change, &[])
    );

    store.agents_reviewed().expect("the user opens the list");
    change_at(&store, id, &threads[20..], AgentAction::MarkRead, now);
    assert!(!unread(&store, threads[20]));
}

#[test]
fn a_change_that_cannot_be_listed_is_not_made() {
    let (store, id, threads) = organiser(2);
    let broken = "CREATE TRIGGER no_list BEFORE INSERT ON agent_log
                  BEGIN SELECT RAISE(ABORT, 'no room'); END";
    store
        .write(|tx| Ok(tx.execute_batch(broken)?))
        .expect("breaks the list");

    for action in [AgentAction::MarkRead, AgentAction::Archive] {
        let change = asked(&store, &threads, action);
        store
            .agent_apply(id, &change, NOW)
            .expect_err("fails with the list");
    }
    nothing_happened(&store, id, &threads);

    store
        .write(|tx| Ok(tx.execute_batch("DROP TRIGGER no_list")?))
        .expect("mends the list");
    let (change, _) = changed(&store, id, &threads, AgentAction::Archive);
    assert!(list(&store, View::Inbox).is_empty());

    // The same holds for taking it back.
    store
        .write(|tx| Ok(tx.execute_batch(broken)?))
        .expect("breaks the list");
    let mark = store.mailbox_mark().expect("reads the mark");
    store
        .agent_undo(id, &mark, change, NOW)
        .expect_err("fails with the list");
    assert!(list(&store, View::Inbox).is_empty(), "still archived");
    assert_eq!(rows(&store, "undo_log"), 1, "and still to be undone");
    assert!(entries(&store)[0].undone.is_none());
}

#[test]
fn a_change_that_cannot_be_made_is_refused_before_it_counts() {
    let (store, id, threads) = organiser(2);
    let all = refused(&store, id, &threads, AgentAction::Snooze { until: NOW });
    assert_eq!(all, refusal(AgentRefused::SnoozePassed, &["a"]));
    let category_id = "no-such-category".into();
    let no = refused(
        &store,
        id,
        &threads,
        AgentAction::Categorize { category_id },
    );
    assert_eq!(no, refusal(AgentRefused::Category, &["a"]));
    nothing_happened(&store, id, &threads);

    changed(&store, id, &threads[..1], AgentAction::Archive);
    let until = NOW + DAY;
    let no = refused(&store, id, &threads[..1], AgentAction::Snooze { until });
    assert_eq!(no, refusal(AgentRefused::NotInInbox, &["a"]));
    assert_eq!(changes(&store, id, NOW), 1);
    // As in the window, what is in the inbox is snoozed and the rest is left.
    let (_, were) = changed(&store, id, &threads, AgentAction::Snooze { until });
    assert_eq!(were, threads[1..]);
}

#[test]
fn lowering_a_level_holds_for_the_next_call() {
    let (store, id, threads) = organiser(2);
    let (change, _) = changed(&store, id, &threads[..1], AgentAction::MarkRead);

    allow(&store, id, "a", AgentLevel::Read);
    let no = refused(&store, id, &threads[1..], AgentAction::MarkRead);
    assert_eq!(no, refusal(AgentRefused::Access, &["a"]));
    assert_eq!(
        undone(&store, id, change),
        not_undone(AgentRefused::Access, &["a"])
    );
    allow(&store, id, "a", AgentLevel::None);
    let no = refused(&store, id, &threads[1..], AgentAction::MarkRead);
    assert_eq!(no, refusal(AgentRefused::Conversation, &[]));
    assert_eq!(
        undone(&store, id, change),
        not_undone(AgentRefused::Access, &["a"])
    );
    assert!(unread(&store, threads[1]) && !unread(&store, threads[0]));

    allow(&store, id, "a", AgentLevel::Organise);
    assert_eq!(undone(&store, id, change), put_back(1));
    assert!(unread(&store, threads[0]));
}

#[test]
fn an_agent_takes_its_change_back_here_and_at_the_server() {
    let (store, id, threads) = organiser(2);
    // Right away, with no other change in between: what waited is given up.
    let (change, _) = changed(&store, id, &threads, AgentAction::Archive);
    assert_eq!(rows(&store, "remote_ops"), 2);
    assert_eq!(undone(&store, id, change), put_back(2));
    assert_eq!(list(&store, View::Inbox).len(), 2);
    assert!(list(&store, View::Archive).is_empty());
    assert_eq!(rows(&store, "remote_ops"), 0, "the server is asked nothing");

    // After the server did it: the reverse is asked of it.
    let (change, _) = changed(&store, id, &threads, AgentAction::MarkRead);
    finish_due(&store, NOW + MINUTE);
    assert_eq!(rows(&store, "remote_ops"), 0);
    let later = NOW + 2 * MINUTE;
    assert_eq!(undone_at(&store, id, change, later), put_back(2));
    assert!(threads.iter().all(|thread| unread(&store, *thread)));
    let waiting = due(&store, later + MINUTE);
    assert_eq!(waiting.len(), 2, "{waiting:?}");
    for (folder, _, change) in waiting {
        assert_eq!(folder, "INBOX");
        assert!(matches!(change, RemoteChange::SetSeen { value: false }));
    }

    let all = entries(&store);
    assert_eq!(all.len(), 4, "two changes and two undos");
    let (undo, of_change) = (&all[0], &all[1]);
    assert_eq!((undo.tool, undo.at), (AgentTool::Undo, later));
    assert_eq!((undo.agent_id, undo.account_id.as_deref()), (id, Some("a")));
    assert_eq!(listed(undo), threads);
    assert!(undo.undo_token.is_none(), "an undo cannot be undone");
    let by = Some("Claude Code".into());
    let was_undone = AgentUndone {
        at: later,
        by,
        count: 2,
        by_agent: 2,
    };
    assert_eq!(of_change.undone, Some(was_undone));

    // Once only.
    let twice = undone_at(&store, id, change, later);
    assert_eq!(twice, not_undone(AgentRefused::NothingToPutBack, &["a"]));
    assert!(threads.iter().all(|thread| unread(&store, *thread)));
    assert_eq!(entries(&store).len(), 4);
}

#[test]
fn undo_leaves_what_changed_again_and_says_how_many_it_put_back() {
    let (store, id, threads) = organiser(3);
    let (change, _) = changed(&store, id, &threads, AgentAction::Archive);
    // The user files one elsewhere and reads another, which is another property.
    store
        .apply(&[threads[0]], &ThreadAction::Delete, NOW)
        .expect("the user moves one to Trash");
    store
        .apply(&[threads[1]], &ThreadAction::MarkRead, NOW)
        .expect("the user reads one");

    assert_eq!(undone(&store, id, change), put_back(2));
    assert_eq!(list(&store, View::Trash), [threads[0]]);
    assert_eq!(list(&store, View::Inbox).len(), 2);
    assert!(!unread(&store, threads[1]), "what the user did stays");
    let all = entries(&store);
    assert_eq!(listed(&all[0]), threads[1..]);
    assert_eq!(all[1].undone.as_ref().map(|undone| undone.count), Some(2));

    // When none can be put back, nothing changes.
    let (change, _) = changed(&store, id, &threads[1..], AgentAction::Archive);
    store
        .apply(&threads[1..], &ThreadAction::Delete, NOW)
        .expect("the user moves both to Trash");
    let nothing = not_undone(AgentRefused::NothingToPutBack, &["a"]);
    assert_eq!(undone(&store, id, change), nothing);
    assert_eq!(list(&store, View::Trash).len(), 3);
    let of_change = &entries(&store)[0];
    assert_eq!(of_change.call, change);
    assert!(of_change.undone.is_none());

    // A change that changed nothing has nothing to put back either.
    let (change, were) = changed(&store, id, &threads, AgentAction::Trash);
    assert!(were.is_empty());
    assert_eq!(undone(&store, id, change), nothing);
}

#[test]
fn a_change_can_be_undone_for_24_hours() {
    let (store, id, threads) = organiser(2);
    let (first, _) = changed(&store, id, &threads[..1], AgentAction::Archive);
    let (second, _) = changed(&store, id, &threads[1..], AgentAction::Archive);

    let too_late = not_undone(AgentRefused::TooOld, &["a"]);
    let late = undone_at(&store, id, first, NOW + DAY + MINUTE);
    assert_eq!(late, too_late);
    let late = store.undo_agent_change(first, NOW + DAY + MINUTE);
    assert_eq!(late.expect("answers"), too_late);
    assert!(list(&store, View::Inbox).is_empty());
    assert!(entries(&store).iter().all(|entry| entry.undone.is_none()));

    assert_eq!(undone_at(&store, id, first, NOW + DAY), put_back(1));
    let user = store.undo_agent_change(second, NOW + DAY);
    assert_eq!(user.expect("answers"), put_back(1));
    assert_eq!(list(&store, View::Inbox).len(), 2);
}

#[test]
fn an_agent_undoes_only_its_own_changes_that_are_still_listed() {
    let (store, id, threads) = organiser(2);
    let (other, _) = added(&store, "Codex");
    allow(&store, other, "a", AgentLevel::Organise);
    let (change, _) = changed(&store, id, &threads, AgentAction::Archive);
    store
        .log_agent_refusal(id, AgentTool::Change, Some("a"), NOT_ALLOWED, NOW)
        .expect("lists a refusal");
    let a_refusal = entries(&store)[0].call;

    let unknown = not_undone(AgentRefused::Change, &[]);
    assert_eq!(undone(&store, other, change), unknown, "another agent's");
    assert_eq!(undone(&store, id, change + 100), unknown);
    assert_eq!(undone(&store, id, a_refusal), unknown, "not a change");
    assert!(list(&store, View::Inbox).is_empty());

    // An undo is no change that could be undone in turn.
    assert_eq!(undone(&store, id, change), put_back(2));
    let the_undo = entries(&store)[0].call;
    assert_eq!(undone(&store, id, the_undo), unknown);
    assert_eq!(list(&store, View::Inbox).len(), 2);

    // "Clear list" ends what could still be undone.
    let (change, _) = changed(&store, id, &threads, AgentAction::Archive);
    store.clear_agent_log().expect("clears the list");
    assert_eq!(undone(&store, id, change), unknown);
    let user = store.undo_agent_change(change, NOW);
    assert_eq!(user.expect("answers"), unknown);
    assert!(list(&store, View::Inbox).is_empty());
}

#[test]
fn the_user_undoes_an_agents_change_from_the_list() {
    let (store, id, threads) = organiser(2);
    add_account(&store, "b", OTHER, MailProvider::Custom);
    allow(&store, id, "b", AgentLevel::Organise);
    let other = plain(&store, from("b", 9, "Invoice"));
    let all = [threads[0], threads[1], other];
    let (change, _) = changed(&store, id, &all, AgentAction::MarkRead);

    let user = store.undo_agent_change(change, NOW + MINUTE);
    assert_eq!(user.expect("answers"), put_back(3));
    assert!(all.iter().all(|thread| unread(&store, *thread)));
    let listed = entries(&store);
    assert_eq!(listed.len(), 2, "the user's undo is no call of an agent");
    for (entry, count) in listed.iter().zip([1, 2]) {
        let by_user = AgentUndone {
            at: NOW + MINUTE,
            by: None,
            count,
            by_agent: 0,
        };
        assert_eq!(entry.undone, Some(by_user));
    }
}

#[test]
fn the_users_undo_from_the_list_works_whatever_the_agent_may_do_now() {
    let (store, id, threads) = organiser(5);
    let archived = |thread: usize| {
        let (change, _) = changed(&store, id, &threads[thread..=thread], AgentAction::Archive);
        change
    };
    let changes: Vec<i64> = (0..5).map(archived).collect();
    assert!(list(&store, View::Inbox).is_empty());
    let user_puts_back = |change: i64, in_inbox: usize| {
        let user = store.undo_agent_change(change, NOW + MINUTE);
        assert_eq!(user.expect("answers"), put_back(1));
        assert_eq!(list(&store, View::Inbox).len(), in_inbox);
    };

    // The agent's level was lowered, or taken away: its own undo is refused,
    // the user's is not.
    allow(&store, id, "a", AgentLevel::Read);
    let no = not_undone(AgentRefused::Access, &["a"]);
    assert_eq!(undone(&store, id, changes[0]), no);
    user_puts_back(changes[0], 1);
    allow(&store, id, "a", AgentLevel::None);
    user_puts_back(changes[1], 2);

    // The agent is paused.
    allow(&store, id, "a", AgentLevel::Organise);
    store.pause_agent(id, true).expect("pauses");
    user_puts_back(changes[2], 3);

    // Agents are switched off.
    store.pause_agent(id, false).expect("lets it go on");
    store.allow_agents(false).expect("turns agents off");
    user_puts_back(changes[3], 4);

    // The agent was removed. What it did stays listed, and can be undone.
    store.remove_agent(id).expect("removes the agent");
    user_puts_back(changes[4], 5);

    assert!(list(&store, View::Archive).is_empty());
    assert_eq!(rows(&store, "remote_ops"), 0, "the server is asked nothing");
    let all = entries(&store);
    assert_eq!(all.len(), 5, "the user's undo is no call of an agent");
    for entry in &all {
        let by_user = AgentUndone {
            at: NOW + MINUTE,
            by: None,
            count: 1,
            by_agent: 0,
        };
        assert_eq!(entry.undone, Some(by_user));
        assert_eq!(entry.agent_name, "Claude Code");
    }
}

#[test]
fn an_agents_undo_changes_nothing_in_junk_or_in_mail_that_lets_someone_in() {
    let (store, id, threads) = organiser(4);
    let (change, _) = changed(&store, id, &threads, AgentAction::MarkRead);
    store
        .apply(&[threads[0]], &ThreadAction::Junk, NOW)
        .expect("the user moves one to Junk");
    // New mail arrived in two of them, and one now holds a sign-in code.
    marked(&store, threads[1], Some(true));
    marked(&store, threads[2], None);

    assert_eq!(undone(&store, id, change), put_back(1));
    let still_read = threads[..3].iter().all(|thread| !unread(&store, *thread));
    assert!(still_read && unread(&store, threads[3]));
    assert_eq!(listed(&entries(&store)[0]), threads[3..]);

    // The user may put all of it back.
    let (change, _) = changed(&store, id, &threads[3..], AgentAction::Favourite);
    marked(&store, threads[3], Some(true));
    let nothing = not_undone(AgentRefused::NothingToPutBack, &["a"]);
    assert_eq!(undone(&store, id, change), nothing);
    let user = store.undo_agent_change(change, NOW);
    assert_eq!(user.expect("answers"), put_back(1));
    assert!(!summary(&store, threads[3]).favourite);
}

#[test]
fn what_an_agents_undo_passed_over_stays_for_the_user_to_put_back() {
    let (store, id, threads) = organiser(4);
    let (change, _) = changed(&store, id, &threads, AgentAction::MarkRead);
    assert_eq!(rows(&store, "remote_ops"), 4);
    // New mail arrived in two of them, and one now holds a sign-in code.
    marked(&store, threads[0], Some(true));
    marked(&store, threads[1], None);

    assert_eq!(undone_at(&store, id, change, NOW + MINUTE), put_back(2));
    let unread_now = |store: &Store| -> Vec<bool> {
        let unread = threads.iter().map(|thread| unread(store, *thread));
        unread.collect()
    };
    assert_eq!(unread_now(&store), [false, false, true, true]);
    assert_eq!(rows(&store, "remote_ops"), 2);
    // The change is not listed as undone while part of it can be put back.
    let all = entries(&store);
    assert_eq!((all.len(), all[0].tool), (2, AgentTool::Undo));
    assert_eq!(listed(&all[0]), threads[2..]);
    assert!(all[1].undone.is_none());
    assert_eq!(rows(&store, "undo_log"), 1);
    assert_eq!(rows(&store, "undo_threads"), 2);

    // The agent can put back no more than is within its reach.
    let nothing = not_undone(AgentRefused::NothingToPutBack, &["a"]);
    assert_eq!(undone_at(&store, id, change, NOW + MINUTE), nothing);
    marked(&store, threads[1], Some(false));
    let again = undone_at(&store, id, change, NOW + 2 * MINUTE);
    assert_eq!(again, put_back(1));
    assert_eq!(unread_now(&store), [false, true, true, true]);
    assert!(entries(&store)[2].undone.is_none());

    // The user puts back the rest: the mail and what waits for the server
    // are as before the change.
    let user = store.undo_agent_change(change, NOW + 3 * MINUTE);
    assert_eq!(user.expect("answers"), put_back(1));
    assert_eq!(unread_now(&store), [true; 4]);
    assert_eq!(rows(&store, "remote_ops"), 0);
    assert_eq!(rows(&store, "undo_log"), 0);
    assert_eq!(rows(&store, "undo_threads"), 0);
    let all = entries(&store);
    assert_eq!(all.len(), 3, "the user's undo is no call of an agent");
    let by_both = AgentUndone {
        at: NOW + 3 * MINUTE,
        by: Some("Claude Code".into()),
        count: 4,
        by_agent: 3,
    };
    assert_eq!(all[2].undone, Some(by_both));

    // Once only.
    let twice = store.undo_agent_change(change, NOW + 3 * MINUTE);
    assert_eq!(twice.expect("answers"), nothing);
    assert_eq!(undone_at(&store, id, change, NOW + 3 * MINUTE), nothing);
    assert_eq!(unread_now(&store), [true; 4]);
}

/// The list must not offer Undo again for a change of which nothing is left:
/// the user's Undo that finds nothing to put back settles it, with no count.
#[test]
fn the_users_undo_that_finds_nothing_left_settles_the_change() {
    let (store, id, threads) = organiser(3);
    let (change, _) = changed(&store, id, &threads, AgentAction::Archive);
    store
        .apply(&threads, &ThreadAction::MoveToInbox, NOW)
        .expect("the user moves all three back");
    let nothing = not_undone(AgentRefused::NothingToPutBack, &["a"]);
    // The agent's own undo settles nothing: it may only be out of its reach.
    assert_eq!(undone(&store, id, change), nothing);
    assert!(entries(&store)[0].undone.is_none());

    let user = store.undo_agent_change(change, NOW + MINUTE);

    assert_eq!(user.expect("answers"), nothing);
    assert_eq!(list(&store, View::Inbox).len(), 3, "nothing moved");
    let settled = AgentUndone {
        at: NOW + MINUTE,
        by: None,
        count: 0,
        by_agent: 0,
    };
    assert_eq!(entries(&store)[0].undone, Some(settled.clone()));
    // Asked again, it is as it was.
    let twice = store.undo_agent_change(change, NOW + 2 * MINUTE);
    assert_eq!(twice.expect("answers"), nothing);
    assert_eq!(entries(&store)[0].undone, Some(settled));

    // What the agent put back before stays counted.
    let (change, _) = changed(&store, id, &threads, AgentAction::MarkRead);
    marked(&store, threads[0], Some(true));
    assert_eq!(undone_at(&store, id, change, NOW + MINUTE), put_back(2));
    for action in [ThreadAction::MarkUnread, ThreadAction::MarkRead] {
        store
            .apply(&threads[..1], &action, NOW)
            .expect("the user changes the third");
    }
    let user = store.undo_agent_change(change, NOW + 3 * MINUTE);
    assert_eq!(user.expect("answers"), nothing);
    let of_change = store.agent_log_call(change).expect("reads");
    let partly = AgentUndone {
        at: NOW + 3 * MINUTE,
        by: Some("Claude Code".into()),
        count: 2,
        by_agent: 2,
    };
    assert_eq!(of_change[0].undone, Some(partly));

    // A change that changed nothing is settled the same way.
    let (change, were) = changed(&store, id, &threads[1..2], AgentAction::MoveToInbox);
    assert!(were.is_empty());
    let user = store.undo_agent_change(change, NOW + 4 * MINUTE);
    assert_eq!(user.expect("answers"), nothing);
    let of_change = store.agent_log_call(change).expect("reads");
    assert_eq!(of_change[0].undone.as_ref().map(|u| u.count), Some(0));
}

#[test]
fn an_agents_category_is_the_users_choice_and_names_the_agent() {
    let (store, id, threads) = organiser(1);
    let thread = threads[0];
    let reason = |store: &Store| {
        let summary = summary(store, thread);
        let reason = summary.reason.map(|reason| (reason.source, reason.text));
        (summary.category_id, reason)
    };
    store
        .set_ai_category(thread, Some("personal"), "it reads like a private note")
        .expect("the AI sorts it");
    let by_ai = reason(&store);
    let rules_before = store.rules().expect("lists").len();

    let category_id: CategoryId = "money".into();
    let (change, were) = changed(
        &store,
        id,
        &threads,
        AgentAction::Categorize { category_id },
    );
    assert_eq!(were, threads);
    let by_agent = (
        Some("money".into()),
        Some((SortSource::You, "Claude Code put it here".into())),
    );
    assert_eq!(reason(&store), by_agent);
    let entry = &entries(&store)[0];
    let listed_as = ThreadAction::Categorize {
        category_id: Some("money".into()),
        learn: false,
    };
    assert_eq!(
        serde_json::to_value(&entry.change).expect("writes"),
        serde_json::to_value(Some(&listed_as)).expect("writes")
    );

    // It makes no rule, and no rule or AI answer overrides it.
    assert_eq!(store.rules().expect("lists").len(), rules_before);
    let rule = Rule {
        id: 0,
        field: RuleField::Subject,
        op: RuleOp::Contains,
        value: "lease".into(),
        category_id: "travel".into(),
        enabled: true,
        position: 0,
    };
    store.save_rule(rule).expect("saves a rule that matches");
    store.resort_inbox(NOW).expect("sorts again");
    store
        .set_ai_category(thread, Some("personal"), "no")
        .expect("is ignored");
    assert_eq!(reason(&store), by_agent);
    let next = plain(&store, from("a", 2, "Greetings"));
    assert_eq!(
        summary(&store, next).category_id,
        None,
        "nothing was learnt"
    );

    // The user's own choice still reads as theirs.
    store
        .apply(&[next], &categorize("money"), NOW)
        .expect("the user chooses");
    let theirs = summary(&store, next).reason.expect("has a reason");
    assert_eq!(theirs.text, "you chose it");

    assert_eq!(undone(&store, id, change), put_back(1));
    assert_eq!(reason(&store), by_ai);
}

fn categorize(category: &str) -> ThreadAction {
    ThreadAction::Categorize {
        category_id: Some(category.into()),
        learn: false,
    }
}

#[test]
fn an_agent_that_does_not_exist_changes_nothing() {
    let (store, id, threads) = organiser(1);
    let change = asked(&store, &threads, AgentAction::MarkRead);
    assert_eq!(code(store.agent_apply(id + 1, &change, NOW)), "not_found");
    let mark = store.mailbox_mark().expect("reads the mark");
    assert_eq!(code(store.agent_undo(id + 1, &mark, 1, NOW)), "not_found");
    nothing_happened(&store, id, &threads);
}
