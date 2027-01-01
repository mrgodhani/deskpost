//! Agents: AI programs on this computer that the user added. Their keys, what
//! each may do in each account, the switch that lets any of them connect, and
//! the mark of this mailbox.

mod change;
mod draft;
pub(super) mod limits;
pub(super) mod log;
mod places;
mod read;
mod search;
mod sha256;
#[cfg(test)]
mod tests;

use rusqlite::{Connection, Row, Transaction, params};

pub use self::limits::{AGENT_LIMITS, AgentLimits};
pub use self::search::{LookedAt, SNIPPET_FROM};
use self::sha256::sha256;
use super::wipe::clear_unused;
use super::{Store, collect, enum_from, enum_text, exists, first, run};
use crate::error::{Result, not_found};
use crate::model::{
    AddedAgent, Agent, AgentAccess, AgentId, AgentKey, AgentLevel, AppError, Millis,
};

/// How every key begins, so that one is recognised where it turns up.
const KEY_PREFIX: &str = "deskpost_agent_";

/// The random part of a key: 32 bytes as hexadecimal digits.
const KEY_DIGITS: usize = 64;

/// The longest name an agent can have, in characters.
const NAME_LENGTH: usize = 40;

/// The time over which limits count, and for which refusals of one kind share
/// an entry.
pub(super) const TEN_MINUTES: Millis = 10 * 60 * 1000;

/// The tables that hold something of an agent and go with it. What it did
/// stays listed.
const AGENTS: Option<&[&str]> =
    Some(&["agents", "agent_accounts", "agent_counts", "agent_reviews"]);

const AGENT: &str = "SELECT id, name, paused, created_at, last_used_at FROM agents";

/// Whether a text has the shape of a key. Anything else is refused before the
/// database is asked.
fn well_formed(key: &str) -> bool {
    key.strip_prefix(KEY_PREFIX).is_some_and(|digits| {
        digits.len() == KEY_DIGITS
            && digits
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

impl AgentKey {
    /// Whether this has the shape of a key. What has not is no agent's, and
    /// nobody has to ask the database to know it.
    pub fn well_formed(&self) -> bool {
        well_formed(&self.0)
    }
}

fn new_key() -> Result<AgentKey> {
    let mut bytes = [0_u8; KEY_DIGITS / 2];
    getrandom::fill(&mut bytes).map_err(|_| {
        AppError::new(
            "no_randomness",
            "This computer could not supply random numbers, which Deskpost needs for an agent's key. Nothing was changed. Restart the computer and try again.",
        )
    })?;
    let digits: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    Ok(AgentKey(format!("{KEY_PREFIX}{digits}")))
}

fn bad_name(message: &str) -> AppError {
    AppError::new("agent_name", message)
}

/// Whether a character breaks the line, does not show or turns the text
/// around. With one of these a name would take two lines, or look like
/// another name.
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{2028}' | '\u{2029}'
                | '\u{200b}'..='\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
                | '\u{feff}'
        )
}

/// A name as it is compared with others: capitals, and the kind and number of
/// spaces between words, make no difference. SQLite's `NOCASE` only knows the
/// letters of ASCII, so the comparison is made here.
fn folded(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

fn checked_name(connection: &Connection, name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(bad_name(
            "Give the agent a name, so that you can tell it from others.",
        ));
    }
    if name.chars().count() > NAME_LENGTH || name.chars().any(hidden) {
        return Err(bad_name(
            "An agent's name can have up to 40 characters on one line, all of them visible. Choose a shorter name, or type it again.",
        ));
    }
    let wanted = folded(name);
    let names = collect(connection, "SELECT name FROM agents", [], |row| {
        Ok(row.get::<_, String>(0)?)
    })?;
    if names.iter().any(|other| folded(other) == wanted) {
        return Err(bad_name(
            "Another agent has this name. Choose a different one, so that you can tell them apart.",
        ));
    }
    Ok(name.to_owned())
}

fn read_agent(connection: &Connection, row: &Row<'_>) -> Result<Agent> {
    let id: AgentId = row.get(0)?;
    let access = collect(
        connection,
        "SELECT account_id, level FROM agent_accounts WHERE agent_id = ?1 ORDER BY account_id",
        [id],
        |row| {
            Ok(AgentAccess {
                account_id: row.get(0)?,
                level: enum_from(row.get(1)?)?,
            })
        },
    )?;
    Ok(Agent {
        id,
        name: row.get(1)?,
        paused: row.get(2)?,
        created_at: row.get(3)?,
        last_used_at: row.get(4)?,
        access,
    })
}

/// What an agent may do in an account now. Without the user's consent for the
/// two, and for an agent or account that does not exist, that is nothing.
fn level(connection: &Connection, agent: AgentId, account_id: &str) -> Result<AgentLevel> {
    let stored = first(
        connection,
        "SELECT level FROM agent_accounts WHERE agent_id = ?1 AND account_id = ?2",
        params![agent, account_id],
        |row| enum_from(row.get(0)?),
    )?;
    Ok(stored.unwrap_or(AgentLevel::None))
}

/// The name the user gave the agent, for what is written down about it.
fn name_of(connection: &Connection, agent: AgentId) -> Result<String> {
    let sql = "SELECT name FROM agents WHERE id = ?1";
    first(connection, sql, [agent], |row| Ok(row.get(0)?))?.ok_or_else(|| not_found("agent"))
}

fn changed(tx: &Transaction<'_>, sql: &str, params: impl rusqlite::Params) -> Result<()> {
    if run(tx, sql, params)? == 0 {
        return Err(not_found("agent"));
    }
    Ok(())
}

impl Store {
    /// Whether agents may connect at all. Off in a new mailbox and after
    /// "Erase everything".
    pub fn agents_allowed(&self) -> Result<bool> {
        self.read(|c| Ok(c.query_row("SELECT allowed FROM agent_access", [], |row| row.get(0))?))
    }

    pub fn allow_agents(&self, allowed: bool) -> Result<()> {
        self.write(|tx| run(tx, "UPDATE agent_access SET allowed = ?1", [allowed]).map(drop))
    }

    /// 16 random bytes as hexadecimal digits, which every id given to an agent
    /// carries. Erasing everything and starting over make new ones.
    pub fn mailbox_mark(&self) -> Result<String> {
        self.read(|c| {
            let sql = "SELECT lower(hex(mark)) FROM agent_access";
            Ok(c.query_row(sql, [], |row| row.get(0))?)
        })
    }

    /// Adds an agent without access to any account. Its key is in the answer
    /// and nowhere else: the database keeps the key's SHA-256.
    pub fn add_agent(&self, name: &str, now: Millis) -> Result<AddedAgent> {
        let key = new_key()?;
        let agent = self.write(|tx| {
            let name = checked_name(tx, name)?;
            run(
                tx,
                "INSERT INTO agents (name, key_hash, created_at) VALUES (?1, ?2, ?3)",
                params![name, sha256(key.0.as_bytes()), now],
            )?;
            Ok(Agent {
                id: tx.last_insert_rowid(),
                name,
                paused: false,
                created_at: now,
                last_used_at: None,
                access: Vec::new(),
            })
        })?;
        Ok(AddedAgent { agent, key })
    }

    /// In the order they were added.
    pub fn agents(&self) -> Result<Vec<Agent>> {
        self.read(|c| {
            collect(c, &format!("{AGENT} ORDER BY id"), [], |row| {
                read_agent(c, row)
            })
        })
    }

    /// The agent a key belongs to, also when it is paused. A text that is not
    /// shaped like a key is unknown without a look at the database.
    pub fn agent_for_key(&self, key: &str) -> Result<Option<Agent>> {
        if !well_formed(key) {
            return Ok(None);
        }
        let hash = sha256(key.as_bytes());
        self.read(|c| {
            first(c, &format!("{AGENT} WHERE key_hash = ?1"), [hash], |row| {
                read_agent(c, row)
            })
        })
    }

    /// Notes the time of a call that was accepted.
    pub fn agent_used(&self, id: AgentId, now: Millis) -> Result<()> {
        self.write(|tx| {
            let sql = "UPDATE agents SET last_used_at = ?2 WHERE id = ?1";
            changed(tx, sql, params![id, now])
        })
    }

    /// Paused, an agent keeps its levels. Whoever looks it up refuses its calls.
    pub fn pause_agent(&self, id: AgentId, paused: bool) -> Result<()> {
        self.write(|tx| {
            let sql = "UPDATE agents SET paused = ?2 WHERE id = ?1";
            changed(tx, sql, params![id, paused])
        })
    }

    /// Ends the agent's key and gives it another. Its access stays.
    pub fn renew_agent_key(&self, id: AgentId) -> Result<AgentKey> {
        let key = new_key()?;
        self.write(|tx| {
            let sql = "UPDATE agents SET key_hash = ?2 WHERE id = ?1";
            changed(tx, sql, params![id, sha256(key.0.as_bytes())])?;
            clear_unused(tx, AGENTS)
        })?;
        Ok(key)
    }

    /// Removes the agent with its key, its access and what counted towards its
    /// limits. What it did stays listed, under the name it had.
    pub fn remove_agent(&self, id: AgentId) -> Result<()> {
        self.write(|tx| {
            changed(tx, "DELETE FROM agents WHERE id = ?1", [id])?;
            clear_unused(tx, AGENTS)
        })
    }

    /// What the agent may do in the account now.
    pub fn agent_level(&self, id: AgentId, account_id: &str) -> Result<AgentLevel> {
        self.read(|c| level(c, id, account_id))
    }

    /// Sets what an agent may do in an account. The first level there needs
    /// `consent`: that the user was asked and agreed, for this agent and this
    /// account. It is recorded, so later changes need none.
    pub fn set_agent_level(
        &self,
        id: AgentId,
        account_id: &str,
        level: AgentLevel,
        consent: bool,
        now: Millis,
    ) -> Result<()> {
        let text = enum_text(&level)?;
        self.write(|tx| {
            if !exists(tx, "SELECT 1 FROM agents WHERE id = ?1", [id])? {
                return Err(not_found("agent"));
            }
            if !exists(tx, "SELECT 1 FROM accounts WHERE id = ?1", [account_id])? {
                return Err(not_found("account"));
            }
            let agreed = run(
                tx,
                "UPDATE agent_accounts SET level = ?3 WHERE agent_id = ?1 AND account_id = ?2",
                params![id, account_id, text],
            )? > 0;
            if agreed || level == AgentLevel::None {
                return Ok(());
            }
            if !consent {
                return Err(AppError::new(
                    "agent_consent",
                    "This agent has not been allowed in this account yet, so nothing was changed. Choose its access in Settings, Agents, and confirm it there.",
                ));
            }
            run(
                tx,
                "INSERT INTO agent_accounts (agent_id, account_id, level, consented_at) VALUES (?1, ?2, ?3, ?4)",
                params![id, account_id, text, now],
            )
            .map(drop)
        })
    }
}
