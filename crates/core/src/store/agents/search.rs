//! An agent's search: the first of the two steps before an answer leaves.
//! Whether a conversation lets someone in is noted here too, because a search
//! finds only those that are known not to.

use rusqlite::{Connection, params};

use super::change::{current, refusal};
use super::{limits, log, name_of};
use crate::error::Result;
use crate::model::{
    AccountId, Address, AgentFound, AgentId, AgentPlace, AgentRefused, AgentSearch,
    AgentSearchPage, AgentSearched, AgentTool, Message, MessageId, Millis, NewAgentLogEntry,
    ThreadDetail, ThreadId, ThreadQuery, ThreadSummary, View,
};
use crate::search;
use crate::store::threads::{ForAgent, VISIBLE, agent_page, shown};
use crate::store::{Store, collect, first, run};

/// Where the number of the rules is noted that conversations were looked at
/// with, in `kv`.
const RULES: &str = "looked_at_with";

/// What was read of a conversation to tell whether it lets someone in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LookedAt {
    pub thread: ThreadId,
    /// Every message the conversation showed when it was read.
    pub messages: Vec<MessageId>,
    pub lets_in: bool,
    /// Those of the messages that an agent gets with a detail replaced. An
    /// agent's words do not find them.
    pub replaced: Vec<MessageId>,
}

impl LookedAt {
    /// `replaced` says of a message whether an agent gets it with a detail
    /// replaced, in anything a search matches words against.
    pub fn new(read: &ThreadDetail, lets_in: bool, replaced: impl Fn(&Message) -> bool) -> Self {
        let messages = read.messages.iter();
        Self {
            thread: read.summary.id,
            messages: messages.clone().map(|message| message.id).collect(),
            lets_in,
            replaced: messages
                .filter(|message| replaced(message))
                .map(|message| message.id)
                .collect(),
        }
    }
}

/// The conversations of a page when the agent names no number.
const PAGE: u32 = 25;

/// How much of a message's text a snippet is made from, in characters. A
/// message can hold two million, and a page has fifty.
pub const SNIPPET_FROM: usize = 8_000;

/// What a search tells of one conversation beyond its own row: who wrote the
/// newest message it shows, the start of that message's text, the name of
/// its category and the number of its files.
fn found(connection: &Connection, thread: ThreadSummary) -> Result<AgentFound> {
    let shown = format!("m.thread_id = ?1 AND m.missing_since IS NULL AND {VISIBLE}");
    // One character more than is used, to tell whether the text goes on.
    let newest = first(
        connection,
        &format!(
            "SELECT m.from_name, m.from_email, substr(b.text, 1, ?2)
             FROM messages m JOIN bodies b ON b.message_id = m.id
             WHERE {shown} ORDER BY m.date DESC, m.id DESC LIMIT 1"
        ),
        params![
            thread.id,
            i64::try_from(SNIPPET_FROM + 1).unwrap_or(i64::MAX)
        ],
        |row| {
            let from = Address {
                name: row.get(0)?,
                email: row.get(1)?,
            };
            Ok((from, row.get::<_, String>(2)?))
        },
    )?;
    let (from, mut text) = newest.unwrap_or_else(|| {
        let nobody = Address {
            name: None,
            email: String::new(),
        };
        (nobody, String::new())
    });
    let text_cut = match text.char_indices().nth(SNIPPET_FROM) {
        Some((at, _)) => {
            text.truncate(at);
            true
        }
        None => false,
    };
    let attachments: u32 = connection.query_row(
        &format!(
            "SELECT COUNT(*) FROM attachments a JOIN messages m ON m.id = a.message_id
             WHERE {shown} AND a.inline = 0"
        ),
        [thread.id],
        |row| row.get(0),
    )?;
    let category = match &thread.category_id {
        Some(id) => category_name(connection, id)?,
        None => None,
    };
    Ok(AgentFound {
        id: thread.id,
        account_id: thread.account_id,
        subject: thread.subject,
        from,
        last_date: thread.last_date,
        category,
        attachments,
        text,
        text_cut,
    })
}

/// The name of a category, for what an agent is told of a conversation.
pub(super) fn category_name(connection: &Connection, id: &str) -> Result<Option<String>> {
    let sql = "SELECT name FROM categories WHERE id = ?1";
    first(connection, sql, [id], |row| Ok(row.get(0)?))
}

impl Store {
    /// Searches for an agent, in the account it names or in every account it
    /// may read, and lists the search with what it found. In one transaction:
    /// the agent's access, the limit, the page and its entries in the list. So
    /// nothing is found that is not listed, and a search that is refused or
    /// fails is neither counted nor listed here. `mark` is the mailbox mark
    /// that the call was let in with.
    ///
    /// Never found: mail in Junk, in an account without access, and
    /// conversations that let someone in or were not looked at yet.
    ///
    /// A refusal names the accounts to list it under: those the search was
    /// to look in, when the agent may read them.
    pub fn agent_search(
        &self,
        id: AgentId,
        mark: &str,
        search: &AgentSearch,
        now: Millis,
    ) -> Result<AgentSearched> {
        // Before anything else is read: a query that is too long is not kept.
        let words = search::parse_whole(&search.query);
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
            let refused = |why, accounts| Ok(AgentSearched::Refused(refusal(why, accounts)));
            if !current(tx, mark)? {
                return refused(AgentRefused::Access, Vec::new());
            }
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
                _ => return refused(AgentRefused::Access, Vec::new()),
            };
            let Some(words) = words else {
                return refused(AgentRefused::QueryTooLong, accounts);
            };
            if let Some(stop) = limits::count(tx, id, AgentTool::Search, 1, now)? {
                return refused(AgentRefused::Stopped(stop), accounts);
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
            let items: Result<Vec<AgentFound>> = page
                .items
                .into_iter()
                .map(|thread| found(tx, thread))
                .collect();
            Ok(AgentSearched::Found(AgentSearchPage {
                call,
                accounts,
                items: items?,
                next_cursor: page.next_cursor,
            }))
        })
    }

    /// The next conversations that were not looked at yet, by id, after the
    /// one given. Those that show no message are left out: there is nothing
    /// to look at, and no search finds them.
    pub fn not_looked_at(&self, after: Option<ThreadId>, limit: u32) -> Result<Vec<ThreadId>> {
        self.read(|c| {
            collect(
                c,
                "SELECT id FROM threads
                 WHERE lets_someone_in IS NULL AND shown_messages <> '[]' AND id > ?1
                 ORDER BY id LIMIT ?2",
                params![after.unwrap_or(ThreadId::MIN), limit],
                |row| Ok(row.get(0)?),
            )
        })
    }

    /// Notes with which rules conversations are looked at: the number that
    /// whoever looks gives to what it recognises. When that is another
    /// number than the one noted, or none is noted, what is noted of every
    /// conversation and message is emptied with it, so all of them are
    /// looked at again and no agent finds one before that. Says whether it
    /// was.
    ///
    /// The number is not compared by size: an older version of the app has
    /// other rules as well.
    pub fn note_rules(&self, rules: u32) -> Result<bool> {
        let rules = rules.to_string();
        let noted = |c: &Connection| {
            let sql = "SELECT value FROM kv WHERE key = ?1";
            first(c, sql, [RULES], |row| Ok(row.get::<_, String>(0)?))
        };
        // Asked at every start and before every pass, and nearly always the
        // same: then nothing is written.
        if self.read(noted)?.as_ref() == Some(&rules) {
            return Ok(false);
        }
        self.write(|tx| {
            if noted(tx)?.as_ref() == Some(&rules) {
                return Ok(false);
            }
            let threads =
                "UPDATE threads SET lets_someone_in = NULL WHERE lets_someone_in IS NOT NULL";
            run(tx, threads, [])?;
            let messages = "UPDATE messages SET has_replaced = NULL WHERE has_replaced IS NOT NULL";
            run(tx, messages, [])?;
            let sql = "INSERT INTO kv (key, value) VALUES (?1, ?2)
                       ON CONFLICT (key) DO UPDATE SET value = excluded.value";
            run(tx, sql, [RULES, &rules])?;
            Ok(true)
        })
    }

    /// Notes for each conversation whether it lets someone in: whether it
    /// holds a sign-in code or link, a password reset, a password or a key.
    /// Until that is noted an agent's search leaves the conversation out.
    ///
    /// A note counts only while the conversation shows exactly the messages
    /// that were read. Mail can arrive between the reading and the note, so
    /// one about other messages is passed over, and the conversation stays
    /// to be looked at. So is one about a conversation that is gone by now.
    ///
    /// The messages are compared one by one. Their number is the same after
    /// one message left and another came. The newest alone is the same after
    /// an older conversation was joined to this one, or an older message
    /// came back to its folder.
    ///
    /// With the note, each of those messages gets whether an agent's words
    /// may find it: only one in which no detail is replaced. A conversation
    /// that lets someone in is not found at all, so its messages get nothing.
    pub fn note_letting_in(&self, conversations: &[LookedAt]) -> Result<()> {
        self.write(|tx| {
            for looked_at in conversations {
                let sql = "UPDATE threads SET lets_someone_in = ?3
                           WHERE id = ?1 AND shown_messages = ?2";
                let read = shown(looked_at.messages.clone())?;
                let lets_in = looked_at.lets_in;
                if run(tx, sql, params![looked_at.thread, read, lets_in])? == 0 {
                    continue;
                }
                let sql = "UPDATE messages SET has_replaced = CASE WHEN ?3 THEN NULL ELSE
                             EXISTS (SELECT 1 FROM json_each(?2) WHERE value = messages.id) END
                           WHERE id IN (SELECT value FROM json_each(?1))";
                let replaced = shown(looked_at.replaced.clone())?;
                run(tx, sql, params![read, replaced, lets_in])?;
            }
            Ok(())
        })
    }
}
