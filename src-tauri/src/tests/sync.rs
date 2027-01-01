//! Reading folders and sending changes, against a scripted mail server.

use deskpost_core::model::*;
use deskpost_core::{Part, Store};
use deskpost_mail::testing::{Script, Step, TestCert, serve, signed_in, step};
use deskpost_mail::{Endpoint, ImapSession, RemoteFolder};

use std::ops::RangeInclusive;
use std::sync::atomic::Ordering;
use std::time::Duration;

use tokio::time::{Instant, sleep, timeout};

use super::{App, account, app, app_with, open_inbox, receive};
use crate::state::{Event, lock, now};
use crate::sync::{Signal, connect_and_watch, send_changes, something_to_do, sync_folder};
use crate::vault::mail_key;

const OK: &str = "{tag} OK done\r\n";
const NONE: &str = "* SEARCH\r\n{tag} OK done\r\n";

async fn connect(steps: Vec<Step>) -> (ImapSession, Script) {
    let mut all = vec![step("STARTTLS", OK).then_tls()];
    all.extend(signed_in("MOVE UIDPLUS", steps));
    let cert = TestCert::self_signed("localhost");
    let script = serve(&cert, TlsMode::Loopback, "* OK ready\r\n", all).await;
    let mut endpoint = Endpoint::from(&account("a"));
    endpoint.imap.port = script.port;
    let password = Secret("p".into());
    let session = ImapSession::connect(&endpoint, &password).await.unwrap();
    (session, script)
}

fn select(validity: u32, uid_next: u32) -> Step {
    step(
        "SELECT \"INBOX\"",
        format!(
            "* 9 EXISTS\r\n* OK [UIDVALIDITY {validity}] ok\r\n* OK [UIDNEXT {uid_next}] ok\r\n{{tag}} OK [READ-WRITE] done\r\n"
        ),
    )
}

/// The steps that find and download one message.
fn download(after: u32, uid: u32) -> Vec<Step> {
    let mut steps = vec![search(after, &uid.to_string())];
    steps.extend(fetch(uid..=uid));
    steps
}

fn search(after: u32, found: &str) -> Step {
    step(
        &format!("UID SEARCH UNDELETED UNDRAFT UID {}:*", after + 1),
        format!("* SEARCH {found}\r\n{{tag}} OK done\r\n"),
    )
}

/// The steps that download messages which were found before.
fn fetch(uids: RangeInclusive<u32>) -> [Step; 2] {
    let (first, last) = (uids.start(), uids.end());
    let set = if first == last {
        first.to_string()
    } else {
        format!("{first}:{last}")
    };
    let mut sizes = String::new();
    let mut bodies = String::new();
    for uid in uids {
        let message = format!(
            "Message-ID: <{uid}@them.example>\r\nFrom: them@them.example\r\nSubject: Mail {uid}\r\n\r\nHi\r\n"
        );
        sizes += &format!("* 1 FETCH (UID {uid} RFC822.SIZE 90)\r\n");
        bodies += &format!(
            "* 1 FETCH (UID {uid} FLAGS () BODY[] {{{}}}\r\n{message})\r\n",
            message.len()
        );
    }
    [
        step(
            &format!("UID FETCH {set} (UID RFC822.SIZE)"),
            sizes + "{tag} OK done\r\n",
        ),
        step(
            &format!("UID FETCH {set} (UID FLAGS BODY.PEEK[])"),
            bodies + "{tag} OK done\r\n",
        ),
    ]
}

fn flags(first: u32, uids: &[u32]) -> Step {
    let lines: String = uids
        .iter()
        .map(|uid| format!("* 1 FETCH (UID {uid} FLAGS ())\r\n"))
        .collect();
    step(
        &format!("UID FETCH {first}:* (UID FLAGS)"),
        format!("{lines}{{tag}} OK done\r\n"),
    )
}

async fn read_inbox(app: &App, session: &mut ImapSession) -> Result<(), AppError> {
    let inbox = RemoteFolder {
        name: "INBOX".into(),
        role: FolderRole::Inbox,
    };
    let mut folders = vec![inbox.clone()];
    sync_folder(&app.core, &account("a"), session, &inbox, &mut folders).await
}

fn inbox_state(app: &App) -> FolderState {
    app.core.store.folder_states("a").unwrap().remove(0)
}

fn new_mail(app: &App) -> usize {
    let events = lock(&app.events);
    events
        .iter()
        .filter(|event| matches!(event, Event::NewMail(_)))
        .count()
}

/// Marks a conversation as read long enough ago for the change to be due.
fn mark_read(app: &App, thread: ThreadId) -> String {
    let applied = app
        .core
        .store
        .apply(&[thread], &ThreadAction::MarkRead, now() - 10_000);
    applied.unwrap().undo_token.unwrap()
}

fn stored(app: &App) -> Vec<String> {
    let query = ThreadQuery {
        view: View::Inbox,
        account_id: None,
        category_id: None,
        search: None,
        unread_only: false,
        cursor: None,
        limit: 200,
    };
    let page = app.core.store.threads(&query, now()).unwrap();
    page.items.into_iter().map(|t| t.subject).collect()
}

#[tokio::test]
async fn a_first_reading_starts_with_the_newest_and_goes_on_where_it_stopped() {
    let app = app();
    let every: Vec<String> = (1..=60).map(|uid| uid.to_string()).collect();
    let every = every.join(" ");
    let mut steps = vec![select(7, 70), select(7, 70), search(0, &every)];
    steps.extend(fetch(11..=60));
    steps.push(step("UID FETCH 1:10", "").then_close());
    let (mut session, script) = connect(steps).await;
    let error = read_inbox(&app, &mut session).await.unwrap_err();
    assert_eq!(error.code, "connection_lost");
    script.finish().await;
    let subjects = stored(&app);
    assert_eq!(subjects.len(), 50);
    assert!(subjects.contains(&"Mail 60".to_owned()));
    assert!(!subjects.contains(&"Mail 10".to_owned()));
    // Mail 61 to 69 is older than the days asked for, so it is not news later.
    assert_eq!(inbox_state(&app).last_uid, 69);

    // 70 has come in the meantime. It is news, and the rest is not.
    let mut steps = vec![select(7, 71), select(7, 71)];
    steps.extend(download(69, 70));
    steps.extend([select(7, 71), search(70, "")]);
    steps.extend([select(7, 71), search(0, &format!("{every} 70"))]);
    steps.extend(fetch(1..=10));
    steps.extend([select(7, 71), search(70, "")]);
    let still: Vec<u32> = (1..=60).chain([70]).collect();
    steps.extend([select(7, 71), flags(1, &still)]);
    let (mut session, script) = connect(steps).await;
    read_inbox(&app, &mut session).await.unwrap();
    drop(session);
    script.finish().await;
    assert_eq!(stored(&app).len(), 61);
    assert_eq!(new_mail(&app), 1);
    assert_eq!(inbox_state(&app).last_uid, 70);
}

#[tokio::test]
async fn mail_that_comes_during_the_first_reading_is_found_at_its_end() {
    let app = app();
    let mut steps = vec![select(7, 10), select(7, 10)];
    steps.extend(download(0, 6));
    // From now on only what is new, whatever its age.
    steps.push(select(7, 11));
    steps.extend(download(9, 10));
    steps.extend([select(7, 11), search(10, "")]);
    steps.extend([select(7, 11), flags(6, &[6, 10])]);
    let (mut session, script) = connect(steps).await;
    read_inbox(&app, &mut session).await.unwrap();
    drop(session);
    let said = script.finish().await;
    let searches = said.iter().filter(|line| line.starts_with("UID SEARCH"));
    let limited: Vec<bool> = searches.map(|line| line.contains("SINCE")).collect();
    assert_eq!(limited, [true, false, false]);
    assert_eq!(new_mail(&app), 1, "catching up is not news");
    assert_eq!(inbox_state(&app).last_uid, 10);
}

#[tokio::test]
async fn changes_go_out_while_a_folder_is_still_being_read() {
    let app = app();
    let thread = receive(&app.core, 4, "Lunch", None);
    mark_read(&app, thread);
    let mut steps = vec![select(1, 6), select(1, 6)];
    steps.extend(download(4, 5));
    steps.extend([
        step("UID STORE 4 +FLAGS.SILENT (\\Seen)", OK),
        select(1, 6),
        step("UID SEARCH UNDELETED UNDRAFT UID 6:*", NONE),
        select(1, 6),
        step("UID SEARCH UNDELETED UNDRAFT UID 1:*", NONE),
        select(1, 6),
        flags(4, &[4, 5]),
    ]);
    let (mut session, script) = connect(steps).await;
    read_inbox(&app, &mut session).await.unwrap();
    drop(session);
    script.finish().await;
}

#[tokio::test]
async fn a_renumbered_folder_is_read_again_before_anything_changes_in_it() {
    let app = app();
    let thread = receive(&app.core, 4, "Lunch", None);
    mark_read(&app, thread);
    // UID 4 is somebody else's message by now. Nothing may be stored for it.
    let find = "UID SEARCH HEADER Message-ID \"<4@them.example>\"";
    let steps = vec![
        select(2, 30),
        select(2, 30),
        select(2, 30),
        select(2, 30),
        step("UID SEARCH UNDELETED UNDRAFT UID 1:*", NONE),
        step(find, "* SEARCH 21\r\n{tag} OK done\r\n"),
        step("UID STORE 21 +FLAGS.SILENT (\\Seen)", OK),
    ];
    let (mut session, script) = connect(steps).await;
    let mut folders = Vec::new();
    let me = account("a");
    send_changes(&app.core, &me, &mut session, &mut folders)
        .await
        .unwrap();
    let state = inbox_state(&app);
    assert_eq!((state.uid_validity, state.last_uid), (2, 0));
    read_inbox(&app, &mut session).await.unwrap();
    send_changes(&app.core, &me, &mut session, &mut folders)
        .await
        .unwrap();
    drop(session);
    script.finish().await;
    assert!(app.notices().is_empty());
}

const DAY: i64 = 24 * 60 * 60 * 1000;

fn incoming(uid: u32, id: &str, subject: &str, date: i64) -> IncomingMessage {
    IncomingMessage {
        account_id: "a".into(),
        folder: "INBOX".into(),
        uid,
        message_id: Some(format!("<{id}@them.example>")),
        in_reply_to: None,
        references: Vec::new(),
        from: super::address("them@them.example"),
        reply_to: Vec::new(),
        to: vec![super::address("a@me.example")],
        cc: Vec::new(),
        subject: subject.into(),
        date,
        text: "Hi".into(),
        html: None,
        seen: false,
        flagged: false,
        list_id: None,
        list_unsubscribe: None,
        list_unsubscribe_post: false,
        attachments: Vec::new(),
    }
}

fn store_mail(app: &App, validity: u32, mail: IncomingMessage, at: i64) -> Vec<ThreadId> {
    let store = &app.core.store;
    let read = store
        .open_folder("a", "INBOX", FolderRole::Inbox, validity, 90)
        .unwrap();
    let report = store.store_read(&read, Part::New, vec![mail], at).unwrap();
    report.new_inbox_threads
}

/// An inbox that was read to the end. "Old" is UID 4, from before the days
/// that are read, and "Mail 9" is UID 9. Returns the conversation of "Old".
fn inbox_read_before(app: &App) -> ThreadId {
    let old = incoming(4, "4", "Old", now() - 200 * DAY);
    let old = store_mail(app, 1, old, now())[0];
    receive(&app.core, 9, "Mail 9", None);
    let read = open_inbox(&app.core);
    app.core.store.finish_days(&read, 10).unwrap();
    old
}

/// One message as the server gives it: `uid` there, with the ID of `mail`.
fn fetch_as(uid: u32, mail: u32) -> [Step; 2] {
    fetch_message(uid, mail, "")
}

fn fetch_message(uid: u32, mail: u32, headers: &str) -> [Step; 2] {
    let message = format!(
        "Message-ID: <{mail}@them.example>\r\nFrom: them@them.example\r\n{headers}Subject: Mail {mail}\r\n\r\nHi\r\n"
    );
    [
        step(
            &format!("UID FETCH {uid} (UID RFC822.SIZE)"),
            format!("* 2 FETCH (UID {uid} RFC822.SIZE 90)\r\n{{tag}} OK done\r\n"),
        ),
        step(
            &format!("UID FETCH {uid} (UID FLAGS BODY.PEEK[])"),
            format!(
                "* 2 FETCH (UID {uid} FLAGS () BODY[] {{{}}}\r\n{message})\r\n{{tag}} OK done\r\n",
                message.len()
            ),
        ),
    ]
}

/// A check that sees the new numbering from the start. "Mail 9" is UID 2 now.
/// "Old" is UID 1, and too old to be found. So is UID 4, which was the number
/// of "Old" and is now other mail that has been read.
fn read_afresh() -> Vec<Step> {
    let mut steps = vec![select(2, 5), select(2, 5), search(0, "2")];
    steps.extend(fetch_as(2, 9));
    steps.extend([select(2, 5), search(4, ""), select(2, 5)]);
    steps.push(step(
        "UID FETCH 2:* (UID FLAGS)",
        "* 1 FETCH (UID 2 FLAGS ())\r\n* 2 FETCH (UID 4 FLAGS (\\Seen))\r\n{tag} OK done\r\n",
    ));
    steps
}

/// Subjects in the inbox now, and whether "Old" is still stored a week after.
fn and_a_week_later(app: &App, old: ThreadId) -> (usize, bool) {
    let inbox = stored(app).len();
    let later = incoming(5, "later", "Later", now());
    store_mail(app, 2, later, now() + 8 * DAY);
    (inbox, app.core.store.thread(old).is_ok())
}

#[tokio::test]
async fn renumbering_seen_at_once_loses_nothing() {
    let app = app();
    let old = inbox_read_before(&app);
    let (mut session, script) = connect(read_afresh()).await;
    read_inbox(&app, &mut session).await.unwrap();
    drop(session);
    script.finish().await;
    assert_eq!(and_a_week_later(&app, old), (2, true));
}

#[tokio::test]
async fn renumbering_before_the_flags_are_listed_loses_nothing() {
    let app = app();
    let old = inbox_read_before(&app);
    let mut steps = vec![select(1, 10), select(1, 10), search(9, ""), select(2, 5)];
    steps.extend(read_afresh());
    let (mut session, script) = connect(steps).await;
    read_inbox(&app, &mut session).await.unwrap();
    drop(session);
    script.finish().await;
    let counts = app.core.store.counts(Some("a"), now()).unwrap();
    assert_eq!(counts.inbox_unread, 2, "nobody read these");
    assert_eq!(and_a_week_later(&app, old), (2, true));
}

#[tokio::test]
async fn renumbering_before_older_mail_is_listed_loses_nothing() {
    let app = app();
    let old = inbox_read_before(&app);
    set_days(&app, 120);
    let mut steps = vec![select(1, 10), select(1, 10), search(9, ""), select(2, 6)];
    // UID 4 is another message by now.
    steps.extend([select(2, 6), select(2, 6), search(0, "4")]);
    steps.extend(fetch_as(4, 50));
    steps.extend([select(2, 6), search(5, ""), select(2, 6), flags(4, &[4])]);
    let (mut session, script) = connect(steps).await;
    read_inbox(&app, &mut session).await.unwrap();
    drop(session);
    script.finish().await;
    assert_eq!(and_a_week_later(&app, old), (3, true));
}

#[tokio::test]
async fn a_server_that_keeps_renumbering_is_an_error_and_loses_nothing() {
    let app = app();
    let old = inbox_read_before(&app);
    let steps = (2..=5).map(|validity| select(validity, 3)).collect();
    let (mut session, script) = connect(steps).await;
    let error = read_inbox(&app, &mut session).await.unwrap_err();
    assert!(error.retryable, "{error:?}");
    assert_eq!(error.code, deskpost_mail::RENUMBERED);
    drop(session);
    script.finish().await;
    assert_eq!(and_a_week_later(&app, old), (2, true));
}

/// A check that downloads "Mail 10". The next step opens the folder again.
fn mail_10_arrives() -> Vec<Step> {
    let mut steps = vec![select(1, 11), select(1, 11)];
    steps.extend(download(9, 10));
    steps
}

#[tokio::test]
async fn new_mail_is_announced_although_the_check_is_cut_off_afterwards() {
    let app = app();
    inbox_read_before(&app);
    let mut steps = mail_10_arrives();
    steps.extend([select(1, 11), search(10, "")]);
    steps.push(step("SELECT", "").then_close());
    let (mut session, script) = connect(steps).await;
    read_inbox(&app, &mut session).await.unwrap_err();
    script.finish().await;
    assert_eq!(new_mail(&app), 1);
}

/// The conversations that were announced, in order.
fn announced(app: &App) -> Vec<ThreadId> {
    let events = lock(&app.events);
    let news = events.iter().filter_map(|event| match event {
        Event::NewMail(threads) => Some(threads.clone()),
        _ => None,
    });
    news.flatten().collect()
}

#[tokio::test]
async fn new_mail_is_announced_although_the_connection_ends_while_more_is_looked_for() {
    let app = app();
    inbox_read_before(&app);
    let mut steps = mail_10_arrives();
    steps.push(step("SELECT", "").then_close());
    let (mut session, script) = connect(steps).await;
    let error = read_inbox(&app, &mut session).await.unwrap_err();
    assert_eq!(error.code, "connection_lost");
    script.finish().await;
    assert!(stored(&app).contains(&"Mail 10".to_owned()));
    assert_eq!(announced(&app).len(), 1);
}

#[tokio::test]
async fn new_mail_is_announced_once_when_the_folder_is_renumbered_after_it() {
    let app = app();
    inbox_read_before(&app);
    let mut steps = mail_10_arrives();
    // Read afresh, "Mail 10" is UID 3.
    steps.extend([select(2, 4), select(2, 4), select(2, 4), search(0, "3")]);
    steps.extend(fetch_as(3, 10));
    steps.extend([select(2, 4), search(3, ""), select(2, 4), flags(3, &[3])]);
    let (mut session, script) = connect(steps).await;
    read_inbox(&app, &mut session).await.unwrap();
    drop(session);
    script.finish().await;
    assert_eq!(stored(&app).len(), 3);
    assert_eq!(announced(&app).len(), 1);
}

#[tokio::test]
async fn a_conversation_is_not_announced_again_when_its_folder_is_read_again() {
    let app = app();
    inbox_read_before(&app);
    let mut steps = mail_10_arrives();
    steps.extend([select(2, 4), select(2, 4), select(2, 4), search(0, "3")]);
    steps.extend(fetch_as(3, 10));
    // An answer to "Mail 10" has come by then.
    let answer = "In-Reply-To: <10@them.example>\r\n";
    steps.extend([select(2, 5), search(3, "4")]);
    steps.extend(fetch_message(4, 11, answer));
    steps.extend([select(2, 5), search(4, ""), select(2, 5), flags(3, &[3, 4])]);
    let (mut session, script) = connect(steps).await;
    read_inbox(&app, &mut session).await.unwrap();
    drop(session);
    script.finish().await;
    assert_eq!(
        stored(&app).len(),
        3,
        "the answer is in the same conversation"
    );
    assert_eq!(announced(&app).len(), 1);
}

fn set_days(app: &App, sync_days: u32) {
    let settings = Settings {
        sync_days,
        ..Settings::default()
    };
    app.core.store.save_settings(&settings).unwrap();
}

/// The steps of a search that finds nothing, on a folder opened again.
fn nothing_after(uid: u32) -> [Step; 2] {
    let search = format!("UID SEARCH UNDELETED UNDRAFT UID {}:*", uid + 1);
    [select(1, 200), step(&search, NONE)]
}

#[tokio::test]
async fn new_mail_does_not_wait_while_older_mail_is_fetched() {
    let app = app();
    receive(&app.core, 100, "Known", None);
    let read = open_inbox(&app.core);
    app.core.store.finish_days(&read, 101).unwrap();
    set_days(&app, 365);
    let mut steps = vec![select(1, 101)];
    steps.extend(nothing_after(100));
    steps.push(select(1, 101));
    steps.extend(download(0, 10));
    // 101 has arrived in the meantime, and comes before the rest.
    steps.push(select(1, 102));
    steps.extend(download(100, 101));
    steps.extend(nothing_after(101));
    steps.push(step("SELECT", "").then_close());
    let (mut session, script) = connect(steps).await;
    read_inbox(&app, &mut session).await.unwrap_err();
    script.finish().await;
    assert_eq!(new_mail(&app), 1, "announced at once, and only the new one");
    assert_eq!(inbox_state(&app).last_uid, 101);

    // Back to fewer days. Mail 10 is stored, so it is still followed: here it
    // was archived elsewhere.
    set_days(&app, 90);
    let mut steps = vec![select(1, 102)];
    steps.extend(nothing_after(101));
    steps.extend([select(1, 102), flags(10, &[100, 101])]);
    let (mut session, script) = connect(steps).await;
    read_inbox(&app, &mut session).await.unwrap();
    drop(session);
    script.finish().await;
    let mut subjects = stored(&app);
    subjects.sort();
    assert_eq!(subjects, ["Known", "Mail 101"]);
}

#[tokio::test]
async fn a_change_that_cannot_be_placed_is_dropped_with_a_notice() {
    let app = app();
    let thread = receive(&app.core, 4, "Lunch", None);
    // Made more than a week ago, in a folder that was renumbered since.
    let long_ago = now() - 8 * 24 * 60 * 60 * 1000;
    let action = ThreadAction::MarkRead;
    app.core.store.apply(&[thread], &action, long_ago).unwrap();
    let find = "UID SEARCH HEADER Message-ID \"<4@them.example>\"";
    let steps = vec![
        select(2, 30),
        select(2, 30),
        step("UID SEARCH UNDELETED UNDRAFT UID 1:*", NONE),
        step(find, NONE),
    ];
    let (mut session, script) = connect(steps).await;
    read_inbox(&app, &mut session).await.unwrap();
    drop(session);
    script.finish().await;
    assert_eq!(app.notices().len(), 1);
    assert!(app.notices()[0].contains("could not be carried out"));
}

#[tokio::test]
async fn a_change_without_an_answer_is_undone_with_its_reverse() {
    let app = app();
    let thread = receive(&app.core, 4, "Lunch", None);
    let token = mark_read(&app, thread);
    let (mut session, script) =
        connect(vec![select(1, 6), step("UID STORE 4", "").then_close()]).await;
    let sent = send_changes(&app.core, &account("a"), &mut session, &mut Vec::new()).await;
    assert_eq!(sent.unwrap_err().code, "connection_lost");
    script.finish().await;
    let later = now() + 3_600_000;
    app.core.store.undo(&token, later).unwrap();
    let queued = app.core.store.remote_ops("a", later + 60_000, 9).unwrap();
    let changes: Vec<_> = queued.into_iter().map(|op| op.change).collect();
    assert_eq!(
        changes,
        [true, false].map(|value| RemoteChange::SetSeen { value })
    );
}

/// Reads an empty inbox, then the first message that arrives in it.
async fn first_mail_arrives(app: &App) -> Vec<String> {
    let empty = |uid_next| {
        step(
            "SELECT \"INBOX\"",
            format!(
                "* 0 EXISTS\r\n* OK [UIDVALIDITY 7] ok\r\n* OK [UIDNEXT {uid_next}] ok\r\n{{tag}} OK [READ-WRITE] done\r\n"
            ),
        )
    };
    let mut steps = vec![empty(1), empty(1)];
    steps.extend([select(7, 2), select(7, 2)]);
    steps.extend(download(0, 1));
    steps.extend([
        select(7, 2),
        step("UID SEARCH UNDELETED UNDRAFT UID 2:*", NONE),
        select(7, 2),
        flags(1, &[1]),
    ]);
    let (mut session, script) = connect(steps).await;
    read_inbox(app, &mut session).await.unwrap();
    assert_eq!(new_mail(app), 0);
    read_inbox(app, &mut session).await.unwrap();
    assert_eq!(new_mail(app), 1);
    drop(session);
    script.finish().await
}

#[tokio::test]
async fn the_first_mail_in_an_empty_folder_is_news_whatever_its_age() {
    let said = first_mail_arrives(&app()).await;
    assert!(said.iter().all(|line| !line.contains("SINCE")), "{said:?}");
}

#[tokio::test]
async fn a_failed_round_of_ai_sorting_does_not_claim_to_have_ended() {
    let app = app();
    let opt_in = AccountPatch {
        ai_auto_sort: Some(true),
        ai_auto_sort_provider: Some(AiProvider::Openai),
        ..AccountPatch::default()
    };
    app.core.store.patch_account("a", &opt_in).unwrap();
    // There is no key, so the round fails before anything is sent.
    first_mail_arrives(&app).await;
    let notices = app.notices();
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(
        notices[0].starts_with(
            "Automatic AI sorting is still on, but it could not sort some new mail. The key for OpenAI is missing."
        ),
        "{}",
        notices[0]
    );
    assert!(app.core.store.account("a").unwrap().ai_auto_sort);
}

/// An app whose account "a" signs in to a server that plays `steps`.
async fn app_on_a_server(steps: Vec<Step>) -> (App, Script) {
    let folders = concat!(
        "* LIST () \"/\" \"INBOX\"\r\n",
        "* LIST (\\Sent) \"/\" \"Sent\"\r\n",
        "* LIST (\\Archive) \"/\" \"Archive\"\r\n",
        "{tag} OK done\r\n",
    );
    let mut all = vec![step("STARTTLS", OK).then_tls()];
    all.extend(signed_in("MOVE UIDPLUS IDLE", vec![step("LIST", folders)]));
    all.extend(steps);
    let cert = TestCert::self_signed("localhost");
    let script = serve(&cert, TlsMode::Loopback, "* OK ready\r\n", all).await;
    let mut me = account("a");
    me.imap.port = script.port;
    let store = Store::open_in_memory().unwrap();
    store.insert_account(&me).unwrap();
    let app = app_with(store);
    let password = Secret("p".into());
    app.core.vault.set(mail_key("a"), password).await.unwrap();
    (app, script)
}

fn select_empty(folder: &str) -> Step {
    step(
        &format!("SELECT \"{folder}\""),
        "* 0 EXISTS\r\n* OK [UIDVALIDITY 1] ok\r\n* OK [UIDNEXT 1] ok\r\n{tag} OK done\r\n",
    )
}

/// The steps that look into empty folders, each opened to see and to search.
fn look_into(folders: &[&str]) -> Vec<Step> {
    let twice = folders.iter().flat_map(|name| [*name, *name]);
    twice.map(select_empty).collect()
}

/// As after an earlier check of every folder.
fn opened_before(app: &App) {
    for (name, role) in [
        ("INBOX", FolderRole::Inbox),
        ("Sent", FolderRole::Sent),
        ("Archive", FolderRole::Archive),
    ] {
        let store = &app.core.store;
        let reading = store.open_folder("a", name, role, 1, 30).unwrap();
        store.finish_days(&reading, 1).unwrap();
    }
}

/// Runs one connection until the server closes it.
async fn watch(app: &App, signal: &Signal, checked_all: &mut Option<Instant>) {
    let mut failures = 0;
    let watching = connect_and_watch(&app.core, "a", signal, &mut failures, checked_all);
    let ended = timeout(Duration::from_secs(5), watching).await;
    let error = ended.expect("does not wait for its turn").unwrap_err();
    assert_eq!(error.code, "connection_lost");
}

#[tokio::test]
async fn a_new_connection_does_not_check_every_folder_again() {
    // One more than for a first reading: it also looks for new mail.
    let mut steps = vec![select_empty("INBOX"); 4];
    steps.push(step("IDLE", "").then_close());
    let (app, script) = app_on_a_server(steps).await;
    opened_before(&app);
    let earlier = Instant::now();
    let mut checked_all = Some(earlier);
    watch(&app, &Signal::default(), &mut checked_all).await;
    script.finish().await;
    assert_eq!(checked_all, Some(earlier));
}

#[tokio::test]
async fn an_undone_move_is_looked_for_without_checking_every_folder() {
    let mut steps = vec![select_empty("INBOX"); 4];
    steps.push(step("SELECT \"Archive\"", "").then_close());
    let (app, script) = app_on_a_server(steps).await;
    opened_before(&app);
    let store = &app.core.store;
    let thread = receive(&app.core, 4, "Lunch", None);
    let moved = store.apply(&[thread], &ThreadAction::Archive, now() - 10_000);
    for change in store.remote_ops("a", now(), 9).unwrap() {
        store.finish_op(change.id).unwrap();
    }
    // Its number in Archive is not known, so the way back has to find it there.
    let token = moved.unwrap().undo_token.unwrap();
    store.undo(&token, now()).unwrap();
    watch(&app, &Signal::default(), &mut Some(Instant::now())).await;
    script.finish().await;
}

#[tokio::test]
async fn a_folder_that_was_never_opened_does_not_wait_for_a_full_check() {
    let mut steps = look_into(&["INBOX"]);
    steps.push(step("SELECT \"Sent\"", "").then_close());
    let (app, script) = app_on_a_server(steps).await;
    watch(&app, &Signal::default(), &mut Some(Instant::now())).await;
    script.finish().await;
}

#[tokio::test]
async fn a_full_check_that_is_cut_off_is_made_up_for() {
    let mut steps = look_into(&["INBOX"]);
    steps.push(step("SELECT \"Sent\"", "").then_close());
    let (app, script) = app_on_a_server(steps).await;
    let signal = Signal::default();
    signal.full.store(true, Ordering::Relaxed);
    let mut checked_all = Some(Instant::now());
    watch(&app, &signal, &mut checked_all).await;
    script.finish().await;
    assert_eq!(checked_all, None, "the next connection checks every folder");
}

#[tokio::test]
async fn sync_now_ends_the_wait_and_keeps_the_connection() {
    let every = ["INBOX", "Sent", "Archive"];
    let mut steps = look_into(&every);
    steps.extend([
        select_empty("INBOX"),
        step("IDLE", "+ idling\r\n"),
        step("~DONE", OK),
    ]);
    steps.extend(look_into(&every));
    steps.push(step("SELECT \"INBOX\"", "").then_close());
    let (app, script) = app_on_a_server(steps).await;
    let signal = Signal::default();
    let ask = async {
        sleep(Duration::from_millis(500)).await;
        signal.full.store(true, Ordering::Relaxed);
        signal.wake.notify_one();
    };
    let mut checked_all = None;
    tokio::join!(watch(&app, &signal, &mut checked_all), ask);
    script.finish().await;
    assert!(checked_all.is_some());
}

#[tokio::test]
async fn a_change_in_another_account_does_not_wake_this_one() {
    let app = app();
    let thread = receive(&app.core, 4, "Lunch", None);
    let signal = Signal::default();
    let brief = Duration::from_millis(50);
    signal.wake.notify_one();
    let woken = timeout(brief, something_to_do(&app.core, "a", &signal)).await;
    assert!(woken.is_err(), "nothing waits to be sent");
    // Not due yet, as it can still be undone.
    let action = ThreadAction::MarkRead;
    app.core.store.apply(&[thread], &action, now()).unwrap();
    signal.wake.notify_one();
    let woken = timeout(brief, something_to_do(&app.core, "a", &signal)).await;
    woken.unwrap().unwrap();
}

#[tokio::test]
async fn a_full_check_that_was_asked_for_survives_a_failed_change() {
    let steps = vec![step("SELECT \"INBOX\"", "").then_close()];
    let (app, script) = app_on_a_server(steps).await;
    let store = &app.core.store;
    let thread = receive(&app.core, 4, "Lunch", None);
    store
        .apply(&[thread], &ThreadAction::Archive, now() - 10_000)
        .unwrap();
    let signal = Signal::default();
    signal.full.store(true, Ordering::Relaxed);
    let mut checked_all = Some(Instant::now());
    watch(&app, &signal, &mut checked_all).await;
    script.finish().await;
    assert_eq!(checked_all, None);
}

#[tokio::test]
async fn mail_that_comes_before_older_mail_is_listed_is_news() {
    // With older mail to read, and with none.
    for older in [Some(51..=100), None] {
        let app = app();
        receive(&app.core, 100, "Known", None);
        let read = open_inbox(&app.core);
        app.core.store.finish_days(&read, 101).unwrap();
        set_days(&app, 365);
        let first = older.as_ref().map_or(100, |uids| *uids.start());
        let listed: Vec<_> = (first..=101).map(|uid| uid.to_string()).collect();
        let listed = match older {
            Some(_) => listed.join(" "),
            None => "101".to_owned(),
        };
        let mut steps = vec![select(1, 101)];
        steps.extend(nothing_after(100));
        steps.extend([select(1, 102), search(0, &listed)]);
        if let Some(uids) = older {
            steps.extend(fetch(uids));
        }
        steps.push(select(1, 102));
        steps.extend(download(100, 101));
        steps.extend(nothing_after(101));
        steps.extend([select(1, 102), flags(first, &[100, 101])]);
        let (mut session, script) = connect(steps).await;
        read_inbox(&app, &mut session).await.unwrap();
        drop(session);
        script.finish().await;
        assert_eq!(new_mail(&app), 1);
    }
}
