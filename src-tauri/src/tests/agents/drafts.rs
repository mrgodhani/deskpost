//! What the window hears of an agent's work.

use sortwren_core::model::*;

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
