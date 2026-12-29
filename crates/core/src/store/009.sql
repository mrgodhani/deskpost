-- Agent access: AI programs on this computer that the user added.

-- One row. Agents may connect only while `allowed` is set, which it is not in a
-- new mailbox. `mark` is part of every id an agent is given, so that an id from
-- before "Erase everything" or "Start over" is refused: both make this row anew.
CREATE TABLE agent_access (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  allowed INTEGER NOT NULL DEFAULT 0,
  mark BLOB NOT NULL
);
INSERT INTO agent_access (id, allowed, mark) VALUES (1, 0, randomblob(16));

-- `key_hash` is the SHA-256 of the agent's key. The key itself is never stored.
-- A number is never given to a second agent, as what an agent did is kept under it.
CREATE TABLE agents (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL,
  key_hash BLOB NOT NULL UNIQUE,
  paused INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  last_used_at INTEGER
);

-- A row is there once the user agreed to this agent in this account, and stays
-- when the level goes back to 'none'. Without a row the agent has no access.
CREATE TABLE agent_accounts (
  agent_id INTEGER NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  level TEXT NOT NULL CHECK (level IN ('none', 'read', 'organise', 'draft')),
  consented_at INTEGER NOT NULL,
  PRIMARY KEY (agent_id, account_id)
) WITHOUT ROWID;
CREATE INDEX agent_accounts_account ON agent_accounts(account_id);
