-- Drafts that an agent wrote.

-- The agent's name as it was then, for the composer and the drafts list. It
-- stays when the agent is removed, until the draft is sent or deleted.
ALTER TABLE drafts ADD COLUMN agent_name TEXT;

-- The agent that may still change the draft, by its number. There is no
-- reference to `agents`, as the draft stays when the agent goes, and a number
-- is never given to a second agent.
ALTER TABLE drafts ADD COLUMN agent_id INTEGER;

-- Goes up with every save. An agent may change its draft only while this is
-- the number it was last given.
ALTER TABLE drafts ADD COLUMN version INTEGER NOT NULL DEFAULT 1;

-- When the user first had the draft in the composer. From then on it is the
-- user's, and no agent changes it. The user's own drafts have it from the start.
ALTER TABLE drafts ADD COLUMN opened_at INTEGER;
UPDATE drafts SET opened_at = updated_at;
