//! The rule for a reply gives what the composer gave before the rule moved to
//! Rust. `src/lib/sample/replies.json` holds what `src/stores/compose.ts` made
//! of a reply and a reply to all of every message in the sample mailbox, and
//! of written cases the sample mailbox lacks. It is this rule's reference:
//! never edit it by hand, and never to make a change here pass.

mod common;

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;
use sortwren_core::model::{Address, MailProvider, Message};
use sortwren_core::{Reply, ReplyKind, reply};

#[derive(Deserialize)]
struct Recorded {
    accounts: Vec<Owner>,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Owner {
    id: String,
    email: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    name: String,
    /// Set for mail of the sample mailbox.
    message_id: Option<i64>,
    account: String,
    kind: ReplyKind,
    body: String,
    message: Source,
    gives: Fields,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Source {
    from: Address,
    reply_to: Vec<Address>,
    to: Vec<Address>,
    cc: Vec<Address>,
    subject: String,
}

#[derive(Deserialize, Debug, PartialEq)]
struct Fields {
    to: Vec<Address>,
    cc: Vec<Address>,
    subject: String,
    body: String,
}

fn recorded() -> Recorded {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/lib/sample/replies.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn message(source: Source) -> Message {
    Message {
        id: 1,
        thread_id: 1,
        from: source.from,
        reply_to: source.reply_to,
        to: source.to,
        cc: source.cc,
        date: common::NOW,
        subject: source.subject,
        text: String::new(),
        has_html: false,
        unread: false,
        attachments: Vec::new(),
        can_unsubscribe: false,
    }
}

#[test]
fn a_reply_is_what_the_composer_made_of_it() {
    let Recorded { accounts, cases } = recorded();
    let accounts: BTreeMap<String, _> = accounts
        .into_iter()
        .map(|owner| {
            let mut account = common::account(&owner.id, &owner.email, MailProvider::Fastmail);
            account.signature = owner.signature;
            (owner.id, account)
        })
        .collect();
    let mut differing = Vec::new();
    let count = cases.len();
    for case in cases {
        let account = &accounts[&case.account];
        let Reply {
            to,
            cc,
            subject,
            body,
        } = reply(account, &message(case.message), case.kind, &case.body);
        let made = Fields {
            to,
            cc,
            subject,
            body,
        };
        if made != case.gives {
            differing.push(format!(
                "{} ({:?}):\n  recorded {:?}\n  made     {made:?}",
                case.name, case.kind, case.gives
            ));
        }
    }
    assert!(
        differing.is_empty(),
        "{} of {count} replies differ from the composer's:\n{}",
        differing.len(),
        differing.join("\n")
    );
}

/// A file that lost its cases would let any rule pass.
#[test]
fn the_recorded_replies_cover_the_sample_mailbox_and_the_written_cases() {
    let Recorded { cases, .. } = recorded();
    let sample: Vec<_> = cases.iter().filter_map(|c| c.message_id).collect();
    // Every message twice: a reply and a reply to all.
    assert!(sample.len() >= 40, "{} of the sample mailbox", sample.len());
    for kind in [ReplyKind::Reply, ReplyKind::ReplyAll] {
        let of_kind = cases.iter().filter(|c| c.kind == kind).count();
        assert_eq!(of_kind * 2, cases.len(), "{kind:?}");
    }
    for written in [
        "your own message",
        "the website form",
        "the body",
        "the subject",
    ] {
        assert!(
            cases
                .iter()
                .any(|c| c.message_id.is_none() && c.name.starts_with(written)),
            "no written case for {written}"
        );
    }
}
