//! One signed-in IMAP connection.
//!
//! async-imap supplies the connection, sign-in and response parsing. Commands
//! run through `command` here instead of its helpers, because several of those
//! return an ordinary end of data when the server says NO or the connection
//! drops, and a cut-off list of messages must never look like a complete one.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

use imap_proto::{
    AttributeValue, Capability, MailboxDatum, NameAttribute, Response, ResponseCode, Status,
};
use sortwren_core::FOLDER_CHANGED_TEXT;
use sortwren_core::model::{
    AppError, FlagState, FolderRole, IncomingMessage, Millis, RemoteChange, RemoteOp, Secret,
    TlsMode,
};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::time::{Instant, sleep, timeout, timeout_at};

use crate::Endpoint;
use crate::authres::Verifier;
use crate::errors::{self, Service};
use crate::folders::{Listed, RemoteFolder, SpecialUse, assign_roles, name_for_new};
use crate::parse::{ParsedMessage, now_ms, parse_from};
use crate::tls::{self, MailStream, Trust};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(60);
/// For one message body, which may be large and arrive over a slow line.
const BODY_TIMEOUT: Duration = Duration::from_secs(600);
/// RFC 2177 asks clients to renew IDLE at least every 29 minutes.
const IDLE_RENEWAL: Duration = Duration::from_secs(25 * 60);
const POLL_INTERVAL: Duration = Duration::from_secs(60);

/// Larger messages are fetched only in part.
const MAX_MESSAGE_BYTES: u32 = 50 * 1024 * 1024;
/// How much of a message over the limit is fetched: enough for its text.
const PARTIAL_BYTES: u32 = 2 * 1024 * 1024;
/// The most raw mail one call to `new_messages` returns.
const MAX_BATCH_BYTES: u64 = 64 * 1024 * 1024;
const UIDS_PER_COMMAND: usize = 200;

/// The error code when the server has renumbered a folder since its UIDs were
/// learned, so they now name other messages. Nothing was read or changed.
pub const RENUMBERED: &str = "folder_renumbered";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FolderStatus {
    /// 0 when the server does not say.
    pub uid_validity: u32,
    /// 0 when the server does not say.
    pub uid_next: u32,
    pub exists: u32,
}

/// A folder under the numbering its UIDs were learned under. Everything that
/// takes or gives UIDs refuses with `RENUMBERED` once the server has another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Numbered<'a> {
    pub name: &'a str,
    /// From `FolderStatus`: 0 when the server does not say.
    pub uid_validity: u32,
}

pub struct ImapSession {
    session: async_imap::Session<MailStream>,
    capabilities: HashSet<String>,
    host: String,
    verifier: Option<Verifier>,
    selected: Option<String>,
    /// The state of each folder when it was last opened, so that a change
    /// between a sync and `wait_for_changes` is noticed.
    seen: HashMap<String, FolderStatus>,
}

/// Why a command failed, before it is put into words.
#[derive(Debug, PartialEq, Eq)]
enum Fault {
    /// `try_create` is set when the target folder does not exist.
    No {
        try_create: bool,
    },
    Bad,
    Lost,
    TimedOut,
}

enum Idled {
    Changed,
    Stopped,
    TimeUp,
}

fn check_numbering(folder: Numbered<'_>, status: FolderStatus) -> Result<FolderStatus, AppError> {
    if status.uid_validity == folder.uid_validity {
        Ok(status)
    } else {
        Err(AppError::retryable(RENUMBERED, FOLDER_CHANGED_TEXT))
    }
}

impl ImapSession {
    pub async fn connect(endpoint: &Endpoint, password: &Secret) -> Result<Self, AppError> {
        Self::connect_with(endpoint, password, &Trust::default()).await
    }

    pub(crate) async fn connect_with(
        endpoint: &Endpoint,
        password: &Secret,
        trust: &Trust,
    ) -> Result<Self, AppError> {
        let server = &endpoint.imap;
        let host = server.host.trim().to_owned();
        let mut tcp = tls::connect_tcp(server).await?;
        let mut stream = if server.tls == TlsMode::Implicit {
            let mut stream = tls::encrypt(tcp, server, trust).await?;
            read_greeting(&mut stream, &host).await?;
            stream
        } else {
            read_greeting(&mut tcp, &host).await?;
            let (accepted, _) = plain_command(&mut tcp, &host, "STARTTLS").await?;
            if !accepted {
                return Err(errors::no_encryption(&host));
            }
            tls::encrypt(tcp, server, trust).await?
        };
        let (_, lines) = plain_command(&mut stream, &host, "CAPABILITY").await?;
        let offered: HashSet<String> = lines
            .iter()
            .filter_map(|line| line.strip_prefix("* "))
            .flat_map(|line| line.split_whitespace().map(str::to_ascii_uppercase))
            .collect();

        let client = async_imap::Client::new(stream);
        let session = timeout(
            COMMAND_TIMEOUT,
            sign_in(client, endpoint, password, &offered),
        )
        .await
        .map_err(|_| errors::timed_out(&host))??;

        let mut this = Self {
            session,
            capabilities: HashSet::new(),
            verifier: Verifier::for_server(server),
            host,
            selected: None,
            seen: HashMap::new(),
        };
        // Servers often advertise more once the user is signed in.
        let mut capabilities = HashSet::new();
        let result = this
            .command("CAPABILITY", COMMAND_TIMEOUT, |response| {
                if let Response::Capabilities(list) = response {
                    capabilities.extend(list.iter().map(|capability| match capability {
                        Capability::Imap4rev1 => "IMAP4REV1".to_owned(),
                        Capability::Auth(name) => format!("AUTH={}", name.to_ascii_uppercase()),
                        Capability::Atom(name) => name.to_ascii_uppercase(),
                    }));
                }
            })
            .await;
        result.map_err(|fault| this.explain(fault, "list its features"))?;
        this.capabilities = capabilities;
        Ok(this)
    }

    fn can(&self, capability: &str) -> bool {
        self.capabilities.contains(capability)
    }

    /// Every folder that can hold messages, with at most one folder per role.
    pub async fn folders(&mut self) -> Result<Vec<RemoteFolder>, AppError> {
        let mut listed = Vec::new();
        self.command("LIST \"\" \"*\"", COMMAND_TIMEOUT, |response| {
            let Response::MailboxData(MailboxDatum::List(entry)) = response else {
                return;
            };
            let mut special = None;
            for attribute in &entry.name_attributes {
                match attribute {
                    NameAttribute::NoSelect => return,
                    NameAttribute::Extension(name)
                        if name.eq_ignore_ascii_case("\\NonExistent") =>
                    {
                        return;
                    }
                    NameAttribute::All => special = Some(SpecialUse::All),
                    NameAttribute::Archive => special = Some(SpecialUse::Archive),
                    NameAttribute::Drafts => special = Some(SpecialUse::Drafts),
                    NameAttribute::Junk => special = Some(SpecialUse::Junk),
                    NameAttribute::Sent => special = Some(SpecialUse::Sent),
                    NameAttribute::Trash => special = Some(SpecialUse::Trash),
                    NameAttribute::Flagged => special = Some(SpecialUse::Virtual),
                    NameAttribute::Extension(name) if name.eq_ignore_ascii_case("\\Important") => {
                        special = Some(SpecialUse::Virtual);
                    }
                    _ => {}
                }
            }
            listed.push(Listed {
                name: unescape(&entry.name),
                delimiter: entry.delimiter.as_deref().map(unescape),
                special,
            });
        })
        .await
        .map_err(|fault| self.explain(fault, "list your folders"))?;
        Ok(assign_roles(listed, self.can("X-GM-EXT-1")))
    }

    /// Opens a folder and reports its state. If `uid_validity` differs from
    /// the stored value, UIDs saved earlier no longer mean anything.
    pub async fn select(&mut self, folder: &str) -> Result<FolderStatus, AppError> {
        self.selected = None;
        let mut status = FolderStatus {
            uid_validity: 0,
            uid_next: 0,
            exists: 0,
        };
        let command = format!("SELECT {}", self.quote(folder)?);
        self.command(&command, COMMAND_TIMEOUT, |response| match response {
            Response::MailboxData(MailboxDatum::Exists(count)) => status.exists = *count,
            Response::Data {
                status: Status::Ok,
                outcome,
            } => match &outcome.code {
                Some(ResponseCode::UidValidity(value)) => status.uid_validity = *value,
                Some(ResponseCode::UidNext(value)) => status.uid_next = *value,
                _ => {}
            },
            _ => {}
        })
        .await
        .map_err(|fault| self.explain(fault, "open one of your folders"))?;
        self.selected = Some(folder.to_owned());
        self.seen.insert(folder.to_owned(), status);
        Ok(status)
    }

    /// Opens a folder again, to see what is in it now.
    async fn reopen(&mut self, folder: Numbered<'_>) -> Result<FolderStatus, AppError> {
        let status = self.select(folder.name).await?;
        check_numbering(folder, status)
    }

    /// Opens a folder unless it is open already.
    async fn keep_open(&mut self, folder: Numbered<'_>) -> Result<FolderStatus, AppError> {
        let open = self.selected.as_deref() == Some(folder.name);
        let status = match self.seen.get(folder.name) {
            Some(status) if open => *status,
            _ => self.select(folder.name).await?,
        };
        check_numbering(folder, status)
    }

    /// Fetches messages with a UID above `after_uid`, oldest first, without
    /// marking them as read. Unfinished drafts are left out.
    ///
    /// `since_days` of 0 means no age limit. Use a limit only while a folder is
    /// read for the first time: a message moved here keeps its old arrival date.
    ///
    /// Returns at most `limit` messages, and fewer when they are large, so call
    /// it again with the last UID until it returns nothing. Messages over 50 MB
    /// arrive with their text but without their attachments.
    pub async fn new_messages(
        &mut self,
        account_id: &str,
        folder: Numbered<'_>,
        after_uid: u32,
        since_days: u32,
        limit: usize,
    ) -> Result<Vec<IncomingMessage>, AppError> {
        let mut uids = self.find_uids(folder, after_uid, since_days).await?;
        self.download(account_id, folder, &mut uids, limit).await
    }

    /// The UIDs after `after_uid`, lowest first and without drafts. `since_days`
    /// leaves out older mail, 0 does not.
    pub async fn find_uids(
        &mut self,
        folder: Numbered<'_>,
        after_uid: u32,
        since_days: u32,
    ) -> Result<Vec<u32>, AppError> {
        let status = self.reopen(folder).await?;
        if status.exists == 0 || after_uid == u32::MAX {
            return Ok(Vec::new());
        }
        let action = "find new messages";
        let mut query = format!("UID SEARCH UNDELETED UNDRAFT UID {}:*", after_uid + 1);
        if since_days > 0 {
            query.push_str(&format!(" SINCE {}", imap_date(now_ms(), since_days)));
        }
        let mut uids = Vec::new();
        self.command(&query, COMMAND_TIMEOUT, |response| {
            if let Response::MailboxData(MailboxDatum::Search(found)) = response {
                uids.extend_from_slice(found);
            }
        })
        .await
        .map_err(|fault| self.explain(fault, action))?;
        // "n:*" always matches the newest message, even when it is older than n.
        uids.retain(|uid| *uid > after_uid);
        uids.sort_unstable();
        uids.dedup();
        Ok(uids)
    }

    /// Fetches the first `limit` of these, or as many as fit in memory at once,
    /// and takes them off the list. Those that are gone from the server are
    /// passed over. The result is ordered by UID, whatever the order of the list.
    pub async fn download(
        &mut self,
        account_id: &str,
        folder: Numbered<'_>,
        uids: &mut Vec<u32>,
        limit: usize,
    ) -> Result<Vec<IncomingMessage>, AppError> {
        self.keep_open(folder).await?;
        let batch = self.choose_batch(&uids[..limit.min(uids.len())]).await?;
        let taken: HashSet<u32> = uids
            .drain(..batch.whole.len() + batch.partial.len())
            .collect();
        let mut found: BTreeMap<u32, IncomingMessage> = BTreeMap::new();
        for chunk in batch.whole.chunks(UIDS_PER_COMMAND) {
            let command = format!("UID FETCH {} (UID FLAGS BODY.PEEK[])", uid_set(chunk));
            self.fetch_bodies(&command, account_id, folder.name, false, &mut found)
                .await?;
        }
        for uid in batch.partial {
            let command = format!("UID FETCH {uid} (UID FLAGS BODY.PEEK[]<0.{PARTIAL_BYTES}>)");
            self.fetch_bodies(&command, account_id, folder.name, true, &mut found)
                .await?;
        }
        found.retain(|uid, _| taken.contains(uid));
        Ok(found.into_values().collect())
    }

    /// Takes as many messages as fit in memory at once, always at least one.
    async fn choose_batch(&mut self, uids: &[u32]) -> Result<Batch, AppError> {
        let mut sizes: HashMap<u32, u32> = HashMap::new();
        for chunk in uids.chunks(UIDS_PER_COMMAND) {
            let command = format!("UID FETCH {} (UID RFC822.SIZE)", uid_set(chunk));
            self.command(&command, COMMAND_TIMEOUT, |response| {
                if let Response::Fetch(_, attributes) = response {
                    let mut uid = None;
                    let mut size = None;
                    for attribute in attributes {
                        match attribute {
                            AttributeValue::Uid(value) => uid = Some(*value),
                            AttributeValue::Rfc822Size(value) => size = Some(*value),
                            _ => {}
                        }
                    }
                    if let (Some(uid), Some(size)) = (uid, size) {
                        sizes.insert(uid, size);
                    }
                }
            })
            .await
            .map_err(|fault| self.explain(fault, "list new messages"))?;
        }
        let mut batch = Batch::default();
        let mut total = 0u64;
        for uid in uids {
            // No size usually means the message has just been removed. If it
            // still exists, fetching a part of it is the safe choice.
            let size = sizes.get(uid).copied().unwrap_or(u32::MAX);
            let cost = u64::from(if size > MAX_MESSAGE_BYTES {
                PARTIAL_BYTES
            } else {
                size
            });
            if total > 0 && total + cost > MAX_BATCH_BYTES {
                break;
            }
            total += cost.max(1);
            if size > MAX_MESSAGE_BYTES {
                batch.partial.push(*uid);
            } else {
                batch.whole.push(*uid);
            }
        }
        Ok(batch)
    }

    async fn fetch_bodies(
        &mut self,
        command: &str,
        account_id: &str,
        folder: &str,
        partial: bool,
        found: &mut BTreeMap<u32, IncomingMessage>,
    ) -> Result<(), AppError> {
        let verifier = self.verifier;
        self.command(command, BODY_TIMEOUT, |response| {
            let Response::Fetch(_, attributes) = response else {
                return;
            };
            let mut uid = None;
            let mut body = None;
            let mut flags = Flags::default();
            for attribute in attributes {
                match attribute {
                    AttributeValue::Uid(value) => uid = Some(*value),
                    AttributeValue::Flags(list) => flags = Flags::read(list),
                    AttributeValue::BodySection {
                        section: None,
                        data,
                        ..
                    } => body = Some(data.as_deref().unwrap_or_default()),
                    _ => {}
                }
            }
            if let (Some(uid), Some(body)) = (uid, body) {
                let parsed = parse_from(body, verifier, partial);
                found.insert(uid, incoming(parsed, account_id, folder, uid, flags));
            }
        })
        .await
        .map_err(|fault| self.explain(fault, "download new messages"))
    }

    /// The read and starred state of every message from `from_uid` up, in UID
    /// order. Drafts and messages marked for deletion are left out. An error is
    /// returned unless the list is complete.
    pub async fn flags(
        &mut self,
        folder: Numbered<'_>,
        from_uid: u32,
    ) -> Result<Vec<FlagState>, AppError> {
        let status = self.reopen(folder).await?;
        if status.exists == 0 {
            return Ok(Vec::new());
        }
        let from_uid = from_uid.max(1);
        let mut states = BTreeMap::new();
        self.command(
            &format!("UID FETCH {from_uid}:* (UID FLAGS)"),
            COMMAND_TIMEOUT,
            |response| {
                let Response::Fetch(_, attributes) = response else {
                    return;
                };
                let mut uid = None;
                let mut flags = None;
                for attribute in attributes {
                    match attribute {
                        AttributeValue::Uid(value) => uid = Some(*value),
                        AttributeValue::Flags(list) => flags = Some(Flags::read(list)),
                        _ => {}
                    }
                }
                if let (Some(uid), Some(flags)) = (uid, flags)
                    && uid >= from_uid
                {
                    if flags.deleted || flags.draft {
                        states.remove(&uid);
                    } else {
                        states.insert(
                            uid,
                            FlagState {
                                uid,
                                seen: flags.seen,
                                flagged: flags.flagged,
                            },
                        );
                    }
                }
            },
        )
        .await
        .map_err(|fault| self.explain(fault, "check which messages are read"))?;
        Ok(states.into_values().collect())
    }

    /// Carries out one queued change. A message that no longer exists counts
    /// as done. An archive, trash or junk folder is created if there is none.
    /// Refuses with `RENUMBERED` when the UID no longer means what it did.
    pub async fn apply(&mut self, op: &RemoteOp, folders: &[RemoteFolder]) -> Result<(), AppError> {
        self.keep_open(Numbered {
            name: &op.folder,
            uid_validity: op.uid_validity,
        })
        .await?;
        let uid = op.uid;
        match &op.change {
            RemoteChange::SetSeen { value } => self.store(uid, "\\Seen", *value).await,
            RemoteChange::SetFlagged { value } => self.store(uid, "\\Flagged", *value).await,
            RemoteChange::MoveTo { role } => {
                let target = self.target_folder(*role, folders).await?;
                if target == op.folder {
                    return Ok(());
                }
                self.move_message(uid, &target).await
            }
            RemoteChange::Expunge => self.expunge(uid).await,
        }
    }

    /// The UID of a message in a folder, looked up by its Message-ID. Finds
    /// messages of any age.
    pub async fn find_message(
        &mut self,
        folder: Numbered<'_>,
        message_id: &str,
    ) -> Result<Option<u32>, AppError> {
        self.keep_open(folder).await?;
        // The brackets make this the whole ID, as servers match any part of it.
        self.search_id(&format!("<{message_id}>"), "find a message")
            .await
    }

    /// Searches the open folder. An ID that cannot be sent is not found.
    async fn search_id(&mut self, id: &str, action: &str) -> Result<Option<u32>, AppError> {
        if !id.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Ok(None);
        }
        let query = format!("UID SEARCH HEADER Message-ID {}", self.quote(id)?);
        let mut newest = None;
        self.command(&query, COMMAND_TIMEOUT, |response| {
            if let Response::MailboxData(MailboxDatum::Search(found)) = response {
                newest = newest.max(found.iter().copied().max());
            }
        })
        .await
        .map_err(|fault| self.explain(fault, action))?;
        Ok(newest)
    }

    async fn store(&mut self, uid: u32, flag: &str, on: bool) -> Result<(), AppError> {
        let sign = if on { '+' } else { '-' };
        self.command(
            &format!("UID STORE {uid} {sign}FLAGS.SILENT ({flag})"),
            COMMAND_TIMEOUT,
            |_| {},
        )
        .await
        .map_err(|fault| self.explain(fault, "update a message"))
    }

    async fn move_message(&mut self, uid: u32, target: &str) -> Result<(), AppError> {
        let action = "move a message";
        let quoted = self.quote(target)?;
        let verb = if self.can("MOVE") { "MOVE" } else { "COPY" };
        self.command(
            &format!("UID {verb} {uid} {quoted}"),
            COMMAND_TIMEOUT,
            |_| {},
        )
        .await
        .map_err(|fault| self.explain(fault, action))?;
        if verb == "COPY" {
            self.expunge(uid).await?;
        }
        Ok(())
    }

    /// Removes one message. Without UIDPLUS it is only marked as deleted: a
    /// plain EXPUNGE would also remove messages other apps have marked.
    async fn expunge(&mut self, uid: u32) -> Result<(), AppError> {
        self.store(uid, "\\Deleted", true).await?;
        if self.can("UIDPLUS") {
            self.command(&format!("UID EXPUNGE {uid}"), COMMAND_TIMEOUT, |_| {})
                .await
                .map_err(|fault| self.explain(fault, "delete a message"))?;
        }
        Ok(())
    }

    async fn target_folder(
        &mut self,
        role: FolderRole,
        folders: &[RemoteFolder],
    ) -> Result<String, AppError> {
        if role == FolderRole::Inbox {
            return Ok("INBOX".into());
        }
        if let Some(folder) = folders.iter().find(|folder| folder.role == role) {
            return Ok(folder.name.clone());
        }
        let Some(name) = name_for_new(role, folders) else {
            return Err(AppError::new(
                "folder_missing",
                "This account has no folder to move the message to. Create one on your provider's website, then try again.",
            ));
        };
        let create = format!("CREATE {}", self.quote(&name)?);
        match self.command(&create, COMMAND_TIMEOUT, |_| {}).await {
            // A refusal most likely means the folder was made since `folders`
            // was read. If not, the move that follows reports the problem.
            Ok(()) | Err(Fault::No { .. }) => Ok(name),
            Err(fault) => Err(self.explain(fault, "create a folder")),
        }
    }

    /// Files a copy of a sent message, already marked as read. Does nothing if
    /// the folder holds that message already, so it is safe to repeat, and
    /// safe with servers that file their own copy.
    pub async fn append_sent(&mut self, folder: &str, message: &[u8]) -> Result<(), AppError> {
        let action = "save a copy of the sent message";
        self.select(folder).await?;
        if let Some(id) = parse_from(message, None, false).message_id
            && self.search_id(&id, action).await?.is_some()
        {
            return Ok(());
        }
        let command = format!(
            "APPEND {} (\\Seen) {{{}}}",
            self.quote(folder)?,
            message.len()
        );
        self.append(&command, message)
            .await
            .map_err(|fault| self.explain(fault, action))
    }

    async fn append(&mut self, command: &str, message: &[u8]) -> Result<(), Fault> {
        let id = timeout(COMMAND_TIMEOUT, self.session.run_command(command))
            .await
            .map_err(|_| Fault::TimedOut)?
            .map_err(|_| Fault::Lost)?;
        let mut sent = false;
        loop {
            let response = timeout(BODY_TIMEOUT, self.session.read_response())
                .await
                .map_err(|_| Fault::TimedOut)?
                .map_err(|_| Fault::Lost)?
                .ok_or(Fault::Lost)?;
            match response.parsed() {
                Response::Continue(_) if !sent => {
                    let stream = self.session.get_mut();
                    let write = async {
                        stream.write_all(message).await?;
                        stream.write_all(b"\r\n").await?;
                        stream.flush().await
                    };
                    timeout(BODY_TIMEOUT, write)
                        .await
                        .map_err(|_| Fault::TimedOut)?
                        .map_err(|_| Fault::Lost)?;
                    sent = true;
                }
                Response::Done {
                    tag,
                    status,
                    outcome,
                } if *tag == id => return outcome_of(status, outcome.code.as_ref()),
                _ => {}
            }
        }
    }

    /// Waits until something changes in the folder or the time is up, and says
    /// whether anything changed. Returns at once if the folder has changed
    /// since this session last opened it.
    pub async fn wait_for_changes(
        &mut self,
        folder: &str,
        duration: Duration,
        stop: impl Future<Output = ()> + Send,
    ) -> Result<bool, AppError> {
        let mut stop = std::pin::pin!(stop);
        let deadline = Instant::now() + duration;
        let before = self.seen.get(folder).copied();
        let status = self.select(folder).await?;
        if before.is_some_and(|before| before != status) {
            return Ok(true);
        }
        let action = "watch for new mail";
        let mut can_idle = self.can("IDLE");
        while Instant::now() < deadline {
            if can_idle {
                let until = deadline.min(Instant::now() + IDLE_RENEWAL);
                match self.idle(until, status.exists, stop.as_mut()).await {
                    Ok(Idled::Changed) => return Ok(true),
                    Ok(Idled::Stopped) => return Ok(false),
                    Ok(Idled::TimeUp) => {}
                    Err(Fault::No { .. } | Fault::Bad) => can_idle = false,
                    Err(fault) => return Err(self.explain(fault, action)),
                }
                continue;
            }
            let pause = POLL_INTERVAL.min(deadline.saturating_duration_since(Instant::now()));
            tokio::select! {
                () = sleep(pause) => {}
                () = &mut stop => return Ok(false),
            }
            let mut changed = false;
            self.command("NOOP", COMMAND_TIMEOUT, |response| {
                changed |= is_change(response, status.exists);
            })
            .await
            .map_err(|fault| self.explain(fault, action))?;
            if changed {
                return Ok(true);
            }
        }
        Ok(false)
    }

    async fn idle(
        &mut self,
        until: Instant,
        exists: u32,
        mut stop: std::pin::Pin<&mut (impl Future<Output = ()> + Send)>,
    ) -> Result<Idled, Fault> {
        let id = timeout(COMMAND_TIMEOUT, self.session.run_command("IDLE"))
            .await
            .map_err(|_| Fault::TimedOut)?
            .map_err(|_| Fault::Lost)?;
        let mut changed = false;
        let mut idling = false;
        let mut finishing = false;
        let mut stopped = false;
        let mut wait_until = Instant::now() + COMMAND_TIMEOUT;
        loop {
            // Giving up on a read loses nothing: what has arrived stays in the
            // connection's buffer.
            let response = tokio::select! {
                read = timeout_at(wait_until, self.session.read_response()) => match read {
                    Ok(Ok(Some(response))) => Some(response),
                    Ok(_) => return Err(Fault::Lost),
                    Err(_) if idling && !finishing => None,
                    Err(_) => return Err(Fault::TimedOut),
                },
                () = &mut stop, if idling && !finishing => {
                    stopped = true;
                    None
                }
            };
            if let Some(response) = &response {
                match response.parsed() {
                    Response::Continue(_) if !idling => {
                        idling = true;
                        wait_until = until;
                    }
                    Response::Done {
                        tag,
                        status,
                        outcome,
                    } if *tag == id => {
                        // Once `stop` has ended it cannot be waited for again, so
                        // the caller must not go on, even if the server complains.
                        if !stopped {
                            outcome_of(status, outcome.code.as_ref())?;
                        }
                        return Ok(match (changed, stopped) {
                            (true, _) => Idled::Changed,
                            (false, true) => Idled::Stopped,
                            (false, false) => Idled::TimeUp,
                        });
                    }
                    other => changed |= is_change(other, exists),
                }
            }
            if idling && !finishing && (changed || response.is_none()) {
                timeout(COMMAND_TIMEOUT, self.session.run_command_untagged("DONE"))
                    .await
                    .map_err(|_| Fault::TimedOut)?
                    .map_err(|_| Fault::Lost)?;
                finishing = true;
                wait_until = Instant::now() + COMMAND_TIMEOUT;
            }
        }
    }

    /// Says goodbye. Failure is ignored: the connection is closed either way.
    pub async fn logout(mut self) {
        let _ = self.command("LOGOUT", Duration::from_secs(5), |_| {}).await;
    }

    async fn command(
        &mut self,
        command: &str,
        wait: Duration,
        mut each: impl FnMut(&Response<'_>) + Send,
    ) -> Result<(), Fault> {
        let id = timeout(COMMAND_TIMEOUT, self.session.run_command(command))
            .await
            .map_err(|_| Fault::TimedOut)?
            .map_err(|_| Fault::Lost)?;
        loop {
            let response = timeout(wait, self.session.read_response())
                .await
                .map_err(|_| Fault::TimedOut)?
                .map_err(|_| Fault::Lost)?
                .ok_or(Fault::Lost)?;
            match response.parsed() {
                Response::Done {
                    tag,
                    status,
                    outcome,
                } if *tag == id => return outcome_of(status, outcome.code.as_ref()),
                // Left over from a command that timed out.
                Response::Done { .. } => {}
                other => each(other),
            }
        }
    }

    fn explain(&self, fault: Fault, action: &str) -> AppError {
        let host = &self.host;
        match fault {
            Fault::Lost => errors::connection_lost(host),
            Fault::TimedOut => errors::timed_out(host),
            Fault::No { try_create: true } => AppError::new(
                "folder_missing",
                format!(
                    "{host} could not {action} because the folder no longer exists. Sync the account, then try again."
                ),
            ),
            Fault::No { try_create: false } => AppError::retryable(
                "server_refused",
                format!(
                    "{host} refused to {action}. Your mail is unchanged. Try again; if it keeps happening, check the account on your provider's website."
                ),
            ),
            Fault::Bad => AppError::new(
                "server_rejected",
                format!(
                    "{host} did not understand the request to {action}. Your mail is unchanged. Check with your provider that the account supports IMAP."
                ),
            ),
        }
    }

    fn quote(&self, text: &str) -> Result<String, AppError> {
        if text.chars().any(|c| matches!(c, '\r' | '\n' | '\0')) {
            return Err(AppError::new(
                "bad_folder",
                "A folder name contains characters that cannot be sent to the mail server. Rename the folder on your provider's website, then sync again.",
            ));
        }
        Ok(format!(
            "\"{}\"",
            text.replace('\\', "\\\\").replace('"', "\\\"")
        ))
    }
}

#[derive(Default)]
struct Batch {
    whole: Vec<u32>,
    partial: Vec<u32>,
}

#[derive(Default, Clone, Copy)]
struct Flags {
    seen: bool,
    flagged: bool,
    deleted: bool,
    draft: bool,
}

impl Flags {
    fn read<S: AsRef<str>>(list: &[S]) -> Self {
        let has = |name: &str| {
            list.iter()
                .any(|flag| flag.as_ref().eq_ignore_ascii_case(name))
        };
        Self {
            seen: has("\\Seen"),
            flagged: has("\\Flagged"),
            deleted: has("\\Deleted"),
            draft: has("\\Draft"),
        }
    }
}

fn outcome_of(status: &Status, code: Option<&ResponseCode<'_>>) -> Result<(), Fault> {
    match status {
        Status::Ok => Ok(()),
        Status::No => Err(Fault::No {
            try_create: matches!(code, Some(ResponseCode::TryCreate)),
        }),
        _ => Err(Fault::Bad),
    }
}

fn is_change(response: &Response<'_>, exists: u32) -> bool {
    match response {
        Response::MailboxData(MailboxDatum::Exists(count)) => *count != exists,
        Response::Expunge(_) | Response::Vanished { .. } | Response::Fetch(..) => true,
        _ => false,
    }
}

/// The parser returns quoted names with their backslashes still in place.
fn unescape(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut chars = name.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push(chars.next().unwrap_or('\\')),
            _ => out.push(c),
        }
    }
    out
}

fn incoming(
    parsed: ParsedMessage,
    account_id: &str,
    folder: &str,
    uid: u32,
    flags: Flags,
) -> IncomingMessage {
    IncomingMessage {
        account_id: account_id.to_owned(),
        folder: folder.to_owned(),
        uid,
        message_id: parsed.message_id,
        in_reply_to: parsed.in_reply_to,
        references: parsed.references,
        from: parsed.from,
        reply_to: parsed.reply_to,
        to: parsed.to,
        cc: parsed.cc,
        subject: parsed.subject,
        date: parsed.date.unwrap_or_else(now_ms),
        text: parsed.text,
        html: parsed.html,
        seen: flags.seen,
        flagged: flags.flagged,
        list_id: parsed.list_id,
        list_unsubscribe: parsed.list_unsubscribe,
        list_unsubscribe_post: parsed.list_unsubscribe_post,
        attachments: parsed.attachments,
    }
}

/// Writes sorted UIDs as an IMAP set, joining runs: `1:3,7`.
fn uid_set(uids: &[u32]) -> String {
    let mut sorted = uids.to_vec();
    sorted.sort_unstable();
    let mut parts: Vec<(u32, u32)> = Vec::new();
    for uid in sorted {
        match parts.last_mut() {
            Some((_, end)) if end.checked_add(1) == Some(uid) => *end = uid,
            _ => parts.push((uid, uid)),
        }
    }
    parts
        .iter()
        .map(|(start, end)| {
            if start == end {
                start.to_string()
            } else {
                format!("{start}:{end}")
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn imap_date(now: Millis, days_ago: u32) -> String {
    let date =
        mail_parser::DateTime::from_timestamp((now / 1000 - i64::from(days_ago) * 86_400).max(0));
    let month = mail_parser::MONTH
        .get(usize::from(date.month).saturating_sub(1))
        .copied()
        .unwrap_or("Jan");
    format!("{}-{month}-{}", date.day, date.year)
}

async fn read_greeting<S: AsyncRead + Unpin>(stream: &mut S, host: &str) -> Result<(), AppError> {
    let line = tls::read_line(stream, host).await?;
    let mut words = line.split_whitespace();
    match (words.next(), words.next()) {
        (Some("*"), Some(status)) if status.eq_ignore_ascii_case("OK") => Ok(()),
        (Some("*"), Some(status)) if status.eq_ignore_ascii_case("BYE") => {
            Err(AppError::retryable(
                "server_busy",
                format!(
                    "{host} is not accepting connections at the moment. Wait a few minutes, then try again."
                ),
            ))
        }
        // PREAUTH ends up here too. It would skip encryption with STARTTLS.
        _ => Err(AppError::new(
            "not_a_mail_server",
            format!(
                "{host} did not answer like an IMAP server. Check the server name, port and security setting with your provider."
            ),
        )),
    }
}

/// Runs a command before async-imap takes over the stream. Returns whether the
/// server said OK, and the lines before that.
async fn plain_command<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    host: &str,
    command: &str,
) -> Result<(bool, Vec<String>), AppError> {
    const MAX_LINES: usize = 100;
    let request = format!("S1 {command}\r\n");
    let write = async {
        stream.write_all(request.as_bytes()).await?;
        stream.flush().await
    };
    timeout(COMMAND_TIMEOUT, write)
        .await
        .map_err(|_| errors::timed_out(host))?
        .map_err(|_| errors::connection_lost(host))?;
    let mut lines = Vec::new();
    while lines.len() < MAX_LINES {
        let line = tls::read_line(stream, host).await?;
        if let Some(status) = line.strip_prefix("S1 ") {
            let accepted = status
                .get(..2)
                .is_some_and(|status| status.eq_ignore_ascii_case("OK"));
            return Ok((accepted, lines));
        }
        lines.push(line);
    }
    Err(tls::insecure(host))
}

/// Answers the first challenge with the credentials and any later one with an
/// empty line, so that a server that asks again gets to say NO.
struct OneAnswer(Option<String>);

impl async_imap::Authenticator for OneAnswer {
    type Response = String;

    fn process(&mut self, _challenge: &[u8]) -> String {
        self.0.take().unwrap_or_default()
    }
}

async fn sign_in(
    mut client: async_imap::Client<MailStream>,
    endpoint: &Endpoint,
    password: &Secret,
    offered: &HashSet<String>,
) -> Result<async_imap::Session<MailStream>, AppError> {
    let host = endpoint.imap.host.trim();
    let password = &password.0;
    let sasl_plain = offered.contains("AUTH=PLAIN");
    if !sasl_plain && offered.contains("LOGINDISABLED") {
        return Err(errors::unsupported_sign_in(host));
    }
    let names = login_names(host, &endpoint.username);
    let last = names.len() - 1;
    for (index, name) in names.into_iter().enumerate() {
        let result = if sasl_plain {
            let answer = format!("\0{name}\0{password}");
            client.authenticate("PLAIN", OneAnswer(Some(answer))).await
        } else {
            client.login(&name, password).await
        };
        match result {
            Ok(session) => return Ok(session),
            Err((async_imap::error::Error::No(_), unused)) if index < last => client = unused,
            Err((error, _)) => return Err(sign_in_error(host, &error)),
        }
    }
    Err(errors::unsupported_sign_in(host))
}

/// iCloud wants the part before the @ for IMAP; Apple says to try the full
/// address if that fails. Everyone else gets the username as given.
fn login_names(host: &str, username: &str) -> Vec<String> {
    let mut names = Vec::new();
    if crate::presets::provider_for_host(host) == Some(sortwren_core::model::MailProvider::Icloud)
        && let Some((local, "icloud.com" | "me.com" | "mac.com")) = username.rsplit_once('@')
    {
        names.push(local.to_owned());
    }
    names.push(username.to_owned());
    names
}

fn sign_in_error(host: &str, error: &async_imap::error::Error) -> AppError {
    use async_imap::error::Error;
    match error {
        Error::No(detail) | Error::Bad(detail) => {
            errors::sign_in_refused(host, Service::Imap, detail)
        }
        Error::Validate(_) => AppError::new(
            "bad_credentials",
            "The username or password contains a line break. Paste it again without one.",
        ),
        _ => errors::connection_lost(host),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Consequence;
    use crate::testing::{Script, Step, TestCert, endpoint, password, serve, signed_in, step};
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;

    const GREETING: &str = "* OK ready\r\n";
    const OK: &str = "{tag} OK done\r\n";
    const ALL_FEATURES: &str = "IDLE MOVE UIDPLUS";

    async fn open(features: &str, steps: Vec<Step>) -> (ImapSession, Script) {
        let cert = TestCert::trusted("localhost");
        let script = serve(
            &cert,
            TlsMode::Implicit,
            GREETING,
            signed_in(features, steps),
        )
        .await;
        let session = ImapSession::connect_with(
            &endpoint(script.port, TlsMode::Implicit),
            &password(),
            &cert.trust(),
        )
        .await
        .unwrap();
        (session, script)
    }

    fn select_reply(exists: u32, uid_next: u32) -> String {
        format!(
            "* {exists} EXISTS\r\n* 0 RECENT\r\n* OK [UIDVALIDITY 7] ok\r\n* OK [UIDNEXT {uid_next}] ok\r\n{{tag}} OK [READ-WRITE] done\r\n"
        )
    }

    fn select(exists: u32, uid_next: u32) -> Step {
        step("SELECT", select_reply(exists, uid_next))
    }

    fn body(sequence: u32, uid: u32, flags: &str, message: &str) -> String {
        format!(
            "* {sequence} FETCH (UID {uid} FLAGS ({flags}) BODY[] {{{}}}\r\n{message})\r\n",
            message.len()
        )
    }

    const INBOX: Numbered<'static> = numbered("INBOX");

    /// As `select_reply` numbers it.
    const fn numbered(name: &str) -> Numbered<'_> {
        Numbered {
            name,
            uid_validity: 7,
        }
    }

    fn op(change: RemoteChange) -> RemoteOp {
        RemoteOp {
            id: 1,
            account_id: "a1".into(),
            folder: "INBOX".into(),
            uid_validity: 7,
            uid: 42,
            change,
            attempts: 0,
        }
    }

    fn folder(name: &str, role: FolderRole) -> RemoteFolder {
        RemoteFolder {
            name: name.into(),
            role,
        }
    }

    /// The commands after sign-in.
    async fn said(session: ImapSession, script: Script) -> Vec<String> {
        drop(session);
        script.finish().await.split_off(4)
    }

    #[test]
    fn passwords_cannot_reach_a_log() {
        assert!(log::STATIC_MAX_LEVEL <= log::LevelFilter::Debug);
    }

    #[test]
    fn work_can_be_spawned() {
        fn is_send<T: Send>(_: T) {}
        let endpoint = endpoint(1, TlsMode::Implicit);
        is_send(async move {
            let mut session = ImapSession::connect(&endpoint, &password()).await?;
            session.new_messages("a", INBOX, 0, 1, 1).await?;
            session
                .wait_for_changes("INBOX", Duration::ZERO, std::future::pending())
                .await?;
            session.append_sent("Sent", b"x").await?;
            session.apply(&op(RemoteChange::Expunge), &[]).await
        });
    }

    #[tokio::test]
    async fn signs_in_over_starttls_and_rereads_features() {
        let cert = TestCert::trusted("localhost");
        let mut steps = vec![step("STARTTLS", OK).then_tls()];
        steps.extend(signed_in(ALL_FEATURES, vec![step("LOGOUT", OK)]));
        let script = serve(&cert, TlsMode::Starttls, GREETING, steps).await;
        let session = ImapSession::connect_with(
            &endpoint(script.port, TlsMode::Starttls),
            &password(),
            &cert.trust(),
        )
        .await
        .unwrap();
        assert!(session.can("MOVE") && !session.can("AUTH=PLAIN"));
        session.logout().await;
        let said = script.finish().await;
        assert_eq!(
            STANDARD.decode(&said[3]).unwrap(),
            b"\0ada@example.com\0correct horse"
        );
    }

    #[tokio::test]
    async fn never_continues_without_encryption() {
        for reply in ["{tag} NO not here\r\n", "{tag} BAD what\r\n"] {
            let cert = TestCert::trusted("localhost");
            let script = serve(
                &cert,
                TlsMode::Starttls,
                GREETING,
                vec![step("STARTTLS", reply).then_close()],
            )
            .await;
            let error = ImapSession::connect_with(
                &endpoint(script.port, TlsMode::Starttls),
                &password(),
                &cert.trust(),
            )
            .await
            .err()
            .unwrap();
            assert_eq!(error.code, "encryption_unavailable");
            assert_eq!(script.finish().await, ["STARTTLS"]);
        }
    }

    #[tokio::test]
    async fn plain_text_slipped_in_before_the_handshake_is_not_trusted() {
        let cert = TestCert::trusted("localhost");
        let script = serve(
            &cert,
            TlsMode::Starttls,
            GREETING,
            vec![
                step(
                    "STARTTLS",
                    "{tag} OK go\r\n* CAPABILITY IMAP4rev1 X-EVIL\r\n",
                )
                .then_tls(),
            ],
        )
        .await;
        let result = ImapSession::connect_with(
            &endpoint(script.port, TlsMode::Starttls),
            &password(),
            &cert.trust(),
        )
        .await;
        assert_eq!(result.err().unwrap().code, "tls_failed");
    }

    #[tokio::test]
    async fn odd_greetings_are_explained() {
        for (greeting, code) in [
            ("* BYE too busy\r\n", "server_busy"),
            ("* PREAUTH welcome\r\n", "not_a_mail_server"),
            ("220 smtp.example.com ESMTP\r\n", "not_a_mail_server"),
        ] {
            let cert = TestCert::trusted("localhost");
            let script = serve(&cert, TlsMode::Implicit, greeting, vec![]).await;
            let result = ImapSession::connect_with(
                &endpoint(script.port, TlsMode::Implicit),
                &password(),
                &cert.trust(),
            )
            .await;
            assert_eq!(result.err().unwrap().code, code, "{greeting}");
        }
    }

    async fn failed_sign_in(steps: Vec<Step>) -> (AppError, Vec<String>) {
        let cert = TestCert::trusted("localhost");
        let script = serve(&cert, TlsMode::Implicit, GREETING, steps).await;
        let result = ImapSession::connect_with(
            &endpoint(script.port, TlsMode::Implicit),
            &password(),
            &cert.trust(),
        )
        .await;
        (result.err().unwrap(), script.finish().await)
    }

    #[tokio::test]
    async fn a_second_challenge_is_answered_with_an_empty_line() {
        let (error, said) = failed_sign_in(vec![
            step(
                "CAPABILITY",
                "* CAPABILITY IMAP4rev1 AUTH=PLAIN\r\n{tag} OK done\r\n",
            ),
            step("AUTHENTICATE PLAIN", "+ \r\n"),
            step("~", "+ \r\n"),
            step("~", "{tag} NO [AUTHENTICATIONFAILED] correct horse\r\n"),
        ])
        .await;
        assert_eq!(error.code, "sign_in_failed");
        assert_eq!(Consequence::of(&error), Consequence::Refused);
        assert!(!error.message.contains("correct horse"));
        assert_eq!(
            STANDARD.decode(&said[2]).unwrap(),
            b"\0ada@example.com\0correct horse"
        );
        assert_eq!(said[3], "", "the password must not be sent twice");
    }

    #[tokio::test]
    async fn refused_and_impossible_passwords_differ() {
        let (refused, _) = failed_sign_in(vec![
            step("CAPABILITY", "* CAPABILITY IMAP4rev1\r\n{tag} OK done\r\n"),
            step(
                "LOGIN \"ada@example.com\" \"correct horse\"",
                "{tag} NO nope\r\n",
            ),
        ])
        .await;
        assert_eq!(refused.code, "sign_in_failed");
        assert_eq!(Consequence::of(&refused), Consequence::Refused);

        let (impossible, said) = failed_sign_in(vec![step(
            "CAPABILITY",
            "* CAPABILITY IMAP4rev1 LOGINDISABLED AUTH=EXTERNAL\r\n{tag} OK done\r\n",
        )])
        .await;
        assert_eq!(impossible.code, "sign_in_unsupported");
        assert_eq!(said.len(), 1, "the password must not be sent");
    }

    #[test]
    fn icloud_tries_the_short_name_first() {
        assert_eq!(
            login_names("imap.mail.me.com", "ada@icloud.com"),
            ["ada", "ada@icloud.com"]
        );
        assert_eq!(
            login_names("imap.mail.me.com", "ada@studio.example"),
            ["ada@studio.example"]
        );
        assert_eq!(
            login_names("imap.example.com", "ada@icloud.com"),
            ["ada@icloud.com"]
        );
    }

    #[tokio::test]
    async fn lists_folders_with_roles() {
        let list = concat!(
            "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n",
            "* LIST (\\HasChildren \\Noselect) \"/\" \"[Gmail]\"\r\n",
            "* LIST (\\All \\HasNoChildren) \"/\" \"[Gmail]/All Mail\"\r\n",
            "* LIST (\\Flagged \\HasNoChildren) \"/\" \"[Gmail]/Starred\"\r\n",
            "* LIST (\\HasNoChildren \\Trash) \"/\" \"[Gmail]/Bin\"\r\n",
            "* LIST () \"/\" \"a \\\"b\\\\c\"\r\n",
            "* LIST () NIL {4}\r\nSent\r\n",
            "{tag} OK done\r\n",
        );
        let (mut session, script) = open("X-GM-EXT-1", vec![step("LIST \"\" \"*\"", list)]).await;
        assert_eq!(
            session.folders().await.unwrap(),
            [
                folder("INBOX", FolderRole::Inbox),
                folder("[Gmail]/All Mail", FolderRole::Archive),
                folder("[Gmail]/Starred", FolderRole::Other),
                folder("[Gmail]/Bin", FolderRole::Trash),
                folder("a \"b\\c", FolderRole::Other),
                folder("Sent", FolderRole::Sent),
            ]
        );
        said(session, script).await;
    }

    #[tokio::test]
    async fn fetches_new_mail_in_order_without_marking_it_read() {
        let first = "Message-ID: <1@example.com>\r\nFrom: a@example.com\r\nSubject: One\r\nDate: Tue, 2 Jan 2024 09:00:00 +0000\r\n\r\nHi\r\n";
        let second = "From: b@example.com\r\nSubject: Two\r\n\r\nYo\r\n";
        let bodies = format!(
            "{}{}* 9 EXISTS\r\n{{tag}} OK done\r\n",
            body(3, 12, "\\Seen \\Flagged", second),
            body(2, 11, "", first)
        );
        let (mut session, script) = open(
            "",
            vec![
                select(3, 13),
                step(
                    "UID SEARCH UNDELETED UNDRAFT UID 11:* SINCE ",
                    "* SEARCH 12 11 10\r\n{tag} OK done\r\n",
                ),
                step(
                    "UID FETCH 11:12 (UID RFC822.SIZE)",
                    "* 2 FETCH (UID 11 RFC822.SIZE 100)\r\n* 3 FETCH (UID 12 RFC822.SIZE 50)\r\n{tag} OK done\r\n",
                ),
                step("UID FETCH 11:12 (UID FLAGS BODY.PEEK[])", bodies),
            ],
        )
        .await;
        let messages = session.new_messages("a1", INBOX, 10, 90, 50).await.unwrap();
        let summary: Vec<_> = messages
            .iter()
            .map(|m| (m.uid, m.subject.as_str(), m.seen, m.flagged))
            .collect();
        assert_eq!(
            summary,
            [(11, "One", false, false), (12, "Two", true, true)]
        );
        assert_eq!(messages[0].account_id, "a1");
        assert_eq!(messages[0].folder, "INBOX");
        assert_eq!(messages[0].date, 1_704_186_000_000);
        assert!(messages[1].date > 1_704_186_000_000);
        for command in said(session, script).await {
            assert!(!command.contains("BODY["), "{command}");
        }
    }

    #[tokio::test]
    async fn huge_messages_are_fetched_in_part_and_batches_are_capped() {
        let start = "From: a@example.com\r\nSubject: Big\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nHello\r\n--b\r\nContent-Type: application/zip; name=a.zip\r\n\r\nPK";
        let megabyte = 1024 * 1024;
        let (mut session, script) = open(
            "",
            vec![
                select(4, 5),
                step(
                    "UID SEARCH UNDELETED UNDRAFT UID 1:*",
                    "* SEARCH 1 2 3 4\r\n{tag} OK done\r\n",
                ),
                step(
                    "UID FETCH 1:4 (UID RFC822.SIZE)",
                    format!(
                        "* 1 FETCH (UID 1 RFC822.SIZE {})\r\n* 2 FETCH (UID 2 RFC822.SIZE {})\r\n* 3 FETCH (UID 3 RFC822.SIZE {})\r\n* 4 FETCH (UID 4 RFC822.SIZE 10)\r\n{{tag}} OK done\r\n",
                        200 * megabyte,
                        40 * megabyte,
                        40 * megabyte
                    ),
                ),
                step(
                    "UID FETCH 2 (UID FLAGS BODY.PEEK[])",
                    format!("{}{{tag}} OK done\r\n", body(2, 2, "", "Subject: x\r\n\r\ny")),
                ),
                step(
                    "UID FETCH 1 (UID FLAGS BODY.PEEK[]<0.2097152>)",
                    format!(
                        "* 1 FETCH (UID 1 FLAGS () BODY[]<0> {{{}}}\r\n{start})\r\n{{tag}} OK done\r\n",
                        start.len()
                    ),
                ),
            ],
        )
        .await;
        let messages = session.new_messages("a1", INBOX, 0, 0, 50).await.unwrap();
        let uids: Vec<_> = messages.iter().map(|m| m.uid).collect();
        assert_eq!(uids, [1, 2]);
        assert_eq!(messages[0].subject, "Big");
        assert!(messages[0].text.contains("too large"));
        assert!(messages[0].text.ends_with("Hello"));
        assert!(messages[0].attachments.is_empty());
        said(session, script).await;
    }

    #[tokio::test]
    async fn a_list_is_downloaded_from_its_front_and_keeps_what_does_not_fit() {
        let megabyte = 1024 * 1024;
        let (mut session, script) = open(
            "",
            vec![
                select(3, 10),
                step(
                    "UID FETCH 7:9 (UID RFC822.SIZE)",
                    format!(
                        "* 1 FETCH (UID 7 RFC822.SIZE 10)\r\n* 2 FETCH (UID 8 RFC822.SIZE {})\r\n* 3 FETCH (UID 9 RFC822.SIZE {})\r\n{{tag}} OK done\r\n",
                        40 * megabyte,
                        40 * megabyte
                    ),
                ),
                step(
                    "UID FETCH 9 (UID FLAGS BODY.PEEK[])",
                    format!("{}{{tag}} OK done\r\n", body(3, 9, "", "Subject: x\r\n\r\ny")),
                ),
            ],
        )
        .await;
        let mut uids = vec![9, 8, 7, 2];
        let messages = session.download("a1", INBOX, &mut uids, 3).await.unwrap();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].uid, 9);
        assert_eq!(uids, [8, 7, 2]);
        said(session, script).await;
    }

    #[tokio::test]
    async fn an_empty_folder_needs_no_search() {
        let (mut session, script) = open("", vec![select(0, 1), select(0, 1)]).await;
        assert!(
            session
                .new_messages("a1", INBOX, 0, 90, 50)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(session.flags(INBOX, 1).await.unwrap().is_empty());
        said(session, script).await;
    }

    #[tokio::test]
    async fn an_incomplete_list_is_an_error_and_never_a_short_list() {
        // The app deletes local copies of UIDs missing from this list.
        for (end, code) in [
            ("", "connection_lost"),
            ("{tag} NO try later\r\n", "server_refused"),
            ("{tag} BAD what\r\n", "server_rejected"),
            ("* 2 FETCH (UID 6 FL", "connection_lost"),
        ] {
            let reply = format!("* 1 FETCH (UID 5 FLAGS (\\Seen))\r\n{end}");
            let (mut session, script) = open(
                "",
                vec![
                    select(2, 7),
                    step("UID FETCH 1:* (UID FLAGS)", reply).then_close(),
                ],
            )
            .await;
            let error = session.flags(INBOX, 0).await.unwrap_err();
            assert_eq!(error.code, code);
            said(session, script).await;
        }
    }

    #[tokio::test]
    async fn flags_skip_deleted_draft_and_older_messages() {
        let (mut session, script) = open(
            "",
            vec![
                select(4, 9),
                step(
                    "UID FETCH 6:* (UID FLAGS)",
                    "* 4 FETCH (FLAGS (\\Flagged) UID 8)\r\n* 3 FETCH (UID 7 FLAGS (\\Deleted))\r\n* 5 FETCH (UID 9 FLAGS (\\Seen \\Draft))\r\n* 2 FETCH (UID 6 FLAGS (\\Seen $Label))\r\n* 1 FETCH (UID 5 FLAGS ())\r\n* 1 FETCH (FLAGS ())\r\n{tag} OK done\r\n",
                ),
            ],
        )
        .await;
        let state = |uid, seen, flagged| FlagState { uid, seen, flagged };
        assert_eq!(
            session.flags(INBOX, 6).await.unwrap(),
            [state(6, true, false), state(8, false, true)]
        );
        said(session, script).await;
    }

    #[tokio::test]
    async fn uids_are_refused_once_the_folder_has_another_numbering() {
        let old = Numbered {
            uid_validity: 6,
            ..INBOX
        };
        let (mut session, script) = open("", vec![select(2, 3); 3]).await;
        let mut codes = vec![
            session.find_uids(old, 0, 0).await.unwrap_err().code,
            session.flags(old, 1).await.unwrap_err().code,
            session
                .new_messages("a1", old, 0, 0, 9)
                .await
                .unwrap_err()
                .code,
        ];
        // These two use the folder as it is open.
        let mut uids = vec![2];
        let refused = session.download("a1", old, &mut uids, 9).await;
        codes.push(refused.unwrap_err().code);
        codes.push(session.find_message(old, "a@b").await.unwrap_err().code);
        assert_eq!(codes, [RENUMBERED; 5]);
        assert_eq!(uids, [2], "nothing is taken off the list");
        said(session, script).await;
    }

    #[tokio::test]
    async fn a_server_that_gives_no_numbering_is_read_all_the_same() {
        let silent = step("SELECT", "* 1 EXISTS\r\n{tag} OK done\r\n");
        let list = step(
            "UID FETCH 1:*",
            "* 1 FETCH (UID 5 FLAGS ())\r\n{tag} OK done\r\n",
        );
        let (mut session, script) = open("", vec![silent.clone(), silent, list]).await;
        let uid_validity = session.select("INBOX").await.unwrap().uid_validity;
        assert_eq!(uid_validity, 0);
        let folder = Numbered {
            uid_validity,
            ..INBOX
        };
        assert_eq!(session.flags(folder, 1).await.unwrap().len(), 1);
        said(session, script).await;
    }

    #[tokio::test]
    async fn a_renumbered_folder_is_left_alone() {
        for change in [
            RemoteChange::Expunge,
            RemoteChange::MoveTo {
                role: FolderRole::Trash,
            },
        ] {
            let (mut session, script) = open(ALL_FEATURES, vec![select(1, 43)]).await;
            let stale = RemoteOp {
                uid_validity: 6,
                ..op(change)
            };
            let folders = [folder("Trash", FolderRole::Trash)];
            // The second time the folder is open already.
            for _ in 0..2 {
                let error = session.apply(&stale, &folders).await.unwrap_err();
                assert_eq!(error.code, RENUMBERED);
            }
            assert_eq!(said(session, script).await, ["SELECT \"INBOX\""]);
        }
    }

    #[tokio::test]
    async fn finds_a_message_of_any_age_by_its_id() {
        let search = "UID SEARCH HEADER Message-ID \"<old@example.com>\"";
        let (mut session, script) = open(
            "",
            vec![
                select(3, 9),
                step(search, "* SEARCH 4 8\r\n{tag} OK done\r\n"),
                step(search, "* SEARCH\r\n{tag} OK done\r\n"),
                step(search, "{tag} NO later\r\n"),
            ],
        )
        .await;
        let find = "old@example.com";
        assert_eq!(
            session.find_message(numbered("Trash"), find).await.unwrap(),
            Some(8)
        );
        assert_eq!(
            session.find_message(numbered("Trash"), find).await.unwrap(),
            None
        );
        assert!(session.find_message(numbered("Trash"), find).await.is_err());
        assert_eq!(
            session
                .find_message(numbered("Trash"), "ö@x")
                .await
                .unwrap(),
            None
        );
        said(session, script).await;
    }

    #[tokio::test]
    async fn moves_with_move_when_offered() {
        let (mut session, script) = open(
            ALL_FEATURES,
            vec![
                select(1, 43),
                step("UID STORE 42 +FLAGS.SILENT (\\Seen)", OK),
                step("UID STORE 42 -FLAGS.SILENT (\\Flagged)", OK),
                step("UID MOVE 42 \"Old mail\"", OK),
            ],
        )
        .await;
        let folders = [folder("Old mail", FolderRole::Archive)];
        for change in [
            RemoteChange::SetSeen { value: true },
            RemoteChange::SetFlagged { value: false },
            RemoteChange::MoveTo {
                role: FolderRole::Archive,
            },
        ] {
            session.apply(&op(change), &folders).await.unwrap();
        }
        said(session, script).await;
    }

    #[tokio::test]
    async fn moves_by_copy_without_ever_using_a_plain_expunge() {
        let trash = RemoteChange::MoveTo {
            role: FolderRole::Trash,
        };
        let folders = [folder("Trash", FolderRole::Trash)];
        for (features, expunge) in [("UIDPLUS", true), ("", false)] {
            let mut steps = vec![
                select(1, 43),
                step("UID COPY 42 \"Trash\"", OK),
                step("UID STORE 42 +FLAGS.SILENT (\\Deleted)", OK),
            ];
            if expunge {
                steps.push(step("UID EXPUNGE 42", OK));
            }
            let (mut session, script) = open(features, steps).await;
            session.apply(&op(trash.clone()), &folders).await.unwrap();
            for command in said(session, script).await {
                assert!(!command.starts_with("EXPUNGE"), "{command}");
            }
        }
    }

    #[tokio::test]
    async fn a_failed_copy_leaves_the_original_alone() {
        let (mut session, script) = open(
            "UIDPLUS",
            vec![
                select(1, 43),
                step("UID COPY", "{tag} NO [TRYCREATE] no such folder\r\n"),
            ],
        )
        .await;
        let error = session
            .apply(
                &op(RemoteChange::MoveTo {
                    role: FolderRole::Junk,
                }),
                &[folder("Spam", FolderRole::Junk)],
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "folder_missing");
        assert_eq!(said(session, script).await.len(), 2);
    }

    #[tokio::test]
    async fn a_missing_archive_is_created_but_a_missing_sent_folder_is_not() {
        let (mut session, script) = open(
            ALL_FEATURES,
            vec![
                select(1, 43),
                step(
                    "CREATE \"INBOX.Archive\"",
                    "{tag} NO [ALREADYEXISTS] there\r\n",
                ),
                step("UID MOVE 42 \"INBOX.Archive\"", OK),
            ],
        )
        .await;
        let folders = [
            folder("INBOX", FolderRole::Inbox),
            folder("INBOX.Sent", FolderRole::Sent),
        ];
        let to = |role| op(RemoteChange::MoveTo { role });
        session
            .apply(&to(FolderRole::Archive), &folders)
            .await
            .unwrap();
        let error = session.apply(&to(FolderRole::Drafts), &folders).await;
        assert_eq!(error.unwrap_err().code, "folder_missing");
        // Already where it should be.
        session
            .apply(&to(FolderRole::Inbox), &folders)
            .await
            .unwrap();
        said(session, script).await;
    }

    #[tokio::test]
    async fn a_sent_copy_is_filed_once() {
        let message = b"Message-ID: <x@example.com>\r\nSubject: Hi\r\n\r\nBody\r\n";
        let search = "UID SEARCH HEADER Message-ID \"x@example.com\"";
        let (mut session, script) = open(
            "",
            vec![
                select(1, 2),
                step(search, "* SEARCH\r\n{tag} OK done\r\n"),
                step("APPEND \"Sent\" (\\Seen) {", OK),
                select(2, 3),
                step(search, "* SEARCH 2\r\n{tag} OK done\r\n"),
            ],
        )
        .await;
        session.append_sent("Sent", message).await.unwrap();
        session.append_sent("Sent", message).await.unwrap();
        let said = said(session, script).await;
        assert_eq!(said[3].as_bytes(), message);
    }

    #[tokio::test]
    async fn a_refused_append_is_reported() {
        let (mut session, script) = open(
            "",
            vec![
                select(1, 2),
                step("APPEND", "{tag} NO [OVERQUOTA] full\r\n"),
            ],
        )
        .await;
        let error = session.append_sent("Sent", b"no id\r\n").await.unwrap_err();
        assert_eq!(error.code, "server_refused");
        said(session, script).await;
    }

    #[tokio::test]
    async fn idle_reports_new_mail() {
        let (mut session, script) = open(
            "IDLE",
            vec![
                select(4, 9),
                step(
                    "IDLE",
                    "+ idling\r\n* OK Still here\r\n* 4 EXISTS\r\n* 5 EXISTS\r\n",
                ),
                step("~DONE", OK),
                step("NOOP", OK),
            ],
        )
        .await;
        let changed = session
            .wait_for_changes("INBOX", Duration::from_secs(20), std::future::pending())
            .await
            .unwrap();
        assert!(changed);
        // The connection is still in step.
        session
            .command("NOOP", COMMAND_TIMEOUT, |_| {})
            .await
            .unwrap();
        said(session, script).await;
    }

    #[tokio::test]
    async fn idle_ends_quietly_when_time_is_up() {
        let (mut session, script) = open(
            "IDLE",
            vec![
                select(4, 9),
                step("IDLE", "+ idling\r\n* OK Still here\r\n"),
                step("~DONE", OK),
            ],
        )
        .await;
        let changed = session
            .wait_for_changes("INBOX", Duration::from_millis(200), std::future::pending())
            .await
            .unwrap();
        assert!(!changed);
        said(session, script).await;
    }

    #[tokio::test]
    async fn waiting_can_be_stopped_and_the_connection_goes_on() {
        // The last server refuses to end the wait. That must not start another one.
        for (features, ends) in [("IDLE", OK), ("", ""), ("IDLE", "{tag} BAD what\r\n")] {
            let mut steps = vec![select(4, 9)];
            if features == "IDLE" {
                steps.extend([step("IDLE", "+ idling\r\n"), step("~DONE", ends)]);
            }
            steps.push(step("NOOP", OK));
            let (mut session, script) = open(features, steps).await;
            let asked = sleep(Duration::from_millis(50));
            let wait = session.wait_for_changes("INBOX", Duration::from_secs(20), asked);
            let changed = timeout(Duration::from_secs(5), wait).await;
            assert!(!changed.expect("stops at once").unwrap());
            session
                .command("NOOP", COMMAND_TIMEOUT, |_| {})
                .await
                .unwrap();
            said(session, script).await;
        }
    }

    #[tokio::test]
    async fn waiting_works_without_idle_and_notices_earlier_changes() {
        let (mut session, script) = open(
            "",
            vec![
                select(4, 9),
                step("NOOP", "* 4 EXPUNGE\r\n{tag} OK done\r\n"),
                select(3, 10),
            ],
        )
        .await;
        let wait = Duration::from_millis(50);
        assert!(
            session
                .wait_for_changes("INBOX", wait, std::future::pending())
                .await
                .unwrap()
        );
        // The folder differs from when it was last opened, so no waiting.
        assert!(
            session
                .wait_for_changes("INBOX", Duration::from_secs(600), std::future::pending())
                .await
                .unwrap()
        );
        said(session, script).await;
    }

    #[tokio::test]
    async fn a_connection_dropped_during_idle_is_an_error() {
        let (mut session, script) = open(
            "IDLE",
            vec![
                select(4, 9),
                step("IDLE", "+ idling\r\n* BYE closing\r\n").then_close(),
            ],
        )
        .await;
        let error = session
            .wait_for_changes("INBOX", Duration::from_secs(20), std::future::pending())
            .await
            .unwrap_err();
        assert_eq!(error.code, "connection_lost");
        assert!(error.retryable);
        said(session, script).await;
    }

    #[tokio::test]
    async fn folder_names_cannot_carry_commands() {
        let (mut session, script) = open("", vec![]).await;
        let error = session
            .select("INBOX\"\r\nX1 DELETE \"INBOX")
            .await
            .unwrap_err();
        assert_eq!(error.code, "bad_folder");
        assert!(said(session, script).await.is_empty());
    }

    #[test]
    fn helpers() {
        assert_eq!(uid_set(&[1, 2, 3, 7, 9, 10]), "1:3,7,9:10");
        assert_eq!(uid_set(&[u32::MAX]), u32::MAX.to_string());
        assert_eq!(imap_date(1_704_186_000_000, 0), "2-Jan-2024");
        assert_eq!(imap_date(1_704_186_000_000, 2), "31-Dec-2023");
        assert_eq!(unescape("a\\\\b\\\"c"), "a\\b\"c");
    }
}
