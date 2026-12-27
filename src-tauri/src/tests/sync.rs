//! Reading folders and sending changes, against a scripted mail server.

use sortwren_core::model::*;
use sortwren_mail::testing::{Script, Step, TestCert, serve, signed_in, step};
use sortwren_mail::{Endpoint, ImapSession, RemoteFolder};

use super::{App, account, app, open_inbox, receive};
use crate::state::{Event, lock, now};
use crate::sync::{send_changes, sync_folder};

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
    let message = format!(
        "Message-ID: <{uid}@them.example>\r\nFrom: them@them.example\r\nSubject: Mail {uid}\r\n\r\nHi\r\n"
    );
    vec![
        step(
            &format!("UID SEARCH UNDELETED UNDRAFT UID {}:*", after + 1),
            format!("* SEARCH {uid}\r\n{{tag}} OK done\r\n"),
        ),
        step(
            &format!("UID FETCH {uid} (UID RFC822.SIZE)"),
            format!("* 1 FETCH (UID {uid} RFC822.SIZE 90)\r\n{{tag}} OK done\r\n"),
        ),
        step(
            &format!("UID FETCH {uid} (UID FLAGS BODY.PEEK[])"),
            format!(
                "* 1 FETCH (UID {uid} FLAGS () BODY[] {{{}}}\r\n{message})\r\n{{tag}} OK done\r\n",
                message.len()
            ),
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

#[tokio::test]
async fn a_first_reading_that_is_cut_off_goes_on_where_it_stopped() {
    let app = app();
    let mut steps = vec![select(7, 10), select(7, 10)];
    steps.extend(download(0, 4));
    steps.push(step("SELECT", "").then_close());
    let (mut session, script) = connect(steps).await;
    let error = read_inbox(&app, &mut session).await.unwrap_err();
    assert_eq!(error.code, "connection_lost");
    script.finish().await;
    assert_eq!(inbox_state(&app).last_uid, 0, "not finished");

    let mut steps = vec![select(7, 10), select(7, 10)];
    steps.extend(download(4, 6));
    steps.extend([
        select(7, 10),
        step("UID SEARCH UNDELETED UNDRAFT UID 7:*", NONE),
        select(7, 10),
        flags(4, &[4, 6]),
    ]);
    // From now on only what is new, whatever its age.
    steps.extend([select(7, 11), select(7, 11)]);
    steps.extend(download(9, 10));
    steps.extend([
        select(7, 11),
        step("UID SEARCH UNDELETED UNDRAFT UID 11:*", NONE),
        select(7, 11),
        flags(4, &[4, 6, 10]),
    ]);
    let (mut session, script) = connect(steps).await;
    read_inbox(&app, &mut session).await.unwrap();
    assert_eq!(inbox_state(&app).last_uid, 9, "older mail is not new later");
    assert_eq!(new_mail(&app), 0, "catching up is not news");
    read_inbox(&app, &mut session).await.unwrap();
    assert_eq!(inbox_state(&app).last_uid, 10);
    assert_eq!(new_mail(&app), 1);
    drop(session);
    let searches: Vec<bool> = script
        .finish()
        .await
        .iter()
        .filter(|line| line.starts_with("UID SEARCH"))
        .map(|line| line.contains("SINCE"))
        .collect();
    assert_eq!(searches, [true, true, false, false]);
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
    steps.extend(nothing_after(0));
    steps.extend([select(1, 102), flags(10, &[100, 101])]);
    let (mut session, script) = connect(steps).await;
    read_inbox(&app, &mut session).await.unwrap();
    drop(session);
    script.finish().await;
    let query = ThreadQuery {
        view: View::Inbox,
        account_id: None,
        category_id: None,
        search: None,
        unread_only: false,
        cursor: None,
        limit: 50,
    };
    let inbox = app.core.store.threads(&query, now()).unwrap().items;
    let mut subjects: Vec<_> = inbox.into_iter().map(|thread| thread.subject).collect();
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
