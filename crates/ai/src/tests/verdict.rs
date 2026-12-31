//! What is told of a whole conversation before an agent may have it: whether
//! it is kept back, and which of its messages an agent gets with a detail
//! replaced. The words and shapes have their tests in `lets_in.rs`, `agent.rs`
//! and `sensitive.rs`.

use sortwren_core::model::{Attachment, Message};

use super::{address, message, thread};
use crate::{Verdict, lets_someone_in};

/// A detail that lets nobody in, so that it is replaced in a message and does
/// not keep the conversation back.
const DETAIL: &str = "Card 4111 1111 1111 1111";
const LINK: &str = "https://shop.example/track?id=1";

fn plain(id: i64) -> Message {
    message(
        id,
        address("Ana Reyes", "ana@reyes.example"),
        "See you there.",
    )
}

fn file(filename: &str, inline: bool) -> Attachment {
    Attachment {
        id: 1,
        filename: filename.into(),
        mime_type: "application/pdf".into(),
        size: 1_000,
        inline,
    }
}

/// `value` in every place of a message that an agent gets, each by itself.
fn in_each_place(value: &str) -> Vec<(&'static str, Message)> {
    let person = || address(value, "bo@okafor.example");
    vec![
        (
            "subject",
            Message {
                subject: value.into(),
                ..plain(1)
            },
        ),
        (
            "text",
            Message {
                text: value.into(),
                ..plain(1)
            },
        ),
        (
            "name of the sender",
            Message {
                from: person(),
                ..plain(1)
            },
        ),
        (
            "address of the sender",
            Message {
                from: address("", value),
                ..plain(1)
            },
        ),
        (
            "a second person it is for",
            Message {
                to: vec![address("Sam", "sam@okafor.example"), person()],
                ..plain(1)
            },
        ),
        (
            "a person with a copy",
            Message {
                cc: vec![person()],
                ..plain(1)
            },
        ),
        (
            "name of a file",
            Message {
                attachments: vec![file("plan.pdf", false), file(value, false)],
                ..plain(1)
            },
        ),
        (
            "name of a picture in the text",
            Message {
                attachments: vec![file(value, true)],
                ..plain(1)
            },
        ),
    ]
}

#[test]
fn plain_mail_is_not_kept_back_and_nothing_is_replaced_in_it() {
    let mail = thread(vec![plain(1), plain(2)]);
    let verdict = Verdict::of(&mail);
    assert!(!verdict.kept_back());
    assert!(!mail.messages.iter().any(|m| verdict.replaces(m)));
    assert!(!Verdict::of(&thread(vec![])).kept_back(), "no messages");
}

/// A message with formatting only, of which no text could be made, may say
/// anything.
#[test]
fn mail_whose_text_is_not_known_is_kept_back() {
    let mut mail = thread(vec![plain(1), plain(2)]);
    mail.messages[1].text = " \n".into();
    assert!(
        !Verdict::of(&mail).kept_back(),
        "an empty message says nothing"
    );
    mail.messages[1].has_html = true;
    let verdict = Verdict::of(&mail);
    assert!(verdict.kept_back(), "its words are only in the formatting");
    assert!(mail.messages.iter().all(|m| verdict.replaces(m)));
    // Automatic sorting has the narrower rule.
    assert!(!lets_someone_in(&mail));

    mail.messages[1].text = "See you there.".into();
    assert!(!Verdict::of(&mail).kept_back(), "its text is known");
}

/// One message that lets someone in keeps all of them back, and then no word
/// finds any of them.
#[test]
fn every_message_of_a_conversation_that_is_kept_back_counts_as_replaced() {
    let code = Message {
        text: "Your sign-in code is 481516.".into(),
        ..plain(2)
    };
    let mail = thread(vec![plain(1), code, plain(3)]);
    let verdict = Verdict::of(&mail);
    assert!(verdict.kept_back());
    assert!(mail.messages.iter().all(|m| verdict.replaces(m)));
}

#[test]
fn a_detail_in_any_place_of_a_message_is_replaced_in_that_message_only() {
    for (place, with_detail) in in_each_place(DETAIL) {
        let mail = thread(vec![with_detail, plain(2)]);
        let verdict = Verdict::of(&mail);
        assert!(!verdict.kept_back(), "{place}");
        assert!(verdict.replaces(&mail.messages[0]), "{place}");
        assert!(!verdict.replaces(&mail.messages[1]), "{place}: the other");
    }
}

/// Nearly all mail has a link with a tail, so that alone does not count,
/// though an agent gets the link without it.
#[test]
fn the_tail_of_a_link_does_not_count_in_any_place() {
    for (place, with_link) in in_each_place(LINK) {
        let mail = thread(vec![with_link]);
        let verdict = Verdict::of(&mail);
        assert!(!verdict.kept_back(), "{place}");
        assert!(!verdict.replaces(&mail.messages[0]), "{place}");
    }
    let both = Message {
        text: format!("{LINK} {DETAIL}"),
        ..plain(1)
    };
    let mail = thread(vec![both]);
    assert!(Verdict::of(&mail).replaces(&mail.messages[0]));
}

/// Each text is looked at by itself, as an agent gets it.
#[test]
fn a_detail_split_over_two_places_is_none() {
    let split = Message {
        subject: "Card 4111 1111".into(),
        text: "1111 1111".into(),
        ..plain(1)
    };
    let mail = thread(vec![split]);
    assert!(!Verdict::of(&mail).replaces(&mail.messages[0]));
}
