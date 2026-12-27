-- Whether the people this message is addressed to have been counted as people
-- the user wrote to. Only a copy in the Sent folder counts: the From line of
-- mail found anywhere else is the sender's claim. A message can reach Sent
-- after it was first stored, and must still be counted once.
ALTER TABLE messages ADD COLUMN counted_sent INTEGER NOT NULL DEFAULT 0;
-- Until now, every message from the user's own address was counted when stored.
UPDATE messages SET counted_sent = from_self;
