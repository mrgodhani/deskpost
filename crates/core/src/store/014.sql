-- Whether an agent gets this message with a detail replaced: a card number, a
-- date of birth and the like, in its subject, its people, the names of its
-- files or its text. Noted with whether its conversation lets someone in, and
-- emptied with that note. An agent's words find a message only where this is
-- 0, since the index of words holds the mail as it came, and words that
-- match would spell out a replaced detail piece by piece.
ALTER TABLE messages ADD COLUMN has_replaced INTEGER;

-- The notes of before say nothing of this, so every conversation is looked
-- at again. Until then no agent finds it.
UPDATE threads SET lets_someone_in = NULL WHERE lets_someone_in IS NOT NULL;
