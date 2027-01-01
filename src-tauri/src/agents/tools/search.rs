//! The `search` tool. The store checks the agent's access and the limit,
//! reads the page and lists the search, all in one transaction. Then the
//! details are replaced here, outside the database. Then the entries get how
//! much was returned and replaced and let go of the conversations that did
//! not fit in the answer, and only then the answer leaves.

use std::collections::BTreeMap;

use deskpost_core::model::{
    AccountId, AgentFound, AgentLogResult, AgentPlace, AgentRefused, AgentSearch,
    AgentSearchFilters, AgentSearched, AgentTool, ThreadId,
};
use serde_json::{Map, Value, json};

use super::given::{self, ANSWER, Given, WITHHELD};
use super::{Arguments, Wrong, ends_line, failed, hand_over, holds_key, refuse, seen};
use crate::agents::gate::{Admitted, Kind, Refused};
use crate::state::{Core, now};

const TOOL: AgentTool = AgentTool::Search;

/// What the agent asked for, or which argument is not what the tool takes.
fn asked(call: &Admitted, arguments: &Map<String, Value>) -> Result<AgentSearch, Refused> {
    let mut arguments = Arguments::new(arguments);
    let query = arguments.text("query").map_err(|_| Wrong::Query)?;
    // A tab is a space to the search, and a space is what is kept: the one
    // character that is changed and not refused.
    let query = query.ok_or(Wrong::Query)?.replace('\t', " ");
    // The words of a search are kept in the list of what agents did, and
    // shown there to the person. So they hold no key, and they are one line
    // of which the person sees all: such a search is refused, not tidied.
    if holds_key(&query) {
        return Err(Wrong::Key.into());
    }
    if query.chars().any(ends_line) || !seen(&query) {
        return Err(Wrong::QueryUnseen.into());
    }
    let account = arguments.text("account").map_err(|_| Wrong::Account)?;
    let account_id = match account {
        // An id that is no account's is answered like an account that the
        // agent may not read.
        Some(id) => match Kind::Account.own(&call.mark, id) {
            Some(own) => Some(own.to_owned()),
            None => return Err(Refused::Search(AgentRefused::Access)),
        },
        None => None,
    };
    let place = match arguments.text("place").map_err(|_| Wrong::Place)? {
        None => None,
        Some("inbox") => Some(AgentPlace::Inbox),
        Some("snoozed") => Some(AgentPlace::Snoozed),
        Some("sent") => Some(AgentPlace::Sent),
        Some("archive") => Some(AgentPlace::Archive),
        Some("trash") => Some(AgentPlace::Trash),
        Some(_) => return Err(Wrong::Place.into()),
    };
    let category = arguments.text("category").map_err(|_| Wrong::Category)?;
    let category_id = match category {
        Some(id) => {
            let own = Kind::Category.own(&call.mark, id).ok_or(Wrong::Category)?;
            Some(own.to_owned())
        }
        None => None,
    };
    let unread = arguments.flag("unread").map_err(|_| Wrong::Unread)?;
    let mut day = |name| match arguments.text(name) {
        Ok(Some(date)) => given::day(date).map(Some).ok_or(Wrong::Date),
        Ok(None) => Ok(None),
        Err(_) => Err(Wrong::Date),
    };
    let (after, before) = (day("after")?, day("before")?);
    let limit = match arguments.number("limit").map_err(|_| Wrong::Limit)? {
        Some(limit @ 1..=50) => u32::try_from(limit).ok(),
        Some(_) => return Err(Wrong::Limit.into()),
        None => None,
    };
    let cursor = match arguments.text("cursor").map_err(|_| Wrong::Cursor)? {
        Some(cursor) => {
            let own = Kind::Cursor.own(&call.mark, cursor);
            let own = own.filter(|own| is_cursor(own)).ok_or(Wrong::Cursor)?;
            Some(own.to_owned())
        }
        None => None,
    };
    arguments.no_others()?;
    Ok(AgentSearch {
        query,
        account_id,
        filters: AgentSearchFilters {
            place,
            category_id,
            unread,
            after,
            before,
        },
        limit,
        cursor,
    })
}

/// Whether this is what the store gives as the place of the next page: the
/// date and the number of the last conversation.
fn is_cursor(own: &str) -> bool {
    let number = |part: &str| part.parse::<i64>().is_ok();
    own.split_once(':')
        .is_some_and(|(date, id)| number(date) && number(id))
}

pub(super) fn search(
    core: &Core,
    call: &Admitted,
    arguments: &Map<String, Value>,
) -> Result<Value, Refused> {
    let store = &core.store;
    let search = match asked(call, arguments) {
        Ok(search) => search,
        Err(wrong) => return Err(refuse(core, call, TOOL, wrong, &[])),
    };
    let searched = store.agent_search(call.agent, &call.mark, &search, now());
    let page = match searched.map_err(failed)? {
        AgentSearched::Found(page) => page,
        AgentSearched::Refused(refused) => {
            let why = match (refused.why, &search.account_id) {
                (AgentRefused::Access, None) => Refused::NoAccount,
                (why, _) => Refused::Search(why),
            };
            return Err(refuse(core, call, TOOL, why, &refused.accounts));
        }
    };

    // From here on nothing holds the database.
    let mut conversations: Vec<(&AgentFound, u32, Value)> = Vec::new();
    for found in &page.items {
        let mut given = Given::default();
        let conversation = conversation(&mut given, &call.mark, found);
        conversations.push((found, given.replaced, conversation));
    }
    let answer = loop {
        // What does not fit waits for the next page, which begins after the
        // last conversation of this one.
        let next = if conversations.len() == page.items.len() {
            page.next_cursor.clone()
        } else {
            let last = conversations.len().checked_sub(1);
            let last = last.and_then(|last| page.items.get(last));
            last.map(|found| format!("{}:{}", found.last_date, found.id))
        };
        let cursor = next.map(|own| Kind::Cursor.id(&call.mark, own));
        let list: Vec<&Value> = conversations.iter().map(|found| &found.2).collect();
        let answer = json!({
            "mail": given::mail("conversations", json!(list)),
            "next_cursor": cursor,
            "note": WITHHELD,
        });
        if given::length(&answer) < ANSWER || conversations.is_empty() {
            break answer;
        }
        conversations.pop();
    };

    let mut results: BTreeMap<AccountId, AgentLogResult> = page
        .accounts
        .iter()
        .map(|account| {
            let nothing = AgentLogResult {
                account_id: account.clone(),
                returned: 0,
                replaced: 0,
            };
            (account.clone(), nothing)
        })
        .collect();
    for (found, replaced, _) in &conversations {
        if let Some(result) = results.get_mut(&found.account_id) {
            result.returned += 1;
            result.replaced = result.replaced.saturating_add(*replaced);
        }
    }
    let results: Vec<AgentLogResult> = results.into_values().collect();
    // The list keeps the conversations that leave, not those that were found
    // and did not fit: they are listed with the page that gives them.
    let given: Vec<ThreadId> = conversations.iter().map(|found| found.0.id).collect();
    hand_over(core, page.call, &results, Some(&given), answer)
}

fn conversation(given: &mut Given, mark: &str, found: &AgentFound) -> Value {
    json!({
        "id": Kind::Conversation.id(mark, found.id),
        "account": Kind::Account.id(mark, &found.account_id),
        "subject": given.line(&found.subject),
        "sender": given.address(&found.from),
        "date": given::time(found.last_date),
        "snippet": given.snippet(found),
        "category": found.category.as_deref().map(|name| given.name(name)),
        "attachments": found.attachments,
    })
}
