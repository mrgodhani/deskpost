//! The `read` tool. The store checks the agent's level, the conversation and
//! the limit, reads the messages and lists the read, all in one transaction.
//! Then the details are replaced here, outside the database, in the whole
//! text of a message before it is cut. Then the entry gets how much was
//! returned and replaced, and only then the answer leaves.
//!
//! An agent gets the plain text of a message, never its HTML, and is told
//! when there is HTML too. Nothing is fetched. A message that came without
//! plain text has the text that was made from its HTML when it arrived, and
//! that holds what the HTML has but does not show.

use deskpost_ai::Verdict;
use deskpost_core::LookedAt;
use deskpost_core::model::{
    Address, AgentConversation, AgentHandedFile, AgentHandedMessage, AgentHandedOver,
    AgentLogResult, AgentReading, AgentRefused, AgentTool, Message, MessageId, ThreadDetail,
    ThreadId,
};
use serde_json::{Map, Value, json};

use super::given::{self, ANSWER, Given, MESSAGE_TEXT, WITHHELD};
use super::{Arguments, Wrong, failed, hand_over, refuse};
use crate::agents::gate::{Admitted, Kind, Refused};
use crate::state::{Core, now};

const TOOL: AgentTool = AgentTool::Read;

/// The most people of one message's "to" or "cc" that are named, and the
/// most files. How many more there are is said.
const LISTED: usize = 20;

struct Asked {
    thread: ThreadId,
    from_message: Option<MessageId>,
    offset: usize,
}

/// Deskpost's own number in an id of this kind. `None` also for an id of
/// another kind, which names no conversation.
fn number(kind: Kind, mark: &str, id: &str) -> Option<i64> {
    kind.own(mark, id)?.parse().ok()
}

fn asked(call: &Admitted, arguments: &Map<String, Value>) -> Result<Asked, Refused> {
    let none = Refused::Read(AgentRefused::Conversation);
    let mut arguments = Arguments::new(arguments);
    let conversation = arguments.text("conversation").map_err(|()| none)?;
    let conversation = conversation.ok_or(Wrong::Conversation)?;
    let thread = number(Kind::Conversation, &call.mark, conversation).ok_or(none)?;
    let from_message = match arguments.text("from_message").map_err(|()| none)? {
        Some(id) => Some(number(Kind::Message, &call.mark, id).ok_or(none)?),
        None => None,
    };
    let offset = arguments.number("offset").map_err(|()| Wrong::Offset)?;
    let offset = usize::try_from(offset.unwrap_or(0)).map_err(|_| Wrong::Offset)?;
    arguments.no_others()?;
    Ok(Asked {
        thread,
        from_message,
        offset,
    })
}

pub(super) fn read(
    core: &Core,
    call: &Admitted,
    arguments: &Map<String, Value>,
) -> Result<Value, Refused> {
    let store = &core.store;
    let asked = match asked(call, arguments) {
        Ok(asked) => asked,
        Err(wrong) => return Err(refuse(core, call, TOOL, wrong, &[])),
    };
    let reading = store.agent_read(
        call.agent,
        &call.mark,
        asked.thread,
        asked.from_message,
        now(),
    );
    let read = match reading.map_err(failed)? {
        AgentReading::Read(read) => read,
        AgentReading::Refused(refused) => {
            let why = Refused::Read(refused.why);
            return Err(refuse(core, call, TOOL, why, &refused.accounts));
        }
    };
    let account = read.thread.summary.account_id.clone();

    // From here on nothing holds the database. The conversation is looked at
    // once more, as it is about to be handed over: what is noted of it may
    // be from before Deskpost knew some of the words that tell.
    if Verdict::of(&read.thread).kept_back() {
        // Noted, so that no search finds it. That fails when the mail has
        // changed meanwhile, and then it is looked at again anyway.
        let _ = store.note_letting_in(&[LookedAt::new(&read.thread, true, |_| true)]);
        let none = Refused::Read(AgentRefused::Conversation);
        return Err(refuse(core, call, TOOL, none, &[account]));
    }

    let mut given = Given::default();
    let (answer, returned) = answer(&mut given, &call.mark, &read, &asked)?;
    let result = AgentLogResult {
        account_id: account,
        returned,
        replaced: given.replaced,
    };
    hand_over(core, read.call, &[result], None, answer)
}

/// Up to `LISTED` of them, and how many were left out.
fn people(given: &mut Given, people: &[Address]) -> (Vec<Value>, usize) {
    let listed = people.iter().take(LISTED);
    let listed = listed.map(|person| given.address(person)).collect();
    (listed, people.len().saturating_sub(LISTED))
}

/// A message without its text.
fn envelope(given: &mut Given, mark: &str, message: &Message) -> Map<String, Value> {
    let (to, to_more) = people(given, &message.to);
    let (cc, cc_more) = people(given, &message.cc);
    // A picture in the text is no file of its own.
    let files: Vec<_> = message.attachments.iter().filter(|a| !a.inline).collect();
    let attachments: Vec<Value> = files
        .iter()
        .take(LISTED)
        .map(|file| json!({ "name": given.name(&file.filename), "size": file.size }))
        .collect();
    let envelope = json!({
        "id": Kind::Message.id(mark, message.id),
        "from": given.address(&message.from),
        "to": to,
        "to_not_listed": to_more,
        "cc": cc,
        "cc_not_listed": cc_more,
        "date": given::time(message.date),
        "subject": given.line(&message.subject),
        "also_has_html": message.has_html,
        "attachments": attachments,
        "attachments_not_listed": files.len().saturating_sub(LISTED),
    });
    match envelope {
        Value::Object(envelope) => envelope,
        _ => Map::new(),
    }
}

/// What a read hands over of a conversation, for the person to see in the
/// list of what agents did: the same texts through the same replacing, with
/// the same people and files left out past the twentieth. Only the cuts of
/// an answer are not made: all messages, each with its whole text. That can
/// be more than the read handed over, so it says both: `given`, the messages
/// in that answer, and how many the conversation has now.
pub(crate) fn handed_over(
    thread: &ThreadDetail,
    category: Option<&str>,
    given: u32,
) -> AgentHandedOver {
    let mut replacing = Given::default();
    let summary = &thread.summary;
    let subject = replacing.line(&summary.subject);
    let category = category.map(|name| replacing.name(name));
    let reason = summary.reason.as_ref().map(|why| replacing.line(&why.text));
    let mut messages = Vec::new();
    for message in &thread.messages {
        let mut some = |people: &[Address]| -> Vec<Address> {
            let listed = people.iter().take(LISTED);
            listed.map(|person| replacing.person(person)).collect()
        };
        let (to, cc) = (some(&message.to), some(&message.cc));
        // A picture in the text is no file of its own.
        let files = message.attachments.iter().filter(|file| !file.inline);
        let attachments = files.take(LISTED).map(|file| AgentHandedFile {
            name: replacing.name(&file.filename),
            size: file.size,
        });
        let attachments = attachments.collect();
        messages.push(AgentHandedMessage {
            from: replacing.person(&message.from),
            to,
            cc,
            date: message.date,
            subject: replacing.line(&message.subject),
            text: replacing.whole(&message.text),
            attachments,
        });
    }
    AgentHandedOver {
        subject,
        category,
        reason,
        now: u32::try_from(messages.len()).unwrap_or(u32::MAX),
        messages,
        replaced: replacing.replaced,
        given,
    }
}

/// `length` characters of a text from the character `from` on, and whether
/// more follow.
fn part(text: &str, from: usize, length: usize) -> (&str, bool) {
    let start = text
        .char_indices()
        .nth(from)
        .map_or(text.len(), |(at, _)| at);
    let rest = &text[start..];
    match rest.char_indices().nth(length) {
        Some((end, _)) => (&rest[..end], true),
        None => (rest, false),
    }
}

/// How many characters of an answer one character of a text takes, as
/// `serde_json` writes it: a quote, a backslash and a line break take two.
fn in_json(character: char) -> usize {
    match character {
        '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
        '\0'..='\u{1f}' => 6,
        _ => 1,
    }
}

/// How many characters from the start of a text take at most `room`
/// characters of an answer.
fn fitting(text: &str, room: usize) -> usize {
    let mut taken = 0;
    let fits = |character: &char| {
        taken += in_json(*character);
        taken <= room
    };
    text.chars().take_while(fits).count()
}

/// The answer, and how many messages it holds. It starts at the message and
/// the place the agent named, takes whole messages while they fit, cuts a
/// text that is too long, and says where to go on.
fn answer(
    given: &mut Given,
    mark: &str,
    read: &AgentConversation,
    asked: &Asked,
) -> Result<(Value, u32), Refused> {
    let summary = &read.thread.summary;
    let messages = &read.thread.messages;
    let first = match asked.from_message {
        Some(id) => messages.iter().position(|message| message.id == id),
        None => Some(0),
    };
    let first = first.ok_or(Refused::Failed)?;
    let subject = given.line(&summary.subject);
    let category = read.category.as_deref().map(|name| given.name(name));
    let reason = summary.reason.as_ref().map(|why| given.line(&why.text));
    let whole = |list: &[Value], next: &Value| {
        let conversation = json!({
            "id": Kind::Conversation.id(mark, summary.id),
            "account": Kind::Account.id(mark, &summary.account_id),
            "subject": subject,
            "category": category,
            "sorted_there_because": reason,
            "messages": list,
        });
        json!({
            "mail": given::mail("conversation", conversation),
            "next": next,
            "note": WITHHELD,
        })
    };
    let goes_on = |id: MessageId, offset: usize| json!({ "from_message": Kind::Message.id(mark, id), "offset": offset });

    let mut list: Vec<Value> = Vec::new();
    let mut next = Value::Null;
    for (at, message) in messages.iter().enumerate().skip(first) {
        let from = if at == first { asked.offset } else { 0 };
        let mut envelope = envelope(given, mark, message);
        // The whole text first, and then the cut: a detail that lies across
        // the cut is not there on either side of it.
        let text = given.whole(&message.text);
        let following = messages.get(at + 1).map(|next| goes_on(next.id, 0));
        let mut length = MESSAGE_TEXT;
        // Whether the next message may follow this one in the same answer.
        let whole_and_fits = loop {
            let (text, more) = part(&text, from, length);
            let shown = text.chars().count();
            envelope.insert("text".into(), json!(text));
            envelope.insert("text_starts_at".into(), json!(from));
            let after = if more {
                goes_on(message.id, from + shown)
            } else {
                following.clone().unwrap_or(Value::Null)
            };
            list.push(Value::Object(envelope.clone()));
            let over = (given::length(&whole(&list, &after)) + 1).saturating_sub(ANSWER);
            if over == 0 {
                next = after;
                break !more;
            }
            list.pop();
            if !list.is_empty() {
                // It does not fit after the others. It comes next, whole.
                next = goes_on(message.id, from);
                break false;
            }
            // Alone it is cut by as much as the answer is too long. That is
            // counted as the answer writes the text, and so that the place
            // to go on always moves: never a part without text while text
            // is left.
            let written: usize = text.chars().map(in_json).sum();
            length = fitting(text, written.saturating_sub(over)).min(shown.saturating_sub(1));
            if length == 0 {
                // Not one character fits beside the rest of the message.
                // Its people, files and subject are cut so that together
                // they stay under an answer, so this is not reached.
                return Err(Refused::Failed);
            }
        };
        if !whole_and_fits {
            break;
        }
    }
    let returned = u32::try_from(list.len()).unwrap_or(u32::MAX);
    Ok((whole(&list, &next), returned))
}
