//! Categories, rules and applying them to threads.

use rusqlite::types::Type;
use rusqlite::{Connection, Row, Transaction, params};
use serde::{Deserialize, Serialize};

use super::{INBOX, Store, collect, enum_from, enum_text, exists, first, run, to_u32};
use crate::error::{Result, not_found};
use crate::model::{Address, AppError, Category, Millis, Rule, RuleField, RuleOp, ThreadId};
use crate::sorter::{self, Signals};
use crate::text::truncate_chars;

const PALETTE: &[&str] = &[
    "violet", "blue", "teal", "green", "amber", "orange", "rose", "slate",
];

/// What to do with a thread that nothing matches any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Unmatched {
    Keep,
    Clear,
}

/// One rule before and after the user taught Sortwren a sender.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct RuleChange {
    before: Option<Rule>,
    after: Option<Rule>,
}

pub(super) fn category_exists(connection: &Connection, id: &str) -> Result<bool> {
    exists(connection, "SELECT 1 FROM categories WHERE id = ?1", [id])
}

fn read_category(row: &Row<'_>) -> Result<Category> {
    Ok(Category {
        id: row.get(0)?,
        name: row.get(1)?,
        color: row.get(2)?,
        description: row.get(3)?,
        position: row.get(4)?,
    })
}

const RULE: &str = "id, field, op, value, category_id, enabled, position";

fn read_rule(row: &Row<'_>) -> Result<Rule> {
    Ok(Rule {
        id: row.get(0)?,
        field: enum_from(row.get(1)?)?,
        op: enum_from(row.get(2)?)?,
        value: row.get(3)?,
        category_id: row.get(4)?,
        enabled: row.get(5)?,
        position: row.get(6)?,
    })
}

pub(super) fn all_rules(connection: &Connection) -> Result<Vec<Rule>> {
    collect(
        connection,
        &format!("SELECT {RULE} FROM rules ORDER BY position, id"),
        [],
        read_rule,
    )
}

fn rule_by_id(connection: &Connection, id: i64) -> Result<Option<Rule>> {
    first(
        connection,
        &format!("SELECT {RULE} FROM rules WHERE id = ?1"),
        [id],
        read_rule,
    )
}

/// Inserts a rule, or replaces the one with the same id.
fn put_rule(tx: &Transaction<'_>, rule: &Rule) -> Result<i64> {
    run(
        tx,
        &format!(
            "INSERT INTO rules ({RULE}) VALUES (?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT (id) DO UPDATE SET field = excluded.field, op = excluded.op, value = excluded.value,
               category_id = excluded.category_id, enabled = excluded.enabled, position = excluded.position"
        ),
        params![
            (rule.id != 0).then_some(rule.id),
            enum_text(&rule.field)?,
            enum_text(&rule.op)?,
            rule.value,
            rule.category_id,
            rule.enabled,
            rule.position,
        ],
    )?;
    Ok(if rule.id == 0 {
        tx.last_insert_rowid()
    } else {
        rule.id
    })
}

/// Makes future mail from a sender go to a category, or stops doing so. The
/// rule goes first, because it is the user's latest word on that sender.
pub(super) fn learn_sender(
    tx: &Transaction<'_>,
    sender: &str,
    category: Option<&str>,
) -> Result<Option<RuleChange>> {
    let before = first(
        tx,
        &format!(
            "SELECT {RULE} FROM rules WHERE field = 'sender' AND op = 'is' AND lower(value) = ?1 ORDER BY position, id LIMIT 1"
        ),
        [sender],
        read_rule,
    )?;
    let Some(category) = category else {
        let Some(before) = before else {
            return Ok(None);
        };
        run(tx, "DELETE FROM rules WHERE id = ?1", [before.id])?;
        return Ok(Some(RuleChange {
            before: Some(before),
            after: None,
        }));
    };
    let front: i32 = tx
        .prepare_cached("SELECT COALESCE(MIN(position), 1) FROM rules")?
        .query_row([], |row| row.get(0))?;
    let position = match &before {
        Some(rule) if rule.position == front => front,
        _ => front.saturating_sub(1),
    };
    let mut after = Rule {
        id: before.as_ref().map_or(0, |rule| rule.id),
        field: RuleField::Sender,
        op: RuleOp::Is,
        value: sender.to_owned(),
        category_id: category.to_owned(),
        enabled: true,
        position,
    };
    after.id = put_rule(tx, &after)?;
    Ok(Some(RuleChange {
        before,
        after: Some(after),
    }))
}

/// Puts a taught rule back, unless it was edited since. Mail it sorted in the
/// meantime is sorted again.
pub(super) fn revert_rule(tx: &Transaction<'_>, change: &RuleChange) -> Result<()> {
    let Some(id) = change
        .after
        .as_ref()
        .or(change.before.as_ref())
        .map(|rule| rule.id)
    else {
        return Ok(());
    };
    let current = rule_by_id(tx, id)?;
    if serde_json::to_string(&current)? != serde_json::to_string(&change.after)? {
        return Ok(());
    }
    match &change.before {
        Some(before) if category_exists(tx, &before.category_id)? => {
            put_rule(tx, before)?;
        }
        _ => {
            run(tx, "DELETE FROM rules WHERE id = ?1", [id])?;
        }
    }
    if let Some(after) = &change.after {
        let sorted: Vec<ThreadId> = collect(
            tx,
            "SELECT id FROM threads WHERE reason_rule_id = ?1 AND category_id = ?2 AND in_inbox = 1",
            params![id, after.category_id],
            |row| Ok(row.get(0)?),
        )?;
        let rules = all_rules(tx)?;
        for thread in sorted {
            sort_thread(tx, thread, Unmatched::Clear, &rules)?;
        }
    }
    Ok(())
}

/// Sorts an inbox thread by its newest received message. The user's own choice
/// is never touched, and an AI suggestion gives way only to a match. `rules` is
/// `all_rules`, read once for all the threads that are sorted together.
pub(super) fn sort_thread(
    tx: &Transaction<'_>,
    thread: ThreadId,
    unmatched: Unmatched,
    rules: &[Rule],
) -> Result<bool> {
    let current = first(
        tx,
        "SELECT category_id, reason_source, reason_text, reason_rule_id FROM threads WHERE id = ?1",
        [thread],
        |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<i64>>(3)?,
            ))
        },
    )?;
    let Some(current) = current else {
        return Ok(false);
    };
    let source = current.1.as_deref();
    if source == Some("you") {
        return Ok(false);
    }
    let next = match signals_for(tx, thread)? {
        Some(signals) => decide(tx, &signals, rules)?,
        None => None,
    };
    let next = match next {
        Some((category, source, text, rule)) => {
            (Some(category), Some(source.to_owned()), Some(text), rule)
        }
        // New mail reopens a question the AI could not answer before.
        None if source == Some("ai") && current.0.is_none() && unmatched == Unmatched::Keep => {
            (None, None, None, None)
        }
        None if unmatched == Unmatched::Keep || source == Some("ai") => return Ok(false),
        None => (None, None, None, None),
    };
    if next == current {
        return Ok(false);
    }
    run(
        tx,
        "UPDATE threads SET category_id = ?2, reason_source = ?3, reason_text = ?4, reason_rule_id = ?5
         WHERE id = ?1",
        params![thread, next.0, next.1, next.2, next.3],
    )?;
    Ok(true)
}

type Decision = (String, &'static str, String, Option<i64>);

fn decide(connection: &Connection, signals: &Signals, rules: &[Rule]) -> Result<Option<Decision>> {
    if let Some(rule) = rules
        .iter()
        .find(|rule| sorter::rule_matches(rule, signals))
    {
        let reason = sorter::rule_reason(rule);
        return Ok(Some((
            rule.category_id.clone(),
            "rule",
            reason,
            Some(rule.id),
        )));
    }
    for (category, reason) in sorter::builtin(signals) {
        if category_exists(connection, category)? {
            return Ok(Some((category.to_owned(), "builtin", reason, None)));
        }
    }
    Ok(None)
}

fn signals_for(connection: &Connection, thread: ThreadId) -> Result<Option<Signals>> {
    first(
        connection,
        "SELECT m.from_name, m.from_email, m.recipients_to, m.recipients_cc, m.subject, b.text, m.list_id,
                m.list_unsubscribe, a.email,
                (SELECT COALESCE(SUM(c.sent_count), 0) FROM correspondents c WHERE c.email = m.from_key),
                EXISTS (SELECT 1 FROM attachments x WHERE x.message_id = m.id AND
                  (x.mime_type LIKE 'application/pdf%' OR x.filename LIKE '%.pdf'))
         FROM messages m JOIN bodies b ON b.message_id = m.id JOIN accounts a ON a.id = m.account_id
         WHERE m.thread_id = ?1 AND m.from_self = 0 AND EXISTS (
           SELECT 1 FROM placements p JOIN folders f ON f.id = p.folder_id
           WHERE p.message_id = m.id AND f.role = ?2)
         ORDER BY m.date DESC, m.id DESC LIMIT 1",
        params![thread, INBOX],
        |row| {
            let mut recipients: Vec<Address> = serde_json::from_str(&row.get::<_, String>(2)?)?;
            recipients.extend(serde_json::from_str::<Vec<Address>>(&row.get::<_, String>(3)?)?);
            Ok(Signals {
                from: Some(Address { name: row.get(0)?, email: row.get(1)? }),
                recipients,
                subject: row.get(4)?,
                text: row.get(5)?,
                list_id: row.get(6)?,
                can_unsubscribe: row.get_ref(7)?.data_type() != Type::Null,
                account_email: row.get(8)?,
                written_to: to_u32(row.get(9)?),
                has_pdf: row.get(10)?,
            })
        },
    )
}

/// Every category, in the order the window shows them.
pub(super) fn all_categories(connection: &Connection) -> Result<Vec<Category>> {
    collect(
        connection,
        "SELECT id, name, color, description, position FROM categories ORDER BY position, name, id",
        [],
        read_category,
    )
}

impl Store {
    pub fn categories(&self) -> Result<Vec<Category>> {
        self.read(all_categories)
    }

    /// Updates the category with this id. When there is none, creates one at
    /// the end of the list with a new id, which the result carries.
    pub fn save_category(&self, category: Category) -> Result<Category> {
        let name = category.name.trim().to_owned();
        let invalid = |message: &str| Err(AppError::new("invalid_category", message));
        if name.is_empty() || name.chars().count() > 40 {
            return invalid("Give the category a name of 1 to 40 characters.");
        }
        if !PALETTE.contains(&category.color.as_str()) {
            return invalid("Choose one of the listed colours for the category.");
        }
        let description = category.description.trim().to_owned();
        if description.chars().count() > 500 {
            return invalid("Keep the description under 500 characters.");
        }
        self.write(|tx| {
            // SQLite only folds ASCII case, so names are compared here.
            let others: Vec<(String, String)> =
                collect(tx, "SELECT id, name FROM categories", [], |row| Ok((row.get(0)?, row.get(1)?)))?;
            if others.iter().any(|(id, other)| *id != category.id && other.to_lowercase() == name.to_lowercase()) {
                return Err(AppError::new(
                    "category_exists",
                    "There is already a category with that name. Choose another name.",
                ));
            }
            let mut saved = Category { name, description, ..category };
            if !category_exists(tx, &saved.id)? {
                (saved.id, saved.position) = tx.query_row(
                    "SELECT 'cat-' || lower(hex(randomblob(8))), COALESCE(MAX(position), -1) + 1 FROM categories",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
            }
            run(
                tx,
                "INSERT INTO categories (id, name, color, description, position) VALUES (?1,?2,?3,?4,?5)
                 ON CONFLICT (id) DO UPDATE SET name = excluded.name, color = excluded.color,
                   description = excluded.description, position = excluded.position",
                params![saved.id, saved.name, saved.color, saved.description, saved.position],
            )?;
            Ok(saved)
        })
    }

    /// Deletes the category and its rules. Its mail stays and becomes unsorted.
    pub fn delete_category(&self, id: &str) -> Result<()> {
        self.write(|tx| {
            run(
                tx,
                "UPDATE threads SET category_id = NULL, reason_source = NULL, reason_text = NULL,
                   reason_rule_id = NULL WHERE category_id = ?1",
                [id],
            )?;
            if run(tx, "DELETE FROM categories WHERE id = ?1", [id])? == 0 {
                return Err(not_found("category"));
            }
            Ok(())
        })
    }

    pub fn rules(&self) -> Result<Vec<Rule>> {
        self.read(all_rules)
    }

    /// Saves a rule. One with id 0 is new and goes last. Mail already in the
    /// inbox changes only when `resort_inbox` runs.
    pub fn save_rule(&self, rule: Rule) -> Result<Rule> {
        let value = rule.value.trim().to_owned();
        if value.is_empty() || value.chars().count() > 500 {
            return Err(AppError::new(
                "invalid_rule",
                "Enter the text this rule should look for, up to 500 characters.",
            ));
        }
        self.write(|tx| {
            if !category_exists(tx, &rule.category_id)? {
                return Err(not_found("category"));
            }
            let mut saved = Rule { value, ..rule };
            if saved.id == 0 {
                saved.position = tx.query_row(
                    "SELECT COALESCE(MAX(position), -1) + 1 FROM rules",
                    [],
                    |row| row.get(0),
                )?;
            } else if rule_by_id(tx, saved.id)?.is_none() {
                return Err(not_found("rule"));
            }
            saved.id = put_rule(tx, &saved)?;
            Ok(saved)
        })
    }

    pub fn delete_rule(&self, id: i64) -> Result<()> {
        self.write(|tx| {
            if run(tx, "DELETE FROM rules WHERE id = ?1", [id])? == 0 {
                return Err(not_found("rule"));
            }
            run(
                tx,
                "UPDATE threads SET reason_rule_id = NULL WHERE reason_rule_id = ?1",
                [id],
            )?;
            Ok(())
        })
    }

    /// Sorts the inbox again after rules or history changed. Returns how many
    /// threads ended up with a different category or reason. The result does
    /// not depend on the time; `now` is part of the shared interface.
    pub fn resort_inbox(&self, _now: Millis) -> Result<u32> {
        self.write(|tx| {
            let threads: Vec<ThreadId> = collect(
                tx,
                "SELECT id FROM threads WHERE in_inbox = 1 AND reason_source IS NOT 'you'",
                [],
                |row| Ok(row.get(0)?),
            )?;
            let rules = all_rules(tx)?;
            let mut changed = 0;
            for thread in threads {
                changed += u32::from(sort_thread(tx, thread, Unmatched::Clear, &rules)?);
            }
            Ok(changed)
        })
    }

    /// Records an AI suggestion, including "none fits", so the same thread is
    /// not sent again. Ignored where the user, a rule or a built-in rule has
    /// already decided.
    pub fn set_ai_category(
        &self,
        thread: ThreadId,
        category: Option<&str>,
        reason: &str,
    ) -> Result<()> {
        let words = reason.split_whitespace().collect::<Vec<_>>().join(" ");
        let text = match truncate_chars(words.trim_end_matches('.'), 200) {
            text if text.is_empty() => "the AI provider suggested it".to_owned(),
            text => text,
        };
        self.write(|tx| {
            if let Some(category) = category
                && !category_exists(tx, category)?
            {
                return Err(not_found("category"));
            }
            let saved = run(
                tx,
                "UPDATE threads SET category_id = ?2, reason_source = 'ai', reason_text = ?3, reason_rule_id = NULL
                 WHERE id = ?1 AND (reason_source IS NULL OR reason_source = 'ai')",
                params![thread, category, text],
            )?;
            if saved == 0 && !exists(tx, "SELECT 1 FROM threads WHERE id = ?1", [thread])? {
                return Err(not_found("conversation"));
            }
            Ok(())
        })
    }

    /// Inbox threads nothing has sorted yet, newest first.
    pub fn unsorted_inbox(&self, account_id: &str, limit: u32) -> Result<Vec<ThreadId>> {
        self.read(|c| {
            collect(
                c,
                "SELECT id FROM threads WHERE account_id = ?1 AND in_inbox = 1 AND reason_source IS NULL
                 ORDER BY last_date DESC, id DESC LIMIT ?2",
                params![account_id, limit],
                |row| Ok(row.get(0)?),
            )
        })
    }
}
