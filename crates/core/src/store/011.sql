-- Whether a conversation lets someone in: whether it holds a sign-in code or
-- link, a password reset, a password or a key. Empty until the conversation was
-- looked at. An agent's search finds only conversations where this is 0.
ALTER TABLE threads ADD COLUMN lets_someone_in INTEGER;

-- The messages the conversation shows, as a list of their ids in order. When it
-- changes, what was noted above is about other mail and is emptied again.
ALTER TABLE threads ADD COLUMN shown_messages TEXT NOT NULL DEFAULT '[]';
UPDATE threads SET shown_messages = (
  SELECT json_group_array(m.id ORDER BY m.id) FROM messages m
  WHERE m.thread_id = threads.id AND m.missing_since IS NULL AND EXISTS (
    SELECT 1 FROM placements p JOIN folders f ON f.id = p.folder_id
    WHERE p.message_id = m.id AND f.role <> 8));
