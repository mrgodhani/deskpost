//! An agent's read of one conversation: the first of the two steps before an
//! answer leaves. One write transaction: the agent's level in the account,
//! the conversation, the limit, the messages and the entry in the list. So
//! nothing is read that is not listed, and a read that is refused is neither
//! counted nor listed here.

use rusqlite::params;

use super::change::{OUT_OF_REACH, current, refusal};
use super::search::category_name;
use super::{level, limits, log, name_of};
use crate::error::Result;
use crate::model::{
    AccountId, AgentConversation, AgentId, AgentLevel, AgentReading, AgentRefused, AgentTool,
    MessageId, Millis, NewAgentLogEntry, ThreadId,
};
use crate::store::threads::detail;
use crate::store::{Store, first};

impl Store {
    /// Reads a conversation for an agent, with the messages it shows, and
    /// lists the read. `mark` is the mailbox mark that the ids of the call
    /// carry. `from_message` is where the agent wants to go on, and has to be
    /// one of the messages the conversation shows.
    ///
    /// One refusal for a conversation that does not exist, is in an account
    /// the agent may not read, is in Junk, lets someone in or was not looked
    /// at yet. It is to be listed under the account only where the agent may
    /// read there.
    pub fn agent_read(
        &self,
        id: AgentId,
        mark: &str,
        thread: ThreadId,
        from_message: Option<MessageId>,
        now: Millis,
    ) -> Result<AgentReading> {
        self.write(|tx| {
            name_of(tx, id)?;
            let refused = |why, accounts| Ok(AgentReading::Refused(refusal(why, accounts)));
            let none = AgentRefused::Conversation;
            if !current(tx, mark)? {
                return refused(none, Vec::new());
            }
            let sql = format!(
                "SELECT account_id, {OUT_OF_REACH}, category_id FROM threads WHERE id = ?1"
            );
            let found = first(tx, &sql, params![thread], |row| {
                Ok((
                    row.get::<_, AccountId>(0)?,
                    row.get::<_, bool>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            })?;
            let Some((account, out_of_reach, category)) = found else {
                return refused(none, Vec::new());
            };
            if level(tx, id, &account)? < AgentLevel::Read {
                return refused(none, Vec::new());
            }
            if out_of_reach {
                return refused(none, vec![account]);
            }
            let Some(read) = detail(tx, thread)? else {
                return refused(none, vec![account]);
            };
            let shows = |message: MessageId| read.messages.iter().any(|shown| shown.id == message);
            if from_message.is_some_and(|message| !shows(message)) {
                return refused(none, vec![account]);
            }
            if let Some(stop) = limits::count(tx, id, AgentTool::Read, 1, now)? {
                return refused(AgentRefused::Stopped(stop), vec![account]);
            }
            let entry = NewAgentLogEntry {
                account_id: account,
                threads: vec![thread],
                ..NewAgentLogEntry::default()
            };
            let call = log::write(tx, id, AgentTool::Read, now, &[entry])?;
            let category = match &category {
                Some(id) => category_name(tx, id)?,
                None => None,
            };
            Ok(AgentReading::Read(Box::new(AgentConversation {
                call,
                thread: read,
                category,
            })))
        })
    }
}
