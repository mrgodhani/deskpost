-- Finds the conversations that were not looked at yet without reading the
-- others: after the first pass there are few, and they are asked for after
-- every change to the mail.
CREATE INDEX threads_not_looked_at ON threads(id)
  WHERE lets_someone_in IS NULL AND shown_messages <> '[]';
