//! Reading threads: lists, details and counts, and keeping the thread summary
//! in step with its messages.

use std::collections::BTreeMap;

use rusqlite::types::Value;
use rusqlite::{Connection, Params, Row, Transaction, params, params_from_iter};

use super::content::{attachments_of, unsubscribe_of};
use super::moves::{self, Whereabouts};
use super::{
    ARCHIVE, DRAFTS, INBOX, JUNK, OTHER, SENT, Store, TRASH, collect, enum_from, exists, first,
    run, to_u32,
};
use crate::error::{Result, not_found};
use crate::model::{
    AccountId, Address, AppError, Counts, Message, MessageId, Millis, SortReason, ThreadDetail,
    ThreadId, ThreadList, ThreadPage, ThreadQuery, ThreadSummary, View,
};
use crate::search::{self, Search};

const MAX_PAGE: u32 = 200;

/// The most conversations an agent gets at once.
const MAX_AGENT_PAGE: u32 = 50;

const SUMMARY: &str = "t.id, t.account_id, t.subject, t.participants, t.snippet, t.last_date, t.message_count, t.unread, t.favourite, t.has_attachments, t.category_id, t.reason_source, t.reason_text, t.reason_rule_id, t.snoozed_until, t.in_inbox, t.in_trash, t.in_junk";

fn read_summary(connection: &Connection, row: &Row<'_>) -> Result<ThreadSummary> {
    let category_id: Option<String> = row.get(10)?;
    let source: Option<String> = row.get(11)?;
    // "In Clients because …" needs a category to be about.
    let reason = match (&category_id, source) {
        (Some(_), Some(source)) => Some(SortReason {
            source: enum_from(source)?,
            text: row.get::<_, Option<String>>(12)?.unwrap_or_default(),
            rule_id: row.get(13)?,
        }),
        _ => None,
    };
    let id = row.get(0)?;
    let snoozed_until: Option<Millis> = row.get(14)?;
    let at = Whereabouts {
        in_inbox: row.get(15)?,
        in_trash: row.get(16)?,
        in_junk: row.get(17)?,
    };
    Ok(ThreadSummary {
        id,
        account_id: row.get(1)?,
        subject: row.get(2)?,
        participants: serde_json::from_str(&row.get::<_, String>(3)?)?,
        snippet: row.get(4)?,
        last_date: row.get(5)?,
        message_count: to_u32(row.get(6)?),
        unread: row.get(7)?,
        favourite: row.get(8)?,
        has_attachments: row.get(9)?,
        category_id,
        reason,
        snoozed_until,
        can: moves::can(connection, id, at, snoozed_until.is_some())?,
    })
}

/// What an agent's search adds to a list.
pub(super) struct ForAgent<'a> {
    /// The accounts to look in. The agent may read all of them.
    pub accounts: &'a [AccountId],
    /// All mail except Trash and Junk, also without words to look for.
    pub everywhere: bool,
    pub unread: Option<bool>,
    pub after: Option<Millis>,
    pub before: Option<Millis>,
}

/// A page for an agent, newest first, to be read in the transaction that lists
/// the search.
pub(super) fn agent_page(
    connection: &Connection,
    query: &ThreadQuery,
    search: Search,
    agent: &ForAgent<'_>,
    now: Millis,
) -> Result<ThreadPage> {
    let limit = query.limit.clamp(1, MAX_AGENT_PAGE);
    let built = build_query(query, search, Some(agent), now, limit)?;
    page(connection, built, limit)
}

fn page(
    connection: &Connection,
    built: Option<(String, Vec<Value>)>,
    limit: u32,
) -> Result<ThreadPage> {
    let Some((sql, values)) = built else {
        return Ok(ThreadPage {
            items: Vec::new(),
            next_cursor: None,
        });
    };
    let mut items = collect(connection, &sql, params_from_iter(values), |row| {
        read_summary(connection, row)
    })?;
    // One extra row was read to learn whether another page exists.
    let more = items.len() > limit as usize;
    items.truncate(limit as usize);
    let next_cursor = items
        .last()
        .filter(|_| more)
        .map(|last| format!("{}:{}", last.last_date, last.id));
    Ok(ThreadPage { items, next_cursor })
}

/// A conversation with the messages it shows, oldest first. `None` when it
/// is not there or shows none.
pub(super) fn detail(connection: &Connection, id: ThreadId) -> Result<Option<ThreadDetail>> {
    let summary = first(
        connection,
        &format!("SELECT {SUMMARY} FROM threads t WHERE t.id = ?1"),
        [id],
        |row| read_summary(connection, row),
    )?;
    let Some(summary) = summary else {
        return Ok(None);
    };
    let messages = collect(
        connection,
        &format!(
            "{MESSAGE} WHERE m.thread_id = ?1 AND m.missing_since IS NULL AND {VISIBLE} ORDER BY m.date, m.id"
        ),
        [id],
        |row| read_message(connection, row),
    )?;
    Ok((!messages.is_empty()).then_some(ThreadDetail { summary, messages }))
}

impl Store {
    /// A page of threads, newest first. A search from the inbox covers all mail
    /// except Trash and Junk; from any other view it stays inside that view.
    pub fn threads(&self, query: &ThreadQuery, now: Millis) -> Result<ThreadPage> {
        let limit = query.limit.clamp(1, MAX_PAGE);
        let search = search::parse(query.search.as_deref().unwrap_or_default());
        let built = build_query(query, search, None, now, limit)?;
        self.read(|c| page(c, built, limit))
    }

    /// Which of these threads are in this list now, in no particular order.
    pub fn listed(
        &self,
        list: &ThreadList,
        threads: &[ThreadId],
        now: Millis,
    ) -> Result<Vec<ThreadId>> {
        let search = search::parse(list.search.as_deref().unwrap_or_default());
        let Some((sql, values)) = build_listed(list, search, threads, now)? else {
            return Ok(Vec::new());
        };
        self.read(|c| collect(c, &sql, params_from_iter(values), |row| Ok(row.get(0)?)))
    }

    pub fn thread(&self, id: ThreadId) -> Result<ThreadDetail> {
        self.read(|c| detail(c, id)?.ok_or_else(|| not_found("conversation")))
    }

    pub fn counts(&self, account_id: Option<&str>, now: Millis) -> Result<Counts> {
        self.read(|c| {
            let mut inbox_unread = 0;
            let mut categories = BTreeMap::new();
            let unread = collect(
                c,
                "SELECT category_id, COUNT(*) FROM threads
                 WHERE in_inbox = 1 AND unread = 1 AND (?1 IS NULL OR account_id = ?1)
                   AND (snoozed_until IS NULL OR snoozed_until <= ?2)
                 GROUP BY category_id",
                params![account_id, now],
                |row| Ok((row.get::<_, Option<String>>(0)?, to_u32(row.get(1)?))),
            )?;
            for (category, threads) in unread {
                inbox_unread += threads;
                if let Some(category) = category {
                    categories.insert(category, threads);
                }
            }
            Ok(Counts {
                inbox_unread,
                favourites: count(
                    c,
                    "SELECT COUNT(*) FROM threads WHERE favourite = 1 AND +live = 1
                     AND (?1 IS NULL OR account_id = ?1)",
                    params![account_id],
                )?,
                snoozed: count(
                    c,
                    "SELECT COUNT(*) FROM threads WHERE in_inbox = 1 AND snoozed_until IS NOT NULL
                     AND snoozed_until > ?2 AND (?1 IS NULL OR account_id = ?1)",
                    params![account_id, now],
                )?,
                drafts: count(
                    c,
                    "SELECT COUNT(*) FROM drafts WHERE ?1 IS NULL OR account_id = ?1",
                    params![account_id],
                )?,
                categories,
            })
        })
    }
}

fn count(connection: &Connection, sql: &str, params: impl Params) -> Result<u32> {
    Ok(first(connection, sql, params, |row| Ok(to_u32(row.get(0)?)))?.unwrap_or(0))
}

/// What a thread has to meet to be in a list, with the values it names.
#[derive(Default)]
struct Filters {
    all: Vec<String>,
    values: Vec<Value>,
}

impl Filters {
    /// Adds a value and returns the name that stands for it in the SQL.
    fn place(&mut self, value: Value) -> String {
        self.values.push(value);
        format!("?{}", self.values.len())
    }

    fn sql(&self) -> String {
        self.all.join(" AND ")
    }
}

/// The SQL and values for a page, or `None` when nothing can match.
fn build_query(
    query: &ThreadQuery,
    search: Search,
    agent: Option<&ForAgent<'_>>,
    now: Millis,
    limit: u32,
) -> Result<Option<(String, Vec<Value>)>> {
    let Some(mut filters) = filters(&query.list(), search, agent, now) else {
        return Ok(None);
    };
    if let Some(cursor) = &query.cursor {
        let (date, id) = parse_cursor(cursor)?;
        let date = filters.place(Value::Integer(date));
        let id = filters.place(Value::Integer(id));
        filters
            .all
            .push(format!("(t.last_date, t.id) < ({date}, {id})"));
    }
    let extra = filters.place(Value::Integer(i64::from(limit) + 1));
    let sql = format!(
        "SELECT {SUMMARY} FROM threads t WHERE {} ORDER BY t.last_date DESC, t.id DESC LIMIT {extra}",
        filters.sql()
    );
    Ok(Some((sql, filters.values)))
}

/// The SQL and values that pick those of `threads` that are in a list, or
/// `None` when nothing can match.
fn build_listed(
    list: &ThreadList,
    search: Search,
    threads: &[ThreadId],
    now: Millis,
) -> Result<Option<(String, Vec<Value>)>> {
    let Some(mut filters) = filters(list, search, None, now) else {
        return Ok(None);
    };
    let asked = filters.place(Value::Text(serde_json::to_string(threads)?));
    // Looks up the threads asked about, and does not walk the list for them.
    let sql = format!(
        "SELECT t.id FROM threads t NOT INDEXED
         WHERE t.id IN (SELECT value FROM json_each({asked})) AND {}",
        filters.sql()
    );
    Ok(Some((sql, filters.values)))
}

/// What makes up a list, or `None` when nothing can be in it. Pages and
/// `listed` both use it, so that they cannot differ.
fn filters(
    list: &ThreadList,
    search: Search,
    agent: Option<&ForAgent<'_>>,
    now: Millis,
) -> Option<Filters> {
    if search.matches_nothing || agent.is_some_and(|agent| agent.accounts.is_empty()) {
        return None;
    }
    let mut built = Filters::default();
    let mut place = |value: Value| built.place(value);
    let mut filters: Vec<String> = Vec::new();
    // The window's search from the inbox looks at all mail. An agent says
    // which it means.
    let everywhere = match agent {
        Some(agent) => agent.everywhere,
        None => search.is_filtering(),
    };
    match list.view {
        View::Inbox if everywhere => filters.push("t.live = 1".into()),
        View::Inbox => {
            let now = place(Value::Integer(now));
            filters.push(format!(
                "t.in_inbox = 1 AND (t.snoozed_until IS NULL OR t.snoozed_until <= {now})"
            ));
        }
        View::Snoozed => {
            let now = place(Value::Integer(now));
            filters.push(format!(
                "t.in_inbox = 1 AND t.snoozed_until IS NOT NULL AND t.snoozed_until > {now}"
            ));
        }
        // The plus keeps SQLite from walking the far larger index of live mail.
        View::Favourites => filters.push("t.favourite = 1 AND +t.live = 1".into()),
        View::Sent => filters.push("t.in_sent = 1".into()),
        View::Archive => filters.push("t.in_archive = 1".into()),
        View::Trash => filters.push("t.in_trash = 1".into()),
        View::Junk => filters.push("t.in_junk = 1".into()),
    }
    if let Some(account) = &list.account_id {
        // Only the plain inbox has an index that starts with the account. The
        // plus keeps the others on the index of their view.
        let plain_inbox = matches!(list.view, View::Inbox) && !everywhere;
        filters.push(format!(
            "{}t.account_id = {}",
            if plain_inbox { "" } else { "+" },
            place(Value::Text(account.clone()))
        ));
    }
    if let Some(agent) = agent {
        // All of this is in the query, so that a page is short only at the end
        // of what the agent may see. The plus keeps the page on the index of
        // its place, which is in order of date.
        let accounts: Vec<String> = agent
            .accounts
            .iter()
            .map(|account| place(Value::Text(account.clone())))
            .collect();
        filters.push(format!("+t.account_id IN ({})", accounts.join(", ")));
        filters.push("t.in_junk = 0 AND t.lets_someone_in = 0".into());
        if let Some(unread) = agent.unread {
            filters.push(format!("t.unread = {}", i64::from(unread)));
        }
        if let Some(after) = agent.after {
            filters.push(format!("t.last_date >= {}", place(Value::Integer(after))));
        }
        if let Some(before) = agent.before {
            filters.push(format!("t.last_date < {}", place(Value::Integer(before))));
        }
    }
    if let Some(category) = &list.category_id {
        filters.push(format!(
            "t.category_id = {}",
            place(Value::Text(category.clone()))
        ));
    }
    if list.unread_only || search.unread {
        filters.push("t.unread = 1".into());
    }
    if search.favourite {
        filters.push("t.favourite = 1".into());
    }
    if search.has_attachment {
        filters.push("t.has_attachments = 1".into());
    }
    if let Some(fts) = search.fts {
        let fts = place(Value::Text(fts));
        // The plus makes SQLite walk the view by date and stop at a full page.
        // Without it, every match is read and sorted first, which for a common
        // word is most of the mailbox.
        // An agent finds a conversation only by words of the messages it
        // shows, which are those that were looked at. The window also finds
        // it by a draft's copy that the server keeps.
        //
        // And only by words of a message that it gets as it is stored. The
        // index holds the mail as it came, so in a message with a replaced
        // detail, found or not found would tell that detail word by word.
        // Such a message, and one of which this is not noted, is found by
        // the other filters only. That covers every column of the index:
        // `from:`, `to:` and `subject:` are part of the same match.
        let shown = match agent {
            Some(_) => format!(" AND {VISIBLE} AND m.has_replaced = 0"),
            None => String::new(),
        };
        filters.push(format!(
            "+t.id IN (SELECT m.thread_id FROM message_fts f JOIN messages m ON m.id = f.rowid
             WHERE message_fts MATCH {fts} AND m.missing_since IS NULL{shown})"
        ));
    }
    built.all = filters;
    Some(built)
}

fn parse_cursor(cursor: &str) -> Result<(i64, i64)> {
    cursor
        .split_once(':')
        .and_then(|(date, id)| Some((date.parse().ok()?, id.parse().ok()?)))
        .ok_or_else(|| {
            AppError::new(
                "invalid_cursor",
                "The next page of mail could not be found. Refresh the list and try again.",
            )
        })
}

pub(super) const MESSAGE: &str = "SELECT m.id, m.thread_id, m.from_name, m.from_email, m.recipients_to, m.recipients_cc, m.date, m.subject, b.text, m.has_html, m.seen, m.list_unsubscribe, m.list_unsubscribe_post, m.reply_to FROM messages m JOIN bodies b ON b.message_id = m.id";

/// Leaves out copies of unfinished drafts that a server keeps in its own folder.
pub(super) const VISIBLE: &str = "EXISTS (SELECT 1 FROM placements p JOIN folders f ON f.id = p.folder_id WHERE p.message_id = m.id AND f.role <> 8)";

pub(super) fn read_message(connection: &Connection, row: &Row<'_>) -> Result<Message> {
    let id = row.get(0)?;
    let header: Option<String> = row.get(11)?;
    Ok(Message {
        id,
        thread_id: row.get(1)?,
        from: Address {
            name: row.get(2)?,
            email: row.get(3)?,
        },
        reply_to: serde_json::from_str(&row.get::<_, String>(13)?)?,
        to: serde_json::from_str(&row.get::<_, String>(4)?)?,
        cc: serde_json::from_str(&row.get::<_, String>(5)?)?,
        date: row.get(6)?,
        subject: row.get(7)?,
        text: row.get(8)?,
        has_html: row.get(9)?,
        unread: !row.get::<_, bool>(10)?,
        attachments: attachments_of(connection, id)?,
        can_unsubscribe: unsubscribe_of(header.as_deref(), row.get(12)?).is_some(),
    })
}

/// The last of the messages a conversation shows: the one a reply answers
/// when no other is chosen.
pub(super) fn last_message(connection: &Connection, id: ThreadId) -> Result<Option<Message>> {
    let sql = format!(
        "{MESSAGE} WHERE m.thread_id = ?1 AND m.missing_since IS NULL AND {VISIBLE}
         ORDER BY m.date DESC, m.id DESC LIMIT 1"
    );
    first(connection, &sql, [id], |row| read_message(connection, row))
}

/// The messages a conversation shows, as the list that is stored with it.
pub(super) fn shown(mut messages: Vec<MessageId>) -> Result<String> {
    messages.sort_unstable();
    messages.dedup();
    Ok(serde_json::to_string(&messages)?)
}

/// Empties what is noted of the messages of a conversation that is about to
/// show other messages than `shows`: whether an agent gets them with a detail
/// replaced. It is noted again when the conversation is looked at again.
/// Before the conversation's own row changes, since it is compared with that.
fn forget_replaced(tx: &Transaction<'_>, id: ThreadId, shows: &str) -> Result<()> {
    run(
        tx,
        "UPDATE messages SET has_replaced = NULL
         WHERE thread_id = ?1 AND has_replaced IS NOT NULL
           AND (SELECT shown_messages FROM threads WHERE id = ?1) IS NOT ?2",
        params![id, shows],
    )?;
    Ok(())
}

struct Part {
    id: MessageId,
    from: Address,
    from_key: String,
    from_self: bool,
    to: Vec<Address>,
    subject: String,
    date: Millis,
    snippet: String,
    seen: bool,
    flagged: bool,
    has_attachments: bool,
    roles: i64,
}

/// Recomputes everything a thread row derives from its messages, and removes
/// the row when no message is left.
pub(super) fn refresh_thread(tx: &Transaction<'_>, id: ThreadId) -> Result<()> {
    let mut parts = collect(
        tx,
        "SELECT m.from_name, m.from_email, m.from_key, m.from_self, m.recipients_to, m.subject,
                m.date, m.snippet, m.seen, m.flagged, m.has_attachments,
                (SELECT SUM(DISTINCT f.role) FROM placements p JOIN folders f ON f.id = p.folder_id
                 WHERE p.message_id = m.id), m.id
         FROM messages m WHERE m.thread_id = ?1 AND m.missing_since IS NULL ORDER BY m.date, m.id",
        [id],
        |row| {
            Ok(Part {
                id: row.get(12)?,
                from: Address {
                    name: row.get(0)?,
                    email: row.get(1)?,
                },
                from_key: row.get(2)?,
                from_self: row.get(3)?,
                to: serde_json::from_str(&row.get::<_, String>(4)?)?,
                subject: row.get(5)?,
                date: row.get(6)?,
                snippet: row.get(7)?,
                seen: row.get(8)?,
                flagged: row.get(9)?,
                has_attachments: row.get(10)?,
                roles: row.get::<_, Option<i64>>(11)?.unwrap_or(0),
            })
        },
    )?;
    parts.retain(|part| part.roles & !DRAFTS != 0);

    let (Some(oldest), Some(newest)) = (parts.first(), parts.last()) else {
        if exists(tx, "SELECT 1 FROM messages WHERE thread_id = ?1", [id])? {
            forget_replaced(tx, id, "[]")?;
            run(
                tx,
                "UPDATE threads SET message_count = 0, unread = 0, favourite = 0, has_attachments = 0,
                   in_inbox = 0, in_archive = 0, in_sent = 0, in_trash = 0, in_junk = 0, live = 0,
                   lets_someone_in = NULL, shown_messages = '[]'
                 WHERE id = ?1",
                [id],
            )?;
        } else {
            run(tx, "DELETE FROM threads WHERE id = ?1", [id])?;
        }
        return Ok(());
    };

    let any = |role: i64| parts.iter().any(|part| part.roles & role != 0);
    let in_inbox = any(INBOX);
    let in_archive = !in_inbox
        && parts.iter().any(|part| {
            part.roles & (ARCHIVE | OTHER) != 0 && part.roles & SENT == 0 && !part.from_self
        });
    let unread = parts
        .iter()
        .any(|part| !part.seen && (part.roles & INBOX != 0 || !part.from_self));
    // Whether the conversation lets someone in was noted of the messages it
    // showed. Every way to show others ends here: new mail, conversations that
    // become one, a message that comes back, a draft's copy that was sent. So
    // the note is emptied here, with the change, and not where each begins.
    // What is noted of its messages goes with it.
    let shows = shown(parts.iter().map(|part| part.id).collect())?;
    forget_replaced(tx, id, &shows)?;
    run(
        tx,
        "UPDATE threads SET subject = ?2, participants = ?3, snippet = ?4, last_date = ?5,
           message_count = ?6, unread = ?7, favourite = ?8, has_attachments = ?9, in_inbox = ?10,
           in_archive = ?11, in_sent = ?12, in_trash = ?13, in_junk = ?14, live = ?15,
           lets_someone_in = CASE WHEN shown_messages = ?16 THEN lets_someone_in END,
           shown_messages = ?16
         WHERE id = ?1",
        params![
            id,
            oldest.subject,
            serde_json::to_string(&participants(&parts))?,
            newest.snippet,
            newest.date,
            parts.len() as i64,
            unread,
            parts.iter().any(|part| part.flagged),
            parts.iter().any(|part| part.has_attachments),
            in_inbox,
            in_archive,
            any(SENT),
            any(TRASH),
            any(JUNK),
            any(INBOX | ARCHIVE | SENT | OTHER),
            shows,
        ],
    )?;
    Ok(())
}

/// Everyone who wrote, in order of first appearance. When only the user has
/// written, the people they wrote to.
fn participants(parts: &[Part]) -> Vec<&Address> {
    let mut seen = std::collections::HashSet::new();
    if parts.iter().all(|part| part.from_self) {
        return parts
            .iter()
            .flat_map(|part| &part.to)
            .filter(|to| seen.insert(to.email.to_lowercase()))
            .collect();
    }
    parts
        .iter()
        .filter(|part| seen.insert(part.from_key.clone()))
        .map(|part| &part.from)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(view: View) -> ThreadQuery {
        ThreadQuery {
            view,
            account_id: None,
            category_id: None,
            search: None,
            unread_only: false,
            cursor: Some("1000:5".into()),
            limit: 50,
        }
    }

    fn plan(query: &ThreadQuery) -> String {
        let search = search::parse(query.search.as_deref().unwrap_or_default());
        plan_of(build_query(query, search, None, 10, 50))
    }

    fn plan_of(built: Result<Option<(String, Vec<Value>)>>) -> String {
        let store = Store::open_in_memory().expect("opens");
        let (sql, values) = built.expect("builds").expect("has a query");
        store
            .read(|c| {
                collect(
                    c,
                    &format!("EXPLAIN QUERY PLAN {sql}"),
                    params_from_iter(values),
                    |row| Ok(row.get::<_, String>(3)?),
                )
            })
            .expect("explains")
            .join("\n")
    }

    #[test]
    fn every_view_pages_through_an_index_without_sorting() {
        let views = [
            (View::Inbox, "threads_inbox"),
            (View::Favourites, "threads_favourite"),
            (View::Snoozed, "threads_snoozed"),
            (View::Sent, "threads_sent"),
            (View::Archive, "threads_archive"),
            (View::Trash, "threads_trash"),
            (View::Junk, "threads_junk"),
        ];
        for (view, index) in views {
            let plan = plan(&query(view));
            assert!(plan.contains(index), "{view:?}: {plan}");
            assert!(!plan.contains("TEMP B-TREE"), "{view:?} sorts: {plan}");
            assert!(
                plan.contains("last_date"),
                "{view:?} ignores the cursor: {plan}"
            );
        }
    }

    #[test]
    fn filtered_inboxes_use_an_index_too() {
        let mut by_category = query(View::Inbox);
        by_category.category_id = Some("clients".into());
        let mut by_account = query(View::Inbox);
        by_account.account_id = Some("a".into());
        let mut unread = query(View::Inbox);
        unread.unread_only = true;
        for (query, index) in [
            (by_category, "threads_inbox_category"),
            (by_account, "threads_inbox_account"),
            (unread, "threads_unread_list"),
        ] {
            let plan = plan(&query);
            assert!(
                plan.contains(index) && !plan.contains("TEMP B-TREE"),
                "{plan}"
            );
        }
    }

    #[test]
    fn search_reads_the_word_index_and_never_scans_messages() {
        let mut search = query(View::Inbox);
        search.search = Some("quarterly report".into());
        for account in [None, Some("a".to_owned())] {
            search.account_id = account;
            let plan = plan(&search);
            assert!(plan.contains("VIRTUAL TABLE INDEX"), "{plan}");
            assert!(!plan.contains("SCAN m"), "{plan}");
            // By date from the start, so a common word needs no sort.
            assert!(plan.contains("threads_live"), "{plan}");
            assert!(!plan.contains("ORDER BY"), "{plan}");
        }
    }

    #[test]
    fn listed_looks_up_the_threads_and_never_walks_the_list() {
        for words in [None, Some("quarterly report")] {
            for view in [View::Inbox, View::Archive, View::Trash] {
                let mut query = query(view);
                query.search = words.map(str::to_owned);
                let search = search::parse(words.unwrap_or_default());
                let plan = plan_of(build_listed(&query.list(), search, &[1, 2], 10));
                assert!(
                    plan.contains("SEARCH t USING INTEGER PRIMARY KEY"),
                    "{plan}"
                );
                assert!(
                    !plan.contains("SCAN t") && !plan.contains("SCAN m"),
                    "{plan}"
                );
            }
        }
    }

    #[test]
    fn an_agents_search_walks_the_index_of_its_place_without_sorting() {
        let accounts = ["a".to_owned(), "b".to_owned()];
        let places = [
            (View::Inbox, true, "threads_live"),
            (View::Inbox, false, "threads_inbox"),
            (View::Snoozed, false, "threads_snoozed"),
            (View::Sent, false, "threads_sent"),
            (View::Archive, false, "threads_archive"),
            (View::Trash, false, "threads_trash"),
        ];
        for (view, everywhere, index) in places {
            for words in ["", "quarterly report", "from:anna has:attachment"] {
                for narrowed in [false, true] {
                    let agent = ForAgent {
                        accounts: &accounts[..if narrowed { 1 } else { 2 }],
                        everywhere,
                        unread: narrowed.then_some(false),
                        after: narrowed.then_some(5),
                        before: narrowed.then_some(2_000),
                    };
                    let mut query = query(view);
                    query.category_id = narrowed.then(|| "clients".to_owned());
                    let search = search::parse_whole(words).expect("is taken");
                    let plan = plan_of(build_query(&query, search, Some(&agent), 10, 50));
                    let what = format!("{view:?}, {words:?}, {narrowed}: {plan}");
                    // A category in the inbox has an index of its own, which
                    // is in order of date as well.
                    let by_category = narrowed && plan.contains("threads_inbox_category");
                    assert!(plan.contains(index) || by_category, "{what}");
                    assert!(!plan.contains("TEMP B-TREE"), "sorts: {what}");
                    assert!(!plan.contains("SCAN m"), "{what}");
                    assert!(plan.contains("last_date"), "ignores the cursor: {what}");
                }
            }
        }
    }

    #[test]
    fn an_agent_without_an_account_to_look_in_finds_nothing() {
        let agent = ForAgent {
            accounts: &[],
            everywhere: true,
            unread: None,
            after: None,
            before: None,
        };
        let built = build_query(&query(View::Inbox), Search::default(), Some(&agent), 10, 50);
        assert!(built.expect("builds").is_none());
    }

    #[test]
    fn a_broken_cursor_is_refused() {
        for cursor in ["", "abc", "1:", "1:x", "99999999999999999999:1"] {
            assert_eq!(
                parse_cursor(cursor).expect_err("refuses").code,
                "invalid_cursor"
            );
        }
    }
}
