mod common;

use common::*;
use sortwren_core::model::*;

fn reason(
    store: &sortwren_core::Store,
    id: ThreadId,
) -> (Option<String>, Option<(SortSource, String)>) {
    let summary = summary(store, id);
    (
        summary.category_id,
        summary.reason.map(|r| (r.source, r.text)),
    )
}

fn categorize(category: Option<&str>, learn: bool) -> ThreadAction {
    ThreadAction::Categorize {
        category_id: category.map(Into::into),
        learn,
    }
}

fn subject_rule(value: &str, category: &str) -> Rule {
    Rule {
        id: 0,
        field: RuleField::Subject,
        op: RuleOp::Contains,
        value: value.into(),
        category_id: category.into(),
        enabled: true,
        position: 0,
    }
}

#[test]
fn six_categories_are_there_on_first_open() {
    let categories = store().categories().expect("lists");
    let seen: Vec<_> = categories
        .iter()
        .map(|c| (c.id.as_str(), c.name.as_str(), c.color.as_str()))
        .collect();
    assert_eq!(
        seen,
        [
            ("clients", "Clients", "violet"),
            ("money", "Money", "green"),
            ("travel", "Travel", "teal"),
            ("personal", "Personal", "rose"),
            ("newsletters", "Newsletters", "amber"),
            ("updates", "Updates", "slate"),
        ]
    );
    assert!(
        categories
            .iter()
            .all(|c| c.description.ends_with('.') && c.description.len() > 30)
    );
}

#[test]
fn history_explains_a_client_even_when_sent_mail_arrives_later() {
    let store = store();
    let id = ingest_one(&store, mail(1, "anna@client.example", "Next steps"));
    assert_eq!(reason(&store, id), (None, None));
    ingest(
        &store,
        (1..=14)
            .map(|n| sent(n, "Anna@client.example", "Hi"))
            .collect(),
    );
    let (category, why) = reason(&store, id);
    assert_eq!(category.as_deref(), Some("clients"));
    // Sorted once, when the evidence became convincing within the same batch.
    assert_eq!(
        why,
        Some((
            SortSource::Builtin,
            "you have written to this sender 14 times".into()
        ))
    );
}

#[test]
fn your_choice_beats_rules_which_beat_builtin_which_beat_ai() {
    let store = store();
    let id = ingest_one(&store, mail(1, "someone@new.example", "Alder news"));
    assert_eq!(store.unsorted_inbox("a", 10).expect("lists"), [id]);
    store
        .set_ai_category(id, Some("personal"), "It sounds friendly.\nReally.")
        .expect("sets");
    assert_eq!(
        reason(&store, id),
        (
            Some("personal".into()),
            Some((SortSource::Ai, "It sounds friendly. Really".into()))
        )
    );
    assert!(store.unsorted_inbox("a", 10).expect("lists").is_empty());

    let rule = store
        .save_rule(subject_rule("alder", "travel"))
        .expect("saves");
    assert_eq!(store.resort_inbox(NOW).expect("sorts"), 1);
    assert_eq!(
        store.resort_inbox(NOW).expect("sorts"),
        0,
        "sorting is stable"
    );
    assert_eq!(
        summary(&store, id).reason.expect("has a reason").rule_id,
        Some(rule.id)
    );
    store
        .set_ai_category(id, Some("personal"), "no")
        .expect("is ignored");
    assert_eq!(reason(&store, id).0.as_deref(), Some("travel"));

    act(&store, id, categorize(Some("money"), false));
    store.resort_inbox(NOW).expect("sorts");
    store.set_ai_category(id, None, "no").expect("is ignored");
    assert_eq!(
        reason(&store, id),
        (
            Some("money".into()),
            Some((SortSource::You, "you chose it".into()))
        )
    );

    act(&store, id, categorize(None, false));
    store.resort_inbox(NOW).expect("sorts");
    assert_eq!(
        reason(&store, id),
        (None, None),
        "no category is a choice too"
    );
    assert!(store.unsorted_inbox("a", 10).expect("lists").is_empty());
}

#[test]
fn an_ai_answer_of_none_is_remembered_until_new_mail_arrives() {
    let store = store();
    let id = ingest_one(&store, mail(1, "someone@new.example", "Hello"));
    store.set_ai_category(id, None, "").expect("sets");
    assert!(store.unsorted_inbox("a", 10).expect("lists").is_empty());
    let mut more = mail(2, "someone@new.example", "Re: Hello");
    more.in_reply_to = Some("<m1@mail.example>".into());
    ingest(&store, vec![more]);
    assert_eq!(store.unsorted_inbox("a", 10).expect("lists"), [id]);
    assert_eq!(
        store
            .set_ai_category(id, Some("nope"), "x")
            .expect_err("unknown")
            .code,
        "not_found"
    );
    assert_eq!(
        store
            .set_ai_category(999, None, "x")
            .expect_err("unknown")
            .code,
        "not_found"
    );
}

#[test]
fn rules_apply_in_order_and_removing_one_unsorts_its_mail() {
    let store = store();
    let first = store
        .save_rule(subject_rule("alder", "travel"))
        .expect("saves");
    store
        .save_rule(subject_rule("alder", "money"))
        .expect("saves");
    let id = ingest_one(&store, mail(1, "someone@new.example", "Alder"));
    assert_eq!(reason(&store, id).0.as_deref(), Some("travel"));
    store.delete_rule(first.id).expect("deletes");
    assert_eq!(
        summary(&store, id)
            .reason
            .expect("keeps its reason")
            .rule_id,
        None
    );
    store.resort_inbox(NOW).expect("sorts");
    assert_eq!(reason(&store, id).0.as_deref(), Some("money"));
    for rule in store.rules().expect("lists") {
        store
            .save_rule(Rule {
                enabled: false,
                ..rule
            })
            .expect("saves");
    }
    assert_eq!(store.resort_inbox(NOW).expect("sorts"), 1);
    assert_eq!(reason(&store, id), (None, None));
}

#[test]
fn learning_sorts_future_mail_and_undo_reverses_both() {
    let store = store();
    store
        .save_rule(subject_rule("weekly", "newsletters"))
        .expect("saves");
    let id = ingest_one(&store, mail(1, "Anna@client.example", "Weekly"));
    let token = act(&store, id, categorize(Some("clients"), true));
    let learned = store.rules().expect("lists").remove(0);
    assert_eq!(
        (learned.field, learned.value.as_str()),
        (RuleField::Sender, "anna@client.example")
    );
    let next = ingest_one(&store, mail(2, "anna@client.example", "Weekly too"));
    assert_eq!(
        reason(&store, next),
        (
            Some("clients".into()),
            Some((
                SortSource::Rule,
                "your rule says the sender is “anna@client.example”".into()
            ))
        )
    );

    act(&store, next, categorize(Some("money"), true));
    assert_eq!(
        store.rules().expect("lists").len(),
        2,
        "one rule per sender"
    );
    store.undo(&token, NOW).expect("undoes");
    assert_eq!(
        store.rules().expect("lists")[0].category_id,
        "money",
        "a newer lesson stays"
    );
    assert_eq!(reason(&store, id).0.as_deref(), Some("newsletters"));
}

#[test]
fn undoing_a_lesson_sorts_the_mail_it_caught_again() {
    let store = store();
    let id = ingest_one(&store, mail(1, "anna@client.example", "Hello"));
    let token = act(&store, id, categorize(Some("clients"), true));
    let next = ingest_one(&store, mail(2, "anna@client.example", "More"));
    assert_eq!(reason(&store, next).0.as_deref(), Some("clients"));
    store.undo(&token, NOW).expect("undoes");
    assert!(store.rules().expect("lists").is_empty());
    assert_eq!(
        (reason(&store, id), reason(&store, next)),
        ((None, None), (None, None))
    );
}

#[test]
fn categories_are_validated_created_and_deleted() {
    let store = store();
    let new = |name: &str, color: &str| Category {
        id: String::new(),
        name: name.into(),
        color: color.into(),
        description: "Test.".into(),
        position: 0,
    };
    let garden = store
        .save_category(new("  Garden ", "orange"))
        .expect("creates");
    assert_eq!((garden.name.as_str(), garden.position), ("Garden", 6));
    assert!(garden.id.starts_with("cat-"));
    assert_eq!(
        store
            .save_category(new("CLIENTS", "blue"))
            .expect_err("taken")
            .code,
        "category_exists"
    );
    assert_eq!(
        store
            .save_category(new(" ", "blue"))
            .expect_err("blank")
            .code,
        "invalid_category"
    );
    assert_eq!(
        store
            .save_category(new("Sea", "beige"))
            .expect_err("colour")
            .code,
        "invalid_category"
    );
    let renamed = store
        .save_category(Category {
            name: "Yard".into(),
            ..garden.clone()
        })
        .expect("renames");
    assert_eq!(renamed.id, garden.id);

    let rule = store
        .save_rule(subject_rule("alder", &garden.id))
        .expect("saves");
    let id = ingest_one(&store, mail(1, "someone@new.example", "Alder"));
    assert_eq!(reason(&store, id).0, Some(garden.id.clone()));
    store.delete_category(&garden.id).expect("deletes");
    assert_eq!(reason(&store, id), (None, None));
    assert!(store.rules().expect("lists").is_empty());
    assert_eq!(
        store.delete_category(&garden.id).expect_err("gone").code,
        "not_found"
    );
    assert_eq!(store.save_rule(rule).expect_err("gone").code, "not_found");
    assert_eq!(
        store
            .save_rule(subject_rule("  ", "money"))
            .expect_err("blank")
            .code,
        "invalid_rule"
    );
    assert_eq!(
        store.delete_rule(999).expect_err("unknown").code,
        "not_found"
    );
}

#[test]
fn a_deleted_builtin_category_is_not_used() {
    let store = store();
    store.delete_category("newsletters").expect("deletes");
    let mut news = mail(1, "tea@press.example", "This week");
    news.list_id = Some("<tea.press.example>".into());
    let id = ingest_one(&store, news);
    assert_eq!(reason(&store, id), (None, None));
}
