//! Drafts, the outbox, and what is needed to answer a message.

use rusqlite::{Connection, Row, Transaction, params};

use super::accounts;
use super::content::attachments_with_data;
use super::threads::{MESSAGE, read_message};
use super::wipe::clear_unused;
use super::{Store, collect, enum_from, exists, first, run};
use crate::error::{Result, not_found};
use crate::model::{
    Address, AgentId, AppError, Attachment, Draft, Message, MessageId, Millis, OutboxItem,
    OutboxStatus,
};
use crate::reply::{Reply, ReplyKind, reply};
use crate::text::email_key;

/// Everything needed to answer or forward a message.
#[derive(Debug, Clone)]
pub struct ReplyContext {
    pub message_id: Option<String>,
    /// The chain the message itself belongs to, oldest first. It does not
    /// include `message_id`; a reply's References are this list plus that.
    pub references: Vec<String>,
    pub message: Message,
    pub attachments: Vec<(Attachment, Vec<u8>)>,
}

/// The tables that hold mail being written.
const WRITING: Option<&[&str]> = Some(&["drafts", "outbox"]);

const DRAFT: &str = "SELECT id, content, source_message_id, updated_at, agent_name FROM drafts";
const OUTBOX: &str = "SELECT id, draft, send_at, status, error FROM outbox";

fn read_draft(row: &Row<'_>) -> Result<Draft> {
    let draft: Draft = serde_json::from_str(&row.get::<_, String>(1)?)?;
    Ok(Draft {
        id: row.get(0)?,
        source_message_id: row.get(2)?,
        updated_at: row.get(3)?,
        written_by: row.get(4)?,
        ..draft
    })
}

fn read_outbox(row: &Row<'_>) -> Result<OutboxItem> {
    Ok(OutboxItem {
        id: row.get(0)?,
        draft: serde_json::from_str(&row.get::<_, String>(1)?)?,
        send_at: row.get(2)?,
        status: enum_from(row.get(3)?)?,
        error: row.get(4)?,
    })
}

fn outbox_item(connection: &Connection, id: i64) -> Result<OutboxItem> {
    first(
        connection,
        &format!("{OUTBOX} WHERE id = ?1"),
        [id],
        read_outbox,
    )?
    .ok_or_else(|| not_found("outgoing message"))
}

fn require_account(connection: &Connection, id: &str) -> Result<()> {
    if exists(connection, "SELECT 1 FROM accounts WHERE id = ?1", [id])? {
        Ok(())
    } else {
        Err(not_found("account"))
    }
}

/// The answered message may have been deleted while the draft was open.
fn usable_source(connection: &Connection, source: Option<MessageId>) -> Result<Option<MessageId>> {
    match source {
        Some(id) if exists(connection, "SELECT 1 FROM messages WHERE id = ?1", [id])? => {
            Ok(Some(id))
        }
        _ => Ok(None),
    }
}

/// Inserts a draft, under its own id when it has one. With the name of an
/// agent in it, the draft is shown as written by that agent. `agent` is the
/// one that may still change it. Without one it is the user's from the start.
pub(super) fn insert_draft(
    tx: &Transaction<'_>,
    mut draft: Draft,
    agent: Option<AgentId>,
) -> Result<Draft> {
    draft.source_message_id = usable_source(tx, draft.source_message_id)?;
    run(
        tx,
        "INSERT INTO drafts (id, account_id, source_message_id, updated_at, content, agent_name,
           agent_id, opened_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            (draft.id != 0).then_some(draft.id),
            draft.account_id,
            draft.source_message_id,
            draft.updated_at,
            serde_json::to_string(&draft)?,
            draft.written_by,
            agent,
            agent.is_none().then_some(draft.updated_at),
        ],
    )?;
    draft.id = tx.last_insert_rowid();
    Ok(draft)
}

/// The name of the agent that wrote a draft, as it is stored. Nothing for a
/// draft that is gone.
fn writer(connection: &Connection, id: i64) -> Result<Option<String>> {
    let sql = "SELECT agent_name FROM drafts WHERE id = ?1";
    Ok(first(connection, sql, [id], |row| Ok(row.get(0)?))?.flatten())
}

fn check_recipients(draft: &Draft) -> Result<()> {
    let everyone = || draft.to.iter().chain(&draft.cc).chain(&draft.bcc);
    if everyone().next().is_none() {
        return Err(AppError::new(
            "no_recipients",
            "Add at least one recipient before sending.",
        ));
    }
    let complete = |address: &Address| {
        address
            .email
            .trim()
            .split_once('@')
            .is_some_and(|(local, domain)| {
                !local.is_empty() && !domain.is_empty() && !address.email.contains(char::is_control)
            })
    };
    if everyone().all(complete) {
        Ok(())
    } else {
        Err(AppError::new(
            "invalid_recipient",
            "One of the addresses is not complete. Correct it and send again.",
        ))
    }
}

/// Saves a draft for the user, in the transaction of the caller. Who wrote it
/// stays as stored. A draft that is saved from the window was in the composer,
/// so from now on no agent changes it.
pub(super) fn save_draft(tx: &Transaction<'_>, draft: Draft, now: Millis) -> Result<Draft> {
    require_account(tx, &draft.account_id)?;
    let mut draft = Draft {
        updated_at: now,
        written_by: writer(tx, draft.id)?,
        ..draft
    };
    if draft.id == 0 {
        return insert_draft(tx, draft, None);
    }
    draft.source_message_id = usable_source(tx, draft.source_message_id)?;
    let saved = run(
        tx,
        "UPDATE drafts SET account_id = ?2, source_message_id = ?3, updated_at = ?4, content = ?5,
           version = version + 1, opened_at = coalesce(opened_at, ?4)
         WHERE id = ?1",
        params![
            draft.id,
            draft.account_id,
            draft.source_message_id,
            now,
            serde_json::to_string(&draft)?,
        ],
    )?;
    if saved == 0 {
        return Err(AppError::new(
            "not_found",
            "That draft has already been sent or deleted, so it was not saved again.",
        ));
    }
    Ok(draft)
}

impl Store {
    pub fn drafts(&self) -> Result<Vec<Draft>> {
        self.read(|c| {
            collect(
                c,
                &format!("{DRAFT} ORDER BY updated_at DESC, id DESC"),
                [],
                read_draft,
            )
        })
    }

    /// Saves a draft. One with id 0 is new. Saving a draft that was sent or
    /// deleted fails, so a late automatic save cannot bring it back.
    pub fn save_draft(&self, draft: Draft, now: Millis) -> Result<Draft> {
        self.write(|tx| save_draft(tx, draft, now))
    }

    /// Notes that the user has the draft in the composer. From then on it is
    /// the user's: the agent that wrote it can no longer change it. Its name
    /// stays on the draft.
    pub fn draft_opened(&self, id: i64, now: Millis) -> Result<()> {
        self.write(|tx| {
            let sql = "UPDATE drafts SET opened_at = coalesce(opened_at, ?2) WHERE id = ?1";
            run(tx, sql, params![id, now]).map(drop)
        })
    }

    /// The draft for the composer, as it is stored, and from then on the
    /// user's, as after `draft_opened`. Both in one step, so that the agent
    /// that wrote it changes it before this or not at all: what the composer
    /// shows is what stays.
    pub fn open_draft(&self, id: i64, now: Millis) -> Result<Draft> {
        self.write(|tx| {
            let sql = "UPDATE drafts SET opened_at = coalesce(opened_at, ?2) WHERE id = ?1";
            run(tx, sql, params![id, now])?;
            first(tx, &format!("{DRAFT} WHERE id = ?1"), [id], read_draft)?
                .ok_or_else(|| not_found("draft"))
        })
    }

    pub fn delete_draft(&self, id: i64) -> Result<()> {
        self.write(|tx| {
            run(tx, "DELETE FROM drafts WHERE id = ?1", [id])?;
            clear_unused(tx, WRITING)
        })
    }

    /// What a reply to this message starts with, in the account that holds
    /// it, with `body` as its text so far.
    pub fn reply(&self, id: MessageId, kind: ReplyKind, body: &str) -> Result<Reply> {
        self.read(|c| {
            let message = first(c, &format!("{MESSAGE} WHERE m.id = ?1"), [id], |row| {
                read_message(c, row)
            })?
            .ok_or_else(|| not_found("message"))?;
            let account: String = first(
                c,
                "SELECT account_id FROM messages WHERE id = ?1",
                [id],
                |row| Ok(row.get(0)?),
            )?
            .ok_or_else(|| not_found("message"))?;
            Ok(reply(&accounts::load(c, &account)?, &message, kind, body))
        })
    }

    pub fn reply_context(&self, id: MessageId) -> Result<ReplyContext> {
        self.read(|c| {
            let message = first(c, &format!("{MESSAGE} WHERE m.id = ?1"), [id], |row| {
                read_message(c, row)
            })?
            .ok_or_else(|| not_found("message"))?;
            let (message_id, in_reply_to, references) = first(
                c,
                "SELECT message_id, in_reply_to, refs FROM messages WHERE id = ?1",
                [id],
                |row| {
                    Ok((
                        row.get::<_, Option<String>>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        serde_json::from_str::<Vec<String>>(&row.get::<_, String>(2)?)?,
                    ))
                },
            )?
            .ok_or_else(|| not_found("message"))?;
            // RFC 5322 3.6.4: without References, In-Reply-To starts the chain.
            let references = if references.is_empty() {
                in_reply_to.into_iter().collect()
            } else {
                references
            };
            Ok(ReplyContext {
                message_id,
                references,
                message,
                attachments: attachments_with_data(c, id)?,
            })
        })
    }

    /// Moves a draft to the outbox, to be sent at `send_at`.
    pub fn enqueue(&self, draft: Draft, send_at: Millis) -> Result<OutboxItem> {
        check_recipients(&draft)?;
        self.write(|tx| {
            require_account(tx, &draft.account_id)?;
            // Kept with the message, for when it is taken back out.
            let draft = Draft {
                written_by: writer(tx, draft.id)?,
                ..draft
            };
            // A second click on Send must not send the message twice.
            if run(tx, "DELETE FROM drafts WHERE id = ?1", [draft.id])? == 0 && draft.id != 0 {
                return Err(AppError::new(
                    "not_found",
                    "That draft has already been sent or deleted. Check the outbox and Sent before sending again.",
                ));
            }
            run(
                tx,
                "INSERT INTO outbox (account_id, send_at, status, draft) VALUES (?1, ?2, 'waiting', ?3)",
                params![draft.account_id, send_at, serde_json::to_string(&draft)?],
            )?;
            outbox_item(tx, tx.last_insert_rowid())
        })
    }

    pub fn outbox(&self) -> Result<Vec<OutboxItem>> {
        self.read(|c| {
            collect(
                c,
                &format!("{OUTBOX} ORDER BY send_at, id"),
                [],
                read_outbox,
            )
        })
    }

    /// Takes a waiting or failed message out of the outbox and returns it as a
    /// draft.
    pub fn cancel_send(&self, id: i64, now: Millis) -> Result<Draft> {
        self.write(|tx| {
            let item = outbox_item(tx, id)?;
            if item.status == OutboxStatus::Sending {
                return Err(AppError::new(
                    "already_sending",
                    "This message is already on its way and can no longer be stopped.",
                ));
            }
            run(tx, "DELETE FROM outbox WHERE id = ?1", [id])?;
            insert_draft(
                tx,
                Draft {
                    updated_at: now,
                    ..item.draft
                },
                None,
            )
        })
    }

    /// Takes the messages that are due and marks them as sending, so no other
    /// caller gets them too.
    pub fn due_outbox(&self, now: Millis) -> Result<Vec<OutboxItem>> {
        self.write(|tx| {
            let mut due = collect(
                tx,
                &format!(
                    "{OUTBOX} WHERE status = 'waiting' AND send_at <= ?1 ORDER BY send_at, id"
                ),
                [now],
                read_outbox,
            )?;
            for item in &mut due {
                run(
                    tx,
                    "UPDATE outbox SET status = 'sending', error = NULL WHERE id = ?1",
                    [item.id],
                )?;
                item.status = OutboxStatus::Sending;
            }
            Ok(due)
        })
    }

    pub fn finish_send(&self, id: i64) -> Result<()> {
        self.write(|tx| {
            run(tx, "DELETE FROM outbox WHERE id = ?1", [id])?;
            clear_unused(tx, WRITING)
        })
    }

    pub fn fail_send(&self, id: i64, error: &str) -> Result<()> {
        self.write(|tx| {
            run(
                tx,
                "UPDATE outbox SET status = 'failed', error = ?2 WHERE id = ?1",
                params![id, error],
            )
            .map(drop)
        })
    }

    /// Puts a message that is being sent back in the queue, to be tried again at
    /// `send_at`. Only for one that surely never left.
    pub fn postpone_send(&self, id: i64, send_at: Millis) -> Result<()> {
        self.write(|tx| {
            let postponed = run(
                tx,
                "UPDATE outbox SET status = 'waiting', send_at = ?2 WHERE id = ?1 AND status = 'sending'",
                params![id, send_at],
            )?;
            if postponed == 0 {
                return Err(not_found("outgoing message"));
            }
            Ok(())
        })
    }

    /// Call once at start-up. A message that was being sent when Deskpost
    /// stopped may have gone out, so it is never sent again by itself. Returns
    /// how many there were.
    pub fn recover_outbox(&self) -> Result<u32> {
        self.write(|tx| {
            let stopped = run(
                tx,
                "UPDATE outbox SET status = 'failed', error = ?1 WHERE status = 'sending'",
                ["Deskpost closed while this message was being sent, so it may have been delivered. Check your Sent folder before you send it again."],
            )?;
            Ok(u32::try_from(stopped).unwrap_or(u32::MAX))
        })
    }

    /// People to suggest while an address is typed. The text may start the
    /// address or any part of the name. People the user writes to come first,
    /// and senders of bulk mail are left out.
    pub fn contacts(&self, prefix: &str, limit: u32) -> Result<Vec<Address>> {
        let typed = email_key(prefix)
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        self.read(|c| {
            collect(
                c,
                "SELECT MAX(name), email FROM correspondents
                 WHERE (sent_count > 0 OR bulk = 0) AND (email LIKE ?1 || '%' ESCAPE '\\'
                   OR name LIKE ?1 || '%' ESCAPE '\\' OR name LIKE '% ' || ?1 || '%' ESCAPE '\\')
                 GROUP BY email
                 ORDER BY SUM(sent_count) DESC, SUM(received_count) DESC, MAX(last_date) DESC, email LIMIT ?2",
                params![typed, limit],
                |row| Ok(Address { name: row.get(0)?, email: row.get(1)? }),
            )
        })
    }
}
