-- Every account signs in with a password. One that signed in through the
-- browser goes with its local mail: its token must never be sent as a password.
DELETE FROM accounts WHERE auth = 'oauth';
ALTER TABLE accounts DROP COLUMN auth;
-- The app no longer knows this provider. An account with a password stays.
UPDATE accounts SET provider = 'custom' WHERE provider = 'outlook';
-- The client IDs that browser sign-in needed.
DELETE FROM kv WHERE key GLOB 'oauth_client:*';
