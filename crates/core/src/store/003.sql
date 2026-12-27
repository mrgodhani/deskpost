-- When the server stopped listing a folder. Its mail is kept for a while, as
-- one incomplete answer must not empty it here.
ALTER TABLE folders ADD COLUMN gone_since INTEGER;
