//! What an agent is told of where it may work: its accounts and the
//! categories. Neither is listed among what agents did.
//!
//! Each is one read that also looks at the mark of the mailbox. A call that
//! passed the gate before "Erase everything" may still be running when the
//! mailbox is new, and by then another agent can have its number.

use rusqlite::Connection;

use super::change::current;
use crate::error::Result;
use crate::model::{AgentAccount, AgentId, AgentLevel, AgentListed, AgentRefused, Category};
use crate::store::categories::all_categories;
use crate::store::{Store, collect, enum_from, exists};

/// Whether the agent of a call is still there, in the mailbox the call was
/// made to.
fn there(connection: &Connection, agent: AgentId, mark: &str) -> Result<bool> {
    let sql = "SELECT 1 FROM agents WHERE id = ?1";
    Ok(current(connection, mark)? && exists(connection, sql, [agent])?)
}

fn accounts(connection: &Connection, agent: AgentId) -> Result<Vec<AgentAccount>> {
    collect(
        connection,
        "SELECT a.id, a.email, g.level FROM agent_accounts g
         JOIN accounts a ON a.id = g.account_id
         WHERE g.agent_id = ?1 AND g.level <> 'none' ORDER BY a.id",
        [agent],
        |row| {
            Ok(AgentAccount {
                account_id: row.get(0)?,
                email: row.get(1)?,
                level: enum_from(row.get(2)?)?,
            })
        },
    )
}

impl Store {
    /// The accounts the agent may use now and its level in each. `mark` is
    /// the mailbox mark that the call was let in with.
    pub fn agent_accounts(
        &self,
        id: AgentId,
        mark: &str,
    ) -> Result<AgentListed<Vec<AgentAccount>>> {
        self.read(|c| {
            if !there(c, id, mark)? {
                return Ok(AgentListed::Refused(AgentRefused::Access));
            }
            Ok(AgentListed::Listed(accounts(c, id)?))
        })
    }

    /// The categories, in the order of the window, for an agent that may read
    /// in some account.
    pub fn agent_categories(&self, id: AgentId, mark: &str) -> Result<AgentListed<Vec<Category>>> {
        self.read(|c| {
            let reads = |account: &AgentAccount| account.level >= AgentLevel::Read;
            if !there(c, id, mark)? || !accounts(c, id)?.iter().any(reads) {
                return Ok(AgentListed::Refused(AgentRefused::Access));
            }
            Ok(AgentListed::Listed(all_categories(c)?))
        })
    }
}
