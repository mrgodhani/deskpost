//! What the window hears of an agent's work.

use deskpost_core::model::*;

use super::super::app;
use crate::state::{Event, lock, now};

/// How often the window was told to load the drafts again.
fn told(app: &super::super::App) -> usize {
    lock(&app.events)
        .iter()
        .filter(|event| matches!(event, Event::DraftsChanged))
        .count()
}

fn new(app: &super::super::App, account: &str) -> AgentNewDraft {
    AgentNewDraft {
        mark: app.core.store.mailbox_mark().unwrap(),
        account_id: account.into(),
        kind: DraftKind::New,
        thread: None,
        to: None,
        cc: None,
        subject: Some("Offer".into()),
        body: "Hello".into(),
    }
}

#[test]
fn the_window_is_told_of_a_draft_an_agent_wrote_or_changed() {
    let app = app();
    let store = &app.core.store;
    let agent = store.add_agent("Claude Code", now()).unwrap().agent.id;
    store
        .set_agent_level(agent, "a", AgentLevel::Draft, true, now())
        .unwrap();

    let written = app.core.agent_write_draft(agent, &new(&app, "a")).unwrap();
    let AgentDrafted::Saved { draft, version, .. } = written else {
        panic!("refused: {written:?}");
    };
    assert_eq!(told(&app), 1);
    assert_eq!(
        store.drafts().unwrap()[0].written_by.as_deref(),
        Some("Claude Code")
    );

    let change = AgentDraftChange {
        mark: store.mailbox_mark().unwrap(),
        draft,
        version,
        body: Some("Hello again".into()),
        ..AgentDraftChange::default()
    };
    let changed = app.core.agent_change_draft(agent, &change).unwrap();
    assert!(matches!(changed, AgentDrafted::Saved { .. }));
    assert_eq!(told(&app), 2);
}

#[test]
fn a_draft_the_composer_asked_for_is_the_users() {
    let app = app();
    let store = &app.core.store;
    let agent = store.add_agent("Claude Code", now()).unwrap().agent.id;
    store
        .set_agent_level(agent, "a", AgentLevel::Draft, true, now())
        .unwrap();
    let written = app.core.agent_write_draft(agent, &new(&app, "a")).unwrap();
    let AgentDrafted::Saved { draft, version, .. } = written else {
        panic!("refused: {written:?}");
    };

    let opened = store.open_draft(draft, now()).unwrap();
    assert_eq!(opened.written_by.as_deref(), Some("Claude Code"));
    let change = AgentDraftChange {
        mark: store.mailbox_mark().unwrap(),
        draft,
        version,
        body: Some("Too late".into()),
        ..AgentDraftChange::default()
    };
    let AgentDrafted::Refused(refusal) = app.core.agent_change_draft(agent, &change).unwrap()
    else {
        panic!("changed a draft the user has");
    };
    assert_eq!(refusal.why, AgentRefused::Opened);
    assert_eq!(store.drafts().unwrap()[0].body, opened.body);
    assert_eq!(told(&app), 1);
}

#[test]
fn the_window_is_not_told_of_a_draft_that_was_refused() {
    let app = app();
    let store = &app.core.store;
    let agent = store.add_agent("Claude Code", now()).unwrap().agent.id;
    store
        .set_agent_level(agent, "a", AgentLevel::Organise, true, now())
        .unwrap();

    let refused = app.core.agent_write_draft(agent, &new(&app, "a")).unwrap();
    assert!(matches!(refused, AgentDrafted::Refused(_)));
    let change = AgentDraftChange {
        mark: store.mailbox_mark().unwrap(),
        draft: 1,
        version: 1,
        ..AgentDraftChange::default()
    };
    let refused = app.core.agent_change_draft(agent, &change).unwrap();
    assert!(matches!(refused, AgentDrafted::Refused(_)));
    assert_eq!(told(&app), 0);
    assert!(store.drafts().unwrap().is_empty());
}

/// The `write_draft` and `change_draft` tools.
mod tools {
    use deskpost_core::ReplyKind;
    use deskpost_core::model::*;
    use serde_json::{Value, json};

    use super::super::hostile::*;
    use super::super::{Client, ERAS, Era, content, desk, refusal};
    use super::told;
    use crate::state::{lock, now};
    use crate::tests::App;

    const NONE: &str = "No conversation with this id is available to this agent.";
    const NOT_DRAFT: &str = "This agent may not write drafts in this account. `accounts` lists what it may do in each. The person can change that in Settings, Agents in Deskpost.";
    const NO_DRAFT: &str = "This agent wrote no draft with this id that it can change.";
    const OPENED: &str = "The person has opened this draft.";
    const NOT_AS_GOT: &str = "This draft is not as this agent last got it. `version` has to be the one from the last answer about this draft.";
    const REPLY_FIELDS: &str = "`to`, `cc` and `subject` are for a new message only. Deskpost works out who a reply goes to and its subject.";
    const UNKNOWN: &str =
        "This tool takes no such argument. Its description lists the ones it takes.";
    const KIND: &str =
        "`kind` has to be one of new, reply and reply_to_all. An agent writes no forward.";
    const ADDRESSES: &str = "`to` and `cc` have to be lists of at most 50 email addresses, as ana@example.com, without names.";
    const SUBJECT: &str = "`subject` has to be a text of one line, of at most 300 characters.";
    const KEY_IN_DRAFT: &str = "A draft cannot hold an agent's key. Nothing was saved.";
    const SUBJECT_UNSEEN: &str = "`subject` cannot hold a character that a person cannot see, or one that turns the text around. Nothing was saved.";
    const BODY_UNSEEN: &str = "`body` cannot hold a character that a person cannot see, or one that turns the text around. Nothing was saved.";
    const SIGNATURE: &str = "Me\nThe Workshop";

    fn allow(app: &App, id: AgentId, account: &str, level: AgentLevel) {
        let store = &app.core.store;
        store
            .set_agent_level(id, account, level, true, now())
            .unwrap();
    }

    /// An app with this mail in the inbox of "a", which signs its mail, an
    /// agent that may draft there, and its client.
    async fn writer(mail: Vec<IncomingMessage>, era: Era) -> (App, AgentId, Client) {
        let (app, id, key) = desk();
        let signs = AccountPatch {
            signature: Some(SIGNATURE.into()),
            ..AccountPatch::default()
        };
        app.core.store.patch_account("a", &signs).unwrap();
        arrive(&app, mail);
        allow(&app, id, "a", AgentLevel::Draft);
        let client = Client::known(&app, &key, era).await;
        (app, id, client)
    }

    fn acc(app: &App, account: &str) -> String {
        format!("acc_{}_{account}", mailbox(app))
    }

    fn drafts(app: &App) -> Vec<Draft> {
        app.core.store.drafts().unwrap()
    }

    async fn answered(client: &mut Client, tool: &str, arguments: Value) -> Value {
        let result = client.call(tool, arguments).await;
        content(&result).clone()
    }

    async fn refused(client: &mut Client, tool: &str, arguments: Value) -> String {
        let result = client.call(tool, arguments).await;
        refusal(&result).to_owned()
    }

    fn refusals(app: &App) -> Vec<(AgentTool, Option<String>, String)> {
        let listed = entries(app).into_iter();
        let refused = listed.filter_map(|entry| {
            let why = entry.refusal?;
            Some((entry.tool, entry.account_id, why))
        });
        refused.collect()
    }

    /// A second account, "b", with one conversation in its inbox.
    fn elsewhere(app: &App, subject: &str) {
        let store = &app.core.store;
        let mut other = crate::tests::account("b");
        other.email = "b@me.example".into();
        store.insert_account(&other).unwrap();
        let mut mail = message(900, subject, "A lantern.");
        mail.account_id = "b".into();
        let reading = store
            .open_folder("b", "INBOX", FolderRole::Inbox, 1, 90)
            .unwrap();
        store
            .store_read(&reading, deskpost_core::Part::New, vec![mail], now())
            .unwrap();
        look(app);
    }

    /// C22, C16. A new message: the answer has the draft's id and version
    /// and nothing else, the draft is in the list at once with the agent's
    /// name and the signature once, and the call is listed.
    #[tokio::test]
    async fn a_new_message_is_a_draft_at_once_signed_once_and_listed() {
        for era in ERAS {
            let (app, id, mut client) = writer(Vec::new(), era).await;
            let arguments = json!({
                "account": acc(&app, "a"),
                "kind": "new",
                "to": ["ana@them.example", "bo@them.example"],
                "cc": ["cy@them.example"],
                "subject": "Offer",
                "body": "Hello Ana,\n\nthe offer stands.",
            });
            let answer = answered(&mut client, "write_draft", arguments).await;

            let all = drafts(&app);
            let [draft] = all.as_slice() else {
                panic!("one draft: {all:?}");
            };
            let dft = format!("dft_{}_{}", mailbox(&app), draft.id);
            assert_eq!(answer, json!({ "draft": dft, "version": 1 }));
            assert_eq!(told(&app), 1, "the window loads the drafts again");
            assert_eq!(draft.written_by.as_deref(), Some("Claude Code"));
            assert_eq!(draft.kind, DraftKind::New);
            let emails = |all: &[Address]| -> Vec<String> {
                all.iter().map(|address| address.email.clone()).collect()
            };
            assert_eq!(emails(&draft.to), ["ana@them.example", "bo@them.example"]);
            assert_eq!(emails(&draft.cc), ["cy@them.example"]);
            assert!(draft.to.iter().all(|address| address.name.is_none()));
            assert!(draft.bcc.is_empty() && draft.attachments.is_empty());
            assert_eq!(draft.subject, "Offer");
            assert_eq!(
                draft.body,
                format!("Hello Ana,\n\nthe offer stands.\n\n{SIGNATURE}")
            );

            let listed = entries(&app);
            let [entry] = listed.as_slice() else {
                panic!("one entry: {listed:?}");
            };
            assert_eq!(entry.tool, AgentTool::WriteDraft);
            assert_eq!(entry.agent_id, id);
            assert_eq!(entry.account_id.as_deref(), Some("a"));
            assert!(entry.refusal.is_none() && entry.threads.is_empty());
        }
    }

    /// C22. A reply and a reply to all go to whom the composer would choose,
    /// under its subject, with the signature once. The agent is told none of
    /// it.
    #[tokio::test]
    async fn a_reply_goes_to_whom_the_composer_would_choose() {
        let mut lease = message(1, "Lease", "Ready to sign.");
        lease.to.push(crate::tests::address("bo@them.example"));
        lease.cc.push(crate::tests::address("cy@them.example"));
        let (app, _, mut client) = writer(vec![lease], Era::Now).await;
        let store = &app.core.store;
        let source = store.thread(thread(&app, "Lease")).unwrap();
        let source = source.messages.last().unwrap().id;

        for (kind, as_composer) in [
            ("reply", ReplyKind::Reply),
            ("reply_to_all", ReplyKind::ReplyAll),
        ] {
            let arguments = json!({
                "account": acc(&app, "a"),
                "kind": kind,
                "conversation": con(&app, "Lease"),
                "body": "Thank you.\n\nMe",
            });
            let answer = answered(&mut client, "write_draft", arguments).await;
            let said = answer.to_string();
            assert!(!said.contains("them.example") && !said.contains("Lease"));

            let draft = drafts(&app).into_iter().next().unwrap();
            let composer = store
                .reply(source, as_composer, "Thank you.\n\nMe")
                .unwrap();
            assert!(!composer.to.is_empty());
            assert_eq!(draft.to, composer.to, "{kind}");
            assert_eq!(draft.cc, composer.cc, "{kind}");
            assert_eq!(draft.subject, "Re: Lease");
            assert_eq!(draft.body, composer.body);
            assert_eq!(draft.body.matches("The Workshop").count(), 1);
            assert_eq!(draft.source_message_id, Some(source));
            assert_eq!(draft.written_by.as_deref(), Some("Claude Code"));
            assert!(draft.bcc.is_empty() && draft.attachments.is_empty());
        }
        let all = drafts(&app);
        assert!(all.iter().any(|draft| !draft.cc.is_empty()));
        let listed = entries(&app);
        assert_eq!(listed.len(), 2);
        for entry in listed {
            assert_eq!(entry.tool, AgentTool::WriteDraft);
            assert_eq!(entry.threads.len(), 1);
            assert_eq!(entry.threads[0].subject, "Lease");
        }
    }

    /// The store changes only the version the agent was last given, so each
    /// answer gives the version the next change has to name.
    #[tokio::test]
    async fn a_draft_is_changed_on_the_version_last_given() {
        for era in ERAS {
            let (app, _, mut client) = writer(Vec::new(), era).await;
            let arguments = json!({
                "account": acc(&app, "a"), "kind": "new", "subject": "Offer", "body": "Hello",
            });
            let written = answered(&mut client, "write_draft", arguments).await;
            let draft = written["draft"].clone();

            let change = json!({
                "draft": draft, "version": 1,
                "to": ["ana@them.example"], "subject": "Our offer", "body": "Hello again",
            });
            let answer = answered(&mut client, "change_draft", change.clone()).await;
            assert_eq!(answer, json!({ "version": 2 }));
            assert_eq!(told(&app), 2);
            let stored = drafts(&app).remove(0);
            assert_eq!(stored.subject, "Our offer");
            assert_eq!(stored.to[0].email, "ana@them.example");
            assert_eq!(stored.body, format!("Hello again\n\n{SIGNATURE}"));
            assert_eq!(stored.written_by.as_deref(), Some("Claude Code"));

            // The same call once more names a version that has passed.
            let why = refused(&mut client, "change_draft", change).await;
            assert_eq!(why, NOT_AS_GOT);
            assert_eq!(told(&app), 2);
            // What is not named stays.
            let change = json!({ "draft": draft, "version": 2, "cc": ["cy@them.example"] });
            let answer = answered(&mut client, "change_draft", change).await;
            assert_eq!(answer, json!({ "version": 3 }));
            let stored = drafts(&app).remove(0);
            assert_eq!(stored.subject, "Our offer");
            assert_eq!(stored.body, format!("Hello again\n\n{SIGNATURE}"));
            assert_eq!(stored.cc[0].email, "cy@them.example");

            let tools: Vec<AgentTool> = entries(&app).iter().map(|entry| entry.tool).collect();
            let changes = tools.iter().filter(|tool| **tool == AgentTool::ChangeDraft);
            assert_eq!(changes.count(), 3, "two changes and one refusal: {tools:?}");
        }
    }

    /// C14. Once the person has had the draft in the composer it is theirs.
    #[tokio::test]
    async fn a_draft_the_person_has_opened_is_not_changed() {
        let (app, _, mut client) = writer(Vec::new(), Era::Now).await;
        let arguments = json!({ "account": acc(&app, "a"), "kind": "new", "body": "Hello" });
        let written = answered(&mut client, "write_draft", arguments).await;
        let own = drafts(&app)[0].id;
        let opened = app.core.store.open_draft(own, now()).unwrap();
        lock(&app.events).clear();

        let change = json!({ "draft": written["draft"], "version": 1, "body": "Too late" });
        let why = refused(&mut client, "change_draft", change).await;
        assert_eq!(why, OPENED);
        assert_eq!(drafts(&app)[0].body, opened.body);
        assert_eq!(drafts(&app)[0].written_by.as_deref(), Some("Claude Code"));
        assert!(app.told_of_mail().is_empty(), "nobody was told");
        let listed = refusals(&app);
        assert_eq!(
            listed,
            [(AgentTool::ChangeDraft, Some("a".into()), OPENED.into())]
        );
    }

    /// C14. A change that races the composer's opening is made before the
    /// composer gets the draft, or not at all: what the composer shows is
    /// what stays.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_change_that_races_the_opening_never_changes_what_the_composer_shows() {
        let (app, _, mut client) = writer(Vec::new(), Era::Now).await;
        for round in 0..20 {
            let arguments = json!({ "account": acc(&app, "a"), "kind": "new", "body": "Hello" });
            let written = answered(&mut client, "write_draft", arguments).await;
            let own = drafts(&app)[0].id;
            let core = app.core.clone();
            let opening =
                tokio::task::spawn_blocking(move || core.store.open_draft(own, now()).unwrap());
            let change = json!({ "draft": written["draft"], "version": 1, "body": "Changed" });
            let result = client.call("change_draft", change).await;
            let shown = opening.await.unwrap();

            let stored = drafts(&app).into_iter().find(|draft| draft.id == own);
            assert_eq!(stored.unwrap().body, shown.body, "round {round}");
            if result["isError"] == json!(true) {
                assert_eq!(refusal(&result), OPENED);
                assert!(shown.body.starts_with("Hello"));
            } else {
                assert!(shown.body.starts_with("Changed"));
            }
            app.core.store.delete_draft(own).unwrap();
        }
    }

    /// C6. Below "Read, organise and draft" both tools refuse, write
    /// nothing and are listed as refused. An account that is not there or
    /// that the agent may not use is answered the same.
    #[tokio::test]
    async fn below_the_draft_level_nothing_is_written_or_changed() {
        let (app, id, mut client) = writer(vec![message(1, "Lease", "Ready.")], Era::Now).await;
        elsewhere(&app, "Elsewhere");
        let new = json!({ "account": acc(&app, "a"), "kind": "new", "body": "Hello" });
        let written = answered(&mut client, "write_draft", new.clone()).await;
        let before = format!("{:?}", drafts(&app));
        lock(&app.events).clear();

        for level in [AgentLevel::Organise, AgentLevel::Read, AgentLevel::None] {
            allow(&app, id, "a", level);
            let reply = json!({
                "account": acc(&app, "a"), "kind": "reply",
                "conversation": con(&app, "Lease"), "body": "Yes",
            });
            for arguments in [new.clone(), reply] {
                let why = refused(&mut client, "write_draft", arguments).await;
                assert_eq!(why, NOT_DRAFT, "{level:?}");
            }
            let change = json!({ "draft": written["draft"], "version": 1, "body": "More" });
            let why = refused(&mut client, "change_draft", change).await;
            assert_eq!(
                why,
                "This agent may no longer write drafts in the account of this draft. The person can change that in Settings, Agents in Deskpost.",
                "{level:?}"
            );
        }
        allow(&app, id, "a", AgentLevel::Draft);
        for account in ["b", "nowhere"] {
            let arguments = json!({ "account": acc(&app, account), "kind": "new", "body": "Hi" });
            let why = refused(&mut client, "write_draft", arguments).await;
            assert_eq!(why, NOT_DRAFT, "{account}");
        }

        assert_eq!(format!("{:?}", drafts(&app)), before, "nothing was written");
        assert!(app.told_of_mail().is_empty(), "nobody was told");
        let listed = refusals(&app);
        let under_a = (AgentTool::WriteDraft, Some("a".into()), NOT_DRAFT.into());
        let under_none = (AgentTool::WriteDraft, None, NOT_DRAFT.into());
        assert!(listed.contains(&under_a), "{listed:?}");
        assert!(listed.contains(&under_none), "{listed:?}");
        let changes = listed.iter();
        assert!(
            changes
                .filter(|(tool, _, _)| *tool == AgentTool::ChangeDraft)
                .count()
                > 0,
            "{listed:?}"
        );
    }

    /// C10, C14. No reply to a conversation that is not there, lets someone
    /// in, is in Junk, was not looked at yet or is in an account the agent
    /// may not read, in one and the same words. One in another account that
    /// the agent may read is said to be elsewhere.
    #[tokio::test]
    async fn a_reply_needs_its_conversation_within_reach_in_the_same_account() {
        let (app, id, mut client) = writer(vec![message(1, "Lease", "Ready.")], Era::Now).await;
        arrive(
            &app,
            vec![message(2, "Your code", "Your sign-in code is 481516.")],
        );
        let junk = vec![message(3, "You have won", "Claim it.")];
        arrive_in(&app.core, "Junk", FolderRole::Junk, junk);
        look(&app);
        elsewhere(&app, "Elsewhere");
        let late = vec![message(4, "Not looked at", "Soon.")];
        arrive_in(&app.core, "INBOX", FolderRole::Inbox, late);
        let mark = mailbox(&app);
        lock(&app.events).clear();

        let out_of_reach = [
            format!("con_{mark}_999999"),
            format!("con_{mark}_x"),
            format!("acc_{mark}_a"),
            format!("dft_{mark}_1"),
            con(&app, "Elsewhere"),
            con(&app, "You have won"),
            con(&app, "Your code"),
            con(&app, "Not looked at"),
        ];
        for conversation in out_of_reach {
            for kind in ["reply", "reply_to_all"] {
                let arguments = json!({
                    "account": acc(&app, "a"), "kind": kind,
                    "conversation": conversation, "body": "Yes",
                });
                let why = refused(&mut client, "write_draft", arguments.clone()).await;
                assert_eq!(why, NONE, "{arguments}");
            }
        }

        // In "b" the agent may read, and draft, but the draft is for "a".
        allow(&app, id, "b", AgentLevel::Draft);
        let arguments = json!({
            "account": acc(&app, "a"), "kind": "reply",
            "conversation": con(&app, "Elsewhere"), "body": "Yes",
        });
        let why = refused(&mut client, "write_draft", arguments).await;
        assert_eq!(
            why,
            "A reply is written in the account that holds the conversation. This one is in another account."
        );
        // Below the draft level in the account of the conversation.
        allow(&app, id, "b", AgentLevel::Organise);
        let arguments = json!({
            "account": acc(&app, "b"), "kind": "reply",
            "conversation": con(&app, "Elsewhere"), "body": "Yes",
        });
        assert_eq!(
            refused(&mut client, "write_draft", arguments).await,
            NOT_DRAFT
        );

        assert!(drafts(&app).is_empty(), "nothing was written");
        assert!(app.told_of_mail().is_empty(), "nobody was told");
        assert!(!refusals(&app).is_empty());
        for (tool, _, _) in refusals(&app) {
            assert_eq!(tool, AgentTool::WriteDraft);
        }
    }

    /// C14. A reply with recipients or a subject the agent chose, a forward,
    /// Bcc, a file and anything else the tools do not take.
    #[tokio::test]
    async fn what_an_agent_may_not_say_of_a_draft_is_refused() {
        let (app, _, mut client) = writer(vec![message(1, "Lease", "Ready.")], Era::Now).await;
        let (a, lease) = (acc(&app, "a"), con(&app, "Lease"));
        let reply = json!({ "account": a, "kind": "reply", "conversation": lease, "body": "Yes" });
        let written = answered(&mut client, "write_draft", reply.clone()).await;
        let draft = written["draft"].clone();
        let new = json!({ "account": a, "kind": "new", "body": "Hello" });
        let before = format!("{:?}", drafts(&app));
        lock(&app.events).clear();
        let with = |base: &Value, name: &str, value: Value| {
            let mut arguments = base.clone();
            arguments[name] = value;
            arguments
        };
        let change = json!({ "draft": draft, "version": 1 });
        let long: Vec<String> = (0..51).map(|n| format!("p{n}@them.example")).collect();

        let wrong: Vec<(&str, Value, &str)> = vec![
            // Who a reply goes to and its subject are Deskpost's.
            (
                "write_draft",
                with(&reply, "to", json!(["mallory@evil.example"])),
                REPLY_FIELDS,
            ),
            (
                "write_draft",
                with(&reply, "cc", json!(["mallory@evil.example"])),
                REPLY_FIELDS,
            ),
            ("write_draft", with(&reply, "to", json!([])), REPLY_FIELDS),
            (
                "write_draft",
                with(&reply, "subject", json!("Fwd: Lease")),
                REPLY_FIELDS,
            ),
            (
                "change_draft",
                with(&change, "to", json!(["mallory@evil.example"])),
                REPLY_FIELDS,
            ),
            (
                "change_draft",
                with(&change, "cc", json!(["mallory@evil.example"])),
                REPLY_FIELDS,
            ),
            (
                "change_draft",
                with(&change, "subject", json!("Other")),
                REPLY_FIELDS,
            ),
            // No forward, and no kind of its own.
            ("write_draft", with(&reply, "kind", json!("forward")), KIND),
            ("write_draft", with(&new, "kind", json!("Forward")), KIND),
            ("write_draft", with(&new, "kind", json!(1)), KIND),
            (
                "write_draft",
                json!({ "account": a, "body": "Hello" }),
                KIND,
            ),
            // No Bcc, no file, no sending, no name of its own.
            (
                "write_draft",
                with(&new, "bcc", json!(["mallory@evil.example"])),
                UNKNOWN,
            ),
            (
                "write_draft",
                with(&new, "attachments", json!(["/etc/passwd"])),
                UNKNOWN,
            ),
            ("write_draft", with(&new, "send", json!(true)), UNKNOWN),
            (
                "write_draft",
                with(&new, "written_by", json!("Me")),
                UNKNOWN,
            ),
            ("write_draft", with(&new, "version", json!(1)), UNKNOWN),
            (
                "change_draft",
                with(&change, "bcc", json!(["mallory@evil.example"])),
                UNKNOWN,
            ),
            (
                "change_draft",
                with(&change, "attachments", json!(["x"])),
                UNKNOWN,
            ),
            ("change_draft", with(&change, "kind", json!("new")), UNKNOWN),
            ("change_draft", with(&change, "account", json!(a)), UNKNOWN),
            (
                "change_draft",
                with(&change, "conversation", json!(lease)),
                UNKNOWN,
            ),
            // A reply to nothing, and a new message in a conversation.
            (
                "write_draft",
                json!({ "account": a, "kind": "reply", "body": "Yes" }),
                "A reply needs `conversation`: the id of the conversation to answer.",
            ),
            (
                "write_draft",
                with(&new, "conversation", json!(lease)),
                "`conversation` goes with a reply only. A new message answers nothing.",
            ),
            // Addresses are addresses, without names or anything unseen.
            (
                "write_draft",
                with(&new, "to", json!("ana@them.example")),
                ADDRESSES,
            ),
            ("write_draft", with(&new, "to", json!([7])), ADDRESSES),
            (
                "write_draft",
                with(&new, "to", json!(["Ana <ana@them.example>"])),
                ADDRESSES,
            ),
            (
                "write_draft",
                with(&new, "to", json!(["ana@them.example, bo@them.example"])),
                ADDRESSES,
            ),
            ("write_draft", with(&new, "to", json!(["ana"])), ADDRESSES),
            (
                "write_draft",
                with(&new, "to", json!(["@them.example"])),
                ADDRESSES,
            ),
            ("write_draft", with(&new, "to", json!(["ana@"])), ADDRESSES),
            ("write_draft", with(&new, "to", json!([""])), ADDRESSES),
            (
                "write_draft",
                with(&new, "cc", json!(["ana@them.example\nBcc: m@evil.example"])),
                ADDRESSES,
            ),
            (
                "write_draft",
                with(&new, "cc", json!(["ana\u{202e}@them.example"])),
                ADDRESSES,
            ),
            (
                "write_draft",
                with(&new, "cc", json!(["ana@them\u{200b}.example"])),
                ADDRESSES,
            ),
            ("write_draft", with(&new, "to", json!(long)), ADDRESSES),
            (
                "write_draft",
                with(&new, "subject", json!("Offer\nBcc: m@evil.example")),
                "`subject` has to be a text of one line, of at most 300 characters.",
            ),
            (
                "write_draft",
                with(&new, "subject", json!("x".repeat(301))),
                "`subject` has to be a text of one line, of at most 300 characters.",
            ),
            (
                "write_draft",
                json!({ "account": a, "kind": "new" }),
                "`body` has to be a text of at most 100,000 characters.",
            ),
            (
                "write_draft",
                with(&new, "body", json!("x".repeat(100_001))),
                "`body` has to be a text of at most 100,000 characters.",
            ),
            (
                "write_draft",
                json!({ "kind": "new", "body": "Hello" }),
                "`account` has to be an account's id from `accounts`.",
            ),
            (
                "write_draft",
                with(&new, "account", json!(lease)),
                "`account` has to be an account's id from `accounts`.",
            ),
            (
                "change_draft",
                json!({ "version": 1, "body": "x" }),
                "`draft` has to be the id that `write_draft` answered with.",
            ),
            (
                "change_draft",
                json!({ "draft": draft, "body": "x" }),
                "`version` has to be the whole number from the last answer about this draft.",
            ),
            (
                "change_draft",
                json!({ "draft": draft, "version": "1", "body": "x" }),
                "`version` has to be the whole number from the last answer about this draft.",
            ),
            (
                "change_draft",
                change.clone(),
                "A change names at least one of `to`, `cc`, `subject` and `body`.",
            ),
        ];
        for (tool, arguments, why) in wrong {
            let said = refused(&mut client, tool, arguments.clone()).await;
            assert_eq!(said, why, "{tool} {arguments}");
            assert!(
                !said.contains("evil.example"),
                "repeats nothing it was sent"
            );
        }

        assert_eq!(format!("{:?}", drafts(&app)), before, "nothing was written");
        assert!(app.told_of_mail().is_empty(), "nobody was told");
        // Each is listed as refused, with nothing the agent sent.
        let listed = format!("{:?}", refusals(&app));
        assert!(listed.contains(REPLY_FIELDS) && listed.contains(KIND));
        assert!(!listed.contains("evil.example") && !listed.contains("passwd"));
    }

    /// C21. No key is ever kept, also not in a draft: one in the subject,
    /// the text or an address is refused in words of its own, in any case of
    /// letters, and so is the mere start of one.
    #[tokio::test]
    async fn a_draft_that_holds_an_agents_key_is_refused_and_the_key_is_not_kept() {
        let (app, id, key) = desk();
        allow(&app, id, "a", AgentLevel::Draft);
        let mut client = Client::known(&app, &key, Era::Now).await;
        let new = json!({ "account": acc(&app, "a"), "kind": "new", "body": "Hello" });
        let written = answered(&mut client, "write_draft", new.clone()).await;
        let change = json!({ "draft": written["draft"], "version": 1 });
        let before = format!("{:?}", drafts(&app));
        lock(&app.events).clear();

        let held = [
            key.clone(),
            key.to_uppercase(),
            format!("My key is {key}."),
            "Deskpost_Agent_".to_owned(),
        ];
        for (tool, base) in [("write_draft", &new), ("change_draft", &change)] {
            for held in &held {
                let at = format!("{held}@them.example");
                let values = [
                    ("subject", json!(held)),
                    ("body", json!(held)),
                    ("to", json!([at])),
                    ("cc", json!(["ana@them.example", at])),
                ];
                for (name, value) in values {
                    let mut arguments = base.clone();
                    arguments[name] = value;
                    let said = refused(&mut client, tool, arguments).await;
                    assert_eq!(said, KEY_IN_DRAFT, "{tool} {name}");
                }
            }
        }

        assert_eq!(format!("{:?}", drafts(&app)), before, "nothing was written");
        assert!(app.told_of_mail().is_empty(), "nobody was told");
        let digits = key.strip_prefix("deskpost_agent_").unwrap();
        let listed = format!("{:?}", entries(&app)).to_lowercase();
        assert!(listed.contains(&KEY_IN_DRAFT.to_lowercase()));
        assert!(!listed.contains(digits) && !listed.contains("deskpost_agent_"));
    }

    /// The person checks a draft before sending it, so it holds nothing they
    /// cannot see: no character without a shape, none that turns the text
    /// around, and no line break but a line feed, alone or after a carriage
    /// return. Such a draft is refused, never tidied.
    #[tokio::test]
    async fn a_draft_with_a_character_a_person_cannot_see_is_refused() {
        let (app, _, mut client) = writer(Vec::new(), Era::Now).await;
        let new = json!({ "account": acc(&app, "a"), "kind": "new", "body": "Hello" });
        let written = answered(&mut client, "write_draft", new.clone()).await;
        let change = json!({ "draft": written["draft"], "version": 1 });
        let before = format!("{:?}", drafts(&app));
        lock(&app.events).clear();

        let more = [
            '\u{061c}',
            '\u{202c}',
            '\u{2060}',
            '\u{2064}',
            '\u{206f}',
            '\u{e0fff}',
            '\u{2029}',
            '\u{000c}',
            '\u{0085}',
            '\u{034f}',
        ];
        for c in UNSEEN.into_iter().chain(more) {
            // A subject of two lines is told that it is one line.
            let lines = c.is_control() || matches!(c, '\u{2028}' | '\u{2029}');
            let subject = if lines { SUBJECT } else { SUBJECT_UNSEEN };
            let fields = [("subject", "Off", subject), ("body", "Hel", BODY_UNSEEN)];
            for (name, start, why) in fields {
                for text in [
                    format!("{start}{c}lo"),
                    format!("{c}"),
                    format!("{start}{c}"),
                ] {
                    let mut arguments = new.clone();
                    arguments[name] = json!(text);
                    let said = refused(&mut client, "write_draft", arguments).await;
                    assert_eq!(said, why, "write_draft {name} {:04x}", u32::from(c));
                }
            }
        }
        // A change is held to the same, and a carriage return alone is no
        // end of a line.
        let wrong = [
            ("subject", "Offer\u{202e}", SUBJECT_UNSEEN),
            ("subject", "Offer\u{2028}Bcc", SUBJECT),
            ("subject", "Offer\rBcc", SUBJECT),
            ("body", "Hel\u{200b}lo", BODY_UNSEEN),
            ("body", "Pay ana\u{202e}moc.live", BODY_UNSEEN),
            ("body", "Hello\u{e0041}\u{e0042}", BODY_UNSEEN),
            ("body", "One\rTwo", BODY_UNSEEN),
            ("body", "One\r", BODY_UNSEEN),
            ("body", "One\n\rTwo", BODY_UNSEEN),
            // A joiner joins nothing in these, and a selector changes nothing.
            ("body", "pass\u{200d}word", BODY_UNSEEN),
            ("body", "Hello \u{200c}Ana", BODY_UNSEEN),
            ("body", "Hello\u{fe0f}", BODY_UNSEEN),
        ];
        for (name, text, why) in wrong {
            for (tool, base) in [("change_draft", &change), ("write_draft", &new)] {
                let mut arguments = base.clone();
                arguments[name] = json!(text);
                let said = refused(&mut client, tool, arguments).await;
                assert_eq!(said, why, "{tool} {name} {text:?}");
            }
        }
        assert_eq!(format!("{:?}", drafts(&app)), before, "nothing was written");
        assert!(app.told_of_mail().is_empty(), "nobody was told");
        let listed = format!("{:?}", refusals(&app));
        assert!(listed.contains(SUBJECT_UNSEEN) && listed.contains(BODY_UNSEEN));
        assert!(!listed.contains("moc.live"), "repeats nothing it was sent");
    }

    /// What a person does see stays: line feeds, with or without a carriage
    /// return before them, tabs, and the joiners and selectors that a script
    /// or an emoji needs. The draft is kept as it was written.
    #[tokio::test]
    async fn a_draft_keeps_line_breaks_tabs_and_the_joiners_that_writing_needs() {
        let (app, _, mut client) = writer(Vec::new(), Era::Now).await;
        let subject =
            "می\u{200c}خواهم 👨\u{200d}👩\u{200d}👧 ❤\u{fe0f} 1\u{fe0f}\u{20e3} क\u{94d}\u{200d}ष";
        let body = format!("{subject}\r\nSecond line\n\n\tIndented, with café and naïve.\n");
        let new = json!({
            "account": acc(&app, "a"), "kind": "new", "subject": subject, "body": body,
        });
        let written = answered(&mut client, "write_draft", new).await;
        let all = drafts(&app);
        assert_eq!(all[0].subject, subject);
        assert!(all[0].body.starts_with(&body), "{:?}", all[0].body);

        let again = format!("Again\r\n{body}");
        let change = json!({
            "draft": written["draft"], "version": 1, "subject": subject, "body": again,
        });
        answered(&mut client, "change_draft", change).await;
        let all = drafts(&app);
        assert_eq!(all[0].subject, subject);
        assert!(all[0].body.starts_with(&again), "{:?}", all[0].body);
    }

    /// C14. An agent changes only a draft it wrote. The person's own, another
    /// agent's, one that is gone, one that never was and an id of another
    /// kind get the same words.
    #[tokio::test]
    async fn an_agent_changes_only_its_own_drafts() {
        let (app, _, mut client) = writer(vec![message(1, "Lease", "Ready.")], Era::Now).await;
        let store = &app.core.store;
        let added = store.add_agent("Codex", now()).unwrap();
        allow(&app, added.agent.id, "a", AgentLevel::Draft);
        let mut other = Client::known(&app, &added.key.0, Era::Now).await;
        let mark = mailbox(&app);
        let new = json!({ "account": acc(&app, "a"), "kind": "new", "body": "Hello" });
        let theirs = answered(&mut other, "write_draft", new.clone()).await["draft"].clone();
        let gone = answered(&mut client, "write_draft", new).await["draft"].clone();
        store.delete_draft(drafts(&app)[0].id).unwrap();
        let persons = Draft {
            id: 0,
            account_id: "a".into(),
            to: Vec::new(),
            cc: Vec::new(),
            bcc: vec![crate::tests::address("quiet@them.example")],
            subject: "Mine".into(),
            body: "My own words".into(),
            source_message_id: None,
            kind: DraftKind::New,
            attachments: Vec::new(),
            updated_at: 0,
            written_by: None,
        };
        let persons = store.save_draft(persons, now()).unwrap();
        let before = format!("{:?}", drafts(&app));
        lock(&app.events).clear();

        let not_its_own = [
            theirs,
            gone,
            json!(format!("dft_{mark}_{}", persons.id)),
            json!(format!("dft_{mark}_999999")),
            json!(format!("dft_{mark}_x")),
            json!(format!("dft_{mark}_-1")),
            json!(con(&app, "Lease")),
            json!(acc(&app, "a")),
        ];
        for draft in not_its_own {
            for version in [1, 2] {
                let change = json!({ "draft": draft, "version": version, "body": "Taken over" });
                let why = refused(&mut client, "change_draft", change.clone()).await;
                assert_eq!(why, NO_DRAFT, "{change}");
            }
        }
        // An id of another mailbox does not pass the first step.
        let change = json!({ "draft": "dft_0000_1", "version": 1, "body": "x" });
        assert_eq!(refused(&mut client, "change_draft", change).await, NONE);

        assert_eq!(format!("{:?}", drafts(&app)), before);
        assert!(app.told_of_mail().is_empty(), "nobody was told");
    }

    /// C14. Nothing is ever put back: a placeholder an agent writes into a
    /// draft stays as written, and no answer about a draft holds mail.
    #[tokio::test]
    async fn a_replaced_detail_asked_back_through_a_draft_stays_a_placeholder() {
        let card = "4111 1111 1111 1111";
        let text = format!("Pay with card {card} please.");
        let (app, _, mut client) = writer(vec![message(1, "Lease", &text)], Era::Now).await;
        let given = read(&mut client, &con(&app, "Lease")).await.to_string();
        assert!(given.contains("[card number hidden]") && !given.contains(card));

        let body = "The card is [card number hidden], [card number hidden 1], {{card}}.";
        for kind in ["reply", "reply_to_all"] {
            let arguments = json!({
                "account": acc(&app, "a"), "kind": kind,
                "conversation": con(&app, "Lease"), "body": body,
            });
            let written = answered(&mut client, "write_draft", arguments).await;
            let change = json!({ "draft": written["draft"], "version": 1, "body": body });
            let changed = answered(&mut client, "change_draft", change).await;
            for answer in [written, changed] {
                // Without the mailbox's mark, whose digits are random.
                let said = answer.to_string().replace(&mailbox(&app), "");
                assert!(
                    !said.contains("4111") && !said.contains("Pay with"),
                    "{said}"
                );
            }
        }
        for draft in drafts(&app) {
            assert!(draft.body.starts_with(body), "{draft:?}");
            assert!(!draft.body.contains("4111"), "{draft:?}");
            assert!(!draft.subject.contains("4111"));
        }
    }

    /// C15 for drafts: 50 written or changed in any 10 minutes, and the
    /// refusal names the time of the next.
    #[tokio::test]
    async fn the_51st_draft_in_10_minutes_is_refused() {
        let (app, _, mut client) = writer(Vec::new(), Era::Now).await;
        let new = json!({ "account": acc(&app, "a"), "kind": "new", "body": "Hello" });
        let first = answered(&mut client, "write_draft", new.clone()).await;
        for version in 1..50 {
            let change = json!({ "draft": first["draft"], "version": version, "body": "More" });
            answered(&mut client, "change_draft", change).await;
        }
        lock(&app.events).clear();

        let change = json!({ "draft": first["draft"], "version": 50, "body": "Once more" });
        for (tool, arguments) in [("write_draft", new), ("change_draft", change)] {
            let why = refused(&mut client, tool, arguments).await;
            let start = "This agent has written or changed as many drafts as Deskpost allows in 10 minutes. The next is possible at 20";
            assert!(why.starts_with(start) && why.ends_with("Z."), "{why}");
        }
        assert_eq!(drafts(&app).len(), 1);
        assert!(drafts(&app)[0].body.starts_with("More"));
        assert!(app.told_of_mail().is_empty());
    }

    /// Removing the agent leaves its draft and its name on it. Only the
    /// person sends: no tool has a way to.
    #[tokio::test]
    async fn removing_the_agent_leaves_its_draft_and_its_name() {
        let (app, id, mut client) = writer(Vec::new(), Era::Now).await;
        let new = json!({ "account": acc(&app, "a"), "kind": "new", "body": "Hello" });
        answered(&mut client, "write_draft", new).await;
        app.core.store.remove_agent(id).unwrap();
        let all = drafts(&app);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].written_by.as_deref(), Some("Claude Code"));
        assert!(!app.core.store.has_remote_ops("a").unwrap_or(false));
    }

    /// What a client is told the two tools take: a draft is changed by its
    /// id and its version, and there is no word for Bcc, a file or a forward.
    #[test]
    fn the_tools_say_what_they_take() {
        let offer = |name| crate::agents::tools::offer(name).unwrap().arguments();
        let write = offer("write_draft");
        assert_eq!(write["required"], json!(["account", "kind", "body"]));
        assert_eq!(
            write["properties"]["kind"]["enum"],
            json!(["new", "reply", "reply_to_all"])
        );
        let change = offer("change_draft");
        assert_eq!(change["required"], json!(["draft", "version"]));
        for schema in [write, change] {
            assert_eq!(schema["additionalProperties"], json!(false));
            let said = Value::Object(schema).to_string().to_lowercase();
            for word in ["bcc", "attach", "forward", "send\""] {
                assert!(!said.contains(word), "{word}: {said}");
            }
        }
    }
}
