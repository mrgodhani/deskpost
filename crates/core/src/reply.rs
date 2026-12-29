//! What a reply starts with: who it goes to, the Cc of a reply to all, the
//! "Re:" subject and the body with the account's signature.
//!
//! The rule was the composer's, in `src/stores/compose.ts`. What that made of
//! every message of the sample mailbox and of written cases is recorded in
//! `src/lib/sample/replies.json`, and `tests/reply.rs` holds this rule to it.
//! So text is cut and compared here as JavaScript does it.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::model::{Account, Address, Message};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReplyKind {
    Reply,
    ReplyAll,
}

/// The fields of a reply before the person has changed anything.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub subject: String,
    pub body: String,
}

/// The reply of `account` to `source`, with `body` as its text so far.
#[must_use]
pub fn reply(account: &Account, source: &Message, kind: ReplyKind, body: &str) -> Reply {
    let me = account.email.to_lowercase();
    let is_me = |address: &Address| address.email.to_lowercase() == me;
    let own = is_me(&source.from);
    let to = recipients(source, own, is_me);
    let cc = match kind {
        ReplyKind::Reply => Vec::new(),
        ReplyKind::ReplyAll => {
            let mut taken: HashSet<String> = to.iter().map(|a| a.email.to_lowercase()).collect();
            taken.insert(me.clone());
            // Your own message already has its readers in To.
            let readers = if own { &[][..] } else { &source.to[..] };
            unique(readers.iter().chain(&source.cc), taken)
        }
    };
    Reply {
        to: unique(to, HashSet::new()),
        cc,
        subject: answering(&source.subject),
        body: signed(body, &account.signature),
    }
}

/// Who a reply goes to. Answering your own message writes to the same people
/// again. A form on your website also writes from your address, but only to
/// you, and names the visitor as the one to answer.
fn recipients(source: &Message, own: bool, is_me: impl Fn(&Address) -> bool) -> &[Address] {
    let form = source.to.iter().all(&is_me) && source.reply_to.iter().any(|a| !is_me(a));
    if own && !form {
        &source.to
    } else if source.reply_to.is_empty() {
        std::slice::from_ref(&source.from)
    } else {
        &source.reply_to
    }
}

/// Each address once, the first time it appears, without those already taken.
fn unique<'a>(
    list: impl IntoIterator<Item = &'a Address>,
    mut seen: HashSet<String>,
) -> Vec<Address> {
    list.into_iter()
        .filter(|a| seen.insert(a.email.to_lowercase()))
        .cloned()
        .collect()
}

/// A subject that already starts with "Re:" stays as it is.
fn answering(subject: &str) -> String {
    let rest = subject.trim_start_matches(is_space);
    let mut letters = rest.chars();
    let re = matches!(letters.next(), Some('r' | 'R')) && matches!(letters.next(), Some('e' | 'E'));
    if re
        && letters
            .as_str()
            .trim_start_matches(is_space)
            .starts_with(':')
    {
        subject.to_owned()
    } else {
        format!("Re: {subject}")
    }
}

/// The body with the signature under it, exactly once. AI drafts sign off with
/// the person's name. The signature replaces that, not repeats it.
pub(crate) fn signed(body: &str, signature: &str) -> String {
    let signature = signature.trim_matches(is_space);
    if signature.is_empty() {
        return body.to_owned();
    }
    if body.is_empty() {
        return format!("\n\n{signature}");
    }
    let mut lines: Vec<&str> = body.trim_end_matches(is_space).split('\n').collect();
    let last = lines.last().map_or_else(String::new, |line| {
        line.trim_matches(is_space).to_lowercase()
    });
    let name = signature
        .split('\n')
        .next()
        .unwrap_or_default()
        .trim_matches(is_space)
        .to_lowercase();
    let first_name = name.split(is_space).next().unwrap_or_default();
    if !last.is_empty() && (last == name || last == first_name) {
        lines.pop();
    }
    let text = lines.join("\n");
    format!("{}\n\n{signature}", text.trim_end_matches(is_space))
}

/// White space as JavaScript's `trim` and `\s` see it, which is not quite
/// Rust's: the byte order mark counts, the "next line" control does not.
fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}
