//! Which mail a move takes, and so what can be done with a thread. The actions
//! and the lists both ask here, so that nothing is offered that does nothing.

use rusqlite::Connection;

use super::{ARCHIVE, INBOX, JUNK, OTHER, SENT, TRASH, collect};
use crate::error::Result;
use crate::model::{Address, ThreadCan, ThreadId};
use crate::text::email_key;

/// Where the messages of a thread are, taken together.
#[derive(Debug, Clone, Copy)]
pub(super) struct Whereabouts {
    pub in_inbox: bool,
    pub in_trash: bool,
    pub in_junk: bool,
}

impl Whereabouts {
    /// The roles of the folders that a move to `target` takes a message out of.
    /// One that is in none of them stays where it is. `sent` is a message that
    /// is the user's own or in Sent.
    pub fn takes_from(self, sent: bool, target: i64) -> i64 {
        match target {
            ARCHIVE if self.in_inbox => INBOX,
            ARCHIVE => TRASH | JUNK,
            TRASH => INBOX | ARCHIVE | SENT | JUNK | OTHER,
            // The user's own replies are not junk.
            JUNK if sent => 0,
            JUNK => INBOX | ARCHIVE | TRASH | OTHER,
            _ if self.in_trash || self.in_junk => TRASH | JUNK,
            _ if self.in_inbox || sent => 0,
            _ => ARCHIVE | OTHER,
        }
    }
}

/// Written by the user and not addressed to themselves. `to` is a stored list
/// of recipients.
pub(super) fn is_own(from_self: bool, to: &str, account_key: &str) -> Result<bool> {
    if !from_self {
        return Ok(false);
    }
    let to: Vec<Address> = serde_json::from_str(to)?;
    Ok(!to.iter().any(|to| email_key(&to.email) == account_key))
}

/// What would change something if it were done to this thread alone.
pub(super) fn can(
    connection: &Connection,
    thread: ThreadId,
    at: Whereabouts,
    snoozed: bool,
) -> Result<ThreadCan> {
    // The recipients matter only for what the user wrote.
    let mail: Vec<(i64, bool)> = collect(
        connection,
        "SELECT (SELECT SUM(DISTINCT f.role) FROM placements p JOIN folders f ON f.id = p.folder_id
                 WHERE p.message_id = m.id),
                CASE WHEN m.from_self THEN m.recipients_to END,
                CASE WHEN m.from_self THEN (SELECT email FROM accounts WHERE id = m.account_id) END
         FROM messages m WHERE m.thread_id = ?1 AND m.missing_since IS NULL",
        [thread],
        |row| {
            let roles = row.get::<_, Option<i64>>(0)?.unwrap_or(0);
            let own = match (
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
            ) {
                (Some(to), Some(email)) => is_own(true, &to, &email_key(&email))?,
                _ => false,
            };
            Ok((roles, own || roles & SENT != 0))
        },
    )?;
    let takes = |target: i64| {
        mail.iter()
            .any(|(roles, sent)| roles & at.takes_from(*sent, target) != 0)
    };
    Ok(ThreadCan {
        archive: takes(ARCHIVE),
        // It also ends a snooze, wherever the mail is.
        move_to_inbox: snoozed || takes(INBOX),
        junk: takes(JUNK),
        snooze: at.in_inbox,
    })
}
