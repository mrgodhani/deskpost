//! The `change` and `undo` tools. The store does each in one write
//! transaction: the agent's level in every account, every conversation, the
//! limits, the work through the code the window uses, and the entry in the
//! list of what agents did. So the answer leaves after the entry is kept,
//! and a call that is refused changed nothing.
//!
//! An agent has ten ways to change a conversation and no other: nothing
//! here can say "delete for good", "Junk" or "sort future mail like this".
//! Neither answer holds anything of the mail.

use serde_json::{Map, Value, json};
use sortwren_core::model::{
    AgentAction, AgentChange, AgentChanged, AgentRefusal, AgentRefused, AgentTool, AgentUndo,
    ThreadId,
};

use super::{Arguments, Wrong, failed, given, refuse};
use crate::agents::gate::{Admitted, Kind, Refused};
use crate::state::{Core, Event, now};
use crate::sync;

/// The most conversations one call names. The store refuses more as well.
const MOST: usize = 50;

/// What the agent asked for, or why it cannot be asked.
fn asked(call: &Admitted, arguments: &Map<String, Value>) -> Result<AgentChange, Refused> {
    let none = Refused::Change(AgentRefused::Conversation);
    let mut arguments = Arguments::new(arguments);
    let conversations = arguments.list("conversations");
    let conversations = conversations.map_err(|()| Wrong::Conversations)?;
    let conversations = conversations.ok_or(Wrong::Conversations)?;
    let action = arguments.text("action").map_err(|()| Wrong::Action)?;
    let action = action.ok_or(Wrong::Action)?;
    let until = arguments.text("until").map_err(|()| Wrong::Until)?;
    let category = arguments.text("category");
    let category = category.map_err(|()| Wrong::CategoryFor)?;
    arguments.no_others()?;

    let action = match action {
        "mark_read" => AgentAction::MarkRead,
        "mark_unread" => AgentAction::MarkUnread,
        "favourite" => AgentAction::Favourite,
        "unfavourite" => AgentAction::Unfavourite,
        "archive" => AgentAction::Archive,
        "move_to_inbox" => AgentAction::MoveToInbox,
        "move_to_trash" => AgentAction::Trash,
        "snooze" => AgentAction::Snooze {
            until: until.and_then(given::moment).ok_or(Wrong::Until)?,
        },
        "unsnooze" => AgentAction::Unsnooze,
        "categorise" => {
            let category = category.ok_or(Wrong::CategoryFor)?;
            let own = Kind::Category.own(&call.mark, category);
            AgentAction::Categorize {
                category_id: own.ok_or(Wrong::Category)?.to_owned(),
            }
        }
        _ => return Err(Wrong::Action.into()),
    };
    if until.is_some() && !matches!(action, AgentAction::Snooze { .. }) {
        return Err(Wrong::Until.into());
    }
    if category.is_some() && !matches!(action, AgentAction::Categorize { .. }) {
        return Err(Wrong::CategoryFor.into());
    }

    if conversations.is_empty() || conversations.len() > MOST {
        return Err(Refused::Change(AgentRefused::TooMany));
    }
    let mut threads: Vec<ThreadId> = Vec::new();
    for id in conversations {
        // An id of another kind names no conversation.
        let own = id
            .as_str()
            .and_then(|id| Kind::Conversation.own(&call.mark, id));
        threads.push(own.and_then(|own| own.parse().ok()).ok_or(none)?);
    }
    Ok(AgentChange {
        mark: call.mark.clone(),
        threads,
        action,
    })
}

/// What the window's own change does next: sync takes the queued work to
/// the server, and the window loads the mail again. No toast, and nothing
/// that takes the person's own Undo offer.
fn done(core: &Core) {
    sync::nudge(core, None, false);
    core.emit(Event::MailChanged);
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

pub(super) fn change(
    core: &Core,
    call: &Admitted,
    arguments: &Map<String, Value>,
) -> Result<Value, Refused> {
    const TOOL: AgentTool = AgentTool::Change;
    let change = match asked(call, arguments) {
        Ok(change) => change,
        Err(wrong) => return Err(refuse(core, call, TOOL, wrong, &[])),
    };
    let applied = core.store.agent_apply(call.agent, &change, now());
    let (id, threads) = match applied.map_err(failed)? {
        AgentChanged::Changed { change, threads } => (change, threads),
        AgentChanged::Refused(refusal) => {
            return Err(refused(core, call, TOOL, Refused::Change, &refusal));
        }
    };
    // It is listed. Only now is anyone told.
    if !threads.is_empty() {
        done(core);
    }
    let changed: Vec<String> = threads
        .iter()
        .map(|thread| Kind::Conversation.id(&call.mark, thread))
        .collect();
    Ok(json!({
        "change": Kind::Change.id(&call.mark, id),
        "changed": changed,
    }))
}

pub(super) fn undo(
    core: &Core,
    call: &Admitted,
    arguments: &Map<String, Value>,
) -> Result<Value, Refused> {
    const TOOL: AgentTool = AgentTool::Undo;
    let asked = || {
        let mut arguments = Arguments::new(arguments);
        let change = arguments.text("change").map_err(|()| Wrong::Change)?;
        let change = change.ok_or(Wrong::Change)?;
        arguments.no_others()?;
        // An id of another kind names no change.
        let own = Kind::Change.own(&call.mark, change);
        let own = own.and_then(|own| own.parse::<i64>().ok());
        own.ok_or(Refused::Undo(AgentRefused::Change))
    };
    let change = match asked() {
        Ok(change) => change,
        Err(wrong) => return Err(refuse(core, call, TOOL, wrong, &[])),
    };
    let undone = core.store.agent_undo(call.agent, &call.mark, change, now());
    match undone.map_err(failed)? {
        AgentUndo::PutBack { count } => {
            done(core);
            Ok(json!({ "put_back": count }))
        }
        AgentUndo::Refused(refusal) => Err(refused(core, call, TOOL, Refused::Undo, &refusal)),
    }
}
