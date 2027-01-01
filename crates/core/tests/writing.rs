mod common;

use common::*;
use deskpost_core::model::*;
use deskpost_core::{ReplyKind, Store};

fn draft(to: &[&str]) -> Draft {
    Draft {
        id: 0,
        account_id: "a".into(),
        to: to.iter().map(|to| address(to)).collect(),
        cc: Vec::new(),
        bcc: Vec::new(),
        subject: "Hello".into(),
        body: "Text".into(),
        source_message_id: None,
        kind: DraftKind::New,
        attachments: Vec::new(),
        updated_at: 0,
        written_by: None,
    }
}

#[test]
fn drafts_are_saved_and_cannot_return_after_sending() {
    let store = store();
    let saved = store
        .save_draft(draft(&["x@y.example"]), NOW)
        .expect("saves");
    assert!(saved.id > 0 && saved.updated_at == NOW);
    let edited = store
        .save_draft(
            Draft {
                body: "More".into(),
                ..saved.clone()
            },
            NOW + 1,
        )
        .expect("saves");
    assert_eq!(edited.id, saved.id);
    assert_eq!(store.drafts().expect("lists")[0].body, "More");
    store.enqueue(edited.clone(), NOW).expect("queues");
    assert!(store.drafts().expect("lists").is_empty());
    assert_eq!(
        store
            .save_draft(edited.clone(), NOW)
            .expect_err("late save")
            .code,
        "not_found"
    );
    assert_eq!(
        store.enqueue(edited, NOW).expect_err("second click").code,
        "not_found"
    );
    assert_eq!(store.outbox().expect("lists").len(), 1);
    let lost = Draft {
        account_id: "nobody".into(),
        ..draft(&[])
    };
    assert_eq!(
        store.save_draft(lost, NOW).expect_err("unknown").code,
        "not_found"
    );
}

#[test]
fn sending_needs_complete_addresses() {
    let store = store();
    assert_eq!(
        store.enqueue(draft(&[]), NOW).expect_err("none").code,
        "no_recipients"
    );
    for bad in ["x", "@y.example", "x@", "x@y.example\r\nBcc: z@y.example"] {
        assert_eq!(
            store.enqueue(draft(&[bad]), NOW).expect_err(bad).code,
            "invalid_recipient"
        );
    }
    let hidden = Draft {
        bcc: vec![address("x@y.example")],
        ..draft(&[])
    };
    store.enqueue(hidden, NOW).expect("Bcc alone is enough");
}

#[test]
fn the_outbox_sends_each_message_once() {
    let store = store();
    let item = store
        .enqueue(draft(&["x@y.example"]), NOW + 10)
        .expect("queues");
    assert!(store.due_outbox(NOW + 9).expect("reads").is_empty());
    let due = store.due_outbox(NOW + 10).expect("reads");
    assert_eq!(
        (due.len(), due[0].id, due[0].status),
        (1, item.id, OutboxStatus::Sending)
    );
    assert!(
        store.due_outbox(NOW + 10).expect("reads").is_empty(),
        "handed out once"
    );
    assert_eq!(
        store.cancel_send(item.id, NOW).expect_err("too late").code,
        "already_sending"
    );

    assert_eq!(store.recover_outbox().expect("recovers"), 1);
    let stopped = store.outbox().expect("lists").remove(0);
    assert_eq!(stopped.status, OutboxStatus::Failed);
    assert!(stopped.error.expect("explains").contains("Sent"));
    assert!(
        store.due_outbox(NOW + 99).expect("reads").is_empty(),
        "never sent again by itself"
    );

    let back = store.cancel_send(item.id, NOW).expect("returns the draft");
    assert_eq!(store.drafts().expect("lists")[0].id, back.id);
    let again = store.enqueue(back, NOW).expect("queues");
    store.due_outbox(NOW).expect("reads");
    store
        .fail_send(again.id, "The server refused it.")
        .expect("records");
    assert_eq!(
        store.outbox().expect("lists")[0].error.as_deref(),
        Some("The server refused it.")
    );
    store.finish_send(again.id).expect("finishes");
    assert!(store.outbox().expect("lists").is_empty());
}

#[test]
fn a_message_that_has_to_wait_keeps_its_number() {
    let store = store();
    let draft = store
        .save_draft(draft(&["x@y.example"]), NOW)
        .expect("saves");
    let item = store.enqueue(draft, NOW).expect("queues");
    let refused = |id| {
        let error = store.postpone_send(id, NOW + MINUTE);
        error.expect_err("refuses").code
    };
    assert_eq!(refused(item.id), "not_found", "it is not being sent");
    store.due_outbox(NOW).expect("reads");
    store
        .postpone_send(item.id, NOW + MINUTE)
        .expect("postpones");

    let waiting = store.outbox().expect("lists").remove(0);
    assert_eq!(
        (waiting.id, waiting.status, waiting.send_at, waiting.error),
        (item.id, OutboxStatus::Waiting, NOW + MINUTE, None)
    );
    assert!(store.drafts().expect("lists").is_empty());
    let early = store.due_outbox(NOW + MINUTE - 1).expect("reads");
    assert!(early.is_empty());
    let due = store.due_outbox(NOW + MINUTE).expect("reads");
    assert_eq!((due.len(), due[0].id), (1, item.id));

    // What may have been sent is not tried again by itself.
    store.fail_send(item.id, "Timed out.").expect("records");
    assert_eq!(refused(item.id), "not_found");
    let failed = store.outbox().expect("lists").remove(0);
    assert_eq!(failed.status, OutboxStatus::Failed);
    assert_eq!(failed.error.as_deref(), Some("Timed out."));
    assert_eq!(refused(item.id + 1), "not_found", "there is no such one");
}

#[test]
fn a_reply_starts_with_the_fields_of_its_own_account() {
    let store = store();
    add_account(&store, "b", "second@example.com", MailProvider::Custom);
    let patch = AccountPatch {
        signature: Some("Sam Okafor\nOkafor Design".into()),
        ..AccountPatch::default()
    };
    store.patch_account("b", &patch).expect("saves");
    let mut message = mail(1, "anna@client.example", "Plan");
    message.account_id = "b".into();
    message.to = vec![address("second@example.com"), address("jo@client.example")];
    message.cc = vec![address(ME)];
    let thread = ingest_one(&store, message);
    let id = store.thread(thread).expect("reads").messages[0].id;

    let reply = store.reply(id, ReplyKind::Reply, "").expect("reads");
    assert_eq!(reply.to, [address("anna@client.example")]);
    assert!(reply.cc.is_empty());
    assert_eq!(reply.subject, "Re: Plan");
    assert_eq!(reply.body, "\n\nSam Okafor\nOkafor Design");

    // The other account's address is someone else here.
    let all = store
        .reply(id, ReplyKind::ReplyAll, "Yes.\n\nSam")
        .expect("reads");
    assert_eq!(all.to, [address("anna@client.example")]);
    assert_eq!(all.cc, [address("jo@client.example"), address(ME)]);
    assert_eq!(all.body, "Yes.\n\nSam Okafor\nOkafor Design");

    let unknown = store.reply(999, ReplyKind::Reply, "");
    assert_eq!(unknown.expect_err("unknown").code, "not_found");
}

#[test]
fn replies_carry_the_chain_and_survive_a_deleted_source() {
    let store = store();
    let mut message = mail(1, "anna@client.example", "Plan");
    message.in_reply_to = Some("<root@mail.example>".into());
    let thread = ingest_one(&store, message);
    let id = store.thread(thread).expect("reads").messages[0].id;
    let context = store.reply_context(id).expect("reads");
    assert_eq!(context.message_id.as_deref(), Some("<m1@mail.example>"));
    assert_eq!(context.references, ["<root@mail.example>"]);
    assert_eq!(context.message.from.email, "anna@client.example");
    assert_eq!(
        store.reply_context(999).expect_err("unknown").code,
        "not_found"
    );

    let reply = Draft {
        source_message_id: Some(id),
        kind: DraftKind::Reply,
        ..draft(&["anna@client.example"])
    };
    let saved = store.save_draft(reply, NOW).expect("saves");
    assert_eq!(saved.source_message_id, Some(id));
    act(&store, thread, ThreadAction::Delete);
    store
        .apply(&[thread], &ThreadAction::DeleteForever, NOW)
        .expect("deletes");
    assert_eq!(store.drafts().expect("lists")[0].source_message_id, None);
    store.save_draft(saved, NOW).expect("still saves");
}

#[test]
fn contacts_prefer_people_the_user_writes_to() {
    let store = store();
    let mut anna = mail(1, "anna@client.example", "Hi");
    anna.from.name = Some("Anna Berg".into());
    let mut junk = mail(3, "annoying@spam.example", "Hi");
    junk.folder = "Junk".into();
    ingest(
        &store,
        vec![anna, mail(2, "no-reply@anna-shop.example", "Hi"), junk],
    );
    ingest(
        &store,
        vec![
            sent(1, "andy@client.example", "Hi"),
            sent(2, "andy@client.example", "Hi"),
        ],
    );
    let find = |text: &str| -> Vec<String> {
        store
            .contacts(text, 10)
            .expect("lists")
            .into_iter()
            .map(|a| a.email)
            .collect()
    };
    assert_eq!(find("an"), ["andy@client.example", "anna@client.example"]);
    assert_eq!(
        find("BERG"),
        ["anna@client.example"],
        "any part of the name"
    );
    assert!(find("%").is_empty() && find("_").is_empty() && find("\\").is_empty());
    assert_eq!(store.contacts("", 1).expect("lists").len(), 1);
}

fn suggested(store: &Store, text: &str) -> Vec<Address> {
    store.contacts(text, 10).expect("lists")
}

#[test]
fn mail_that_only_claims_to_be_from_the_user_suggests_nobody() {
    let store = store();
    // Anybody can write the user's address in From. Three copies would
    // otherwise be enough to sort the stranger's own mail as a known person.
    let forged = |uid, folder: &str| {
        let mut message = in_folder(mail(uid, ME, "Invoice"), folder, uid);
        message.to = vec![Address {
            name: Some("Dana Okafor".into()),
            email: "dana@stranger.example".into(),
        }];
        message.cc = vec![address("other@stranger.example")];
        message
    };
    ingest(
        &store,
        vec![
            forged(1, "INBOX"),
            forged(2, "INBOX"),
            forged(3, "Archive"),
            forged(4, "Projects"),
            forged(5, "Trash"),
        ],
    );
    assert_eq!(suggested(&store, "dana"), []);
    assert_eq!(suggested(&store, ""), []);

    let id = ingest_one(&store, mail(6, "dana@stranger.example", "Payment details"));
    let thread = store.thread(id).expect("reads");
    assert_eq!(thread.summary.category_id, None, "still a stranger");
}

#[test]
fn a_sent_message_first_seen_elsewhere_counts_once() {
    let store = store();
    // A copy to oneself reaches the inbox before the Sent folder is read.
    let mut copy = sent(1, "andy@client.example", "Hi");
    copy.cc = vec![address(ME)];
    ingest(&store, vec![in_folder(copy.clone(), "INBOX", 9)]);
    assert_eq!(suggested(&store, "andy"), [], "not proven yet");

    ingest(&store, vec![copy.clone()]);
    assert_eq!(suggested(&store, "andy"), [address("andy@client.example")]);

    // Read again under new UIDs, as after a changed UID validity. One message
    // to a rarely written address must not outrank two to another.
    open(&store, "a", "Sent", FolderRole::Sent, 2);
    ingest(&store, vec![in_folder(copy, "Sent", 40)]);
    ingest(
        &store,
        vec![
            sent(2, "anna@client.example", "Hi"),
            sent(3, "anna@client.example", "Hi"),
        ],
    );
    let found: Vec<String> = suggested(&store, "an")
        .into_iter()
        .map(|a| a.email)
        .collect();
    assert_eq!(found, ["anna@client.example", "andy@client.example"]);
}

#[test]
fn settings_saved_by_earlier_versions_still_load() {
    let old: Settings = serde_json::from_str(r#"{"theme":"dark","syncDays":365}"#).expect("reads");
    assert_eq!((old.theme, old.sync_days), (Theme::Dark, 365));
    assert_eq!((old.sidebar_width, old.list_width), (None, None));
    assert_eq!(
        (old.reading_pane, old.sidebar_hidden, old.list_height),
        (ReadingPane::Right, false, None)
    );
    assert_eq!(old.automatic_update_checks, None);
}

#[test]
fn the_mail_layout_has_the_names_the_interface_uses() {
    for (pane, name) in [
        (ReadingPane::Right, "right"),
        (ReadingPane::Below, "below"),
        (ReadingPane::Hidden, "hidden"),
    ] {
        let settings = Settings {
            reading_pane: pane,
            ..Settings::default()
        };
        let sent = serde_json::to_value(&settings).expect("writes");
        assert_eq!(sent["readingPane"], name);
        assert_eq!(sent["sidebarHidden"], false);
        assert!(sent["listHeight"].is_null());
        let back: Settings = serde_json::from_value(sent).expect("reads");
        assert_eq!(back.reading_pane, pane);
    }
}

#[test]
fn settings_and_logs_round_trip() {
    let store = store();
    assert!(!store.settings().expect("reads").load_remote_images);
    let settings = Settings {
        theme: Theme::Dark,
        undo_send_seconds: 30,
        list_width: Some(480),
        reading_pane: ReadingPane::Below,
        sidebar_hidden: true,
        list_height: Some(320),
        automatic_update_checks: Some(false),
        ..Settings::default()
    };
    store.save_settings(&settings).expect("saves");
    let saved = store.settings().expect("reads");
    assert_eq!(saved.theme, Theme::Dark);
    assert_eq!((saved.sidebar_width, saved.list_width), (None, Some(480)));
    assert_eq!(
        (saved.reading_pane, saved.sidebar_hidden, saved.list_height),
        (ReadingPane::Below, true, Some(320))
    );
    assert_eq!(saved.automatic_update_checks, Some(false));
    let silly = Settings {
        undo_send_seconds: 9_999,
        ..settings
    };
    assert_eq!(
        store.save_settings(&silly).expect_err("refuses").code,
        "invalid_settings"
    );

    assert!(
        store
            .ai_settings(AiProvider::Gemini)
            .expect("reads")
            .is_none()
    );
    let mut gemini = AiProviderSettings {
        provider: AiProvider::Gemini,
        fast_model: "fast".into(),
        writing_model: "writing".into(),
        conditions_confirmed: false,
    };
    store.save_ai_settings(&gemini).expect("saves");
    gemini.conditions_confirmed = true;
    store.save_ai_settings(&gemini).expect("saves");
    assert!(
        store
            .ai_settings(AiProvider::Gemini)
            .expect("reads")
            .expect("saved")
            .conditions_confirmed
    );

    let entry = |payload: &str| AiLogEntry {
        id: 0,
        at: NOW,
        provider: AiProvider::Openai,
        model: "m".into(),
        task: AiTask::DraftReply,
        thread_subject: "Hello".into(),
        automatic: true,
        payload: payload.into(),
        input_tokens: Some(3),
        output_tokens: None,
        ok: false,
        error: Some("Refused".into()),
    };
    let refused = |entry| store.log_ai("a", entry).expect_err("refuses").code;
    assert_eq!(refused(entry("early")), "ai_withdrawn", "not opted in");
    let agree = AccountPatch {
        ai_auto_sort: Some(true),
        ai_auto_sort_provider: Some(AiProvider::Openai),
        ..AccountPatch::default()
    };
    store.patch_account("a", &agree).expect("opts in");
    assert_eq!(refused(entry("early")), "ai_withdrawn", "never confirmed");
    let confirm = |provider, conditions_confirmed| {
        let settings = AiProviderSettings {
            provider,
            conditions_confirmed,
            ..gemini.clone()
        };
        store.save_ai_settings(&settings).expect("saves");
    };
    confirm(AiProvider::Anthropic, true);
    let other = AiLogEntry {
        provider: AiProvider::Anthropic,
        ..entry("other")
    };
    assert_eq!(refused(other), "ai_withdrawn", "agreed to another one");
    for provider in [
        AiProvider::Openai,
        AiProvider::Anthropic,
        AiProvider::Gemini,
        AiProvider::Openrouter,
    ] {
        confirm(provider, false);
        let by_hand = AiLogEntry {
            provider,
            automatic: false,
            ..entry("by hand")
        };
        assert_eq!(refused(by_hand), "ai_withdrawn", "not confirmed");
    }
    assert!(store.ai_log(None, 10).expect("reads").is_empty());
    confirm(AiProvider::Openai, true);

    store.log_ai("a", entry("one")).expect("logs");
    let second = store.log_ai("a", entry("two")).expect("logs");
    let log = store.ai_log(None, 1).expect("reads");
    assert_eq!(
        (log.len(), log[0].id, log[0].payload.as_str(), log[0].task),
        (1, second, "two", AiTask::DraftReply)
    );
    let older = store.ai_log(Some(second), 10).expect("reads");
    assert_eq!((older.len(), older[0].payload.as_str()), (1, "one"));

    store
        .finish_ai_log(second, (Some(5), Some(6)), None)
        .expect("saves");
    let ended = store.ai_log(None, 1).expect("reads").remove(0);
    assert!(ended.ok && ended.error.is_none());
    assert_eq!(
        (ended.input_tokens, ended.output_tokens),
        (Some(5), Some(6))
    );

    add_account(&store, "b", "me@other.example", MailProvider::Custom);
    store.patch_account("b", &agree).expect("opts in");
    store.log_ai("b", entry("three")).expect("logs");
    store.remove_account("b").expect("removes");
    let left = store.ai_log(None, 10).expect("reads");
    assert_eq!(left.len(), 2, "what was sent from b is gone");

    store.clear_ai_log().expect("clears");
    store
        .finish_ai_log(second, (None, None), Some("Late"))
        .expect("ignores what is gone");
    assert!(store.ai_log(None, 10).expect("reads").is_empty());

    assert_eq!(store.kv_get("client").expect("reads"), None);
    store.kv_set("client", "1").expect("saves");
    store.kv_set("client", "2").expect("saves");
    assert_eq!(store.kv_get("client").expect("reads").as_deref(), Some("2"));
    store.kv_set("other", "3").expect("saves");
    store.kv_delete("client").expect("deletes");
    store.kv_delete("client").expect("finds nothing to do");
    assert_eq!(store.kv_get("client").expect("reads"), None);
    assert_eq!(store.kv_get("other").expect("reads").as_deref(), Some("3"));
}

#[test]
fn a_draft_from_the_window_names_no_agent_whatever_it_says() {
    let store = store();
    let claimed = || Draft {
        written_by: Some("Claude Code".into()),
        ..draft(&["x@y.example"])
    };
    let saved = store.save_draft(claimed(), NOW).expect("saves");
    assert_eq!(saved.written_by, None);
    let again = Draft {
        id: saved.id,
        ..claimed()
    };
    let again = store.save_draft(again, NOW + 1).expect("saves");
    assert_eq!(again.written_by, None);
    assert_eq!(store.drafts().expect("lists")[0].written_by, None);

    // Opening it in the composer changes nothing of it, and a draft that is
    // gone by then is no failure.
    store.draft_opened(saved.id, NOW + 2).expect("notes");
    store.draft_opened(saved.id + 1, NOW + 2).expect("notes");
    let listed = store.drafts().expect("lists");
    assert_eq!((listed.len(), listed[0].updated_at), (1, NOW + 1));

    let sent = Draft {
        id: saved.id,
        ..claimed()
    };
    let queued = store.enqueue(sent, NOW).expect("queues");
    assert_eq!(queued.draft.written_by, None);
    assert_eq!(
        store
            .enqueue(claimed(), NOW)
            .expect("queues")
            .draft
            .written_by,
        None
    );
    let back = store.cancel_send(queued.id, NOW).expect("takes it back");
    assert_eq!(back.written_by, None);
}

#[test]
fn the_composer_gets_a_draft_as_it_is_stored_and_one_that_is_gone_is_said() {
    let store = store();
    let saved = store
        .save_draft(draft(&["x@y.example"]), NOW)
        .expect("saves");
    // What a list still shows can be older than what is stored.
    let newer = Draft {
        body: "Newer text".into(),
        ..saved.clone()
    };
    store.save_draft(newer, NOW + 1).expect("saves");

    let opened = store.open_draft(saved.id, NOW + 2).expect("opens");
    assert_eq!((opened.id, opened.body.as_str()), (saved.id, "Newer text"));
    assert_eq!(opened.updated_at, NOW + 1, "opening is no change");

    store.delete_draft(saved.id).expect("deletes");
    let gone = store.open_draft(saved.id, NOW + 3).expect_err("is gone");
    assert_eq!(gone.code, "not_found");
}
