-- Whether a conversation lets someone in: whether it holds a sign-in code or
-- link, a password reset, a password or a key. Empty until the conversation was
-- looked at. An agent's search finds only conversations where this is 0.
ALTER TABLE threads ADD COLUMN lets_someone_in INTEGER;
