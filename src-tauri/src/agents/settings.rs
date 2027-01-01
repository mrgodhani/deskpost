//! What the settings ask about agents: the switch, the agents with their
//! access, and the list of what they did. The commands in `commands.rs` are
//! thin over these, so the tests run them without a window.
//!
//! Nothing here gives an agent's key out but the two functions that make
//! one, each once.

use std::path::Path;

use deskpost_core::model::{
    AddedAgent, AgentHandedOver, AgentId, AgentKey, AgentLevel, AgentLogEntry, AgentRefused,
    AgentStatus, AgentTool, AgentUndo, AgentUndoOutcome, AgentsState, AppError,
};

use super::listener::not_offered;
use crate::state::{Core, Event, now};
use crate::{sync, updates};

/// How many entries of what agents did one call returns.
pub(crate) const LOG_PAGE: u32 = 50;

/// The helper's file, beside the app in both packages that have it.
#[cfg(not(windows))]
const HELPER: &str = "deskpost-mcp";
#[cfg(windows)]
const HELPER: &str = "deskpost-mcp.exe";

/// The helper that came with this app, if it is where the package puts it:
/// beside the app itself. A path that is no text cannot be put in a command.
pub(crate) fn helper_beside(program: &Path) -> Option<String> {
    let helper = program.parent()?.join(HELPER);
    helper
        .is_file()
        .then(|| helper.to_str().map(str::to_owned))
        .flatten()
}

type Answer<T> = Result<T, AppError>;

fn total(counts: impl Iterator<Item = u32>) -> u32 {
    counts.fold(0, u32::saturating_add)
}

impl Core {
    pub fn agents_state(&self) -> Answer<AgentsState> {
        let offered = self.offers_agents();
        Ok(AgentsState {
            offered,
            allowed: self.store.agents_allowed()?,
            helper: offered
                .then(|| helper_beside(&updates::program()))
                .flatten(),
            refused: listening::refused_without_key(self),
            listening: self.listens_for_agents(),
            not_listening: self.why_no_agent_connects()?,
            news: self.store.agent_news()?,
            wait_for_review: self.store.agents_wait_for_review()?,
        })
    }

    /// The switch "Allow agents to connect". On, something listens from now
    /// on; off, every connection ends at once and the next call of any agent
    /// finds nothing. A package that does not offer agent access refuses to
    /// turn it on. While agents are kept out, as before the background work
    /// starts, for the install of an update and for closing, the switch is
    /// stored and nothing listens: whatever lets them in again reads it.
    ///
    /// Storing the switch and making the listener follow it are one step:
    /// the command runs on any thread, and two uses of the switch at once
    /// would otherwise leave it stored one way with the listener the other.
    pub fn allow_agents(&self, allowed: bool) -> Answer<()> {
        if allowed && !self.offers_agents() {
            return Err(not_offered());
        }
        let _one = self.switching();
        self.store.allow_agents(allowed)?;
        if !allowed {
            self.turn_agents_away();
            return Ok(());
        }
        self.open_to_agents().inspect_err(|_| {
            // Nothing listens, so the switch must not say that agents can
            // connect. If this fails too, the next start says why.
            let _ = self.store.allow_agents(false);
        })
    }

    /// The agents in the order they were added, each with whether it is in
    /// use now, whether a limit holds its changes back, and whether all of
    /// its work waits for the user's look at the list.
    pub fn agents(&self) -> Answer<Vec<AgentStatus>> {
        let now = now();
        let work_stopped = self.store.agents_wait_for_review()?;
        let agents = self.store.agents()?.into_iter();
        let status = agents.map(|agent| {
            // For the largest change of one call: an agent is refused short
            // of a limit when its call would pass it.
            let stop = self.store.agent_changes_stop(agent.id, now)?;
            Ok(AgentStatus {
                in_use: listening::in_use(self, agent.id),
                changes_stopped: stop,
                work_stopped,
                agent,
            })
        });
        status.collect()
    }

    /// Adds an agent without access to any account. Its key is in this
    /// answer and is never given out again.
    pub fn add_agent(&self, name: &str) -> Answer<AddedAgent> {
        self.store.add_agent(name, now())
    }

    /// Paused, an agent keeps its levels. Its connections end at once and
    /// its calls are refused.
    pub fn pause_agent(&self, id: AgentId, paused: bool) -> Answer<()> {
        self.store.pause_agent(id, paused)?;
        if paused {
            listening::sends_away(self, id);
        }
        Ok(())
    }

    /// Ends the agent's key and its connections at once, and gives it another
    /// key, which is in this answer and is never given out again.
    pub fn renew_agent_key(&self, id: AgentId) -> Answer<AgentKey> {
        let key = self.store.renew_agent_key(id)?;
        listening::sends_away(self, id);
        Ok(key)
    }

    /// Ends the agent's key, connections and access. Its drafts stay, and so
    /// does what it did, under the name it had.
    pub fn remove_agent(&self, id: AgentId) -> Answer<()> {
        self.store.remove_agent(id)?;
        listening::sends_away(self, id);
        Ok(())
    }

    /// What an agent may do in an account, from its next call on. `consent`
    /// says that the user was asked and agreed, for this agent and this
    /// account; the first level there is refused without it.
    pub fn set_agent_level(
        &self,
        id: AgentId,
        account_id: &str,
        level: AgentLevel,
        consent: bool,
    ) -> Answer<()> {
        self.store
            .set_agent_level(id, account_id, level, consent, now())
    }

    /// A page of what agents did, newest first: the first page, or the
    /// entries older than `before`. Asking for the first page is the user's
    /// visit to the list: an agent that changed as much as is allowed between
    /// two visits may change mail again.
    pub fn agent_log(&self, before: Option<i64>) -> Answer<Vec<AgentLogEntry>> {
        if before.is_none() {
            self.store.agents_reviewed()?;
        }
        self.store.agent_log(before, LOG_PAGE)
    }

    /// Empties the list for all agents. Nothing is undone by it, and nothing
    /// in it can be undone afterwards. The limits count on.
    pub fn clear_agent_log(&self) -> Answer<()> {
        self.store.clear_agent_log()
    }

    /// The user's own Undo of a change an agent made, by the id of its call.
    /// It asks nothing of the agent: its level now, whether it is paused or
    /// gone, and whether agents are allowed at all make no difference. Then
    /// what the window's own undo does: sync takes the reverse to the server,
    /// and the window loads the mail again.
    pub fn undo_agent_change(&self, change: i64) -> Answer<AgentUndoOutcome> {
        let undone = self.store.undo_agent_change(change, now())?;
        let refused = match undone {
            AgentUndo::PutBack { .. } => {
                sync::nudge(self, None, false);
                self.emit(Event::MailChanged);
                None
            }
            AgentUndo::Refused(refusal) => Some(refusal.why),
        };
        // What the list says of the change now, with what the agent put
        // back itself.
        let entries = self.store.agent_log_call(change)?;
        let size = |entry: &AgentLogEntry| u32::try_from(entry.threads.len()).unwrap_or(u32::MAX);
        let of = total(entries.iter().map(size));
        let back = entries.iter().filter_map(|entry| entry.undone.as_ref());
        let count = total(back.map(|undone| undone.count));
        match refused {
            None => Ok(AgentUndoOutcome::Undone { count, of }),
            Some(AgentRefused::TooOld) => Ok(AgentUndoOutcome::TooOld),
            // Asked twice, as from a list that was not loaded again, or the
            // agent put some of it back and the rest has changed since.
            Some(AgentRefused::NothingToPutBack) if count > 0 => {
                Ok(AgentUndoOutcome::Undone { count, of })
            }
            // The store keeps it as settled, so the list says the same when
            // it is loaded again.
            Some(AgentRefused::NothingToPutBack) => Ok(AgentUndoOutcome::Changed),
            Some(_) => Err(AppError::new(
                "agent_change",
                "This change is no longer in the list, so it cannot be undone from here. Nothing was changed.",
            )),
        }
    }

    /// What the read of a listed entry handed over, built again from the
    /// mail as it is now: the whole conversation, with how many of its
    /// messages that read handed over. Only a read whose answer left has
    /// something to show. One that was listed and then refused, or whose
    /// answer could not be listed, handed nothing over.
    pub fn agent_handed_over(&self, entry: i64) -> Answer<AgentHandedOver> {
        // The newest entry that is not newer than this one.
        let found = self.store.agent_log(entry.checked_add(1), 1)?;
        let read = found
            .into_iter()
            .find(|found| found.id == entry && found.tool == AgentTool::Read)
            .filter(|found| found.refusal.is_none());
        let shown = read.and_then(|read| {
            let thread = read.threads.into_iter().next()?;
            Some((thread, read.returned?))
        });
        let Some((thread, given)) = shown else {
            return Err(AppError::new(
                "agent_entry",
                "Only a read that is still in the list can be shown again. Load the list again.",
            ));
        };
        let thread = self.store.thread(thread.thread_id).map_err(|error| {
            if error.code == "not_found" {
                AppError::new(
                    "agent_mail_gone",
                    "This conversation is no longer in Deskpost, so what was handed over cannot be shown again.",
                )
            } else {
                error
            }
        })?;
        let categories = self.store.categories()?;
        let category = thread.summary.category_id.as_ref().and_then(|id| {
            let found = categories.into_iter().find(|category| category.id == *id);
            found.map(|category| category.name)
        });
        listening::handed_over(&thread, category.as_deref(), given)
    }
}

/// What only a system knows on which something listens for agents.
#[cfg(any(unix, test))]
mod listening {
    use deskpost_core::model::{AgentHandedOver, AgentId, AppError, ThreadDetail};

    use crate::agents::tools::read;
    use crate::state::Core;

    pub(super) fn in_use(core: &Core, id: AgentId) -> bool {
        core.gate.in_use(id)
    }

    pub(super) fn sends_away(core: &Core, id: AgentId) {
        core.gate.sends_away(id);
    }

    pub(super) fn refused_without_key(core: &Core) -> u32 {
        core.gate.refused_without_key()
    }

    pub(super) fn handed_over(
        thread: &ThreadDetail,
        category: Option<&str>,
        given: u32,
    ) -> Result<AgentHandedOver, AppError> {
        Ok(read::handed_over(thread, category, given))
    }
}

/// Nothing listens on Windows yet: no agent is ever in use or refused there,
/// and none has read anything that could be shown.
#[cfg(not(any(unix, test)))]
mod listening {
    use deskpost_core::model::{AgentHandedOver, AgentId, AppError, ThreadDetail};

    use crate::agents::listener::not_offered;
    use crate::state::Core;

    pub(super) fn in_use(_: &Core, _: AgentId) -> bool {
        false
    }

    pub(super) fn sends_away(_: &Core, _: AgentId) {}

    pub(super) fn refused_without_key(_: &Core) -> u32 {
        0
    }

    pub(super) fn handed_over(
        _: &ThreadDetail,
        _: Option<&str>,
        _: u32,
    ) -> Result<AgentHandedOver, AppError> {
        Err(not_offered())
    }
}
