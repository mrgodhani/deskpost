# Architecture

Sortwren is a Tauri 2 desktop app. Mail stays in an encrypted SQLite file on the user's computer. The interface makes no network requests of its own; everything goes through Rust.

| Part | Responsibility | May use the network |
|---|---|---|
| `crates/core` | Data model, SQLite store, search, local sorting rules, undo, HTML sanitising | No |
| `crates/mail` | Provider presets, IMAP, SMTP, message parsing and building, one-click unsubscribe, remote images | Mail servers, and the addresses in a message for one-click unsubscribe and remote images |
| `crates/ai` | Request building, redaction, cost estimates, OpenAI, Anthropic, Gemini and OpenRouter | The chosen AI provider only |
| `src-tauri` | Commands, credential store, background sync, outbox, AI consent gate | Through the crates above |
| `src` | Vue interface | No |

`crates/core/src/model.rs` is the shared contract. `src/lib/types.ts` mirrors it.

## Rules that must hold

1. Secrets live only in the operating system's credential store and in `Secret` values in memory. The one exception is the snap, which keeps them in a file encrypted with a secret from the system (see "Secrets in the snap"). Never in SQLite, logs, errors or command results. The key to the database is one of them. Mail is never written to disk unencrypted, also not for a moment, and there is no way to switch that off.
2. Email HTML is stored raw, sanitised on every read, and served from the `mailview` protocol with its own strict Content-Security-Policy, inside `<iframe sandbox="allow-popups" referrerpolicy="no-referrer">`. Never add `allow-scripts` or `allow-same-origin`. Remote images are blocked by default. When the user loads them, Rust fetches them without cookies or a referrer, so the interface never contacts a sender's server.
3. AI requests are two steps: `ai_prepare` returns an `AiPreview` with a single-use token; `ai_run` sends exactly those bytes. Automatic sorting is the only exception. It needs an opt-in per account, which names one provider and never moves to another. Every request is in the AI log before it leaves, and `log_ai` refuses it in the same transaction if the opt-in or the confirmation of the provider's conditions has been withdrawn. A conversation that lets someone in (`lets_someone_in`: a sign-in code or link, a password reset, a password or a key) is left out of automatic sorting.
4. Every AI request carries the provider's privacy controls. They are constants, covered by tests, not settings. No provider gets mail before the user has confirmed its conditions, for each key anew. The conditions are in `crates/ai/src/describe.rs`. Sortwren cannot check them, so no text may say that it did, or that a provider will not train.
5. AI output is a suggestion. It never sends, deletes or moves mail, and AI calls get no tools.
6. Sorting precedence: the user's own choice, then rules in order, then built-in rules, then AI. Every result stores a reason.
7. Local changes apply at once and join a queue for the server. Undo cancels queued work, or queues the reverse if it ran or may have run.
8. TLS is always verified. `Loopback` relaxes the certificate check for localhost bridges only.
9. Libraries in the app have permissive licences: no copyleft, and no limits on use. `scripts/licences` stops at any other. It also makes the list of licences that About shows. A release build makes the list anew, and the interface build stops without a current one. See `docs/release.md`.

## The desktop shell

`Core` in `src-tauri/src/state.rs` does the work and knows nothing about windows, so tests run it with an in-memory store and credential store. `commands.rs` holds thin wrappers. A new command must be added in four places: `commands.rs`, the handler in `lib.rs`, `COMMANDS` in `build.rs`, and `capabilities/main.json`. The interface gets no other permissions apart from listening to events and dragging the window.

| Event | Payload | Meaning |
|---|---|---|
| `mail-changed`, `outbox-changed` | none | Load again |
| `sync-state` | `SyncState` | How one account's sync is going |
| `notice` | text | Background work failed. Shown as an error |
| `link-clicked` | address | A link in an email. Pages wait for confirmation; `mailto:` opens the composer |

- **Opening the mail** (`opening.rs`): the window comes first and calls `mail_open`. Until that has succeeded there is no `Core`, and every other command fails. The credential store may ask for a password, and the user has to see which app is asking. `opening.rs` also reads what the window shows first, so that damage in it is found where something can be done about it.
- **Damage** can be anywhere in the file, and one page that cannot be read makes SQLCipher refuse everything until the file is opened again. So the store notes it in an empty file, `mail.db.damaged`. When that is there, the next start reads the whole file. If it is damaged, the user can start over, or try again to open what can still be read. If it is not, a backup for example, the note goes. A part that the disk has lost, such as a bad sector, counts as damage too. A read that fails for another reason does not (`database_unread`): it can pass, as with a network drive, and starting over would set a sound mailbox aside. Trying again also reads the whole file once more, in case the reason has passed. Nothing is synced while the note is there, because storing new mail could make the rest unreadable. The same check happens when the window is loaded again. `Core` stays the same one then, and its store goes on with the other file.
- **The key** is 32 random bytes, saved as `database:` and the file's first 16 bytes in hexadecimal. Those bytes are random and not secret. So every file has a key of its own, a missing key can be told from a damaged file, and a throwaway folder never replaces the key to real mail. A new key is saved and read back before a file is encrypted with it.
- **Secrets in the snap** (`keyfile.rs`): a snap could reach the system's credential store only with a permission that opens every other app's passwords too. So Sortwren asks the desktop's Secret portal for one secret of its own and encrypts `passwords.keyring` with it, beside the mail database. `vault::in_snap` decides by the snap's name, never by what answers. There is no fallback in either direction, because a second place would make a key look lost. The portal is asked at each use and can wait for the user to unlock the keyring. If its secret does not fit the file, the file stays as it is and the user hears that the key is missing. Only starting over renames it, to `passwords.keyring.` and the time. Erasing deletes what was renamed.
- **Starting over** is offered when the key is missing or the file is damaged. `mail_start_over` tries to open the file once more and leaves it alone if it opens or only cannot be reached. Otherwise the file and its log are renamed, for example to `mail.db.2026-12-27-172005` and `mail.db.2026-12-27-172005-wal`, and never deleted. With its key back, a file opens again under its old name. To do that by hand, quit Sortwren, move `mail.db`, `mail.db-wal` and `mail.db-shm` out of the folder, and only then rename the old file, and its log if it has one. SQLite would take the log of another file for its own and ruin it.
- **Erasing** (`erasing.rs`): one transaction empties the database and notes the names of the passwords and keys that have to follow. Then everything moves to a new file with a new key, files that were set aside are deleted, and so are the noted secrets. Only a file that was set aside knows the names of the passwords saved with it, so they are read and noted before it is deleted. If it cannot be opened yet, it stays with its key. If the names are not known right away, the user is told then where to look and which entry to keep, because the next start has nobody to tell. An erasure that was cut off does not say it. A message that is going out meanwhile is neither recorded nor put back. What could not be deleted stays noted, and the next start tries again.
- **Sign-in** (`auth.rs`): each account has one password or app password, used for both IMAP and SMTP and kept in the credential store. The `accounts` table has no column for a kind of sign-in (migration `006.sql`). Microsoft lets no mail app sign in with a password, so `crates/mail/src/presets.rs` refuses its addresses and servers. An address is refused when its provider is looked up, which the address step does before a password is asked for. Addresses and servers are checked again before a connection is tested or an account is added, so before a password is sent.
- **Sync** (`sync.rs`): one task and one IMAP connection per account. It waits with IDLE, checks every folder each 5 minutes, and checks in every 8 seconds for 2 minutes after it connects or the user changes something. A change the server refuses is tried again with growing pauses and reported after the third refusal. Only folders with a known role are read. The first reading of a folder covers the days the user chose, resumes where it was cut off, and lets changes out between batches. After that every new UID is read, whatever the message's age, because a moved message keeps its old date. When more days are asked for, new mail is read first and between the batches. The lowest UID read only ever goes down while the numbering stays, because everything stored above it is followed. A renamed folder keeps its mail; a folder that is gone is dropped once the server has not listed it for a week.
- **Outbox** (`outbox.rs`): a message goes back in the queue only when no server was reached, and keeps its number. After a timeout or a lost connection it may have been sent, so the user decides. The first message that has to wait is announced, the following ones are not until something was sent.
- **Attachments** (`downloads.rs`) are saved with the system's mark for downloads, so that macOS and Windows check them before they open.
- **Closing** waits up to 45 seconds for messages still in their undo delay. Then it closes the database, so that no log stays beside it. The Mac menu has its own Quit item because the built-in one cannot be made to wait.
- **The window** is created in `lib.rs`, not from the configuration, because only code can catch links. Do not create it hidden: on macOS its page then stays blank.

`pnpm app` uses a dev server that is already running on port 1420, or starts one (`scripts/dev-server.mjs`). `SORTWREN_DATA_DIR` points a debug build at another data folder. Credentials still go to the real credential store, the key to that folder's database included. **Never use "Erase everything" in a copy of an encrypted data folder:** the copy has the same key as the original, and erasing deletes it. On macOS a development build changes its signature with every build, so the system may ask for permission at each start.

## Crate interfaces

### `sortwren-core`: `Store`

`Clone + Send + Sync`, synchronous, one connection behind a mutex, WAL, foreign keys on, versioned migrations through `PRAGMA user_version`. All methods return `Result<_, AppError>`. `now` is always passed in.

The file is encrypted by SQLCipher, which uses Apple's CommonCrypto on macOS and OpenSSL, built from source, elsewhere. `tests/format.rs` opens a recorded file, so a change of the format is noticed. Never record that file again. `tests/released.rs` opens a database of each earlier stable release, so a migration that loses something is noticed. Its folder `tests/released` says how one is recorded.

- `DatabaseFile::at(&Path) -> Missing | Unencrypted | Encrypted(FileId)` reads the first bytes only. `FileKey::new([u8; 16], [u8; 32])`, `FileKey::saved(FileId, &Secret) -> Option<FileKey>`, `id()`, `secret()`
- `create(&Path, &FileKey)` never replaces a file, `open(&Path, &FileKey)`, `encrypt(&Path, &FileKey)` for a database from before encryption, `open_in_memory()`. `close()`, and `take_over(Store)` to go on with another file. A new file is built as `mail.db.new` and renamed when it is complete and checked, so a cut-off never leaves half a database.
- `change_key(&FileKey)` moves everything to a new file while the store stays open. If that fails, the old one stays in use. `damage_noted()`, and `check()`, which reads the whole file if damage was noted. `path() -> Option<PathBuf>`, `unfinished(&Path)`, `remove(&Path)`, `set_aside(&Path, now) -> PathBuf`, `files_set_aside(&Path) -> Vec<PathBuf>`, `remains(&Path, Option<&FileKey>) -> Remains { accounts, secrets, damaged }`, which reads what such a file knows about saved secrets
- `erase_all(secrets: &[String])` empties the database and notes these names. `note_secrets(&[String])` adds to them. `secrets_to_delete() -> Vec<String>`, `secret_done(&str)`, `compact()`
- `accounts()`, `account(&str)`, `insert_account(&Account)`, `patch_account(&str, &AccountPatch) -> Account`, `remove_account(&str)`, which also deletes what the AI log holds from it. Switching `ai_auto_sort` on needs `ai_auto_sort_provider`.
- `open_folder(&str, name: &str, FolderRole, uid_validity: u32, days: u32) -> Reading { new_after: Option<u32>, days_after: Option<u32> }` says what is left to read: new mail after one UID, and the days the user asked for after another. The store keeps how far each folder was read; sync only asks. `store_read(&Reading, Part, Vec<IncomingMessage>, now) -> IngestReport` stores a batch and that progress in one transaction, `finish_days(&Reading, uid_next: u32)` ends the reading of the days, and `followed_from(&Reading) -> Option<u32>` is the lowest UID stored. A changed `uid_validity`, there or through `renumber_folder(&str, name: &str, u32)`, drops the stored UIDs and the progress for that folder, not the messages. A `Reading` from before that is refused with `folder_changed`. An empty folder counts as read, so the first mail in it is new.
- `folder_states(&str) -> Vec<FolderState>`. `retain_folders(&str, &[(&str, FolderRole)], now) -> bool` takes the complete list from the server. Mail in a renamed folder goes to the folder that has its role now, without UIDs. Other folders missing from the list are forgotten after a week.
- `ingest(Vec<IncomingMessage>, now) -> IngestReport { new_inbox_threads: Vec<ThreadId>, inserted: u32 }`. One transaction. Matches on account and Message-ID first, so a message moved on the server updates its folder and UID instead of duplicating. Threads by References, then In-Reply-To. Sorts new inbox threads.
- `apply_flags(&str, folder: &str, &[FlagState])`, which skips messages with queued changes; `retain_uids(&str, folder: &str, &[u32], from_uid: u32)`
- `threads(&ThreadQuery, now) -> ThreadPage` with stable keyset cursors, `thread(ThreadId)`, `counts(Option<&str>, now)`
- `message_html(MessageId, allow_remote: bool, asset_base: &str) -> SafeHtml`. `cid:` images become `{asset_base}/cid/{message}/{percent-encoded id}`. Allowed remote images become `{asset_base}/remote/{message}/{index}`; blocked ones lose their `src` and are counted. The result is a complete HTML document with a `<meta>` copy of the policy.
- `inline_image(MessageId, cid: &str) -> Option<(String, Vec<u8>)>`, `remote_image_url(MessageId, index: usize) -> Option<String>`, `attachment(i64) -> (Attachment, Vec<u8>)`
- `apply(&[ThreadId], &ThreadAction, now) -> Applied`, `undo(&str, now)`
- `remote_ops(&str, now, limit) -> Vec<RemoteOp>`, due 5 seconds after the action; `finish_op(i64)`, `retry_op(i64, now, may_have_run: bool)` with backoff. `may_have_run` is for a lost answer, and holds for good.
- `waiting_for_uid(&str, folder: &str) -> Vec<String>` gives the Message-IDs of messages whose changes wait until their new UID is known; `found_uid(&str, folder: &str, message_id: &str, u32)`; `give_up_waiting(&str, folder: &str, message_id: Option<&str>, now) -> bool` and `give_up_without_folder(&str, now) -> bool` drop such changes after a week, only once the message has been looked for, and the user is told
- `wake_snoozed(now) -> Vec<ThreadId>`
- `categories()`, `save_category(Category) -> Category`, `delete_category(&str)`, `rules()`, `save_rule(Rule) -> Rule`, `delete_rule(i64)`, `resort_inbox(now) -> u32`
- `set_ai_category(ThreadId, Option<&str>, reason: &str)`, ignored where the user, a rule or a built-in rule already decided
- `unsorted_inbox(&str, limit) -> Vec<ThreadId>`
- `drafts()`, `save_draft(Draft, now) -> Draft`, `delete_draft(i64)`
- `reply_context(MessageId) -> ReplyContext { message_id: Option<String>, references: Vec<String>, message: Message, attachments: Vec<(Attachment, Vec<u8>)> }`
- `enqueue(Draft, send_at) -> OutboxItem`, `outbox()`, `cancel_send(i64, now) -> Draft`, `due_outbox(now) -> Vec<OutboxItem>` which marks them sending, `finish_send(i64)`, `fail_send(i64, &str)`, `postpone_send(i64, send_at)` for one that never left, `recover_outbox()` at start-up, turning interrupted sends into failures the user must confirm, so nothing is sent twice
- `unsubscribe_target(MessageId) -> Option<UnsubscribeTarget { url: Option<String>, mailto: Option<String>, one_click: bool }>`
- `contacts(prefix: &str, limit) -> Vec<Address>`
- `settings()`, `save_settings(&Settings)`, `ai_settings(AiProvider) -> Option<AiProviderSettings>`, `save_ai_settings(&AiProviderSettings)`, `forget_ai_provider(AiProvider)`, which ends its use as the default and for automatic sorting
- `log_ai(account_id: &str, AiLogEntry) -> i64` before a request, `finish_ai_log(i64, tokens, error: Option<&str>)` after it, `ai_log(before: Option<i64>, limit) -> Vec<AiLogEntry>`, `clear_ai_log()`
- `kv_get(&str) -> Option<String>`, `kv_set(&str, &str)` for values that are not secret

The `testing` feature adds `open_unencrypted` and `pretend_version` for the app's tests. The app itself is built without it.

### `sortwren-mail`

- `presets() -> Vec<ProviderPreset>`, `provider_for_email(&str) -> MailProvider`, `preset_for(MailProvider, &str) -> ProviderPreset` with the servers for that address. None of them uses the network: a company domain comes back as `Custom`.
- `refuse_microsoft_address(&str)`, `refuse_microsoft_server(&str)`: fail with `microsoft_unsupported` for the domains of Outlook.com, Hotmail, Live and MSN, and for servers under `outlook.com` and `office365.com`
- `struct Endpoint { username, imap, smtp }`, `Endpoint::from(&Account)`
- `test_connection(&Endpoint, &Secret) -> ConnectionReport`. Here and below, the `Secret` is the account's password.
- `ImapSession::connect(&Endpoint, &Secret)`, then `folders() -> Vec<RemoteFolder { name, role }>`, `select(&str) -> FolderStatus { uid_validity, uid_next, exists }`, `new_messages(account_id, folder, after_uid, since_days, limit) -> Vec<IncomingMessage>` oldest first and without drafts, `flags(folder, from_uid) -> Vec<FlagState>`, `apply(&RemoteOp, &[RemoteFolder])`, which refuses with `RENUMBERED` when the folder's `uid_validity` is not the one the change was made under, `find_message(folder, message_id) -> Option<u32>`, `append_sent(&str, &[u8])`, `wait_for_changes(folder, Duration) -> bool` with IDLE or a sleep, `logout()`
- `Consequence::of(&AppError)` says what a failure means: `NotReached`, `NoBridge`, `NoAnswer`, `Busy` or `Refused`. It is the only place that reads this crate's codes for their meaning. The app asks it whether an account is offline and whether a message surely never left.
- `parse_message(&[u8]) -> ParsedMessage`
- `compose(&ComposeInput) -> Vec<u8>` with threading headers, plain text body, attachments and a Message-ID that does not reveal the computer's name; `send(&Endpoint, &Secret, &Draft, &[u8])`, with Bcc in the envelope only
- `unsubscribe_one_click(&str)` following RFC 8058: HTTPS POST, no cookies, any redirect is a failure. `parse_message` sets `list_unsubscribe_post` only when both headers are present and covered by a passing DKIM signature.
- `fetch_remote_image(&str) -> (String, Vec<u8>)`: http(s) only, image types only (no SVG), 10 MB and 10 s limits, private and loopback addresses refused after DNS resolution and on every redirect

The `testing` feature adds the scripted IMAP and SMTP servers of this crate's tests, for the app's tests. The app itself is built without it.

### `sortwren-ai`

- `describe(AiProvider) -> ProviderInfo { name, host, conditions, conditions_url, enforced, limits, retention, policy_url, keys_url, default_fast_model, default_writing_model }`
- `prepare(&AskContext, &AiProviderSettings, redact: bool, now) -> Prepared { preview: AiPreview, .. }`, where `AskContext { task, instruction, thread: ThreadDetail, categories: Vec<Category>, user_name }`. No network. The payload shown is the payload sent. Fails with `ai_unconfirmed` while the provider's conditions are not confirmed.
- `redact` covers email addresses and phone numbers only. Card numbers, bank accounts, identity numbers, dates of birth, passwords, keys, sign-in codes and link details are always replaced where `sensitive.rs` recognises them. There is no setting for it. `AiPreview.hidden` counts each kind. Only email addresses, phone numbers and bank accounts are put back into an answer, so that a message cannot get a password or card number into a draft.
- `lets_someone_in(&ThreadDetail) -> bool`
- `run(&Prepared, &Secret) -> AiOutcome { result: AiResult, input_tokens, output_tokens }`
- `validate_key(AiProvider, &Secret) -> CheckResult`, `models(AiProvider, &Secret) -> Vec<String>`
