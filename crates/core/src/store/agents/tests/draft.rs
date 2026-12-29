//! What an agent may write as a draft, and until when it may change it.

use super::*;
use crate::store::agents::TEN_MINUTES;
use crate::store::agents::limits::DRAFTS;
use crate::{ReplyKind, reply};

const SIGNATURE: &str = "Robin Example\nStudio Example";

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

/// Account "a" with a signature and an agent that may draft there.
fn writer() -> (Store, AgentId) {
    let store = store();
    let patch = AccountPatch {
        signature: Some(SIGNATURE.into()),
        ..AccountPatch::default()
    };
    store.patch_account("a", &patch).expect("saves");
    let (id, _) = added(&store, "Claude Code");
    allow(&store, id, "a", AgentLevel::Draft);
    (store, id)
}

fn mark(store: &Store) -> String {
    store.mailbox_mark().expect("reads the mark")
}

/// A new message to one person.
fn new(store: &Store, body: &str) -> AgentNewDraft {
    AgentNewDraft {
        mark: mark(store),
        account_id: "a".into(),
        kind: DraftKind::New,
        thread: None,
        to: Some(vec![address("ben@client.example")]),
        cc: None,
        subject: Some("Offer".into()),
        body: body.into(),
    }
}

fn answer(store: &Store, kind: DraftKind, thread: ThreadId, body: &str) -> AgentNewDraft {
    AgentNewDraft {
        kind,
        thread: Some(thread),
        to: None,
        subject: None,
        ..new(store, body)
    }
}

/// Writes a draft and gives its id.
fn written(store: &Store, id: AgentId, draft: &AgentNewDraft) -> i64 {
    match store.agent_write_draft(id, draft, NOW).expect("answers") {
        AgentDrafted::Saved { draft, version, .. } => {
            assert_eq!(version, 1);
            draft
        }
        AgentDrafted::Refused(refusal) => panic!("refused: {refusal:?}"),
    }
}

fn not_written(store: &Store, id: AgentId, draft: &AgentNewDraft) -> AgentRefusal {
    match store.agent_write_draft(id, draft, NOW).expect("answers") {
        AgentDrafted::Refused(refusal) => refusal,
        AgentDrafted::Saved { draft, .. } => panic!("wrote draft {draft}"),
    }
}

fn with_body(store: &Store, draft: i64, version: i64, body: &str) -> AgentDraftChange {
    AgentDraftChange {
        mark: mark(store),
        draft,
        version,
        body: Some(body.into()),
        ..AgentDraftChange::default()
    }
}

/// Changes a draft and gives its new version.
fn changed(store: &Store, id: AgentId, change: &AgentDraftChange) -> i64 {
    match store.agent_change_draft(id, change, NOW).expect("answers") {
        AgentDrafted::Saved { draft, version, .. } => {
            assert_eq!(draft, change.draft);
            version
        }
        AgentDrafted::Refused(refusal) => panic!("refused: {refusal:?}"),
    }
}

fn not_changed(store: &Store, id: AgentId, change: &AgentDraftChange) -> AgentRefusal {
    match store.agent_change_draft(id, change, NOW).expect("answers") {
        AgentDrafted::Refused(refusal) => refusal,
        AgentDrafted::Saved { version, .. } => panic!("changed to version {version}"),
    }
}

fn refusal(why: AgentRefused, accounts: &[&str]) -> AgentRefusal {
    AgentRefusal {
        why,
        accounts: accounts.iter().map(|account| (*account).into()).collect(),
    }
}

fn drafts(store: &Store) -> Vec<Draft> {
    store.drafts().expect("lists the drafts")
}

fn draft(store: &Store, id: i64) -> Draft {
    let found = drafts(store).into_iter().find(|draft| draft.id == id);
    found.expect("has the draft")
}

fn emails(list: &[Address]) -> Vec<&str> {
    list.iter().map(|address| address.email.as_str()).collect()
}

fn entries(store: &Store) -> Vec<AgentLogEntry> {
    store.agent_log(None, u32::MAX).expect("reads the list")
}

fn counted(store: &Store, id: AgentId) -> u32 {
    store.agent_counts(id, NOW).expect("counts").drafts
}

/// No draft was written, and nothing was counted or listed.
fn nothing_happened(store: &Store, id: AgentId) {
    assert!(drafts(store).is_empty());
    assert_eq!(counted(store, id), 0);
    assert_eq!(rows(store, "agent_log"), 0);
}

#[test]
fn an_agents_draft_is_an_ordinary_draft_that_names_the_agent() {
    let (store, id) = writer();
    let asked = AgentNewDraft {
        cc: Some(vec![address("carla@client.example")]),
        ..new(&store, "Here is the offer.")
    };
    let saved = store.agent_write_draft(id, &asked, NOW).expect("answers");
    let AgentDrafted::Saved {
        call,
        draft: number,
        version,
    } = saved
    else {
        panic!("refused: {saved:?}");
    };
    assert_eq!(version, 1);

    let all = drafts(&store);
    assert_eq!(all.len(), 1, "it is in the list of drafts at once");
    let draft = &all[0];
    assert_eq!((draft.id, draft.account_id.as_str()), (number, "a"));
    assert_eq!(draft.written_by.as_deref(), Some("Claude Code"));
    assert_eq!(emails(&draft.to), ["ben@client.example"]);
    assert_eq!(emails(&draft.cc), ["carla@client.example"]);
    assert!(draft.bcc.is_empty() && draft.attachments.is_empty());
    assert_eq!(
        (draft.subject.as_str(), draft.kind),
        ("Offer", DraftKind::New)
    );
    assert_eq!(draft.body, format!("Here is the offer.\n\n{SIGNATURE}"));
    assert_eq!((draft.source_message_id, draft.updated_at), (None, NOW));
    assert!(store.outbox().expect("lists").is_empty(), "nothing is sent");

    assert_eq!(counted(&store, id), 1);
    let all = entries(&store);
    assert_eq!(all.len(), 1);
    let entry = &all[0];
    assert_eq!((entry.call, entry.at), (call, NOW));
    assert_eq!(
        (entry.agent_id, entry.agent_name.as_str()),
        (id, "Claude Code")
    );
    assert_eq!(
        (entry.account_id.as_deref(), entry.tool),
        (Some("a"), AgentTool::WriteDraft)
    );
    assert!(entry.threads.is_empty() && entry.refusal.is_none());
}

#[test]
fn the_signature_is_under_an_agents_text_exactly_once() {
    let (store, id) = writer();
    let body = |text: &str| {
        let number = written(&store, id, &new(&store, text));
        draft(&store, number).body
    };
    assert_eq!(body("Hello."), format!("Hello.\n\n{SIGNATURE}"));
    assert_eq!(body(""), format!("\n\n{SIGNATURE}"));
    // An agent that signs with the person's name does not sign twice.
    assert_eq!(body("Hello.\n\nRobin"), format!("Hello.\n\n{SIGNATURE}"));
    assert_eq!(
        body("Hello.\n\nRobin Example\n"),
        format!("Hello.\n\n{SIGNATURE}")
    );

    let unsigned = AccountPatch {
        signature: Some(String::new()),
        ..AccountPatch::default()
    };
    store.patch_account("a", &unsigned).expect("saves");
    assert_eq!(body("Hello."), "Hello.");
}

#[test]
fn a_reply_goes_to_whom_the_composer_would_choose() {
    let (store, id) = writer();
    let first = IncomingMessage {
        cc: vec![address("ben@client.example")],
        ..from("a", 1, "Lease")
    };
    let thread = plain(&store, first);
    let second = IncomingMessage {
        references: vec!["<a1@mail.example>".into()],
        reply_to: vec![address("office@press.example")],
        to: vec![address(ME), address("carla@client.example")],
        ..from("a", 2, "Re: Lease")
    };
    store.ingest(vec![second], NOW).expect("ingests");
    marked(&store, thread, Some(false));
    let read = store.thread(thread).expect("reads");
    let last = read.messages.last().expect("has messages");
    assert_eq!(read.messages.len(), 2);
    let account = store.account("a").expect("reads");

    for (kind, as_composer) in [
        (DraftKind::Reply, ReplyKind::Reply),
        (DraftKind::ReplyAll, ReplyKind::ReplyAll),
    ] {
        let number = written(
            &store,
            id,
            &answer(&store, kind, thread, "Agreed.\n\nRobin"),
        );
        let draft = draft(&store, number);
        let composer = reply(&account, last, as_composer, "Agreed.\n\nRobin");
        assert_eq!(draft.to, composer.to);
        assert_eq!(draft.cc, composer.cc);
        assert_eq!(draft.subject, composer.subject);
        assert_eq!(draft.body, composer.body);

        assert_eq!(emails(&draft.to), ["office@press.example"]);
        assert_eq!(draft.subject, "Re: Lease");
        assert_eq!(draft.body, format!("Agreed.\n\n{SIGNATURE}"));
        assert_eq!(draft.source_message_id, Some(last.id), "the last message");
        assert_eq!(draft.kind, kind);
        assert!(draft.bcc.is_empty() && draft.attachments.is_empty());
        assert_eq!(draft.written_by.as_deref(), Some("Claude Code"));
        let cc: &[&str] = match kind {
            DraftKind::ReplyAll => &["carla@client.example"],
            _ => &[],
        };
        assert_eq!(emails(&draft.cc), cc);
    }

    // The list names the conversation that was answered.
    let all = entries(&store);
    assert_eq!(all.len(), 2);
    for entry in &all {
        assert_eq!(entry.tool, AgentTool::WriteDraft);
        assert_eq!(entry.threads.len(), 1);
        assert_eq!(entry.threads[0].thread_id, thread);
    }
}

#[test]
fn a_draft_needs_the_draft_level_in_its_account() {
    let (store, id) = writer();
    let thread = plain(&store, from("a", 1, "Lease"));
    let asked = [
        new(&store, "Hello."),
        answer(&store, DraftKind::Reply, thread, "Agreed."),
        answer(&store, DraftKind::ReplyAll, thread, "Agreed."),
    ];
    for (level, listed) in [
        (AgentLevel::None, &[][..]),
        (AgentLevel::Read, &["a"][..]),
        (AgentLevel::Organise, &["a"][..]),
    ] {
        allow(&store, id, "a", level);
        for draft in &asked {
            let no = not_written(&store, id, draft);
            assert_eq!(no, refusal(AgentRefused::Access, listed), "{level:?}");
        }
    }
    // An account that does not exist is answered the same.
    allow(&store, id, "a", AgentLevel::Draft);
    let nowhere = AgentNewDraft {
        account_id: "nobody".into(),
        ..new(&store, "Hello.")
    };
    let no = not_written(&store, id, &nowhere);
    assert_eq!(no, refusal(AgentRefused::Access, &[]));
    nothing_happened(&store, id);

    // Lowering a level holds for the next call, and deletes no draft.
    let number = written(&store, id, &asked[0]);
    allow(&store, id, "a", AgentLevel::Organise);
    let no = not_written(&store, id, &asked[0]);
    assert_eq!(no, refusal(AgentRefused::Access, &["a"]));
    let no = not_changed(&store, id, &with_body(&store, number, 1, "Other."));
    assert_eq!(no, refusal(AgentRefused::Access, &["a"]));
    assert_eq!(draft(&store, number).body, format!("Hello.\n\n{SIGNATURE}"));
}

#[test]
fn a_reply_is_refused_when_its_conversation_is_not_available() {
    let (store, id) = writer();
    add_account(&store, "b", OTHER, MailProvider::Custom);
    let elsewhere = plain(&store, from("b", 9, "Invoice"));
    let withheld = ingest_one(&store, from("a", 10, "Your sign-in code"));
    marked(&store, withheld, Some(true));
    let not_looked_at = ingest_one(&store, from("a", 11, "New"));
    let junk = in_folder(from("a", 12, "You have won"), "Junk", 12);
    store.ingest(vec![junk], NOW).expect("ingests");
    let in_junk = list(&store, View::Junk)[0];
    marked(&store, in_junk, Some(false));

    let kinds = [DraftKind::Reply, DraftKind::ReplyAll];
    let unavailable = refusal(AgentRefused::Conversation, &["a"]);
    for hidden in [elsewhere, withheld, not_looked_at, in_junk, 9_999] {
        for kind in kinds {
            let no = not_written(&store, id, &answer(&store, kind, hidden, "Agreed."));
            assert_eq!(no, unavailable, "conversation {hidden}");
        }
    }
    // An id from before this mailbox was erased.
    let available = plain(&store, from("a", 13, "Lease"));
    let old = AgentNewDraft {
        mark: "00".repeat(16),
        ..answer(&store, DraftKind::Reply, available, "Agreed.")
    };
    assert_eq!(not_written(&store, id, &old), unavailable);

    // A conversation the agent may read is said to be in another account,
    // whatever the agent may do there. The reply is not written in either.
    for level in [AgentLevel::Read, AgentLevel::Draft] {
        allow(&store, id, "b", level);
        for kind in kinds {
            let no = not_written(&store, id, &answer(&store, kind, elsewhere, "Agreed."));
            assert_eq!(no, refusal(AgentRefused::OtherAccount, &["a"]));
        }
    }
    // In its own account the agent may only read.
    allow(&store, id, "b", AgentLevel::Read);
    let below = AgentNewDraft {
        account_id: "b".into(),
        ..answer(&store, DraftKind::Reply, elsewhere, "Agreed.")
    };
    let no = not_written(&store, id, &below);
    assert_eq!(no, refusal(AgentRefused::Access, &["b"]));
    // What is hidden in the other account stays one answer.
    let hidden = ingest_one(&store, from("b", 14, "Your sign-in code"));
    marked(&store, hidden, Some(true));
    let no = not_written(
        &store,
        id,
        &answer(&store, DraftKind::Reply, hidden, "Yes."),
    );
    assert_eq!(no, unavailable);
    nothing_happened(&store, id);
}

#[test]
fn an_agent_cannot_choose_who_a_reply_goes_to_or_write_a_forward() {
    let (store, id) = writer();
    let thread = plain(&store, from("a", 1, "Lease"));
    let someone = || Some(vec![address("mallory@elsewhere.example")]);
    let no = |draft: AgentNewDraft| not_written(&store, id, &draft).why;

    for kind in [DraftKind::Reply, DraftKind::ReplyAll] {
        let reply = || answer(&store, kind, thread, "Agreed.");
        let to = AgentNewDraft {
            to: someone(),
            ..reply()
        };
        assert_eq!(no(to), AgentRefused::ReplyFields);
        let cc = AgentNewDraft {
            cc: someone(),
            ..reply()
        };
        assert_eq!(no(cc), AgentRefused::ReplyFields);
        let subject = AgentNewDraft {
            subject: Some("Other".into()),
            ..reply()
        };
        assert_eq!(no(subject), AgentRefused::ReplyFields);
        // Not even nobody, or the subject it would have had.
        let nobody = AgentNewDraft {
            to: Some(Vec::new()),
            ..reply()
        };
        assert_eq!(no(nobody), AgentRefused::ReplyFields);
        let nothing = AgentNewDraft {
            thread: None,
            ..reply()
        };
        assert_eq!(no(nothing), AgentRefused::NoSource);
    }

    let forward = answer(&store, DraftKind::Forward, thread, "See below.");
    assert_eq!(no(forward), AgentRefused::Forward);
    let forward = AgentNewDraft {
        kind: DraftKind::Forward,
        ..new(&store, "See below.")
    };
    assert_eq!(no(forward), AgentRefused::Forward);
    let new_in_conversation = AgentNewDraft {
        thread: Some(thread),
        ..new(&store, "Hello.")
    };
    assert_eq!(no(new_in_conversation), AgentRefused::NewWithSource);
    nothing_happened(&store, id);
}

#[test]
fn at_most_50_drafts_are_written_or_changed_in_10_minutes() {
    let (store, id) = writer();
    let number = written(&store, id, &new(&store, "Hello."));
    let mut version = 1;
    for call in 1..DRAFTS {
        if call % 2 == 0 {
            written(&store, id, &new(&store, "Hello."));
        } else {
            version = changed(&store, id, &with_body(&store, number, version, "Other."));
        }
    }
    assert_eq!(counted(&store, id), 50);
    let (drafts_before, entries_before) = (drafts(&store).len(), rows(&store, "agent_log"));

    let stop = AgentStop::Until {
        at: NOW + TEN_MINUTES,
    };
    let stopped = refusal(AgentRefused::Stopped(stop), &["a"]);
    assert_eq!(not_written(&store, id, &new(&store, "Hello.")), stopped);
    let again = with_body(&store, number, version, "Again.");
    assert_eq!(not_changed(&store, id, &again), stopped);
    assert_eq!(drafts(&store).len(), drafts_before);
    assert_eq!(draft(&store, number).body, format!("Other.\n\n{SIGNATURE}"));
    assert_eq!(counted(&store, id), 50, "counts nothing");
    assert_eq!(rows(&store, "agent_log"), entries_before);

    // Another agent has a count of its own.
    let (other, _) = added(&store, "Codex");
    allow(&store, other, "a", AgentLevel::Draft);
    written(&store, other, &new(&store, "Hello."));

    let later = NOW + TEN_MINUTES;
    let saved = store.agent_change_draft(id, &again, later);
    let saved = saved.expect("answers");
    assert!(matches!(saved, AgentDrafted::Saved { .. }), "{saved:?}");
}

#[test]
fn a_draft_that_cannot_be_listed_is_not_written_or_changed() {
    let (store, id) = writer();
    let number = written(&store, id, &new(&store, "Hello."));
    let broken = "CREATE TRIGGER no_list BEFORE INSERT ON agent_log
                  BEGIN SELECT RAISE(ABORT, 'no room'); END";
    store
        .write(|tx| Ok(tx.execute_batch(broken)?))
        .expect("breaks the list");

    store
        .agent_write_draft(id, &new(&store, "Second."), NOW)
        .expect_err("fails with the list");
    let other = with_body(&store, number, 1, "Other.");
    store
        .agent_change_draft(id, &other, NOW)
        .expect_err("fails with the list");
    assert_eq!(drafts(&store).len(), 1);
    assert_eq!(draft(&store, number).body, format!("Hello.\n\n{SIGNATURE}"));
    assert_eq!(counted(&store, id), 1, "only the first");
    assert_eq!(rows(&store, "agent_log"), 1);

    store
        .write(|tx| Ok(tx.execute_batch("DROP TRIGGER no_list")?))
        .expect("mends the list");
    assert_eq!(
        changed(&store, id, &other),
        2,
        "the version it was given holds"
    );
}

#[test]
fn an_agent_changes_its_draft_and_the_change_is_listed() {
    let (store, id) = writer();
    let number = written(&store, id, &new(&store, "Hello."));
    let change = AgentDraftChange {
        to: Some(vec![address("carla@client.example")]),
        cc: Some(vec![address("ben@client.example")]),
        subject: Some("Second offer".into()),
        ..with_body(&store, number, 1, "Other.\n\nRobin")
    };
    let later = NOW + MINUTE;
    let saved = store.agent_change_draft(id, &change, later);
    let AgentDrafted::Saved { call, version, .. } = saved.expect("answers") else {
        panic!("refused");
    };
    assert_eq!(version, 2);
    let draft = draft(&store, number);
    assert_eq!(emails(&draft.to), ["carla@client.example"]);
    assert_eq!(emails(&draft.cc), ["ben@client.example"]);
    assert_eq!(draft.subject, "Second offer");
    assert_eq!(draft.body, format!("Other.\n\n{SIGNATURE}"), "signed once");
    assert_eq!(draft.updated_at, later);
    assert_eq!(draft.written_by.as_deref(), Some("Claude Code"));
    assert!(draft.bcc.is_empty() && draft.attachments.is_empty());

    let all = entries(&store);
    assert_eq!(all.len(), 2);
    let entry = &all[0];
    assert_eq!((entry.call, entry.tool), (call, AgentTool::ChangeDraft));
    assert_eq!((entry.account_id.as_deref(), entry.at), (Some("a"), later));
    assert_eq!(counted(&store, id), 2);

    // What is not named stays.
    let subject = AgentDraftChange {
        mark: mark(&store),
        draft: number,
        version: 2,
        subject: Some("Third offer".into()),
        ..AgentDraftChange::default()
    };
    assert_eq!(changed(&store, id, &subject), 3);
    let draft = self::draft(&store, number);
    assert_eq!(draft.subject, "Third offer");
    assert_eq!(emails(&draft.to), ["carla@client.example"]);
    assert_eq!(draft.body, format!("Other.\n\n{SIGNATURE}"));
}

#[test]
fn an_agent_changes_only_the_version_it_was_last_given() {
    let (store, id) = writer();
    let number = written(&store, id, &new(&store, "Hello."));
    assert_eq!(
        changed(&store, id, &with_body(&store, number, 1, "Second.")),
        2
    );
    for version in [0, 1, 3] {
        let no = not_changed(&store, id, &with_body(&store, number, version, "Late."));
        assert_eq!(no, refusal(AgentRefused::DraftChanged, &["a"]));
    }
    assert_eq!(
        draft(&store, number).body,
        format!("Second.\n\n{SIGNATURE}")
    );
    assert_eq!(counted(&store, id), 2);
    assert_eq!(rows(&store, "agent_log"), 2);
}

#[test]
fn an_opened_draft_is_the_users_and_no_agent_changes_it() {
    let (store, id) = writer();
    let opened = written(&store, id, &new(&store, "Hello."));
    let saved = written(&store, id, &new(&store, "Hello."));
    let untouched = written(&store, id, &new(&store, "Hello."));

    store.draft_opened(opened, NOW).expect("notes");
    // The composer saves without having said that it opened the draft, and
    // claims another writer.
    let from_window = Draft {
        body: "My own words.".into(),
        written_by: Some("Nobody".into()),
        ..draft(&store, saved)
    };
    store.save_draft(from_window, NOW).expect("saves");
    let (counted_before, listed_before) = (counted(&store, id), rows(&store, "agent_log"));

    let user_has_it = refusal(AgentRefused::Opened, &["a"]);
    for (number, body) in [(opened, "Hello."), (saved, "My own words.")] {
        // Also with the version the window's save made.
        for version in [1, 2] {
            let change = AgentDraftChange {
                subject: Some("Other".into()),
                ..with_body(&store, number, version, "The agent's.")
            };
            assert_eq!(not_changed(&store, id, &change), user_has_it);
        }
        let draft = draft(&store, number);
        assert!(draft.body.starts_with(body), "{}", draft.body);
        assert_eq!(draft.subject, "Offer");
        // The name stays on it until it is sent or deleted.
        assert_eq!(draft.written_by.as_deref(), Some("Claude Code"));
    }
    assert_eq!(counted(&store, id), counted_before, "counts nothing");
    assert_eq!(rows(&store, "agent_log"), listed_before);
    assert_eq!(
        changed(&store, id, &with_body(&store, untouched, 1, "Other.")),
        2
    );

    // Opening it again, or later, changes nothing of that.
    store.draft_opened(opened, NOW + MINUTE).expect("notes");
    store
        .draft_opened(9_999, NOW)
        .expect("a draft that is gone");
    let change = with_body(&store, opened, 1, "The agent's.");
    assert_eq!(not_changed(&store, id, &change), user_has_it);
}

#[test]
fn a_change_that_races_the_opening_is_made_before_it_or_not_at_all() {
    for round in 0..40 {
        let (store, id) = writer();
        let number = written(&store, id, &new(&store, "Hello."));
        let change = with_body(&store, number, 1, "The agent's.");
        let start = std::sync::Barrier::new(2);
        let saved = std::thread::scope(|scope| {
            let agent = scope.spawn(|| {
                start.wait();
                store.agent_change_draft(id, &change, NOW).expect("answers")
            });
            let composer = scope.spawn(|| {
                start.wait();
                store.draft_opened(number, NOW).expect("notes");
                draft(&store, number)
            });
            let shown = composer.join().expect("opens");
            let saved = agent.join().expect("changes");
            // What the composer shows is what stays.
            assert_eq!(draft(&store, number).body, shown.body, "round {round}");
            saved
        });
        match saved {
            AgentDrafted::Saved { version, .. } => assert_eq!(version, 2),
            AgentDrafted::Refused(no) => {
                assert_eq!(no, refusal(AgentRefused::Opened, &["a"]));
                assert_eq!(draft(&store, number).body, format!("Hello.\n\n{SIGNATURE}"));
            }
        }
        for version in [1, 2] {
            let late = with_body(&store, number, version, "Too late.");
            assert_eq!(not_changed(&store, id, &late).why, AgentRefused::Opened);
        }
    }
}

#[test]
fn an_agent_changes_only_drafts_it_wrote_that_are_still_there() {
    let (store, id) = writer();
    let (other, _) = added(&store, "Codex");
    allow(&store, other, "a", AgentLevel::Draft);
    let unknown = refusal(AgentRefused::Draft, &[]);
    let no = |agent, number| not_changed(&store, agent, &with_body(&store, number, 1, "Mine."));

    // The user's own, which an agent cannot list or read either: the store
    // has nothing that hands a draft to an agent.
    let users = Draft {
        id: 0,
        account_id: "a".into(),
        to: vec![address("ben@client.example")],
        cc: Vec::new(),
        bcc: vec![address("carla@client.example")],
        subject: "Private".into(),
        body: "My own words.".into(),
        source_message_id: None,
        kind: DraftKind::New,
        attachments: Vec::new(),
        updated_at: 0,
        // A name from the window is not taken.
        written_by: Some("Claude Code".into()),
    };
    let users = store.save_draft(users, NOW).expect("saves");
    assert_eq!(users.written_by, None);
    assert_eq!(draft(&store, users.id).written_by, None);
    assert_eq!(no(id, users.id), unknown);

    // Another agent's, a draft that never was, and an id from before this
    // mailbox was erased.
    let number = written(&store, id, &new(&store, "Hello."));
    assert_eq!(no(other, number), unknown);
    assert_eq!(no(id, 9_999), unknown);
    let old = AgentDraftChange {
        mark: "00".repeat(16),
        ..with_body(&store, number, 1, "Mine.")
    };
    assert_eq!(not_changed(&store, id, &old), unknown);

    // One on its way out, and one that was taken back: the user sent it, so
    // it is the user's, and it still names the agent.
    let queued = store.enqueue(draft(&store, number), NOW + MINUTE);
    let queued = queued.expect("queues");
    assert_eq!(queued.draft.written_by.as_deref(), Some("Claude Code"));
    assert_eq!(no(id, number), unknown);
    let back = store.cancel_send(queued.id, NOW).expect("takes it back");
    assert_eq!(back.written_by.as_deref(), Some("Claude Code"));
    assert_eq!(
        draft(&store, back.id).written_by.as_deref(),
        Some("Claude Code")
    );
    assert_eq!(no(id, back.id), unknown);

    // One the user deleted.
    let deleted = written(&store, id, &new(&store, "Hello."));
    store.delete_draft(deleted).expect("deletes");
    assert_eq!(no(id, deleted), unknown);

    assert_eq!(draft(&store, users.id).body, "My own words.");
    assert_eq!(
        draft(&store, back.id).body,
        format!("Hello.\n\n{SIGNATURE}")
    );
    assert_eq!(counted(&store, id), 2, "the two it wrote");
    assert_eq!(rows(&store, "agent_log"), 2);
}

#[test]
fn a_reply_keeps_who_it_goes_to_when_its_text_changes() {
    let (store, id) = writer();
    let thread = plain(&store, from("a", 1, "Lease"));
    let number = written(
        &store,
        id,
        &answer(&store, DraftKind::ReplyAll, thread, "Agreed."),
    );
    let someone = || Some(vec![address("mallory@elsewhere.example")]);
    let body = || with_body(&store, number, 1, "Not agreed.");

    let to = AgentDraftChange {
        to: someone(),
        ..body()
    };
    let cc = AgentDraftChange {
        cc: someone(),
        ..body()
    };
    let subject = AgentDraftChange {
        subject: Some("Other".into()),
        ..body()
    };
    for change in [to, cc, subject] {
        let no = not_changed(&store, id, &change);
        assert_eq!(no, refusal(AgentRefused::ReplyFields, &["a"]));
    }
    let before = draft(&store, number);
    assert_eq!(emails(&before.to), ["anna@press.example"]);
    assert_eq!(before.body, format!("Agreed.\n\n{SIGNATURE}"));

    assert_eq!(changed(&store, id, &body()), 2);
    let after = draft(&store, number);
    assert_eq!(after.body, format!("Not agreed.\n\n{SIGNATURE}"));
    assert_eq!((after.to, after.cc), (before.to, before.cc));
    assert_eq!(
        (after.subject.as_str(), after.kind),
        ("Re: Lease", before.kind)
    );
    assert_eq!(after.source_message_id, before.source_message_id);
    let listed = &entries(&store)[0];
    assert_eq!(listed.tool, AgentTool::ChangeDraft);
    assert_eq!(listed.threads[0].thread_id, thread);

    // Mail came into the conversation that was not looked at yet, or that
    // lets someone in: the reply is not changed until it is known not to.
    let again = with_body(&store, number, 2, "Agreed after all.");
    for note in [None, Some(true)] {
        marked(&store, thread, note);
        let no = not_changed(&store, id, &again);
        assert_eq!(no, refusal(AgentRefused::Conversation, &["a"]));
    }
    assert_eq!(draft(&store, number).body, after.body);
    marked(&store, thread, Some(false));
    assert_eq!(changed(&store, id, &again), 3);
}

#[test]
fn a_draft_stays_with_its_name_when_the_agent_is_removed() {
    let (store, id) = writer();
    add_account(&store, "b", OTHER, MailProvider::Custom);
    allow(&store, id, "b", AgentLevel::Draft);
    let number = written(&store, id, &new(&store, "Hello."));
    let in_b = AgentNewDraft {
        account_id: "b".into(),
        ..new(&store, "Hello.")
    };
    let other = written(&store, id, &in_b);

    // Removing the account deletes its drafts, as it does the user's.
    store.remove_account("b").expect("removes");
    let left: Vec<i64> = drafts(&store).iter().map(|draft| draft.id).collect();
    assert_eq!(left, [number]);
    let gone = with_body(&store, other, 1, "Other.");
    assert_eq!(
        not_changed(&store, id, &gone),
        refusal(AgentRefused::Draft, &[])
    );

    store.remove_agent(id).expect("removes");
    let draft = draft(&store, number);
    assert_eq!(draft.written_by.as_deref(), Some("Claude Code"));
    assert_eq!(draft.body, format!("Hello.\n\n{SIGNATURE}"));
    // An agent of the same name is another agent.
    let (namesake, _) = added(&store, "Claude Code");
    allow(&store, namesake, "a", AgentLevel::Draft);
    let no = not_changed(&store, namesake, &with_body(&store, number, 1, "Other."));
    assert_eq!(no, refusal(AgentRefused::Draft, &[]));
    let removed = store.agent_change_draft(id, &with_body(&store, number, 1, "Other."), NOW);
    assert_eq!(code(removed), "not_found");
    assert_eq!(
        code(store.agent_write_draft(id, &new(&store, "Hello."), NOW)),
        "not_found"
    );
}

#[test]
fn nothing_is_put_back_into_an_agents_draft() {
    let (store, id) = writer();
    let text = "Pay with [card number hidden] and sign in with [password hidden].";
    let number = written(&store, id, &new(&store, text));
    assert_eq!(draft(&store, number).body, format!("{text}\n\n{SIGNATURE}"));
    let again = with_body(&store, number, 1, "The code is [sign-in code hidden].");
    changed(&store, id, &again);
    assert_eq!(
        draft(&store, number).body,
        format!("The code is [sign-in code hidden].\n\n{SIGNATURE}")
    );
}
