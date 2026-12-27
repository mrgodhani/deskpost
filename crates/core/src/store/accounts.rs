//! Accounts and the server folders they sync.

use std::collections::BTreeSet;

use rusqlite::{Connection, Row, Transaction, params};

use super::ingest::thread_of;
use super::placement::update_missing;
use super::queue::MAY_HAVE_RUN;
use super::threads::refresh_thread;
use super::{
    SYNCED, Store, WEEK, collect, enum_from, enum_text, exists, first, role_bit, role_from_bit, run,
};
use crate::error::{Result, not_found};
use crate::model::{
    Account, AccountPatch, AppError, FolderRole, FolderState, MailProvider, Millis,
};
use crate::text::email_key;

const COLUMNS: &str = "id, provider, email, display_name, username, auth, imap, smtp, signature, ai_auto_sort, created_at, ai_auto_sort_provider";

fn read_account(row: &Row<'_>) -> Result<Account> {
    Ok(Account {
        id: row.get(0)?,
        provider: enum_from(row.get(1)?)?,
        email: row.get(2)?,
        display_name: row.get(3)?,
        username: row.get(4)?,
        auth: enum_from(row.get(5)?)?,
        imap: serde_json::from_str(&row.get::<_, String>(6)?)?,
        smtp: serde_json::from_str(&row.get::<_, String>(7)?)?,
        signature: row.get(8)?,
        ai_auto_sort: row.get(9)?,
        created_at: row.get(10)?,
        ai_auto_sort_provider: row
            .get::<_, Option<String>>(11)?
            .map(enum_from)
            .transpose()?,
    })
}

fn load(connection: &Connection, id: &str) -> Result<Account> {
    first(
        connection,
        &format!("SELECT {COLUMNS} FROM accounts WHERE id = ?1"),
        [id],
        read_account,
    )?
    .ok_or_else(|| not_found("account"))
}

/// What moving and threading need to know about an account.
#[derive(Debug, Clone)]
pub(super) struct AccountFacts {
    pub id: String,
    pub email_key: String,
    /// Gmail folders are labels: a message stays in All Mail while it moves in
    /// and out of the inbox, and moving it to Trash clears every label.
    pub labels: bool,
}

pub(super) fn facts(connection: &Connection, id: &str) -> Result<AccountFacts> {
    first(
        connection,
        "SELECT email, provider FROM accounts WHERE id = ?1",
        [id],
        |row| {
            Ok(AccountFacts {
                id: id.to_owned(),
                email_key: email_key(&row.get::<_, String>(0)?),
                labels: enum_from::<MailProvider>(row.get(1)?)? == MailProvider::Gmail,
            })
        },
    )?
    .ok_or_else(|| not_found("account"))
}

impl Store {
    pub fn accounts(&self) -> Result<Vec<Account>> {
        self.read(|c| {
            collect(
                c,
                &format!("SELECT {COLUMNS} FROM accounts ORDER BY created_at, id"),
                [],
                read_account,
            )
        })
    }

    pub fn account(&self, id: &str) -> Result<Account> {
        self.read(|c| load(c, id))
    }

    pub fn insert_account(&self, account: &Account) -> Result<()> {
        if account.id.trim().is_empty() || !account.email.contains('@') {
            return Err(AppError::new(
                "invalid_account",
                "That email address is not complete. Check it and try again.",
            ));
        }
        self.write(|tx| {
            if exists(
                tx,
                "SELECT 1 FROM accounts WHERE id = ?1 OR lower(email) = ?2",
                [&account.id, &email_key(&account.email)],
            )? {
                return Err(AppError::new(
                    "account_exists",
                    "This account is already connected. Change it in Settings, or remove it before adding it again.",
                ));
            }
            run(
                tx,
                &format!("INSERT INTO accounts ({COLUMNS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)"),
                params![
                    account.id,
                    enum_text(&account.provider)?,
                    account.email.trim(),
                    account.display_name,
                    account.username,
                    enum_text(&account.auth)?,
                    serde_json::to_string(&account.imap)?,
                    serde_json::to_string(&account.smtp)?,
                    account.signature,
                    account.ai_auto_sort,
                    account.created_at,
                    account.ai_auto_sort_provider.as_ref().map(enum_text).transpose()?,
                ],
            )?;
            Ok(())
        })
    }

    pub fn patch_account(&self, id: &str, patch: &AccountPatch) -> Result<Account> {
        // Switching it off also forgets whom it was agreed to for.
        let provider = match patch.ai_auto_sort {
            Some(true) => Some(patch.ai_auto_sort_provider.ok_or_else(|| {
                AppError::new(
                    "ai_provider_missing",
                    "Choose the AI provider that new mail should go to first.",
                )
            })?),
            _ => None,
        };
        let provider = provider.as_ref().map(enum_text).transpose()?;
        self.write(|tx| {
            run(
                tx,
                "UPDATE accounts SET display_name = COALESCE(?2, display_name),
                   signature = COALESCE(?3, signature), ai_auto_sort = COALESCE(?4, ai_auto_sort),
                   ai_auto_sort_provider = CASE WHEN ?4 IS NULL THEN ai_auto_sort_provider ELSE ?5 END
                 WHERE id = ?1",
                params![id, patch.display_name, patch.signature, patch.ai_auto_sort, provider],
            )?;
            load(tx, id)
        })
    }

    /// Removes the account with its mail, drafts, outbox, queued changes and
    /// what was sent to AI from it.
    /// Nothing changes on the server.
    pub fn remove_account(&self, id: &str) -> Result<()> {
        self.write(|tx| {
            if run(tx, "DELETE FROM accounts WHERE id = ?1", [id])? == 0 {
                return Err(not_found("account"));
            }
            // Written before the log kept accounts apart. It may be this one's.
            run(tx, "DELETE FROM ai_log WHERE account_id IS NULL", []).map(drop)
        })
    }

    pub fn folder_states(&self, account_id: &str) -> Result<Vec<FolderState>> {
        self.read(|c| {
            collect(
                c,
                "SELECT name, role, uid_validity, last_uid FROM folders
                 WHERE account_id = ?1 AND placeholder = 0 ORDER BY role, name",
                [account_id],
                |row| {
                    Ok(FolderState {
                        name: row.get(0)?,
                        role: role_from_bit(row.get(1)?),
                        uid_validity: row.get(2)?,
                        last_uid: row.get(3)?,
                    })
                },
            )
        })
    }

    /// A changed `uid_validity` forgets the UIDs stored for the folder. The
    /// messages stay, and get their new UIDs when the folder is read again.
    pub fn save_folder_state(&self, account_id: &str, state: &FolderState) -> Result<()> {
        self.write(|tx| {
            facts(tx, account_id)?;
            let role = role_bit(state.role);
            let known = first(
                tx,
                "SELECT id, role, uid_validity FROM folders WHERE account_id = ?1 AND name = ?2",
                [account_id, &state.name],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, u32>(2)?)),
            )?;
            let folder = match known {
                Some((id, old_role, validity)) => {
                    run(
                        tx,
                        "UPDATE folders SET role = ?2, uid_validity = ?3, last_uid = ?4 WHERE id = ?1",
                        params![id, role, state.uid_validity, state.last_uid],
                    )?;
                    if validity != 0 && validity != state.uid_validity {
                        run(tx, "UPDATE placements SET uid = NULL WHERE folder_id = ?1", [id])?;
                        run(
                            tx,
                            "UPDATE remote_ops SET uid = NULL, issued = issued & ?2 WHERE folder_id = ?1",
                            [id, MAY_HAVE_RUN],
                        )?;
                    }
                    if old_role != role {
                        refresh_folder(tx, id)?;
                    }
                    id
                }
                None => insert_folder(tx, account_id, &state.name, role, state.uid_validity, state.last_uid, false)?,
            };
            adopt_placeholder(tx, account_id, folder, role)
        })
    }

    /// Follows the server's list of folders. `listed` must be every folder of
    /// the account. A renamed folder keeps its mail, which gets new UIDs when it
    /// is read. A folder that is gone, or no longer used for a role that is
    /// synced, is forgotten after a week.
    pub fn retain_folders(
        &self,
        account_id: &str,
        listed: &[(&str, FolderRole)],
        now: Millis,
    ) -> Result<bool> {
        self.write(|tx| {
            let stored: Vec<(i64, String, i64, Option<Millis>)> = collect(
                tx,
                "SELECT id, name, role, gone_since FROM folders WHERE account_id = ?1 AND placeholder = 0",
                [account_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )?;
            let mut changed = false;
            for (id, name, role, gone_since) in stored {
                let role_now = listed
                    .iter()
                    .find(|(listed, _)| *listed == name)
                    .map(|(_, role)| role_bit(*role));
                if let Some(role_now) = role_now
                    && (role_now == role || role_now & SYNCED != 0)
                {
                    run(
                        tx,
                        "UPDATE folders SET role = ?2, gone_since = NULL WHERE id = ?1",
                        [id, role_now],
                    )?;
                    if role_now != role {
                        refresh_folder(tx, id)?;
                        adopt_placeholder(tx, account_id, id, role_now)?;
                        changed = true;
                    }
                    continue;
                }
                let heir = match listed.iter().find(|(_, now)| role_bit(*now) == role) {
                    Some((name, _)) if role & SYNCED != 0 => Some(
                        named(tx, account_id, name)?.map_or_else(
                            || insert_folder(tx, account_id, name, role, 0, 0, false),
                            |(id, _)| Ok(id),
                        )?,
                    ),
                    _ => None,
                };
                if let (Some(heir), None) = (heir, role_now) {
                    for table in ["placements", "remote_ops"] {
                        run(
                            tx,
                            &format!("UPDATE {table} SET uid = NULL WHERE folder_id = ?1"),
                            [id],
                        )?;
                    }
                    hand_over(tx, id, heir)?;
                    run(tx, "DELETE FROM folders WHERE id = ?1", [id])?;
                    refresh_folder(tx, heir)?;
                    changed = true;
                    continue;
                }
                if let Some(heir) = heir {
                    // What is on its way goes to the folder used from now on.
                    hand_over_waiting(tx, id, heir)?;
                }
                match gone_since {
                    _ if role & SYNCED == 0 => {}
                    None => {
                        run(tx, "UPDATE folders SET gone_since = ?2 WHERE id = ?1", [id, now])?;
                        continue;
                    }
                    Some(since) if now - since < WEEK => continue,
                    Some(_) => {}
                }
                retire(tx, account_id, id, role)?;
                changed = true;
            }
            Ok(changed)
        })
    }
}

/// Deletes a folder with what was in it. A message that is still about to be
/// moved there waits for the folder that takes over the role.
fn retire(tx: &Transaction<'_>, account_id: &str, id: i64, role: i64) -> Result<()> {
    let messages: Vec<i64> = collect(
        tx,
        "SELECT DISTINCT message_id FROM placements WHERE folder_id = ?1",
        [id],
        |row| Ok(row.get(0)?),
    )?;
    run(
        tx,
        "DELETE FROM placements WHERE folder_id = ?1 AND uid IS NOT NULL",
        [id],
    )?;
    run(
        tx,
        "DELETE FROM remote_ops WHERE folder_id = ?1 AND (uid IS NOT NULL OR NOT EXISTS (
           SELECT 1 FROM remote_ops e WHERE e.account_id = remote_ops.account_id
             AND e.message_key = remote_ops.message_key AND e.id < remote_ops.id))",
        [id],
    )?;
    if role & SYNCED != 0 {
        let waiting = placeholder(tx, account_id, role)?;
        hand_over(tx, id, waiting)?;
    }
    run(tx, "DELETE FROM folders WHERE id = ?1", [id])?;
    let mut touched = BTreeSet::new();
    for message in messages {
        update_missing(tx, message)?;
        touched.extend(thread_of(tx, message)?);
    }
    touched
        .into_iter()
        .try_for_each(|thread| refresh_thread(tx, thread))
}

fn named(tx: &Transaction<'_>, account_id: &str, name: &str) -> Result<Option<(i64, i64)>> {
    first(
        tx,
        "SELECT id, role FROM folders WHERE account_id = ?1 AND name = ?2",
        [account_id, name],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}

/// Moves placements and queued changes from one folder to another.
fn hand_over(tx: &Transaction<'_>, from: i64, to: i64) -> Result<()> {
    hand_over_where(tx, from, to, "")
}

/// Moves only what has no UID in the old folder.
fn hand_over_waiting(tx: &Transaction<'_>, from: i64, to: i64) -> Result<()> {
    hand_over_where(tx, from, to, "AND uid IS NULL")
}

fn hand_over_where(
    tx: &Transaction<'_>,
    from: i64,
    to: i64,
    condition: &'static str,
) -> Result<()> {
    run(
        tx,
        &format!(
            "DELETE FROM placements WHERE folder_id = ?1 {condition} AND message_id IN
               (SELECT message_id FROM placements WHERE folder_id = ?2)"
        ),
        [from, to],
    )?;
    for table in ["placements", "remote_ops"] {
        run(
            tx,
            &format!("UPDATE {table} SET folder_id = ?2 WHERE folder_id = ?1 {condition}"),
            [from, to],
        )?;
    }
    Ok(())
}

fn insert_folder(
    tx: &Transaction<'_>,
    account_id: &str,
    name: &str,
    role: i64,
    uid_validity: u32,
    last_uid: u32,
    placeholder: bool,
) -> Result<i64> {
    run(
        tx,
        "INSERT INTO folders (account_id, name, role, uid_validity, last_uid, placeholder)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![account_id, name, role, uid_validity, last_uid, placeholder],
    )?;
    Ok(tx.last_insert_rowid())
}

fn refresh_folder(tx: &Transaction<'_>, folder: i64) -> Result<()> {
    let threads: Vec<i64> = collect(
        tx,
        "SELECT DISTINCT m.thread_id FROM placements p JOIN messages m ON m.id = p.message_id
         WHERE p.folder_id = ?1",
        [folder],
        |row| Ok(row.get(0)?),
    )?;
    threads
        .into_iter()
        .try_for_each(|id| refresh_thread(tx, id))
}

/// Moves what waited in a placeholder into the real folder of that role.
fn adopt_placeholder(tx: &Transaction<'_>, account_id: &str, folder: i64, role: i64) -> Result<()> {
    let waiting = first(
        tx,
        "SELECT id FROM folders WHERE account_id = ?1 AND role = ?2 AND placeholder = 1 AND id <> ?3",
        params![account_id, role, folder],
        |row| Ok(row.get::<_, i64>(0)?),
    )?;
    let Some(placeholder) = waiting else {
        return Ok(());
    };
    hand_over(tx, placeholder, folder)?;
    run(tx, "DELETE FROM folders WHERE id = ?1", [placeholder])?;
    Ok(())
}

/// The folder a server name refers to. An unknown one is created, because mail
/// can arrive before its folder state is saved.
pub(super) fn folder_named(
    tx: &Transaction<'_>,
    account_id: &str,
    name: &str,
) -> Result<(i64, i64)> {
    if let Some(folder) = named(tx, account_id, name)? {
        return Ok(folder);
    }
    let role = role_bit(if name.eq_ignore_ascii_case("inbox") {
        FolderRole::Inbox
    } else {
        FolderRole::Other
    });
    let id = insert_folder(tx, account_id, name, role, 0, 0, false)?;
    Ok((id, role))
}

/// The account's folder for a role, or a placeholder until the server names one.
pub(super) fn folder_for_role(tx: &Transaction<'_>, account_id: &str, role: i64) -> Result<i64> {
    let known = first(
        tx,
        "SELECT id FROM folders WHERE account_id = ?1 AND role = ?2
         ORDER BY placeholder, gone_since IS NOT NULL, id LIMIT 1",
        params![account_id, role],
        |row| Ok(row.get(0)?),
    )?;
    match known {
        Some(id) => Ok(id),
        None => placeholder(tx, account_id, role),
    }
}

/// No server allows a control character in a folder name, so this cannot
/// collide with a real one.
fn placeholder(tx: &Transaction<'_>, account_id: &str, role: i64) -> Result<i64> {
    let name = format!("\u{1}role:{role}");
    match named(tx, account_id, &name)? {
        Some((id, _)) => Ok(id),
        None => insert_folder(tx, account_id, &name, role, 0, 0, true),
    }
}
