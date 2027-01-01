//! The list of what agents did.

use super::*;
use crate::store::agents::TEN_MINUTES;
use crate::store::agents::log::ENTRIES;

const DAY: Millis = 24 * 60 * MINUTE;
const NOT_ALLOWED: &str = "This agent may not change mail in this account.";

fn entry(account: &str, threads: &[ThreadId]) -> NewAgentLogEntry {
    NewAgentLogEntry {
        account_id: account.into(),
        threads: threads.to_vec(),
        ..NewAgentLogEntry::default()
    }
}

fn log(store: &Store, id: AgentId, tool: AgentTool, now: Millis, entry: NewAgentLogEntry) -> i64 {
    store
        .log_agent_call(id, tool, now, &[entry])
        .expect("writes the entry")
}

fn change(store: &Store, id: AgentId, now: Millis, thread: ThreadId, token: &str) -> i64 {
    let entry = NewAgentLogEntry {
        change: Some(ThreadAction::Archive),
        undo_token: Some(token.into()),
        ..entry("a", &[thread])
    };
    log(store, id, AgentTool::Change, now, entry)
}

fn refuse(store: &Store, id: AgentId, tool: AgentTool, account: &str, now: Millis) {
    store
        .log_agent_refusal(id, tool, Some(account), NOT_ALLOWED, now)
        .expect("writes the refusal");
}

fn page(store: &Store, before: Option<i64>, limit: u32) -> Vec<AgentLogEntry> {
    store.agent_log(before, limit).expect("reads the list")
}

fn all(store: &Store) -> Vec<AgentLogEntry> {
    page(store, None, u32::MAX)
}

fn subjects(entry: &AgentLogEntry) -> Vec<&str> {
    let subjects = entry.threads.iter().map(|thread| thread.subject.as_str());
    subjects.collect()
}

/// Many entries at once, as a search each, at the times `NOW + n`.
fn fill(store: &Store, id: AgentId, entries: i64) {
    store
        .write(|tx| {
            let sql = "WITH RECURSIVE n(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM n WHERE n < ?2)
                 INSERT INTO agent_log (call_id, at, agent_id, agent_name, account_id, tool, query)
                 SELECT 0, ?3 + n, ?1, 'Claude Code', 'a', 'search', 'q' || n FROM n";
            crate::store::run(tx, sql, rusqlite::params![id, entries, NOW]).map(drop)
        })
        .expect("fills");
}

#[test]
fn an_entry_names_agent_account_tool_and_conversations() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    let first = ingest_one(
        &store,
        mail(1, "ada@client.example", "Invoice for November"),
    );
    let second = ingest_one(&store, mail(2, "bo@client.example", "Lunch on Friday"));
    let search = NewAgentLogEntry {
        query: Some("from:client invoice".into()),
        filters: Some(r#"{"place":"inbox"}"#.into()),
        ..entry("a", &[second, first])
    };
    let call = log(&store, id, AgentTool::Search, NOW + MINUTE, search);

    let listed = all(&store);
    assert_eq!(listed.len(), 1);
    let found = &listed[0];
    assert_eq!((found.id, found.call, found.at), (call, call, NOW + MINUTE));
    assert_eq!(
        (found.agent_id, found.agent_name.as_str()),
        (id, "Claude Code")
    );
    assert_eq!(
        (found.account_id.as_deref(), found.tool),
        (Some("a"), AgentTool::Search)
    );
    assert_eq!(subjects(found), ["Lunch on Friday", "Invoice for November"]);
    assert_eq!(found.threads[0].thread_id, second);
    assert_eq!(found.query.as_deref(), Some("from:client invoice"));
    assert_eq!(found.filters.as_deref(), Some(r#"{"place":"inbox"}"#));
    assert_eq!((found.returned, found.replaced), (None, None));
    assert!(found.change.is_none() && found.undo_token.is_none() && found.undone.is_none());
    assert_eq!((found.refusal.as_deref(), found.times), (None, 1));

    // A search without results is listed too.
    let nothing = NewAgentLogEntry {
        query: Some("unicorn".into()),
        ..entry("a", &[])
    };
    log(&store, id, AgentTool::Search, NOW + 2 * MINUTE, nothing);
    let listed = all(&store);
    assert_eq!(listed.len(), 2);
    assert!(listed[0].threads.is_empty());
    assert_eq!(listed[0].query.as_deref(), Some("unicorn"));
}

#[test]
fn the_tools_are_stored_under_their_names() {
    use AgentTool::{Change, ChangeDraft, Read, Search, Undo, WriteDraft};
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    let tools = [Search, Read, Change, Undo, WriteDraft, ChangeDraft];
    for tool in tools {
        log(&store, id, tool, NOW, entry("a", &[]));
    }
    let stored: Vec<String> = store
        .read(|c| {
            let sql = "SELECT tool FROM agent_log ORDER BY id";
            crate::store::collect(c, sql, [], |row| Ok(row.get(0)?))
        })
        .expect("reads");
    let names = [
        "search",
        "read",
        "change",
        "undo",
        "write_draft",
        "change_draft",
    ];
    assert_eq!(stored, names);
    let read: Vec<AgentTool> = all(&store).iter().rev().map(|entry| entry.tool).collect();
    assert_eq!(read, tools);
}

#[test]
fn a_call_over_several_accounts_has_an_entry_in_each_joined_by_its_id() {
    let store = store();
    add_account(&store, "b", OTHER, MailProvider::Custom);
    let (id, _) = added(&store, "Claude Code");
    let alone = log(&store, id, AgentTool::Read, NOW, entry("a", &[]));
    let entries = [entry("a", &[]), entry("b", &[])];
    let call = store
        .log_agent_call(id, AgentTool::Search, NOW + 1, &entries)
        .expect("writes");
    assert_ne!(call, alone);

    let listed = all(&store);
    let of_call: Vec<_> = listed.iter().filter(|entry| entry.call == call).collect();
    assert_eq!(of_call.len(), 2);
    let mut accounts: Vec<_> = of_call.iter().map(|e| e.account_id.as_deref()).collect();
    accounts.sort_unstable();
    assert_eq!(accounts, [Some("a"), Some("b")]);
    assert_ne!(of_call[0].id, of_call[1].id);
    assert_eq!(listed.len(), 3);

    let nothing = store.log_agent_call(id, AgentTool::Search, NOW, &[]);
    assert_eq!(code(nothing), "agent_log", "a call is listed somewhere");
}

#[test]
fn the_entries_of_one_call_are_read_by_its_id() {
    let store = store();
    add_account(&store, "b", OTHER, MailProvider::Custom);
    let (id, _) = added(&store, "Claude Code");
    let alone = log(&store, id, AgentTool::Read, NOW, entry("a", &[]));
    let entries = [entry("a", &[]), entry("b", &[])];
    let call = store
        .log_agent_call(id, AgentTool::Search, NOW + 1, &entries)
        .expect("writes");

    let of_call = store.agent_log_call(call).expect("reads");
    let accounts: Vec<_> = of_call.iter().map(|e| e.account_id.as_deref()).collect();
    assert_eq!(accounts, [Some("a"), Some("b")], "in the order written");
    assert!(of_call.iter().all(|entry| entry.call == call));
    assert_eq!(store.agent_log_call(alone).expect("reads").len(), 1);
    // The second entry of a call is no call of its own.
    assert!(
        store
            .agent_log_call(of_call[1].id)
            .expect("reads")
            .is_empty()
    );
    assert!(store.agent_log_call(call + 100).expect("reads").is_empty());
}

#[test]
fn a_change_is_listed_with_what_changed_and_what_undoes_it() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    let thread = ingest_one(
        &store,
        mail(1, "ada@client.example", "Invoice for November"),
    );
    let category = ThreadAction::Categorize {
        category_id: Some("clients".into()),
        learn: false,
    };
    let sorted = NewAgentLogEntry {
        change: Some(category),
        undo_token: Some("undo-1".into()),
        ..entry("a", &[thread])
    };
    log(&store, id, AgentTool::Change, NOW, sorted);
    let listed = all(&store);
    let change = serde_json::to_value(&listed[0].change).expect("writes");
    let expected = serde_json::json!({
        "type": "categorize", "categoryId": "clients", "learn": false
    });
    assert_eq!(change, expected);
    assert_eq!(listed[0].undo_token.as_deref(), Some("undo-1"));
    assert_eq!(subjects(&listed[0]), ["Invoice for November"]);
}

#[test]
fn what_was_returned_and_replaced_is_added_before_the_answer_leaves() {
    let store = store();
    add_account(&store, "b", OTHER, MailProvider::Custom);
    let (id, _) = added(&store, "Claude Code");
    let other = log(&store, id, AgentTool::Read, NOW, entry("a", &[]));
    let entries = [entry("a", &[]), entry("b", &[])];
    let call = store
        .log_agent_call(id, AgentTool::Search, NOW, &entries)
        .expect("writes");
    let result = |account: &str, returned, replaced| AgentLogResult {
        account_id: account.into(),
        returned,
        replaced,
    };
    store
        .finish_agent_log(call, &[result("a", 12, 3), result("b", 0, 0)])
        .expect("adds");
    for entry in all(&store) {
        let expected = match (entry.call == call, entry.account_id.as_deref()) {
            (true, Some("a")) => (Some(12), Some(3)),
            (true, _) => (Some(0), Some(0)),
            (false, _) => (None, None),
        };
        assert_eq!((entry.returned, entry.replaced), expected);
    }

    // Without its entry an answer must not leave.
    let no_entry = store.finish_agent_log(other, &[result("b", 1, 0)]);
    assert_eq!(code(no_entry), "not_found");
    store.clear_agent_log().expect("clears");
    let cleared = store.finish_agent_log(call, &[result("a", 12, 3)]);
    assert_eq!(code(cleared), "not_found");
    assert!(all(&store).is_empty(), "a late answer brings nothing back");
}

/// A search finds a page, and of that page only what fits in the answer
/// leaves. The entries then hold the conversations that left and no other,
/// in the same write as how many they are.
#[test]
fn a_search_keeps_listed_only_the_conversations_that_were_given() {
    let store = store();
    add_account(&store, "b", OTHER, MailProvider::Custom);
    let (id, _) = added(&store, "Claude Code");
    let subjects_in_a = ["Invoice", "Lunch", "Rota"];
    let in_a: Vec<ThreadId> = (1u32..)
        .zip(subjects_in_a)
        .map(|(uid, subject)| ingest_one(&store, mail(uid, "ada@client.example", subject)))
        .collect();
    let elsewhere = IncomingMessage {
        account_id: "b".into(),
        ..mail(9, "bo@client.example", "Lease")
    };
    let in_b = ingest_one(&store, elsewhere);
    let other = log(&store, id, AgentTool::Read, NOW, entry("a", &[in_a[0]]));
    let entries = [entry("a", &in_a), entry("b", &[in_b])];
    let call = store
        .log_agent_call(id, AgentTool::Search, NOW, &entries)
        .expect("writes");
    let result = |account: &str, returned| AgentLogResult {
        account_id: account.into(),
        returned,
        replaced: 0,
    };
    let listed = |store: &Store| -> Vec<(Option<u32>, Vec<String>)> {
        let entries = store.agent_log_call(call).expect("reads");
        let listed = entries.iter().map(|entry| {
            let subjects = subjects(entry).into_iter().map(str::to_owned);
            (entry.returned, subjects.collect())
        });
        listed.collect()
    };
    let names = |names: &[&str]| -> Vec<String> { names.iter().map(|&n| n.to_owned()).collect() };

    // Without its entry nothing leaves, and nothing is taken off the list.
    let no_entry = store.finish_agent_search(call, &[result("c", 1)], &[]);
    assert_eq!(code(no_entry), "not_found");
    assert_eq!(listed(&store)[0], (None, names(&subjects_in_a)));

    // The first and the last of "a" were given, and none of "b".
    let given = [in_a[2], in_a[0]];
    store
        .finish_agent_search(call, &[result("a", 2), result("b", 0)], &given)
        .expect("adds");
    assert_eq!(
        listed(&store),
        [
            (Some(2), names(&["Invoice", "Rota"])),
            (Some(0), names(&[]))
        ]
    );
    // Another call that lists one of them keeps it.
    let read = store.agent_log_call(other).expect("reads");
    assert_eq!(subjects(&read[0]), ["Invoice"]);
}

#[test]
fn refusals_of_one_kind_are_one_entry_per_agent_and_10_minutes() {
    let store = store();
    add_account(&store, "b", OTHER, MailProvider::Custom);
    let (id, _) = added(&store, "Claude Code");
    let (other, _) = added(&store, "Codex");
    for n in 0..4 {
        refuse(&store, id, AgentTool::WriteDraft, "a", NOW + n * MINUTE);
    }
    refuse(
        &store,
        id,
        AgentTool::WriteDraft,
        "a",
        NOW + TEN_MINUTES - 1,
    );
    let listed = all(&store);
    assert_eq!(listed.len(), 1);
    let found = &listed[0];
    assert_eq!((found.times, found.at), (5, NOW), "from the first of them");
    assert_eq!(found.refusal.as_deref(), Some(NOT_ALLOWED));
    assert_eq!((found.agent_id, found.tool), (id, AgentTool::WriteDraft));
    assert_eq!(found.account_id.as_deref(), Some("a"));
    assert!(found.threads.is_empty());

    // Another agent, account, tool or reason is another kind, and so is a later time.
    refuse(&store, other, AgentTool::WriteDraft, "a", NOW + MINUTE);
    refuse(&store, id, AgentTool::WriteDraft, "b", NOW + MINUTE);
    refuse(&store, id, AgentTool::Change, "a", NOW + MINUTE);
    store
        .log_agent_refusal(
            id,
            AgentTool::WriteDraft,
            Some("a"),
            "Too many drafts.",
            NOW + MINUTE,
        )
        .expect("writes");
    refuse(&store, id, AgentTool::WriteDraft, "a", NOW + TEN_MINUTES);
    let listed = all(&store);
    assert_eq!(listed.len(), 6);
    assert_eq!(listed.iter().map(|entry| entry.times).sum::<u32>(), 10);
    // The new one takes those that follow.
    refuse(
        &store,
        id,
        AgentTool::WriteDraft,
        "a",
        NOW + TEN_MINUTES + MINUTE,
    );
    let listed = all(&store);
    assert_eq!((listed.len(), listed[0].times), (6, 2));
    assert_eq!(listed[0].at, NOW + TEN_MINUTES);

    // Work that was done is never folded.
    for _ in 0..2 {
        log(&store, id, AgentTool::Read, NOW, entry("a", &[]));
    }
    assert_eq!(all(&store).len(), 8);
}

#[test]
fn a_refusal_that_names_no_account_is_listed_and_is_a_kind_of_its_own() {
    const UNAVAILABLE: &str = "No conversation with this id is available.";
    let store = store();
    add_account(&store, "b", OTHER, MailProvider::Custom);
    let (id, _) = added(&store, "Harbourmaster");
    let nowhere = |reason: &str, now: Millis| {
        store
            .log_agent_refusal(id, AgentTool::Change, None, reason, now)
            .expect("writes the refusal");
    };
    nowhere(UNAVAILABLE, NOW);
    let listed = all(&store);
    assert_eq!(listed.len(), 1);
    let found = &listed[0];
    assert_eq!((found.account_id.as_deref(), found.times), (None, 1));
    assert_eq!((found.call, found.at), (found.id, NOW));
    assert_eq!(
        (found.agent_id, found.agent_name.as_str(), found.tool),
        (id, "Harbourmaster", AgentTool::Change)
    );
    assert_eq!(found.refusal.as_deref(), Some(UNAVAILABLE));

    // The next of its kind is counted on it. One with an account or another
    // reason is another kind.
    nowhere(UNAVAILABLE, NOW + MINUTE);
    let listed = all(&store);
    assert_eq!((listed.len(), listed[0].times), (1, 2));
    store
        .log_agent_refusal(id, AgentTool::Change, Some("b"), UNAVAILABLE, NOW + MINUTE)
        .expect("writes the refusal");
    nowhere("A change takes 1 to 50 conversations.", NOW + MINUTE);
    nowhere(UNAVAILABLE, NOW + 2 * MINUTE);
    let times: Vec<_> = all(&store)
        .iter()
        .map(|entry| (entry.account_id.clone(), entry.times))
        .collect();
    assert_eq!(times, [(None, 1), (Some("b".into()), 1), (None, 3)]);

    // Only a refusal may name no account.
    let work = store.write(|tx| {
        let sql = "INSERT INTO agent_log (call_id, at, agent_id, agent_name, tool)
                   VALUES (0, 1, 1, 'Harbourmaster', 'search')";
        crate::store::run(tx, sql, []).map(drop)
    });
    work.expect_err("work is listed in an account");
    let nobody = store.log_agent_refusal(id + 1, AgentTool::Change, None, UNAVAILABLE, NOW);
    assert_eq!(code(nobody), "not_found");

    // It belongs to no account, so it stays when one is removed, and when
    // the agent is.
    store.remove_account("b").expect("removes");
    store.remove_agent(id).expect("removes");
    let listed = all(&store);
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().all(|entry| entry.account_id.is_none()));
    assert_eq!(listed[0].agent_name, "Harbourmaster");
    store.clear_agent_log().expect("clears");
    assert_eq!(rows(&store, "agent_log"), 0);
}

#[test]
fn the_list_is_read_by_pages_newest_first() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    fill(&store, id, 120);
    let first = page(&store, None, 50);
    assert_eq!(first.len(), 50);
    assert_eq!(first[0].query.as_deref(), Some("q120"));
    assert!(first.windows(2).all(|pair| pair[0].id > pair[1].id));
    let second = page(&store, Some(first[49].id), 50);
    assert_eq!(second.len(), 50);
    assert_eq!(second[0].query.as_deref(), Some("q70"));
    let last = page(&store, Some(second[49].id), 50);
    assert_eq!(last.len(), 20);
    assert_eq!(last[19].query.as_deref(), Some("q1"));
    assert!(page(&store, Some(last[19].id), 50).is_empty());
}

#[test]
fn the_list_keeps_at_most_10000_entries() {
    assert_eq!(ENTRIES, 10_000);
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    let thread = ingest_one(
        &store,
        mail(1, "ada@client.example", "Invoice for November"),
    );
    let now = NOW + 2 * DAY;
    // The oldest three: a change that can no longer be undone, one that was
    // undone, and one that can still be undone.
    let old = change(&store, id, now - DAY - 1, thread, "undo-old");
    let undone = change(&store, id, now - MINUTE, thread, "undo-undone");
    store
        .agent_change_undone("undo-undone", None, now, &[("a".into(), 1)])
        .expect("notes");
    let open = change(&store, id, now - DAY + 1, thread, "undo-open");
    fill(&store, id, 9_997);
    assert_eq!(rows(&store, "agent_log"), 10_000);
    // The list was opened with all of them in it. What is new since never
    // goes, so it is opened again before each entry that is to make room.
    let seen = || store.agents_reviewed().expect("notes the look");
    seen();

    let ids = |store: &Store| -> Vec<i64> {
        let sql = "SELECT id FROM agent_log ORDER BY id LIMIT 4";
        store
            .read(|c| crate::store::collect(c, sql, [], |row| Ok(row.get(0)?)))
            .expect("reads the oldest")
    };
    let first_search = ids(&store)[3];
    assert_eq!(ids(&store)[..3], [old, undone, open]);

    // Each new entry drops the oldest whose Undo has ended.
    log(&store, id, AgentTool::Read, now, entry("a", &[thread]));
    assert_eq!(rows(&store, "agent_log"), 10_000);
    assert_eq!(ids(&store)[..3], [undone, open, first_search]);
    seen();
    refuse(&store, id, AgentTool::Change, "a", now);
    assert_eq!(rows(&store, "agent_log"), 10_000);
    assert_eq!(ids(&store)[..2], [open, first_search]);
    seen();
    log(&store, id, AgentTool::Read, now, entry("a", &[thread]));
    assert_eq!(rows(&store, "agent_log"), 10_000);
    assert_eq!(ids(&store)[0], open, "its Undo is still offered");
    assert_ne!(ids(&store)[1], first_search);
    // The conversations of a dropped entry go with it.
    assert_eq!(rows(&store, "agent_log_threads"), 3);

    // A folded refusal adds no entry and drops none.
    let oldest = ids(&store);
    refuse(&store, id, AgentTool::Change, "a", now + 1);
    assert_eq!(ids(&store), oldest);
    // When its Undo has ended, the change goes like the others.
    seen();
    log(&store, id, AgentTool::Read, now + 2, entry("a", &[]));
    assert_ne!(ids(&store)[0], open);
    assert_eq!(rows(&store, "agent_log"), 10_000);
}

#[test]
fn a_full_list_of_changes_that_can_be_undone_never_drops_the_entry_just_written() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    let thread = ingest_one(
        &store,
        mail(1, "ada@client.example", "Invoice for November"),
    );
    // 10,000 changes, each with its Undo still offered.
    store
        .write(|tx| {
            let sql = "WITH RECURSIVE n(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM n WHERE n < ?2)
                 INSERT INTO agent_log (call_id, at, agent_id, agent_name, account_id, tool,
                   change, undo_token)
                 SELECT 0, ?3, ?1, 'Claude Code', 'a', 'change', '{\"type\":\"archive\"}',
                   'undo-' || n FROM n";
            crate::store::run(tx, sql, rusqlite::params![id, ENTRIES, NOW]).map(drop)
        })
        .expect("fills");
    let oldest = |store: &Store| -> i64 {
        store
            .read(|c| Ok(c.query_row("SELECT MIN(id) FROM agent_log", [], |row| row.get(0))?))
            .expect("reads the oldest")
    };
    let first = oldest(&store);
    // The user has seen them, and sees each entry that follows before the
    // next: only then may it make room.
    let seen = || store.agents_reviewed().expect("notes the look");
    seen();

    // A search is listed, and its answer may leave.
    let search = NewAgentLogEntry {
        query: Some("invoice".into()),
        ..entry("a", &[thread])
    };
    let call = log(&store, id, AgentTool::Search, NOW + 1, search);
    let result = AgentLogResult {
        account_id: "a".into(),
        returned: 1,
        replaced: 0,
    };
    store
        .finish_agent_log(call, &[result])
        .expect("the entry is there");
    let newest = page(&store, None, 1);
    assert_eq!((newest[0].id, newest[0].returned), (call, Some(1)));
    assert_eq!(subjects(&newest[0]), ["Invoice for November"]);

    // So is an agent's undo.
    seen();
    let undo = log(&store, id, AgentTool::Undo, NOW + 2, entry("a", &[thread]));
    let newest = page(&store, None, 1);
    assert_eq!((newest[0].id, newest[0].tool), (undo, AgentTool::Undo));

    // A refusal is listed, and the next of its kind is counted on it.
    seen();
    refuse(&store, id, AgentTool::Change, "a", NOW + 3);
    refuse(&store, id, AgentTool::Change, "a", NOW + 4);
    let newest = page(&store, None, 1);
    assert_eq!(newest[0].refusal.as_deref(), Some(NOT_ALLOWED));
    assert_eq!((newest[0].times, newest[0].at), (2, NOW + 3));

    // Each made room for the next, and no change went for any of them.
    assert_eq!(rows(&store, "agent_log"), ENTRIES + 1);
    assert_eq!(oldest(&store), first);
    let changes = rows(&store, "agent_log WHERE undo_token IS NOT NULL");
    assert_eq!(changes, ENTRIES);
}

/// A message in "a" that an agent may find and read: noted as not letting
/// anyone in.
fn readable(store: &Store, uid: u32, subject: &str) -> ThreadId {
    let id = ingest_one(store, mail(uid, "ada@client.example", subject));
    let read = store.thread(id).expect("has the conversation");
    store
        .note_letting_in(&[crate::LookedAt::new(&read, false, |_| false)])
        .expect("notes it");
    id
}

fn stopped_for_review() -> AgentRefused {
    AgentRefused::Stopped(AgentStop::Review)
}

/// An entry that is new since the list was last opened stays: an agent that
/// reads and then searches for nothing, as often as its limits allow, drops
/// no read before the list is opened again. Opening it counts every entry up
/// to then as seen, the read as well, whatever part of the list was shown,
/// and from then on the read may make room.
#[test]
fn what_is_new_since_the_list_was_opened_stays_until_it_is_opened_again() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    allow(&store, id, "a", AgentLevel::Read);
    let thread = readable(&store, 1, "Invoice for November");
    let mark = store.mailbox_mark().expect("has a mark");
    let read = |now| {
        store
            .agent_read(id, &mark, thread, None, now)
            .expect("answers")
    };
    let nothing = AgentSearch::default();
    let search = |now| {
        store
            .agent_search(id, &mark, &nothing, now)
            .expect("searches")
    };
    let listed_reads = || rows(&store, "agent_log WHERE tool = 'read' AND refusal IS NULL");

    let AgentReading::Read(first) = read(NOW) else {
        panic!("the read is refused");
    };
    // 11 seconds apart, so that 10 minutes never hold more than 60.
    let at = |n: i64| NOW + n * 11_000;
    for n in 1..=ENTRIES {
        let AgentSearched::Found(_) = search(at(n)) else {
            panic!("search {n} is refused");
        };
    }
    assert_eq!(rows(&store, "agent_log"), ENTRIES + 1);
    assert_eq!(listed_reads(), 1, "the read is still listed");
    assert_eq!(store.agent_log_call(first.call).expect("reads").len(), 1);

    // More than the list keeps is new: the agent waits for the user.
    let later = at(ENTRIES + 1);
    let AgentSearched::Refused(refused) = search(later) else {
        panic!("one more search is accepted");
    };
    assert_eq!(refused.why, stopped_for_review());
    let AgentReading::Refused(refused) = read(later) else {
        panic!("one more read is accepted");
    };
    assert_eq!(refused.why, stopped_for_review());
    assert_eq!(rows(&store, "agent_log"), ENTRIES + 1, "nothing was listed");
    assert_eq!(listed_reads(), 1);

    // The list was opened. The agent works again, and what it held may go.
    store.agents_reviewed().expect("notes the look");
    let AgentSearched::Found(_) = search(later) else {
        panic!("still refused after the look");
    };
    assert_eq!(rows(&store, "agent_log"), ENTRIES);
    assert_eq!(listed_reads(), 0, "the oldest entry made room");
}

#[test]
fn more_new_entries_than_the_list_keeps_stop_every_agent_until_the_list_is_opened() {
    use AgentTool::{Change, ChangeDraft, Read, Search, Undo, WriteDraft};
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    let (other, _) = added(&store, "Codex");
    let stop = |agent, tool| store.agent_stop(agent, tool, 1, NOW + DAY).expect("asks");
    fill(&store, id, ENTRIES);
    for tool in [Search, Read, Change, Undo, WriteDraft, ChangeDraft] {
        assert_eq!(stop(id, tool), None, "{tool:?}: as many as it keeps");
    }

    log(&store, id, Read, NOW + DAY, entry("a", &[]));
    assert_eq!(rows(&store, "agent_log"), ENTRIES + 1, "none was dropped");
    for tool in [Search, Read, Change, WriteDraft, ChangeDraft] {
        assert_eq!(stop(id, tool), Some(AgentStop::Review), "{tool:?}");
        // The list is one for all agents, and so is the wait.
        assert_eq!(stop(other, tool), Some(AgentStop::Review), "{tool:?}");
        let counted = store.count_agent_work(id, tool, 1, NOW + DAY);
        assert_eq!(counted.expect("answers"), Some(AgentStop::Review));
    }
    let counts = store.agent_counts(id, NOW + DAY).expect("counts");
    assert_eq!(
        counts,
        AgentCounts::default(),
        "a refused call counts nothing"
    );
    // What an agent changed it can always take back.
    assert_eq!(stop(id, Undo), None);

    // Only the user's look ends it, not time.
    assert_eq!(
        store.agent_stop(id, Read, 1, NOW + 30 * DAY).expect("asks"),
        Some(AgentStop::Review)
    );
    store.agents_reviewed().expect("notes the look");
    for tool in [Search, Read, Change, WriteDraft, ChangeDraft] {
        assert_eq!(stop(id, tool), None, "{tool:?}");
        assert_eq!(stop(other, tool), None, "{tool:?}");
    }
    // The next entry drops what was seen, down to what the list keeps.
    log(&store, id, Read, NOW + DAY, entry("a", &[]));
    assert_eq!(rows(&store, "agent_log"), ENTRIES);
}

/// While the agents wait for the list to be opened, none of its new entries
/// may go, so a refusal must not add one each time: an agent that asks again
/// for 30 days adds no row. Each refusal is counted on the newest entry of
/// its kind, whatever its age, so the list grows by one row for each kind.
#[test]
fn refusals_add_no_rows_while_the_agents_wait_for_the_list_to_be_opened() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    let (other, _) = added(&store, "Codex");
    add_account(&store, "b", OTHER, MailProvider::Custom);
    fill(&store, id, ENTRIES + 1);
    assert!(store.agents_wait_for_review().expect("asks"));
    let rows_now = || rows(&store, "agent_log");
    let start = NOW + DAY;

    // The first of its kind is a row.
    refuse(&store, id, AgentTool::Search, "a", start);
    assert_eq!(rows_now(), ENTRIES + 2);
    // 11 minutes apart, so that no two fall in the same 10 minutes.
    let retries = 30 * DAY / (11 * MINUTE);
    for n in 1..=retries {
        refuse(&store, id, AgentTool::Search, "a", start + n * 11 * MINUTE);
    }
    assert_eq!(rows_now(), ENTRIES + 2, "30 days of retries add no row");
    let newest = page(&store, None, 1);
    assert_eq!(newest[0].refusal.as_deref(), Some(NOT_ALLOWED));
    assert_eq!(i64::from(newest[0].times), retries + 1, "each is counted");
    assert_eq!(newest[0].at, start, "from the first of them");

    // Another tool, account, reason or agent is another kind: one row each.
    let end = start + 31 * DAY;
    let no_account = |agent, reason: &str, now| {
        let listed = store.log_agent_refusal(agent, AgentTool::Search, None, reason, now);
        listed.expect("writes the refusal");
    };
    for now in [end, end + DAY, end + 2 * DAY] {
        refuse(&store, id, AgentTool::Read, "a", now);
        refuse(&store, id, AgentTool::Search, "b", now);
        no_account(id, NOT_ALLOWED, now);
        no_account(id, "Another reason.", now);
        refuse(&store, other, AgentTool::Search, "a", now);
        // And the first kind still has its row, a month old.
        refuse(&store, id, AgentTool::Search, "a", now);
    }
    assert_eq!(rows_now(), ENTRIES + 2 + 5);

    // Once the list was opened, refusals of one kind share an entry for 10
    // minutes again, and what was seen makes room.
    store.agents_reviewed().expect("notes the look");
    let after = end + 3 * DAY;
    refuse(&store, id, AgentTool::Search, "a", after);
    refuse(&store, id, AgentTool::Search, "a", after + MINUTE);
    refuse(&store, id, AgentTool::Search, "a", after + 11 * MINUTE);
    assert_eq!(rows_now(), ENTRIES);
    let newest = page(&store, None, 2);
    assert_eq!((newest[0].times, newest[0].at), (1, after + 11 * MINUTE));
    assert_eq!((newest[1].times, newest[1].at), (2, after));
}

/// Each entry finds the oldest that may go by the list's own order, and
/// whether too many are new by walking at most that many numbers.
#[test]
fn the_list_is_trimmed_and_measured_by_its_own_order() {
    let store = store();
    let plan = |sql: &str| -> String {
        store
            .read(|c| {
                let sql = format!("EXPLAIN QUERY PLAN {sql}");
                let rows: Vec<String> = crate::store::collect(c, &sql, [], |row| Ok(row.get(3)?))?;
                Ok(rows.join("\n"))
            })
            .expect("plans")
    };
    for sql in [
        crate::store::agents::log::OLDEST_SEEN,
        crate::store::agents::limits::UNSEEN,
    ] {
        let sql = sql.replace("?1", "1").replace("?2", "2").replace("?3", "3");
        let plan = plan(&sql);
        let by_number = "SEARCH agent_log USING INTEGER PRIMARY KEY (rowid";
        assert!(plan.contains(by_number), "{plan}");
        // Only the count of all entries reads them all, and from an index.
        let whole = plan
            .lines()
            .filter(|line| line.starts_with("SCAN agent_log"));
        let whole: Vec<&str> = whole.collect();
        assert!(
            whole.iter().all(|line| line.contains("COVERING INDEX")) && whole.len() <= 1,
            "{plan}"
        );
        assert!(!plan.contains("TEMP B-TREE"), "{plan}");
    }
}

#[test]
fn an_undone_change_says_who_undid_it_and_for_how_many() {
    let store = store();
    add_account(&store, "b", OTHER, MailProvider::Custom);
    let (id, _) = added(&store, "Claude Code");
    let both = |token: &str| {
        let change = |account: &str| NewAgentLogEntry {
            change: Some(ThreadAction::MarkRead),
            undo_token: Some(token.into()),
            ..entry(account, &[])
        };
        store
            .log_agent_call(id, AgentTool::Change, NOW, &[change("a"), change("b")])
            .expect("writes");
    };
    both("undo-1");
    both("undo-2");
    let counts = [("a".to_owned(), 9), ("b".to_owned(), 0)];
    store
        .agent_change_undone("undo-1", Some(id), NOW + MINUTE, &counts)
        .expect("notes");
    store
        .agent_change_undone("undo-2", None, NOW + 2 * MINUTE, &counts[..1])
        .expect("notes");

    let undone = |token: &str, account: &str| {
        let entries = all(&store);
        let found = entries.into_iter().find(|entry| {
            entry.undo_token.as_deref() == Some(token)
                && entry.account_id.as_deref() == Some(account)
        });
        found.expect("is listed").undone
    };
    let by_agent = |count| {
        Some(AgentUndone {
            at: NOW + MINUTE,
            by: Some("Claude Code".into()),
            count,
            by_agent: count,
        })
    };
    assert_eq!(undone("undo-1", "a"), by_agent(9));
    assert_eq!(undone("undo-1", "b"), by_agent(0));
    let by_the_user = AgentUndone {
        at: NOW + 2 * MINUTE,
        by: None,
        count: 9,
        by_agent: 0,
    };
    assert_eq!(undone("undo-2", "a"), Some(by_the_user));
    assert_eq!(undone("undo-2", "b"), None);

    let unknown = store.agent_change_undone("undo-3", None, NOW, &counts);
    assert_eq!(code(unknown), "not_found");
    let gone = store.agent_change_undone("undo-2", Some(id + 1), NOW, &counts);
    assert_eq!(code(gone), "not_found");
}

#[test]
fn clearing_the_list_leaves_nothing_of_it_and_resets_no_limit() {
    let (_folder, path, store) = on_file();
    let (id, _) = added(&store, "Claude Code");
    let thread = ingest_one(&store, mail(1, "ada@client.example", "Quarterly zeppelin"));
    for n in 0..300 {
        let search = NewAgentLogEntry {
            query: Some(format!("marzipan {n}")),
            ..entry("a", &[thread])
        };
        log(&store, id, AgentTool::Search, NOW + n, search);
    }
    refuse(&store, id, AgentTool::Change, "a", NOW);
    for n in 0..60 {
        let counted = store.count_agent_work(id, AgentTool::Search, 1, NOW + n);
        assert_eq!(counted.expect("counts"), None);
    }
    let counted = store.count_agent_work(id, AgentTool::Change, 50, NOW);
    assert_eq!(counted.expect("counts"), None);
    let before = store.agent_counts(id, NOW + MINUTE).expect("reads");

    store.clear_agent_log().expect("clears");
    assert!(all(&store).is_empty());
    for table in ["agent_log", "agent_log_threads"] {
        assert_eq!(rows(&store, table), 0, "{table}");
    }
    assert_eq!(store.agent_counts(id, NOW + MINUTE).expect("reads"), before);
    assert_eq!((before.searches, before.changes_since_review), (60, 50));
    let stopped = store.count_agent_work(id, AgentTool::Search, 1, NOW + MINUTE);
    assert!(stopped.expect("counts").is_some(), "the limit still holds");
    // A later entry never gets the id of a cleared one.
    let later = log(&store, id, AgentTool::Read, NOW, entry("a", &[]));
    assert!(later > 301);
    store.clear_agent_log().expect("clears");

    let file = file_after_closing(&store, &path);
    assert!(!contains(&file, b"marzipan"), "no search stays");
    assert!(!contains(&file, NOT_ALLOWED.as_bytes()));
    assert!(contains(&file, b"zeppelin"), "the mail itself stays");
}

#[test]
fn removing_an_account_deletes_its_entries() {
    let (_folder, path, store) = on_file();
    add_account(&store, "b", OTHER, MailProvider::Custom);
    let (id, _) = added(&store, "Claude Code");
    let kept = ingest_one(
        &store,
        mail(1, "ada@client.example", "Invoice for November"),
    );
    let entries = [
        NewAgentLogEntry {
            query: Some("invoice".into()),
            ..entry("a", &[kept])
        },
        NewAgentLogEntry {
            query: Some("marzipan".into()),
            ..entry("b", &[])
        },
    ];
    store
        .log_agent_call(id, AgentTool::Search, NOW, &entries)
        .expect("writes");
    refuse(&store, id, AgentTool::Change, "b", NOW);
    store
        .count_agent_work(id, AgentTool::Search, 1, NOW)
        .expect("counts");

    store.remove_account("b").expect("removes");
    let listed = all(&store);
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(listed[0].account_id.as_deref(), Some("a"));
    assert_eq!(subjects(&listed[0]), ["Invoice for November"]);
    // What the agent did there still counts towards its limits.
    assert_eq!(store.agent_counts(id, NOW).expect("reads").searches, 1);

    let file = file_after_closing(&store, &path);
    assert!(!contains(&file, b"marzipan"));
    assert!(!contains(&file, NOT_ALLOWED.as_bytes()));
}

#[test]
fn removing_an_agent_keeps_its_entries_with_its_name_as_text() {
    let store = store();
    let (id, _) = added(&store, "Harbourmaster");
    let thread = ingest_one(
        &store,
        mail(1, "ada@client.example", "Invoice for November"),
    );
    log(&store, id, AgentTool::Read, NOW, entry("a", &[thread]));
    refuse(&store, id, AgentTool::Change, "a", NOW);
    store.remove_agent(id).expect("removes");

    let listed = all(&store);
    assert_eq!(listed.len(), 2);
    for entry in &listed {
        assert_eq!(
            (entry.agent_id, entry.agent_name.as_str()),
            (id, "Harbourmaster")
        );
    }
    assert_eq!(subjects(&listed[1]), ["Invoice for November"]);
    // An agent of the same name is another one, and its refusals are its own.
    let (new, _) = added(&store, "Harbourmaster");
    assert_ne!(new, id);
    refuse(&store, new, AgentTool::Change, "a", NOW);
    assert_eq!(all(&store).len(), 3);
    // Nothing new can be listed for an agent that is gone.
    let gone = store.log_agent_call(id, AgentTool::Read, NOW, &[entry("a", &[])]);
    assert_eq!(code(gone), "not_found");
    let gone = store.log_agent_refusal(id, AgentTool::Read, Some("a"), NOT_ALLOWED, NOW);
    assert_eq!(code(gone), "not_found");
}

#[test]
fn an_entry_keeps_the_subject_of_a_conversation_that_is_gone() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    let thread = ingest_one(
        &store,
        mail(1, "ada@client.example", "Invoice for November"),
    );
    log(&store, id, AgentTool::Read, NOW, entry("a", &[thread]));
    act(&store, thread, ThreadAction::Delete);
    store
        .apply(&[thread], &ThreadAction::DeleteForever, NOW)
        .expect("deletes for good");
    assert!(store.thread(thread).is_err(), "is gone");
    let listed = all(&store);
    assert_eq!(subjects(&listed[0]), ["Invoice for November"]);
    assert_eq!(listed[0].threads[0].thread_id, thread);
}

#[test]
fn an_entry_is_refused_for_what_is_not_there() {
    let store = store();
    add_account(&store, "b", OTHER, MailProvider::Custom);
    let (id, _) = added(&store, "Claude Code");
    let thread = ingest_one(
        &store,
        mail(1, "ada@client.example", "Invoice for November"),
    );
    let write = |entry| store.log_agent_call(id, AgentTool::Read, NOW, &[entry]);
    assert_eq!(code(write(entry("nobody", &[]))), "not_found");
    assert_eq!(code(write(entry("a", &[thread + 1]))), "not_found");
    assert_eq!(
        code(write(entry("b", &[thread]))),
        "not_found",
        "another account's"
    );
    let refusal = store.log_agent_refusal(id, AgentTool::Read, Some("nobody"), NOT_ALLOWED, NOW);
    assert_eq!(code(refusal), "not_found");
    // All of a call is listed or none of it.
    let half = [entry("a", &[thread]), entry("b", &[thread])];
    let refused = store.log_agent_call(id, AgentTool::Search, NOW, &half);
    assert_eq!(code(refused), "not_found");
    assert!(all(&store).is_empty());
    assert_eq!(rows(&store, "agent_log_threads"), 0);
}

#[test]
fn erasing_everything_leaves_no_entry() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    let thread = ingest_one(
        &store,
        mail(1, "ada@client.example", "Invoice for November"),
    );
    log(&store, id, AgentTool::Read, NOW, entry("a", &[thread]));
    refuse(&store, id, AgentTool::Change, "a", NOW);
    store.erase_all(&[]).expect("erases");
    assert!(all(&store).is_empty());
    for table in ["agent_log", "agent_log_threads"] {
        assert_eq!(rows(&store, table), 0, "{table}");
    }
}

#[test]
fn a_database_from_before_the_list_gets_an_empty_one_and_keeps_its_agents() {
    let folder = tempfile::tempdir().expect("temp folder");
    let path = folder.path().join("mail.db");
    let connection = rusqlite::Connection::open(&path).expect("opens");
    for migration in &crate::store::MIGRATIONS[..9] {
        connection.execute_batch(migration).expect("migrates");
    }
    connection
        .execute_batch(
            "PRAGMA user_version = 9;
             INSERT INTO agents (name, key_hash, created_at) VALUES ('Claude Code', x'00', 1);",
        )
        .expect("sets");
    drop(connection);
    let store = Store::open_unencrypted(&path).expect("upgrades");
    assert!(all(&store).is_empty());
    let agents = store.agents().expect("lists");
    assert_eq!(agents.len(), 1);
    assert_eq!(
        store.agent_counts(agents[0].id, NOW).expect("reads"),
        AgentCounts::default()
    );
}

/// What the mail window says agents did since the person last opened the list.
#[test]
fn what_agents_did_since_the_list_was_opened_is_counted_in_conversations() {
    let store = store();
    let (claude, _) = added(&store, "Claude Code");
    let (codex, _) = added(&store, "Codex");
    let first = ingest_one(&store, mail(1, "ada@client.example", "Invoice"));
    let second = ingest_one(&store, mail(2, "bo@client.example", "Lunch"));
    let news = |store: &Store| store.agent_news().expect("counts");
    assert_eq!(news(&store), AgentNews::default());

    // A search and a refusal are listed, and are neither a read nor a change.
    let search = entry("a", &[first, second]);
    log(&store, claude, AgentTool::Search, NOW, search);
    refuse(&store, claude, AgentTool::Read, "a", NOW);
    assert_eq!(news(&store), AgentNews::default());

    // A read whose answer never left handed nothing over: it is no read.
    let handed = |call: i64| {
        let result = AgentLogResult {
            account_id: "a".into(),
            returned: 1,
            replaced: 0,
        };
        store.finish_agent_log(call, &[result]).expect("adds");
    };
    let unanswered = entry("a", &[second]);
    log(&store, claude, AgentTool::Read, NOW, unanswered);
    assert_eq!(news(&store), AgentNews::default());

    // A long conversation is read in parts: it is still one conversation.
    for part in 0..2 {
        let read = entry("a", &[first]);
        handed(log(&store, claude, AgentTool::Read, NOW + part, read));
    }
    change(&store, claude, NOW + 2, second, "t1");
    let one = AgentNews {
        agents: 1,
        name: Some("Claude Code".into()),
        read: 1,
        changed: 1,
    };
    assert_eq!(news(&store), one);

    let read = entry("a", &[second]);
    handed(log(&store, codex, AgentTool::Read, NOW + 3, read));
    let two = AgentNews {
        agents: 2,
        name: None,
        read: 2,
        changed: 1,
    };
    assert_eq!(news(&store), two);

    // Removed, an agent has still done what it did.
    store.remove_agent(codex).expect("removes");
    assert_eq!(news(&store), two);

    store.agents_reviewed().expect("notes the look");
    assert_eq!(news(&store), AgentNews::default());
    store
        .agents_reviewed()
        .expect("a second look changes nothing");

    change(&store, claude, NOW + 4, first, "t2");
    let after = AgentNews {
        agents: 1,
        name: Some("Claude Code".into()),
        read: 0,
        changed: 1,
    };
    assert_eq!(news(&store), after);

    // An empty list has nothing to review, and a look at it is still a look.
    store.clear_agent_log().expect("clears");
    assert_eq!(news(&store), AgentNews::default());
    store.agents_reviewed().expect("notes the look");
    change(&store, claude, NOW + 5, first, "t3");
    assert_eq!(news(&store), after);
}
