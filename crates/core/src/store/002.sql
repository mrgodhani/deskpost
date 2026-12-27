-- Where the sender wants answers to go, when that is not the From address.
ALTER TABLE messages ADD COLUMN reply_to TEXT NOT NULL DEFAULT '[]';

-- Automatic sorting is agreed to for one provider, not for whichever is ready.
-- An opt-in that did not record the provider has to be given again.
ALTER TABLE accounts ADD COLUMN ai_auto_sort_provider TEXT;
UPDATE accounts SET ai_auto_sort = 0;

-- The log holds mail, so it goes when its account does.
ALTER TABLE ai_log ADD COLUMN account_id TEXT REFERENCES accounts(id) ON DELETE CASCADE;
UPDATE ai_log SET account_id = (SELECT id FROM accounts) WHERE (SELECT COUNT(*) FROM accounts) = 1;
CREATE INDEX ai_log_account ON ai_log(account_id);
