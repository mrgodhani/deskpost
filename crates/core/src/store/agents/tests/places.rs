//! What an agent is told of where it may work: its accounts and the
//! categories.

use super::*;

fn mark(store: &Store) -> String {
    store.mailbox_mark().expect("reads the mark")
}

fn accounts(store: &Store, id: AgentId) -> Vec<(String, String, AgentLevel)> {
    let listed = store.agent_accounts(id, &mark(store)).expect("lists");
    let AgentListed::Listed(accounts) = listed else {
        panic!("is refused");
    };
    let told = accounts.into_iter();
    told.map(|account| (account.account_id, account.email, account.level))
        .collect()
}

fn categories(store: &Store, id: AgentId) -> AgentListed<Vec<Category>> {
    store.agent_categories(id, &mark(store)).expect("answers")
}

fn refused<T>(listed: &AgentListed<T>) -> bool {
    matches!(listed, AgentListed::Refused(AgentRefused::Access))
}

#[test]
fn an_agent_is_told_the_accounts_it_may_use_and_no_other() {
    let store = store();
    add_account(&store, "b", OTHER, MailProvider::Custom);
    add_account(&store, "c", "c@studio.example", MailProvider::Custom);
    let (id, _) = added(&store, "Claude Code");
    assert!(accounts(&store, id).is_empty(), "a new agent has none");

    allow(&store, id, "a", AgentLevel::Draft);
    allow(&store, id, "b", AgentLevel::Read);
    allow(&store, id, "c", AgentLevel::Organise);
    // Agreed to once and taken back: not one it may use.
    allow(&store, id, "c", AgentLevel::None);

    assert_eq!(
        accounts(&store, id),
        [
            ("a".to_owned(), ME.to_owned(), AgentLevel::Draft),
            ("b".to_owned(), OTHER.to_owned(), AgentLevel::Read),
        ]
    );
    let (other, _) = added(&store, "Codex");
    assert!(accounts(&store, other).is_empty(), "each agent has its own");
}

#[test]
fn an_agent_is_told_the_categories_once_it_may_read_somewhere() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    assert!(refused(&categories(&store, id)));

    allow(&store, id, "a", AgentLevel::Read);

    let names = |categories: Vec<Category>| -> Vec<(CategoryId, String)> {
        let each = categories.into_iter();
        each.map(|category| (category.id, category.name)).collect()
    };
    let AgentListed::Listed(listed) = categories(&store, id) else {
        panic!("is refused");
    };
    let all = names(store.categories().expect("lists"));
    assert!(!all.is_empty());
    assert_eq!(names(listed), all, "in the order of the window");

    allow(&store, id, "a", AgentLevel::None);
    assert!(refused(&categories(&store, id)));
}

#[test]
fn an_agent_that_is_gone_is_told_nothing() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    allow(&store, id, "a", AgentLevel::Read);
    store.remove_agent(id).expect("removes");

    let mark = mark(&store);
    assert!(refused(&store.agent_accounts(id, &mark).expect("answers")));
    assert!(refused(&categories(&store, id)));
}

/// A call that passed the gate before everything was erased gets nothing of
/// the mailbox that came after, also when an agent has its number again.
#[test]
fn a_call_from_before_everything_was_erased_is_told_nothing() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    allow(&store, id, "a", AgentLevel::Read);
    let before = mark(&store);

    store.erase_all(&[]).expect("erases");
    add_account(&store, "a", ME, MailProvider::Custom);
    let (again, _) = added(&store, "Claude Code");
    assert_eq!(again, id, "numbers start again");
    allow(&store, again, "a", AgentLevel::Read);

    assert!(refused(
        &store.agent_accounts(id, &before).expect("answers")
    ));
    assert!(refused(
        &store.agent_categories(id, &before).expect("answers")
    ));
    assert_eq!(
        accounts(&store, id).len(),
        1,
        "with the new mark it is told"
    );
}
