//! An agent's drafts: writing one, and changing it until the user has had it
//! in the composer. Each is one write transaction: the agent's level in the
//! draft's account, the conversation a reply answers, the limit, the draft
//! through the code the window uses, and the entry in the list. So no draft is
//! written that is not listed, and a call that is refused writes nothing.
//!
//! What an agent cannot say here cannot be in its draft: there is no Bcc and
//! no file. A reply goes to whom the composer would choose, under the subject
//! it would choose. Only the user sends.

use rusqlite::{Connection, Transaction, params};

use super::change::{OUT_OF_REACH, current, refusal};
use super::{level, limits, log, name_of};
use crate::error::Result;
use crate::model::{
    AccountId, AgentDraftChange, AgentDrafted, AgentId, AgentLevel, AgentNewDraft, AgentRefused,
    AgentTool, Draft, DraftKind, MessageId, Millis, NewAgentLogEntry, ThreadId,
};
use crate::reply::{Reply, ReplyKind, reply, signed};
use crate::store::accounts::load;
use crate::store::threads::last_message;
use crate::store::writing::insert_draft;
use crate::store::{Store, first, run};

/// The accounts to list a refusal under: the draft's, when the agent may use
/// it.
fn usable(account: &str, level: AgentLevel) -> Vec<AccountId> {
    if level >= AgentLevel::Read {
        vec![account.to_owned()]
    } else {
        Vec::new()
    }
}

/// The account of a conversation, and whether it is out of an agent's reach.
fn home(connection: &Connection, thread: ThreadId) -> Result<Option<(AccountId, bool)>> {
    let sql = format!("SELECT account_id, {OUT_OF_REACH} FROM threads WHERE id = ?1");
    first(connection, &sql, [thread], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })
}

fn entry(account: &str, thread: Option<ThreadId>) -> NewAgentLogEntry {
    NewAgentLogEntry {
        account_id: account.to_owned(),
        threads: thread.into_iter().collect(),
        ..NewAgentLogEntry::default()
    }
}

fn write_draft(
    tx: &Transaction<'_>,
    agent: AgentId,
    new: &AgentNewDraft,
    now: Millis,
) -> Result<AgentDrafted> {
    let name = name_of(tx, agent)?;
    let may = level(tx, agent, &new.account_id)?;
    let refused = |why| {
        let accounts = usable(&new.account_id, may);
        Ok(AgentDrafted::Refused(refusal(why, accounts)))
    };
    if may < AgentLevel::Draft {
        return refused(AgentRefused::Access);
    }
    let kind = match (new.kind, new.thread) {
        (DraftKind::Forward, _) => return refused(AgentRefused::Forward),
        (DraftKind::New, Some(_)) => return refused(AgentRefused::NewWithSource),
        (DraftKind::New, None) => None,
        (DraftKind::Reply | DraftKind::ReplyAll, None) => return refused(AgentRefused::NoSource),
        (DraftKind::Reply, Some(thread)) => Some((ReplyKind::Reply, thread)),
        (DraftKind::ReplyAll, Some(thread)) => Some((ReplyKind::ReplyAll, thread)),
    };
    if kind.is_some() && (new.to.is_some() || new.cc.is_some() || new.subject.is_some()) {
        return refused(AgentRefused::ReplyFields);
    }

    // The conversation a reply answers, before anything is written.
    let source = match kind {
        None => None,
        Some((kind, thread)) => {
            if !current(tx, &new.mark)? {
                return refused(AgentRefused::Conversation);
            }
            let Some((account, out_of_reach)) = home(tx, thread)? else {
                return refused(AgentRefused::Conversation);
            };
            if out_of_reach {
                return refused(AgentRefused::Conversation);
            }
            if account != new.account_id {
                // Only what the agent may read is said to be elsewhere.
                let there = level(tx, agent, &account)?;
                return refused(if there >= AgentLevel::Read {
                    AgentRefused::OtherAccount
                } else {
                    AgentRefused::Conversation
                });
            }
            let Some(message) = last_message(tx, thread)? else {
                return refused(AgentRefused::Conversation);
            };
            Some((kind, thread, message))
        }
    };
    if let Some(stop) = limits::count(tx, agent, AgentTool::WriteDraft, 1, now)? {
        return refused(AgentRefused::Stopped(stop));
    }

    let account = load(tx, &new.account_id)?;
    let fields = match &source {
        Some((kind, _, message)) => reply(&account, message, *kind, &new.body),
        None => Reply {
            to: new.to.clone().unwrap_or_default(),
            cc: new.cc.clone().unwrap_or_default(),
            subject: new.subject.clone().unwrap_or_default(),
            body: signed(&new.body, &account.signature),
        },
    };
    let draft = Draft {
        id: 0,
        account_id: new.account_id.clone(),
        to: fields.to,
        cc: fields.cc,
        bcc: Vec::new(),
        subject: fields.subject,
        body: fields.body,
        source_message_id: source.as_ref().map(|(_, _, message)| message.id),
        kind: new.kind,
        attachments: Vec::new(),
        updated_at: now,
        written_by: Some(name),
    };
    let draft = insert_draft(tx, draft, Some(agent))?;
    let thread = source.map(|(_, thread, _)| thread);
    let listed = [entry(&new.account_id, thread)];
    let call = log::write(tx, agent, AgentTool::WriteDraft, now, &listed)?;
    Ok(AgentDrafted::Saved {
        call,
        draft: draft.id,
        version: 1,
    })
}

/// A draft as it is stored, with what decides whether an agent may change it.
struct Stored {
    draft: Draft,
    source: Option<MessageId>,
    version: i64,
    opened: bool,
    agent: Option<AgentId>,
}

fn stored(connection: &Connection, id: i64) -> Result<Option<Stored>> {
    let sql = "SELECT content, source_message_id, version, opened_at IS NOT NULL, agent_id,
                 agent_name
               FROM drafts WHERE id = ?1";
    first(connection, sql, [id], |row| {
        let draft: Draft = serde_json::from_str(&row.get::<_, String>(0)?)?;
        Ok(Stored {
            draft: Draft {
                id,
                written_by: row.get(5)?,
                ..draft
            },
            source: row.get(1)?,
            version: row.get(2)?,
            opened: row.get(3)?,
            agent: row.get(4)?,
        })
    })
}

fn change_draft(
    tx: &Transaction<'_>,
    agent: AgentId,
    change: &AgentDraftChange,
    now: Millis,
) -> Result<AgentDrafted> {
    name_of(tx, agent)?;
    let unknown = || {
        Ok(AgentDrafted::Refused(refusal(
            AgentRefused::Draft,
            Vec::new(),
        )))
    };
    if !current(tx, &change.mark)? {
        return unknown();
    }
    let Some(stored) = stored(tx, change.draft)?.filter(|stored| stored.agent == Some(agent))
    else {
        return unknown();
    };
    let mut draft = stored.draft;
    let may = level(tx, agent, &draft.account_id)?;
    let refused = |why| {
        let accounts = usable(&draft.account_id, may);
        Ok(AgentDrafted::Refused(refusal(why, accounts)))
    };
    if may < AgentLevel::Draft {
        return refused(AgentRefused::Access);
    }
    if stored.opened {
        return refused(AgentRefused::Opened);
    }
    if stored.version != change.version {
        return refused(AgentRefused::DraftChanged);
    }
    let fields = change.to.is_some() || change.cc.is_some() || change.subject.is_some();
    if draft.kind != DraftKind::New && fields {
        return refused(AgentRefused::ReplyFields);
    }
    // The conversation it answers has to be within reach still. One whose
    // answered message is gone has none to look at.
    let thread = match stored.source {
        None => None,
        Some(message) => {
            let sql = "SELECT thread_id FROM messages WHERE id = ?1";
            let thread: ThreadId = tx.query_row(sql, [message], |row| row.get(0))?;
            match home(tx, thread)? {
                Some((account, false)) if account == draft.account_id => Some(thread),
                _ => return refused(AgentRefused::Conversation),
            }
        }
    };
    if let Some(stop) = limits::count(tx, agent, AgentTool::ChangeDraft, 1, now)? {
        return refused(AgentRefused::Stopped(stop));
    }

    if let Some(to) = &change.to {
        draft.to.clone_from(to);
    }
    if let Some(cc) = &change.cc {
        draft.cc.clone_from(cc);
    }
    if let Some(subject) = &change.subject {
        draft.subject.clone_from(subject);
    }
    if let Some(body) = &change.body {
        draft.body = signed(body, &load(tx, &draft.account_id)?.signature);
    }
    draft.updated_at = now;
    let version = stored.version + 1;
    run(
        tx,
        "UPDATE drafts SET updated_at = ?2, content = ?3, version = ?4 WHERE id = ?1",
        params![draft.id, now, serde_json::to_string(&draft)?, version],
    )?;
    let listed = [entry(&draft.account_id, thread)];
    let call = log::write(tx, agent, AgentTool::ChangeDraft, now, &listed)?;
    Ok(AgentDrafted::Saved {
        call,
        draft: draft.id,
        version,
    })
}

impl Store {
    /// Writes a draft for an agent and lists it. It is an ordinary local
    /// draft that names the agent, with the account's signature under its
    /// text. A reply answers the last message of its conversation, goes to
    /// whom the composer would choose and has the subject it would choose.
    ///
    /// Refused whole unless the agent may draft in the account, the
    /// conversation of a reply is in that account and within the agent's
    /// reach, and the limit allows it. A forward, recipients or a subject for
    /// a reply, a reply to nothing and a new message in a conversation are
    /// refused as well.
    pub fn agent_write_draft(
        &self,
        id: AgentId,
        draft: &AgentNewDraft,
        now: Millis,
    ) -> Result<AgentDrafted> {
        self.write(|tx| write_draft(tx, id, draft, now))
    }

    /// Changes a draft the agent wrote, and lists that. Only until the user
    /// has had the draft in the composer, and only the version the agent was
    /// last given: the check and the change are one transaction. It needs the
    /// level that writing needs, now, and the conversation it answers within
    /// the agent's reach. Who a reply goes to and its subject stay as they
    /// are.
    pub fn agent_change_draft(
        &self,
        id: AgentId,
        change: &AgentDraftChange,
        now: Millis,
    ) -> Result<AgentDrafted> {
        self.write(|tx| change_draft(tx, id, change, now))
    }
}
