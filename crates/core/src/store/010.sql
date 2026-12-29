-- What agents did, for the user to read, and how much each did, for the limits.

-- One entry per account that a call touched. Only a refusal may have no
-- account: one of a call that names no account the agent may use. The entries
-- of one call share `call_id`, the id of its first entry. The agent is kept by its number and by
-- the name it had, so an entry can be read after the agent was removed.
-- `returned` and `replaced` are empty until the answer is ready to leave.
-- `times` is above 1 for refusals of one kind, which share an entry for 10 minutes.
-- `undone_count` is how many conversations of a change were put back so far, and
-- `undone_by_agent` how many of those by the agent, whose name is then in
-- `undone_by`. `undone_at` is empty while something of the change can be put back.
CREATE TABLE agent_log (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  call_id INTEGER NOT NULL,
  at INTEGER NOT NULL,
  agent_id INTEGER NOT NULL,
  agent_name TEXT NOT NULL,
  account_id TEXT REFERENCES accounts(id) ON DELETE CASCADE,
  tool TEXT NOT NULL
    CHECK (tool IN ('search', 'read', 'change', 'undo', 'write_draft', 'change_draft')),
  query TEXT,
  filters TEXT,
  returned INTEGER,
  replaced INTEGER,
  change TEXT,
  undo_token TEXT,
  undone_at INTEGER,
  undone_by TEXT,
  undone_count INTEGER,
  undone_by_agent INTEGER,
  refusal TEXT,
  times INTEGER NOT NULL DEFAULT 1,
  CHECK (account_id IS NOT NULL OR refusal IS NOT NULL)
);
CREATE INDEX agent_log_account ON agent_log(account_id);
CREATE INDEX agent_log_call ON agent_log(call_id);
CREATE INDEX agent_log_refusals ON agent_log(agent_id, at) WHERE refusal IS NOT NULL;
CREATE INDEX agent_log_undo ON agent_log(undo_token) WHERE undo_token IS NOT NULL;

-- The conversations of an entry, with the subject each had then. A conversation
-- that was deleted since stays listed, so there is no reference to `threads`.
CREATE TABLE agent_log_threads (
  entry_id INTEGER NOT NULL REFERENCES agent_log(id) ON DELETE CASCADE,
  position INTEGER NOT NULL,
  thread_id INTEGER NOT NULL,
  subject TEXT NOT NULL,
  PRIMARY KEY (entry_id, position)
) WITHOUT ROWID;

-- What counts towards a limit over 10 minutes: one row per accepted call. Kept
-- apart from the log, so that clearing the list does not reset a limit.
CREATE TABLE agent_counts (
  id INTEGER PRIMARY KEY,
  agent_id INTEGER NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK (kind IN ('search', 'read', 'change', 'draft')),
  at INTEGER NOT NULL,
  amount INTEGER NOT NULL CHECK (amount > 0)
);
CREATE INDEX agent_counts_agent ON agent_counts(agent_id, kind, at);

-- How many conversations an agent changed since the user last opened the list
-- of what agents did.
CREATE TABLE agent_reviews (
  agent_id INTEGER PRIMARY KEY REFERENCES agents(id) ON DELETE CASCADE,
  changed INTEGER NOT NULL
);
