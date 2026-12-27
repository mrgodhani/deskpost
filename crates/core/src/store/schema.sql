CREATE TABLE accounts (
  id TEXT PRIMARY KEY,
  provider TEXT NOT NULL,
  email TEXT NOT NULL,
  display_name TEXT NOT NULL,
  username TEXT NOT NULL,
  auth TEXT NOT NULL,
  imap TEXT NOT NULL,
  smtp TEXT NOT NULL,
  signature TEXT NOT NULL,
  ai_auto_sort INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL
);

-- `role` is one bit, so the roles of a message combine into one number.
-- A placeholder stands in for a folder the server has not reported yet.
CREATE TABLE folders (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  role INTEGER NOT NULL,
  uid_validity INTEGER NOT NULL DEFAULT 0,
  last_uid INTEGER NOT NULL DEFAULT 0,
  placeholder INTEGER NOT NULL DEFAULT 0,
  UNIQUE (account_id, name)
);

CREATE TABLE categories (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  color TEXT NOT NULL,
  description TEXT NOT NULL,
  position INTEGER NOT NULL
);

CREATE TABLE rules (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  field TEXT NOT NULL,
  op TEXT NOT NULL,
  value TEXT NOT NULL,
  category_id TEXT NOT NULL REFERENCES categories(id) ON DELETE CASCADE,
  enabled INTEGER NOT NULL,
  position INTEGER NOT NULL
);

-- Everything after account_id is derived from the messages and their
-- placements, except the category, its reason and the snooze.
CREATE TABLE threads (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  subject TEXT NOT NULL DEFAULT '',
  participants TEXT NOT NULL DEFAULT '[]',
  snippet TEXT NOT NULL DEFAULT '',
  last_date INTEGER NOT NULL DEFAULT 0,
  message_count INTEGER NOT NULL DEFAULT 0,
  unread INTEGER NOT NULL DEFAULT 0,
  favourite INTEGER NOT NULL DEFAULT 0,
  has_attachments INTEGER NOT NULL DEFAULT 0,
  in_inbox INTEGER NOT NULL DEFAULT 0,
  in_archive INTEGER NOT NULL DEFAULT 0,
  in_sent INTEGER NOT NULL DEFAULT 0,
  in_trash INTEGER NOT NULL DEFAULT 0,
  in_junk INTEGER NOT NULL DEFAULT 0,
  live INTEGER NOT NULL DEFAULT 0,
  category_id TEXT REFERENCES categories(id) ON DELETE SET NULL,
  reason_source TEXT,
  reason_text TEXT,
  reason_rule_id INTEGER,
  snoozed_until INTEGER
);
CREATE INDEX threads_account ON threads(account_id);
CREATE INDEX threads_inbox ON threads(last_date DESC, id DESC, account_id, category_id, snoozed_until) WHERE in_inbox = 1;
CREATE INDEX threads_inbox_account ON threads(account_id, last_date DESC, id DESC, category_id, snoozed_until) WHERE in_inbox = 1;
CREATE INDEX threads_inbox_category ON threads(category_id, last_date DESC, id DESC, account_id, snoozed_until) WHERE in_inbox = 1;
CREATE INDEX threads_unread ON threads(category_id, account_id, snoozed_until) WHERE in_inbox = 1 AND unread = 1;
CREATE INDEX threads_unread_list ON threads(last_date DESC, id DESC, account_id, category_id, snoozed_until) WHERE in_inbox = 1 AND unread = 1;
CREATE INDEX threads_favourite ON threads(last_date DESC, id DESC, account_id, live) WHERE favourite = 1;
CREATE INDEX threads_snoozed ON threads(last_date DESC, id DESC, account_id, snoozed_until) WHERE in_inbox = 1 AND snoozed_until IS NOT NULL;
CREATE INDEX threads_sent ON threads(last_date DESC, id DESC, account_id) WHERE in_sent = 1;
CREATE INDEX threads_archive ON threads(last_date DESC, id DESC, account_id) WHERE in_archive = 1;
CREATE INDEX threads_trash ON threads(last_date DESC, id DESC, account_id) WHERE in_trash = 1;
CREATE INDEX threads_junk ON threads(last_date DESC, id DESC, account_id) WHERE in_junk = 1;
CREATE INDEX threads_live ON threads(last_date DESC, id DESC, account_id) WHERE live = 1;

-- `missing_since` marks a message that is in no folder. It may be on its way
-- to another folder, so it is hidden first and deleted a week later. 0 means
-- the clock has not started.
CREATE TABLE messages (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
  match_key TEXT NOT NULL,
  message_id TEXT,
  in_reply_to TEXT,
  refs TEXT NOT NULL,
  from_name TEXT,
  from_email TEXT NOT NULL,
  from_key TEXT NOT NULL,
  from_self INTEGER NOT NULL,
  recipients_to TEXT NOT NULL,
  recipients_cc TEXT NOT NULL,
  subject TEXT NOT NULL,
  date INTEGER NOT NULL,
  snippet TEXT NOT NULL,
  seen INTEGER NOT NULL,
  flagged INTEGER NOT NULL,
  has_html INTEGER NOT NULL,
  has_attachments INTEGER NOT NULL,
  list_id TEXT,
  list_unsubscribe TEXT,
  list_unsubscribe_post INTEGER NOT NULL,
  missing_since INTEGER,
  UNIQUE (account_id, match_key)
);
CREATE INDEX messages_thread ON messages(thread_id, date);
CREATE INDEX messages_from ON messages(from_key);
CREATE INDEX messages_missing ON messages(missing_since) WHERE missing_since IS NOT NULL;

-- Kept apart so that lists never read past whole message bodies.
CREATE TABLE bodies (
  message_id INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
  sender TEXT NOT NULL,
  recipients TEXT NOT NULL,
  text TEXT NOT NULL,
  html TEXT
);

CREATE TABLE message_refs (
  account_id TEXT NOT NULL,
  ref_key TEXT NOT NULL,
  message_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  PRIMARY KEY (account_id, ref_key, message_id)
) WITHOUT ROWID;
CREATE INDEX message_refs_message ON message_refs(message_id);

-- Where a message sits on the server. A missing UID means the folder is known
-- but the server has not told us the UID yet, as after a move.
CREATE TABLE placements (
  id INTEGER PRIMARY KEY,
  message_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  folder_id INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
  uid INTEGER,
  UNIQUE (folder_id, uid)
);
CREATE INDEX placements_message ON placements(message_id, folder_id, uid);

CREATE TABLE attachments (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  message_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  filename TEXT NOT NULL,
  mime_type TEXT NOT NULL,
  size INTEGER NOT NULL,
  content_id TEXT,
  inline INTEGER NOT NULL,
  data BLOB NOT NULL
);
CREATE INDEX attachments_message ON attachments(message_id);

CREATE VIRTUAL TABLE message_fts USING fts5(
  subject, sender, recipients, body,
  content = '', tokenize = "unicode61 remove_diacritics 2", prefix = '2 3'
);
-- Deleted mail must not leave its words behind in the index.
INSERT INTO message_fts(message_fts, rank) VALUES ('secure-delete', 1);

CREATE TRIGGER messages_unindex BEFORE DELETE ON messages BEGIN
  INSERT INTO message_fts(message_fts, rowid, subject, sender, recipients, body)
  SELECT 'delete', OLD.id, OLD.subject, b.sender, b.recipients, b.text
  FROM bodies b WHERE b.message_id = OLD.id;
END;

CREATE TABLE correspondents (
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  email TEXT NOT NULL,
  name TEXT,
  sent_count INTEGER NOT NULL DEFAULT 0,
  received_count INTEGER NOT NULL DEFAULT 0,
  bulk INTEGER NOT NULL DEFAULT 0,
  last_date INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (email, account_id)
) WITHOUT ROWID;

-- `issued` means the change was handed to the sync engine, so it may already
-- have reached the server.
CREATE TABLE remote_ops (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  folder_id INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
  uid INTEGER,
  message_key TEXT NOT NULL,
  kind TEXT NOT NULL,
  target_role INTEGER,
  value INTEGER,
  created_at INTEGER NOT NULL,
  due_at INTEGER NOT NULL,
  attempts INTEGER NOT NULL DEFAULT 0,
  issued INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX remote_ops_message ON remote_ops(account_id, message_key, id);
CREATE INDEX remote_ops_folder ON remote_ops(folder_id, uid);

CREATE TABLE undo_log (
  token TEXT PRIMARY KEY,
  created_at INTEGER NOT NULL,
  state TEXT NOT NULL
);
-- A later change to the same part of a thread removes its row here, so an old
-- undo can never overwrite newer work.
CREATE TABLE undo_threads (
  thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
  aspect TEXT NOT NULL,
  token TEXT NOT NULL REFERENCES undo_log(token) ON DELETE CASCADE,
  PRIMARY KEY (thread_id, aspect, token)
) WITHOUT ROWID;
CREATE INDEX undo_threads_token ON undo_threads(token);

CREATE TABLE drafts (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  source_message_id INTEGER REFERENCES messages(id) ON DELETE SET NULL,
  updated_at INTEGER NOT NULL,
  content TEXT NOT NULL
);
CREATE INDEX drafts_account ON drafts(account_id);
CREATE INDEX drafts_source ON drafts(source_message_id);

CREATE TABLE outbox (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  send_at INTEGER NOT NULL,
  status TEXT NOT NULL,
  error TEXT,
  draft TEXT NOT NULL
);
CREATE INDEX outbox_due ON outbox(status, send_at);

CREATE TABLE settings (id INTEGER PRIMARY KEY CHECK (id = 1), content TEXT NOT NULL);
CREATE TABLE ai_settings (provider TEXT PRIMARY KEY, content TEXT NOT NULL);
CREATE TABLE kv (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE ai_log (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  at INTEGER NOT NULL,
  provider TEXT NOT NULL,
  model TEXT NOT NULL,
  task TEXT NOT NULL,
  thread_subject TEXT NOT NULL,
  automatic INTEGER NOT NULL,
  payload TEXT NOT NULL,
  input_tokens INTEGER,
  output_tokens INTEGER,
  ok INTEGER NOT NULL,
  error TEXT
);

INSERT INTO categories (id, name, color, description, position) VALUES
  ('clients', 'Clients', 'violet', 'Conversations with clients, customers and other people you work for.', 0),
  ('money', 'Money', 'green', 'Invoices, receipts, statements, refunds and anything about a payment.', 1),
  ('travel', 'Travel', 'teal', 'Flights, trains, hotels and other bookings, with their changes and reminders.', 2),
  ('personal', 'Personal', 'rose', 'Messages from friends, family and other people you know outside work.', 3),
  ('newsletters', 'Newsletters', 'amber', 'Newsletters, digests, offers and other mail sent to a list of subscribers.', 4),
  ('updates', 'Updates', 'slate', 'Automatic notices such as deliveries, security alerts and account changes.', 5);
