//! The `write_draft` and `change_draft` tools, thin over the store's
//! `agent_write_draft` and `agent_change_draft`, which do each in one write
//! transaction: the agent's level in the draft's account, the conversation a
//! reply answers, the limit, the draft through the code the window uses, and
//! the entry in the list of what agents did. So the answer leaves after the
//! entry is kept, and a call that is refused wrote nothing.
//!
//! An agent can say only what stands here: no Bcc, no file, no forward, and
//! for a reply neither who it goes to nor its subject. Nothing here sends.
//! Neither answer holds anything of the mail, and nothing is put back into
//! what the agent wrote: a placeholder stays a placeholder.

use serde_json::{Map, Value, json};
use sortwren_core::model::{
    Address, AgentDraftChange, AgentDrafted, AgentNewDraft, AgentRefusal, AgentRefused, AgentTool,
    DraftKind,
};

use super::{Arguments, Wrong, failed, refuse};
use crate::agents::gate::{Admitted, Kind, Refused};
use crate::state::Core;

/// The most addresses in `to`, and in `cc`.
const ADDRESSES: usize = 50;
/// No address is longer.
const ADDRESS: usize = 254;
/// The most characters of a subject.
const SUBJECT: usize = 300;
/// The most characters of the text an agent writes.
const BODY: usize = 100_000;

/// An address as servers know it, and nothing else: no name, no space, no
/// second address, and no character a person cannot see. Sending checks it
/// again, as it does for the person's own.
fn address(text: &str) -> Option<Address> {
    let (local, domain) = text.rsplit_once('@')?;
    let plain = |part: &str, others: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_alphanumeric() || others.contains(c))
    };
    let fine = text.chars().count() <= ADDRESS
        && plain(local, ".!#$%&'*+/=?^_`{|}~-")
        && plain(domain, ".-");
    fine.then(|| Address {
        name: None,
        email: text.to_owned(),
    })
}

fn addresses(
    arguments: &mut Arguments<'_>,
    name: &'static str,
) -> Result<Option<Vec<Address>>, Wrong> {
    let Some(given) = arguments.list(name).map_err(|()| Wrong::Addresses)? else {
        return Ok(None);
    };
    if given.len() > ADDRESSES {
        return Err(Wrong::Addresses);
    }
    let read = given.iter().map(|one| one.as_str().and_then(address));
    let read: Option<Vec<Address>> = read.collect();
    read.map(Some).ok_or(Wrong::Addresses)
}

/// One line.
fn subject(arguments: &mut Arguments<'_>) -> Result<Option<String>, Wrong> {
    let given = arguments.text("subject").map_err(|()| Wrong::Subject)?;
    let fine = |text: &&str| text.chars().count() <= SUBJECT && !text.chars().any(char::is_control);
    match given {
        Some(text) => Some(text).filter(fine).map(|text| Some(text.to_owned())),
        None => Some(None),
    }
    .ok_or(Wrong::Subject)
}

fn body(arguments: &mut Arguments<'_>) -> Result<Option<String>, Wrong> {
    let given = arguments.text("body").map_err(|()| Wrong::Body)?;
    match given {
        Some(text) if text.chars().count() > BODY => Err(Wrong::Body),
        given => Ok(given.map(str::to_owned)),
    }
}

/// The draft the agent asked for, or why it cannot be asked.
fn new(call: &Admitted, arguments: &Map<String, Value>) -> Result<AgentNewDraft, Refused> {
    let mut arguments = Arguments::new(arguments);
    let account = arguments.text("account").map_err(|()| Wrong::Account)?;
    let account = account.and_then(|id| Kind::Account.own(&call.mark, id));
    let account = account.ok_or(Wrong::Account)?;
    let kind = arguments.text("kind").map_err(|()| Wrong::Kind)?;
    // There is no word for a forward.
    let kind = match kind {
        Some("new") => DraftKind::New,
        Some("reply") => DraftKind::Reply,
        Some("reply_to_all") => DraftKind::ReplyAll,
        _ => return Err(Wrong::Kind.into()),
    };
    let conversation = arguments.text("conversation");
    let conversation = conversation.map_err(|()| Wrong::Conversation)?;
    let to = addresses(&mut arguments, "to")?;
    let cc = addresses(&mut arguments, "cc")?;
    let subject = subject(&mut arguments)?;
    let body = body(&mut arguments)?.ok_or(Wrong::Body)?;
    arguments.no_others()?;

    let thread = match conversation {
        None => None,
        Some(id) => {
            // An id of another kind names no conversation.
            let own = Kind::Conversation.own(&call.mark, id);
            let own = own.and_then(|own| own.parse().ok());
            Some(own.ok_or(Refused::Draft(AgentRefused::Conversation))?)
        }
    };
    Ok(AgentNewDraft {
        mark: call.mark.clone(),
        account_id: account.to_owned(),
        kind,
        thread,
        to,
        cc,
        subject,
        body,
    })
}

/// What the agent wants different, or why it cannot be asked.
fn different(call: &Admitted, arguments: &Map<String, Value>) -> Result<AgentDraftChange, Refused> {
    let mut arguments = Arguments::new(arguments);
    let draft = arguments.text("draft").map_err(|()| Wrong::Draft)?;
    let draft = draft.ok_or(Wrong::Draft)?;
    let version = arguments.number("version").map_err(|()| Wrong::Version)?;
    let version = version.ok_or(Wrong::Version)?;
    let to = addresses(&mut arguments, "to")?;
    let cc = addresses(&mut arguments, "cc")?;
    let subject = subject(&mut arguments)?;
    let body = body(&mut arguments)?;
    arguments.no_others()?;
    if to.is_none() && cc.is_none() && subject.is_none() && body.is_none() {
        return Err(Wrong::Nothing.into());
    }
    // An id of another kind names no draft.
    let own = Kind::Draft.own(&call.mark, draft);
    let own = own.and_then(|own| own.parse::<i64>().ok());
    Ok(AgentDraftChange {
        mark: call.mark.clone(),
        draft: own.ok_or(Refused::ChangeDraft(AgentRefused::Draft))?,
        version,
        to,
        cc,
        subject,
        body,
    })
}

/// Lists a refusal of the store before the agent is told.
fn refused(
    core: &Core,
    call: &Admitted,
    tool: AgentTool,
    why: fn(AgentRefused) -> Refused,
    refusal: &AgentRefusal,
) -> Refused {
    refuse(core, call, tool, why(refusal.why), &refusal.accounts)
}

pub(super) fn write(
    core: &Core,
    call: &Admitted,
    arguments: &Map<String, Value>,
) -> Result<Value, Refused> {
    const TOOL: AgentTool = AgentTool::WriteDraft;
    let draft = match new(call, arguments) {
        Ok(draft) => draft,
        Err(wrong) => return Err(refuse(core, call, TOOL, wrong, &[])),
    };
    // It is listed, and the window is told, before the agent is.
    let written = core.agent_write_draft(call.agent, &draft);
    match written.map_err(failed)? {
        AgentDrafted::Saved { draft, version, .. } => Ok(json!({
            "draft": Kind::Draft.id(&call.mark, draft),
            "version": version,
        })),
        AgentDrafted::Refused(refusal) => Err(refused(core, call, TOOL, Refused::Draft, &refusal)),
    }
}

pub(super) fn change(
    core: &Core,
    call: &Admitted,
    arguments: &Map<String, Value>,
) -> Result<Value, Refused> {
    const TOOL: AgentTool = AgentTool::ChangeDraft;
    let change = match different(call, arguments) {
        Ok(change) => change,
        Err(wrong) => return Err(refuse(core, call, TOOL, wrong, &[])),
    };
    let changed = core.agent_change_draft(call.agent, &change);
    match changed.map_err(failed)? {
        AgentDrafted::Saved { version, .. } => Ok(json!({ "version": version })),
        AgentDrafted::Refused(refusal) => {
            Err(refused(core, call, TOOL, Refused::ChangeDraft, &refusal))
        }
    }
}
