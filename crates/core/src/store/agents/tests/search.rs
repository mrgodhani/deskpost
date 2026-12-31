//! What an agent's search finds, and what it writes down.

use super::*;
use crate::store::agents::limits::SEARCHES;
use crate::{LookedAt, SNIPPET_FROM};

const WORDS: &str = "lantern";
const NONE: [ThreadId; 0] = [];

fn from(account: &str, uid: u32, subject: &str) -> IncomingMessage {
    IncomingMessage {
        account_id: account.into(),
        message_id: Some(format!("<{account}{uid}@mail.example>")),
        text: format!("A {WORDS} for message {uid}."),
        ..mail(uid, "anna@press.example", subject)
    }
}

/// Stores a message and notes that its conversation does not let anyone in.
fn plain(store: &Store, message: IncomingMessage) -> ThreadId {
    let id = ingest_one(store, message);
    marked(store, id, false);
    id
}

/// Reads a conversation and notes whether what it shows lets someone in.
fn marked(store: &Store, id: ThreadId, lets_in: bool) {
    let read = store.thread(id).expect("has the conversation");
    noted(store, LookedAt::new(&read, lets_in, |_| false));
}

fn noted(store: &Store, looked_at: LookedAt) {
    store
        .note_letting_in(&[looked_at])
        .expect("notes whether it lets someone in");
}

/// What is noted of a conversation: nothing until it was looked at.
fn note_of(store: &Store, id: ThreadId) -> Option<bool> {
    let sql = "SELECT lets_someone_in FROM threads WHERE id = ?1";
    store
        .read(|c| Ok(c.query_row(sql, [id], |row| row.get(0))?))
        .expect("has the conversation")
}

/// An answer to the message with this uid, with a sign-in code in it.
fn code_in_reply_to(uid: u32, reply: u32) -> IncomingMessage {
    IncomingMessage {
        references: vec![format!("<a{uid}@mail.example>")],
        text: "Your sign-in code is 481516.".into(),
        ..from("a", reply, "Re: Lease")
    }
}

fn mark(store: &Store) -> String {
    store.mailbox_mark().expect("has a mark")
}

fn words(query: &str) -> AgentSearch {
    AgentSearch {
        query: query.into(),
        ..AgentSearch::default()
    }
}

fn searched(store: &Store, id: AgentId, search: &AgentSearch, now: Millis) -> AgentSearched {
    store
        .agent_search(id, &mark(store), search, now)
        .expect("searches")
}

fn page(store: &Store, id: AgentId, search: &AgentSearch) -> AgentSearchPage {
    match searched(store, id, search, NOW) {
        AgentSearched::Found(page) => page,
        AgentSearched::Refused(refused) => panic!("refused: {refused:?}"),
    }
}

fn found(store: &Store, id: AgentId, search: &AgentSearch) -> Vec<ThreadId> {
    let page = page(store, id, search);
    page.items.iter().map(|thread| thread.id).collect()
}

fn refused(store: &Store, id: AgentId, search: &AgentSearch, now: Millis) -> AgentRefused {
    match searched(store, id, search, now) {
        AgentSearched::Refused(refused) => refused.why,
        AgentSearched::Found(page) => panic!("found {} conversations", page.items.len()),
    }
}

fn entries(store: &Store) -> Vec<AgentLogEntry> {
    store.agent_log(None, u32::MAX).expect("reads the list")
}

fn searches(store: &Store, id: AgentId) -> u32 {
    let counts = store.agent_counts(id, NOW).expect("counts");
    counts.searches
}

/// Account "a" with an agent that may read it.
fn reader() -> (Store, AgentId) {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    allow(&store, id, "a", AgentLevel::Read);
    (store, id)
}

#[test]
fn a_conversation_is_not_looked_at_until_it_is_noted() {
    let (store, id) = reader();
    let thread = ingest_one(&store, from("a", 1, "Lease"));
    assert_eq!(found(&store, id, &words(WORDS)), NONE, "not looked at");
    marked(&store, thread, false);
    assert_eq!(found(&store, id, &words(WORDS)), [thread]);
    marked(&store, thread, true);
    assert_eq!(found(&store, id, &words(WORDS)), NONE, "lets someone in");
    // A conversation that is gone is passed over.
    let read = store.thread(thread).expect("has the conversation");
    let gone = LookedAt {
        thread: thread + 100,
        ..LookedAt::new(&read, false, |_| false)
    };
    store
        .note_letting_in(&[gone, LookedAt::new(&read, false, |_| false)])
        .expect("notes");
    assert_eq!(found(&store, id, &words(WORDS)), [thread]);
}

#[test]
fn the_conversations_not_looked_at_yet_come_in_pages_by_id() {
    let (store, _) = reader();
    let ids: Vec<ThreadId> = (1..=5)
        .map(|uid| ingest_one(&store, from("a", uid, &format!("Lease {uid}"))))
        .collect();
    assert_eq!(store.not_looked_at(None, 2).expect("lists"), ids[..2]);
    let after = Some(ids[1]);
    assert_eq!(store.not_looked_at(after, 2).expect("lists"), ids[2..4]);
    assert_eq!(store.not_looked_at(Some(ids[4]), 2).expect("lists"), NONE);

    // Noted either way, a conversation is no longer listed.
    marked(&store, ids[0], false);
    marked(&store, ids[3], true);
    let left = [ids[1], ids[2], ids[4]];
    assert_eq!(store.not_looked_at(None, 10).expect("lists"), left);

    // New mail in it puts it back on the list.
    let reply = code_in_reply_to(1, 6);
    assert_eq!(store.ingest(vec![reply], NOW).expect("ingests").inserted, 1);
    assert_eq!(store.not_looked_at(None, 1).expect("lists"), [ids[0]]);
}

/// The list is asked for after every change to the mail, so it must not read
/// the conversations that were looked at.
#[test]
fn the_conversations_not_looked_at_yet_are_found_by_an_index() {
    let (store, _) = reader();
    let plan: Vec<String> = store
        .read(|c| {
            crate::store::collect(
                c,
                "EXPLAIN QUERY PLAN SELECT id FROM threads
                 WHERE lets_someone_in IS NULL AND shown_messages <> '[]' AND id > ?1
                 ORDER BY id LIMIT ?2",
                rusqlite::params![0, 50],
                |row| Ok(row.get(3)?),
            )
        })
        .expect("explains");
    assert!(plan.join(" ").contains("threads_not_looked_at"), "{plan:?}");
}

#[test]
fn new_mail_in_a_conversation_has_it_looked_at_again() {
    let (store, id) = reader();
    let thread = plain(&store, from("a", 1, "Lease"));
    assert_eq!(found(&store, id, &words(WORDS)), [thread]);

    let reply = code_in_reply_to(1, 2);
    assert_eq!(store.ingest(vec![reply], NOW).expect("ingests").inserted, 1);
    assert_eq!(store.thread(thread).expect("reads").messages.len(), 2);
    assert_eq!(note_of(&store, thread), None);
    // Neither by the code nor by a word of the mail that was there before.
    for query in ["481516", "code", WORDS, "subject:lease", "from:anna", ""] {
        assert_eq!(found(&store, id, &words(query)), NONE, "{query}");
    }
    marked(&store, thread, true);
    assert_eq!(found(&store, id, &words(WORDS)), NONE);

    // Mail that only changes its place or is read is the same mail.
    let other = plain(&store, from("a", 3, "Invoice"));
    act(&store, other, ThreadAction::MarkRead);
    let undo = act(&store, other, ThreadAction::Archive);
    assert_eq!(note_of(&store, other), Some(false));
    store.undo(&undo, NOW).expect("puts it back");
    let again = store.ingest(vec![from("a", 3, "Invoice")], NOW);
    assert_eq!(again.expect("ingests").inserted, 0);
    assert_eq!(note_of(&store, other), Some(false));
    assert_eq!(found(&store, id, &words(WORDS)), [other]);
}

#[test]
fn a_note_about_mail_a_conversation_no_longer_shows_is_passed_over() {
    let (store, id) = reader();
    let thread = ingest_one(&store, from("a", 1, "Lease"));
    let read = store.thread(thread).expect("reads");
    // The reply arrives while the first message is being looked at.
    store
        .ingest(vec![code_in_reply_to(1, 2)], NOW)
        .expect("ingests");
    noted(&store, LookedAt::new(&read, false, |_| false));
    assert_eq!(note_of(&store, thread), None);
    for query in ["481516", WORDS] {
        assert_eq!(found(&store, id, &words(query)), NONE, "{query}");
    }

    // One message leaves and another comes, so the number is as it was.
    let read = store.thread(thread).expect("reads");
    store.retain_uids("a", "INBOX", &[2], 1).expect("follows");
    let second = IncomingMessage {
        text: "The password is hunter2zebra.".into(),
        ..code_in_reply_to(1, 3)
    };
    store.ingest(vec![second], NOW).expect("ingests");
    let now = store.thread(thread).expect("reads");
    assert_eq!((read.messages.len(), now.messages.len()), (2, 2));
    noted(&store, LookedAt::new(&read, false, |_| false));
    assert_eq!(note_of(&store, thread), None);

    // A message that comes back is shown again, although none is newer.
    marked(&store, thread, false);
    let back = store.ingest(vec![in_folder(from("a", 1, "Lease"), "INBOX", 9)], NOW);
    assert_eq!(back.expect("ingests").inserted, 0);
    assert_eq!(store.thread(thread).expect("reads").messages.len(), 3);
    noted(&store, LookedAt::new(&now, false, |_| false));
    assert_eq!(note_of(&store, thread), None);

    // What it shows now can be noted.
    marked(&store, thread, false);
    assert_eq!(found(&store, id, &words(WORDS)), [thread]);
}

#[test]
fn conversations_that_become_one_are_looked_at_again() {
    let (store, id) = reader();
    let harmless = IncomingMessage {
        references: vec!["<first@mail.example>".into()],
        ..from("a", 1, "Lease")
    };
    let kept = plain(&store, harmless);
    let code = IncomingMessage {
        references: vec!["<joins@mail.example>".into()],
        text: "Your sign-in code is 481516.".into(),
        ..from("a", 2, "Lease")
    };
    let joined = ingest_one(&store, code);
    marked(&store, joined, true);
    let read = store.thread(kept).expect("reads");

    // It answers the first and is answered by the second.
    let between = IncomingMessage {
        message_id: Some("<joins@mail.example>".into()),
        references: vec!["<first@mail.example>".into()],
        seen: true,
        ..from("a", 3, "Lease")
    };
    store.ingest(vec![between], NOW).expect("ingests");
    assert_eq!(rows(&store, "threads"), 1);
    assert_eq!(store.thread(kept).expect("reads").messages.len(), 3);
    assert_eq!(note_of(&store, kept), None);
    noted(&store, LookedAt::new(&read, false, |_| false));
    assert_eq!(note_of(&store, kept), None);
    for query in ["481516", WORDS] {
        assert_eq!(found(&store, id, &words(query)), NONE, "{query}");
    }
}

/// What is noted of each message of a conversation, oldest first: whether an
/// agent gets it with a detail replaced. Nothing until it was looked at.
fn replaced_in(store: &Store, id: ThreadId) -> Vec<Option<bool>> {
    let sql = "SELECT has_replaced FROM messages WHERE thread_id = ?1 ORDER BY id";
    store
        .read(|c| crate::store::collect(c, sql, [id], |row| Ok(row.get(0)?)))
        .expect("reads the notes")
}

const DETAILS: &str = "Date of birth: 12/03/1985. The card is 4111 1111 1111 1111, cvv 123.";

/// Pieces of the details above, as an agent would try them one by one, and
/// words that stand beside them in the same message.
const GUESSES: [&str; 12] = [
    "\"date of birth 12\"",
    "\"date of birth 12 03\"",
    "\"4111 1111\"",
    "4111-1111",
    "\"cvv 123\"",
    "birth 12",
    "1985",
    "card",
    "subject:passport",
    "from:anna",
    "to:me",
    "from:anna 4111",
];

/// The index of words holds the mail as it came. So an agent's words are not
/// matched against a message in which a detail is replaced: found or not
/// found would tell the detail piece by piece.
#[test]
fn words_do_not_find_a_message_with_a_replaced_detail() {
    let (store, id) = reader();
    let details = IncomingMessage {
        text: DETAILS.into(),
        ..from("a", 1, "Passport")
    };
    let thread = ingest_one(&store, details);
    let read = store.thread(thread).expect("reads");
    noted(&store, LookedAt::new(&read, false, |_| true));
    assert_eq!(replaced_in(&store, thread), [Some(true)]);
    for query in GUESSES {
        assert_eq!(found(&store, id, &words(query)), NONE, "{query}");
        // The window's search is the person's own and finds it as before.
        assert_eq!(search(&store, query), [thread], "{query}");
    }
    // Without words it is found: by its place, its date or being unread.
    for query in ["", "is:unread"] {
        assert_eq!(found(&store, id, &words(query)), [thread], "{query}");
    }

    // An answer without a detail is found by its own words, and only those.
    let reply = IncomingMessage {
        references: vec!["<a1@mail.example>".into()],
        text: "Thank you, the harbour office has it.".into(),
        ..from("a", 2, "Re: Passport")
    };
    store.ingest(vec![reply], NOW).expect("ingests");
    assert_eq!(replaced_in(&store, thread), [None, None], "emptied");
    let read = store.thread(thread).expect("reads");
    let first = read.messages[0].id;
    noted(&store, LookedAt::new(&read, false, |m| m.id == first));
    assert_eq!(replaced_in(&store, thread), [Some(true), Some(false)]);
    assert_eq!(found(&store, id, &words("harbour")), [thread]);
    assert_eq!(found(&store, id, &words("harbour office")), [thread]);
    // The answer has the same people and nearly the same subject.
    for query in ["subject:passport", "from:anna", "to:me"] {
        assert_eq!(found(&store, id, &words(query)), [thread], "{query}");
    }
    let in_the_first_only = |query: &str| query.contains(char::is_numeric) || query == "card";
    for query in GUESSES.into_iter().filter(|query| in_the_first_only(query)) {
        assert_eq!(found(&store, id, &words(query)), NONE, "{query}");
    }
    // Words of both messages together are in neither.
    assert_eq!(found(&store, id, &words("harbour 4111")), NONE);
}

/// A message of which nothing is noted counts as one with a replaced detail.
#[test]
fn words_do_not_find_a_message_of_which_nothing_is_noted() {
    let (store, id) = reader();
    let thread = plain(&store, from("a", 1, "Lease"));
    assert_eq!(replaced_in(&store, thread), [Some(false)]);
    assert_eq!(found(&store, id, &words(WORDS)), [thread]);
    store
        .write(|tx| Ok(tx.execute("UPDATE messages SET has_replaced = NULL", [])?))
        .expect("empties the note");
    assert_eq!(found(&store, id, &words(WORDS)), NONE);
    assert_eq!(found(&store, id, &words("")), [thread]);

    // A conversation that lets someone in is not found at all, so nothing
    // is noted of its messages.
    let read = store.thread(thread).expect("reads");
    noted(&store, LookedAt::new(&read, true, |_| false));
    assert_eq!(replaced_in(&store, thread), [None]);
    // A note about other messages than it shows changes none of them.
    marked(&store, thread, false);
    store
        .ingest(vec![code_in_reply_to(1, 2)], NOW)
        .expect("ingests");
    noted(&store, LookedAt::new(&read, false, |_| false));
    assert_eq!(replaced_in(&store, thread), [None, None]);
}

#[test]
fn words_of_a_drafts_copy_that_a_conversation_does_not_show_find_nothing() {
    let (store, id) = reader();
    open(&store, "a", "Drafts", FolderRole::Drafts, 1);
    let thread = plain(&store, from("a", 1, "Lease"));
    // The server keeps an unfinished answer in its own folder.
    let draft = IncomingMessage {
        folder: "Drafts".into(),
        references: vec!["<a1@mail.example>".into()],
        from: address(ME),
        to: vec![address("anna@press.example")],
        text: "The password is hunter2zebra.".into(),
        seen: true,
        ..from("a", 2, "Re: Lease")
    };
    let stored = store.ingest(vec![draft.clone()], NOW).expect("ingests");
    assert_eq!(stored.inserted, 1);
    assert_eq!(store.thread(thread).expect("reads").messages.len(), 1);
    // Nobody looked at the copy, and the conversation shows what it did.
    assert_eq!(note_of(&store, thread), Some(false));
    assert_eq!(found(&store, id, &words(WORDS)), [thread]);
    for query in ["hunter2zebra", "password", "to:anna", "from:me"] {
        assert_eq!(found(&store, id, &words(query)), NONE, "{query}");
    }
    // The window finds the conversation by it, as before.
    assert_eq!(search(&store, "hunter2zebra"), [thread]);

    // Once sent it is shown, and the conversation is looked at again.
    let sent = in_folder(draft, "Sent", 1);
    assert_eq!(store.ingest(vec![sent], NOW).expect("ingests").inserted, 0);
    assert_eq!(store.thread(thread).expect("reads").messages.len(), 2);
    assert_eq!(note_of(&store, thread), None);
    marked(&store, thread, false);
    assert_eq!(found(&store, id, &words("hunter2zebra")), [thread]);
}

#[test]
fn nothing_comes_from_an_account_without_access_from_junk_or_from_mail_that_lets_someone_in() {
    let (store, id) = reader();
    add_account(&store, "b", OTHER, MailProvider::Custom);
    add_account(&store, "c", "c@studio.example", MailProvider::Custom);
    allow(&store, id, "c", AgentLevel::Draft);

    let mine = plain(&store, from("a", 1, "Lease"));
    let also_mine = plain(&store, from("c", 2, "Lease"));
    plain(&store, from("b", 3, "Lease"));
    let withheld = ingest_one(&store, from("a", 4, "Your sign-in code"));
    marked(&store, withheld, true);
    ingest_one(&store, from("a", 5, "Not looked at"));
    let junk = in_folder(from("a", 6, "You have won"), "Junk", 6);
    store.ingest(vec![junk], NOW).expect("ingests");
    marked(&store, named(&store, "You have won"), false);
    // One message of it is in Junk, the other in the inbox.
    let half = plain(&store, from("a", 7, "Half"));
    let reply = IncomingMessage {
        references: vec!["<a7@mail.example>".into()],
        ..in_folder(from("a", 8, "Re: Half"), "Junk", 8)
    };
    store.ingest(vec![reply], NOW).expect("ingests");
    marked(&store, half, false);
    assert_eq!(rows(&store, "threads"), 7);
    assert_eq!(rows(&store, "threads WHERE lets_someone_in = 0"), 5);

    for search in [words(WORDS), words(""), words("from:anna")] {
        assert_eq!(found(&store, id, &search), [also_mine, mine], "{search:?}");
    }
    for place in [
        AgentPlace::Inbox,
        AgentPlace::Snoozed,
        AgentPlace::Sent,
        AgentPlace::Archive,
        AgentPlace::Trash,
    ] {
        let search = AgentSearch {
            filters: AgentSearchFilters {
                place: Some(place),
                ..AgentSearchFilters::default()
            },
            ..words(WORDS)
        };
        let expected: &[ThreadId] = match place {
            AgentPlace::Inbox => &[also_mine, mine],
            _ => &[],
        };
        assert_eq!(found(&store, id, &search), expected, "{place:?}");
    }

    // Lowered again, the account is searched no more.
    store
        .set_agent_level(id, "c", AgentLevel::None, false, NOW)
        .expect("lowers");
    assert_eq!(found(&store, id, &words(WORDS)), [mine]);
}

fn named(store: &Store, subject: &str) -> ThreadId {
    let sql = "SELECT id FROM threads WHERE subject = ?1";
    store
        .read(|c| Ok(c.query_row(sql, [subject], |row| row.get(0))?))
        .expect("has the conversation")
}

#[test]
fn a_page_is_short_only_at_the_end_of_what_the_agent_may_see() {
    let (store, id) = reader();
    add_account(&store, "b", OTHER, MailProvider::Custom);
    let mut visible = Vec::new();
    for n in 0..60 {
        let uid = n * 4 + 1;
        visible.push(plain(&store, from("a", uid, "Lease")));
        // Between any two that are found lie three that are not.
        plain(&store, from("b", uid + 1, "Lease"));
        let withheld = ingest_one(&store, from("a", uid + 2, "Your sign-in code"));
        marked(&store, withheld, true);
        ingest_one(&store, from("a", uid + 3, "Not looked at"));
    }
    visible.reverse();

    let mut search = AgentSearch {
        limit: Some(25),
        ..words(WORDS)
    };
    let mut pages = Vec::new();
    loop {
        let page = page(&store, id, &search);
        pages.push(page.items.iter().map(|t| t.id).collect::<Vec<_>>());
        match page.next_cursor {
            Some(cursor) => search.cursor = Some(cursor),
            None => break,
        }
    }
    assert_eq!(pages.iter().map(Vec::len).collect::<Vec<_>>(), [25, 25, 10]);
    assert_eq!(pages.concat(), visible);

    // A last page that is full says that nothing follows.
    let two = AgentSearch {
        limit: Some(30),
        ..words(WORDS)
    };
    let first = page(&store, id, &two);
    let second = AgentSearch {
        cursor: first.next_cursor,
        ..two
    };
    let last = page(&store, id, &second);
    assert_eq!((first.items.len(), last.items.len()), (30, 30));
    assert_eq!(last.next_cursor, None);
}

#[test]
fn a_page_has_25_conversations_unless_asked_and_never_more_than_50() {
    let (store, id) = reader();
    for uid in 1..=70 {
        plain(&store, from("a", uid, "Lease"));
    }
    let sized = |limit| AgentSearch {
        limit,
        ..words(WORDS)
    };
    for (limit, expected) in [
        (None, 25),
        (Some(10), 10),
        (Some(50), 50),
        (Some(51), 50),
        (Some(u32::MAX), 50),
        (Some(0), 1),
    ] {
        let page = page(&store, id, &sized(limit));
        assert_eq!(page.items.len(), expected, "{limit:?}");
        assert!(page.next_cursor.is_some());
    }
}

#[test]
fn a_guess_of_part_of_a_word_matches_nothing() {
    let (store, id) = reader();
    let message = IncomingMessage {
        text: "The booking reference is swordfish7421 for Friday.".into(),
        ..from("a", 1, "Your booking at Harbourside")
    };
    let thread = plain(&store, message);

    for whole in [
        "swordfish7421",
        "SWORDFISH7421",
        "booking swordfish7421",
        "\"reference is swordfish7421\"",
        "subject:harbourside",
        "from:anna@press.example",
        "from:anna",
    ] {
        assert_eq!(found(&store, id, &words(whole)), [thread], "{whole}");
    }
    for part in [
        "s",
        "sw",
        "swo",
        "swordfish",
        "swordfish742",
        "wordfish7421",
        "booking swordfish742",
        "swordfish742 booking",
        "\"reference is swordfish742\"",
        "swordfish742*",
        "subject:harbour",
        "from:ann",
        "from:anna@pre",
    ] {
        assert_eq!(found(&store, id, &words(part)), NONE, "{part}");
    }
    // The window's search still completes the last word, for typing.
    assert_eq!(search(&store, "swordfish742"), [thread]);
}

#[test]
fn no_search_tells_a_conversation_that_lets_someone_in_from_none() {
    let with = reader();
    let without = reader();
    for (store, _) in [&with, &without] {
        for uid in 1..=3 {
            plain(store, from("a", uid, "Lease"));
        }
    }
    let code = IncomingMessage {
        text: format!("Your {WORDS} code is 481516."),
        ..from("a", 9, "Your sign-in code")
    };
    let withheld = ingest_one(&with.0, code);
    marked(&with.0, withheld, true);

    for query in [WORDS, "481516", "4815", "code", "subject:sign-in", ""] {
        for limit in [1, 2, 3, 50] {
            let search = AgentSearch {
                limit: Some(limit),
                ..words(query)
            };
            let (a, b) = (
                page(&with.0, with.1, &search),
                page(&without.0, without.1, &search),
            );
            let shown = |page: &AgentSearchPage| {
                let ids = page.items.iter().map(|t| t.id).collect::<Vec<_>>();
                (ids, page.next_cursor.clone())
            };
            assert_eq!(shown(&a), shown(&b), "{query} by {limit}");
        }
    }
}

#[test]
fn more_than_24_words_are_refused_and_not_dropped() {
    let (store, id) = reader();
    let thread = plain(&store, from("a", 1, "Lease"));
    let many = |n: usize| vec![WORDS; n].join(" ");

    assert_eq!(found(&store, id, &words(&many(24))), [thread]);
    let operators = format!("{} has:attachment is:unread from:", many(24));
    assert_eq!(found(&store, id, &words(&operators)), NONE);
    let before = (entries(&store).len(), searches(&store, id));

    for long in [
        many(25),
        format!("\"{}\"", many(25)),
        format!("{} \"{WORDS} {WORDS}\"", many(23)),
        format!("subject:\"{}\"", many(25)),
        "x".repeat(101),
        many(5_000),
    ] {
        assert_eq!(
            refused(&store, id, &words(&long), NOW),
            AgentRefused::QueryTooLong
        );
    }
    assert_eq!(found(&store, id, &words(&"x".repeat(100))), NONE);
    // What is refused is neither counted nor listed by the store.
    assert_eq!(
        (entries(&store).len(), searches(&store, id)),
        (before.0 + 1, before.1 + 1)
    );
}

#[test]
fn a_query_of_more_than_4096_characters_is_refused_and_not_kept() {
    let (_folder, path, store) = on_file();
    let (id, _) = added(&store, "Claude Code");
    allow(&store, id, "a", AgentLevel::Read);
    let thread = plain(&store, from("a", 1, "Lease"));
    // Signs are no words, so the number of words does not stop them.
    let signs = |characters: usize| format!("{WORDS} {}", "¡".repeat(characters - 8));
    let longest = signs(4_096);
    assert_eq!((longest.chars().count(), longest.len()), (4_096, 8_184));
    assert_eq!(found(&store, id, &words(&longest)), [thread]);

    for long in [
        signs(4_097),
        format!("{WORDS} {}", "zebra! ".repeat(600)),
        "!!! ".repeat(500_000),
    ] {
        assert_eq!(
            refused(&store, id, &words(&long), NOW),
            AgentRefused::QueryTooLong
        );
    }
    // Neither counted nor listed, and nothing of it is in the file.
    let listed = entries(&store);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].query.as_deref(), Some(longest.as_str()));
    assert_eq!(searches(&store, id), 1);
    let file = file_after_closing(&store, &path);
    assert!(contains(&file, WORDS.as_bytes()));
    assert!(!contains(&file, b"zebra"));
    assert!(!contains(&file, b"!!! !!! !!!"));
}

#[test]
fn a_search_can_be_narrowed_by_date_place_category_and_unread() {
    let (store, id) = reader();
    let old = plain(&store, from("a", 1, "Lease"));
    let middle = plain(&store, from("a", 2, "Lease"));
    let new = plain(&store, from("a", 3, "Lease"));
    let date = |uid: Millis| NOW - 1_000 * MINUTE + uid * MINUTE;
    let narrowed = |filters: AgentSearchFilters| {
        let search = AgentSearch {
            filters,
            ..words(WORDS)
        };
        found(&store, id, &search)
    };
    let none = AgentSearchFilters::default;

    // From `after` on, and before `before`.
    let after = AgentSearchFilters {
        after: Some(date(2)),
        ..none()
    };
    assert_eq!(narrowed(after), [new, middle]);
    let before = AgentSearchFilters {
        before: Some(date(2)),
        ..none()
    };
    assert_eq!(narrowed(before), [old]);
    let between = AgentSearchFilters {
        after: Some(date(2)),
        before: Some(date(3)),
        ..none()
    };
    assert_eq!(narrowed(between), [middle]);

    act(&store, old, ThreadAction::MarkRead);
    let unread = |unread| AgentSearchFilters {
        unread: Some(unread),
        ..none()
    };
    assert_eq!(narrowed(unread(true)), [new, middle]);
    assert_eq!(narrowed(unread(false)), [old]);

    let category = ThreadAction::Categorize {
        category_id: Some("money".into()),
        learn: false,
    };
    act(&store, middle, category);
    let money = |category: &str| AgentSearchFilters {
        category_id: Some(category.into()),
        ..none()
    };
    assert_eq!(narrowed(money("money")), [middle]);
    assert_eq!(narrowed(money("no such category")), NONE);

    act(&store, old, ThreadAction::Archive);
    act(&store, middle, ThreadAction::Delete);
    let snooze = ThreadAction::Snooze {
        until: NOW + MINUTE,
    };
    act(&store, new, snooze);
    let sent_mail = store.ingest(vec![sent(4, "anna@press.example", WORDS)], NOW);
    assert_eq!(sent_mail.expect("ingests").inserted, 1);
    let sent_thread = named(&store, WORDS);
    marked(&store, sent_thread, false);
    let place = |place| AgentSearchFilters {
        place: Some(place),
        ..none()
    };
    // Without a place it is all mail but Trash.
    assert_eq!(narrowed(none()), [sent_thread, new, old]);
    assert_eq!(narrowed(place(AgentPlace::Inbox)), NONE);
    assert_eq!(narrowed(place(AgentPlace::Snoozed)), [new]);
    assert_eq!(narrowed(place(AgentPlace::Archive)), [old]);
    assert_eq!(narrowed(place(AgentPlace::Trash)), [middle]);
    assert_eq!(narrowed(place(AgentPlace::Sent)), [sent_thread]);
}

#[test]
fn a_search_is_listed_in_every_account_it_looked_in_also_without_a_result() {
    let (store, id) = reader();
    add_account(&store, "b", OTHER, MailProvider::Custom);
    add_account(&store, "c", "c@studio.example", MailProvider::Custom);
    allow(&store, id, "b", AgentLevel::Organise);
    let first = plain(&store, from("a", 1, "Lease"));
    let second = plain(&store, from("a", 2, "Invoice for November"));
    let other = plain(&store, from("b", 3, "Lease"));
    plain(&store, from("c", 4, "Lease"));

    let search = AgentSearch {
        filters: AgentSearchFilters {
            after: Some(5),
            unread: Some(true),
            ..AgentSearchFilters::default()
        },
        ..words(WORDS)
    };
    let page = page(&store, id, &search);
    let listed = entries(&store);
    assert_eq!(listed.len(), 2, "one for each account it may read");
    let (b, a) = (&listed[0], &listed[1]);
    let accounts = (a.account_id.as_deref(), b.account_id.as_deref());
    assert_eq!(accounts, (Some("a"), Some("b")));
    for entry in [a, b] {
        assert_eq!(entry.call, page.call);
        assert_eq!(entry.tool, AgentTool::Search);
        assert_eq!(entry.agent_name, "Claude Code");
        assert_eq!(entry.at, NOW);
        assert_eq!(entry.query.as_deref(), Some(WORDS));
        let filters: AgentSearchFilters =
            serde_json::from_str(entry.filters.as_deref().expect("has filters")).expect("reads");
        assert_eq!(filters, search.filters);
        assert_eq!((entry.returned, entry.replaced), (None, None));
    }
    let threads = |entry: &AgentLogEntry| {
        let threads = entry.threads.iter();
        threads
            .map(|t| (t.thread_id, t.subject.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        threads(a),
        [
            (second, "Invoice for November".to_owned()),
            (first, "Lease".to_owned())
        ]
    );
    assert_eq!(threads(b), [(other, "Lease".to_owned())]);

    // The second step, when the answer is ready to leave.
    let results = [("a", 2), ("b", 1)].map(|(account, returned)| AgentLogResult {
        account_id: account.into(),
        returned,
        replaced: 0,
    });
    store
        .finish_agent_log(page.call, &results)
        .expect("finishes");
    assert_eq!(entries(&store)[1].returned, Some(2));

    // In one account, and with nothing found.
    let nothing = AgentSearch {
        account_id: Some("b".into()),
        ..words("xylophone")
    };
    assert_eq!(found(&store, id, &nothing), NONE);
    let listed = entries(&store);
    assert_eq!(listed.len(), 3);
    assert_eq!(listed[0].account_id.as_deref(), Some("b"));
    assert_eq!(listed[0].query.as_deref(), Some("xylophone"));
    assert!(listed[0].threads.is_empty());
    assert_eq!(searches(&store, id), 2);
}

#[test]
fn an_account_the_agent_may_not_read_is_refused_and_nothing_is_counted() {
    let (store, id) = reader();
    add_account(&store, "b", OTHER, MailProvider::Custom);
    plain(&store, from("b", 1, "Lease"));
    let (nowhere, _) = added(&store, "Codex");

    let named = |account: &str| AgentSearch {
        account_id: Some(account.into()),
        ..words(WORDS)
    };
    // One answer, whether or not there is such an account.
    for account in ["b", "no such account", ""] {
        assert_eq!(
            refused(&store, id, &named(account), NOW),
            AgentRefused::Access
        );
    }
    assert_eq!(
        refused(&store, nowhere, &words(WORDS), NOW),
        AgentRefused::Access
    );
    assert_eq!(
        refused(&store, nowhere, &named("a"), NOW),
        AgentRefused::Access
    );
    assert!(entries(&store).is_empty());
    assert_eq!((searches(&store, id), searches(&store, nowhere)), (0, 0));

    let gone = store.agent_search(nowhere + 1, &mark(&store), &words(WORDS), NOW);
    assert_eq!(code(gone), "not_found");
}

#[test]
fn the_61st_search_in_10_minutes_is_refused_and_not_listed() {
    let (store, id) = reader();
    let thread = plain(&store, from("a", 1, "Lease"));
    for n in 0..SEARCHES {
        let at = NOW + Millis::from(n);
        let AgentSearched::Found(page) = searched(&store, id, &words(WORDS), at) else {
            panic!("search {n} is refused");
        };
        assert_eq!(page.items[0].id, thread);
    }
    let now = NOW + MINUTE;
    assert_eq!(
        refused(&store, id, &words(WORDS), now),
        AgentRefused::Stopped(AgentStop::Until {
            at: NOW + 10 * MINUTE
        })
    );
    assert_eq!(entries(&store).len(), 60);
    assert_eq!(searches(&store, id), 60);
    let later = NOW + 10 * MINUTE;
    assert!(matches!(
        searched(&store, id, &words(WORDS), later),
        AgentSearched::Found(_)
    ));
}

#[test]
fn a_search_that_fails_is_neither_counted_nor_listed() {
    let (store, id) = reader();
    plain(&store, from("a", 1, "Lease"));
    let broken = AgentSearch {
        cursor: Some("not a cursor".into()),
        ..words(WORDS)
    };
    assert_eq!(
        code(store.agent_search(id, &mark(&store), &broken, NOW)),
        "invalid_cursor"
    );
    assert!(entries(&store).is_empty());
    assert_eq!(searches(&store, id), 0);

    // Nothing is handed over that cannot be listed.
    let mark = mark(&store);
    store.refuse_writes().expect("refuses writes");
    assert!(store.agent_search(id, &mark, &words(WORDS), NOW).is_err());
}

fn file(name: &str, inline: bool) -> IncomingAttachment {
    IncomingAttachment {
        filename: name.into(),
        mime_type: "application/pdf".into(),
        content_id: None,
        inline,
        data: vec![1, 2, 3],
    }
}

#[test]
fn a_found_conversation_comes_with_its_newest_sender_and_text_and_no_stored_snippet() {
    let (store, id) = reader();
    let first = IncomingMessage {
        date: NOW - 2 * MINUTE,
        attachments: vec![file("plan.pdf", false), file("logo.png", true)],
        ..from("a", 1, "Lease")
    };
    let thread = plain(&store, first);
    let answer = IncomingMessage {
        references: vec!["<a1@mail.example>".into()],
        from: Address {
            name: Some("Bo Chen".into()),
            email: "bo@press.example".into(),
        },
        text: format!("The {WORDS} is ready.\n> A {WORDS} for message 1."),
        date: NOW - MINUTE,
        attachments: vec![file("terms.pdf", false)],
        ..from("a", 2, "Re: Lease")
    };
    store.ingest(vec![answer], NOW).expect("ingests");
    marked(&store, thread, false);
    store
        .apply(
            &[thread],
            &ThreadAction::Categorize {
                category_id: Some("money".into()),
                learn: false,
            },
            NOW,
        )
        .expect("sorts");

    let page = page(&store, id, &words(WORDS));

    let found = &page.items[0];
    assert_eq!((found.id, found.account_id.as_str()), (thread, "a"));
    assert_eq!(found.from.email, "bo@press.example");
    assert_eq!(found.from.name.as_deref(), Some("Bo Chen"));
    assert_eq!(found.last_date, NOW - MINUTE);
    assert_eq!(found.attachments, 2, "pictures in the text are not counted");
    assert_eq!(found.category.as_deref(), Some("Money"));
    assert_eq!(
        found.text,
        format!("The {WORDS} is ready.\n> A {WORDS} for message 1."),
        "the text as it is, for the caller to replace and cut"
    );
    assert!(!found.text_cut);
}

#[test]
fn a_snippet_is_made_from_the_start_of_a_long_text_only() {
    let (store, id) = reader();
    let exact = IncomingMessage {
        text: "é".repeat(SNIPPET_FROM),
        date: NOW,
        ..from("a", 1, "Lease")
    };
    let long = IncomingMessage {
        text: "é".repeat(SNIPPET_FROM + 1),
        date: NOW - MINUTE,
        ..from("a", 2, "Lease again")
    };
    plain(&store, exact);
    plain(&store, long);

    let page = page(&store, id, &words("subject:lease"));

    let lengths: Vec<(usize, bool)> = page
        .items
        .iter()
        .map(|found| (found.text.chars().count(), found.text_cut))
        .collect();
    assert_eq!(lengths, [(SNIPPET_FROM, false), (SNIPPET_FROM, true)]);
}

#[test]
fn a_search_with_the_mark_of_another_mailbox_is_refused() {
    let (store, id) = reader();
    plain(&store, from("a", 1, "Lease"));
    let other = "0".repeat(32);

    let searched = store
        .agent_search(id, &other, &words(WORDS), NOW)
        .expect("answers");

    let AgentSearched::Refused(refused) = searched else {
        panic!("found something");
    };
    assert_eq!(refused, refusal(AgentRefused::Access, &[]));
    assert!(entries(&store).is_empty());
    assert_eq!(searches(&store, id), 0);
}

fn refusal(why: AgentRefused, accounts: &[&str]) -> AgentRefusal {
    AgentRefusal {
        why,
        accounts: accounts
            .iter()
            .map(|account| (*account).to_owned())
            .collect(),
    }
}

#[test]
fn a_refused_search_names_the_accounts_it_was_to_look_in() {
    let (store, id) = reader();
    add_account(&store, "b", OTHER, MailProvider::Custom);
    add_account(&store, "c", "c@studio.example", MailProvider::Custom);
    allow(&store, id, "b", AgentLevel::Read);
    let long = "word ".repeat(25);
    let in_account = |account: &str| AgentSearch {
        account_id: Some(account.into()),
        ..words(&long)
    };
    let why = |search: &AgentSearch| match searched(&store, id, search, NOW) {
        AgentSearched::Refused(refused) => refused,
        AgentSearched::Found(_) => panic!("found something"),
    };

    assert_eq!(
        why(&words(&long)),
        refusal(AgentRefused::QueryTooLong, &["a", "b"])
    );
    assert_eq!(
        why(&in_account("b")),
        refusal(AgentRefused::QueryTooLong, &["b"])
    );
    assert_eq!(
        why(&in_account("c")),
        refusal(AgentRefused::Access, &[]),
        "access comes first, and it is listed under no account"
    );
    assert_eq!(
        why(&in_account("nowhere")),
        refusal(AgentRefused::Access, &[])
    );
}

/// What is noted was found with the rules of its time. With other rules,
/// every conversation is looked at again, and until then no agent finds it.
#[test]
fn other_rules_have_every_conversation_looked_at_again() {
    let (store, id) = reader();
    assert!(store.note_rules(1).expect("notes"), "none were noted");
    let plain_one = plain(&store, from("a", 1, "Lease"));
    let code = ingest_one(&store, from("a", 2, "Code"));
    marked(&store, code, true);
    let not_yet = ingest_one(&store, from("a", 3, "Rent"));

    // The same rules change nothing, however often they are noted.
    assert!(!store.note_rules(1).expect("notes"));
    assert_eq!(note_of(&store, plain_one), Some(false));
    assert_eq!(note_of(&store, code), Some(true));
    assert_eq!(replaced_in(&store, plain_one), [Some(false)]);
    assert_eq!(found(&store, id, &words(WORDS)), [plain_one]);
    assert_eq!(store.not_looked_at(None, 10).expect("lists"), [not_yet]);

    assert!(store.note_rules(2).expect("notes"));
    for thread in [plain_one, code, not_yet] {
        assert_eq!(note_of(&store, thread), None);
        assert_eq!(replaced_in(&store, thread), [None]);
    }
    assert_eq!(
        store.not_looked_at(None, 10).expect("lists"),
        [plain_one, code, not_yet]
    );
    for query in [WORDS, ""] {
        assert_eq!(found(&store, id, &words(query)), NONE, "{query}");
    }
    assert!(!store.note_rules(2).expect("notes"));
    marked(&store, plain_one, false);
    assert_eq!(found(&store, id, &words(WORDS)), [plain_one]);

    // An older version of the app has other rules too.
    assert!(store.note_rules(1).expect("notes"));
    assert_eq!(note_of(&store, plain_one), None);
}

/// After "Erase everything" nothing is noted, so the rules are noted again.
#[test]
fn the_rules_are_forgotten_with_everything_else() {
    let (store, _) = reader();
    assert!(store.note_rules(7).expect("notes"));
    store.erase_all(&[]).expect("erases");
    assert!(store.note_rules(7).expect("notes"));
    assert!(!store.note_rules(7).expect("notes"));
}
