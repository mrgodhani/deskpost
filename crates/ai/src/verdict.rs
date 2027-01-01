//! Whether agents may have a conversation, and which of its messages they get
//! with a detail replaced. Everything that decides it is here and in the files
//! this one uses: the words and shapes in `sensitive.rs`, what those borrow
//! from `redact.rs`, and the characters nobody sees in `unseen.rs`.
//!
//! The app notes a verdict in the mailbox and an agent's search goes by the
//! note, so a change to any of these files may need a higher `RECOGNISERS`. A
//! test in `tests/agent.rs` asks for it, and lets these files use no others of
//! this crate.

use deskpost_core::model::{Message, ThreadDetail};

use crate::sensitive;
use crate::unseen::visible;

/// What was decided about one conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verdict {
    kept_back: bool,
}

impl Verdict {
    /// Reads every message of the conversation.
    ///
    /// It is kept back when it lets someone in, and also when that cannot be
    /// known: a message with formatting of which no text could be made may say
    /// anything.
    pub fn of(thread: &ThreadDetail) -> Self {
        let unknown = |message: &Message| message.has_html && message.text.trim().is_empty();
        Self {
            kept_back: thread.messages.iter().any(unknown) || lets_someone_in(thread),
        }
    }

    /// Whether agents get nothing of the conversation.
    pub fn kept_back(self) -> bool {
        self.kept_back
    }

    /// Whether an agent gets this message of the conversation with a detail
    /// replaced, in anything a search matches its words against: the subject,
    /// the names and addresses of the people, and the text. The names of files
    /// are looked at too, so that the answer is about all an agent gets of a
    /// message. Each text is looked at by itself and whole, as it is handed
    /// over. True of every message when the conversation is kept back.
    ///
    /// The message is read only when this is asked, as a read by an agent
    /// needs no more than `kept_back`.
    pub fn replaces(self, message: &Message) -> bool {
        let replaced = hides_more_than_a_link;
        let people = std::iter::once(&message.from)
            .chain(&message.to)
            .chain(&message.cc);
        let mut people =
            people.flat_map(|person| person.name.as_deref().into_iter().chain([&*person.email]));
        let mut files = message.attachments.iter().map(|file| &*file.filename);
        self.kept_back
            || replaced(&message.subject)
            || people.any(replaced)
            || files.any(replaced)
            || replaced(&message.text)
    }
}

/// Whether any message lets someone in: with a sign-in code or link, a
/// password reset, a password or a key. Such mail is never sorted
/// automatically, as nobody would see the request first.
///
/// This is narrower than `Verdict::kept_back`: mail with formatting of which
/// no text could be made is not kept from automatic sorting. Keeping it back
/// there too changes what is sent, so it is the owner's to decide, and
/// docs/privacy.md would have to say so first.
///
/// A subject and its text are also read as one, as "Your code" may be all the
/// subject says and "481 516" all the text.
pub fn lets_someone_in(thread: &ThreadDetail) -> bool {
    /// A name in the subject has its value at the start of the text.
    const START: usize = 200;
    thread.messages.iter().any(|message| {
        let subject = visible(&message.subject);
        let text = visible(&message.text);
        if sensitive::lets_someone_in(&subject) || sensitive::lets_someone_in(&text) {
            return true;
        }
        let whole = format!("{subject}\n{text}");
        let start = whole
            .char_indices()
            .nth(subject.chars().count() + 1 + START)
            .map_or(whole.len(), |(at, _)| at);
        sensitive::says_it_lets_someone_in(&whole)
            || sensitive::holds_what_lets_someone_in(&whole[..start])
    })
}

/// Whether `for_agent` replaces more in this text than the tails of links: a
/// card number, a date of birth, a password and the like. An agent's words
/// find a message only where this is false of all it gets of it. The index
/// of words holds the mail as it came, so a match would tell such a detail
/// piece by piece.
///
/// The tail of a link does not count. Nearly all mail has one, and it is one
/// word of the index, which a search confirms only when it is guessed whole.
/// What another rule recognises inside a tail does count.
pub(crate) fn hides_more_than_a_link(text: &str) -> bool {
    sensitive::holds_more_than_link_details(&visible(text))
}
