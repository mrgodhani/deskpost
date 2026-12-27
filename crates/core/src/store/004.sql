-- How far each folder has been read. These were loose entries in kv, which
-- outlived their account. A reading that was cut off starts again.
ALTER TABLE folders ADD COLUMN first_uid INTEGER NOT NULL DEFAULT 0;
-- For how many days back the folder has been read. NULL until that is done once.
ALTER TABLE folders ADD COLUMN days_read INTEGER;
-- An unfinished reading: the days it covers, and the last UID it reached.
ALTER TABLE folders ADD COLUMN window_days INTEGER;
ALTER TABLE folders ADD COLUMN window_uid INTEGER NOT NULL DEFAULT 0;

UPDATE folders SET first_uid = COALESCE(
  (SELECT CAST(value AS INTEGER) FROM kv WHERE key = 'first_uid:' || account_id || ':' || name), 0);
-- Without a UID it is unknown whether the folder was empty, so it is read again.
UPDATE folders SET days_read =
  (SELECT CAST(value AS INTEGER) FROM kv WHERE key = 'days:' || account_id || ':' || name)
  WHERE last_uid > 0;
DELETE FROM kv WHERE key GLOB 'first_uid:*' OR key GLOB 'days:*' OR key GLOB 'progress:*';
