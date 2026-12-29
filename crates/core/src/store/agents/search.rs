//! An agent's search: the first of the two steps before an answer leaves.
//! Whether a conversation lets someone in is noted here too, because a search
//! finds only those that are known not to.

use rusqlite::params;

use super::{limits, log, name_of};
use crate::error::Result;
use crate::model::{
    AccountId, AgentId, AgentPlace, AgentRefused, AgentSearch, AgentSearchPage, AgentSearched,
    AgentTool, Millis, NewAgentLogEntry, ThreadId, ThreadQuery, View,
};
use crate::search;
use crate::store::threads::{ForAgent, agent_page};
use crate::store::{Store, collect, run};

/// The conversations of a page when the agent names no number.
const PAGE: u32 = 25;

impl Store {
    /// Searches for an agent, in the account it names or in every account it
    /// may read, and lists the search with what it found. In one transaction:
    /// the agent's access, the limit, the page and its entries in the list. So
    /// nothing is found that is not listed, and a search that is refused or
    /// fails is neither counted nor listed here.
    ///
    /// Never found: mail in Junk, in an account without access, and
    /// conversations that let someone in or were not looked at yet.
    pub fn agent_search(
        &self,
        id: AgentId,
        search: &AgentSearch,
        now: Millis,
    ) -> Result<AgentSearched> {
        let Some(words) = search::parse_whole(&search.query) else {
            return Ok(AgentSearched::Refused(AgentRefused::QueryTooLong));
        };
        let filters = &search.filters;
        let query = ThreadQuery {
            view: match filters.place {
                None | Some(AgentPlace::Inbox) => View::Inbox,
                Some(AgentPlace::Snoozed) => View::Snoozed,
                Some(AgentPlace::Sent) => View::Sent,
                Some(AgentPlace::Archive) => View::Archive,
                Some(AgentPlace::Trash) => View::Trash,
            },
            account_id: None,
            category_id: filters.category_id.clone(),
            search: None,
            unread_only: false,
            cursor: search.cursor.clone(),
            limit: search.limit.unwrap_or(PAGE),
        };
        self.write(|tx| {
            name_of(tx, id)?;
            let may_read: Vec<AccountId> = collect(
                tx,
                "SELECT account_id FROM agent_accounts
                 WHERE agent_id = ?1 AND level <> 'none' ORDER BY account_id",
                [id],
                |row| Ok(row.get(0)?),
            )?;
            let accounts = match &search.account_id {
                Some(account) if may_read.contains(account) => vec![account.clone()],
                None if !may_read.is_empty() => may_read,
                _ => return Ok(AgentSearched::Refused(AgentRefused::Access)),
            };
            if let Some(stop) = limits::count(tx, id, AgentTool::Search, 1, now)? {
                return Ok(AgentSearched::Refused(AgentRefused::Stopped(stop)));
            }
            let agent = ForAgent {
                accounts: &accounts,
                everywhere: filters.place.is_none(),
                unread: filters.unread,
                after: filters.after,
                before: filters.before,
            };
            let page = agent_page(tx, &query, words, &agent, now)?;
            let filters = serde_json::to_string(filters)?;
            let entries: Vec<NewAgentLogEntry> = accounts
                .iter()
                .map(|account| NewAgentLogEntry {
                    account_id: account.clone(),
                    threads: page
                        .items
                        .iter()
                        .filter(|thread| thread.account_id == *account)
                        .map(|thread| thread.id)
                        .collect(),
                    query: Some(search.query.clone()),
                    filters: Some(filters.clone()),
                    ..NewAgentLogEntry::default()
                })
                .collect();
            let call = log::write(tx, id, AgentTool::Search, now, &entries)?;
            Ok(AgentSearched::Found(AgentSearchPage {
                call,
                items: page.items,
                next_cursor: page.next_cursor,
            }))
        })
    }

    /// Notes for each conversation whether it lets someone in: whether it
    /// holds a sign-in code or link, a password reset, a password or a key.
    /// Until that is noted an agent's search leaves the conversation out. One
    /// that is gone by now is passed over.
    pub fn note_letting_in(&self, conversations: &[(ThreadId, bool)]) -> Result<()> {
        self.write(|tx| {
            for (id, lets_in) in conversations {
                let sql = "UPDATE threads SET lets_someone_in = ?2 WHERE id = ?1";
                run(tx, sql, params![id, lets_in])?;
            }
            Ok(())
        })
    }
}
